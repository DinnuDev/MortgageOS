//! Persistent shapes. Field names on the wire are the ones the screens read.
use crate::access::{Perm, Role};
use crate::money::Cents;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

macro_rules! model { ($($(#[$m:meta])* $n:ident { $($(#[$fm:meta])* $f:ident : $t:ty),* $(,)? })*) => { $(
    $(#[$m])* #[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
    #[serde(rename_all = "camelCase", default)]
    pub struct $n { $($(#[$fm])* pub $f: $t),* }
)* } }
macro_rules! states { ($($n:ident { $first:ident $(, $v:ident)* $(,)? })*) => { $(
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum $n { #[default] $first, $($v),* }
)* } }

pub type Date = Option<NaiveDate>;

states! {
    VerifStatus { None, Ordered, Review, Complete }
    TitleStatus { None, Ordered, Commitment, Clear }
    ExcStatus { Open, Accepted, Cleared }
    ReqStatus { Open, Cleared }
    AppraisalStatus { None, Ordered, Received, Reviewed }
    CondStatus { Open, Submitted, Cleared, Waived }
    LockStatus { Floating, Requested, Locked }
    RecordStatus { None, Submitted, Recorded }
    DeliveryStatus { None, Delivered, Purchased }
    FieldStatus { Review, Confirmed, Conflict }
    CaseStatus { Potential, Verified, NotMatch, Closed }
    AlertStatus { Open, Explained, Confirmed }
    LmStatus { Incomplete, Complete, Offered, Accepted, Declined, Denied }
    ConnStatus { Draft, Testing, Tested, Active, Degraded, Error, Disabled }
    RuleStatus { Draft, Approved }
    GrantStatus { Requested, Approved, Refused, Ended }
    ReqState { New, Open, Closed }
    TenantStatus { Draft, Submitted, Provisioning, ConfigurationRequired, IntegrationTesting, ComplianceReview, ReadyForApproval, Active, Suspended, Offboarding, Closed }
}
impl TenantStatus {
    pub fn label(self) -> String {
        let s = serde_json::to_value(self).ok().and_then(|v| v.as_str().map(|s| s.replace('_', " "))).unwrap_or_default();
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Purpose {
    #[default]
    Purchase,
    Refinance,
}
impl Purpose {
    pub fn label(self) -> &'static str {
        if self == Purpose::Purchase {
            "Purchase"
        } else {
            "Refinance"
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CondCat {
    #[default]
    #[serde(rename = "Prior to documents")]
    PriorToDocs,
    #[serde(rename = "At closing")]
    AtClosing,
    #[serde(rename = "Prior to funding")]
    PriorToFunding,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiscKind {
    LE,
    CD,
}
impl DiscKind {
    pub fn label(self) -> &'static str {
        if self == DiscKind::LE {
            "Loan Estimate"
        } else {
            "Closing Disclosure"
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReqClass {
    NOE,
    RFI,
    CMP,
}
impl ReqClass {
    pub fn label(self) -> &'static str {
        match self {
            Self::NOE => "Notice of error",
            Self::RFI => "Information request",
            Self::CMP => "General complaint",
        }
    }
}

model! {
    /// Who did something and when.
    Mark { by: String, #[serde(skip_serializing_if = "String::is_empty")] name: String, at: Date, #[serde(skip_serializing_if = "String::is_empty")] note: String }
    Event { at: Date, x: String, by: String }
    Message { at: String, x: String, by: String }

    Holiday { d: NaiveDate, n: String, legal: bool, closed: bool }
    Product { n: String, on: bool, ltv: Decimal, dti: Decimal, fico: i32, term: u32, base: Decimal }
    DocReq { #[serde(rename = "type")] kind: String, #[serde(rename = "for")] applies: String }
    Workflow { k: String, n: String, v: u32, on: bool, applies: String, sla: u32 }
    Template { n: String, k: String, v: u32, body: String }
    Sso { on: bool, issuer: String, client: String }
    Retention { loan: u32, serv: u32, comms: u32, audit: u32 }
    StatusChange { s: TenantStatus, at: Date, by: String }
    Tenant {
        id: String, name: String, dba: String, #[serde(rename = "type")] kind: String, entity: String, nmls: String, addr: String,
        contact: String, email: String, status: TenantStatus, tier: String, ver: String, mods: Vec<String>, states: Vec<String>,
        profile: bool, products: Vec<Product>, prod_ok: bool, sec_ok: bool, tpl_ok: bool, data_ok: bool, admin_sign: Option<Mark>,
        op_sign: Option<Mark>, mfa: String, sso: Sso, session: u32, retention: Retention, holidays: Vec<Holiday>, doc_req: Vec<DocReq>,
        wfs: Vec<Workflow>, tpl: Vec<Template>, roles: BTreeMap<Role, Vec<Perm>>, history: Vec<StatusChange>, prov_n: usize,
        created: Date, exports: Vec<Event>, off_req: bool, made: bool,
    }
    Branch { id: String, name: String, state: String, addr: String, mgr: String }
    RuleChange { param: i64, eff: Date, why: String, by: String, name: String }
    Rule { id: String, k: String, n: String, unit: String, param: i64, src: String, url: String, v: u32, eff: Date, owner: String, by: Option<String>, status: RuleStatus, next: Option<RuleChange> }

    Income { kind: String, emp: String, mo: Cents, #[serde(rename = "use")] used: bool }
    Debt { n: String, kind: String, bal: Cents, mo: Cents, omit: bool }
    Asset { n: String, amt: Cents }
    Hold { id: String, #[serde(rename = "type")] kind: String, reason: String, by: String, at: Date, released: Option<Mark> }
    Verif { status: VerifStatus, at: Date, prov: String, result: String, exp: Date }
    TitleReq { id: String, text: String, status: ReqStatus, ev: String }
    TitleExc { id: String, text: String, kind: String, curative: bool, status: ExcStatus, ev: String, asked: Date, agent_ev: String }
    ChainItem { d: Date, i: String, n: String, p: String }
    Title { status: TitleStatus, ordered: Date, agent: String, vesting: String, legal: String, eff: Date, chain: Vec<ChainItem>, reqs: Vec<TitleReq>, exc: Vec<TitleExc> }
    Appraisal { status: AppraisalStatus, value: Cents, ordered: Date, recv: Date, by: String, rov: String }
    PropCheck { n: String, res: Option<String> }
    Finding { name: String, have: String, want: String, ok: bool }
    Aus { at: Date, rec: String, f: Vec<Finding> }
    Decision { #[serde(rename = "type")] kind: String, at: Date, by: String, note: String }
    Adverse { due: Date, sent: Date }
    Condition { id: String, cat: CondCat, text: String, status: CondStatus, ev: String, by: String, sub: String }
    Lock { status: LockStatus, rate: Decimal, days: i64, at: Date, expires: Date, by: String, log: Vec<Event> }
    Closing { date: Date, agent: String, hazard: bool, cash: bool, signed: Date }
    Funding { callback: Option<Mark>, approved: Option<Mark>, funded: Date, amount: Cents }
    Recording { status: RecordStatus, inst: String, at: Date, sent: Date }
    Trailing { n: String, rec: Date }
    PostClose { trailing: Vec<Trailing>, qc: Option<String>, qc_by: String, delivery: DeliveryStatus, investor: String, boarded: Option<String> }
    Declarations { primary: String, bk: String, suit: String }
    Loan {
        id: String, name: String, co: Option<String>, email: String, purpose: Purpose, product: String, occ: String, ptype: String,
        addr: String, city: String, state: String, zip: String, value: Cents, price: Cents, amount: Cents, rate: Decimal, term: u32,
        tax_yr: Cents, ins_yr: Cents, hoa_mo: Cents, earnest: Cents, score: i32, stage: u8, applied: NaiveDate, lo: String,
        incomes: Vec<Income>, debts: Vec<Debt>, assets: Vec<Asset>, decl: Declarations, consent: bool, holds: Vec<Hold>,
        verifs: BTreeMap<String, Verif>, title: Title, appraisal: Appraisal, checks: Vec<PropCheck>, aus: Option<Aus>,
        decision: Option<Decision>, adverse: Option<Adverse>, conds: Vec<Condition>, lock: Lock, disc: Vec<Disclosure>, itp: Date,
        closing: Closing, funding: Funding, record: Recording, post: PostClose, msgs: Vec<Message>, closed: Option<String>,
        income_src: String, recheck: Option<String>,
    }
    Field { k: String, label: String, val: String, p: u32, conf: u32, status: FieldStatus, #[serde(skip_serializing_if = "Option::is_none")] app: Option<String>, by: String, dec: String }
    FieldEdit { k: String, from: String, to: String, by: String, at: String }
    Document { id: String, loan: String, #[serde(rename = "type")] kind: String, name: String, pages: u32, at: Date, by: String, fields: Vec<Field>, ver: u32, hist: Vec<FieldEdit> }
    LegalCase { id: String, loan: Option<String>, acct: Option<String>, kind: String, status: CaseStatus, who: String, chapter: String, court: String, no: String, filed: Date, basis: Vec<(String, String)>, at: Date, events: Vec<Event> }
    Alert { id: String, loan: String, kind: String, text: String, score: String, status: AlertStatus, at: Date, log: Vec<String> }
    Prequal { inc: Cents, debt: Cents, down: Cents, score: i32, pay: Cents, dti: Decimal, ltv: Decimal }
    Lead { id: String, name: String, src: String, purpose: Purpose, value: Cents, status: String, phone: String, next: Date, log: Vec<Message>, at: Date, pq: Option<Prequal>, loan: Option<String> }
    Task { id: String, key: Option<String>, title: String, why: String, href: String, #[serde(rename = "ref")] reference: String, who: String, role: Option<Role>, owner: Option<String>, due: NaiveDate, done: Option<String>, done_by: String }
    Note { id: String, text: String, href: String, at: String, read: bool }
    User { id: String, name: String, role: Option<Role>, email: String, branch: String, mfa: bool, off: bool, invited: bool, loan: Option<String> }

    TestCheck { n: String, ok: bool, w: String }
    ConnTest { at: Date, ok: bool, checks: Vec<TestCheck> }
    /// A provider connection. The credential itself is never here, only an opaque reference.
    Connection { id: String, cat: String, name: String, env: String, status: ConnStatus, was: ConnStatus, #[serde(rename = "ref")] secret_ref: String, acct: String, branch: String, scopes: Vec<String>, exp: NaiveDate, last_ok: Date, fails: u32, #[serde(rename = "use")] used: u32, at: Date, tests: Vec<ConnTest> }
    ProviderCall { id: String, conn: String, op: String, status: String, ms: u32, at: String, by: String, purpose: String, idem: String }
    Webhook { id: String, cat: String, ev: String, status: String, at: Date }
    Grant { id: String, t: String, purpose: String, scope: String, hours: i64, by: String, at: Date, status: GrantStatus, until: Option<i64> }
    Incident { id: String, title: String, sev: String, tenants: String, at: Date, status: String }

    Bill { name: String, amt: Cents, n: u32, months: Vec<u32> }
    Early { live: Date, write: Date }
    Foreclosure { stage: String, mil: Date, events: Vec<Event> }
    Bankruptcy { chapter: String, no: String, filed: Date, poc: String, plan: Cents, pre: Cents, recv: Cents, trustee: String }
    Account { id: String, loan: Option<String>, name: String, email: String, addr: String, orig: Cents, rate: Decimal, term: u32, pi: Cents, esc_mo: Cents, investor: String, autopay: bool, bills: Vec<Bill>, next: NaiveDate, first: NaiveDate, paid: Date, release: Date, notes: Vec<Message>, early: Early, fc: Option<Foreclosure>, bk: Option<Bankruptcy>, ledger: Vec<Entry> }
    LmDoc { n: String, rec: Date }
    LossMit { id: String, acct: String, at: Date, need: Vec<LmDoc>, status: LmStatus, option: Option<String>, events: Vec<Event> }
    Request { id: String, acct: String, text: String, cls: Option<ReqClass>, at: NaiveDate, ack: Date, resp: Date, ext: bool, status: ReqState, events: Vec<Event> }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Disclosure {
    pub id: String,
    pub kind: DiscKind,
    pub v: u32,
    pub sent: NaiveDate,
    pub method: String,
    pub received: Date,
    pub why: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Gl {
    Cash,
    Prin,
    Int,
    Esc,
    Sus,
    Fee,
    Feer,
    Xfer,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Line {
    pub a: Gl,
    pub dr: Cents,
    pub cr: Cents,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub eff: NaiveDate,
    pub posted: String,
    pub by: String,
    pub code: String,
    pub memo: String,
    pub src: String,
    /// Idempotency key, unique within the account.
    pub key: String,
    pub periods: i32,
    pub rev: Option<String>,
    /// Derived from the reversing entry when loaded; the original row is never changed.
    pub rev_by: Option<String>,
    pub lines: Vec<Line>,
}

impl Loan {
    pub fn holds_open(&self) -> impl Iterator<Item = &Hold> {
        self.holds.iter().filter(|h| h.released.is_none())
    }
    pub fn on_hold(&self) -> bool {
        self.holds_open().next().is_some()
    }
    pub fn verif(&self, k: &str) -> VerifStatus {
        self.verifs.get(k).map(|v| v.status).unwrap_or_default()
    }
    pub fn last_disc(&self, k: DiscKind) -> Option<&Disclosure> {
        self.disc.iter().rev().find(|d| d.kind == k)
    }
    pub fn note_rate(&self) -> Decimal {
        if self.lock.rate.is_zero() {
            self.rate
        } else {
            self.lock.rate
        }
    }
    pub fn rescindable(&self) -> bool {
        self.purpose == Purpose::Refinance && self.occ == "Primary residence"
    }
}
impl User {
    pub fn role(&self) -> Role {
        self.role.unwrap_or(Role::Borrower)
    }
}
impl Tenant {
    pub fn perms(&self, r: Role) -> Vec<Perm> {
        self.roles.get(&r).cloned().unwrap_or_else(|| r.default_perms().to_vec())
    }
}
