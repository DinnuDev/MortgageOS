//! What one person may see right now. Built from their own tenant's records only, with every derived figure already worked out.
use crate::cx::Pol;
use crate::error::Res;
use crate::h_admin::{next_step, now_ms, setup};
use crate::h_loan::{first_payment, opening_escrow};
use crate::store::{audit_page, Data};
use mortgage_domain::access::Role;
use mortgage_domain::calc::ratios;
use mortgage_domain::flow;
use mortgage_domain::gates::{self, File, Policy};
use mortgage_domain::ledger::month_interest;
use mortgage_domain::model::*;
use mortgage_domain::servicing as sv;
use serde::Serialize;
use serde_json::{json, Map, Value};

fn with(v: &impl Serialize, x: Value) -> Res<Value> {
    let mut o = serde_json::to_value(v)?;
    o["x"] = x;
    Ok(o)
}
fn loan(l: &Loan, d: &Data, p: &Policy) -> Res<Value> {
    let f = File { loan: l, docs: &d.docs, cases: &d.cases };
    let why = gates::attention(f, p);
    let (fl, nx) = (p.flow(l), gates::next(l, p));
    let steps = flow::path(l, fl);
    let at = steps.iter().position(|s| *s == (l.stage, l.sub.clone())).unwrap_or(l.stage as usize);
    let path: Vec<_> = steps.iter().map(|(s, x)| flow::name(*s, x.as_deref(), fl)).collect();
    with(
        l,
        json!({
            "calc": ratios(l, &d.tenant), "gates": gates::current(f, p), "open": gates::blocking(f, p).len(), "attn": why.is_some(), "why": why.unwrap_or_default(),
            "missing": f.missing(p), "required": f.required(p),
            "path": path, "at": at, "place": flow::name(l.stage, l.sub.as_deref(), fl), "next": flow::name(nx.0, nx.1.as_deref(), fl),
            "leDue": gates::le_due(l, p), "earliest": gates::earliest_close(l, p), "rescind": gates::rescission_ends(l, p), "firstPay": l.funding.funded.map(first_payment), "openEsc": opening_escrow(l),
            "cost": mortgage_domain::calc::payment(l.amount, l.note_rate(), l.term),
        }),
    )
}
fn account(a: &Account, d: &Data, p: &Policy) -> Res<Value> {
    let t = p.today;
    let bal: Map<String, Value> = [
        ("cash", Gl::Cash),
        ("prin", Gl::Prin),
        ("int", Gl::Int),
        ("esc", Gl::Esc),
        ("sus", Gl::Sus),
        ("fee", Gl::Fee),
        ("feer", Gl::Feer),
        ("xfer", Gl::Xfer),
    ]
    .iter()
    .map(|(k, g)| (k.to_string(), json!(a.bal(*g))))
    .collect();
    let pay = sv::payoff(a, t);
    with(
        a,
        json!({
            "bal": bal, "monthly": a.monthly(), "late": a.days_late(t), "missed": a.missed(t), "arrears": a.arrears(t), "bucket": a.bucket(t), "problems": a.problems(), "interest": month_interest(a.principal(), a.rate),
            "perDay": pay.per, "payoff": pay.total, "plan": sv::escrow_plan(a, p), "newEsc": sv::new_escrow(&sv::escrow_plan(a, p)),
            "lm": sv::lm_options(a, t), "fc": sv::foreclosure_gate(a, &d.lossmit, p),
        }),
    )
}
/// The borrower's own file without internal review, holds or decisions-in-progress.
fn for_borrower(l: &Loan) -> Loan {
    Loan {
        holds: vec![],
        verifs: Default::default(),
        title: Title::default(),
        appraisal: Appraisal::default(),
        checks: vec![],
        aus: None,
        decision: None,
        adverse: None,
        conds: vec![],
        recheck: None,
        funding: Funding::default(),
        record: Recording::default(),
        post: PostClose::default(),
        income_src: String::new(),
        lo: String::new(),
        steps: Default::default(),
        sub: None,
        ..l.clone()
    }
}
/// Only the property and the questions put to the title agent.
fn for_partner(l: &Loan) -> Option<Loan> {
    let exc: Vec<_> = l.title.exc.iter().filter(|e| e.asked.is_some()).cloned().collect();
    (!exc.is_empty()).then(|| Loan {
        id: l.id.clone(),
        addr: l.addr.clone(),
        city: l.city.clone(),
        state: l.state.clone(),
        title: Title { exc, ..Default::default() },
        ..Default::default()
    })
}
fn newest<T: Clone>(v: &[T], key: impl Fn(&T) -> Date) -> Vec<T> {
    let mut v: Vec<T> = v.iter().rev().cloned().collect();
    v.sort_by_key(|x| std::cmp::Reverse(key(x)));
    v
}

pub struct Shared {
    pub personas: Value,
    pub tour: Value,
    pub sample: bool,
    pub clock: i64,
    pub now: String,
    pub settle: Option<i64>,
    pub iso: Value,
    pub live_grants: Vec<Grant>,
}

pub fn build(db: &rusqlite::Connection, d: &Data, me: &User, pol: &Pol, s: Shared, tenants: Vec<Data>) -> Res<Value> {
    let p = pol.get();
    let role = me.role();
    let (staff, operator) = (role.is_staff(), role == Role::Operator);
    let service = me.sees_servicing() && d.tenant.mods.iter().any(|m| m == "service");
    let admin = role == Role::Admin;
    let audit = if staff || operator { audit_page(db, &d.tenant.id, 900)? } else { vec![] };
    let mut o = json!({
        "version": env!("CARGO_PKG_VERSION"), "sample": s.sample, "clock": s.clock, "today": pol.today, "now": s.now, "tour": s.tour, "personas": s.personas, "actor": me.id, "me": me, "can": d.tenant.perms_of(me),
        "tenants": [], "users": [], "branches": [], "loans": [], "docs": [], "cases": [], "alerts": [], "leads": [], "tasks": [], "notes": [], "conns": [], "calls": [], "hooks": [], "accts": [], "lossmit": [], "complaints": [], "rules": [], "grants": [], "incidents": [], "audit": [],
        "jobs": d.jobs.len(), "settle": s.settle, "iso": s.iso,
    });
    let m = o.as_object_mut().expect("object");
    let mut put = |k: &str, v: Value| {
        m.insert(k.into(), v);
    };
    if operator {
        let mut rows = vec![];
        for t in &tenants {
            let live = s
                .live_grants
                .iter()
                .find(|g| g.t == t.tenant.id && g.status == GrantStatus::Approved && g.until.is_some_and(|u| u > now_ms()));
            let a = t.users.iter().find(|u| u.role() == Role::Admin);
            let x = &t.tenant;
            rows.push(json!({
                "id": x.id, "name": x.name, "type": x.kind, "tier": x.tier, "ver": env!("CARGO_PKG_VERSION"), "status": x.status, "mods": x.mods, "history": x.history, "adminSign": x.admin_sign, "opSign": x.op_sign, "provN": x.prov_n, "created": x.created, "offReq": x.off_req, "made": x.made, "states": [], "holidays": [],
                "setup": setup(t), "admin": a.map(|a| json!({"id": a.id, "name": a.name, "off": a.off})), "failing": t.conns.iter().filter(|c| matches!(c.status, ConnStatus::Degraded | ConnStatus::Error)).count(), "quarantined": t.hooks.iter().filter(|h| h.status.starts_with("Quar")).count(), "jobs": t.jobs.len(),
                "health": live.map(|g| json!({"grant": g.id, "scope": g.scope, "conns": t.conns.iter().map(|c| json!({"name": c.name, "status": c.status})).collect::<Vec<_>>()})),
            }));
        }
        put("jobs", json!(tenants.iter().map(|t| t.jobs.len()).sum::<usize>()));
        put("tenants", json!(rows));
        put("grants", json!(s.live_grants));
        put("incidents", json!(newest(&d.incidents, |i| i.at)));
        put("audit", json!(audit));
        return Ok(o);
    }
    if !staff {
        let t = &d.tenant;
        put(
            "tenants",
            json!([{ "id": t.id, "name": t.name, "dba": t.dba, "status": t.status, "tier": t.tier, "mods": t.mods, "states": [], "holidays": [], "products": [] }]),
        );
        let mut out = vec![];
        for l in &d.loans {
            if role == Role::Borrower && me.loan.as_deref() == Some(&l.id) {
                let l = for_borrower(l);
                let mut v = loan(&l, d, &p)?;
                v["x"]["gates"] = json!([]);
                v["x"]["why"] = json!("");
                v["x"]["path"] = json!([]);
                v["x"]["attn"] = json!(false);
                v["x"]["open"] = json!(0);
                out.push(v);
            }
            if role == Role::Partner {
                if let Some(l) = for_partner(l) {
                    out.push(json!({ "id": l.id, "addr": l.addr, "city": l.city, "state": l.state, "title": l.title }));
                }
            }
        }
        put("loans", json!(out));
        return Ok(o);
    }
    let mut t = serde_json::to_value(&d.tenant)?;
    t["ver"] = json!(env!("CARGO_PKG_VERSION"));
    t["setup"] = json!(setup(d));
    t["step"] = json!(next_step(d).map(|n| json!({ "ok": n.0, "label": n.1, "missing": n.2 })));
    t["cal"] = json!({ "open3": mortgage_domain::calendar::add_business(pol.today, 3, mortgage_domain::calendar::DayKind::General, p.hol), "legal3": mortgage_domain::calendar::add_business(pol.today, 3, mortgage_domain::calendar::DayKind::Specific, p.hol), "leDue": p.general(pol.today, "le.days") });
    put("tenants", json!([t]));
    put("users", json!(d.users));
    put("branches", json!(d.branches));
    let rules: Vec<Rule> = d
        .rules
        .iter()
        .map(|r| {
            let mut r = r.clone();
            r.settle(pol.today);
            r
        })
        .collect();
    put("rules", json!(rules));
    put("grants", json!(d.grants));
    put("hooks", json!(d.hooks));
    put("alerts", json!(d.alerts));
    put("docs", json!(d.docs));
    put("tasks", json!(d.tasks));
    put("leads", json!(newest(&d.leads, |x| x.at)));
    put("notes", json!(d.notes.iter().rev().take(120).collect::<Vec<_>>()));
    let mut calls = d.calls.clone();
    calls.sort_by(|a, b| b.at.cmp(&a.at));
    calls.truncate(300);
    put("calls", json!(calls));
    put(
        "conns",
        json!(d
            .conns
            .iter()
            .map(|c| if admin { c.clone() } else { Connection { secret_ref: String::new(), acct: String::new(), ..c.clone() } })
            .collect::<Vec<_>>()),
    );
    put("cases", json!(newest(&d.cases, |c| c.at).into_iter().filter(|c| c.acct.is_none() || service).collect::<Vec<_>>()));
    put("loans", json!(d.loans.iter().map(|l| loan(l, d, &p)).collect::<Res<Vec<_>>>()?));
    if service {
        put("accts", json!(d.accts.iter().map(|a| account(a, d, &p)).collect::<Res<Vec<_>>>()?));
        put("lossmit", json!(newest(&d.lossmit, |x| x.at)));
        put(
            "complaints",
            json!(newest(&d.complaints, |x| Some(x.at))
                .iter()
                .map(|c| {
                    let (what, at) = sv::request_due(c, &p);
                    with(c, json!({ "what": what, "at": at }))
                })
                .collect::<Res<Vec<_>>>()?),
        );
    }
    let insight = !me.scoped() && [Role::Admin, Role::Compliance, Role::Funder].iter().any(|r| me.has(*r));
    put(
        "audit",
        json!(audit
            .into_iter()
            .filter(|e| insight
                || d.loans.iter().any(|l| l.id == e.obj || l.id == e.reference)
                || (service && d.accts.iter().any(|a| a.id == e.obj || a.id == e.reference)))
            .collect::<Vec<_>>()),
    );
    let blank = Loan { purpose: Purpose::Refinance, occ: "Primary residence".into(), ..Default::default() };
    put(
        "stageReq",
        json!((0..8)
            .map(|i| gates::gates(File { loan: &blank, docs: &[], cases: &[] }, &p, i)
                .iter()
                .map(|g| json!({ "k": g.k, "label": g.label, "role": g.role, "days": g.days, "optional": flow::OPTIONAL.contains(&g.k.as_str()) }))
                .collect::<Vec<_>>())
            .collect::<Vec<_>>()),
    );
    Ok(o)
}
