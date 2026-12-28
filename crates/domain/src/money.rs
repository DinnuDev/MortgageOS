//! Integer-cent money helpers.
use rust_decimal::prelude::*;

pub type Cents = i64;

/// Parse what a person types ("$1,234.5") into cents. Rejects anything that is not a plain amount.
pub fn parse_cents(s: &str) -> Option<Cents> {
    let s: String = s.chars().filter(|c| !matches!(c, '$' | ',') && !c.is_whitespace()).collect();
    let (neg, body) = match s.strip_prefix(['-', '−']) {
        Some(b) => (true, b),
        None => (false, s.as_str()),
    };
    let (whole, frac) = body.split_once('.').unwrap_or((body, ""));
    if (whole.is_empty() && frac.is_empty()) || frac.len() > 2 || whole.len() > 13 {
        return None;
    }
    if !whole.chars().chain(frac.chars()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let w: i64 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
    let f: i64 = format!("{frac:0<2}").parse().ok()?;
    let v = w * 100 + f;
    Some(if neg { -v } else { v })
}

fn group(n: i64) -> String {
    let d = n.to_string();
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn usd(c: Cents) -> String {
    let a = c.abs();
    format!("{}${}.{:02}", if c < 0 { "−" } else { "" }, group(a / 100), a % 100)
}

pub fn usd0(c: Cents) -> String {
    let a = (c.abs() + 50) / 100;
    format!("{}${}", if c < 0 { "−" } else { "" }, group(a))
}

/// Round half away from zero to whole cents.
pub fn round(d: Decimal) -> Cents {
    d.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero).to_i64().unwrap_or(0)
}

/// `amount * num / den`, rounded to cents.
pub fn frac(amount: Cents, num: i64, den: i64) -> Cents {
    round(Decimal::from(amount) * Decimal::from(num) / Decimal::from(den))
}

/// `a / b * 100`, or zero when `b` is zero.
pub fn percent(a: Cents, b: Cents) -> Decimal {
    if b == 0 {
        Decimal::ZERO
    } else {
        Decimal::from(a) * Decimal::ONE_HUNDRED / Decimal::from(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_typed_amounts() {
        assert_eq!(parse_cents("$1,234.5"), Some(123_450));
        assert_eq!(parse_cents("0"), Some(0));
        assert_eq!(parse_cents(".07"), Some(7));
        assert_eq!(parse_cents("-3.10"), Some(-310));
        for bad in ["", ".", "1.234", "12a", "1e5", "--1"] {
            assert_eq!(parse_cents(bad), None, "{bad}");
        }
    }
    #[test]
    fn formats() {
        assert_eq!(usd(123_456_789), "$1,234,567.89");
        assert_eq!(usd(-5), "−$0.05");
        assert_eq!(usd0(99_950), "$1,000");
    }
}
