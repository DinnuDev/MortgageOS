//! Delinquency, escrow, payoff, loss mitigation and request clocks.
use crate::calc::payment;
use crate::calendar::{self as cal, add, add_months, diff, first_of_month};
use crate::gates::Policy;
use crate::ledger::{cr, dr};
use crate::model::*;
use crate::money::{self, usd, Cents};
use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::Serialize;

pub const RECORDING_FEE: Cents = 8_500;

impl Account {
    pub fn days_late(&self, today: NaiveDate) -> i64 {
        if self.paid.is_some() {
            0
        } else {
            diff(self.next, today).max(0)
        }
    }
    pub fn missed(&self, today: NaiveDate) -> i64 {
        if self.paid.is_some() {
            return 0;
        }
        (0..600).take_while(|&i| add_months(self.next, i) <= today).count() as i64
    }
    pub fn arrears(&self, today: NaiveDate) -> Cents {
        self.missed(today) * self.monthly() + self.bal(Gl::Feer) - self.bal(Gl::Sus)
    }
    pub fn bucket(&self, today: NaiveDate) -> &'static str {
        if self.paid.is_some() {
            return "Paid off";
        }
        match self.days_late(today) {
            ..=29 => "Current",
            30..=59 => "30 days",
            60..=89 => "60 days",
            90..=119 => "90 days",
            _ => "120+ days",
        }
    }
}

#[derive(Serialize, Debug, Clone)]
pub struct Payoff {
    pub p: Cents,
    pub days: i64,
    pub per: Cents,
    pub int: Cents,
    pub fees: Cents,
    pub sus: Cents,
    pub rec: Cents,
    pub total: Cents,
}
pub fn payoff(a: &Account, good: NaiveDate) -> Payoff {
    let p = a.principal();
    let days = diff(add_months(a.next, -1), good).max(0);
    let per = money::round(Decimal::from(p) * a.rate / dec!(36500));
    let (int, fees, sus) = (per * days, a.bal(Gl::Feer), a.bal(Gl::Sus));
    Payoff { p, days, per, int, fees, sus, rec: RECORDING_FEE, total: p + int + fees + RECORDING_FEE - sus }
}
pub fn payoff_lines(x: &Payoff) -> Vec<Line> {
    vec![dr(Gl::Cash, x.total), dr(Gl::Sus, x.sus), cr(Gl::Prin, x.p), cr(Gl::Int, x.int), cr(Gl::Feer, x.fees), cr(Gl::Fee, x.rec)]
}

#[derive(Serialize, Debug, Clone)]
pub struct EscrowMonth {
    pub m: NaiveDate,
    #[serde(rename = "in")]
    pub inflow: Cents,
    pub out: Cents,
    pub what: String,
    pub bal: Cents,
}
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EscrowPlan {
    pub rows: Vec<EscrowMonth>,
    pub annual: Cents,
    pub cushion: Cents,
    pub low: Cents,
    pub gap: Cents,
    pub new_mo: Cents,
}
pub fn escrow_plan(a: &Account, p: &Policy) -> EscrowPlan {
    let mut b = a.bal(Gl::Esc);
    let annual: Cents = a.bills.iter().map(|x| x.amt * x.n as i64).sum();
    let cushion = annual * p.param("esc.cushion") / 100;
    let start = first_of_month(p.today);
    let rows: Vec<EscrowMonth> = (1..=12)
        .map(|i| {
            let m = add_months(start, i);
            let due: Vec<&Bill> = a.bills.iter().filter(|x| x.months.contains(&m.month())).collect();
            let out = due.iter().map(|x| x.amt).sum::<Cents>();
            b += a.esc_mo - out;
            EscrowMonth {
                m,
                inflow: a.esc_mo,
                out,
                what: due
                    .iter()
                    .map(|x| if x.n == 2 { format!("{} (half year)", x.name) } else { x.name.clone() })
                    .collect::<Vec<_>>()
                    .join(", "),
                bal: b,
            }
        })
        .collect();
    let low = rows.iter().map(|r| r.bal).min().unwrap_or(0);
    EscrowPlan { rows, annual, cushion, low, gap: low - cushion, new_mo: (annual + 11) / 12 }
}
/// New monthly escrow: bills plus any shortage spread over a year.
pub fn new_escrow(e: &EscrowPlan) -> Cents {
    e.new_mo + if e.gap < 0 { (-e.gap + 11) / 12 } else { 0 }
}

pub fn lm_options(a: &Account, today: NaiveDate) -> Vec<(&'static str, Cents, String)> {
    let ar = (a.missed(today) * a.monthly() - a.bal(Gl::Sus)).max(0);
    let r = (a.rate - dec!(0.5)).max(dec!(2));
    vec![
        ("Repayment plan", a.monthly() + (ar + 11) / 12, format!("Spread {} over 12 months", usd(ar))),
        ("Forbearance", a.monthly() / 2, "Half payments for 6 months, the rest is still owed".into()),
        ("Modification", payment(a.principal() + ar, r, 480) + a.esc_mo, format!("Adds arrears to principal, {r:.3}% for 40 years")),
        ("Short sale", 0, "Sell for less than owed, with investor approval".into()),
        ("Deed in lieu", 0, "Transfer the property, title must be clear".into()),
    ]
}

/// Requirements before a foreclosure referral. Every one must hold; a person still approves.
pub fn foreclosure_gate(a: &Account, lm: &[LossMit], p: &Policy) -> Vec<(bool, String, String)> {
    let (late, first) = (a.days_late(p.today), p.param("fc.first"));
    let pending = lm.iter().any(|x| x.acct == a.id && matches!(x.status, LmStatus::Incomplete | LmStatus::Complete | LmStatus::Offered));
    vec![
        (late > first, format!("More than {first} days past due"), format!("{late} days now")),
        (a.bk.is_none(), "No bankruptcy hold".into(), a.bk.as_ref().map(|b| format!("Chapter {} on file", b.chapter)).unwrap_or_default()),
        (!pending, "No open loss mitigation application".into(), String::new()),
        (a.early.live.is_some() && a.early.write.is_some(), "Early intervention steps recorded".into(), String::new()),
        (a.fc.as_ref().is_some_and(|f| f.mil.is_some()), "Military status checked".into(), String::new()),
    ]
}

/// What a borrower request needs next, counted from the day it was received.
pub fn request_due(c: &Request, p: &Policy) -> (&'static str, NaiveDate) {
    let (ack, resp) = match c.cls {
        None => return ("Classify it", add(c.at, 1)),
        Some(ReqClass::CMP) => return ("Respond", add(c.at, p.param("cmp.resp"))),
        Some(ReqClass::NOE) => ("noe.ack", "noe.resp"),
        Some(ReqClass::RFI) => ("rfi.ack", "rfi.resp"),
    };
    if c.ack.is_none() {
        return ("Acknowledge", p.general(c.at, ack));
    }
    let n = p.param(resp) + if c.ext { 15 } else { 0 };
    ("Respond", cal::add_business(c.at, n, cal::DayKind::General, p.hol))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::NewEntry;
    use crate::reference;
    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn n(k: &str) -> NewEntry {
        NewEntry {
            id: k.into(),
            eff: d("2026-12-01"),
            posted: String::new(),
            by: String::new(),
            code: String::new(),
            memo: String::new(),
            src: String::new(),
            key: k.into(),
        }
    }
    fn acct() -> Account {
        let mut a = Account {
            rate: dec!(7.3),
            pi: 100_000,
            esc_mo: 10_000,
            next: d("2026-12-01"),
            bills: vec![Bill { name: "Tax".into(), amt: 60_000, n: 2, months: vec![1, 7] }],
            ..Default::default()
        };
        a.post(n("b"), vec![dr(Gl::Prin, 10_000_000), cr(Gl::Esc, 20_000), cr(Gl::Xfer, 9_980_000)], 0).unwrap();
        a
    }
    #[test]
    fn payoff_closes_to_zero() {
        let mut a = acct();
        a.pay(5_000, crate::ledger::Mode::Regular, d("2026-12-10"), n("part")).unwrap();
        let x = payoff(&a, d("2026-12-11"));
        assert_eq!((x.per, x.days, x.int), (2_000, 40, 80_000));
        assert_eq!(x.total, 10_000_000 + 80_000 + 8_500 - 5_000);
        a.post(n("po"), payoff_lines(&x), 0).unwrap();
        assert_eq!((a.principal(), a.bal(Gl::Sus)), (0, 0));
        assert!(a.problems().is_empty());
    }
    #[test]
    fn escrow_finds_the_low_month() {
        let (hol, rules) = (reference::federal_holidays(), reference::rules());
        let p = Policy { today: d("2026-12-28"), hol: &hol, rules: &rules, docs: &[], flows: &[] };
        let e = escrow_plan(&acct(), &p);
        assert_eq!((e.low, e.annual, e.cushion, e.new_mo), (-30_000, 120_000, 19_200, 10_000));
        assert_eq!(new_escrow(&e), 10_000 + 4_100);
    }
    #[test]
    fn error_notice_clock_uses_open_days() {
        let (hol, rules) = (reference::federal_holidays(), reference::rules());
        let p = Policy { today: d("2026-12-28"), hol: &hol, rules: &rules, docs: &[], flows: &[] };
        let mut c = Request { cls: Some(ReqClass::NOE), at: d("2026-12-23"), ..Default::default() };
        // Thu 24, (Fri 25 holiday), Mon 28, Tue 29, Wed 30, Thu 31.
        assert_eq!(request_due(&c, &p), ("Acknowledge", d("2026-12-31")));
        c.cls = None;
        assert_eq!(request_due(&c, &p).0, "Classify it");
    }
    #[test]
    fn foreclosure_needs_every_requirement() {
        let (hol, rules) = (reference::federal_holidays(), reference::rules());
        let p = Policy { today: d("2027-06-01"), hol: &hol, rules: &rules, docs: &[], flows: &[] };
        let mut a = acct();
        a.early = Early { live: Some(p.today), write: Some(p.today) };
        a.fc = Some(Foreclosure { mil: Some(p.today), ..Default::default() });
        assert!(foreclosure_gate(&a, &[], &p).iter().all(|x| x.0));
        let lm = LossMit { acct: a.id.clone(), ..Default::default() };
        assert!(!foreclosure_gate(&a, &[lm], &p).iter().all(|x| x.0));
    }
}
