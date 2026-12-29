//! What must be true before a loan can leave its stage. One list drives tasks, attention and the Advance command.
use crate::access::Role;
use crate::calendar::{self as cal, DayKind};
use crate::flow;
use crate::model::*;
use crate::reference::{CHECKS, STAGES};
use chrono::NaiveDate;
use serde::Serialize;

/// Today, the tenant's calendar and its approved rule parameters.
#[derive(Clone, Copy)]
pub struct Policy<'a> {
    pub today: NaiveDate,
    pub hol: &'a [Holiday],
    pub rules: &'a [Rule],
    pub docs: &'a [DocReq],
    pub flows: &'a [Flow],
}
impl<'a> Policy<'a> {
    /// The flow version this loan started with. Loans from before the first published version have none.
    pub fn flow(&self, l: &Loan) -> Option<&'a Flow> {
        self.flows.iter().find(|f| f.v == l.flow)
    }
    pub fn param(&self, k: &str) -> i64 {
        self.rules.iter().find(|r| r.k == k).map(|r| r.at(self.today)).unwrap_or(0)
    }
    pub fn general(&self, d: NaiveDate, k: &str) -> NaiveDate {
        cal::add_business(d, self.param(k), DayKind::General, self.hol)
    }
    pub fn specific(&self, d: NaiveDate, k: &str) -> NaiveDate {
        cal::add_business(d, self.param(k), DayKind::Specific, self.hol)
    }
}

/// Everything about a loan that lives outside the loan record.
#[derive(Clone, Copy)]
pub struct File<'a> {
    pub loan: &'a Loan,
    pub docs: &'a [Document],
    pub cases: &'a [LegalCase],
}
impl<'a> File<'a> {
    pub fn docs(&self) -> impl Iterator<Item = &'a Document> + 'a {
        let id = self.loan.id.as_str();
        self.docs.iter().filter(move |d| d.loan == id)
    }
    pub fn required(&self, p: &Policy<'a>) -> Vec<&'a str> {
        let mut v: Vec<&str> = p
            .docs
            .iter()
            .filter(|r| r.applies == "all" || r.applies == self.loan.purpose.label())
            .filter(|r| r.product.is_empty() || r.product == self.loan.product)
            .map(|r| r.kind.as_str())
            .collect();
        let mut seen = std::collections::HashSet::new();
        v.retain(|k| seen.insert(*k));
        v
    }
    pub fn missing(&self, p: &Policy<'a>) -> Vec<&'a str> {
        self.required(p).into_iter().filter(|k| !self.docs().any(|d| d.kind == *k)).collect()
    }
    pub fn conflicts(&self) -> Vec<&'a Field> {
        self.docs().flat_map(|d| &d.fields).filter(|f| f.status == FieldStatus::Conflict).collect()
    }
    fn potential(&self) -> bool {
        self.cases.iter().any(|c| c.loan.as_deref() == Some(&self.loan.id) && c.status == CaseStatus::Potential)
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Gate {
    pub k: String,
    pub ok: bool,
    pub label: String,
    pub tab: &'static str,
    pub role: Role,
    pub why: String,
    /// The same thing phrased as work to do, with days allowed.
    pub task: String,
    pub days: i64,
    /// The organization's own step, finished by recording it.
    pub own: bool,
}

pub fn earliest_close(l: &Loan, p: &Policy) -> Date {
    let cd = p.specific(l.last_disc(DiscKind::CD)?.received?, "cd.wait");
    // The first Loan Estimate counts from the day it was sent, a revised one from the day it was received.
    let mut le = l.disc.iter().filter(|d| d.kind == DiscKind::LE);
    let first = le.next().map(|d| p.specific(d.sent, "le.wait"));
    let revised = le.last().and_then(|d| d.received).map(|r| p.specific(r, "le.rev"));
    [Some(cd), first, revised].into_iter().flatten().max()
}
pub fn rescission_ends(l: &Loan, p: &Policy) -> Date {
    if l.rescindable() {
        l.closing.signed.map(|s| p.specific(s, "rescission"))
    } else {
        None
    }
}
pub fn le_due(l: &Loan, p: &Policy) -> NaiveDate {
    p.general(l.applied, "le.days")
}
fn n(c: usize, w: &str) -> String {
    format!("{c} {w}{}", if c == 1 { "" } else { "s" })
}

pub fn gates(f: File, p: &Policy, stage: u8) -> Vec<Gate> {
    use Role::*;
    let l = f.loan;
    let mut g: Vec<Gate> = vec![];
    let mut a = |k: &str, ok, label: &str, tab, role, why: String| {
        let (task, days) = task_for(k);
        g.push(Gate { k: k.into(), ok, label: label.into(), tab, role, why, task: task.into(), days, own: false })
    };
    let no = String::new;
    let done = |k: &str| l.verif(k) == VerifStatus::Complete;
    let conds = |cats: &[CondCat]| {
        l.conds
            .iter()
            .filter(|c| cats.contains(&c.cat) && !matches!(c.status, CondStatus::Cleared | CondStatus::Waived))
            .collect::<Vec<_>>()
    };
    match stage {
        0 => {
            let le = l.last_disc(DiscKind::LE);
            a(
                "app",
                !l.name.is_empty() && !l.incomes.is_empty() && l.value > 0 && !l.addr.is_empty(),
                "Application is complete",
                "application",
                Lo,
                no(),
            );
            a("consent", l.consent, "Borrower authorization on file", "borrowers", Lo, "Needed before any credit pull".into());
            a(
                "le",
                le.is_some(),
                "Loan Estimate sent",
                "disclosures",
                Lo,
                if le.is_some() { no() } else { format!("Due {}", cal::fmt(le_due(l, p))) },
            );
            a("itp", l.itp.is_some(), "Intent to proceed received", "disclosures", Lo, no());
        }
        1 => {
            let miss = f.missing(p);
            a(
                "docs",
                miss.is_empty(),
                "Required documents received",
                "documents",
                Processor,
                if miss.is_empty() { no() } else { format!("Missing: {}", miss.join(", ")) },
            );
            let un = f.docs().filter(|d| d.fields.iter().any(|x| x.status != FieldStatus::Confirmed)).count();
            a(
                "rev",
                un == 0 && f.docs().next().is_some(),
                "Document fields reviewed",
                "documents",
                Processor,
                if un > 0 { format!("{} in {}", n(f.conflicts().len(), "conflict"), n(un, "document")) } else { no() },
            );
            for (k, key, label) in [
                ("v.credit", "credit", "Credit report verified"),
                ("v.identity", "identity", "Identity and SSN verified"),
                ("v.employment", "employment", "Employment verified"),
                ("v.assets", "assets", "Assets and deposits verified"),
            ] {
                a(
                    k,
                    done(key),
                    label,
                    "verification",
                    Processor,
                    match l.verif(key) {
                        VerifStatus::Ordered => "Waiting for the provider".into(),
                        VerifStatus::Review => "Result needs a reviewer".into(),
                        _ => no(),
                    },
                );
            }
            a("title", l.title.status != TitleStatus::None, "Title ordered", "title", Processor, no());
            a("appr", l.appraisal.status != AppraisalStatus::None, "Appraisal ordered", "property", Processor, no());
        }
        2 => {
            a("aus", l.aus.is_some(), "Automated underwriting run", "underwriting", Underwriter, no());
            let d = l.decision.as_ref();
            a(
                "dec",
                d.is_some_and(|d| d.kind == "Approved"),
                "Underwriting decision: approved",
                "underwriting",
                Underwriter,
                d.map(|d| format!("Current decision: {}", d.kind)).unwrap_or_default(),
            );
        }
        3 => {
            let o = conds(&[CondCat::PriorToDocs]);
            a(
                "ptd",
                o.is_empty(),
                "Prior-to-documents conditions cleared",
                "conditions",
                if o.iter().any(|c| c.status == CondStatus::Submitted) { Underwriter } else { Processor },
                if o.is_empty() { no() } else { format!("{} left", n(o.len(), "condition")) },
            );
            let ex = l.title.exc.iter().filter(|x| x.curative && x.status == ExcStatus::Open).count();
            let back = !matches!(l.title.status, TitleStatus::None | TitleStatus::Ordered);
            a(
                "texc",
                back && ex == 0,
                "Title clear of curative items",
                "title",
                Processor,
                if ex > 0 {
                    format!("{} to cure", n(ex, "exception"))
                } else if !back {
                    "Commitment not back yet".into()
                } else {
                    no()
                },
            );
            a("apprv", l.appraisal.status == AppraisalStatus::Reviewed, "Appraisal reviewed", "property", Underwriter, no());
            a("flood", done("flood"), "Flood determination on file", "verification", Processor, no());
            let ok = l.lock.status == LockStatus::Locked && l.lock.expires.is_some_and(|e| e >= p.today);
            a(
                "lock",
                ok,
                "Rate locked",
                "pricing",
                Lo,
                match l.lock.expires {
                    Some(e) if !ok && l.lock.status == LockStatus::Locked => format!("Lock expired {}", cal::fmt(e)),
                    _ => no(),
                },
            );
            a("legal", !f.potential(), "Potential legal matches resolved", "legal", Compliance, no());
        }
        4 => {
            let cd = l.last_disc(DiscKind::CD);
            let er = earliest_close(l, p);
            a("hz", l.closing.hazard, "Hazard insurance bound", "closing", Closer, no());
            a("agent", !l.closing.agent.is_empty(), "Settlement agent confirmed", "closing", Closer, no());
            a("cd", cd.is_some(), "Closing Disclosure sent", "disclosures", Closer, no());
            a(
                "cdr",
                cd.is_some_and(|d| d.received.is_some_and(|r| r <= p.today)),
                "Closing Disclosure received by borrower",
                "disclosures",
                Closer,
                no(),
            );
            a(
                "wait",
                matches!((l.closing.date, er), (Some(c), Some(e)) if c >= e),
                "Closing date meets the waiting period",
                "closing",
                Closer,
                match (er, l.closing.date) {
                    (Some(e), _) => format!("Earliest closing {}", cal::fmt_long(e)),
                    (_, None) => "No closing date set".into(),
                    _ => no(),
                },
            );
        }
        5 => {
            a("sign", l.closing.signed.is_some(), "Closing package signed", "closing", Closer, no());
            a("cash", l.closing.cash, "Cash to close confirmed", "closing", Closer, no());
            let o = conds(&[CondCat::PriorToFunding, CondCat::AtClosing]);
            a(
                "ptf",
                o.is_empty(),
                "Prior-to-funding conditions cleared",
                "conditions",
                if o.iter().any(|c| c.status == CondStatus::Submitted) { Underwriter } else { Closer },
                if o.is_empty() { no() } else { format!("{} left", n(o.len(), "condition")) },
            );
            if l.rescindable() {
                let r = rescission_ends(l, p);
                a(
                    "resc",
                    r.is_some_and(|r| p.today > r),
                    "Rescission period ended",
                    "closing",
                    Closer,
                    r.map(|r| format!("Ends at midnight {}", cal::fmt_long(r))).unwrap_or("Starts at signing".into()),
                );
            }
            a("cb", l.funding.callback.is_some(), "Wire instructions verified by callback", "funding", Closer, no());
            a("fa", l.funding.approved.is_some(), "Funding authorized by a second person", "funding", Funder, no());
            a("fd", l.funding.funded.is_some(), "Simulated disbursement recorded", "funding", Funder, no());
        }
        6 => {
            a("rs", l.record.status != RecordStatus::None, "Recording package submitted", "recording", Closer, no());
            a("rc", l.record.status == RecordStatus::Recorded, "Recording confirmed", "recording", Closer, no());
        }
        7 => {
            let tr: Vec<&str> = l.post.trailing.iter().filter(|t| t.rec.is_none()).map(|t| t.n.as_str()).collect();
            a("tr", tr.is_empty(), "Trailing documents received", "postclosing", Closer, tr.join(", "));
            a("qc", l.post.qc.as_deref() == Some("Pass"), "Post-closing quality review passed", "postclosing", Underwriter, no());
            a("dl", l.post.delivery == DeliveryStatus::Purchased, "Purchased by investor", "postclosing", Funder, no());
            a("bd", l.post.boarded.is_some(), "Boarded to servicing", "servicing", Servicing, no());
        }
        _ => {}
    }
    if let Some(fl) = p.flow(l) {
        g.retain(|x| !fl.off(&x.k));
        for x in &mut g {
            if let Some(b) = fl.built.iter().find(|b| b.k == x.k) {
                x.role = b.role.unwrap_or(x.role);
                x.days = if b.days > 0 { b.days } else { x.days };
            }
        }
        g.extend(own_steps(fl, &stage.to_string(), l));
    }
    g
}
fn own_steps(f: &Flow, at: &str, l: &Loan) -> Vec<Gate> {
    f.steps_at(at, l)
        .map(|s| Gate {
            k: s.key(),
            ok: l.steps.contains_key(&s.id),
            label: s.n.clone(),
            tab: "overview",
            role: s.role.unwrap_or(Role::Processor),
            why: String::new(),
            task: s.n.clone(),
            days: s.days,
            own: true,
        })
        .collect()
}
/// What this loan needs where it is now, in a built-in stage or one the organization added.
pub fn current(f: File, p: &Policy) -> Vec<Gate> {
    let l = f.loan;
    if l.stage > 7 {
        return vec![];
    }
    match (&l.sub, p.flow(l)) {
        (Some(s), Some(fl)) => own_steps(fl, s, l),
        _ => gates(f, p, l.stage),
    }
}
/// Where the loan goes next.
pub fn next(l: &Loan, p: &Policy) -> (u8, Option<String>) {
    flow::next(l, p.flow(l))
}

pub fn blocking(f: File, p: &Policy) -> Vec<Gate> {
    if f.loan.closed.is_some() || f.loan.stage > 7 {
        return vec![];
    }
    current(f, p).into_iter().filter(|g| !g.ok).collect()
}

#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    Closed,
    Hold(String),
    Missing(usize),
}
/// The only way a loan changes stage. Holds win over everything else.
pub fn can_advance(f: File, p: &Policy) -> Result<(), Stop> {
    if f.loan.closed.is_some() || f.loan.stage as usize >= STAGES.len() - 1 {
        return Err(Stop::Closed);
    }
    if let Some(h) = f.loan.holds_open().next() {
        return Err(Stop::Hold(h.kind.clone()));
    }
    match blocking(f, p).len() {
        0 => Ok(()),
        n => Err(Stop::Missing(n)),
    }
}

/// Why a person needs to look at this loan now, if they do.
pub fn attention(f: File, p: &Policy) -> Option<String> {
    let l = f.loan;
    if l.closed.is_some() {
        return None;
    }
    if let Some(h) = l.holds_open().next() {
        return Some(format!("{} hold", h.kind));
    }
    if let Some(c) = f.conflicts().first() {
        return Some(format!("{} conflict", if c.k == "income" { "Income" } else { &c.label }));
    }
    if f.potential() {
        return Some("Potential legal match".into());
    }
    if let (LockStatus::Locked, Some(e), true) = (l.lock.status, l.lock.expires, l.stage < 6) {
        let d = cal::diff(p.today, e);
        if d < 0 {
            return Some("Lock expired".into());
        }
        if d <= 5 {
            return Some(format!("Lock expires {}", cal::fmt(e)));
        }
    }
    if CHECKS.iter().any(|c| l.verif(c.0) == VerifStatus::Review) {
        return Some("Verification to review".into());
    }
    if l.stage == 3 && l.title.exc.iter().any(|x| x.curative && x.status == ExcStatus::Open) {
        return Some("Title exception".into());
    }
    None
}

/// The gate phrased as work to do, with days allowed.
pub fn task_for(k: &str) -> (&'static str, i64) {
    match k {
        "app" => ("Complete the application", 3),
        "consent" => ("Get borrower authorization", 2),
        "le" => ("Send the Loan Estimate", 1),
        "itp" => ("Get intent to proceed", 4),
        "docs" => ("Collect missing documents", 3),
        "rev" => ("Review document fields", 1),
        "v.credit" => ("Verify credit", 2),
        "v.identity" => ("Verify identity", 1),
        "v.employment" => ("Verify employment", 3),
        "v.assets" => ("Verify assets", 3),
        "title" => ("Order title", 1),
        "appr" => ("Order the appraisal", 1),
        "aus" => ("Run underwriting", 1),
        "dec" => ("Make the underwriting decision", 2),
        "ptd" => ("Clear prior-to-documents conditions", 4),
        "texc" => ("Cure title exceptions", 5),
        "apprv" => ("Review the appraisal", 2),
        "flood" => ("Get the flood determination", 2),
        "lock" => ("Lock the rate", 1),
        "legal" => ("Resolve the possible legal match", 1),
        "hz" => ("Bind hazard insurance", 2),
        "agent" => ("Confirm the settlement agent", 2),
        "cd" => ("Send the Closing Disclosure", 1),
        "cdr" => ("Confirm the Closing Disclosure was received", 1),
        "wait" => ("Set a closing date after the waiting period", 2),
        "sign" => ("Get the closing package signed", 3),
        "cash" => ("Confirm cash to close", 2),
        "ptf" => ("Clear prior-to-funding conditions", 2),
        "resc" => ("Wait for the rescission period to end", 4),
        "cb" => ("Verify wire instructions by callback", 1),
        "fa" => ("Authorize funding", 1),
        "fd" => ("Record the simulated disbursement", 1),
        "rs" => ("Submit the recording package", 1),
        "rc" => ("Confirm recording", 5),
        "tr" => ("Collect trailing documents", 5),
        "qc" => ("Do the quality review", 3),
        "dl" => ("Deliver to the investor", 4),
        "bd" => ("Board to servicing", 1),
        _ => ("Finish this step", 3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference;
    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    fn with<T>(today: &str, f: impl FnOnce(&Policy) -> T) -> T {
        let (hol, rules, docs) = (reference::federal_holidays(), reference::rules(), reference::doc_reqs());
        f(&Policy { today: d(today), hol: &hol, rules: &rules, docs: &docs, flows: &[] })
    }
    fn file(l: &Loan) -> File<'_> {
        File { loan: l, docs: &[], cases: &[] }
    }

    #[test]
    fn hold_blocks_even_when_every_gate_passes() {
        let mut l = Loan { stage: 6, record: Recording { status: RecordStatus::Recorded, ..Default::default() }, ..Default::default() };
        with("2026-12-28", |p| {
            assert_eq!(can_advance(file(&l), p), Ok(()));
            l.holds.push(Hold { kind: "Legal".into(), ..Default::default() });
            assert_eq!(can_advance(file(&l), p), Err(Stop::Hold("Legal".into())));
        });
    }
    #[test]
    fn closing_date_must_clear_the_waiting_period() {
        let mut l = Loan { stage: 4, ..Default::default() };
        l.disc.push(Disclosure {
            id: "x".into(),
            kind: DiscKind::CD,
            v: 1,
            sent: d("2026-12-29"),
            method: "E-sign".into(),
            received: Some(d("2026-12-29")),
            why: None,
        });
        with("2026-12-29", |p| {
            let wait = |l: &Loan| gates(file(l), p, 4).into_iter().find(|g| g.k == "wait").unwrap().ok;
            l.closing.date = Some(d("2027-01-01"));
            assert!(!wait(&l));
            l.closing.date = Some(d("2027-01-02"));
            assert!(wait(&l));
        });
    }
    #[test]
    fn closing_waits_seven_business_days_after_the_first_estimate() {
        let mut l = Loan { stage: 4, ..Default::default() };
        let mut send = |kind, sent: &str| {
            l.disc.push(Disclosure {
                id: sent.into(),
                kind,
                v: 1,
                sent: d(sent),
                method: "E-sign".into(),
                received: Some(d(sent)),
                why: None,
            })
        };
        send(DiscKind::LE, "2026-12-07");
        send(DiscKind::CD, "2026-12-08");
        // Tue 8 to Tue 15, skipping Sunday 13.
        with("2026-12-09", |p| assert_eq!(earliest_close(&l, p), Some(d("2026-12-15"))));
    }
    #[test]
    fn rescission_applies_to_primary_refinance_only() {
        let mut l = Loan { stage: 5, purpose: Purpose::Refinance, occ: "Primary residence".into(), ..Default::default() };
        l.closing.signed = Some(d("2026-12-29"));
        let ok = |l: &Loan, day: &str| with(day, |p| gates(file(l), p, 5).into_iter().find(|g| g.k == "resc").map(|g| g.ok));
        assert_eq!(ok(&l, "2027-01-02"), Some(false));
        assert_eq!(ok(&l, "2027-01-03"), Some(true));
        l.purpose = Purpose::Purchase;
        assert_eq!(ok(&l, "2027-01-03"), None);
    }
    #[test]
    fn mailed_disclosure_is_not_received_early() {
        let mut l = Loan { stage: 4, ..Default::default() };
        l.disc.push(Disclosure {
            id: "x".into(),
            kind: DiscKind::CD,
            v: 1,
            sent: d("2026-12-28"),
            method: "Mail".into(),
            received: Some(d("2026-12-31")),
            why: None,
        });
        with("2026-12-28", |p| assert!(!gates(file(&l), p, 4).iter().find(|g| g.k == "cdr").unwrap().ok));
    }
}
