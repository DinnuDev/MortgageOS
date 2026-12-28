//! Business-day arithmetic from the tenant's own calendar.
use crate::model::Holiday;
use chrono::{Datelike, Days, Months, NaiveDate, Weekday};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DayKind {
    /// Days the tenant's offices are open.
    General,
    /// Every day except Sundays and legal public holidays.
    Specific,
}

pub fn add(d: NaiveDate, n: i64) -> NaiveDate {
    if n >= 0 {
        d.checked_add_days(Days::new(n as u64)).unwrap_or(d)
    } else {
        d.checked_sub_days(Days::new(n.unsigned_abs())).unwrap_or(d)
    }
}

pub fn add_months(d: NaiveDate, n: i32) -> NaiveDate {
    if n >= 0 {
        d.checked_add_months(Months::new(n as u32)).unwrap_or(d)
    } else {
        d.checked_sub_months(Months::new(n.unsigned_abs())).unwrap_or(d)
    }
}

pub fn first_of_month(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

/// Days from `a` to `b`.
pub fn diff(a: NaiveDate, b: NaiveDate) -> i64 {
    (b - a).num_days()
}

pub fn is_business_day(d: NaiveDate, kind: DayKind, hol: &[Holiday]) -> bool {
    match kind {
        DayKind::Specific => d.weekday() != Weekday::Sun && !hol.iter().any(|h| h.d == d && h.legal),
        DayKind::General => !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) && !hol.iter().any(|h| h.d == d && h.closed),
    }
}

pub fn add_business(mut d: NaiveDate, n: i64, kind: DayKind, hol: &[Holiday]) -> NaiveDate {
    let mut left = n;
    while left > 0 {
        d = add(d, 1);
        if is_business_day(d, kind, hol) {
            left -= 1;
        }
    }
    d
}

pub fn fmt(d: NaiveDate) -> String {
    d.format("%b %-d").to_string()
}
pub fn fmt_long(d: NaiveDate) -> String {
    d.format("%a, %b %-d, %Y").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference::federal_holidays;
    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }
    #[test]
    fn specific_days_count_saturday_and_skip_new_year() {
        let h = federal_holidays();
        // Tue Dec 29: Wed 30, Thu 31, (Fri Jan 1 legal holiday), Sat Jan 2.
        assert_eq!(add_business(d("2026-12-29"), 3, DayKind::Specific, &h), d("2027-01-02"));
        // General days skip the weekend too: Wed 30, Thu 31, Mon Jan 4.
        assert_eq!(add_business(d("2026-12-29"), 3, DayKind::General, &h), d("2027-01-04"));
    }
    #[test]
    fn office_closure_moves_general_days_only() {
        let h = vec![Holiday { d: d("2027-03-02"), n: "Closed".into(), legal: false, closed: true }];
        assert_eq!(add_business(d("2027-03-01"), 1, DayKind::General, &h), d("2027-03-03"));
        assert_eq!(add_business(d("2027-03-01"), 1, DayKind::Specific, &h), d("2027-03-02"));
    }
}
