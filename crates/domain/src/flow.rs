//! The part of the loan flow an organization designs itself. The built-in stages stay in order, because the law sets that order.
//! An organization adds its own stages and steps between them, and each loan keeps the published version it started with.
use crate::model::*;
use crate::reference::STAGES;

/// Built-in requirements an organization may leave out. The rest protect the borrower, the money or the record.
pub const OPTIONAL: [&str; 8] = ["rev", "v.employment", "v.assets", "appr", "apprv", "tr", "qc", "dl"];

impl FlowStep {
    pub fn applies(&self, l: &Loan) -> bool {
        (matches!(self.purpose.as_str(), "" | "all") || self.purpose == l.purpose.label())
            && (self.products.is_empty() || self.products.contains(&l.product))
            && (self.states.is_empty() || self.states.contains(&l.state))
            && l.amount >= self.min
            && (self.max == 0 || l.amount <= self.max)
    }
    pub fn key(&self) -> String {
        format!("c.{}", self.id)
    }
}
impl Flow {
    pub fn steps_at<'a>(&'a self, at: &'a str, l: &'a Loan) -> impl Iterator<Item = &'a FlowStep> + 'a {
        self.steps.iter().filter(move |s| s.at == at && s.applies(l))
    }
    pub fn off(&self, k: &str) -> bool {
        OPTIONAL.contains(&k) && self.built.iter().any(|b| b.k == k && b.off)
    }
    /// A stage with nothing to do for this loan is skipped.
    fn used(&self, s: &FlowStage, l: &Loan) -> bool {
        self.steps_at(&s.id, l).next().is_some()
    }
}

/// Where a loan goes when everything here is done.
pub fn next(l: &Loan, f: Option<&Flow>) -> (u8, Option<String>) {
    let Some(f) = f else { return (l.stage + 1, None) };
    let mut here = l.sub.is_none();
    for s in f.stages.iter().filter(|s| s.after == l.stage) {
        if here && f.used(s, l) {
            return (l.stage, Some(s.id.clone()));
        }
        here |= l.sub.as_ref() == Some(&s.id);
    }
    (l.stage + 1, None)
}
/// The name of a place in the flow.
pub fn name(stage: u8, sub: Option<&str>, f: Option<&Flow>) -> String {
    sub.and_then(|id| f?.stages.iter().find(|s| s.id == id))
        .map(|s| s.n.clone())
        .unwrap_or_else(|| STAGES[(stage as usize).min(STAGES.len() - 1)].into())
}
/// Every stage this loan passes through, in order.
pub fn path(l: &Loan, f: Option<&Flow>) -> Vec<(u8, Option<String>)> {
    let mut out = vec![];
    for i in 0..STAGES.len() as u8 {
        out.push((i, None));
        for s in f.into_iter().flat_map(|f| f.stages.iter().filter(move |s| s.after == i && f.used(s, l))) {
            out.push((i, Some(s.id.clone())));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn own_stages_run_in_order_and_empty_ones_are_skipped() {
        let st = |id: &str, after| FlowStage { id: id.into(), n: id.into(), after };
        let step = |at: &str, min| FlowStep { id: format!("s{at}"), at: at.into(), min, ..Default::default() };
        let f = Flow {
            v: 1,
            stages: vec![st("a", 2), st("b", 2), st("c", 2)],
            steps: vec![step("a", 0), step("b", 500), step("c", 0)],
            ..Default::default()
        };
        let mut l = Loan { stage: 2, amount: 100, ..Default::default() };
        assert_eq!(next(&l, None), (3, None));
        assert_eq!(next(&l, Some(&f)), (2, Some("a".into())));
        l.sub = Some("a".into());
        assert_eq!(next(&l, Some(&f)), (2, Some("c".into())), "b has nothing for a small loan");
        l.sub = Some("c".into());
        assert_eq!(next(&l, Some(&f)), (3, None));
        assert_eq!(path(&l, Some(&f)).len(), STAGES.len() + 2);
    }
}
