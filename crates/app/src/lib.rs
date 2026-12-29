//! The MortgageOS application core. The desktop shell and the test server both call `App` and nothing else.
mod cmd;
mod cx;
pub mod error;
mod h_admin;
mod h_loan;
mod h_serv;
mod h_setup;
pub mod secrets;
mod seed;
mod snapshot;
pub mod store;

use cmd::{Cmd, Need};
use cx::{Cx, Pol};
use error::{refuse, AppError, Res};
use mortgage_domain::access::{Perm, Role};
use mortgage_domain::ledger::Mode;
use mortgage_domain::model::*;
use mortgage_domain::money::{frac, parse_cents, percent};
use mortgage_domain::{calc, calendar, servicing, Decimal, NaiveDate};
use secrets::SecretBroker;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;
use store::{AuditEvent, Data, JobKind};

struct Open {
    db: rusqlite::Connection,
    secrets: SecretBroker,
    actor: String,
    used: Instant,
    idle_min: u64,
}
/// One workspace on this computer: an encrypted database and a separate sealed credential file.
pub struct App {
    dir: PathBuf,
    open: Option<Open>,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Start {
    Sample,
    Clean,
}

fn local_today() -> NaiveDate {
    chrono::Local::now().date_naive()
}
fn clock(db: &rusqlite::Connection) -> Res<i64> {
    store::meta(db, "clock")
}
fn moment(db: &rusqlite::Connection) -> Res<(NaiveDate, String)> {
    let t = calendar::add(local_today(), clock(db)?);
    Ok((t, format!("{t}T{}", chrono::Local::now().format("%H:%M:%S"))))
}
/// Find a person and their tenant from the directory, without loading any borrower record.
fn person(db: &rusqlite::Connection, id: &str) -> Res<(String, User)> {
    let t = store::owner_of(db, "users", id)?.ok_or(AppError::NotFound)?;
    let u = Data::load_control(db, &t)?.users.into_iter().find(|u| u.id == id).ok_or(AppError::NotFound)?;
    Ok((t, u))
}
fn ticks(db: &rusqlite::Connection, keys: &[&str]) -> Res<()> {
    if keys.is_empty() {
        return Ok(());
    }
    let mut t: BTreeMap<String, u8> = store::meta(db, "tour")?;
    for k in keys {
        t.insert(k.to_string(), 1);
    }
    store::set_meta(db, "tour", &t)
}
fn audit_event(by: &str, now: &str, action: &str, obj: &str, detail: &str) -> AuditEvent {
    AuditEvent {
        id: cx::uid("EV"),
        at: now.into(),
        by: by.into(),
        action: action.into(),
        obj: obj.into(),
        detail: detail.into(),
        reference: String::new(),
        corr: cx::uid("c"),
    }
}
/// Add audit events to a tenant without loading anything else it owns.
fn log_to(db: &mut rusqlite::Connection, tenant: &str, e: Vec<AuditEvent>) -> Res<()> {
    let mut d = Data::load_control(db, tenant)?;
    d.audits = e;
    let tx = db.transaction()?;
    d.save(&tx)?;
    tx.commit()?;
    Ok(())
}

impl App {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        App { dir: dir.into(), open: None }
    }
    fn db_path(&self) -> PathBuf {
        self.dir.join("workspace.db")
    }
    fn vault_path(&self) -> PathBuf {
        self.dir.join("secrets.vault")
    }
    pub fn status(&self) -> Value {
        let state = if !self.db_path().exists() {
            "new"
        } else if self.open.as_ref().is_some_and(|o| !Self::idle(o)) {
            "open"
        } else {
            "locked"
        };
        json!({ "state": state, "version": env!("CARGO_PKG_VERSION") })
    }
    fn idle(o: &Open) -> bool {
        o.used.elapsed().as_secs() > o.idle_min * 60
    }

    /// Make a workspace. `Sample` fills it with synthetic lenders; `Clean` holds only the platform operator.
    pub fn create(&mut self, passphrase: &str, start: Start, operator: &str) -> Res<()> {
        if self.db_path().exists() {
            return refuse("There is already a workspace on this computer.");
        }
        if passphrase.chars().count() < 10 {
            return refuse("Use a passphrase of at least 10 characters.");
        }
        if start == Start::Clean && operator.trim().is_empty() {
            return refuse("Enter your name.");
        }
        std::fs::create_dir_all(&self.dir)?;
        // Build under a temporary name, so an interrupted setup never leaves half a workspace.
        let tmp = self.dir.join("workspace.new");
        for p in [tmp.clone(), self.vault_path()] {
            remove(&p)?;
        }
        let made = (|| {
            let mut db = store::open(&tmp, passphrase)?;
            let mut secrets = SecretBroker::open(&self.vault_path(), passphrase)?;
            fill(&mut db, &mut secrets, start, operator.trim())?;
            db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode = DELETE;")?;
            Ok(())
        })();
        if let Err(e) = made {
            for p in [tmp, self.vault_path()] {
                remove(&p)?;
            }
            return Err(e);
        }
        std::fs::rename(&tmp, self.db_path())?;
        self.unlock(passphrase)
    }
    pub fn unlock(&mut self, passphrase: &str) -> Res<()> {
        if !self.db_path().exists() {
            return refuse("There is no workspace here yet.");
        }
        self.open = None;
        let db = store::open(&self.db_path(), passphrase)?;
        let secrets = SecretBroker::open(&self.vault_path(), passphrase)?;
        let actor: String = store::meta(&db, "actor")?;
        let mut db = db;
        upgrade(&mut db)?;
        let mut o = Open { db, secrets, actor, used: Instant::now(), idle_min: 30 };
        let relock: bool = store::meta(&o.db, "locked")?;
        if relock {
            ticks(&o.db, &["lock"])?;
            store::set_meta(&o.db, "locked", &false)?;
        }
        o.idle_min = session(&o)?;
        self.open = Some(o);
        self.run_jobs()?;
        Ok(())
    }
    /// Drops the database handle and the derived key.
    pub fn lock(&mut self) -> Res<()> {
        if let Some(o) = self.open.take() {
            store::set_meta(&o.db, "locked", &true)?;
        }
        Ok(())
    }
    fn need(&mut self) -> Res<&mut Open> {
        if self.open.as_ref().is_some_and(Self::idle) {
            self.lock()?;
        }
        let o = self.open.as_mut().ok_or(AppError::Locked)?;
        o.used = Instant::now();
        Ok(o)
    }

    /// Switch to another person in this workspace. The next snapshot holds only what they may see.
    pub fn act_as(&mut self, id: &str) -> Res<()> {
        let o = self.need()?;
        let (t, u) = person(&o.db, id)?;
        if u.off {
            return refuse("That person’s access is turned off.");
        }
        let s = Data::load_control(&o.db, &t)?.tenant.status;
        if matches!(
            s,
            TenantStatus::Draft | TenantStatus::Submitted | TenantStatus::Provisioning | TenantStatus::Suspended | TenantStatus::Closed
        ) {
            return refuse("People in that organization can’t sign in right now.");
        }
        o.actor = id.into();
        store::set_meta(&o.db, "actor", &o.actor)?;
        o.idle_min = session(o)?;
        Ok(())
    }
    /// Move the sample date. Real workspaces always use today.
    pub fn set_clock(&mut self, days: i64) -> Res<()> {
        let o = self.need()?;
        if !store::meta::<bool>(&o.db, "sample")? {
            return refuse("Only the sample workspace can change the date.");
        }
        let c = if days == 0 { 0 } else { clock(&o.db)? + days.clamp(-60, 400) };
        store::set_meta(&o.db, "clock", &c)
    }
    /// Put the original sample data back.
    pub fn reset(&mut self) -> Res<()> {
        let o = self.need()?;
        if !store::meta::<bool>(&o.db, "sample")? {
            return refuse("Only the sample workspace can be reset.");
        }
        store::wipe(&o.db)?;
        o.secrets.clear()?;
        fill(&mut o.db, &mut o.secrets, Start::Sample, "")?;
        o.actor = store::meta(&o.db, "actor")?;
        Ok(())
    }

    pub fn snapshot(&mut self) -> Res<Value> {
        let o = self.need()?;
        let (t, me) = person(&o.db, &o.actor)?;
        let operator = me.role() == Role::Operator;
        let mut d = if operator { Data::load_control(&o.db, &t)? } else { Data::load(&o.db, &t)? };
        // This copy is only read, so what a person may not see is dropped from it here.
        d.keep_only(&me);
        let (today, now) = moment(&o.db)?;
        let mut all = vec![];
        for id in store::tenant_ids(&o.db)? {
            all.push(Data::load_control(&o.db, &id)?);
        }
        let personas = all.iter().flat_map(|x| x.users.iter().filter(|u| !u.off && !matches!(x.tenant.status, TenantStatus::Suspended | TenantStatus::Closed)).map(|u| json!({ "id": u.id, "t": x.tenant.id, "name": u.name, "role": u.role(), "tname": x.tenant.name, "made": x.tenant.made, "perms": if x.tenant.id == t { json!(x.tenant.perms_of(u)) } else { json!([]) } }))).collect::<Vec<_>>();
        let grants = if operator { all.iter().flat_map(|x| x.grants.clone()).collect() } else { vec![] };
        let s = snapshot::Shared {
            personas: json!(personas),
            tour: store::meta(&o.db, "tour")?,
            sample: store::meta(&o.db, "sample")?,
            clock: clock(&o.db)?,
            now,
            settle: store::meta(&o.db, &format!("settle:{t}:{today}"))?,
            iso: if operator { store::meta(&o.db, "iso")? } else { Value::Null },
            live_grants: grants,
        };
        let pol = Pol::of(&d.tenant, &d.rules, today);
        let tenants = if operator { all.into_iter().filter(|x| x.tenant.id != "platform").collect() } else { vec![] };
        snapshot::build(&o.db, &d, &me, &pol, s, tenants)
    }

    /// Run one named command as the current person. Everything it changes is saved together, or nothing is.
    pub fn execute(&mut self, name: &str, args: Value) -> Res<Value> {
        let o = self.need()?;
        let cmd: Cmd = serde_json::from_value(json!({ "name": name, "args": args }))?;
        match run(o, cmd, &args) {
            Err(e @ (AppError::NotFound | AppError::Denied(_))) => {
                refused(o, name, &args, &e)?;
                Err(e)
            }
            r => r,
        }
    }
    /// Called when a screen opens a record that isn't in the snapshot, so a crossed boundary is on record.
    pub fn open_record(&mut self, kind: &str, id: &str) -> Res<bool> {
        let o = self.need()?;
        let (t, _) = person(&o.db, &o.actor)?;
        if store::exists_for(&o.db, &t, kind, id)? {
            let (_, me) = person(&o.db, &o.actor)?;
            return Ok(!me.scoped() || !Data::load(&o.db, &t)?.hidden(&me).contains(id));
        }
        refused(o, "open", &json!({ "id": id }), &AppError::NotFound)?;
        Ok(false)
    }

    /// Finish simulated provider replies. Jobs live in the database, so they survive a restart.
    pub fn run_jobs(&mut self) -> Res<Option<String>> {
        let Some(o) = self.open.as_mut() else { return Err(AppError::Locked) };
        let mut toast = None;
        for t in store::tenant_ids(&o.db)? {
            if Data::load_control(&o.db, &t)?.jobs.is_empty() {
                continue;
            }
            let mut d = Data::load(&o.db, &t)?;
            let jobs = std::mem::take(&mut d.jobs);
            let (today, now) = moment(&o.db)?;
            let mut cx = Cx::new(d, User { name: "Workflow".into(), ..Default::default() }, today, now, &mut o.secrets);
            for j in jobs {
                if let Ok((_, u)) = person(&o.db, &j.actor) {
                    cx.me = u;
                }
                let r = match j.kind.clone() {
                    JobKind::Ingest { loan, types, names, by } => h_loan::ingest(&mut cx, &loan, types, names, by),
                    JobKind::Verify { loan, check } => h_loan::verified(&mut cx, &loan, &check),
                    JobKind::TestConnection { conn } => h_admin::tested(&mut cx, &conn),
                    JobKind::Provision { tenant } => h_admin::provisioned(&mut cx, &tenant),
                };
                if let Err(e) = r {
                    cx.audit("Background step failed", &j.id, e.to_string());
                }
            }
            toast = cx.toast.take().or(toast);
            commit(&mut o.db, cx)?;
        }
        Ok(toast)
    }

    /// Work out figures for something not yet submitted. Never changes anything.
    pub fn preview(&mut self, kind: &str, a: Value) -> Res<Value> {
        let o = self.need()?;
        let (t, me) = person(&o.db, &o.actor)?;
        if !me.role().is_staff() {
            return Err(AppError::Denied(Perm::LoanCreate));
        }
        let mut d = Data::load(&o.db, &t)?;
        d.keep_only(&me);
        let (today, _) = moment(&o.db)?;
        let s = |k: &str| a[k].as_str().map(String::from).unwrap_or_else(|| if a[k].is_null() { String::new() } else { a[k].to_string() });
        let c = |k: &str| parse_cents(&s(k)).filter(|v| *v > 0).unwrap_or(0);
        let loan = || d.loans.iter().find(|l| l.id == s("id")).ok_or(AppError::NotFound);
        let acct = || {
            if me.sees_servicing() {
                d.accts.iter().find(|l| l.id == s("id")).ok_or(AppError::NotFound)
            } else {
                Err(AppError::NotFound)
            }
        };
        Ok(match kind {
            "draft" => {
                let (v, amt) = (c("value"), c("amount"));
                let (tax, ins) = (
                    if c("tax") > 0 { c("tax") } else { calc::yearly_estimate(v, d.tenant.params.tax_pct) },
                    if c("ins") > 0 { c("ins") } else { calc::yearly_estimate(v, d.tenant.params.ins_pct) },
                );
                let p = calc::product(&d.tenant, &s("product")).cloned();
                let house = p.as_ref().filter(|_| amt > 0).map(|p| calc::payment(amt, p.base, p.term) + frac(tax + ins, 1, 12) + c("hoa"));
                let inc = c("inc") + c("inc2");
                json!({ "ltv": (v > 0 && amt > 0).then(|| percent(amt, v)), "pay": house, "dti": house.filter(|_| inc > 0).map(|h| percent(h + c("card"), inc)) })
            }
            "quote" => serde_json::to_value(calc::quote(
                loan()?,
                &d.tenant,
                s("days").parse().unwrap_or(30),
                s("pts").parse::<Decimal>().unwrap_or_default(),
            ))?,
            "income" => {
                let mut l = loan()?.clone();
                if let Some(i) = l.incomes.first_mut() {
                    i.mo = c("mo");
                }
                json!({ "dti": calc::ratios(&l, &d.tenant).dti })
            }
            "allocate" => {
                let x = acct()?;
                let m: Mode = serde_json::from_value(a["mode"].clone())?;
                let r = x.allocate(c("amt"), m, today);
                let n = calendar::add_months(x.next, r.periods);
                let mut v = serde_json::to_value(r)?;
                v["next"] = json!(n);
                v
            }
            // Walk one made-up loan through a flow version, so it can be checked before anyone uses it.
            "flow" => {
                let f = match s("v").as_str() {
                    "draft" => d.tenant.draft.clone(),
                    v => d.tenant.flows.iter().find(|f| f.v.to_string() == v).cloned(),
                }
                .unwrap_or_default();
                let l = Loan {
                    flow: 1,
                    purpose: if s("purpose") == "Refinance" { Purpose::Refinance } else { Purpose::Purchase },
                    occ: "Primary residence".into(),
                    product: s("product"),
                    state: s("state"),
                    amount: c("amount"),
                    ..Default::default()
                };
                let mut pol = Pol::of(&d.tenant, &d.rules, today);
                pol.set_flow(Flow { v: 1, ..f });
                let p = pol.get();
                let steps = mortgage_domain::flow::path(&l, p.flow(&l));
                json!(steps
                    .into_iter()
                    .map(|(stage, sub)| {
                        let l = Loan { stage, sub, ..l.clone() };
                        let f = mortgage_domain::gates::File { loan: &l, docs: &[], cases: &[] };
                        json!({ "name": mortgage_domain::flow::name(stage, l.sub.as_deref(), p.flow(&l)), "own": l.sub.is_some(), "steps": mortgage_domain::gates::current(f, &p).iter().map(|g| json!({ "label": g.label, "role": g.role, "days": g.days, "own": g.own })).collect::<Vec<_>>() })
                    })
                    .collect::<Vec<_>>())
            }
            "payoff" => serde_json::to_value(servicing::payoff(acct()?, cx::date(&s("good"))?))?,
            _ => return Err(AppError::NotFound),
        })
    }
    /// Check the audit chain of the current person's organization.
    pub fn verify_audit(&mut self) -> Res<Value> {
        let o = self.need()?;
        let (t, me) = person(&o.db, &o.actor)?;
        if !(me.role().is_staff() || me.role() == Role::Operator) {
            return Err(AppError::Denied(Perm::Admin));
        }
        Ok(match store::verify_audit(&o.db, &t)? {
            Ok(n) => json!({ "ok": true, "events": n }),
            Err(id) => json!({ "ok": false, "at": id }),
        })
    }
}

/// Workspaces made by an older version get the rules added since. They wait for approval like any other.
fn upgrade(db: &mut rusqlite::Connection) -> Res<()> {
    for t in store::tenant_ids(db)? {
        let mut d = Data::load_control(db, &t)?;
        if d.rules.is_empty() {
            continue;
        }
        let new: Vec<Rule> = mortgage_domain::reference::rules().into_iter().filter(|r| !d.rules.iter().any(|x| x.id == r.id)).collect();
        if !new.is_empty() {
            d.rules.extend(new);
            let tx = db.transaction()?;
            d.save(&tx)?;
            tx.commit()?;
        }
    }
    Ok(())
}
fn remove(p: &Path) -> Res<()> {
    match std::fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
fn session(o: &Open) -> Res<u64> {
    let (t, _) = person(&o.db, &o.actor)?;
    let m = Data::load_control(&o.db, &t)?.tenant.session;
    Ok(if m == 0 { 30 } else { m as u64 })
}
fn fill(db: &mut rusqlite::Connection, secrets: &mut SecretBroker, start: Start, operator: &str) -> Res<()> {
    let today = local_today();
    let all = if start == Start::Sample { seed::sample(secrets, today)? } else { vec![seed::platform(operator, today)] };
    let tx = db.transaction()?;
    for mut d in all {
        d.save(&tx)?;
    }
    store::set_meta(&tx, "sample", &(start == Start::Sample))?;
    store::set_meta(&tx, "actor", &if start == Start::Sample { "u-proc" } else { "u-op" })?;
    tx.commit()?;
    Ok(())
}
fn commit(db: &mut rusqlite::Connection, mut cx: Cx) -> Res<()> {
    let (pol, now) = (Pol::of(&cx.d.tenant, &cx.d.rules, cx.today), cx.now.clone());
    cx::project_tasks(&mut cx.d, &pol.get(), &now);
    let tx = db.transaction()?;
    cx.d.save(&tx)?;
    if let Some(v) = cx.settle {
        store::set_meta(&tx, &format!("settle:{}:{}", cx.d.tenant.id, cx.today), &v)?;
    }
    ticks(&tx, &cx.tour)?;
    tx.commit()?;
    // A replaced credential is destroyed only after the change that stopped using it is safely saved.
    for r in std::mem::take(&mut cx.drop_refs) {
        cx.secrets.delete(&r)?;
    }
    Ok(())
}
fn refused(o: &mut Open, name: &str, args: &Value, e: &AppError) -> Res<()> {
    let (t, me) = person(&o.db, &o.actor)?;
    let (_, now) = moment(&o.db)?;
    if let AppError::Denied(p) = e {
        return log_to(&mut o.db, &t, vec![audit_event(&me.name, &now, "Permission refused", name, p.key())]);
    }
    let ids: Vec<String> = args
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| matches!(k.as_str(), "id" | "acct" | "loan" | "l" | "d" | "on"))
        .filter_map(|(_, v)| v.as_str().and_then(|s| s.split(' ').next()).map(String::from))
        .collect();
    for id in ids {
        for k in store::KINDS {
            if store::exists_for(&o.db, &t, k, &id)? {
                break;
            }
            if let Some(owner) = store::owner_of(&o.db, k, &id)?.filter(|x| *x != t) {
                return log_to(
                    &mut o.db,
                    &owner,
                    vec![audit_event("Access policy", &now, "Access refused", &id, &format!("{} tried to open it", me.name))],
                );
            }
        }
    }
    Ok(())
}
fn allowed(cmd: &Cmd, d: &Data, me: &User) -> Res<()> {
    let (role, t) = (me.role(), &d.tenant);
    if me.off {
        return refuse("Your access is turned off.");
    }
    if matches!(t.status, TenantStatus::Suspended | TenantStatus::Closed) {
        return refuse("This organization is suspended.");
    }
    let perms = t.perms_of(me);
    match cmd.need() {
        Need::Any(p) => {
            if !p.iter().any(|x| perms.contains(x)) {
                return Err(AppError::Denied(p[0]));
            }
        }
        Need::Staff => {
            if !role.is_staff() {
                return Err(AppError::Denied(Perm::LoanEdit));
            }
        }
        Need::StaffOrBorrower => {
            if !role.is_staff() && role != Role::Borrower {
                return Err(AppError::Denied(Perm::LoanEdit));
            }
        }
    }
    let has = |m: &str| t.mods.iter().any(|x| x == m);
    if cmd.servicing() {
        if !has("service") {
            return refuse("Servicing isn’t included for this organization.");
        }
        if !me.sees_servicing() {
            return Err(AppError::NotFound);
        }
    }
    if matches!(cmd, Cmd::SubmitApp { .. } | Cmd::NewLead { .. }) {
        if !has("originate") {
            return refuse("Origination isn’t included for this organization.");
        }
        if t.status != TenantStatus::Active {
            return refuse("New loans open when this workspace goes live.");
        }
    }
    Ok(())
}
fn run(o: &mut Open, cmd: Cmd, args: &Value) -> Res<Value> {
    let (t, me) = person(&o.db, &o.actor)?;
    let (today, now) = moment(&o.db)?;
    if me.role() == Role::Operator {
        return console(o, cmd, t, me, today, now);
    }
    let d = Data::load(&o.db, &t)?;
    allowed(&cmd, &d, &me)?;
    if me.scoped() {
        let hidden = d.hidden(&me);
        let hit = |v: &Value| v.as_str().and_then(|s| s.split(' ').next()).is_some_and(|s| hidden.contains(s));
        if args.as_object().is_some_and(|o| o.values().any(hit)) {
            return Err(AppError::NotFound);
        }
    }
    let mut cx = Cx::new(d, me, today, now, &mut o.secrets);
    use Cmd::*;
    match cmd {
        _ if cmd.servicing() || matches!(cmd, Settle { .. }) => h_serv::run(&mut cx, cmd)?,
        _ if cmd.administration() => h_admin::run(&mut cx, cmd)?,
        _ => h_loan::run(&mut cx, cmd)?,
    }
    let out = json!({ "toast": cx.toast, "go": cx.go });
    commit(&mut o.db, cx)?;
    Ok(out)
}
/// The platform operator. Works on organization records and never loads a borrower or loan row.
fn console(o: &mut Open, cmd: Cmd, home: String, me: User, today: NaiveDate, now: String) -> Res<Value> {
    let Need::Any(p) = cmd.need() else { return Err(AppError::Denied(Perm::LoanEdit)) };
    if !p.contains(&Perm::Platform) {
        return Err(AppError::Denied(p[0]));
    }
    use Cmd::*;
    if let IsoRun {} = cmd {
        isolation(o, &me, &now)?;
        return Ok(json!({ "toast": null, "go": null }));
    }
    let taken = store::tenant_ids(&o.db)?;
    let target = match &cmd {
        TSub { id } | TProv { id } | TLive { id } | TSt { id, .. } | Tmod { id, .. } => id.clone(),
        G { t, .. } => t.clone(),
        GEnd { id } => store::owner_of(&o.db, "grants", id)?.ok_or(AppError::NotFound)?,
        _ => home.clone(),
    };
    if !taken.contains(&target) || (target == home && !matches!(cmd, TNew { .. } | InR { .. } | Inc2 { .. })) {
        return Err(AppError::NotFound);
    }
    let mut cx = Cx::new(Data::load_control(&o.db, &target)?, me, today, now, &mut o.secrets);
    if let TNew { tier, .. } = &cmd {
        let d = h_admin::new_tenant(&cx, &taken, &cmd)?;
        let (id, name) = (d.tenant.id.clone(), d.tenant.name.clone());
        cx.d = d;
        cx.tour.push("tenant");
        cx.audit("Tenant created", &name, tier.clone());
        cx.to(format!("tenant-{id}"));
    } else {
        h_admin::run(&mut cx, cmd)?;
    }
    let out = json!({ "toast": cx.toast, "go": cx.go });
    let own = cx.d.tenant.id == home;
    let copy: Vec<_> =
        cx.d.audits.iter().map(|e| AuditEvent { id: cx::uid("EV"), reference: cx.d.tenant.id.clone(), ..e.clone() }).collect();
    commit(&mut o.db, cx)?;
    if !own {
        log_to(&mut o.db, &home, copy)?;
    }
    Ok(out)
}
/// Try to reach one tenant's records from another through the same scoped queries every command uses.
fn isolation(o: &mut Open, me: &User, now: &str) -> Res<()> {
    let mut with = vec![];
    for t in store::tenant_ids(&o.db)? {
        let n: i64 = o.db.query_row("SELECT count(*) FROM loans WHERE tenant_id = ?1", [&t], |r| r.get(0))?;
        if n > 0 {
            with.push(t);
        }
    }
    let [a, b, ..] = with.as_slice() else { return refuse("This check needs two organizations with loans in them.") };
    let mut rows = vec![];
    let row = |n: &str, id: &str, exp: &str, got: &str| json!({ "n": n, "id": id, "exp": exp, "got": got, "ok": exp == got });
    let mut log = vec![];
    for (n, k) in [
        ("loan", "loans"),
        ("document", "docs"),
        ("connection and secret reference", "conns"),
        ("task", "tasks"),
        ("legal matter", "cases"),
        ("servicing account", "accts"),
        ("provider call record", "calls"),
        ("complaint", "complaints"),
        ("notification", "notes"),
    ] {
        let id: Result<String, _> = o.db.query_row(&format!("SELECT id FROM {k} WHERE tenant_id = ?1 LIMIT 1"), [a], |r| r.get(0));
        let Ok(id) = id else { continue };
        let got = if store::exists_for(&o.db, b, k, &id)? {
            "Opened"
        } else {
            log.push(audit_event("Isolation check", now, "Access refused", &id, "Isolation check from another tenant"));
            "Refused"
        };
        rows.push(row(&format!("Open: {n}"), &id, "Refused", got));
    }
    let r: Option<String> = o.db.query_row("SELECT id FROM conns WHERE tenant_id = ?1 LIMIT 1", [a], |r| r.get(0)).ok();
    if let Some(c) = r {
        let d = Data::load_control(&o.db, a)?;
        if let Some(c) = d.conns.iter().find(|x| x.id == c) {
            rows.push(row(
                "Open: sealed credential with another tenant’s name",
                &c.id,
                "Refused",
                if o.secrets.get(b, &c.secret_ref).is_ok() { "Opened" } else { "Refused" },
            ));
        }
    }
    let (da, db) = (Data::load(&o.db, a)?, Data::load(&o.db, b)?);
    rows.push(row(
        "List every loan",
        "loans",
        "Own loans only",
        if db.loans.iter().any(|l| da.loans.iter().any(|x| x.id == l.id)) || db.loans.is_empty() { "Mixed" } else { "Own loans only" },
    ));
    let theirs = store::audit_page(&o.db, b, 900)?;
    let ours = store::audit_page(&o.db, a, 900)?;
    rows.push(row(
        "Read the audit trail",
        "audit",
        "Own events only",
        if theirs.iter().any(|e| ours.iter().any(|x| x.id == e.id)) { "Mixed" } else { "Own events only" },
    ));
    if let Some(l) = db.loans.first() {
        rows.push(row(
            "Open its own loan",
            &l.id,
            "Opened",
            if store::exists_for(&o.db, b, "loans", &l.id)? { "Opened" } else { "Refused" },
        ));
    }
    rows.push(row("Platform operator loads loans", "loans", "0 loans", &format!("{} loans", Data::load_control(&o.db, a)?.loans.len())));
    let ok = rows.iter().all(|r| r["ok"] == true);
    log_to(&mut o.db, a, log)?;
    store::set_meta(&o.db, "iso", &json!({ "at": now, "from": db.tenant.name, "to": da.tenant.name, "rows": rows }))?;
    log_to(
        &mut o.db,
        "platform",
        vec![audit_event(&me.name, now, "Isolation checks run", "platform", if ok { "All passed" } else { "A check failed" })],
    )?;
    if ok {
        ticks(&o.db, &["iso"])?;
    }
    Ok(())
}
/// The shape both front ends return to the screens.
pub fn reply(app: &mut App, r: Res<Value>) -> Value {
    match r {
        Ok(v) => {
            let mut o = json!({ "ok": true, "toast": v["toast"], "go": v["go"], "value": v });
            match app.snapshot() {
                Ok(s) => o["snapshot"] = s,
                Err(AppError::Locked) => o["locked"] = json!(true),
                Err(e) => return json!({ "ok": false, "error": e.to_string() }),
            }
            o
        }
        Err(e) => {
            json!({ "ok": false, "error": e.to_string(), "locked": matches!(e, AppError::Locked), "need": if let AppError::Denied(p) = &e { json!(p.key()) } else { Value::Null } })
        }
    }
}
/// One entry point for the desktop shell and the test server.
pub fn invoke(app: &mut App, op: &str, mut a: Value) -> Value {
    let s = |k: &str| a[k].as_str().unwrap_or_default().to_string();
    let done = |r: Res<()>| r.map(|_| json!({}));
    let r = match op {
        "status" => return json!({ "ok": true, "value": app.status() }),
        "lock" => {
            let r = app.lock();
            return json!({ "ok": r.is_ok(), "value": app.status() });
        }
        "preview" => {
            let (k, x) = (s("kind"), a["args"].take());
            return match app.preview(&k, x) {
                Ok(v) => json!({ "ok": true, "value": v }),
                Err(e) => json!({ "ok": false, "error": e.to_string(), "locked": matches!(e, AppError::Locked) }),
            };
        }
        "create" => serde_json::from_value(a["start"].clone())
            .map_err(Into::into)
            .and_then(|st| done(app.create(&s("passphrase"), st, &s("operator")))),
        "unlock" => done(app.unlock(&s("passphrase"))),
        "snapshot" => Ok(json!({})),
        "execute" => {
            let (n, x) = (s("name"), a["args"].take());
            app.execute(&n, x)
        }
        "actAs" => done(app.act_as(&s("id"))),
        "openRecord" => app.open_record(&s("kind"), &s("id")).map(|x| json!({ "found": x })),
        "clock" => done(app.set_clock(a["days"].as_i64().unwrap_or(0))),
        "runJobs" => app.run_jobs().map(|t| json!({ "toast": t })),
        "reset" => done(app.reset()),
        "verifyAudit" => app.verify_audit(),
        _ => Err(AppError::NotFound),
    };
    reply(app, r)
}
