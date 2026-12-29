//! Pure mortgage domain: no storage, no network, no clock of its own.
//! Money is always integer cents (`i64`). Rates and ratios are `Decimal`, never floating point.
pub mod access;
pub mod calc;
pub mod calendar;
pub mod flow;
pub mod gates;
pub mod ledger;
pub mod model;
pub mod money;
pub mod reference;
pub mod servicing;

pub use chrono::NaiveDate;
pub use rust_decimal::Decimal;
