//! Roles, permissions and product areas. Checked in Rust for every command.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Operator,
    Admin,
    Lo,
    Processor,
    Underwriter,
    Compliance,
    Closer,
    Funder,
    Servicing,
    Borrower,
    Partner,
}

macro_rules! perms { ($($v:ident = $s:literal),* $(,)?) => {
    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, PartialOrd, Ord)]
    pub enum Perm { $(#[serde(rename = $s)] $v),* }
    impl Perm {
        pub const ALL: &'static [Perm] = &[$(Perm::$v),*];
        pub fn key(self) -> &'static str { match self { $(Perm::$v => $s),* } }
    }
}}
perms! {
    LoanCreate = "loan.create", LoanEdit = "loan.edit", Doc = "doc", Order = "order", Lock = "lock", LockConfirm = "lock.confirm",
    Disclose = "disclose", Advance = "advance", CondSubmit = "cond.submit", CondClear = "cond.clear",
    Decide = "decide", HoldPlace = "hold.place", HoldRelease = "hold.release", Legal = "legal", Fraud = "fraud",
    Closing = "closing", Callback = "callback", Fund = "fund", Record = "record", Deliver = "deliver", Pay = "pay",
    Escrow = "escrow", Lossmit = "lossmit", Complaint = "complaint", Rule = "rule", Admin = "admin",
    Platform = "platform", Borrower = "borrower", Partner = "partner",
}

impl Perm {
    /// Giving someone one of these needs a second person once the organization is live.
    pub fn sensitive(self) -> bool {
        use Perm::*;
        matches!(self, Admin | Rule | Decide | CondClear | HoldRelease | LockConfirm | Callback | Fund | Deliver | Pay | Escrow)
    }
}

impl Role {
    pub fn default_perms(self) -> &'static [Perm] {
        use Perm::*;
        match self {
            Role::Operator => &[Platform],
            Role::Admin => &[Admin, LoanCreate],
            Role::Lo => &[LoanCreate, LoanEdit, Lock, Doc, Disclose, Advance, Order],
            Role::Processor => &[LoanCreate, LoanEdit, Doc, Order, CondSubmit, HoldPlace, Advance],
            Role::Underwriter => &[Doc, Decide, CondSubmit, CondClear, HoldPlace, Advance, Order],
            Role::Compliance => &[HoldPlace, HoldRelease, Legal, Disclose, Rule, Complaint, Fraud],
            Role::Closer => &[Closing, Callback, CondSubmit, Advance, Record, Disclose, HoldPlace],
            Role::Funder => &[Fund, LockConfirm, Record, Deliver, Advance, HoldPlace],
            Role::Servicing => &[Pay, Escrow, Lossmit, Complaint, HoldPlace],
            Role::Borrower => &[Borrower],
            Role::Partner => &[Partner],
        }
    }
    pub fn sees_servicing(self) -> bool {
        matches!(self, Role::Admin | Role::Compliance | Role::Servicing)
    }
    pub fn sees_origination(self) -> bool {
        !matches!(self, Role::Operator | Role::Borrower | Role::Partner)
    }
    /// Roles a tenant administrator may assign or edit.
    pub fn is_staff(self) -> bool {
        !matches!(self, Role::Operator | Role::Borrower | Role::Partner)
    }
    pub fn label(self) -> &'static str {
        match self {
            Role::Operator => "Platform operator",
            Role::Admin => "Tenant administrator",
            Role::Lo => "Loan officer",
            Role::Processor => "Processor",
            Role::Underwriter => "Underwriter",
            Role::Compliance => "Compliance and legal",
            Role::Closer => "Closer",
            Role::Funder => "Funding manager",
            Role::Servicing => "Servicing specialist",
            Role::Borrower => "Borrower",
            Role::Partner => "Title agent",
        }
    }
}
