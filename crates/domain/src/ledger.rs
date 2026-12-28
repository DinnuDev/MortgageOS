//! Append-only, balanced servicing subledger. Balances are always sums of entries.
use crate::calendar::add_months;
use crate::model::*;
use crate::money::{self, Cents};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(thiserror::Error, Debug, PartialEq)]
pub enum LedgerError {
    #[error("The entry does not balance.")]
    Unbalanced,
    #[error("Amounts can’t be negative.")]
    Negative,
    #[error("This key was already posted. Nothing changed.")]
    Duplicate,
    #[error("Already reversed.")]
    AlreadyReversed,
    #[error("Entry not found.")]
    NotFound,
    #[error("That would make {0} negative.")]
    Overdrawn(&'static str),
    #[error("This loan is paid off.")]
    PaidOff,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Regular,
    Fees,
    Principal,
    Escrow,
}

pub struct NewEntry {
    pub id: String,
    pub eff: NaiveDate,
    pub posted: String,
    pub by: String,
    pub code: String,
    pub memo: String,
    pub src: String,
    pub key: String,
}

pub fn dr(a: Gl, v: Cents) -> Line {
    Line { a, dr: v, cr: 0 }
}
pub fn cr(a: Gl, v: Cents) -> Line {
    Line { a, dr: 0, cr: v }
}
pub fn month_interest(p: Cents, rate: Decimal) -> Cents {
    money::round(Decimal::from(p) * rate / dec!(1200))
}

#[derive(Serialize, Debug, Default, Clone, PartialEq)]
pub struct Allocation {
    pub int: Cents,
    pub prin: Cents,
    pub esc: Cents,
    pub fee: Cents,
    pub sus: Cents,
    pub periods: i32,
}

impl Account {
    fn net(&self, g: Gl) -> Cents {
        self.ledger.iter().flat_map(|e| &e.lines).filter(|l| l.a == g).map(|l| l.dr - l.cr).sum()
    }
    /// Balance in the account's natural direction.
    pub fn bal(&self, g: Gl) -> Cents {
        match g {
            Gl::Cash | Gl::Prin | Gl::Feer | Gl::Xfer => self.net(g),
            _ => -self.net(g),
        }
    }
    pub fn principal(&self) -> Cents {
        self.bal(Gl::Prin)
    }
    pub fn monthly(&self) -> Cents {
        self.pi + self.esc_mo
    }

    /// Post one entry. Refuses anything unbalanced, repeated, or that overdraws principal, suspense or fees.
    pub fn post(&mut self, n: NewEntry, lines: Vec<Line>, periods: i32) -> Result<&Entry, LedgerError> {
        self.append(n, lines, periods, None)
    }

    fn append(&mut self, n: NewEntry, lines: Vec<Line>, periods: i32, rev: Option<String>) -> Result<&Entry, LedgerError> {
        if lines.iter().any(|l| l.dr < 0 || l.cr < 0) {
            return Err(LedgerError::Negative);
        }
        if lines.iter().map(|l| l.dr - l.cr).sum::<Cents>() != 0 {
            return Err(LedgerError::Unbalanced);
        }
        if self.ledger.iter().any(|e| e.key == n.key) {
            return Err(LedgerError::Duplicate);
        }
        let lines: Vec<Line> = lines.into_iter().filter(|l| l.dr != 0 || l.cr != 0).collect();
        for (g, name) in [(Gl::Prin, "principal"), (Gl::Sus, "suspense"), (Gl::Feer, "fees")] {
            let d: Cents = lines.iter().filter(|l| l.a == g).map(|l| if matches!(g, Gl::Sus) { l.cr - l.dr } else { l.dr - l.cr }).sum();
            if d < 0 && self.bal(g) + d < 0 {
                return Err(LedgerError::Overdrawn(name));
            }
        }
        self.ledger.push(Entry {
            id: n.id,
            eff: n.eff,
            posted: n.posted,
            by: n.by,
            code: n.code,
            memo: n.memo,
            src: n.src,
            key: n.key,
            periods,
            rev,
            rev_by: None,
            lines,
        });
        Ok(&self.ledger[self.ledger.len() - 1])
    }

    /// Suspense plus new money pays whole periods, oldest first. What is left waits in suspense.
    pub fn allocate(&self, amt: Cents, mode: Mode, today: NaiveDate) -> Allocation {
        let mut r = Allocation::default();
        let p = self.principal();
        match mode {
            Mode::Principal => {
                r.prin = amt.min(p);
                r.sus = amt - r.prin;
            }
            Mode::Escrow => r.esc = amt,
            Mode::Regular | Mode::Fees => {
                let held = self.bal(Gl::Sus);
                let mut pool = amt + held;
                while self.monthly() > 0 && p - r.prin > 0 && r.periods < 24 {
                    let i = month_interest(p - r.prin, self.rate);
                    let pr = (self.pi - i).max(0).min(p - r.prin);
                    let need = i + pr + self.esc_mo;
                    if pool < need {
                        break;
                    }
                    pool -= need;
                    r.int += i;
                    r.prin += pr;
                    r.esc += self.esc_mo;
                    r.periods += 1;
                    if add_months(self.next, r.periods) > add_months(today, 1) {
                        break;
                    }
                }
                if mode == Mode::Fees {
                    r.fee = pool.min(self.bal(Gl::Feer));
                    pool -= r.fee;
                }
                r.sus = pool - held;
            }
        }
        r
    }

    pub fn pay(&mut self, amt: Cents, mode: Mode, today: NaiveDate, mut n: NewEntry) -> Result<&Entry, LedgerError> {
        if self.paid.is_some() {
            return Err(LedgerError::PaidOff);
        }
        let r = self.allocate(amt, mode, today);
        n.code = match mode {
            Mode::Principal => "PMT-CURT",
            Mode::Escrow => "PMT-ESC",
            _ if r.periods > 0 => "PMT",
            _ => "PMT-PART",
        }
        .into();
        let sus = if r.sus >= 0 { cr(Gl::Sus, r.sus) } else { dr(Gl::Sus, -r.sus) };
        self.append(
            n,
            vec![dr(Gl::Cash, amt), cr(Gl::Int, r.int), cr(Gl::Prin, r.prin), cr(Gl::Esc, r.esc), cr(Gl::Feer, r.fee), sus],
            r.periods,
            None,
        )?;
        self.next = add_months(self.next, r.periods);
        Ok(&self.ledger[self.ledger.len() - 1])
    }

    /// Cancel an entry with an equal and opposite one. The original is never touched.
    pub fn reverse(&mut self, id: &str, mut n: NewEntry) -> Result<&Entry, LedgerError> {
        let i = self.ledger.iter().position(|e| e.id == id).ok_or(LedgerError::NotFound)?;
        if self.ledger[i].rev_by.is_some() || self.ledger[i].rev.is_some() {
            return Err(LedgerError::AlreadyReversed);
        }
        if self.paid.is_some() {
            return Err(LedgerError::PaidOff);
        }
        n.key = format!("rev-{id}");
        let (periods, rid) = (self.ledger[i].periods, n.id.clone());
        let lines = self.ledger[i].lines.iter().map(|l| Line { a: l.a, dr: l.cr, cr: l.dr }).collect();
        self.append(n, lines, 0, Some(id.to_string()))?;
        self.ledger[i].rev_by = Some(rid);
        self.next = add_months(self.next, -periods);
        Ok(&self.ledger[self.ledger.len() - 1])
    }

    /// Independent check of the whole subledger. Empty means it is sound.
    pub fn problems(&self) -> Vec<String> {
        let mut out = vec![];
        for e in &self.ledger {
            if e.lines.iter().map(|l| l.dr - l.cr).sum::<Cents>() != 0 {
                out.push(format!("Entry {} is out of balance", e.id));
            }
        }
        if self.principal() < 0 {
            out.push("Principal is negative".into());
        }
        if self.bal(Gl::Sus) < 0 {
            out.push("Suspense is negative".into());
        }
        let keys: HashSet<_> = self.ledger.iter().map(|e| &e.key).collect();
        if keys.len() != self.ledger.len() {
            out.push("Duplicate idempotency key".into());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::payment;
    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn n(k: &str) -> NewEntry {
        NewEntry {
            id: format!("E{k}"),
            eff: d("2026-12-01"),
            posted: "t".into(),
            by: "x".into(),
            code: "X".into(),
            memo: String::new(),
            src: String::new(),
            key: k.into(),
        }
    }
    fn acct() -> Account {
        let mut a = Account {
            rate: dec!(6),
            term: 360,
            pi: payment(20_000_000, dec!(6), 360),
            esc_mo: 30_000,
            next: d("2026-12-01"),
            ..Default::default()
        };
        a.post(n("board"), vec![dr(Gl::Prin, 20_000_000), cr(Gl::Esc, 90_000), cr(Gl::Xfer, 19_910_000)], 0).unwrap();
        a
    }
    const T: &str = "2026-12-05";

    #[test]
    fn full_payment_splits_and_moves_due_date() {
        let mut a = acct();
        let m = a.monthly();
        a.pay(m, Mode::Regular, d(T), n("p1")).unwrap();
        assert_eq!(a.bal(Gl::Int), 100_000);
        assert_eq!(a.principal(), 20_000_000 - (a.pi - 100_000));
        assert_eq!(a.bal(Gl::Esc), 120_000);
        assert_eq!((a.bal(Gl::Sus), a.next), (0, d("2027-01-01")));
    }
    #[test]
    fn partial_waits_in_suspense_then_completes() {
        let mut a = acct();
        let m = a.monthly();
        a.pay(50_000, Mode::Regular, d(T), n("p1")).unwrap();
        assert_eq!((a.bal(Gl::Sus), a.next, a.principal()), (50_000, d("2026-12-01"), 20_000_000));
        a.pay(m - 50_000, Mode::Regular, d(T), n("p2")).unwrap();
        assert_eq!((a.bal(Gl::Sus), a.next), (0, d("2027-01-01")));
    }
    #[test]
    fn same_key_posts_once() {
        let mut a = acct();
        a.pay(50_000, Mode::Regular, d(T), n("p1")).unwrap();
        assert_eq!(a.pay(50_000, Mode::Regular, d(T), n("p1")).unwrap_err(), LedgerError::Duplicate);
        assert_eq!(a.bal(Gl::Cash), 50_000);
    }
    #[test]
    fn reversal_restores_everything_and_keeps_history() {
        let mut a = acct();
        let (m, before) = (a.monthly(), (a.principal(), a.bal(Gl::Esc), a.next));
        a.pay(m, Mode::Regular, d(T), n("p1")).unwrap();
        a.reverse("Ep1", n("r")).unwrap();
        assert_eq!((a.principal(), a.bal(Gl::Esc), a.next), before);
        assert_eq!(a.ledger.len(), 3);
        assert_eq!(a.reverse("Ep1", n("r2")).unwrap_err(), LedgerError::AlreadyReversed);
        assert_eq!(a.reverse("Er", n("r3")).unwrap_err(), LedgerError::AlreadyReversed);
    }
    #[test]
    fn refuses_unbalanced_negative_and_overdrawn() {
        let mut a = acct();
        assert_eq!(a.post(n("a"), vec![dr(Gl::Cash, 1)], 0).unwrap_err(), LedgerError::Unbalanced);
        assert_eq!(a.post(n("a"), vec![dr(Gl::Cash, -1), cr(Gl::Esc, -1)], 0).unwrap_err(), LedgerError::Negative);
        assert_eq!(a.post(n("a"), vec![dr(Gl::Sus, 1), cr(Gl::Prin, 1)], 0).unwrap_err(), LedgerError::Overdrawn("suspense"));
        assert_eq!(a.ledger.len(), 1);
    }
    #[test]
    fn random_sequences_keep_the_ledger_sound() {
        // A small deterministic generator, so a failure can be repeated.
        let mut s = 42u64;
        let mut r = move |m: u64| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 33) % m
        };
        for run in 0..30 {
            let mut a = acct();
            for i in 0..40 {
                let k = format!("{run}-{i}");
                match r(5) {
                    0 => {
                        let e = a.ledger[r(a.ledger.len() as u64) as usize].id.clone();
                        if e != "Eboard" {
                            let _ = a.reverse(&e, n(&k));
                        }
                    }
                    1 => {
                        let _ = a.pay(r(500_000) as i64 + 1, Mode::Principal, d(T), n(&k));
                    }
                    2 => {
                        let _ = a.pay(r(90_000) as i64 + 1, Mode::Escrow, d(T), n(&k));
                    }
                    _ => {
                        let _ = a.pay(r(400_000) as i64 + 1, Mode::Regular, d(T), n(&k));
                    }
                }
                assert!(a.problems().is_empty(), "{:?}", a.problems());
            }
        }
    }
}
