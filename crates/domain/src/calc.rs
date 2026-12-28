//! Loan ratios, payments, pricing and program checks.
use crate::model::*;
use crate::money::{self, frac, percent, Cents};
use crate::reference::products;
use rust_decimal::{Decimal, MathematicalOps};
use rust_decimal_macros::dec;
use serde::Serialize;

/// Level monthly payment.
pub fn payment(principal: Cents, rate_pct: Decimal, months: u32) -> Cents {
    if months == 0 {
        return 0;
    }
    let r = rate_pct / dec!(1200);
    if r.is_zero() {
        return money::round(Decimal::from(principal) / Decimal::from(months));
    }
    let f = (Decimal::ONE + r).powu(months as u64);
    money::round(Decimal::from(principal) * r * f / (f - Decimal::ONE))
}

#[derive(Serialize, Debug, Clone)]
pub struct Ratios {
    pub pi: Cents,
    pub tax: Cents,
    pub ins: Cents,
    pub hoa: Cents,
    pub mi: Cents,
    pub inc: Cents,
    pub deb: Cents,
    pub house: Cents,
    pub ltv: Decimal,
    pub front: Decimal,
    pub dti: Decimal,
    pub assets: Cents,
    pub costs: Cents,
    pub down: Cents,
    pub ctc: Cents,
    pub residual: Cents,
    pub reserves: Decimal,
}

pub fn ratios(l: &Loan) -> Ratios {
    let pi = payment(l.amount, l.rate, l.term);
    let (tax, ins) = (frac(l.tax_yr, 1, 12), frac(l.ins_yr, 1, 12));
    let ltv = percent(l.amount, if l.price > 0 { l.value.min(l.price) } else { l.value });
    let mi =
        if (l.product.contains("Conventional") && ltv > dec!(80)) || l.product.contains("FHA") { frac(l.amount, 55, 120_000) } else { 0 };
    let inc: Cents = l.incomes.iter().filter(|i| i.used).map(|i| i.mo).sum();
    let deb: Cents = l.debts.iter().filter(|d| !d.omit).map(|d| d.mo).sum();
    let house = pi + tax + ins + l.hoa_mo + mi;
    let assets: Cents = l.assets.iter().map(|a| a.amt).sum();
    let costs = frac(l.amount, 24, 1000);
    let down = if l.purpose == Purpose::Purchase { l.price - l.amount } else { 0 };
    let ctc = (down + costs - l.earnest).max(0);
    Ratios {
        pi,
        tax,
        ins,
        hoa: l.hoa_mo,
        mi,
        inc,
        deb,
        house,
        ltv,
        front: percent(house, inc),
        dti: percent(house + deb, inc),
        assets,
        costs,
        down,
        ctc,
        residual: inc - house - deb,
        reserves: if house > 0 { Decimal::from((assets - ctc).max(0)) / Decimal::from(house) } else { Decimal::ZERO },
    }
}

pub fn product<'a>(t: &'a Tenant, name: &str) -> Option<&'a Product> {
    t.products.iter().find(|p| p.n == name)
}

/// Check a loan against the tenant's own program settings. Not an agency AUS.
pub fn program_check(l: &Loan, t: &Tenant, at: chrono::NaiveDate) -> Aus {
    let c = ratios(l);
    let p = product(t, &l.product).cloned().or_else(|| products().into_iter().next()).unwrap_or_default();
    let f = |name: &str, have: String, want: String, ok| Finding { name: name.into(), have, want, ok };
    let f = vec![
        f("Total debt ratio", format!("{:.2}%", c.dti), format!("at most {}%", p.dti.normalize()), c.inc > 0 && c.dti <= p.dti),
        f("Loan to value", format!("{:.2}%", c.ltv), format!("at most {}%", p.ltv.normalize()), c.ltv <= p.ltv),
        f("Credit score", l.score.to_string(), format!("at least {}", p.fico), l.score >= p.fico),
        f("Reserves", format!("{:.1} months", c.reserves), "at least 2 months".into(), c.reserves >= dec!(2)),
    ];
    let ok = f.iter().all(|x| x.ok);
    Aus { at: Some(at), rec: if ok { "Mock: eligible" } else { "Mock: refer to underwriter" }.into(), f }
}

#[derive(Serialize, Debug)]
pub struct Quote {
    pub adj: Vec<(String, Decimal)>,
    pub rate: Decimal,
    pub pi: Cents,
}

pub fn quote(l: &Loan, t: &Tenant, days: i64, points: Decimal) -> Quote {
    let c = ratios(l);
    let adj = vec![
        ("Base rate".into(), product(t, &l.product).map(|p| p.base).unwrap_or(l.rate)),
        (
            format!("Credit score {}", l.score),
            if l.score >= 740 {
                dec!(0)
            } else if l.score >= 700 {
                dec!(0.125)
            } else {
                dec!(0.375)
            },
        ),
        (
            format!("Loan to value {:.0}%", c.ltv),
            if c.ltv > dec!(90) {
                dec!(0.25)
            } else if c.ltv > dec!(80) {
                dec!(0.125)
            } else {
                dec!(0)
            },
        ),
        (
            "Occupancy".into(),
            match l.occ.as_str() {
                "Primary residence" => dec!(0),
                "Investment" => dec!(0.75),
                _ => dec!(0.375),
            },
        ),
        (
            format!("Lock period {days} days"),
            if days > 45 {
                dec!(0.125)
            } else if days < 30 {
                dec!(-0.125)
            } else {
                dec!(0)
            },
        ),
        (format!("Points {}", points.normalize()), dec!(-0.25) * points),
    ];
    let rate = adj.iter().map(|a| a.1).sum::<Decimal>().round_dp(3);
    Quote { pi: payment(l.amount, rate, l.term), adj, rate }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_payments() {
        // $100,000 at 6% for 30 years is the textbook $599.55.
        assert_eq!(payment(10_000_000, dec!(6), 360), 59_955);
        assert_eq!(payment(34_000_000, dec!(6.5), 360), 214_903);
        assert_eq!(payment(12_000, dec!(0), 12), 1_000);
    }
    #[test]
    fn mortgage_insurance_only_above_80() {
        let mut l = Loan {
            product: "Conventional 30-year".into(),
            amount: 8_000_000,
            value: 10_000_000,
            price: 10_000_000,
            rate: dec!(6),
            term: 360,
            ..Default::default()
        };
        assert_eq!(ratios(&l).mi, 0);
        l.amount += 1;
        assert!(ratios(&l).mi > 0);
    }
    #[test]
    fn no_income_never_passes() {
        let t = Tenant { products: products(), ..Default::default() };
        let l = Loan { product: "VA 30-year".into(), amount: 1, value: 100, score: 800, term: 360, ..Default::default() };
        assert!(!program_check(&l, &t, Default::default()).f[0].ok);
    }
}
