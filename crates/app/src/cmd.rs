//! Every change the screens can ask for. One command, one transaction, one permission check.
use mortgage_domain::access::Perm::{self, *};
use mortgage_domain::access::Role;
use mortgage_domain::ledger::Mode;
use mortgage_domain::model::*;
use serde::Deserialize;

/// Form fields arrive as text. Amounts are parsed by the handler, never by the screen.
#[derive(Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum Num {
    N(serde_json::Number),
    S(String),
}
impl Num {
    pub fn text(&self) -> String {
        match self {
            Num::N(n) => n.to_string(),
            Num::S(s) => s.trim().to_string(),
        }
    }
    pub fn parse<T: std::str::FromStr>(&self) -> Option<T> {
        self.text().parse().ok()
    }
}

fn zero() -> Num {
    Num::S("0".into())
}
/// One ticked box arrives as text, several as a list.
fn one_or_many<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Vec<T>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum V<T> {
        One(T),
        Many(Vec<T>),
    }
    Ok(match V::deserialize(d)? {
        V::One(s) => vec![s],
        V::Many(v) => v,
    })
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Draft {
    pub name: String,
    pub email: String,
    pub co: String,
    pub purpose: Purpose,
    pub occ: String,
    pub ptype: String,
    pub addr: String,
    pub city: String,
    pub state: String,
    pub zip: String,
    pub value: String,
    pub amount: String,
    pub product: String,
    pub score: String,
    pub emp: String,
    pub inc: String,
    pub inc2: String,
    pub ass: String,
    pub card: String,
    pub tax: String,
    pub ins: String,
    pub hoa: String,
    pub d1: String,
    pub d2: String,
    pub d3: String,
    pub consent: String,
    pub lead: Option<String>,
}
#[derive(Deserialize, Debug, Clone)]
pub struct ProductEdit {
    pub on: bool,
    pub ltv: Num,
    pub dti: Num,
    pub fico: Num,
    pub base: Num,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "name", content = "args", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Cmd {
    // home and leads
    TaskDone {
        id: String,
    },
    Take {
        id: String,
    },
    NewTask {
        title: String,
        loan: String,
        owner: String,
        due: String,
    },
    ReadAll {},
    NewLead {
        name: String,
        phone: String,
        purpose: Purpose,
        value: String,
        src: String,
    },
    Prequal {
        id: String,
        inc: String,
        debt: String,
        down: String,
        score: Num,
    },
    LeadLog {
        id: String,
        x: String,
        status: String,
        next: String,
    },
    SubmitApp {
        draft: Box<Draft>,
    },
    // loan file
    Advance {
        id: String,
    },
    Withdraw {
        id: String,
        reason: String,
    },
    Hold {
        id: String,
        #[serde(rename = "type")]
        kind: String,
        reason: String,
    },
    Release {
        id: String,
        h: String,
        reason: String,
    },
    Note {
        id: String,
        x: String,
    },
    Exported {
        id: String,
    },
    Msg {
        id: String,
        x: String,
    },
    Consent {
        id: String,
        reason: String,
    },
    App {
        id: String,
        email: String,
        co: String,
        addr: String,
        city: String,
        state: String,
        zip: String,
        ptype: String,
        occ: String,
        value: String,
        amount: String,
    },
    Inc {
        id: String,
        i: usize,
        mo: String,
    },
    IncUse {
        id: String,
        i: usize,
    },
    IncAdd {
        id: String,
        kind: String,
        mo: String,
    },
    DebtO {
        id: String,
        i: usize,
    },
    LockReq {
        id: String,
        days: Num,
        pts: Num,
    },
    LockOk {
        id: String,
    },
    LockExt {
        id: String,
    },
    // documents
    DocReq {
        id: String,
    },
    Ingest {
        id: String,
        types: Vec<String>,
        #[serde(default)]
        names: Vec<String>,
    },
    Resolve {
        l: String,
        d: String,
        f: String,
        #[serde(rename = "use")]
        pick: String,
    },
    Fedit {
        l: String,
        d: String,
        f: String,
        val: String,
    },
    ConfAll {
        l: String,
        d: String,
    },
    Retype {
        l: String,
        d: String,
        v: String,
    },
    // due diligence
    Order {
        id: String,
        k: String,
    },
    Manual {
        id: String,
        k: String,
        reason: String,
    },
    Accept {
        id: String,
        k: String,
        reason: String,
    },
    ApOrder {
        id: String,
    },
    ApRecv {
        id: String,
    },
    ApOk {
        id: String,
    },
    Rov {
        id: String,
        reason: String,
    },
    Chk {
        id: String,
        n: String,
    },
    ChkRes {
        id: String,
        n: String,
        r: String,
    },
    TOrder {
        id: String,
    },
    TRecv {
        id: String,
    },
    TReq {
        id: String,
        r: String,
        reason: String,
    },
    TAsk {
        id: String,
        x: String,
    },
    TClear {
        id: String,
        x: String,
        reason: String,
    },
    TAdd {
        id: String,
        text: String,
        kind: String,
    },
    BkSearch {
        id: String,
    },
    FrHold {
        id: String,
    },
    FrClose {
        id: String,
        s: AlertStatus,
        reason: String,
    },
    Case {
        kind: String,
        on: String,
        chapter: String,
        no: String,
        why: String,
    },
    CaseHold {
        id: String,
        reason: String,
    },
    CaseSet {
        id: String,
        s: CaseStatus,
        reason: String,
    },
    CaseEv {
        id: String,
        x: String,
        k: String,
    },
    // decision
    Aus {
        id: String,
    },
    Dec {
        id: String,
        #[serde(rename = "type")]
        kind: String,
        note: String,
        #[serde(default)]
        std: Option<String>,
        #[serde(default)]
        principal: String,
    },
    CSub {
        id: String,
        c: String,
        reason: String,
    },
    CClr {
        id: String,
        c: String,
    },
    CBack {
        id: String,
        c: String,
        reason: String,
    },
    CWaive {
        id: String,
        c: String,
        reason: String,
    },
    CAdd {
        id: String,
        text: String,
        cat: CondCat,
    },
    Disc {
        id: String,
        k: DiscKind,
        #[serde(default)]
        m: Option<String>,
        #[serde(default)]
        why: Option<String>,
    },
    DiscRecv {
        id: String,
        k: DiscKind,
    },
    Itp {
        id: String,
        reason: String,
    },
    NoRe {
        id: String,
        reason: String,
    },
    Adv {
        id: String,
    },
    // close
    Clo {
        id: String,
        date: String,
        agent: String,
        #[serde(default)]
        hazard: Option<String>,
    },
    Sign {
        id: String,
    },
    Cash {
        id: String,
        reason: String,
    },
    Cb {
        id: String,
        reason: String,
    },
    Fapp {
        id: String,
    },
    Ffund {
        id: String,
    },
    RecS {
        id: String,
    },
    Rec {
        id: String,
        inst: String,
        at: String,
    },
    Trail {
        id: String,
        i: usize,
    },
    Qc {
        id: String,
        r: String,
    },
    Dlv {
        id: String,
    },
    Dlp {
        id: String,
    },
    Board {
        id: String,
    },
    // servicing
    Pay {
        acct: String,
        amt: String,
        mode: Mode,
        src: String,
        eff: String,
        key: String,
    },
    Rev {
        id: String,
        e: String,
        reason: String,
        #[serde(default)]
        c: Option<String>,
    },
    Adj {
        id: String,
        from: Gl,
        to: Gl,
        amt: String,
        why: String,
    },
    ANote {
        id: String,
        x: String,
    },
    Early {
        id: String,
        k: String,
    },
    Settle {
        amt: String,
    },
    Disb {
        id: String,
        i: usize,
        reason: String,
    },
    EscNew {
        id: String,
        reason: String,
    },
    LmNew {
        id: String,
    },
    LmDoc {
        id: String,
        i: usize,
    },
    LmLet {
        id: String,
    },
    LmOffer {
        id: String,
        n: String,
        reason: String,
    },
    LmEnd {
        id: String,
        s: LmStatus,
        #[serde(default)]
        reason: String,
    },
    Poc {
        id: String,
    },
    Trust {
        id: String,
        amt: String,
        #[serde(rename = "ref")]
        voucher: String,
    },
    BkEnd {
        id: String,
        reason: String,
    },
    Mil {
        id: String,
    },
    FcGo {
        id: String,
        s: String,
        reason: String,
    },
    Cr {
        acct: String,
        at: String,
        text: String,
    },
    CrCls {
        id: String,
        cls: ReqClass,
        why: String,
    },
    CrAck {
        id: String,
    },
    CrResp {
        id: String,
        reason: String,
    },
    CrExt {
        id: String,
        reason: String,
    },
    QuoteS {
        id: String,
        good: String,
    },
    PayGo {
        id: String,
        good: String,
        reason: String,
    },
    Rel {
        id: String,
    },
    // portals
    PDisc {
        k: DiscKind,
    },
    PItp {},
    PUp {
        ty: String,
    },
    Agent {
        id: String,
        x: String,
        ev: String,
    },
    StepDone {
        id: String,
        s: String,
        reason: String,
    },
    SendBack {
        id: String,
        reason: String,
    },
    LateRun {},
    // people and authority
    AskOk {
        id: String,
    },
    AskNo {
        id: String,
    },
    URole {
        id: String,
        role: Role,
        #[serde(default, deserialize_with = "one_or_many")]
        extra: Vec<Role>,
        #[serde(default)]
        custom: String,
    },
    UEdit {
        id: String,
        name: String,
        email: String,
        phone: String,
        branch: String,
        nmls: String,
        scope: String,
        limit: String,
    },
    ULic {
        id: String,
        state: String,
        no: String,
        exp: String,
    },
    ULicX {
        id: String,
        state: String,
    },
    UAway {
        id: String,
        until: String,
        #[serde(default)]
        cover: String,
    },
    UMove {
        from: String,
        to: String,
    },
    UImport {
        text: String,
    },
    UReview {},
    CRole {
        #[serde(default)]
        id: String,
        title: String,
        base: Role,
        #[serde(default, deserialize_with = "one_or_many")]
        perms: Vec<Perm>,
    },
    CRoleX {
        id: String,
    },
    // the loan flow
    FNew {
        #[serde(default)]
        v: Option<Num>,
    },
    FDrop {},
    FStage {
        #[serde(default)]
        id: String,
        title: String,
        after: Num,
    },
    FStageX {
        id: String,
    },
    FStep {
        #[serde(default)]
        id: String,
        at: String,
        title: String,
        role: Role,
        days: Num,
        purpose: String,
        #[serde(default, deserialize_with = "one_or_many")]
        products: Vec<String>,
        #[serde(default, deserialize_with = "one_or_many")]
        states: Vec<String>,
        min: String,
        max: String,
    },
    FStepX {
        id: String,
    },
    FMove {
        id: String,
        up: bool,
    },
    FBuilt {
        k: String,
        role: Role,
        days: Num,
        #[serde(default)]
        on: Option<String>,
    },
    FSend {
        note: String,
    },
    FBack {
        reason: String,
    },
    FOk {},
    // products, documents and numbers
    ProdPut {
        #[serde(default)]
        was: String,
        title: String,
        ltv: Num,
        dti: Num,
        fico: Num,
        base: Num,
        term: Num,
        min: String,
        max: String,
        #[serde(default, deserialize_with = "one_or_many")]
        states: Vec<String>,
        purpose: String,
        mi: String,
    },
    ProdX {
        title: String,
    },
    DReq {
        kind: String,
        applies: String,
        product: String,
    },
    Par {
        prefix: String,
        tax_pct: Num,
        ins_pct: Num,
        mi_pct: Num,
        reserves: Num,
        point: Num,
        #[serde(default)]
        lock_two: Option<String>,
        #[serde(default)]
        lic_need: Option<String>,
    },
    PFee {
        title: String,
        pct: Num,
        amt: String,
        purpose: String,
    },
    PAdj {
        k: String,
        #[serde(default = "zero")]
        min: Num,
        #[serde(default = "zero")]
        max: Num,
        #[serde(default)]
        occ: String,
        add: Num,
    },
    PCond {
        cat: CondCat,
        text: String,
    },
    PPick {
        k: String,
        v: String,
    },
    ParX {
        k: String,
        i: usize,
    },
    // tenant administration
    TNext {},
    Org {
        name: String,
        dba: String,
        #[serde(rename = "type")]
        kind: String,
        entity: String,
        nmls: String,
        addr: String,
        contact: String,
        email: String,
        #[serde(default, deserialize_with = "one_or_many")]
        states: Vec<String>,
    },
    Br {
        name: String,
        state: String,
        addr: String,
        mgr: String,
    },
    Inv {
        name: String,
        email: String,
        role: Role,
        branch: String,
    },
    UAcc {
        id: String,
    },
    UOff {
        id: String,
    },
    Urole {
        id: String,
        v: Role,
    },
    Rperm {
        r: Role,
        k: Perm,
        v: bool,
    },
    RoleD {},
    Prod {
        items: Vec<ProductEdit>,
    },
    REd {
        id: String,
        param: Num,
        eff: String,
        why: String,
    },
    ROk {
        id: String,
    },
    RNo {
        id: String,
    },
    RAll {},
    TplOk {},
    Tpl {
        i: usize,
        body: String,
    },
    Hol {
        d: String,
        n: String,
    },
    HolX {
        d: String,
    },
    HookX {
        id: String,
    },
    Secu {
        mfa: String,
        session: Num,
        #[serde(default)]
        sso: Option<String>,
        issuer: String,
        client: String,
    },
    Ret {
        loan: Num,
        serv: Num,
        comms: Num,
        audit: Num,
    },
    ExpR {},
    OffR {
        reason: String,
    },
    ConnNew {
        fam: usize,
        acct: String,
        branch: String,
        #[serde(default, deserialize_with = "one_or_many")]
        scopes: Vec<String>,
        exp: String,
        credential: String,
    },
    CTest {
        id: String,
    },
    CAct {
        id: String,
    },
    COff {
        id: String,
        reason: String,
    },
    CDel {
        id: String,
        reason: String,
    },
    Rot {
        id: String,
        credential: String,
        exp: String,
    },
    GOk {
        id: String,
    },
    GNo {
        id: String,
    },
    GEnd {
        id: String,
    },
    // platform console
    TNew {
        name: String,
        #[serde(rename = "type")]
        kind: String,
        an: String,
        ae: String,
        tier: String,
        #[serde(default, deserialize_with = "one_or_many")]
        mods: Vec<String>,
    },
    TSub {
        id: String,
    },
    TProv {
        id: String,
    },
    TLive {
        id: String,
    },
    TSt {
        id: String,
        s: TenantStatus,
        reason: String,
    },
    Tmod {
        id: String,
        k: String,
        v: bool,
    },
    G {
        t: String,
        purpose: String,
        scope: String,
        hours: Num,
    },
    InR {
        id: String,
        reason: String,
    },
    Inc2 {
        title: String,
        sev: String,
        tenants: String,
    },
    IsoRun {},
}

pub enum Need {
    /// Any one of these permissions.
    Any(&'static [Perm]),
    /// Any member of staff in the tenant. Used for notes, tasks and simulated provider replies.
    Staff,
    /// Staff, or the borrower on their own loan. The handler checks the loan.
    StaffOrBorrower,
}

impl Cmd {
    /// Works on a serviced account, so it needs the servicing module and a role that sees accounts.
    pub fn servicing(&self) -> bool {
        use Cmd::*;
        matches!(
            self,
            Pay { .. }
                | Rev { .. }
                | Adj { .. }
                | ANote { .. }
                | Early { .. }
                | Disb { .. }
                | EscNew { .. }
                | LmNew { .. }
                | LmDoc { .. }
                | LmLet { .. }
                | LmOffer { .. }
                | LmEnd { .. }
                | Poc { .. }
                | Trust { .. }
                | BkEnd { .. }
                | Mil { .. }
                | FcGo { .. }
                | Cr { .. }
                | CrCls { .. }
                | CrAck { .. }
                | CrResp { .. }
                | CrExt { .. }
                | QuoteS { .. }
                | PayGo { .. }
                | Rel { .. }
                | LateRun {}
        )
    }
    pub fn administration(&self) -> bool {
        matches!(self.need(), Need::Any(p) if p.iter().any(|x| matches!(x, Admin | Rule)))
    }
    pub fn need(&self) -> Need {
        use Cmd::*;
        use Need::*;
        match self {
            TaskDone { .. }
            | Take { .. }
            | NewTask { .. }
            | ReadAll {}
            | LeadLog { .. }
            | Prequal { .. }
            | Note { .. }
            | Exported { .. }
            | ApRecv { .. }
            | TRecv { .. }
            | DiscRecv { .. }
            | ANote { .. }
            | StepDone { .. }
            | QuoteS { .. } => Staff,
            Msg { .. } => StaffOrBorrower,
            NewLead { .. } | SubmitApp { .. } => Any(&[LoanCreate]),
            Advance { .. } | SendBack { .. } => Any(&[Perm::Advance]),
            Withdraw { .. } | Consent { .. } | App { .. } => Any(&[LoanEdit]),
            Hold { .. } | FrHold { .. } | Case { .. } | CaseHold { .. } => Any(&[HoldPlace]),
            CaseEv { .. } => Any(&[HoldPlace, Legal]),
            Release { .. } => Any(&[HoldRelease]),
            Inc { .. } | IncUse { .. } | IncAdd { .. } | DebtO { .. } => Any(&[LoanEdit, Decide]),
            LockOk { .. } => Any(&[LockConfirm]),
            LockReq { .. } | LockExt { .. } => Any(&[Perm::Lock]),
            DocReq { .. } | Ingest { .. } | Resolve { .. } | Fedit { .. } | ConfAll { .. } | Retype { .. } => Any(&[Doc]),
            Order { .. }
            | Manual { .. }
            | Accept { .. }
            | ApOrder { .. }
            | Chk { .. }
            | ChkRes { .. }
            | TOrder { .. }
            | TReq { .. }
            | TAsk { .. }
            | TClear { .. }
            | TAdd { .. }
            | BkSearch { .. } => Any(&[Perm::Order]),
            ApOk { .. } | Rov { .. } | Aus { .. } | Dec { .. } => Any(&[Decide]),
            FrClose { .. } => Any(&[Fraud]),
            CaseSet { .. } | Poc { .. } | BkEnd { .. } | FcGo { .. } => Any(&[Legal]),
            CSub { .. } => Any(&[CondSubmit]),
            CClr { .. } | CBack { .. } | CWaive { .. } | CAdd { .. } | Qc { .. } => Any(&[CondClear]),
            Disc { .. } | Itp { .. } | NoRe { .. } | Adv { .. } => Any(&[Disclose]),
            Clo { .. } | Sign { .. } | Cash { .. } => Any(&[Perm::Closing]),
            Cb { .. } => Any(&[Callback]),
            Fapp { .. } | Ffund { .. } => Any(&[Fund]),
            RecS { .. } | Rec { .. } | Trail { .. } => Any(&[Record]),
            Dlv { .. } | Dlp { .. } => Any(&[Deliver]),
            Board { .. } | Pay { .. } | Rev { .. } | Adj { .. } | Settle { .. } | LateRun {} | Trust { .. } | PayGo { .. } | Rel { .. } => {
                Any(&[Perm::Pay])
            }
            Disb { .. } | EscNew { .. } => Any(&[Escrow]),
            Early { .. } | LmNew { .. } | LmDoc { .. } | LmLet { .. } | LmOffer { .. } | LmEnd { .. } | Mil { .. } => Any(&[Lossmit]),
            Cr { .. } | CrCls { .. } | CrAck { .. } | CrResp { .. } | CrExt { .. } => Any(&[Complaint]),
            PDisc { .. } | PItp {} | PUp { .. } => Any(&[Borrower]),
            Agent { .. } => Any(&[Partner]),
            REd { .. } | AskOk { .. } | AskNo { .. } | FOk {} | FBack { .. } => Any(&[Admin, Rule]),
            ROk { .. } | RNo { .. } | RAll {} => Any(&[Rule]),
            URole { .. }
            | UEdit { .. }
            | ULic { .. }
            | ULicX { .. }
            | UAway { .. }
            | UMove { .. }
            | UImport { .. }
            | UReview {}
            | CRole { .. }
            | CRoleX { .. }
            | FNew { .. }
            | FDrop {}
            | FStage { .. }
            | FStageX { .. }
            | FStep { .. }
            | FStepX { .. }
            | FMove { .. }
            | FBuilt { .. }
            | FSend { .. }
            | ProdPut { .. }
            | ProdX { .. }
            | DReq { .. }
            | Par { .. }
            | PFee { .. }
            | PAdj { .. }
            | PCond { .. }
            | PPick { .. }
            | ParX { .. } => Any(&[Admin]),
            TNext {}
            | Org { .. }
            | Br { .. }
            | Inv { .. }
            | UAcc { .. }
            | UOff { .. }
            | Urole { .. }
            | Rperm { .. }
            | RoleD {}
            | Prod { .. }
            | TplOk {}
            | Tpl { .. }
            | Hol { .. }
            | HolX { .. }
            | HookX { .. }
            | Secu { .. }
            | Ret { .. }
            | ExpR {}
            | OffR { .. }
            | ConnNew { .. }
            | CTest { .. }
            | CAct { .. }
            | COff { .. }
            | CDel { .. }
            | Rot { .. }
            | GOk { .. }
            | GNo { .. } => Any(&[Admin]),
            GEnd { .. } => Any(&[Admin, Platform]),
            TNew { .. }
            | TSub { .. }
            | TProv { .. }
            | TLive { .. }
            | TSt { .. }
            | Tmod { .. }
            | G { .. }
            | InR { .. }
            | Inc2 { .. }
            | IsoRun {} => Any(&[Platform]),
        }
    }
}
