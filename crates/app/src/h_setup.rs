//! What an administrator designs: people and their authority, the loan flow, and the numbers and lists behind it.
use crate::cmd::{Cmd, Num};
use crate::cx::*;
use crate::error::{refuse, AppError, Res};
use mortgage_domain::access::{Perm, Role};
use mortgage_domain::flow::OPTIONAL;
use mortgage_domain::gates::task_for;
use mortgage_domain::model::*;
use mortgage_domain::reference as rf;
use mortgage_domain::Decimal;

fn num(n: &Num, what: &str, max: i64) -> Res<Decimal> {
    n.parse::<Decimal>()
        .filter(|d| !d.is_sign_negative() && *d <= max.into())
        .ok_or_else(|| AppError::Refused(format!("Enter {what} between 0 and {max}.")))
}
fn money(s: &str) -> Res<i64> {
    if s.trim().is_empty() {
        Ok(0)
    } else {
        cents(s)
    }
}
fn code(s: &str) -> Res<String> {
    let s = s.trim().to_uppercase();
    if s.len() == 2 && s.chars().all(|c| c.is_ascii_alphabetic()) {
        Ok(s)
    } else {
        refuse("Use the two-letter state.")
    }
}
fn purpose(s: &str) -> Res<String> {
    match s {
        "" | "all" => Ok("all".into()),
        "Purchase" | "Refinance" => Ok(s.into()),
        _ => Err(AppError::NotFound),
    }
}
fn staff<'b>(cx: &'b mut Cx, id: &str) -> Res<&'b mut User> {
    cx.d.users.iter_mut().find(|u| u.id == id && u.role().is_staff()).ok_or(AppError::NotFound)
}

/* ----- authority: a second person approves giving more of it ----- */

/// Before an organization is live there may be only one administrator, so changes apply at once.
fn two_people(cx: &Cx) -> bool {
    cx.d.tenant.status == TenantStatus::Active
}
pub fn propose(cx: &mut Cx, title: String, act: AskDo) {
    if cx.d.tenant.asks.iter().any(|a| a.act == act) {
        cx.say("Already waiting for approval.");
        return;
    }
    let a = Ask { id: uid("AK"), title: title.clone(), by: cx.me.id.clone(), name: cx.me.name.clone(), at: Some(cx.today), act };
    cx.audit("Access change proposed", &a.id, title.clone());
    cx.notify(format!("Approve an access change: {title}"), "users");
    cx.d.tenant.asks.push(a);
    cx.say("Waiting for a second person. Someone else who administers or approves rules must agree.");
}
pub fn set_perm(cx: &mut Cx, r: Role, k: Perm, v: bool) {
    if v && k.sensitive() && two_people(cx) && !cx.d.tenant.perms(r).contains(&k) {
        return propose(cx, format!("{} may use “{}”", r.label(), k.key()), AskDo::Perm { role: r, perm: k });
    }
    let mut p = cx.d.tenant.perms(r);
    p.retain(|x| *x != k);
    if v {
        p.push(k);
    }
    cx.d.tenant.roles.insert(r, p);
    cx.audit("Role changed", r.label(), format!("{}: {}", if v { "Added" } else { "Removed" }, k.key()));
}
pub fn restore_roles(cx: &mut Cx) {
    if two_people(cx) {
        return propose(cx, "Restore the default permissions for every role".into(), AskDo::Defaults);
    }
    cx.d.tenant.roles.clear();
    cx.audit("Roles restored", "All roles", "");
}
/// Change what a person may do. Applies at once unless it gives them authority they don't have.
pub fn set_role(cx: &mut Cx, id: &str, role: Role, extra: Vec<Role>, custom: String) -> Res<()> {
    if id == cx.me.id {
        return refuse("Someone else must change your role.");
    }
    if !role.is_staff() || extra.iter().any(|r| !r.is_staff()) {
        return refuse("Choose a staff role.");
    }
    let mut role = role;
    if !custom.is_empty() {
        role = cx.d.tenant.custom.iter().find(|c| c.id == custom).and_then(|c| c.base).ok_or(AppError::NotFound)?;
    }
    let mut extra = extra;
    extra.retain(|r| *r != role);
    let old = staff(cx, id)?.clone();
    let new = User { role: Some(role), extra: extra.clone(), custom: custom.clone(), ..old.clone() };
    let (had, gets) = (cx.d.tenant.perms_of(&old), cx.d.tenant.perms_of(&new));
    let title = format!("{} becomes {}", old.name, title(&cx.d.tenant, &new));
    if two_people(cx) && gets.iter().any(|p| p.sensitive() && !had.contains(p)) {
        propose(cx, title, AskDo::Person { id: id.into(), role, extra, custom });
        return Ok(());
    }
    *staff(cx, id)? = new;
    cx.audit("User role changed", &old.name, title);
    Ok(())
}
pub fn title(t: &Tenant, u: &User) -> String {
    if let Some(c) = t.custom.iter().find(|c| c.id == u.custom) {
        return c.name.clone();
    }
    std::iter::once(u.role()).chain(u.extra.iter().copied()).map(Role::label).collect::<Vec<_>>().join(" and ")
}
pub fn invite(cx: &mut Cx, name: &str, email: &str, role: Role, branch: String) -> Res<()> {
    if !role.is_staff() {
        return refuse("Choose a staff role.");
    }
    let (name, email) = (text(name, "a name")?.to_string(), email.trim().to_string());
    if !email.contains('@') {
        return refuse(format!("Enter a full email address for {name}."));
    }
    if cx.d.users.iter().any(|u| u.email.eq_ignore_ascii_case(&email)) {
        return refuse(format!("Someone with the email {email} is already here."));
    }
    let id = uid("u");
    let u = User { id: id.clone(), name: name.clone(), role: Some(role), email, branch, off: true, invited: true, ..Default::default() };
    let strong = cx.d.tenant.perms_of(&u).iter().any(|p| p.sensitive());
    cx.d.users.push(u);
    cx.audit("User invited", &name, role.label());
    cx.say("Invitation recorded. No email is sent yet.");
    if strong && two_people(cx) {
        propose(cx, format!("{name} joins as {}", role.label()), AskDo::Join { id });
    }
    Ok(())
}
fn answer(cx: &mut Cx, id: &str, yes: bool) -> Res<()> {
    let a = cx.d.tenant.asks.iter().find(|a| a.id == id).cloned().ok_or(AppError::NotFound)?;
    let gets = matches!(&a.act, AskDo::Person { id, .. } if *id == cx.me.id);
    if yes && (a.by == cx.me.id || gets) {
        return refuse("Someone else must approve this.");
    }
    cx.d.tenant.asks.retain(|x| x.id != id);
    cx.audit(if yes { "Access change approved" } else { "Access change refused" }, id, a.title.clone());
    match a.act {
        AskDo::Join { id } if !yes => cx.d.users.retain(|u| !(u.id == id && u.invited)),
        _ if !yes => {}
        AskDo::Perm { role, perm } => {
            let mut p = cx.d.tenant.perms(role);
            if !p.contains(&perm) {
                p.push(perm);
            }
            cx.d.tenant.roles.insert(role, p);
        }
        AskDo::Person { id, role, extra, custom } => {
            if !custom.is_empty() && !cx.d.tenant.custom.iter().any(|c| c.id == custom) {
                return refuse("That custom role no longer exists.");
            }
            let u = staff(cx, &id)?;
            (u.role, u.extra, u.custom) = (Some(role), extra, custom);
        }
        AskDo::Defaults => cx.d.tenant.roles.clear(),
        AskDo::Role { def } => put_role(&mut cx.d.tenant, &mut cx.d.users, def),
        AskDo::Join { .. } | AskDo::Nothing => {}
    }
    cx.say(if yes { "Approved. It applies now." } else { "Refused. Nothing changed." });
    Ok(())
}
fn put_role(t: &mut Tenant, users: &mut [User], def: RoleDef) {
    for u in users.iter_mut().filter(|u| u.custom == def.id) {
        u.role = def.base;
        u.extra.clear();
    }
    match t.custom.iter_mut().find(|c| c.id == def.id) {
        Some(c) => *c = def,
        None => t.custom.push(def),
    }
}

/* ----- the flow being edited ----- */

fn draft<'b>(cx: &'b mut Cx) -> Res<&'b mut Flow> {
    let f = cx.d.tenant.draft.as_mut().ok_or_else(|| AppError::Refused("Start a draft first.".into()))?;
    if f.sent.is_some() {
        return refuse("This draft is waiting for approval. Take it back to change it.");
    }
    Ok(f)
}
fn place(f: &Flow, at: &str) -> Res<()> {
    if at.parse::<u8>().is_ok_and(|n| n < 8) || f.stages.iter().any(|s| s.id == at) {
        Ok(())
    } else {
        refuse("Choose where this step belongs.")
    }
}
/// Swap an item with its nearest neighbor of the same group.
fn shift<T>(v: &mut [T], i: usize, up: bool, same: impl Fn(&T, &T) -> bool) {
    let j = if up { (0..i).rev().find(|&j| same(&v[j], &v[i])) } else { (i + 1..v.len()).find(|&j| same(&v[j], &v[i])) };
    if let Some(j) = j {
        v.swap(i, j);
    }
}

pub fn run(cx: &mut Cx, cmd: Cmd) -> Res<()> {
    use Cmd::*;
    let today = cx.today;
    match cmd {
        AskOk { id } => answer(cx, &id, true)?,
        AskNo { id } => answer(cx, &id, false)?,
        URole { id, role, extra, custom } => set_role(cx, &id, role, extra, custom)?,
        UEdit { id, name, email, phone, branch, nmls, scope, limit } => {
            let (name, email, limit) = (text(&name, "a name")?.to_string(), email.trim().to_string(), money(&limit)?);
            if !email.contains('@') {
                return refuse("Enter a full email address.");
            }
            if !matches!(scope.as_str(), "all" | "branch" | "own") {
                return Err(AppError::NotFound);
            }
            if cx.d.users.iter().any(|u| u.id != id && u.email.eq_ignore_ascii_case(&email)) {
                return refuse("Someone with this email is already here.");
            }
            let own = id == cx.me.id;
            let u = staff(cx, &id)?;
            let was = if u.scope.is_empty() { "all" } else { &u.scope };
            if own && (was != scope || u.limit != limit) {
                return refuse("Someone else must change your own limit or access.");
            }
            (u.name, u.email, u.phone, u.branch, u.nmls, u.scope, u.limit) =
                (name.clone(), email, phone, branch, nmls, scope.clone(), limit);
            cx.audit(
                "User edited",
                &name,
                format!("Sees {scope} loans, limit {}", if limit > 0 { mortgage_domain::money::usd0(limit) } else { "none".into() }),
            );
            cx.say("Saved.");
        }
        ULic { id, state, no, exp } => {
            let l = License { state: code(&state)?, no: text(&no, "the license number")?.into(), exp: Some(date(&exp)?) };
            let u = staff(cx, &id)?;
            u.lics.retain(|x| x.state != l.state);
            let (n, s) = (u.name.clone(), l.state.clone());
            u.lics.push(l);
            cx.audit("License saved", &n, s);
        }
        ULicX { id, state } => {
            let u = staff(cx, &id)?;
            u.lics.retain(|x| x.state != state);
            let n = u.name.clone();
            cx.audit("License removed", &n, state);
        }
        UAway { id, until, cover } => {
            let away = if until.trim().is_empty() { None } else { Some(date(&until)?) };
            if away.is_some() && (cover == id || !cx.d.users.iter().any(|u| u.id == cover && !u.off && u.role().is_staff())) {
                return refuse("Choose someone else who is active to cover.");
            }
            let u = staff(cx, &id)?;
            u.away = away;
            u.cover = if away.is_some() { cover } else { String::new() };
            let n = u.name.clone();
            cx.audit("Cover changed", &n, away.map(|d| format!("Away to {d}")).unwrap_or("Back".into()));
        }
        UMove { from, to } => {
            if from == to || !cx.d.users.iter().any(|u| u.id == to && !u.off && u.role().is_staff()) {
                return refuse("Choose someone else who is active.");
            }
            let n = staff(cx, &from)?.name.clone();
            let mut c = 0;
            for t in cx.d.tasks.iter_mut().filter(|t| t.done.is_none() && t.owner.as_ref() == Some(&from)) {
                t.owner = Some(to.clone());
                c += 1;
            }
            for l in cx.d.loans.iter_mut().filter(|l| l.closed.is_none() && l.stage < 8 && l.lo == from) {
                l.lo = to.clone();
                c += 1;
            }
            cx.audit("Work reassigned", &n, format!("{c} items to {to}"));
            cx.say(format!("Moved {c} open loans and tasks."));
        }
        UImport { text: t } => {
            let rows: Vec<Vec<&str>> = text(&t, "at least one person")?
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.split(',').map(str::trim).collect())
                .collect();
            for (i, r) in rows.iter().enumerate() {
                let [n, e, role, rest @ ..] = r.as_slice() else {
                    return refuse(format!("Line {} needs a name, an email and a role.", i + 1));
                };
                let role: Role = serde_json::from_value(role.to_lowercase().into())
                    .or_else(|_| refuse(format!("Line {}: “{role}” isn’t a role.", i + 1)))?;
                let b = rest.first().map(|b| b.to_string()).unwrap_or("Main".into());
                if !cx.d.branches.is_empty() && !cx.d.branches.iter().any(|x| x.name == b) {
                    return refuse(format!("Line {}: there is no branch called {b}.", i + 1));
                }
                invite(cx, n, e, role, b)?;
            }
            cx.say(format!("Invited {}. No email is sent yet.", rows.len()));
        }
        UReview {} => {
            let m = cx.mark("");
            cx.d.tenant.review = Some(m);
            let n = cx.d.users.iter().filter(|u| !u.off && u.role().is_staff()).count();
            cx.audit("Access review completed", "Users", format!("{n} active people checked"));
            cx.say("Review recorded.");
        }
        CRole { id, title, base, perms } => {
            if !base.is_staff() || perms.iter().any(|p| matches!(p, Perm::Platform | Perm::Borrower | Perm::Partner)) {
                return refuse("That permission can’t be assigned.");
            }
            let name = text(&title, "a name")?.to_string();
            if perms.is_empty() {
                return refuse("Choose at least one permission.");
            }
            if cx.d.tenant.custom.iter().any(|c| c.id != id && c.name.eq_ignore_ascii_case(&name)) {
                return refuse("There is already a role with that name.");
            }
            if !id.is_empty() && cx.me.custom == id {
                return refuse("Someone else must change your role.");
            }
            let had = cx.d.tenant.custom.iter().find(|c| c.id == id).map(|c| c.perms.clone()).unwrap_or_default();
            let def = RoleDef { id: if id.is_empty() { uid("RO") } else { id }, name: name.clone(), base: Some(base), perms };
            if two_people(cx) && def.perms.iter().any(|p| p.sensitive() && !had.contains(p)) {
                propose(cx, format!("Custom role {name}"), AskDo::Role { def });
            } else {
                put_role(&mut cx.d.tenant, &mut cx.d.users, def);
                cx.audit("Custom role saved", &name, "");
                cx.say("Saved.");
            }
        }
        CRoleX { id } => {
            if cx.d.users.iter().any(|u| u.custom == id) {
                return refuse("Someone still has this role. Change their role first.");
            }
            cx.d.tenant.custom.retain(|c| c.id != id);
            cx.audit("Custom role removed", &id, "");
        }

        FNew { v } => {
            if cx.d.tenant.draft.is_some() {
                return refuse("There is already a draft.");
            }
            let t = &mut cx.d.tenant;
            let v = v.and_then(|n| n.parse::<u32>());
            let from = match v {
                Some(0) => None,
                Some(v) => Some(t.flows.iter().find(|f| f.v == v).ok_or(AppError::NotFound)?),
                None => t.flows.last(),
            };
            let n = t.flows.last().map(|f| f.v).unwrap_or(0) + 1;
            t.draft =
                Some(Flow { v: n, sent: None, ok: None, back: String::new(), note: String::new(), ..from.cloned().unwrap_or_default() });
            cx.audit("Flow draft started", &format!("Version {n}"), v.map(|v| format!("Copied from version {v}")).unwrap_or_default());
        }
        FDrop {} => {
            cx.d.tenant.draft.take().ok_or(AppError::NotFound)?;
            cx.audit("Flow draft discarded", "Flow", "");
        }
        FStage { id, title, after } => {
            let n = text(&title, "a name")?.to_string();
            let after = after.parse::<u8>().filter(|a| *a < 8).ok_or(AppError::NotFound)?;
            let f = draft(cx)?;
            if rf::STAGES.iter().any(|s| s.eq_ignore_ascii_case(&n)) || f.stages.iter().any(|s| s.id != id && s.n.eq_ignore_ascii_case(&n))
            {
                return refuse("There is already a stage with that name.");
            }
            match f.stages.iter_mut().find(|s| s.id == id) {
                Some(s) => (s.n, s.after) = (n, after),
                None => f.stages.push(FlowStage { id: uid("FS"), n, after }),
            }
        }
        FStageX { id } => {
            let f = draft(cx)?;
            f.stages.retain(|s| s.id != id);
            f.steps.retain(|s| s.at != id);
        }
        FStep { id, at, title, role, days, purpose: pu, products, states, min, max } => {
            let n = text(&title, "what must be done")?.to_string();
            let days =
                days.parse::<i64>().filter(|d| (1..=90).contains(d)).ok_or_else(|| AppError::Refused("Allow 1 to 90 days.".into()))?;
            let (min, max) = (money(&min)?, money(&max)?);
            if max > 0 && max < min {
                return refuse("The largest loan amount is below the smallest.");
            }
            if !role.is_staff() {
                return refuse("Choose a staff role.");
            }
            let pu = purpose(&pu)?;
            let f = draft(cx)?;
            place(f, &at)?;
            let s = mortgage_domain::model::FlowStep {
                id: if id.is_empty() { uid("ST") } else { id },
                at,
                n,
                role: Some(role),
                days,
                purpose: pu,
                products,
                states,
                min,
                max,
            };
            match f.steps.iter_mut().find(|x| x.id == s.id) {
                Some(x) => *x = s,
                None => f.steps.push(s),
            }
        }
        FStepX { id } => draft(cx)?.steps.retain(|s| s.id != id),
        FMove { id, up } => {
            let f = draft(cx)?;
            if let Some(i) = f.stages.iter().position(|s| s.id == id) {
                shift(&mut f.stages, i, up, |a, b| a.after == b.after);
            } else if let Some(i) = f.steps.iter().position(|s| s.id == id) {
                shift(&mut f.steps, i, up, |a, b| a.at == b.at);
            } else {
                return Err(AppError::NotFound);
            }
        }
        FBuilt { k, role, days, on } => {
            if task_for(&k).0 == "Finish this step" {
                return Err(AppError::NotFound);
            }
            let off = on.is_none();
            if off && !OPTIONAL.contains(&k.as_str()) {
                return refuse("This one protects the borrower, the money or the record, so it can’t be left out.");
            }
            let days =
                days.parse::<i64>().filter(|d| (1..=90).contains(d)).ok_or_else(|| AppError::Refused("Allow 1 to 90 days.".into()))?;
            if !role.is_staff() {
                return refuse("Choose a staff role.");
            }
            let f = draft(cx)?;
            f.built.retain(|b| b.k != k);
            // Without an appraisal there is nothing to review, so the two go together.
            if k == "appr" || k == "apprv" {
                let pair = if k == "appr" { "apprv" } else { "appr" };
                match f.built.iter_mut().find(|b| b.k == pair) {
                    Some(b) => b.off = off,
                    None if off => f.built.push(BuiltIn { k: pair.into(), off, ..Default::default() }),
                    None => {}
                }
            }
            f.built.push(BuiltIn { k, role: Some(role), days, off });
        }
        FSend { note } => {
            let n = text(&note, "what changes and why")?.to_string();
            let m = cx.mark("");
            let f = draft(cx)?;
            if let Some(s) = f.stages.iter().find(|s| !f.steps.iter().any(|x| x.at == s.id)) {
                return refuse(format!("Add at least one step to “{}”, or remove it.", s.n));
            }
            (f.note, f.sent, f.back) = (n.clone(), Some(m), String::new());
            let v = f.v;
            cx.audit("Flow sent for approval", &format!("Version {v}"), n);
            cx.notify(format!("Loan flow version {v} needs approval"), "workflows");
        }
        FBack { reason } => {
            let r = why(&reason)?.to_string();
            let f = cx.d.tenant.draft.as_mut().filter(|f| f.sent.is_some()).ok_or(AppError::NotFound)?;
            f.sent = None;
            f.back = r.clone();
            cx.audit("Flow returned for changes", "Flow", r);
        }
        FOk {} => {
            let m = cx.mark("");
            let f = cx.d.tenant.draft.as_ref().ok_or(AppError::NotFound)?;
            let Some(s) = &f.sent else { return refuse("This draft hasn’t been sent for approval.") };
            if s.by == cx.me.id {
                return refuse("Someone other than the person who sent it must approve this.");
            }
            if let Some(mut f) = cx.d.tenant.draft.take() {
                f.ok = Some(m);
                let (v, n) = (f.v, f.note.clone());
                cx.d.tenant.flows.push(f);
                cx.audit("Flow published", &format!("Version {v}"), n);
                cx.say(format!("Version {v} is live for new loans. Loans in progress keep theirs."));
            }
        }

        ProdPut { was, title, ltv, dti, fico, base, term, min, max, states, purpose: pu, mi } => {
            let n = text(&title, "a product name")?.to_string();
            let term = term
                .parse::<u32>()
                .filter(|t| (12..=480).contains(t))
                .ok_or_else(|| AppError::Refused("Enter a term of 12 to 480 months.".into()))?;
            let fico = fico
                .parse::<i32>()
                .filter(|f| (0..=850).contains(f))
                .ok_or_else(|| AppError::Refused("Enter a score up to 850.".into()))?;
            let (min, max) = (money(&min)?, money(&max)?);
            if max > 0 && max < min {
                return refuse("The largest loan amount is below the smallest.");
            }
            if !matches!(mi.as_str(), "" | "over80" | "always" | "none") {
                return Err(AppError::NotFound);
            }
            let p = Product {
                n: n.clone(),
                on: true,
                ltv: num(&ltv, "a loan to value", 110)?,
                dti: num(&dti, "a debt ratio", 100)?,
                fico,
                term,
                base: num(&base, "a rate", 30)?,
                min,
                max,
                states,
                purpose: purpose(&pu)?,
                mi,
            };
            let used = was != n && cx.d.loans.iter().any(|l| l.product == was && l.closed.is_none());
            let t = &mut cx.d.tenant;
            if t.products.is_empty() {
                t.products = rf::products();
            }
            if t.products.iter().any(|x| x.n != was && x.n.eq_ignore_ascii_case(&n)) {
                return refuse("There is already a product with that name.");
            }
            match t.products.iter_mut().find(|x| x.n == was) {
                Some(_) if used => return refuse("Open loans use this name. Add a new product instead."),
                Some(x) => *x = Product { on: x.on, ..p },
                None => t.products.push(p),
            }
            cx.audit("Product saved", &n, "");
        }
        ProdX { title } => {
            if cx.d.loans.iter().any(|l| l.product == title && l.closed.is_none()) {
                return refuse("Open loans use this product. Turn it off instead, so no new loan can choose it.");
            }
            if cx.d.tenant.products.iter().filter(|p| p.on && p.n != title).count() == 0 {
                return refuse("Offer at least one product.");
            }
            cx.d.tenant.products.retain(|p| p.n != title);
            cx.audit("Product removed", &title, "");
        }
        DReq { kind, applies, product } => {
            if !known_doc(&cx.d.tenant, &kind) || kind == "Other" {
                return refuse("Choose a document type.");
            }
            let r = mortgage_domain::model::DocReq { kind: kind.clone(), applies: purpose(&applies)?, product };
            if !r.product.is_empty() && !cx.d.tenant.products.iter().any(|p| p.n == r.product) {
                return Err(AppError::NotFound);
            }
            if cx.d.tenant.doc_req.contains(&r) {
                return refuse("That is already required.");
            }
            cx.d.tenant.doc_req.push(r);
            cx.audit("Required document added", &kind, applies);
        }
        Par { prefix, tax_pct, ins_pct, mi_pct, reserves, point, lock_two, lic_need } => {
            let prefix = prefix.trim().to_uppercase();
            if prefix.len() > 4 || !prefix.chars().all(|c| c.is_ascii_alphabetic()) {
                return refuse("Use up to 4 letters before the loan number.");
            }
            let p = &mut cx.d.tenant.params;
            *p = Params {
                prefix,
                tax_pct: num(&tax_pct, "a yearly tax", 10)?,
                ins_pct: num(&ins_pct, "yearly insurance", 10)?,
                mi_pct: num(&mi_pct, "mortgage insurance", 5)?,
                reserves: num(&reserves, "months of reserves", 60)?,
                point: num(&point, "a rate change", 2)?,
                lock_two: lock_two.is_some(),
                lic_need: lic_need.is_some(),
                ..p.clone()
            };
            cx.audit(
                "Parameters saved",
                "Lending parameters",
                format!("Two people for locks: {}. License check: {}", lock_two.is_some(), lic_need.is_some()),
            );
            cx.say("Saved. New figures use these values now.");
        }
        PFee { title, pct, amt, purpose: pu } => {
            let f = Fee { n: text(&title, "a name")?.into(), pct: num(&pct, "a percent", 20)?, amt: money(&amt)?, purpose: purpose(&pu)? };
            if f.pct.is_zero() && f.amt == 0 {
                return refuse("Enter a percent, an amount, or both.");
            }
            cx.audit("Fee added", "Lending parameters", f.n.clone());
            cx.d.tenant.params.fees.push(f);
        }
        PAdj { k, min, max, occ, add } => {
            let add = add
                .parse::<Decimal>()
                .filter(|d| d.abs() <= 10.into())
                .ok_or_else(|| AppError::Refused("Enter a rate change, such as 0.125 or -0.25.".into()))?;
            let a = match k.as_str() {
                "occ" => Adjust { k, occ: text(&occ, "an occupancy")?.into(), add, ..Default::default() },
                "score" | "ltv" | "lock" => {
                    Adjust { k, min: num(&min, "a start", 1000)?, max: num(&max, "an end", 1000)?, add, ..Default::default() }
                }
                _ => return Err(AppError::NotFound),
            };
            if a.min > a.max {
                return refuse("The band ends before it starts.");
            }
            let ltv = a.k == "ltv";
            if cx.d.tenant.params.adj.iter().any(|x| {
                x.k == a.k && x.occ == a.occ && if ltv { a.min < x.max && x.min < a.max } else { a.min <= x.max && x.min <= a.max }
            }) {
                return refuse("This overlaps an adjustment that is already there. Remove that one first.");
            }
            cx.audit("Pricing adjustment added", "Lending parameters", format!("{} {}", a.k, a.add));
            cx.d.tenant.params.adj.push(a);
        }
        PCond { cat, text: t } => {
            let t = text(&t, "the condition")?.to_string();
            cx.audit("Standard condition added", "Lending parameters", t.clone());
            cx.d.tenant.params.conds.push(StdCond { cat, text: t });
        }
        PPick { k, v } => {
            let v = text(&v, "a name")?.to_string();
            let known = known_doc(&cx.d.tenant, &v);
            let p = &mut cx.d.tenant.params;
            let l = match k.as_str() {
                "reasons" => &mut p.reasons,
                "docs" if known || v.len() > 60 => return refuse("Use a new, shorter name."),
                "docs" => &mut p.docs,
                _ => return Err(AppError::NotFound),
            };
            if l.iter().any(|x| x.eq_ignore_ascii_case(&v)) {
                return refuse("That is already on the list.");
            }
            l.push(v.clone());
            cx.audit("List changed", &k, format!("Added {v}"));
        }
        ParX { k, i } => {
            fn cut<T>(v: &mut Vec<T>, i: usize) -> Res<()> {
                if i < v.len() {
                    v.remove(i);
                    Ok(())
                } else {
                    Err(AppError::NotFound)
                }
            }
            if k == "docs" {
                let n = cx.d.tenant.params.docs.get(i).cloned().ok_or(AppError::NotFound)?;
                if cx.d.tenant.doc_req.iter().any(|r| r.kind == n) || cx.d.docs.iter().any(|d| d.kind == n) {
                    return refuse("This document type is in use.");
                }
            }
            let t = &mut cx.d.tenant;
            match k.as_str() {
                "fees" => cut(&mut t.params.fees, i)?,
                "adj" => cut(&mut t.params.adj, i)?,
                "conds" => cut(&mut t.params.conds, i)?,
                "reasons" => cut(&mut t.params.reasons, i)?,
                "docs" => cut(&mut t.params.docs, i)?,
                "req" => cut(&mut t.doc_req, i)?,
                _ => return Err(AppError::NotFound),
            }
            cx.audit("List changed", &k, format!("Removed item {}", i + 1));
        }
        _ => return Err(AppError::NotFound),
    }
    // A license that has run out is worth telling someone about, but only once.
    let soon: Vec<String> =
        cx.d.users.iter().filter(|u| !u.off && u.lics.iter().any(|l| l.exp.is_some_and(|e| e < today))).map(|u| u.name.clone()).collect();
    for n in soon {
        let x = format!("{n} has a license that has expired");
        if !cx.d.notes.iter().any(|o| o.text == x) {
            cx.notify(x, "users");
        }
    }
    Ok(())
}
/// A built-in document type, or one this organization added.
pub fn known_doc(t: &Tenant, k: &str) -> bool {
    rf::doc_pages(k).is_some() || t.params.docs.iter().any(|d| d == k)
}
