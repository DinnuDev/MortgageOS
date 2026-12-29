//! Synthetic sample data. No real people, lenders, vendors or properties.
use crate::cx::{uid, Pol};
use crate::error::Res;
use crate::h_admin::blank_tenant;
use crate::h_loan::{commitment, new_doc, result_for, standard_conditions, trailing};
use crate::h_serv::need_docs;
use crate::secrets::SecretBroker;
use crate::store::{AuditEvent, Data};
use chrono::Datelike;
use mortgage_domain::access::Role;
use mortgage_domain::calendar::{add, add_months, first_of_month};
use mortgage_domain::ledger::{cr, dr, Mode, NewEntry};
use mortgage_domain::model::*;
use mortgage_domain::money::{frac, Cents};
use mortgage_domain::{calc, reference as rf, Decimal, NaiveDate};
use rust_decimal_macros::dec;

const LAST: [&str; 14] = [
    "Sample",
    "Specimen",
    "Fixture",
    "Testcase",
    "Placeholder",
    "Mockwell",
    "Demoson",
    "Synth",
    "Example",
    "Dummyton",
    "Stubbs",
    "Proxima",
    "Trialton",
    "Protonym",
];
const FIRST: [&str; 14] =
    ["Avery", "Jordan", "Riley", "Casey", "Quinn", "Jamie", "Rowan", "Skyler", "Emery", "Parker", "Reese", "Finley", "Hayden", "Sawyer"];
/// One thousand dollars.
const K: Cents = 100_000;

struct Spec {
    i: usize,
    stage: u8,
    value: Cents,
    amount: Cents,
    product: &'static str,
    refi: bool,
    lo: &'static str,
    applied: Option<i64>,
    income: Option<Cents>,
    id: Option<&'static str>,
}
fn spec(i: usize, stage: u8, value: Cents, amount: Cents) -> Spec {
    Spec { i, stage, value, amount, product: "Conventional 30-year", refi: false, lo: "u-lo", applied: None, income: None, id: None }
}

fn loan(d: &mut Data, today: NaiveDate, s: Spec) -> usize {
    let day = |n: i64| add(today, n);
    let (i, st) = (s.i, s.stage);
    let base = rf::products().into_iter().find(|p| p.n == s.product).map(|p| p.base).unwrap_or(dec!(6.5));
    let price = if s.refi { 0 } else { s.value };
    let mut l = Loan {
        id: s.id.map(String::from).unwrap_or(format!("AF{}", 1042 + i)),
        name: format!("{} {}", FIRST[i % 14], LAST[i % 14]),
        email: format!("borrower{i}@example.com"),
        purpose: if s.refi { Purpose::Refinance } else { Purpose::Purchase },
        product: s.product.into(),
        occ: "Primary residence".into(),
        ptype: "Single family".into(),
        addr: format!("{} Sample Street", 100 + i * 7),
        city: ["Testville", "Mockton", "Exampleburg"][i % 3].into(),
        state: ["TX", "CO", "FL", "GA"][i % 4].into(),
        zip: format!("0000{}", i % 10),
        value: s.value,
        price,
        amount: s.amount,
        rate: base,
        term: 360,
        tax_yr: frac(s.value, 118, 10_000),
        ins_yr: frac(s.value, 42, 10_000),
        earnest: if s.refi { 0 } else { frac(s.value, 1, 100) },
        score: 700 + (i as i32 * 17) % 90,
        stage: st,
        applied: day(s.applied.unwrap_or(-(st as i64 * 6 + 3))),
        lo: s.lo.into(),
        consent: st > 0,
        incomes: vec![Income {
            kind: "Base salary".into(),
            emp: "Specimen Employer Inc.".into(),
            mo: s.income.unwrap_or(frac(s.amount, 232, 1_000_000) * 100),
            used: true,
        }],
        debts: vec![
            Debt { n: "Specimen Auto Finance".into(), kind: "Installment".into(), bal: 1_420_000, mo: 38_500, omit: false },
            Debt { n: "Specimen Card".into(), kind: "Revolving".into(), bal: 310_000, mo: 9_500, omit: false },
        ],
        assets: vec![Asset {
            n: "Specimen Bank checking".into(),
            amt: (frac((price - s.amount).max(0), 115, 10_000) + frac(s.amount, 6, 10_000)) * 100,
        }],
        ..Default::default()
    };
    if st >= 1 {
        l.disc.push(Disclosure {
            id: uid("X"),
            kind: DiscKind::LE,
            v: 1,
            sent: add(l.applied, 1),
            method: "E-sign".into(),
            received: Some(add(l.applied, 2)),
            why: None,
        });
        l.itp = Some(add(l.applied, 3));
    }
    let mut kinds: Vec<String> =
        rf::doc_reqs().into_iter().filter(|r| r.applies == "all" || r.applies == l.purpose.label()).map(|r| r.kind).collect();
    if st == 0 {
        kinds.clear()
    } else if st == 1 {
        kinds.truncate(3)
    } else {
        kinds.push("Borrower authorization".into())
    }
    for k in kinds {
        d.docs.push(new_doc(&l, &k, today, day(-6), "Borrower portal", true));
    }
    if st > 1 {
        verify(&mut l, today, 6);
        l.title = commitment(&l, today, false);
        l.appraisal = Appraisal {
            status: AppraisalStatus::Reviewed,
            value: l.value,
            ordered: Some(day(-12)),
            recv: Some(day(-5)),
            by: "Specimen Valuations".into(),
            rov: String::new(),
        };
    }
    if st > 2 {
        l.aus = Some(calc::program_check(&l, &d.tenant, day(-4)));
        l.decision =
            Some(Decision { kind: "Approved".into(), at: Some(day(-4)), by: "Uma Reyes".into(), note: "Meets program settings.".into() });
        l.conds = standard_conditions(&Default::default());
        l.lock = mortgage_domain::model::Lock {
            status: LockStatus::Locked,
            rate: l.rate,
            days: 45,
            at: Some(day(-8)),
            expires: Some(day(20 + i as i64 % 9)),
            by: "Leo Marsh".into(),
            req: String::new(),
            log: vec![],
        };
    }
    if st > 3 {
        for c in l.conds.iter_mut().filter(|c| c.cat == CondCat::PriorToDocs) {
            c.status = CondStatus::Cleared;
            c.by = "Uma Reyes".into();
        }
    }
    if st > 4 {
        l.closing = Closing { date: Some(day(3)), agent: "Specimen Title Agency".into(), hazard: true, cash: false, signed: None };
        l.disc.push(Disclosure {
            id: uid("X"),
            kind: DiscKind::CD,
            v: 1,
            sent: day(-3),
            method: "E-sign".into(),
            received: Some(day(-2)),
            why: None,
        });
    }
    if st > 5 {
        for c in &mut l.conds {
            c.status = CondStatus::Cleared;
            c.by = "Uma Reyes".into();
        }
        l.closing.date = Some(day(-6));
        l.closing.signed = Some(day(-6));
        l.closing.cash = true;
        if let Some(c) = l.disc.last_mut() {
            c.sent = day(-12);
            c.received = Some(day(-11));
        }
        let m = |by: &str, name: &str, n, note: &str| Some(Mark { by: by.into(), name: name.into(), at: Some(day(n)), note: note.into() });
        l.funding = Funding {
            callback: m("u-close", "Clara Bell", -5, "Known number"),
            approved: m("u-fund", "Felix Stone", -4, ""),
            funded: Some(day(-4)),
            amount: l.amount,
        };
        l.post.trailing = trailing();
    }
    if st > 6 {
        l.record =
            Recording { status: RecordStatus::Recorded, inst: format!("TEST-2026-0{}", 300 + i), at: Some(day(-2)), sent: Some(day(-4)) };
    }
    d.loans.push(l);
    d.loans.len() - 1
}
fn verify(l: &mut Loan, today: NaiveDate, n: usize) {
    for (i, c) in rf::CHECKS.iter().take(n).enumerate() {
        let r = result_for(l, c.0);
        l.verifs.insert(
            c.0.into(),
            Verif {
                status: VerifStatus::Complete,
                at: Some(add(today, -5 + i as i64 % 3)),
                prov: rf::FAMILIES.iter().find(|f| f.0 == c.2).map(|f| f.1).unwrap_or("Mock").into(),
                result: r,
                exp: Some(add(today, 100)),
            },
        );
    }
}

#[derive(Default)]
struct Acct {
    orig: Cents,
    behind: i32,
    esc_n: Option<i64>,
    age: Option<i64>,
    rate: Option<Decimal>,
}
fn entry(code: &str, memo: String, src: &str, key: String, on: NaiveDate) -> NewEntry {
    NewEntry {
        id: uid("LE"),
        eff: on,
        posted: format!("{on}T06:00:00"),
        by: "System".into(),
        code: code.into(),
        memo,
        src: src.into(),
        key,
    }
}
fn account(d: &mut Data, today: NaiveDate, i: usize, s: Acct) -> Res<()> {
    const HIST: i32 = 9;
    let (rate, id) = (s.rate.unwrap_or(dec!(6.25)), format!("SV{}", 2201 + i));
    let bills = vec![
        Bill { name: "Property tax".into(), amt: frac(s.orig, 62, 10_000), n: 2, months: vec![1, 7] },
        Bill { name: "Hazard insurance".into(), amt: frac(s.orig, 44, 10_000), n: 1, months: vec![5] },
    ];
    let esc_mo = (bills.iter().map(|b| b.amt * b.n as i64).sum::<Cents>() + 11) / 12;
    let next = add_months(first_of_month(today), 1 - HIST - s.behind);
    let mut a = Account {
        id: id.clone(),
        name: format!("{} {}", FIRST[(i + 6) % 14], LAST[(i + 3) % 14]),
        email: format!("servicing{i}@example.com"),
        addr: format!("{} Fixture Lane, {}, {} 0000{i}", 200 + i * 9, ["Testville", "Mockton"][i % 2], ["TX", "CO", "FL"][i % 3]),
        orig: s.orig,
        rate,
        term: 360,
        pi: calc::payment(s.orig, rate, 360),
        esc_mo,
        investor: "Specimen Investor".into(),
        autopay: i.is_multiple_of(3),
        bills: bills.clone(),
        next,
        first: next,
        ..Default::default()
    };
    let (p, e) = (frac(s.orig, s.age.unwrap_or(93), 100), frac(esc_mo, s.esc_n.unwrap_or(34), 10));
    a.post(
        entry("BOARD", "Loan boarded".into(), "Boarding", format!("board-{id}"), add(next, -10)),
        vec![dr(Gl::Prin, p), cr(Gl::Esc, e), cr(Gl::Xfer, p - e)],
        0,
    )?;
    for k in 0..HIST {
        let on = add(a.next, 2 + (i as i64 + k as i64) % 9);
        let (key, src) = (format!("{id}-{}", a.next), if a.autopay { "Mock ACH" } else { "Lockbox" });
        a.pay(a.monthly(), Mode::Regular, on, entry("PMT", "Monthly payment".into(), src, key, on))?;
        for b in bills.iter().filter(|b| b.months.contains(&on.month())) {
            a.post(
                entry("DISB", format!("{} paid", b.name), "Escrow", format!("{id}{}{on}", b.name), on),
                vec![dr(Gl::Esc, b.amt), cr(Gl::Cash, b.amt)],
                0,
            )?;
        }
    }
    if s.behind > 1 {
        let f = frac(a.pi, 4, 100);
        a.post(
            entry("FEE", "Late fee".into(), "Rule: late fee", format!("late-{id}-{}", a.next), add(today, -12)),
            vec![dr(Gl::Feer, f), cr(Gl::Fee, f)],
            0,
        )?;
    }
    d.accts.push(a);
    Ok(())
}

fn person(d: &mut Data, id: &str, name: &str, role: Role) {
    let email = format!("{}@{}.example", name.to_lowercase().replace(' ', "."), d.tenant.id);
    d.users.push(User {
        id: id.into(),
        name: name.into(),
        role: Some(role),
        email,
        branch: "Main".into(),
        mfa: true,
        ..Default::default()
    });
}
fn connect(d: &mut Data, secrets: &mut SecretBroker, today: NaiveDate, i: usize, cat: &str) -> Res<usize> {
    let f = rf::FAMILIES.iter().find(|f| f.0 == cat).copied().unwrap_or(rf::FAMILIES[0]);
    let (t, r) = (d.tenant.id.clone(), format!("secret-ref/{}/{}", d.tenant.id, 8800 + i));
    secrets.put(&t, &r, "sandbox-credential")?;
    let i64 = i as i64;
    d.conns.push(Connection {
        id: format!("CN{}", 500 + i),
        cat: cat.into(),
        name: f.1.into(),
        env: "Sandbox".into(),
        status: ConnStatus::Active,
        was: ConnStatus::Active,
        secret_ref: r,
        acct: format!("demo-{t}"),
        branch: "All branches".into(),
        scopes: f.2.iter().map(|s| s.to_string()).collect(),
        exp: add(today, 160 + i64 * 9),
        last_ok: Some(today),
        used: 40 + i as u32 * 13,
        at: Some(add(today, -80)),
        tests: vec![ConnTest { at: Some(add(today, -80)), ok: true, checks: vec![] }],
        fails: 0,
    });
    Ok(d.conns.len() - 1)
}
fn organization(id: &str, name: &str, today: NaiveDate, made: i64, status: TenantStatus) -> Data {
    let on = add(today, made);
    let active = status == TenantStatus::Active;
    let by = "Omar Vale".to_string();
    let mut t = blank_tenant(id, name);
    t.status = status;
    t.created = Some(on);
    t.prov_n = rf::PROVISION_STEPS;
    t.history = vec![
        StatusChange { s: TenantStatus::Draft, at: Some(on), by: by.clone() },
        StatusChange { s: status, at: Some(add(on, if active { 30 } else { 1 })), by: by.clone() },
    ];
    if active {
        (t.profile, t.prod_ok, t.sec_ok, t.tpl_ok, t.data_ok, t.products) = (true, true, true, true, true, rf::products());
        t.op_sign = Some(Mark { by, at: Some(add(on, 31)), ..Default::default() });
    }
    let mut d = Data::new(t);
    d.rules = rf::rules()
        .into_iter()
        .map(|r| Rule {
            eff: Some(on),
            status: if active { RuleStatus::Approved } else { RuleStatus::Draft },
            by: active.then(|| "Cole Adair".into()),
            ..r
        })
        .collect();
    d
}
fn branch(id: &str, name: &str, state: &str, addr: &str, mgr: &str) -> Branch {
    Branch { id: id.into(), name: name.into(), state: state.into(), addr: addr.into(), mgr: mgr.into() }
}

/// The platform's own record: the operator, incidents and the console's audit trail.
pub fn platform(operator: &str, today: NaiveDate) -> Data {
    let mut d = Data::new(Tenant {
        id: "platform".into(),
        name: "Platform".into(),
        status: TenantStatus::Active,
        mods: vec![],
        created: Some(today),
        ..Default::default()
    });
    person(&mut d, "u-op", operator, Role::Operator);
    d
}

pub fn sample(secrets: &mut SecretBroker, today: NaiveDate) -> Res<Vec<Data>> {
    let day = |n: i64| add(today, n);
    let at = |n: i64| Some(add(today, n));
    let s = String::from;
    let mut p = platform("Omar Vale", today);
    p.incidents = vec![Incident {
        id: s("IN9"),
        title: s("Mock Appraisal Desk is timing out"),
        sev: s("Medium"),
        tenants: s("1 tenant"),
        at: at(-1),
        status: s("Watching"),
    }];

    let mut a = organization("alder", "Alder Home Lending (synthetic)", today, -120, TenantStatus::Active);
    {
        let t = &mut a.tenant;
        (t.dba, t.nmls, t.addr, t.contact, t.email) =
            (s("Alder"), s("DEMO-0001"), s("1 Sample Plaza, Testville, TX 00001"), s("Tessa Quill"), s("admin@alder.example"));
        t.states = ["TX", "CO", "FL", "GA"].map(s).to_vec();
        t.admin_sign = Some(Mark { by: s("Tessa Quill"), at: at(-90), ..Default::default() });
    }
    for (id, n, r) in [
        ("u-admin", "Tessa Quill", Role::Admin),
        ("u-lo", "Leo Marsh", Role::Lo),
        ("u-proc", "Pia Lund", Role::Processor),
        ("u-uw", "Uma Reyes", Role::Underwriter),
        ("u-comp", "Cole Adair", Role::Compliance),
        ("u-close", "Clara Bell", Role::Closer),
        ("u-fund", "Felix Stone", Role::Funder),
        ("u-serv", "Sam Ortiz", Role::Servicing),
        ("u-bor", "Avery Sample", Role::Borrower),
        ("u-part", "Tia Specimen", Role::Partner),
    ] {
        person(&mut a, id, n, r);
    }
    if let Some(u) = a.users.iter_mut().find(|u| u.id == "u-bor") {
        u.loan = Some(s("AF1042"));
        u.email = s("borrower0@example.com");
    }
    a.branches = vec![
        branch("BR1", "Main", "TX", "1 Sample Plaza, Testville", "Leo Marsh"),
        branch("BR2", "Mountain", "CO", "20 Mock Avenue, Mockton", "Leo Marsh"),
    ];
    for (i, f) in rf::FAMILIES.iter().enumerate() {
        if ["Insurance", "Print, mail and messaging", "Property, tax and HOA"].contains(&f.0) {
            continue;
        }
        let n = connect(&mut a, secrets, today, i, f.0)?;
        if f.0 == "IRS transcript" {
            a.conns[n].exp = day(6);
        }
        if f.0 == "Appraisal" {
            let c = &mut a.conns[n];
            c.status = ConnStatus::Degraded;
            c.fails = 4;
            c.last_ok = at(-1);
        }
    }
    let n = loan(&mut a, today, Spec { income: Some(845_000), ..spec(0, 1, 425 * K, 340 * K) });
    {
        let l = &mut a.loans[n];
        l.title = commitment(l, today, true);
        l.appraisal = Appraisal { status: AppraisalStatus::Ordered, ordered: at(-3), by: s("Specimen Valuations"), ..Default::default() };
        verify(l, today, 1);
        l.verifs.insert(
            s("identity"),
            Verif {
                status: VerifStatus::Review,
                at: at(-1),
                prov: s("Mock Identity Check"),
                result: s("Address on file differs from the application."),
                exp: at(100),
            },
        );
        l.lock = mortgage_domain::model::Lock {
            status: LockStatus::Locked,
            rate: dec!(6.5),
            days: 30,
            at: at(-9),
            expires: at(21),
            by: s("Leo Marsh"),
            req: String::new(),
            log: vec![],
        };
    }
    if let Some(f) =
        a.docs.iter_mut().find(|d| d.loan == "AF1042" && d.kind == "Pay stub").and_then(|d| d.fields.iter_mut().find(|f| f.k == "income"))
    {
        f.val = s("$8,120.00");
        f.status = FieldStatus::Conflict;
        f.app = Some(s("$8,450.00"));
    }
    let n = loan(&mut a, today, spec(1, 3, 612 * K, 48_960_000));
    {
        let l = &mut a.loans[n];
        l.title = commitment(l, today, true);
        l.lock.expires = at(4);
        l.conds[0].status = CondStatus::Submitted;
        l.conds[0].sub = s("u-proc");
        l.conds[0].ev = s("Pay stub uploaded");
    }
    let va = "VA 30-year";
    loan(&mut a, today, Spec { product: va, ..spec(2, 5, 388 * K, 34_920_000) });
    loan(&mut a, today, Spec { refi: true, ..spec(3, 2, 510 * K, 408 * K) });
    loan(&mut a, today, Spec { product: "FHA 30-year", ..spec(4, 4, 299 * K, 26_910_000) });
    loan(&mut a, today, Spec { applied: Some(-1), ..spec(5, 0, 350 * K, 29_750_000) });
    let n = loan(&mut a, today, Spec { product: "Jumbo 30-year", ..spec(6, 2, 905 * K, 724 * K) });
    a.loans[n].holds.push(Hold {
        id: s("H1"),
        kind: s("Fraud"),
        reason: s("Occupancy signal under review"),
        by: s("Uma Reyes"),
        at: at(-2),
        released: None,
    });
    loan(&mut a, today, spec(7, 6, 440 * K, 330 * K));
    loan(&mut a, today, spec(8, 1, 275 * K, 220 * K));
    loan(&mut a, today, spec(9, 3, 335 * K, 31_820_000));
    loan(&mut a, today, spec(10, 7, 560 * K, 420 * K));
    loan(&mut a, today, Spec { product: va, applied: Some(-2), ..spec(11, 0, 480 * K, 432 * K) });
    loan(&mut a, today, Spec { refi: true, ..spec(12, 5, 365 * K, 25_550_000) });
    loan(&mut a, today, spec(13, 4, 720 * K, 540 * K));
    let alert = |id: &str, loan: &str, kind: &str, text: &str, score: &str, n| Alert {
        id: id.into(),
        loan: loan.into(),
        kind: kind.into(),
        text: text.into(),
        score: score.into(),
        at: at(n),
        ..Default::default()
    };
    a.alerts = vec![
        alert("FR71", "AF1048", "Occupancy", "Mailing address and commute distance do not fit a primary residence.", "Medium", -2),
        alert("FR72", "AF1050", "Undisclosed debt", "New inquiry since the first credit report.", "Low", -1),
    ];

    let plans = [
        Acct { orig: 312 * K, ..Default::default() },
        Acct { orig: 268 * K, ..Default::default() },
        Acct { orig: 455 * K, behind: 2, ..Default::default() },
        Acct { orig: 198 * K, behind: 4, ..Default::default() },
        Acct { orig: 380 * K, ..Default::default() },
        Acct { orig: 242 * K, behind: 1, ..Default::default() },
        Acct { orig: 520 * K, esc_n: Some(11), ..Default::default() },
        Acct { orig: 176 * K, age: Some(41), rate: Some(dec!(4.75)), ..Default::default() },
        Acct { orig: 290 * K, behind: 6, ..Default::default() },
        Acct { orig: 335 * K, ..Default::default() },
    ];
    for (i, x) in plans.into_iter().enumerate() {
        account(&mut a, today, i, x)?;
    }
    let pi = a.accts[4].pi;
    a.accts[4].bk = Some(Bankruptcy {
        chapter: s("13"),
        no: s("00-00001-TEST"),
        filed: at(-90),
        poc: s("Filed"),
        plan: 21_000,
        pre: pi * 2,
        recv: 63_000,
        trustee: s("Trustee Sample"),
    });
    a.accts[8].fc = Some(Foreclosure {
        stage: s("Referral review"),
        mil: None,
        events: vec![Event { at: at(-10), x: s("Opened for referral review"), by: s("Sam Ortiz") }],
    });
    let case = |id: &str,
                kind: &str,
                status,
                who: &str,
                chapter: &str,
                court: &str,
                no: &str,
                filed,
                basis: &[(&str, &str)],
                n: i64,
                ev: (i64, &str, &str)| LegalCase {
        id: id.into(),
        loan: None,
        acct: None,
        kind: kind.into(),
        status,
        who: who.into(),
        chapter: chapter.into(),
        court: court.into(),
        no: no.into(),
        filed,
        basis: basis.iter().map(|b| (b.0.into(), b.1.into())).collect(),
        at: at(n),
        events: vec![Event { at: at(ev.0), x: ev.1.into(), by: ev.2.into() }],
    };
    let court = "Test District Bankruptcy Court";
    let (g4, g1) = (a.accts[4].name.clone(), a.accts[1].name.clone());
    a.cases = vec![
        LegalCase {
            loan: Some(s("AF1042")),
            ..case(
                "LC301",
                "Bankruptcy",
                CaseStatus::Potential,
                "Avery Sample",
                "13",
                court,
                "00-00000-TEST",
                "2019-03-11".parse().ok(),
                &[
                    ("Name", "Match"),
                    ("Last four of SSN", "Not available from the source"),
                    ("Address", "Different city"),
                    ("Date of birth", "Not available from the source"),
                ],
                -1,
                (-1, "Party search returned one possible match", "Mock Court Search"),
            )
        },
        LegalCase {
            acct: Some(s("SV2205")),
            ..case(
                "LC302",
                "Bankruptcy",
                CaseStatus::Verified,
                &g4,
                "13",
                court,
                "00-00001-TEST",
                at(-90),
                &[("Name", "Match"), ("Last four of SSN", "Match"), ("Address", "Match")],
                -88,
                (-88, "Verified by docket review. Collections stopped.", "Cole Adair"),
            )
        },
        LegalCase {
            loan: Some(s("AF1048")),
            ..case(
                "LC303",
                "Civil judgment",
                CaseStatus::NotMatch,
                "Rowan Demoson",
                "",
                "Test County Court",
                "TEST-CV-11",
                "2022-06-01".parse().ok(),
                &[("Name", "Partial"), ("Address", "Different state")],
                -9,
                (-8, "Not our borrower. Middle name and state differ.", "Cole Adair"),
            )
        },
        LegalCase {
            acct: Some(s("SV2202")),
            ..case(
                "LC304",
                "Deceased borrower",
                CaseStatus::Verified,
                &g1,
                "",
                "",
                "",
                at(-14),
                &[("Notice", "Family member letter"), ("Death certificate", "Received")],
                -14,
                (-12, "Successor in interest packet sent", "Sam Ortiz"),
            )
        },
    ];
    let mut need = need_docs();
    need[0].rec = at(-8);
    need[1].rec = at(-8);
    a.lossmit = vec![LossMit {
        id: s("LM41"),
        acct: s("SV2204"),
        at: at(-9),
        need,
        status: LmStatus::Incomplete,
        option: None,
        events: vec![Event { at: at(-9), x: s("Application received by mail"), by: s("Sam Ortiz") }],
    }];
    a.complaints = vec![
        Request {
            id: s("CR81"),
            acct: s("SV2201"),
            text: s("My December payment was applied to the wrong month."),
            at: day(-2),
            ..Default::default()
        },
        Request {
            id: s("CR82"),
            acct: s("SV2206"),
            text: s("Please send a payment history for the last two years."),
            cls: Some(ReqClass::RFI),
            at: day(-6),
            ack: at(-4),
            status: ReqState::Open,
            events: vec![Event { at: at(-4), x: s("Acknowledged"), by: s("Sam Ortiz") }],
            ..Default::default()
        },
    ];
    a.leads = [
        ("Alex Sample", "Web form", Purpose::Purchase, 410, "New"),
        ("Blair Testcase", "Referral: Sample Realty", Purpose::Purchase, 295, "Contacted"),
        ("Cameron Fixture", "Past customer", Purpose::Refinance, 350, "Prequalified"),
        ("Drew Example", "Open house", Purpose::Purchase, 620, "New"),
        ("Ellis Stubbs", "Referral: Sample Realty", Purpose::Purchase, 275, "Preapproved"),
    ]
    .iter()
    .enumerate()
    .map(|(i, x)| Lead {
        id: format!("LD{}", 61 + i),
        name: s(x.0),
        src: s(x.1),
        purpose: x.2,
        value: x.3 * K,
        status: s(x.4),
        phone: format!("(555) 555-01{}", 20 + i),
        next: at(i as i64 - 1),
        at: at(-(i as i64) - 1),
        ..Default::default()
    })
    .collect();
    a.calls = a
        .conns
        .iter()
        .take(9)
        .enumerate()
        .map(|(i, c)| ProviderCall {
            id: format!("RQ{}", 900 + i),
            conn: c.id.clone(),
            op: c.scopes[0].clone(),
            status: if i == 8 { s("Timed out, retried 3 times") } else { s("OK") },
            ms: 180 + i as u32 * 37,
            at: format!("{}T10:1{i}:00", day(-(i as i64 % 3))),
            by: s("Pia Lund"),
            purpose: s("Loan processing"),
            idem: uid("ik"),
        })
        .collect();
    let hook = |id: &str, cat: &str, ev: &str, st: &str, n| Webhook {
        id: id.into(),
        cat: cat.into(),
        ev: ev.into(),
        status: st.into(),
        at: at(n),
    };
    a.hooks = vec![
        hook("WH1", "E-sign", "package.completed", "Processed", -1),
        hook("WH2", "E-sign", "package.completed", "Duplicate ignored", -1),
        hook("WH3", "Payments", "debit.returned", "Quarantined: bad signature", 0),
    ];
    a.grants = vec![Grant {
        id: s("SG12"),
        t: s("alder"),
        purpose: s("Provider outage"),
        scope: s("Integration health only"),
        hours: 4,
        by: s("Omar Vale"),
        at: at(0),
        status: GrantStatus::Requested,
        until: None,
    }];
    a.audits = [
        (6, "Leo Marsh", "Loan created", "AF1042", "Purchase"),
        (5, "Pia Lund", "Title ordered", "AF1042", "Mock Title Network"),
        (4, "Uma Reyes", "Decision recorded", "AF1043", "Approved"),
        (3, "Clara Bell", "Closing Disclosure sent", "AF1044", "E-sign"),
        (2, "Uma Reyes", "Hold placed", "AF1048", "Fraud"),
        (1, "Mock Court Search", "Potential match received", "LC301", "Routed to compliance and legal"),
    ]
    .map(|(n, by, act, obj, det)| AuditEvent {
        id: uid("EV"),
        at: format!("{}T0{}:2{}:00", day(-n), 9 - n % 3, n % 6),
        by: s(by),
        action: s(act),
        obj: s(obj),
        detail: s(det),
        reference: String::new(),
        corr: uid("c"),
    })
    .to_vec();
    let note = |id: &str, text: &str, href: &str, at: String, read| Note { id: id.into(), text: text.into(), href: href.into(), at, read };
    a.notes = vec![
        note("N4", "IRS transcript credential expires in 6 days", "integrations", format!("{}T08:00:00", day(-1)), true),
        note("N3", "Rate lock on AF1043 expires in 4 days", "loan-AF1043-pricing", format!("{}T09:00:00", day(-1)), false),
        note("N2", "Possible bankruptcy match for Avery Sample", "case-LC301", format!("{}T15:20:00", day(-1)), false),
        note(
            "N1",
            "Pay stub income differs from the application on AF1042",
            "loan-AF1042-documents",
            format!("{}T00:10:00", day(0)),
            false,
        ),
    ];

    let mut c = organization("copper", "Copperline Credit Union (synthetic)", today, -70, TenantStatus::Active);
    {
        let t = &mut c.tenant;
        (t.kind, t.nmls, t.tier) = (s("Bank or credit union"), s("DEMO-0002"), s("Dedicated database"));
        t.mods.retain(|m| m != "service");
        t.states = ["OH", "MI"].map(s).to_vec();
        t.products.truncate(3);
        t.admin_sign = Some(Mark { by: s("Bea Holt"), at: at(-40), ..Default::default() });
    }
    person(&mut c, "u-b1", "Bea Holt", Role::Admin);
    person(&mut c, "u-b2", "Ben Osei", Role::Processor);
    c.branches = vec![branch("BR3", "Main", "OH", "5 Example Road", "Bea Holt")];
    connect(&mut c, secrets, today, 40, "Credit")?;
    connect(&mut c, secrets, today, 41, "Title and public records")?;
    loan(&mut c, today, Spec { id: Some("CU7001"), lo: "u-b2", ..spec(20, 1, 240 * K, 192 * K) });
    loan(&mut c, today, Spec { id: Some("CU7002"), lo: "u-b2", ..spec(21, 2, 310 * K, 248 * K) });

    let mut n = organization("north", "Northlot Servicing (synthetic)", today, -6, TenantStatus::ConfigurationRequired);
    {
        let t = &mut n.tenant;
        (t.kind, t.nmls, t.tier) = (s("Servicer"), s("DEMO-0003"), s("Isolated deployment"));
        t.mods = ["service", "insight"].map(s).to_vec();
        t.states = vec![s("TX")];
    }
    person(&mut n, "u-n1", "Nia Croft", Role::Admin);
    let mut out = vec![p, a, c, n];
    for d in &mut out {
        let pol = Pol::of(&d.tenant, &d.rules, today);
        crate::cx::project_tasks(d, &pol.get(), &format!("{today}T06:00:00"));
        for (i, t) in d.tasks.iter_mut().enumerate() {
            if i % 11 == 3 {
                t.due = day(-1);
            }
            if i % 5 == 0 {
                t.due = today;
            }
        }
    }
    Ok(out)
}
