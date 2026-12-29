//! Origination: leads, applications, documents, due diligence, decision and closing.
use crate::cmd::{Cmd, Draft};
use crate::cx::*;
use crate::error::{refuse, AppError, Res};
use crate::h_setup::known_doc;
use crate::store::JobKind;
use mortgage_domain::access::Role;
use mortgage_domain::calc;
use mortgage_domain::calendar::{self as cal, add_months, diff, first_of_month, fmt, fmt_long};
use mortgage_domain::flow;
use mortgage_domain::gates::{self, Stop};
use mortgage_domain::ledger::{cr, dr};
use mortgage_domain::model::*;
use mortgage_domain::money::{frac, usd, usd0, Cents};
use mortgage_domain::reference::{self as rf, STAGES};
use mortgage_domain::{Decimal, NaiveDate};

fn plural(n: usize, w: &str) -> String {
    format!("{n} {w}{}", if n == 1 { "" } else { "s" })
}
fn stage(l: &Loan, n: u8, what: &str) -> Res<()> {
    if l.stage < n {
        refuse(format!("{what} opens at {}.", STAGES[n as usize].to_lowercase()))
    } else {
        Ok(())
    }
}

pub fn result_for(l: &Loan, k: &str) -> String {
    match k {
        "credit" => format!("Score {}. {}.", l.score, plural(l.debts.len(), "open tradeline")),
        "identity" => "Name, date of birth and SSN pattern agree.".into(),
        "employment" => format!("Active at {}.", l.incomes.first().map(|i| i.emp.as_str()).unwrap_or("employer")),
        "assets" => format!("{} verified across {}.", usd0(l.assets.iter().map(|a| a.amt).sum()), plural(l.assets.len(), "account")),
        "transcript" => "Transcript agrees with the W-2.".into(),
        _ => "Zone X. Outside the special flood hazard area.".into(),
    }
}
/// Fields a simulated reading of this document produces.
pub fn read_fields(l: &Loan, kind: &str, today: NaiveDate, ok: bool) -> Vec<Field> {
    let status = if ok { FieldStatus::Confirmed } else { FieldStatus::Review };
    let f =
        |k: &str, label: &str, val: String, p, conf| Field { k: k.into(), label: label.into(), val, p, conf, status, ..Default::default() };
    let inc = l.incomes.first().map(|i| i.mo).unwrap_or(0);
    let emp = l.incomes.first().map(|i| i.emp.clone()).unwrap_or("Specimen Employer Inc.".into());
    let bank = l.assets.first().map(|a| a.amt).unwrap_or(0);
    let n = || l.name.clone();
    let d = |x: i64| fmt(cal::add(today, x));
    match kind {
        "Pay stub" => vec![
            f("employee", "Employee", n(), 1, 97),
            f("employer", "Employer", emp, 1, 97),
            f("period", "Pay period end", d(-9), 1, 95),
            f("income", "Monthly base income", usd(inc), 1, 93),
            f("ytd", "Year-to-date gross", usd(inc * 11), 1, 91),
        ],
        "W-2" => vec![
            f("employee", "Employee", n(), 1, 97),
            f("employer", "Employer", emp, 1, 97),
            f("wages", "Wages, box 1", usd(frac(inc, 117, 10)), 1, 96),
        ],
        "Bank statement" => vec![
            f("holder", "Account holder", n(), 1, 97),
            f("acct", "Account", "•••• 0000".into(), 1, 99),
            f("balance", "Ending balance", usd(bank), 1, 96),
            f("large", "Largest deposit", usd(frac(bank, 6, 100)), 2, 88),
        ],
        "Purchase contract" => vec![
            f("buyer", "Buyer", n(), 1, 97),
            f("price", "Sales price", usd(l.price), 1, 98),
            f("address", "Property address", l.addr.clone(), 1, 95),
            f("closing", "Closing on or before", fmt(l.closing.date.unwrap_or(cal::add(today, 35))), 2, 90),
            f("earnest", "Earnest money", usd(l.earnest), 2, 92),
        ],
        "Photo ID" => {
            vec![f("holder", "Name", n(), 1, 97), f("exp", "Expires", cal::add(today, 900).format("%b %-d, %Y").to_string(), 1, 97)]
        }
        "Borrower authorization" => vec![f("holder", "Signed by", n(), 1, 97), f("date", "Signed on", fmt(l.applied), 1, 97)],
        "Payoff statement" => {
            vec![f("lender", "Payoff to", "Specimen Servicer".into(), 1, 97), f("amt", "Payoff amount", usd(frac(l.amount, 9, 10)), 1, 97)]
        }
        "Appraisal" => vec![f("address", "Property address", l.addr.clone(), 1, 97), f("valuev", "Opinion of value", usd(l.value), 1, 97)],
        "Hazard insurance" => vec![f("ins", "Insured", n(), 1, 97), f("prem", "Yearly premium", usd(l.ins_yr), 1, 97)],
        k if k != "Other" => vec![f("desc", "Received", k.into(), 1, 90)],
        _ => vec![Field { status: FieldStatus::Review, ..f("desc", "Description", "Needs a document type".into(), 1, 40) }],
    }
}
pub fn new_doc(l: &Loan, kind: &str, today: NaiveDate, at: NaiveDate, by: &str, ok: bool) -> Document {
    Document {
        id: uid("D"),
        loan: l.id.clone(),
        kind: kind.into(),
        name: format!("{}.pdf", kind.to_lowercase().replace(' ', "-")),
        pages: rf::doc_pages(kind).unwrap_or(1),
        at: Some(at),
        by: by.into(),
        fields: read_fields(l, kind, today, ok),
        ver: 1,
        hist: vec![],
    }
}
pub fn commitment(l: &Loan, today: NaiveDate, open: bool) -> Title {
    let c = |d: &str, i: &str, n: &str, p: &str| ChainItem { d: d.parse().ok(), i: i.into(), n: n.into(), p: p.into() };
    let mut chain = vec![
        c("2011-04-02", "Warranty deed", "TEST-2011-0001", "Builder Sample to Seller Sample"),
        c("2011-04-02", "Deed of trust", "TEST-2011-0002", "Seller Sample to Specimen Servicer"),
    ];
    let e = |id: &str, t: &str, k: &str| TitleExc {
        id: id.into(),
        text: t.into(),
        kind: k.into(),
        status: ExcStatus::Accepted,
        ..Default::default()
    };
    let mut exc = vec![
        e("E2", "Utility easement along the rear 10 feet", "Easement"),
        e("E3", "Covenants and restrictions of record", "Restriction"),
    ];
    if open {
        exc.insert(
            0,
            TitleExc {
                curative: true,
                status: ExcStatus::Open,
                ..e("E1", "2011 deed of trust has no recorded release", "Unreleased mortgage")
            },
        );
    } else {
        chain.push(c("2019-08-14", "Release", "TEST-2019-0044", "Specimen Servicer to Seller Sample"));
    }
    Title {
        status: if open { TitleStatus::Commitment } else { TitleStatus::Clear },
        ordered: Some(cal::add(today, -8)),
        agent: "Specimen Title Agency".into(),
        vesting: if l.purpose == Purpose::Purchase { "Seller Sample, a single person".into() } else { l.name.clone() },
        legal: "Lot 7, Block 0, Synthetic Addition, a plat of record in Test County".into(),
        eff: Some(cal::add(today, -5)),
        chain,
        reqs: vec![
            TitleReq { id: "R1".into(), text: "Execute and record the deed and the deed of trust".into(), ..Default::default() },
            TitleReq {
                id: "R2".into(),
                text: "Pay taxes due through closing".into(),
                status: if open { ReqStatus::Open } else { ReqStatus::Cleared },
                ev: String::new(),
            },
        ],
        exc,
    }
}
pub fn standard_conditions(p: &Params) -> Vec<Condition> {
    p.conds.iter().map(|c| Condition { id: uid("C"), cat: c.cat, text: c.text.clone(), ..Default::default() }).collect()
}
pub fn trailing() -> Vec<Trailing> {
    ["Recorded deed of trust", "Final title policy"].map(|n| Trailing { n: n.into(), rec: None }).to_vec()
}
/// Build the servicing account from a funded loan.
pub fn first_payment(funded: NaiveDate) -> NaiveDate {
    add_months(first_of_month(funded), 2)
}
pub fn opening_escrow(l: &Loan) -> Cents {
    frac(l.tax_yr + l.ins_yr, 1, 12) * 3
}

fn new_case(cx: &mut Cx, c: LegalCase, text: String) -> String {
    let id = uid("LC");
    let on = c.loan.clone().or(c.acct.clone()).unwrap_or_default();
    let kind = c.kind.clone();
    let e = cx.ev(text);
    cx.d.cases.insert(0, LegalCase { id: id.clone(), at: Some(cx.today), events: vec![e], ..c });
    cx.audit_ref("Legal matter opened", &id, kind, &on);
    id
}

fn submit(cx: &mut Cx, d: Draft) -> Res<()> {
    let v = pos(&d.value)?;
    let amt = pos(&d.amount)?;
    if amt > v {
        return refuse("The loan amount is more than the property value.");
    }
    text(&d.name, "the borrower’s name")?;
    text(&d.addr, "the property address")?;
    text(&d.emp, "the employer")?;
    if d.consent.is_empty() {
        return refuse("Record the borrower’s authorization first.");
    }
    let opt = |s: &str| if s.trim().is_empty() { Ok(0) } else { cents(s) };
    let (inc, inc2, debts, assets) = (pos(&d.inc)?, opt(&d.inc2)?, opt(&d.card)?, opt(&d.ass)?);
    let (tax, ins, hoa) = (opt(&d.tax)?, opt(&d.ins)?, opt(&d.hoa)?);
    let states = &cx.d.tenant.states;
    if !states.contains(&d.state) {
        return refuse(format!("This organization isn’t licensed in {}.", d.state));
    }
    let lic = cx.me.lics.iter().find(|x| x.state == d.state);
    let must = cx.me.role() == Role::Lo && (cx.d.tenant.params.lic_need || !cx.me.lics.is_empty());
    if must && !lic.is_some_and(|x| x.exp.is_some_and(|e| e >= cx.today)) {
        return refuse(format!("You have no current license for {}. An administrator can add it.", d.state));
    }
    let p =
        cx.d.tenant
            .products
            .iter()
            .find(|p| p.on && p.n == d.product)
            .cloned()
            .ok_or_else(|| AppError::Refused("Choose a product this tenant offers.".into()))?;
    if !matches!(p.purpose.as_str(), "" | "all") && p.purpose != d.purpose.label() {
        return refuse(format!("{} is for {} loans only.", p.n, p.purpose.to_lowercase()));
    }
    if !p.states.is_empty() && !p.states.contains(&d.state) {
        return refuse(format!("{} isn’t offered in {}.", p.n, d.state));
    }
    if amt < p.min || (p.max > 0 && amt > p.max) {
        let most = if p.max > 0 { format!(" to {}", usd0(p.max)) } else { " and up".into() };
        return refuse(format!("{} is for loans of {}{most}.", p.n, usd0(p.min)));
    }
    let x = cx.d.tenant.params.clone();
    let pre = if !x.prefix.is_empty() {
        x.prefix.clone()
    } else if cx.d.tenant.id == "alder" {
        "AF".to_string()
    } else {
        cx.d.tenant.id.chars().take(2).collect::<String>().to_uppercase()
    };
    let n =
        cx.d.loans
            .iter()
            .filter_map(|l| l.id.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<u32>().ok())
            .max()
            .unwrap_or(1000)
            .max(1000)
            + 1;
    let id = format!("{pre}{n}");
    let mut incomes = vec![Income { kind: "Base salary".into(), emp: d.emp.clone(), mo: inc, used: true }];
    if inc2 > 0 {
        incomes.push(Income { kind: "Other".into(), emp: d.emp.clone(), mo: inc2, used: true });
    }
    let l = Loan {
        id: id.clone(),
        name: d.name.trim().into(),
        co: Some(d.co.trim().to_string()).filter(|s| !s.is_empty()),
        email: d.email,
        purpose: d.purpose,
        product: p.n,
        occ: d.occ,
        ptype: d.ptype,
        addr: d.addr,
        city: d.city,
        state: d.state,
        zip: d.zip,
        value: v,
        price: if d.purpose == Purpose::Purchase { v } else { 0 },
        amount: amt,
        rate: p.base,
        term: p.term,
        tax_yr: if tax > 0 { tax } else { calc::yearly_estimate(v, x.tax_pct) },
        ins_yr: if ins > 0 { ins } else { calc::yearly_estimate(v, x.ins_pct) },
        hoa_mo: hoa,
        score: d.score.trim().parse().unwrap_or(0),
        applied: cx.today,
        lo: cx.me.id.clone(),
        incomes,
        debts: if debts > 0 {
            vec![Debt { n: "Stated debts".into(), kind: "Stated".into(), mo: debts, ..Default::default() }]
        } else {
            vec![]
        },
        assets: vec![Asset { n: "Stated accounts".into(), amt: assets }],
        decl: Declarations { primary: d.d1, bk: d.d2.clone(), suit: d.d3 },
        consent: true,
        flow: cx.d.tenant.flows.last().map(|f| f.v).unwrap_or(0),
        branch: cx.me.branch.clone(),
        ..Default::default()
    };
    let (name, purpose) = (l.name.clone(), l.purpose.label());
    cx.d.loans.push(l);
    if d.d2 == "Yes" {
        new_case(
            cx,
            LegalCase {
                loan: Some(id.clone()),
                kind: "Bankruptcy".into(),
                who: name.clone(),
                basis: vec![("Source".into(), "Borrower declaration".into())],
                ..Default::default()
            },
            "Opened from the application declarations".into(),
        );
    }
    if let Some(ld) = d.lead {
        if let Some(x) = cx.d.leads.iter_mut().find(|x| x.id == ld) {
            x.status = "Converted".into();
            x.loan = Some(id.clone());
        }
    }
    cx.tour.push("app");
    cx.audit("Application submitted", &id, format!("{purpose}, {}", usd0(amt)));
    cx.notify(format!("New application from {name}"), format!("loan-{id}"));
    cx.say(format!("Application {id} created. Its first tasks are assigned."));
    cx.to(format!("loan-{id}"));
    Ok(())
}

pub fn ingest(cx: &mut Cx, loan: &str, types: Vec<String>, names: Vec<String>, by: String) -> Res<()> {
    let l = cx.loan(loan)?.clone();
    let mut hit = false;
    for (i, ty) in types.iter().enumerate() {
        let mut n = new_doc(&l, ty, cx.today, cx.today, &by, false);
        if let Some(name) = names.get(i) {
            n.name = name.clone();
        }
        let old = if ty == "Other" { None } else { cx.d.docs.iter().position(|d| d.loan == loan && d.kind == *ty) };
        if let Some(o) = old {
            // A confirmed value is never replaced by a new reading.
            let o = cx.d.docs.remove(o);
            for f in &mut n.fields {
                if let Some(c) = o.fields.iter().find(|x| x.k == f.k && x.status == FieldStatus::Confirmed) {
                    *f = c.clone();
                }
            }
            n.ver = o.ver + 1;
            n.hist = o.hist;
        } else if ty == "Pay stub" {
            let mo = l.incomes.first().map(|i| i.mo).unwrap_or(0);
            if let Some(f) = n.fields.iter_mut().find(|f| f.k == "income") {
                f.app = Some(usd(mo));
                f.val = usd(frac(mo, 97, 10_000) * 100);
                f.status = FieldStatus::Conflict;
                hit = true;
            }
        }
        cx.d.docs.push(n);
    }
    cx.tour.push("upload");
    cx.audit("Documents read", loan, format!("{}, simulated extraction", plural(types.len(), "document")));
    if hit {
        cx.notify(format!("Pay stub income differs from the application on {loan}"), format!("loan-{loan}-documents"));
    }
    cx.say(if hit { "Documents read. One field conflicts with the application." } else { "Documents read." });
    Ok(())
}

fn field<'b>(cx: &'b mut Cx, l: &str, d: &str, f: &str) -> Res<&'b mut Field> {
    cx.d.docs.iter_mut().find(|x| x.id == d && x.loan == l).and_then(|x| x.fields.iter_mut().find(|x| x.k == f)).ok_or(AppError::NotFound)
}
fn cond<'b>(cx: &'b mut Cx, id: &str, c: &str) -> Res<&'b mut Condition> {
    cx.live(id)?.conds.iter_mut().find(|x| x.id == c).ok_or(AppError::NotFound)
}

pub fn run(cx: &mut Cx, cmd: Cmd) -> Res<()> {
    use Cmd::*;
    let today = cx.today;
    let me = cx.me.name.clone();
    match cmd {
        TaskDone { id } => {
            let now = cx.now.clone();
            let t = cx.d.tasks.iter_mut().find(|t| t.id == id).ok_or(AppError::NotFound)?;
            if t.key.is_some() {
                let h = t.href.clone();
                cx.to(h);
                cx.say("This task closes by itself when the work is done. Opening it.");
                return Ok(());
            }
            t.done = Some(now);
            t.done_by = me;
            let (r, ti) = (t.reference.clone(), t.title.clone());
            cx.audit("Task completed", &r, ti);
            cx.say("Task done.");
        }
        Take { id } => {
            let u = cx.me.id.clone();
            let t = cx.d.tasks.iter_mut().find(|t| t.id == id).ok_or(AppError::NotFound)?;
            t.owner = Some(u);
            let (r, ti) = (t.reference.clone(), t.title.clone());
            cx.audit("Task taken", &r, ti);
            cx.say("It’s yours.");
        }
        NewTask { title, loan, owner, due } => {
            let title = text(&title, "what needs to happen")?.to_string();
            let who = cx.loan(&loan)?.name.clone();
            let role = cx.d.users.iter().find(|u| u.id == owner && !u.off && u.role().is_staff()).ok_or(AppError::NotFound)?.role();
            let due = date(&due)?;
            cx.manual_task(&title, format!("loan-{loan}"), &loan, who, role, diff(today, due));
            if let Some(t) = cx.d.tasks.last_mut() {
                t.owner = Some(owner);
            }
            cx.audit("Task created", &loan, title);
            cx.say("Task added.");
        }
        ReadAll {} => cx.d.notes.iter_mut().for_each(|n| n.read = true),
        NewLead { name, phone, purpose, value, src } => {
            let l = Lead {
                id: uid("LD"),
                name: text(&name, "a name")?.into(),
                phone,
                purpose,
                value: pos(&value)?,
                src,
                status: "New".into(),
                next: Some(today),
                at: Some(today),
                ..Default::default()
            };
            cx.audit("Lead added", &l.id, l.name.clone());
            cx.to(format!("lead-{}", l.id));
            cx.d.leads.insert(0, l);
        }
        Prequal { id, inc, debt, down, score } => {
            let (inc, debt, down) = (pos(&inc)?, cents(&debt)?, cents(&down)?);
            let l = cx.d.leads.iter_mut().find(|l| l.id == id).ok_or(AppError::NotFound)?;
            let amt = l.value - down;
            if amt <= 0 {
                return refuse("The down payment covers the whole price.");
            }
            let pay = calc::payment(amt, Decimal::new(65, 1), 360) + frac(l.value, 16, 12_000);
            l.pq = Some(mortgage_domain::model::Prequal {
                inc,
                debt,
                down,
                score: score.parse().unwrap_or(0),
                pay,
                dti: mortgage_domain::money::percent(pay + debt, inc),
                ltv: mortgage_domain::money::percent(amt, l.value),
            });
            if matches!(l.status.as_str(), "New" | "Contacted") {
                l.status = "Prequalified".into();
            }
            cx.audit("Prequalification estimated", &id, "");
        }
        LeadLog { id, x, status, next } => {
            let m = cx.msg(text(&x, "a note")?);
            let next = date(&next)?;
            let l = cx.d.leads.iter_mut().find(|l| l.id == id).ok_or(AppError::NotFound)?;
            l.log.insert(0, m);
            l.status = status.clone();
            l.next = Some(next);
            cx.audit("Lead contacted", &id, status);
            cx.say("Saved.");
        }
        SubmitApp { draft } => submit(cx, *draft)?,

        Advance { id } => {
            let pol = cx.pol.clone();
            if let Err(s) = gates::can_advance(cx.file(&id)?, &pol.get()) {
                return refuse(match s {
                    Stop::Hold(k) => format!("A {} hold stops this loan.", k.to_lowercase()),
                    Stop::Closed => "This file can’t move further.".into(),
                    Stop::Missing(n) => format!("{} left before this loan can move.", plural(n, "thing")),
                });
            }
            let p = pol.get();
            let l = cx.loan(&id)?;
            let from = flow::name(l.stage, l.sub.as_deref(), p.flow(l));
            let (s, sub) = gates::next(l, &p);
            if s == 6 && l.stage == 5 {
                l.post.trailing = trailing();
            }
            (l.stage, l.sub) = (s, sub);
            let (to, name) = (flow::name(s, l.sub.as_deref(), p.flow(l)), l.name.clone());
            cx.audit("Stage changed", &id, format!("{from} to {to}"));
            cx.notify(format!("{name} moved to {}", to.to_lowercase()), format!("loan-{id}"));
            cx.say(format!("Moved to {}. New tasks are assigned.", to.to_lowercase()));
        }
        SendBack { id, reason } => {
            let r = why(&reason)?.to_string();
            let pol = cx.pol.clone();
            let p = pol.get();
            let l = cx.live(&id)?;
            let from = flow::name(l.stage, l.sub.as_deref(), p.flow(l));
            if l.sub.is_none() {
                if l.stage == 0 || l.stage > 4 {
                    return refuse("A loan can go back until its closing starts.");
                }
                l.stage -= 1;
            } else if l.stage > 4 {
                return refuse("A loan can go back until its closing starts.");
            }
            l.sub = None;
            // Anything decided on the old facts is decided again.
            if l.stage <= 2 {
                l.decision = None;
                l.aus = None;
            }
            let (to, name) = (flow::name(l.stage, None, None), l.name.clone());
            cx.audit("Sent back a stage", &id, format!("{from} to {to}: {r}"));
            cx.notify(format!("{name} went back to {}", to.to_lowercase()), format!("loan-{id}"));
            cx.say(format!("Back in {}.", to.to_lowercase()));
        }
        StepDone { id, s, reason } => {
            let r = why(&reason)?.to_string();
            let g = gates::current(cx.file(&id)?, &cx.pol.get()).into_iter().find(|g| g.own && g.k == s).ok_or(AppError::NotFound)?;
            if !cx.me.has(g.role) {
                return refuse(format!("This step belongs to the {}.", g.role.label().to_lowercase()));
            }
            if g.ok {
                return refuse("This step is already done.");
            }
            let m = cx.mark(&r);
            cx.live(&id)?.steps.insert(s.trim_start_matches("c.").into(), m);
            cx.audit("Step completed", &id, format!("{}: {r}", g.label));
        }
        Withdraw { id, reason } => {
            let r = why(&reason)?;
            let l = cx.live(&id)?;
            if l.stage > 5 {
                return refuse("A funded loan can’t be withdrawn.");
            }
            l.closed = Some("Withdrawn by applicant".into());
            cx.audit("Application withdrawn", &id, r);
            cx.say("File closed.");
        }
        Hold { id, kind, reason } => {
            why(&reason)?;
            cx.live(&id)?;
            cx.hold(&id, &kind, reason.trim())?;
            cx.say("Hold placed. The loan is stopped.");
        }
        Release { id, h, reason } => {
            let r = why(&reason)?;
            let m = cx.mark(r);
            let l = cx.loan(&id)?;
            let x = l.holds.iter_mut().find(|x| x.id == h && x.released.is_none()).ok_or(AppError::NotFound)?;
            x.released = Some(m);
            let k = x.kind.clone();
            cx.audit("Hold released", &id, format!("{k}: {r}"));
            cx.say("Hold released.");
        }
        Note { id, x } => {
            cx.loan(&id)?;
            let t = text(&x, "a note")?;
            cx.audit("Note", &id, t);
        }
        Exported { id } => cx.audit("Data exported", &id, "Copied to the clipboard"),
        Msg { id, x } => {
            let m = cx.msg(text(&x, "a message")?);
            let borrower = cx.me.role() == Role::Borrower;
            if borrower && cx.me.loan.as_deref() != Some(&id) {
                return Err(AppError::NotFound);
            }
            let l = cx.loan(&id)?;
            l.msgs.insert(0, m);
            let n = l.name.clone();
            cx.audit("Message sent", &id, "");
            if borrower {
                cx.notify(format!("Message from {n}"), format!("loan-{id}-borrowers"));
            }
            cx.say("Sent.");
        }
        Consent { id, reason } => {
            let r = why(&reason)?;
            cx.live(&id)?.consent = true;
            cx.audit("Authorization recorded", &id, r);
        }
        App { id, email, co, addr, city, state, zip, ptype, occ, value, amount } => {
            let (v, a) = (pos(&value)?, pos(&amount)?);
            if a > v {
                return refuse("The loan amount is more than the value.");
            }
            text(&addr, "the property address")?;
            let states = cx.d.tenant.states.clone();
            let l = cx.live(&id)?;
            if l.stage >= 5 {
                return refuse("The closing package is out, so this is locked.");
            }
            if state != l.state && !states.contains(&state) {
                return refuse(format!("This organization isn’t licensed in {state}."));
            }
            let ch = a != l.amount || v != l.value;
            l.email = email;
            l.co = Some(co.trim().to_string()).filter(|s| !s.is_empty());
            l.addr = addr;
            l.city = city;
            l.state = state;
            l.zip = zip;
            l.ptype = ptype;
            l.occ = occ;
            if ch {
                if l.purpose == Purpose::Purchase {
                    l.price = v;
                }
                l.value = v;
                l.amount = a;
                l.aus = None;
                if l.last_disc(DiscKind::LE).is_some() {
                    l.recheck = Some("Loan amount or value changed".into());
                }
            }
            let re = ch && l.recheck.is_some();
            cx.audit("Application edited", &id, if ch { "Terms changed" } else { "" });
            cx.say(if re { "Saved. Check whether a revised Loan Estimate is needed." } else { "Saved." });
        }
        Inc { id, i, mo } => {
            let v = cents(&mo)?;
            let l = cx.live(&id)?;
            let x = l.incomes.get_mut(i).ok_or(AppError::NotFound)?;
            let o = std::mem::replace(&mut x.mo, v);
            l.aus = None;
            cx.audit("Income changed", &id, format!("{} to {}", usd(o), usd(v)));
            cx.say("Ratios updated.");
        }
        IncUse { id, i } => {
            let l = cx.live(&id)?;
            let x = l.incomes.get_mut(i).ok_or(AppError::NotFound)?;
            x.used = !x.used;
            let (u, k) = (x.used, x.kind.clone());
            l.aus = None;
            cx.audit(if u { "Income included" } else { "Income excluded" }, &id, k);
        }
        IncAdd { id, kind, mo } => {
            let v = pos(&mo)?;
            let l = cx.live(&id)?;
            l.incomes.push(Income { kind: kind.clone(), emp: "Stated".into(), mo: v, used: true });
            l.aus = None;
            cx.audit("Income added", &id, format!("{kind} {}", usd(v)));
        }
        DebtO { id, i } => {
            let l = cx.live(&id)?;
            let x = l.debts.get_mut(i).ok_or(AppError::NotFound)?;
            x.omit = !x.omit;
            let (o, n) = (x.omit, x.n.clone());
            l.aus = None;
            cx.audit(if o { "Debt omitted" } else { "Debt counted" }, &id, n);
        }
        LockReq { id, days, pts } => {
            let (days, pts): (i64, Decimal) = (
                days.parse().filter(|d| (1..=120).contains(d)).ok_or_else(|| AppError::Refused("Choose a lock period.".into()))?,
                pts.parse().unwrap_or_default(),
            );
            let t = cx.d.tenant.clone();
            let e = cx.ev("");
            let req = cx.me.id.clone();
            let l = cx.live(&id)?;
            if l.stage > 5 {
                return refuse("This loan has funded.");
            }
            if l.lock.status == LockStatus::Locked && l.lock.expires.is_some_and(|x| x >= today) {
                return refuse("This loan is already locked.");
            }
            let r = calc::quote(l, &t, days, pts).rate;
            l.lock = mortgage_domain::model::Lock {
                status: LockStatus::Requested,
                rate: r,
                days,
                by: me,
                req,
                log: vec![Event { x: format!("Requested {r:.3}%"), ..e }],
                ..Default::default()
            };
            cx.audit("Lock requested", &id, format!("{r:.3}% for {days} days"));
        }
        LockOk { id } => {
            let e = cx.ev("");
            let (u, two) = (cx.me.id.clone(), cx.d.tenant.params.lock_two);
            let l = cx.live(&id)?;
            if l.lock.status != LockStatus::Requested {
                return refuse("There is no lock request to confirm.");
            }
            if two && l.lock.req == u {
                return refuse("Someone other than the requester must confirm this lock.");
            }
            let x = cal::add(today, l.lock.days);
            l.lock.status = LockStatus::Locked;
            l.lock.at = Some(today);
            l.lock.expires = Some(x);
            l.lock.log.push(Event { x: format!("Locked to {}", fmt(x)), ..e });
            if l.rate != l.lock.rate {
                l.rate = l.lock.rate;
                l.aus = None;
                if l.last_disc(DiscKind::LE).is_some() {
                    l.recheck = Some("Rate was locked".into());
                }
            }
            let r = l.lock.rate;
            cx.audit("Rate locked", &id, format!("{r:.3}% to {x}"));
            cx.say(format!("Locked to {}.", fmt(x)));
        }
        LockExt { id } => {
            let e = cx.ev("");
            let l = cx.live(&id)?;
            if l.lock.status != LockStatus::Locked || l.stage > 5 {
                return refuse("There is no lock to extend.");
            }
            let x = cal::add(l.lock.expires.unwrap_or(today).max(today), 7);
            l.lock.expires = Some(x);
            l.lock.log.push(Event { x: format!("Extended to {}", fmt(x)), ..e });
            cx.audit("Lock extended", &id, format!("to {x}"));
            cx.say(format!("Extended to {}.", fmt(x)));
        }

        DocReq { id } => {
            let pol = cx.pol.clone();
            let m = cx.file(&id)?.missing(&pol.get()).join(", ");
            if m.is_empty() {
                return refuse("Nothing is missing.");
            }
            let l = cx.live(&id)?.clone();
            let g = cx.msg(&cx.letter("Missing documents request", &l, &format!("Please upload: {m}.")));
            cx.live(&id)?.msgs.insert(0, g);
            cx.audit("Documents requested", &id, m);
            cx.say("Request sent to the borrower portal.");
        }
        Ingest { id, types, names } => {
            cx.live(&id)?;
            if types.is_empty() || types.len() > 50 || types.iter().any(|k| !known_doc(&cx.d.tenant, k)) {
                return refuse("Choose between 1 and 50 documents.");
            }
            cx.job(JobKind::Ingest { loan: id, types, names, by: me });
        }
        Resolve { l, d, f, pick } => {
            let x = field(cx, &l, &d, &f)?;
            if x.status != FieldStatus::Conflict {
                return refuse("This conflict was already resolved.");
            }
            let (val, app, label, page) = (x.val.clone(), x.app.clone().unwrap_or_default(), x.label.clone(), x.p);
            let use_doc = pick == "doc";
            x.status = FieldStatus::Confirmed;
            x.dec = pick;
            x.by = format!("{} by {me}", if use_doc { "Document value used" } else { "Application value kept" });
            if use_doc {
                let doc = cx.d.docs.iter().find(|x| x.id == d).map(|x| x.name.clone()).unwrap_or_default();
                let ln = cx.live(&l)?;
                match f.as_str() {
                    "income" => {
                        let v = pos(&val)?;
                        if let Some(i) = ln.incomes.first_mut() {
                            i.mo = v;
                        }
                        ln.income_src = format!("{doc} page {page}");
                    }
                    "price" => ln.price = pos(&val)?,
                    "address" => ln.addr = val.clone(),
                    "balance" => {
                        let v = cents(&val)?;
                        if let Some(a) = ln.assets.first_mut() {
                            a.amt = v;
                        }
                    }
                    _ => {}
                }
                ln.aus = None;
            }
            cx.tour.push("conflict");
            cx.audit(
                "Field conflict resolved",
                &l,
                if use_doc { format!("{label}: document {val}") } else { format!("{label}: application {app}") },
            );
            cx.say("Resolved. The choice and its source are recorded.");
        }
        Fedit { l, d, f, val } => {
            let v = text(&val, "a value")?.to_string();
            let at = cx.now.clone();
            let x = field(cx, &l, &d, &f)?;
            if x.status == FieldStatus::Conflict {
                return refuse("Choose which value to use.");
            }
            let old = std::mem::replace(&mut x.val, v.clone());
            x.status = FieldStatus::Confirmed;
            x.by = me.clone();
            let label = x.label.clone();
            if old != v {
                if let Some(doc) = cx.d.docs.iter_mut().find(|x| x.id == d) {
                    doc.hist.push(FieldEdit { k: f, from: old, to: v, by: me, at });
                }
            }
            cx.audit("Field confirmed", &l, label);
        }
        ConfAll { l, d } => {
            let x = cx.d.docs.iter_mut().find(|x| x.id == d && x.loan == l).ok_or(AppError::NotFound)?;
            for f in x.fields.iter_mut().filter(|f| f.status == FieldStatus::Review) {
                f.status = FieldStatus::Confirmed;
                f.by = me.clone();
            }
            let k = x.kind.clone();
            cx.audit("Fields confirmed", &l, k);
        }
        Retype { l, d, v } => {
            if !known_doc(&cx.d.tenant, &v) {
                return Err(AppError::NotFound);
            }
            let pages = rf::doc_pages(&v).unwrap_or(1);
            let ln = cx.live(&l)?.clone();
            let x = cx.d.docs.iter_mut().find(|x| x.id == d && x.loan == l).ok_or(AppError::NotFound)?;
            x.kind = v.clone();
            x.pages = pages;
            x.fields = read_fields(&ln, &v, today, false);
            cx.audit("Document retyped", &l, v);
        }

        Order { id, k } => {
            let v = rf::CHECKS.iter().find(|c| c.0 == k).ok_or(AppError::NotFound)?;
            if !cx.live(&id)?.consent {
                return refuse("Record the borrower’s authorization first.");
            }
            let op = match v.0 {
                "credit" => "Tri-merge report",
                "identity" => "Identity match",
                "employment" => "Employment check",
                "assets" => "Asset report",
                "transcript" => "Transcript request",
                _ => "Determination",
            };
            let Some(prov) = cx.call(v.2, op, &format!("Loan {id}"))? else { return refuse(no_conn(v.2)) };
            cx.loan(&id)?
                .verifs
                .insert(k.clone(), Verif { status: VerifStatus::Ordered, at: Some(today), prov: prov.clone(), ..Default::default() });
            cx.audit("Verification ordered", &id, format!("{}, {prov}", v.1));
            cx.job(JobKind::Verify { loan: id, check: k });
        }
        Manual { id, k, reason } => {
            let r = why(&reason)?;
            if !rf::CHECKS.iter().any(|c| c.0 == k) {
                return Err(AppError::NotFound);
            }
            let x = cx.day(60);
            let l = cx.live(&id)?;
            l.verifs.insert(
                k.clone(),
                Verif { status: VerifStatus::Complete, at: Some(today), prov: format!("Entered by {me}"), result: r.into(), exp: Some(x) },
            );
            cx.audit("Verification entered by hand", &id, format!("{k}: {r}"));
        }
        Accept { id, k, reason } => {
            let r = why(&reason)?;
            let v = cx.live(&id)?.verifs.get_mut(&k).filter(|v| v.status == VerifStatus::Review).ok_or(AppError::NotFound)?;
            v.status = VerifStatus::Complete;
            v.result = format!("{} Resolved: {r}", v.result);
            cx.audit("Verification accepted", &id, r);
        }
        ApOrder { id } => {
            if cx.live(&id)?.appraisal.status != AppraisalStatus::None {
                return refuse("The appraisal is already ordered.");
            }
            let Some(p) = cx.call("Appraisal", "Order", &format!("Loan {id}"))? else { return refuse(no_conn("Appraisal")) };
            cx.loan(&id)?.appraisal = Appraisal {
                status: AppraisalStatus::Ordered,
                ordered: Some(today),
                by: "Specimen Valuations".into(),
                ..Default::default()
            };
            cx.audit("Appraisal ordered", &id, p);
        }
        ApRecv { id } => {
            let l = cx.live(&id)?;
            if l.appraisal.status != AppraisalStatus::Ordered {
                return refuse("No report is expected.");
            }
            l.appraisal.status = AppraisalStatus::Received;
            l.appraisal.value = l.value;
            l.appraisal.recv = Some(today);
            cx.audit("Appraisal received", &id, "Simulated");
        }
        ApOk { id } => {
            let l = cx.live(&id)?;
            if l.appraisal.status != AppraisalStatus::Received {
                return refuse("There is no report to review.");
            }
            l.appraisal.status = AppraisalStatus::Reviewed;
            let v = l.appraisal.value;
            cx.audit("Appraisal accepted", &id, usd0(v));
        }
        Rov { id, reason } => {
            let r = why(&reason)?;
            let l = cx.live(&id)?;
            if l.appraisal.status != AppraisalStatus::Received {
                return refuse("There is no report to question.");
            }
            l.appraisal.rov = r.into();
            l.appraisal.status = AppraisalStatus::Ordered;
            cx.audit("Reconsideration requested", &id, r);
        }
        Chk { id, n } => {
            let l = cx.live(&id)?;
            if l.checks.iter().any(|c| c.n == n) {
                return refuse("That is already on the list.");
            }
            l.checks.push(PropCheck { n: n.clone(), res: None });
            cx.audit("Inspection added", &id, n);
        }
        ChkRes { id, n, r } => {
            let l = cx.live(&id)?;
            l.checks.iter_mut().find(|c| c.n == n).ok_or(AppError::NotFound)?.res = Some(r.clone());
            if r != "Clear" {
                l.conds.push(Condition { id: uid("C"), text: format!("Resolve the issue found by: {n}"), ..Default::default() });
            }
            cx.audit("Inspection result", &id, format!("{n}: {r}"));
        }

        TOrder { id } => {
            if cx.live(&id)?.title.status != TitleStatus::None {
                return refuse("Title is already ordered.");
            }
            let c = cx.call("Title and public records", "Title search", &format!("Loan {id}"))?;
            cx.loan(&id)?.title =
                Title { status: TitleStatus::Ordered, ordered: Some(today), agent: "Specimen Title Agency".into(), ..Default::default() };
            cx.audit("Title ordered", &id, c.unwrap_or("By email to the agent".into()));
        }
        TRecv { id } => {
            let l = cx.live(&id)?;
            if l.title.status != TitleStatus::Ordered {
                return refuse("No commitment is expected.");
            }
            l.title = commitment(l, today, true);
            let n = l.name.clone();
            cx.audit("Title commitment received", &id, "Simulated");
            cx.notify(format!("Title commitment is back for {n}"), format!("loan-{id}-title"));
        }
        TReq { id, r, reason } => {
            let w = why(&reason)?;
            let x = cx.live(&id)?.title.reqs.iter_mut().find(|x| x.id == r).ok_or(AppError::NotFound)?;
            x.status = ReqStatus::Cleared;
            x.ev = w.into();
            cx.audit("Title requirement met", &id, w);
        }
        TAsk { id, x } => {
            cx.live(&id)?.title.exc.iter_mut().find(|e| e.id == x).ok_or(AppError::NotFound)?.asked = Some(today);
            cx.audit("Curative request sent", &id, "Title agent");
            cx.say("Sent. Act as the title agent to answer it in their portal.");
        }
        TClear { id, x, reason } => {
            let w = why(&reason)?;
            let t = &mut cx.live(&id)?.title;
            let e = t.exc.iter_mut().find(|e| e.id == x && e.status == ExcStatus::Open).ok_or(AppError::NotFound)?;
            e.status = ExcStatus::Cleared;
            e.ev = w.into();
            let k = e.kind.clone();
            if !t.exc.iter().any(|e| e.curative && e.status == ExcStatus::Open) {
                t.status = TitleStatus::Clear;
            }
            cx.audit("Title exception cleared", &id, format!("{k}: {w}"));
            cx.say("Cleared.");
        }
        TAdd { id, text: t, kind } => {
            let t = text(&t, "the exception")?.to_string();
            let cu = kind != "Easement";
            let l = cx.live(&id)?;
            if matches!(l.title.status, TitleStatus::None | TitleStatus::Ordered) {
                return refuse("Wait for the commitment first.");
            }
            l.title.exc.push(TitleExc {
                id: uid("E"),
                text: t,
                kind: kind.clone(),
                curative: cu,
                status: if cu { ExcStatus::Open } else { ExcStatus::Accepted },
                ..Default::default()
            });
            if cu {
                l.title.status = TitleStatus::Commitment;
            }
            cx.audit("Title exception added", &id, kind);
        }
        BkSearch { id } => {
            cx.live(&id)?;
            let f = "Bankruptcy and court records";
            if cx.call(f, "Party search", &format!("Loan {id}"))?.is_none() {
                return refuse(no_conn(f));
            }
            cx.audit("Party search run", &id, "No new possible matches, simulated");
            cx.say("Search finished. No new possible matches.");
        }

        FrHold { id } => {
            let a = cx.d.alerts.iter().find(|a| a.id == id).cloned().ok_or(AppError::NotFound)?;
            cx.live(&a.loan)?;
            cx.hold(&a.loan, "Fraud", &format!("{} signal under review", a.kind))?;
            cx.say("Hold placed.");
        }
        FrClose { id, s, reason } => {
            let r = why(&reason)?.to_string();
            if s == AlertStatus::Open {
                return Err(AppError::NotFound);
            }
            let a = cx.d.alerts.iter_mut().find(|a| a.id == id && a.status == AlertStatus::Open).ok_or(AppError::NotFound)?;
            a.status = s;
            a.log.push(format!("{me}: {r}"));
            let loan = a.loan.clone();
            let bad = s == AlertStatus::Confirmed;
            cx.audit(if bad { "Fraud signal confirmed" } else { "Fraud signal explained" }, &loan, r.clone());
            if bad {
                let l = cx.loan(&loan)?;
                let (held, who) = (l.on_hold(), l.name.clone());
                if !held {
                    cx.hold(&loan, "Fraud", &format!("Confirmed: {r}"))?;
                }
                new_case(
                    cx,
                    LegalCase {
                        loan: Some(loan),
                        kind: "Fraud referral".into(),
                        who,
                        status: CaseStatus::Verified,
                        basis: vec![("Opened by".into(), me)],
                        ..Default::default()
                    },
                    r,
                );
            }
        }
        Case { kind, on, chapter, no, why: w } => {
            let w = why(&w)?.to_string();
            let id = on.split(' ').next().unwrap_or_default().to_string();
            let (loan, acct, who) = if let Some(l) = cx.d.loans.iter().find(|l| l.id == id) {
                (Some(id), None, l.name.clone())
            } else if let Some(a) = cx.d.accts.iter().find(|a| a.id == id && cx.me.sees_servicing()) {
                (None, Some(id), a.name.clone())
            } else {
                return Err(AppError::NotFound);
            };
            let bk = kind == "Bankruptcy";
            let c = new_case(
                cx,
                LegalCase {
                    loan,
                    acct,
                    who,
                    chapter: if bk { chapter } else { String::new() },
                    no,
                    kind,
                    status: if bk { CaseStatus::Potential } else { CaseStatus::Verified },
                    basis: vec![("Source".into(), format!("Opened by {me}"))],
                    ..Default::default()
                },
                w,
            );
            cx.to(format!("case-{c}"));
        }
        CaseHold { id, reason } => {
            let r = why(&reason)?.to_string();
            let e = cx.ev(format!("Hold placed: {r}"));
            let c = cx.d.cases.iter_mut().find(|c| c.id == id).ok_or(AppError::NotFound)?;
            let l = c.loan.clone().ok_or(AppError::NotFound)?;
            let k = if c.kind == "Bankruptcy" { "Bankruptcy" } else { "Legal" };
            c.events.push(e);
            cx.hold(&l, k, &r)?;
        }
        CaseSet { id, s, reason } => {
            let r = why(&reason)?.to_string();
            let label = match s {
                CaseStatus::Potential => return Err(AppError::NotFound),
                CaseStatus::Verified => "Verified",
                CaseStatus::NotMatch => "Not our borrower",
                CaseStatus::Closed => "Closed",
            };
            let e = cx.ev(format!("{label}: {r}"));
            let c = cx.d.cases.iter_mut().find(|c| c.id == id).ok_or(AppError::NotFound)?;
            c.status = s;
            c.events.push(e);
            let c = c.clone();
            cx.audit_ref(format!("Legal matter {}", label.to_lowercase()), &id, r, c.loan.as_deref().or(c.acct.as_deref()).unwrap_or(""));
            if s == CaseStatus::Verified {
                let bk = c.kind == "Bankruptcy";
                if let Some(l) = &c.loan {
                    let k = if bk { "Bankruptcy" } else { "Legal" };
                    if !cx.loan(l)?.holds_open().any(|h| h.kind == k) {
                        cx.hold(l, k, &format!("Verified match {id}"))?;
                    }
                }
                if let (Some(a), true) = (&c.acct, bk) {
                    let a = cx.acct(a)?;
                    if a.bk.is_none() {
                        a.bk = Some(Bankruptcy {
                            chapter: if c.chapter.is_empty() { "—".into() } else { c.chapter },
                            no: c.no,
                            filed: c.filed.or(Some(today)),
                            poc: "Not filed".into(),
                            trustee: "—".into(),
                            ..Default::default()
                        });
                    }
                }
            }
        }
        CaseEv { id, x, k } => {
            let e = cx.ev(if k == "Note" { x } else { format!("{k}: {x}") });
            let c = cx.d.cases.iter_mut().find(|c| c.id == id).ok_or(AppError::NotFound)?;
            c.events.push(e);
            let on = c.loan.clone().or(c.acct.clone()).unwrap_or_default();
            cx.audit_ref("Legal event added", &id, k, &on);
        }

        Aus { id } => {
            cx.live(&id)?;
            if cx.call("Automated underwriting", "Submit casefile", &format!("Loan {id}"))?.is_none() {
                cx.say("No underwriting connection, so only your program settings were checked.");
            }
            let t = cx.d.tenant.clone();
            let l = cx.loan(&id)?;
            let a = calc::program_check(l, &t, today);
            let rec = a.rec.clone();
            l.aus = Some(a);
            cx.audit("Underwriting run", &id, rec);
        }
        Dec { id, kind, note, std, principal } => {
            let n = [principal.trim(), note.trim()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(". ");
            if n.chars().count() < 6 {
                return refuse("Give the reasons.");
            }
            if !["Approved", "Suspended", "Counteroffer", "Denied"].contains(&kind.as_str()) {
                return Err(AppError::NotFound);
            }
            let pol = cx.pol.clone();
            let (x, u) = (cx.d.tenant.params.clone(), cx.me.clone());
            let l = cx.live(&id)?;
            if l.stage != 2 {
                return refuse("Decisions are made in underwriting.");
            }
            if l.on_hold() {
                return refuse("A hold stops this loan.");
            }
            if kind == "Approved" {
                if u.over_limit(l.amount) {
                    return refuse(format!("Your approval limit is {}. Ask someone with a higher limit.", usd0(u.limit)));
                }
                if l.aus.is_none() {
                    return refuse("Run underwriting before approving.");
                }
                if std.is_some() && l.conds.is_empty() {
                    l.conds = standard_conditions(&x);
                }
            }
            l.decision = Some(Decision { kind: kind.clone(), at: Some(today), by: me, note: n.clone() });
            let who = l.name.clone();
            if kind == "Denied" {
                let due = cal::add(l.applied, pol.get().param("adverse"));
                l.adverse = Some(Adverse { due: Some(due), sent: None });
                cx.manual_task(
                    "Send adverse action notice",
                    format!("loan-{id}-disclosures"),
                    &id,
                    who,
                    Role::Compliance,
                    diff(today, due),
                );
            }
            cx.audit("Decision recorded", &id, format!("{kind}: {n}"));
            cx.say(format!("Decision recorded: {}.", kind.to_lowercase()));
        }
        CSub { id, c, reason } => {
            let r = why(&reason)?;
            let u = cx.me.id.clone();
            let x = cond(cx, &id, &c)?;
            if x.status != CondStatus::Open {
                return refuse("This condition isn’t open.");
            }
            x.status = CondStatus::Submitted;
            x.ev = r.into();
            x.sub = u;
            cx.audit("Condition submitted", &id, r);
            cx.say("Sent to underwriting.");
        }
        CClr { id, c } => {
            let u = cx.me.id.clone();
            let x = cond(cx, &id, &c)?;
            if x.status != CondStatus::Submitted {
                return refuse("There is no evidence to review.");
            }
            if x.sub == u {
                return refuse("Someone other than the submitter must clear this.");
            }
            x.status = CondStatus::Cleared;
            x.by = me;
            let t = x.text.clone();
            cx.audit("Condition cleared", &id, t);
        }
        CBack { id, c, reason } => {
            let r = why(&reason)?;
            let x = cond(cx, &id, &c)?;
            x.status = CondStatus::Open;
            x.ev = format!("Sent back: {r}");
            cx.audit("Condition sent back", &id, r);
        }
        CWaive { id, c, reason } => {
            let r = why(&reason)?;
            let x = cond(cx, &id, &c)?;
            x.status = CondStatus::Waived;
            x.by = me;
            x.ev = r.into();
            cx.audit("Condition waived", &id, r);
        }
        CAdd { id, text: t, cat } => {
            let t = text(&t, "the condition")?.to_string();
            cx.live(&id)?.conds.push(Condition { id: uid("C"), cat, text: t.clone(), ..Default::default() });
            cx.audit("Condition added", &id, t);
        }

        Disc { id, k, m, why: w } => {
            let mail = m.as_deref() == Some("Mail");
            let l = cx.live(&id)?;
            if k == DiscKind::CD {
                stage(l, 4, "The Closing Disclosure")?;
            }
            if !mail && cx.call("E-sign", "Send package", &format!("Loan {id}"))?.is_none() {
                return refuse("No e-sign connection. Send by mail, or ask an administrator to connect one.");
            }
            let recv = mail.then(|| cx.pol.get().specific(today, "mail"));
            let l = cx.loan(&id)?;
            let copy = l.clone();
            let v = l.disc.iter().filter(|d| d.kind == k).count() as u32 + 1;
            if w.is_some() {
                l.recheck = None;
            }
            l.disc.push(Disclosure {
                id: uid("X"),
                kind: k,
                v,
                sent: today,
                method: if mail { "Mail" } else { "E-sign" }.into(),
                received: recv,
                why: w,
            });
            let m = cx.msg(&cx.letter(&format!("{} cover", k.label()), &copy, ""));
            cx.live(&id)?.msgs.insert(0, m);
            cx.audit(format!("{} sent", k.label()), &id, format!("{}, version {v}", if mail { "Mail" } else { "E-sign" }));
            cx.say(match recv {
                Some(r) => format!("Mailed. Treated as received {}.", fmt(r)),
                None => "Sent. The borrower can open it in the portal.".into(),
            });
        }
        DiscRecv { id, k } => {
            cx.live(&id)?;
            received(cx, &id, k)?;
        }
        Itp { id, reason } => {
            let r = why(&reason)?;
            let l = cx.live(&id)?;
            if l.last_disc(DiscKind::LE).is_none() {
                return refuse("Send the Loan Estimate first.");
            }
            l.itp = Some(today);
            cx.audit("Intent to proceed recorded", &id, r);
        }
        NoRe { id, reason } => {
            let r = why(&reason)?;
            cx.live(&id)?.recheck = None;
            cx.audit("No revised disclosure needed", &id, r);
        }
        Adv { id } => {
            let now = cx.now.clone();
            let l = cx.live(&id)?;
            l.adverse.as_mut().ok_or_else(|| AppError::Refused("This loan wasn’t denied.".into()))?.sent = Some(today);
            l.closed = Some("Denied".into());
            let n = l.decision.as_ref().map(|d| d.note.clone()).unwrap_or_default();
            for t in cx.d.tasks.iter_mut().filter(|t| t.reference == id && t.done.is_none()) {
                t.done = Some(now.clone());
            }
            let copy = cx.loan(&id)?.clone();
            let m = cx.msg(&cx.letter("Adverse action notice", &copy, &format!("Principal reasons: {n}")));
            cx.loan(&id)?.msgs.insert(0, m);
            cx.audit("Adverse action notice sent", &id, n);
        }

        Clo { id, date: d, agent, hazard } => {
            let d = date(&d)?;
            let a = text(&agent, "the settlement agent")?.to_string();
            let pol = cx.pol.clone();
            let l = cx.live(&id)?;
            stage(l, 4, "Closing")?;
            if l.closing.signed.is_some() {
                return refuse("The package is already signed.");
            }
            if d < today {
                return refuse("Choose today or a later date.");
            }
            if let Some(e) = gates::earliest_close(l, &pol.get()) {
                if d < e {
                    return refuse(format!("That is before the waiting period ends. The earliest date is {}.", fmt_long(e)));
                }
            }
            l.closing.date = Some(d);
            l.closing.agent = a;
            l.closing.hazard = hazard.is_some();
            cx.audit("Closing scheduled", &id, d.to_string());
            cx.say("Saved.");
        }
        Sign { id } => {
            let l = cx.live(&id)?;
            stage(l, 5, "Signing")?;
            if l.on_hold() {
                return refuse("A hold stops this loan.");
            }
            if l.closing.date.is_none_or(|d| d > today) {
                return refuse("The closing date hasn’t arrived.");
            }
            l.closing.signed = Some(today);
            cx.audit("Closing package signed", &id, "Simulated");
            cx.say("Signing recorded.");
        }
        Cash { id, reason } => {
            let r = why(&reason)?;
            let l = cx.live(&id)?;
            stage(l, 5, "Cash to close")?;
            l.closing.cash = true;
            cx.audit("Cash to close confirmed", &id, r);
        }
        Cb { id, reason } => {
            let r = why(&reason)?;
            let m = cx.mark(r);
            let l = cx.live(&id)?;
            fundable(l)?;
            if l.funding.callback.is_some() {
                return refuse("The callback is already recorded.");
            }
            l.funding.callback = Some(m);
            cx.audit("Wire callback recorded", &id, r);
            cx.say("Recorded. A second person must authorize.");
        }
        Fapp { id } => {
            before_funding(cx, &id)?;
            let m = cx.mark("");
            let (u, w) = (cx.me.id.clone(), cx.me.clone());
            let l = cx.live(&id)?;
            if w.over_limit(l.amount) {
                return refuse(format!("Your approval limit is {}. Ask someone with a higher limit.", usd0(w.limit)));
            }
            let Some(c) = &l.funding.callback else { return refuse("Verify the wire instructions by callback first.") };
            if c.by == u {
                return refuse("The person who made the callback can’t also authorize.");
            }
            l.funding.approved = Some(m);
            let a = l.amount;
            cx.audit("Funding authorized", &id, usd(a));
        }
        Ffund { id } => {
            before_funding(cx, &id)?;
            let l = cx.live(&id)?;
            if l.funding.approved.is_none() {
                return refuse("Funding isn’t authorized.");
            }
            if l.funding.funded.is_some() {
                return refuse("Already recorded.");
            }
            l.funding.funded = Some(today);
            l.funding.amount = l.amount;
            let a = l.amount;
            cx.tour.push("fund");
            cx.audit("Disbursement recorded", &id, format!("{}, simulated", usd(a)));
            cx.say("Recorded. No money moved.");
        }
        RecS { id } => {
            let l = cx.live(&id)?;
            stage(l, 6, "Recording")?;
            l.record = Recording { status: RecordStatus::Submitted, sent: Some(today), ..Default::default() };
            cx.audit("Recording submitted", &id, "Simulated");
        }
        Rec { id, inst, at } => {
            let (i, at) = (text(&inst, "the instrument number")?.to_string(), date(&at)?);
            if at > today {
                return refuse("The recording date can’t be in the future.");
            }
            let l = cx.live(&id)?;
            if l.record.status != RecordStatus::Submitted {
                return refuse("Submit the package first.");
            }
            l.record.status = RecordStatus::Recorded;
            l.record.inst = i.clone();
            l.record.at = Some(at);
            if let Some(t) = l.post.trailing.iter_mut().find(|t| t.n.contains("deed of trust")) {
                t.rec = Some(at);
            }
            cx.audit("Recording confirmed", &id, i);
        }
        Trail { id, i } => {
            let t = cx.live(&id)?.post.trailing.get_mut(i).ok_or(AppError::NotFound)?;
            t.rec = Some(today);
            let n = t.n.clone();
            cx.audit("Trailing document received", &id, n);
        }
        Qc { id, r } => {
            let l = cx.live(&id)?;
            stage(l, 7, "The quality review")?;
            l.post.qc = Some(r.clone());
            l.post.qc_by = me;
            let n = l.name.clone();
            cx.audit("Quality review", &id, r.clone());
            if r != "Pass" {
                cx.manual_task("Fix the post-closing defect", format!("loan-{id}-postclosing"), &id, n, Role::Closer, 3);
            }
        }
        Dlv { id } => {
            let pol = cx.pol.clone();
            let l = cx.live(&id)?;
            stage(l, 7, "Delivery")?;
            let need_qc = !pol.get().flow(l).is_some_and(|f| f.off("qc"));
            if need_qc && l.post.qc.as_deref() != Some("Pass") {
                return refuse("Delivery opens when the quality review passes.");
            }
            if l.on_hold() {
                return refuse("A hold stops this loan.");
            }
            cx.call("Investor and warehouse", "Deliver loan", &format!("Loan {id}"))?;
            let l = cx.loan(&id)?;
            l.post.delivery = DeliveryStatus::Delivered;
            l.post.investor = "Specimen Investor".into();
            cx.audit("Delivered to investor", &id, "Simulated");
        }
        Dlp { id } => {
            let l = cx.live(&id)?;
            if l.post.delivery != DeliveryStatus::Delivered {
                return refuse("Deliver the loan first.");
            }
            l.post.delivery = DeliveryStatus::Purchased;
            cx.audit("Purchase advice recorded", &id, "Simulated");
        }
        Board { id } => {
            let n = cx.d.accts.iter().filter_map(|a| a.id.get(2..)?.parse::<u32>().ok()).max().unwrap_or(2200).max(2200) + 1;
            let l = cx.live(&id)?.clone();
            if l.stage != 7 {
                return refuse("Boarding opens after recording.");
            }
            if l.post.boarded.is_some() {
                return refuse("Already boarded.");
            }
            let next = first_payment(l.funding.funded.ok_or_else(|| AppError::Refused("The loan hasn’t funded.".into()))?);
            let (rate, esc, aid) = (l.note_rate(), opening_escrow(&l), format!("SV{n}"));
            let mut a = Account {
                id: aid.clone(),
                loan: Some(id.clone()),
                name: l.name.clone(),
                email: l.email.clone(),
                addr: format!("{}, {}, {} {}", l.addr, l.city, l.state, l.zip),
                orig: l.amount,
                rate,
                term: l.term,
                pi: calc::payment(l.amount, rate, l.term),
                esc_mo: (l.tax_yr + l.ins_yr + 11) / 12,
                investor: if l.post.investor.is_empty() { "Portfolio".into() } else { l.post.investor.clone() },
                bills: vec![
                    Bill { name: "Property tax".into(), amt: frac(l.tax_yr, 1, 2), n: 2, months: vec![1, 7] },
                    Bill { name: "Hazard insurance".into(), amt: l.ins_yr, n: 1, months: vec![5] },
                ],
                next,
                first: next,
                ..Default::default()
            };
            a.post(
                cx.entry("BOARD", format!("Loan boarded from {id}"), "Boarding", format!("board-{aid}")),
                vec![dr(Gl::Prin, l.amount), cr(Gl::Esc, esc), cr(Gl::Xfer, l.amount - esc)],
                0,
            )?;
            cx.d.accts.push(a);
            cx.loan(&id)?.post.boarded = Some(aid.clone());
            cx.audit("Loan boarded", &id, aid.clone());
            cx.audit("Account opened", &aid, format!("From {id}"));
            cx.say(format!("Boarded as {aid}."));
        }

        PDisc { k } => {
            let id = own(cx)?;
            received(cx, &id, k)?;
            cx.say("Thanks. We recorded that you received it.");
        }
        PItp {} => {
            let id = own(cx)?;
            let l = cx.live(&id)?;
            if l.last_disc(DiscKind::LE).is_none_or(|d| d.received.is_none()) {
                return refuse("Open your Loan Estimate first.");
            }
            l.itp = Some(today);
            cx.audit("Intent to proceed recorded", &id, "Borrower portal");
        }
        PUp { ty } => {
            let id = own(cx)?;
            cx.live(&id)?;
            if !known_doc(&cx.d.tenant, &ty) {
                return Err(AppError::NotFound);
            }
            cx.job(JobKind::Ingest { loan: id, types: vec![ty], names: vec![], by: "Borrower portal".into() });
        }
        Agent { id, x, ev } => {
            let v = text(&ev, "the evidence")?.to_string();
            let e = cx.live(&id)?.title.exc.iter_mut().find(|e| e.id == x && e.asked.is_some()).ok_or(AppError::NotFound)?;
            e.agent_ev = v.clone();
            e.ev = format!("Title agent: {v}");
            cx.audit("Curative evidence received", &id, v);
            cx.notify(format!("Title agent answered on {id}"), format!("loan-{id}-title"));
            cx.say("Sent.");
        }
        _ => return Err(AppError::NotFound),
    }
    Ok(())
}
fn no_conn(f: &str) -> String {
    format!("No active connection for {}. An administrator can connect one, or you can enter the result by hand.", f.to_lowercase())
}
fn own(cx: &Cx) -> Res<String> {
    cx.me.loan.clone().ok_or(AppError::NotFound)
}
fn received(cx: &mut Cx, id: &str, k: DiscKind) -> Res<()> {
    let t = cx.today;
    let l = cx.loan(id)?;
    let d = l.disc.iter_mut().rev().find(|d| d.kind == k).ok_or(AppError::NotFound)?;
    if d.received.is_none_or(|r| r > t) {
        d.received = Some(t);
    }
    cx.audit("Disclosure received", id, k.label());
    Ok(())
}
fn fundable(l: &Loan) -> Res<()> {
    if l.stage != 5 {
        return refuse("Funding opens at closing.");
    }
    if l.on_hold() {
        return refuse("A hold stops this loan.");
    }
    Ok(())
}
/// Everything except the funding steps themselves must already be true.
fn before_funding(cx: &mut Cx, id: &str) -> Res<()> {
    fundable(cx.live(id)?)?;
    let pol = cx.pol.clone();
    let o: Vec<_> = gates::blocking(cx.file(id)?, &pol.get())
        .into_iter()
        .filter(|g| !matches!(g.k.as_str(), "cb" | "fa" | "fd"))
        .map(|g| g.label.to_lowercase())
        .collect();
    if o.is_empty() {
        Ok(())
    } else {
        refuse(format!("Before funding: {}.", o.join(", ")))
    }
}
pub fn verified(cx: &mut Cx, loan: &str, check: &str) -> Res<()> {
    let exp = cx.day(if check == "flood" { 3650 } else { 120 });
    let l = cx.loan(loan)?;
    let r = result_for(l, check);
    if let Some(v) = l.verifs.get_mut(check) {
        v.status = VerifStatus::Complete;
        v.result = r;
        v.exp = Some(exp);
    }
    let n = rf::CHECKS.iter().find(|c| c.0 == check).map(|c| c.1).unwrap_or(check);
    cx.audit("Verification received", loan, format!("{n}, simulated"));
    Ok(())
}
