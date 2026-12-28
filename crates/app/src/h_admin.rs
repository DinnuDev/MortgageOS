//! Tenant administration and the platform console. The console works on organization records only.
use crate::cmd::Cmd;
use crate::cx::*;
use crate::error::{refuse, AppError, Res};
use crate::store::JobKind;
use mortgage_domain::access::{Perm, Role};
use mortgage_domain::model::*;
use mortgage_domain::reference as rf;
use mortgage_domain::Decimal;
use serde::Serialize;

#[derive(Serialize, Clone, Debug)]
pub struct Step {
    pub k: &'static str,
    pub n: &'static str,
    pub href: &'static str,
    pub ok: bool,
    pub w: &'static str,
}
pub fn setup(d: &crate::store::Data) -> Vec<Step> {
    let t = &d.tenant;
    let roles: std::collections::HashSet<_> =
        d.users.iter().filter(|u| !u.off && u.role().is_staff() && u.role() != Role::Admin).map(|u| u.role()).collect();
    let s = |k, n, href, ok, w| Step { k, n, href, ok, w };
    vec![
        s("org", "Organization profile", "organization", t.profile, "Legal name, license numbers and states"),
        s("branch", "At least one branch", "branches", !d.branches.is_empty(), ""),
        s("users", "Two more people with different roles", "users", roles.len() >= 2, "Invited people count once they accept"),
        s("prod", "Products and modules", "products", t.prod_ok, ""),
        s("conn", "One tested connection", "integrations", d.conns.iter().any(|c| c.status == ConnStatus::Active), "Sandbox is enough"),
        s("tpl", "Templates and workflows reviewed", "templates", t.tpl_ok, ""),
        s(
            "rules",
            "Rules approved by compliance",
            "rules",
            d.rules.iter().all(|r| r.status == RuleStatus::Approved),
            "Needs someone in compliance and legal",
        ),
        s("sec", "Sign-in and security", "security", t.sec_ok, ""),
        s("data", "Retention and calendar", "retention", t.data_ok, ""),
    ]
}
/// (ready, button label, what is missing, next status)
pub fn next_step(d: &crate::store::Data) -> Option<(bool, &'static str, &'static str, TenantStatus)> {
    let s = setup(d);
    let ok = |k: &[&str]| s.iter().filter(|x| k.contains(&x.k)).all(|x| x.ok);
    match d.tenant.status {
        TenantStatus::ConfigurationRequired => Some((
            ok(&["org", "branch", "users", "prod"]),
            "Start integration testing",
            "Finish profile, branch, people and products",
            TenantStatus::IntegrationTesting,
        )),
        TenantStatus::IntegrationTesting => {
            Some((ok(&["conn"]), "Send to compliance review", "Activate one connection", TenantStatus::ComplianceReview))
        }
        TenantStatus::ComplianceReview => Some((
            s.iter().all(|x| x.ok),
            "Sign and request approval",
            "Finish templates, rules, security and retention",
            TenantStatus::ReadyForApproval,
        )),
        _ => None,
    }
}
pub fn set_status(cx: &mut Cx, s: TenantStatus) {
    let (today, by, n) = (cx.today, cx.me.name.clone(), cx.d.tenant.name.clone());
    cx.d.tenant.status = s;
    cx.d.tenant.history.push(StatusChange { s, at: Some(today), by });
    cx.audit("Tenant status changed", &n, s.label());
}
fn conn<'b>(cx: &'b mut Cx, id: &str) -> Res<&'b mut Connection> {
    cx.d.conns.iter_mut().find(|c| c.id == id).ok_or(AppError::NotFound)
}
fn user<'b>(cx: &'b mut Cx, id: &str) -> Res<&'b mut User> {
    cx.d.users.iter_mut().find(|c| c.id == id && c.role().is_staff()).ok_or(AppError::NotFound)
}
fn rule<'b>(cx: &'b mut Cx, id: &str) -> Res<&'b mut Rule> {
    cx.d.rules.iter_mut().find(|c| c.id == id).ok_or(AppError::NotFound)
}
fn grant<'b>(cx: &'b mut Cx, id: &str) -> Res<&'b mut Grant> {
    cx.d.grants.iter_mut().find(|c| c.id == id).ok_or(AppError::NotFound)
}
fn secret(s: &str) -> Res<&str> {
    if s.chars().count() < 6 {
        refuse("Use at least 6 characters.")
    } else {
        Ok(s)
    }
}
fn future(cx: &Cx, s: &str) -> Res<mortgage_domain::NaiveDate> {
    let d = date(s)?;
    if d <= cx.today {
        return refuse("The expiry date must be in the future.");
    }
    Ok(d)
}
fn test(cx: &mut Cx, id: &str) -> Res<()> {
    let c = conn(cx, id)?;
    if c.status == ConnStatus::Testing {
        return refuse("A test is already running.");
    }
    c.was = c.status;
    c.status = ConnStatus::Testing;
    cx.job(JobKind::TestConnection { conn: id.into() });
    Ok(())
}
fn approve(cx: &mut Cx, id: &str) -> Res<bool> {
    let (uid, name) = (cx.me.id.clone(), cx.me.name.clone());
    let r = rule(cx, id)?;
    if r.next.is_none() && r.status == RuleStatus::Approved {
        return Ok(true);
    }
    if let Some(n) = &r.next {
        if n.by == uid {
            return Ok(false);
        }
        let n = n.clone();
        r.param = n.param;
        r.eff = n.eff;
        r.v += 1;
        r.next = None;
    }
    r.status = RuleStatus::Approved;
    r.by = Some(name);
    let (n, p, v) = (r.n.clone(), r.param, r.v);
    cx.audit("Rule approved", id, format!("{n} {p}. Version {v}"));
    Ok(true)
}

pub fn run(cx: &mut Cx, cmd: Cmd) -> Res<()> {
    use Cmd::*;
    let today = cx.today;
    let tn = cx.d.tenant.name.clone();
    match cmd {
        TNext {} => {
            let Some((ok, _, w, s)) = next_step(&cx.d) else { return refuse("There is no next step for you here.") };
            if !ok {
                return refuse(format!("{w}."));
            }
            if s == TenantStatus::ReadyForApproval {
                let m = cx.mark("");
                cx.d.tenant.admin_sign = Some(Mark { by: m.name.clone(), ..m });
            }
            set_status(cx, s);
            cx.say(format!("Moved to {}.", s.label().to_lowercase()));
        }
        Org { name, dba, kind, entity, nmls, addr, contact, email, states } => {
            if states.is_empty() {
                return refuse("Choose at least one state.");
            }
            text(&name, "the legal name")?;
            text(&nmls, "the NMLS or company number")?;
            text(&addr, "the address")?;
            let t = &mut cx.d.tenant;
            (t.name, t.dba, t.kind, t.entity, t.nmls, t.addr, t.contact, t.email, t.states, t.profile) =
                (name, dba, kind, entity, nmls, addr, contact, email, states, true);
            if t.made {
                cx.tour.push("org");
            }
            cx.audit("Tenant profile saved", &tn, "");
            cx.say("Saved.");
        }
        Br { name, state, addr, mgr } => {
            let n = text(&name, "a name")?.to_string();
            if cx.d.branches.iter().any(|b| b.name.eq_ignore_ascii_case(&n)) {
                return refuse("There is already a branch with that name.");
            }
            cx.d.branches.push(Branch { id: uid("BR"), name: n.clone(), state, addr, mgr });
            cx.audit("Branch added", &n, "");
        }
        Inv { name, email, role, branch } => {
            if !role.is_staff() {
                return refuse("Choose a staff role.");
            }
            text(&name, "a name")?;
            if cx.d.users.iter().any(|u| u.email.eq_ignore_ascii_case(email.trim())) {
                return refuse("Someone with this email is already here.");
            }
            cx.d.users.push(User {
                id: uid("u"),
                name: name.clone(),
                role: Some(role),
                email: email.trim().into(),
                branch,
                off: true,
                invited: true,
                ..Default::default()
            });
            cx.audit("User invited", &name, role.label());
            cx.say("Invitation recorded. No email is sent yet.");
        }
        UAcc { id } => {
            let u = user(cx, &id)?;
            if !u.invited {
                return refuse("There is no open invitation.");
            }
            u.invited = false;
            u.off = false;
            u.mfa = true;
            let n = u.name.clone();
            if cx.d.tenant.made && !cx.d.branches.is_empty() && setup(&cx.d).iter().any(|s| s.k == "users" && s.ok) {
                cx.tour.push("invite");
            }
            cx.audit("User joined", &n, "Simulated acceptance");
        }
        UOff { id } => {
            if id == cx.me.id {
                return refuse("You can’t turn off your own access.");
            }
            let u = user(cx, &id)?;
            if u.invited {
                return refuse("They haven’t accepted yet.");
            }
            u.off = !u.off;
            let (o, n) = (u.off, u.name.clone());
            cx.audit(if o { "User turned off" } else { "User turned on" }, &n, "");
        }
        Urole { id, v } => {
            if id == cx.me.id {
                return refuse("Someone else must change your role.");
            }
            if !v.is_staff() {
                return refuse("Choose a staff role.");
            }
            let u = user(cx, &id)?;
            let o = u.role().label();
            u.role = Some(v);
            let n = u.name.clone();
            cx.audit("User role changed", &n, format!("{o} to {}", v.label()));
        }
        Rperm { r, k, v } => {
            if !r.is_staff() || matches!(k, Perm::Platform | Perm::Borrower | Perm::Partner) {
                return refuse("That permission can’t be assigned.");
            }
            if r == Role::Admin && k == Perm::Admin && !v {
                return refuse("Administrators keep this permission, so the workspace can’t be locked out.");
            }
            let mut p = cx.d.tenant.perms(r);
            p.retain(|x| *x != k);
            if v {
                p.push(k);
            }
            cx.d.tenant.roles.insert(r, p);
            cx.audit("Role changed", r.label(), format!("{}: {}", if v { "Added" } else { "Removed" }, k.key()));
        }
        RoleD {} => {
            cx.d.tenant.roles.clear();
            cx.audit("Roles restored", "All roles", "");
        }
        Prod { items } => {
            let mut ps = if cx.d.tenant.products.is_empty() { rf::products() } else { cx.d.tenant.products.clone() };
            if items.len() != ps.len() {
                return refuse("The product list changed. Open the page again.");
            }
            let num = |n: &crate::cmd::Num| {
                n.parse::<Decimal>()
                    .filter(|d| !d.is_sign_negative())
                    .ok_or_else(|| AppError::Refused("Enter numbers for every limit.".into()))
            };
            for (p, i) in ps.iter_mut().zip(&items) {
                p.on = i.on;
                p.ltv = num(&i.ltv)?;
                p.dti = num(&i.dti)?;
                p.base = num(&i.base)?;
                p.fico = i.fico.parse().ok_or_else(|| AppError::Refused("Enter a whole number for the lowest score.".into()))?;
            }
            let on: Vec<_> = ps.iter().filter(|p| p.on).map(|p| p.n.clone()).collect();
            if on.is_empty() {
                return refuse("Offer at least one product.");
            }
            cx.d.tenant.products = ps;
            cx.d.tenant.prod_ok = true;
            cx.audit("Tenant products saved", &tn, on.join(", "));
            cx.say("Saved.");
        }
        REd { id, param, eff, why: w } => {
            let p =
                param.parse::<i64>().filter(|p| (0..=1000).contains(p)).ok_or_else(|| AppError::Refused("Enter a whole number.".into()))?;
            let c = RuleChange { param: p, eff: Some(date(&eff)?), why: why(&w)?.into(), by: cx.me.id.clone(), name: cx.me.name.clone() };
            let w = c.why.clone();
            let r = rule(cx, &id)?;
            r.next = Some(c);
            let n = r.n.clone();
            cx.audit("Rule change proposed", &id, format!("{n}: {w}"));
        }
        ROk { id } => {
            if !approve(cx, &id)? {
                return refuse("Someone other than the proposer must approve this.");
            }
        }
        RNo { id } => {
            rule(cx, &id)?.next = None;
            cx.audit("Rule change dropped", &id, "");
        }
        RAll {} => {
            let ids: Vec<_> = cx.d.rules.iter().map(|r| r.id.clone()).collect();
            let mut skip = 0;
            for i in ids {
                if !approve(cx, &i)? {
                    skip += 1;
                }
            }
            if skip > 0 {
                cx.say("Changes you proposed yourself still need someone else.");
            }
        }
        Wf { i } => {
            let w = cx.d.tenant.wfs.get_mut(i).ok_or(AppError::NotFound)?;
            w.on = !w.on;
            let (o, n) = (w.on, w.n.clone());
            cx.audit(if o { "Workflow on" } else { "Workflow off" }, &n, "");
        }
        Wfv { i } => {
            let w = cx.d.tenant.wfs.get_mut(i).ok_or(AppError::NotFound)?;
            w.v += 1;
            let (v, n) = (w.v, w.n.clone());
            cx.audit("Workflow version published", &n, format!("Version {v}"));
            cx.say(format!("{n} is now version {v} for new loans."));
        }
        TplOk {} => {
            cx.d.tenant.tpl_ok = true;
            cx.audit("Tenant templates reviewed", &tn, "");
        }
        Tpl { i, body } => {
            let b = text(&body, "the text")?.to_string();
            let t = cx.d.tenant.tpl.get_mut(i).ok_or(AppError::NotFound)?;
            t.body = b;
            t.v += 1;
            let (v, n) = (t.v, t.n.clone());
            cx.audit("Template saved", &n, format!("Version {v}"));
            cx.say(format!("Saved as version {v}."));
        }
        Hol { d, n } => {
            let x = date(&d)?;
            let n = text(&n, "a name")?.to_string();
            if cx.d.tenant.holidays.iter().any(|h| h.d == x) {
                return refuse("That day is already listed.");
            }
            cx.d.tenant.holidays.push(Holiday { d: x, n: n.clone(), closed: true, legal: false });
            cx.audit("Tenant calendar changed", &d, n);
        }
        HolX { d } => {
            let x = date(&d)?;
            if cx.d.tenant.holidays.iter().any(|h| h.d == x && h.legal) {
                return refuse("Legal holidays can’t be removed.");
            }
            cx.d.tenant.holidays.retain(|h| h.d != x);
            cx.audit("Tenant calendar changed", &d, "Removed");
        }
        HookX { id } => {
            let h = cx.d.hooks.iter_mut().find(|h| h.id == id).ok_or(AppError::NotFound)?;
            h.status = "Discarded".into();
            let e = h.ev.clone();
            cx.audit("Event discarded", &e, "Bad signature");
        }
        Secu { mfa, session, sso, issuer, client } => {
            let on = sso.is_some();
            if on && !(issuer.starts_with("https://") && issuer.len() > 11 && issuer.contains('.')) {
                return refuse("Enter the issuer address, starting with https.");
            }
            let s = session
                .parse::<u32>()
                .filter(|s| (5..=240).contains(s))
                .ok_or_else(|| AppError::Refused("Choose a sign-out time.".into()))?;
            let t = &mut cx.d.tenant;
            t.mfa = mfa;
            t.session = s;
            t.sso = Sso { on, issuer, client };
            t.sec_ok = true;
            cx.audit("Tenant security saved", &tn, "");
            cx.say("Saved.");
        }
        Ret { loan, serv, comms, audit } => {
            let y = |n: crate::cmd::Num| {
                n.parse::<u32>().filter(|n| (1..=30).contains(n)).ok_or_else(|| AppError::Refused("Enter between 1 and 30 years.".into()))
            };
            let r = Retention { loan: y(loan)?, serv: y(serv)?, comms: y(comms)?, audit: y(audit)? };
            cx.d.tenant.retention = r;
            cx.d.tenant.data_ok = true;
            cx.audit("Tenant retention saved", &tn, "");
            cx.say("Saved.");
        }
        ExpR {} => {
            let e = cx.ev("Full export requested");
            cx.d.tenant.exports.insert(0, e);
            cx.audit("Tenant export requested", &tn, "");
        }
        OffR { reason } => {
            let r = why(&reason)?;
            let e = cx.ev(format!("Closure requested: {r}"));
            cx.d.tenant.exports.insert(0, e);
            cx.d.tenant.off_req = true;
            cx.audit("Tenant closure requested", &tn, r);
        }

        ConnNew { fam, acct, branch, scopes, exp, credential } => {
            let f = rf::FAMILIES.get(fam).ok_or(AppError::NotFound)?;
            secret(&credential)?;
            let exp = future(cx, &exp)?;
            text(&acct, "the account number")?;
            if cx.d.conns.iter().any(|c| c.cat == f.0) {
                return refuse("This provider is already connected.");
            }
            if scopes.is_empty() || !scopes.iter().all(|s| f.2.contains(&s.as_str())) {
                return refuse("Allow at least one operation.");
            }
            let t = cx.d.tenant.id.clone();
            let id = uid("CN");
            let r = format!("secret-ref/{t}/{}", uid(""));
            // The credential goes to the sealed store and is dropped here. Only the reference is kept.
            cx.secrets.put(&t, &r, &credential)?;
            cx.d.conns.push(Connection {
                id: id.clone(),
                cat: f.0.into(),
                name: f.1.into(),
                env: "Sandbox".into(),
                secret_ref: r,
                acct,
                branch,
                scopes,
                exp,
                at: Some(today),
                ..Default::default()
            });
            if cx.d.tenant.made {
                cx.tour.push("connect");
            }
            cx.audit("Connection created", f.1, "Credential stored by reference");
            cx.to(format!("conn-{id}"));
        }
        CTest { id } => test(cx, &id)?,
        CAct { id } => {
            let c = conn(cx, &id)?;
            if !matches!(c.status, ConnStatus::Tested | ConnStatus::Disabled) || c.last_ok.is_none() {
                return refuse("Run a test that passes first.");
            }
            c.status = ConnStatus::Active;
            let n = c.name.clone();
            if cx.d.tenant.made {
                cx.tour.push("cact");
            }
            cx.audit("Connection activated", &n, "Sandbox");
            cx.say("Active. Loans in this tenant can use it now.");
        }
        COff { id, reason } => {
            let r = why(&reason)?;
            let c = conn(cx, &id)?;
            c.status = ConnStatus::Disabled;
            let n = c.name.clone();
            cx.audit("Connection turned off", &n, r);
        }
        CDel { id, reason } => {
            let r = why(&reason)?;
            let c = conn(cx, &id)?.clone();
            cx.d.conns.retain(|x| x.id != id);
            cx.drop_refs.push(c.secret_ref.clone());
            cx.audit("Connection removed", &c.name, r);
            cx.to("integrations");
        }
        Rot { id, credential, exp } => {
            secret(&credential)?;
            let x = future(cx, &exp)?;
            let t = cx.d.tenant.id.clone();
            let r = format!("secret-ref/{t}/{}", uid(""));
            let old = conn(cx, &id)?.secret_ref.clone();
            cx.secrets.put(&t, &r, &credential)?;
            let c = conn(cx, &id)?;
            c.secret_ref = r;
            c.exp = x;
            let n = c.name.clone();
            cx.drop_refs.push(old);
            cx.audit("Credential replaced", &n, "");
            test(cx, &id)?;
        }
        GOk { id } => {
            let until = now_ms();
            let g = grant(cx, &id)?;
            if g.status != GrantStatus::Requested {
                return refuse("This request was already answered.");
            }
            g.status = GrantStatus::Approved;
            g.until = Some(until + g.hours * 3_600_000);
            let s = g.scope.clone();
            cx.audit("Support access approved", &id, s);
        }
        GNo { id } => {
            let g = grant(cx, &id)?;
            if g.status != GrantStatus::Requested {
                return refuse("This request was already answered.");
            }
            g.status = GrantStatus::Refused;
            cx.audit("Support access refused", &id, "");
        }
        GEnd { id } => {
            grant(cx, &id)?.status = GrantStatus::Ended;
            cx.audit("Support access ended", &id, "");
        }

        // platform console, on the target tenant's organization record
        TSub { .. } => {
            expect(cx, TenantStatus::Draft)?;
            set_status(cx, TenantStatus::Submitted);
        }
        TProv { id } => {
            expect(cx, TenantStatus::Submitted)?;
            set_status(cx, TenantStatus::Provisioning);
            cx.d.tenant.prov_n = 0;
            cx.job(JobKind::Provision { tenant: id });
        }
        TLive { .. } => {
            expect(cx, TenantStatus::ReadyForApproval)?;
            if setup(&cx.d).iter().any(|s| !s.ok) {
                return refuse("A setup step is no longer complete.");
            }
            let m = cx.mark("");
            cx.d.tenant.op_sign = Some(Mark { by: m.name.clone(), ..m });
            set_status(cx, TenantStatus::Active);
            cx.say(format!("{tn} is live."));
        }
        TSt { s, reason, .. } => {
            let r = why(&reason)?.to_string();
            use TenantStatus::*;
            if !matches!(
                (cx.d.tenant.status, s),
                (Active, Suspended) | (Suspended, Active) | (Active | Suspended, Offboarding) | (Offboarding, Closed)
            ) {
                return refuse("That change isn’t allowed from the current status.");
            }
            set_status(cx, s);
            cx.audit(format!("Tenant {}", s.label().to_lowercase()), &tn, r);
        }
        Tmod { k, v, .. } => {
            if !rf::MODULES.contains(&k.as_str()) {
                return Err(AppError::NotFound);
            }
            let m = &mut cx.d.tenant.mods;
            m.retain(|x| *x != k);
            if v {
                m.push(k.clone());
            }
            cx.audit("Tenant modules changed", &tn, format!("{} {k}", if v { "Added" } else { "Removed" }));
        }
        G { purpose, scope, hours, .. } => {
            let h =
                hours.parse::<i64>().filter(|h| (1..=24).contains(h)).ok_or_else(|| AppError::Refused("Choose 1 to 24 hours.".into()))?;
            let g = Grant {
                id: uid("SG"),
                t: cx.d.tenant.id.clone(),
                purpose: purpose.clone(),
                scope,
                hours: h,
                by: cx.me.name.clone(),
                at: Some(today),
                status: GrantStatus::Requested,
                until: None,
            };
            cx.audit("Support access requested", &g.id, purpose);
            cx.notify("Platform support asked for access", "security");
            cx.d.grants.insert(0, g);
            cx.say("Sent. The tenant’s administrator decides.");
        }
        InR { id, reason } => {
            let r = why(&reason)?;
            let i = cx.d.incidents.iter_mut().find(|i| i.id == id).ok_or(AppError::NotFound)?;
            i.status = "Resolved".into();
            cx.audit("Incident resolved", &id, r);
        }
        Inc2 { title, sev, tenants } => {
            let t = text(&title, "what is happening")?.to_string();
            cx.d.incidents
                .insert(0, Incident { id: uid("IN"), title: t.clone(), sev, tenants, at: Some(today), status: "Investigating".into() });
            cx.audit("Incident opened", &t, "");
        }
        _ => return Err(AppError::NotFound),
    }
    Ok(())
}
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
fn expect(cx: &Cx, s: TenantStatus) -> Res<()> {
    if cx.d.tenant.status == s {
        Ok(())
    } else {
        refuse("The tenant isn’t at that step.")
    }
}

/// A new organization with its own unapproved copies of the starting rules, templates and calendar.
pub fn blank_tenant(id: &str, name: &str) -> Tenant {
    Tenant {
        id: id.into(),
        name: name.into(),
        kind: "Lender".into(),
        entity: "Corporation".into(),
        tier: "Pooled".into(),
        ver: env!("CARGO_PKG_VERSION").into(),
        mods: rf::MODULES.map(String::from).to_vec(),
        mfa: "Required for everyone".into(),
        session: 30,
        retention: Retention { loan: 7, serv: 7, comms: 3, audit: 7 },
        holidays: rf::federal_holidays(),
        doc_req: rf::doc_reqs(),
        wfs: rf::workflows(),
        tpl: rf::templates(),
        ..Default::default()
    }
}
pub fn new_tenant(cx: &Cx, taken: &[String], cmd: &Cmd) -> Res<crate::store::Data> {
    let Cmd::TNew { name, kind, an, ae, tier, mods } = cmd else { return Err(AppError::NotFound) };
    let name = text(name, "the legal name")?;
    text(an, "the administrator’s name")?;
    text(ae, "the administrator’s email")?;
    if mods.is_empty() || !mods.iter().all(|m| rf::MODULES.contains(&m.as_str())) {
        return refuse("Include at least one module.");
    }
    let base: String = name.to_lowercase().chars().filter(char::is_ascii_alphanumeric).take(12).collect();
    let base = if base.is_empty() { "tenant".to_string() } else { base };
    let id = std::iter::once(base.clone())
        .chain((2..).map(|i| format!("{base}{i}")))
        .find(|i| !taken.contains(i) && i != "platform")
        .unwrap_or(base);
    let mut t = blank_tenant(&id, name);
    (t.kind, t.tier, t.mods, t.made, t.created, t.contact, t.email) =
        (kind.clone(), tier.clone(), mods.clone(), true, Some(cx.today), an.clone(), ae.clone());
    t.history = vec![StatusChange { s: TenantStatus::Draft, at: Some(cx.today), by: cx.me.name.clone() }];
    let mut d = crate::store::Data::new(t);
    d.rules = rf::rules().into_iter().map(|r| Rule { eff: Some(cx.today), ..r }).collect();
    d.users = vec![User {
        id: format!("u-{id}"),
        name: an.trim().into(),
        role: Some(Role::Admin),
        email: ae.trim().into(),
        mfa: true,
        off: true,
        ..Default::default()
    }];
    Ok(d)
}
pub fn tested(cx: &mut Cx, id: &str) -> Res<()> {
    let (today, t) = (cx.today, cx.d.tenant.id.clone());
    let r = conn(cx, id)?.secret_ref.clone();
    let signed = cx.secrets.get(&t, &r).is_ok();
    let c = conn(cx, id)?;
    let ck = |n: &str, ok, w: &str| TestCheck { n: n.into(), ok, w: w.into() };
    let checks = if signed {
        vec![
            ck("Signed in", true, "The stored credential was opened and accepted"),
            ck("Permissions match", true, &c.scopes.join(", ")),
            ck("Nothing extra granted", true, "No operation beyond the ones you allowed"),
            ck("Synthetic request", true, "Returned the expected test record"),
            ck("Event signature", true, "Verified, and a repeat was ignored"),
        ]
    } else {
        vec![ck("Signed in", false, "The stored credential could not be opened")]
    };
    c.tests.push(ConnTest { at: Some(today), ok: signed, checks });
    if signed {
        c.last_ok = Some(today);
        c.fails = 0;
    }
    c.status = if !signed {
        ConnStatus::Error
    } else if matches!(c.was, ConnStatus::Active | ConnStatus::Degraded) {
        ConnStatus::Active
    } else {
        ConnStatus::Tested
    };
    let n = c.name.clone();
    if signed && cx.d.tenant.made {
        cx.tour.push("ctest");
    }
    cx.audit("Connection tested", &n, if signed { "Passed, simulated" } else { "Failed" });
    Ok(())
}
pub fn provisioned(cx: &mut Cx, id: &str) -> Res<()> {
    if cx.d.tenant.status != TenantStatus::Provisioning {
        return Ok(());
    }
    cx.d.tenant.prov_n += 1;
    if cx.d.tenant.prov_n < rf::PROVISION_STEPS {
        cx.job(JobKind::Provision { tenant: id.into() });
        return Ok(());
    }
    set_status(cx, TenantStatus::ConfigurationRequired);
    if let Some(u) = cx.d.users.iter_mut().find(|u| u.role() == Role::Admin) {
        u.off = false;
    }
    if cx.d.tenant.made {
        cx.tour.push("prov");
    }
    cx.say("Workspace ready. The administrator can sign in.");
    Ok(())
}
