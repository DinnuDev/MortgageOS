//! Encrypted storage. Every tenant-owned read and write carries the tenant in its key.
use crate::error::{AppError, Res};
use mortgage_domain::model::*;
use rusqlite::{params, Connection as Db, OptionalExtension, Transaction};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Tables with one row per record: (tenant, id) is the key everywhere.
pub const KINDS: &[&str] = &[
    "users",
    "branches",
    "rules",
    "conns",
    "grants",
    "loans",
    "docs",
    "cases",
    "alerts",
    "leads",
    "tasks",
    "notes",
    "calls",
    "hooks",
    "accts",
    "lossmit",
    "complaints",
    "jobs",
    "incidents",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    Ingest { loan: String, types: Vec<String>, names: Vec<String>, by: String },
    Verify { loan: String, check: String },
    TestConnection { conn: String },
    Provision { tenant: String },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub actor: String,
    pub kind: JobKind,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct AuditEvent {
    pub id: String,
    pub at: String,
    pub by: String,
    pub action: String,
    pub obj: String,
    pub detail: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub corr: String,
}

trait Rec: Serialize + DeserializeOwned {
    fn id(&self) -> &str;
}
macro_rules! rec { ($($t:ty),*) => { $(impl Rec for $t { fn id(&self) -> &str { &self.id } })* } }
rec!(
    User,
    Branch,
    Rule,
    Connection,
    Grant,
    Loan,
    Document,
    LegalCase,
    Alert,
    Lead,
    Task,
    Note,
    ProviderCall,
    Webhook,
    Account,
    LossMit,
    Request,
    Job,
    Incident
);

/// One tenant's records in memory for the length of one command. Another tenant's rows are never loaded into it.
#[derive(Default)]
pub struct Data {
    pub tenant: Tenant,
    pub users: Vec<User>,
    pub branches: Vec<Branch>,
    pub rules: Vec<Rule>,
    pub conns: Vec<Connection>,
    pub grants: Vec<Grant>,
    pub loans: Vec<Loan>,
    pub docs: Vec<Document>,
    pub cases: Vec<LegalCase>,
    pub alerts: Vec<Alert>,
    pub leads: Vec<Lead>,
    pub tasks: Vec<Task>,
    pub notes: Vec<Note>,
    pub calls: Vec<ProviderCall>,
    pub hooks: Vec<Webhook>,
    pub accts: Vec<Account>,
    pub lossmit: Vec<LossMit>,
    pub complaints: Vec<Request>,
    pub jobs: Vec<Job>,
    pub incidents: Vec<Incident>,
    pub audits: Vec<AuditEvent>,
    seen: HashMap<(&'static str, String), String>,
    posted: HashSet<String>,
    full: bool,
}
impl std::fmt::Debug for Data {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Data({})", self.tenant.id)
    }
}

fn load<T: Rec>(db: &Db, t: &str, k: &'static str, seen: &mut HashMap<(&'static str, String), String>) -> Res<Vec<T>> {
    let mut q = db.prepare_cached(&format!("SELECT id, body FROM {k} WHERE tenant_id = ?1 ORDER BY rowid"))?;
    let rows = q.query_map([t], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(id, body)| {
            let v = serde_json::from_str(&body)?;
            seen.insert((k, id), body);
            Ok(v)
        })
        .collect()
}
fn store<T: Rec>(tx: &Transaction, t: &str, k: &'static str, rows: &[T], seen: &mut HashMap<(&'static str, String), String>) -> Res<()> {
    let mut live = HashSet::new();
    for r in rows {
        let mut v = serde_json::to_value(r)?;
        if k == "accts" {
            v["ledger"] = serde_json::json!([]);
        }
        let body = v.to_string();
        live.insert(r.id().to_string());
        if seen.get(&(k, r.id().to_string())) != Some(&body) {
            tx.prepare_cached(&format!("INSERT INTO {k}(tenant_id, id, body) VALUES (?1, ?2, ?3) ON CONFLICT(tenant_id, id) DO UPDATE SET body = excluded.body, version = version + 1"))?.execute(params![t, r.id(), body])?;
            seen.insert((k, r.id().to_string()), body);
        }
    }
    let gone: Vec<String> = seen.keys().filter(|(kk, id)| *kk == k && !live.contains(id)).map(|x| x.1.clone()).collect();
    for id in gone {
        tx.execute(&format!("DELETE FROM {k} WHERE tenant_id = ?1 AND id = ?2"), params![t, id])?;
        seen.remove(&(k, id));
    }
    Ok(())
}

impl Data {
    pub fn new(tenant: Tenant) -> Self {
        Data { tenant, full: true, ..Default::default() }
    }
    /// Everything this tenant owns.
    pub fn load(db: &Db, t: &str) -> Res<Self> {
        let mut d = Self::load_control(db, t)?;
        let mut s = std::mem::take(&mut d.seen);
        d.full = true;
        d.loans = load(db, t, "loans", &mut s)?;
        d.docs = load(db, t, "docs", &mut s)?;
        d.cases = load(db, t, "cases", &mut s)?;
        d.alerts = load(db, t, "alerts", &mut s)?;
        d.leads = load(db, t, "leads", &mut s)?;
        d.tasks = load(db, t, "tasks", &mut s)?;
        d.notes = load(db, t, "notes", &mut s)?;
        d.calls = load(db, t, "calls", &mut s)?;
        d.accts = load(db, t, "accts", &mut s)?;
        d.lossmit = load(db, t, "lossmit", &mut s)?;
        d.complaints = load(db, t, "complaints", &mut s)?;
        d.seen = s;
        d.load_ledger(db)?;
        Ok(d)
    }
    /// Ids of loans outside this person's reach, and of everything that belongs to them.
    pub fn hidden(&self, me: &User) -> HashSet<String> {
        let mut h = HashSet::new();
        if !me.scoped() {
            return h;
        }
        let home = |l: &Loan| {
            if l.branch.is_empty() {
                self.users.iter().find(|u| u.id == l.lo).map(|u| u.branch.as_str()).unwrap_or_default().to_string()
            } else {
                l.branch.clone()
            }
        };
        let mine = |l: &Loan| {
            l.lo == me.id
                || self.tasks.iter().any(|t| t.reference == l.id && t.done.is_none() && t.owner.as_ref() == Some(&me.id))
                || (me.scope == "branch" && home(l) == me.branch)
        };
        h.extend(self.loans.iter().filter(|l| !mine(l)).map(|l| l.id.clone()));
        let gone = |x: &Option<String>| x.as_ref().is_none_or(|x| h.contains(x));
        // An account that came from another servicer has no branch, so a limited person doesn't see it.
        let accts: HashSet<String> = self.accts.iter().filter(|a| gone(&a.loan)).map(|a| a.id.clone()).collect();
        let out = |x: &str| h.contains(x) || accts.contains(x);
        let mut more: Vec<String> = vec![];
        more.extend(self.docs.iter().filter(|x| out(&x.loan)).map(|x| x.id.clone()));
        more.extend(self.alerts.iter().filter(|x| out(&x.loan)).map(|x| x.id.clone()));
        more.extend(self.tasks.iter().filter(|x| out(&x.reference)).map(|x| x.id.clone()));
        more.extend(self.lossmit.iter().filter(|x| out(&x.acct)).map(|x| x.id.clone()));
        more.extend(self.complaints.iter().filter(|x| out(&x.acct)).map(|x| x.id.clone()));
        more.extend(self.cases.iter().filter(|x| x.loan.iter().chain(&x.acct).any(|r| out(r))).map(|x| x.id.clone()));
        h.extend(accts);
        h.extend(more);
        h
    }
    /// Drop what this person may not see. Never save the result.
    pub fn keep_only(&mut self, me: &User) {
        let h = self.hidden(me);
        if h.is_empty() {
            return;
        }
        let ok = |id: &str| !h.contains(id);
        self.loans.retain(|x| ok(&x.id));
        self.docs.retain(|x| ok(&x.id));
        self.cases.retain(|x| ok(&x.id));
        self.alerts.retain(|x| ok(&x.id));
        self.tasks.retain(|x| ok(&x.id));
        self.accts.retain(|x| ok(&x.id));
        self.lossmit.retain(|x| ok(&x.id));
        self.complaints.retain(|x| ok(&x.id));
        self.notes.retain(|n| !n.href.split('-').any(|p| h.contains(p)));
        self.calls.retain(|c| !c.purpose.split(' ').any(|p| h.contains(p)));
        self.leads.retain(|l| l.loan.as_ref().is_none_or(|x| ok(x)));
    }
    /// Organization setup only. This is all the platform console ever loads: no borrower or loan rows.
    pub fn load_control(db: &Db, t: &str) -> Res<Self> {
        let tenant: String =
            db.query_row("SELECT body FROM tenants WHERE id = ?1", [t], |r| r.get(0)).optional()?.ok_or(AppError::NotFound)?;
        let mut d = Data { tenant: serde_json::from_str(&tenant)?, ..Default::default() };
        let mut s = HashMap::new();
        d.users = load(db, t, "users", &mut s)?;
        d.branches = load(db, t, "branches", &mut s)?;
        d.rules = load(db, t, "rules", &mut s)?;
        d.conns = load(db, t, "conns", &mut s)?;
        d.grants = load(db, t, "grants", &mut s)?;
        d.hooks = load(db, t, "hooks", &mut s)?;
        d.jobs = load(db, t, "jobs", &mut s)?;
        d.incidents = load(db, t, "incidents", &mut s)?;
        d.seen = s;
        Ok(d)
    }
    fn load_ledger(&mut self, db: &Db) -> Res<()> {
        let t = &self.tenant.id;
        let mut lines: HashMap<String, Vec<Line>> = HashMap::new();
        let mut q = db.prepare_cached("SELECT entry_id, gl, dr, cr FROM ledger_lines WHERE tenant_id = ?1 ORDER BY entry_id, idx")?;
        for r in q.query_map([t], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?)))? {
            let (e, g, dr, cr) = r?;
            lines.entry(e).or_default().push(Line { a: serde_json::from_value(g.into())?, dr, cr });
        }
        let mut by: HashMap<String, Vec<Entry>> = HashMap::new();
        let mut q = db.prepare_cached("SELECT account_id, id, eff, posted, actor, code, memo, src, key, periods, reverses FROM ledger_entries WHERE tenant_id = ?1 ORDER BY seq")?;
        for r in q.query_map([t], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Entry {
                    id: r.get(1)?,
                    eff: r.get::<_, String>(2)?.parse().unwrap_or_default(),
                    posted: r.get(3)?,
                    by: r.get(4)?,
                    code: r.get(5)?,
                    memo: r.get(6)?,
                    src: r.get(7)?,
                    key: r.get(8)?,
                    periods: r.get(9)?,
                    rev: r.get(10)?,
                    rev_by: None,
                    lines: vec![],
                },
            ))
        })? {
            let (a, mut e) = r?;
            e.lines = lines.remove(&e.id).unwrap_or_default();
            self.posted.insert(e.id.clone());
            by.entry(a).or_default().push(e);
        }
        for a in &mut self.accts {
            a.ledger = by.remove(&a.id).unwrap_or_default();
            let rev: Vec<(String, String)> = a.ledger.iter().filter_map(|e| Some((e.rev.clone()?, e.id.clone()))).collect();
            for (orig, id) in rev {
                if let Some(e) = a.ledger.iter_mut().find(|e| e.id == orig) {
                    e.rev_by = Some(id);
                }
            }
        }
        Ok(())
    }
    /// Write what changed. New ledger entries and audit events are inserted; existing ones are never touched.
    pub fn save(&mut self, tx: &Transaction) -> Res<()> {
        let t = self.tenant.id.clone();
        tx.execute(
            "INSERT INTO tenants(id, body) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET body = excluded.body, version = version + 1",
            params![t, serde_json::to_string(&self.tenant)?],
        )?;
        let s = &mut self.seen;
        store(tx, &t, "users", &self.users, s)?;
        store(tx, &t, "branches", &self.branches, s)?;
        store(tx, &t, "rules", &self.rules, s)?;
        store(tx, &t, "conns", &self.conns, s)?;
        store(tx, &t, "grants", &self.grants, s)?;
        store(tx, &t, "hooks", &self.hooks, s)?;
        store(tx, &t, "jobs", &self.jobs, s)?;
        store(tx, &t, "incidents", &self.incidents, s)?;
        // Without the full record this only ever adds: rows that were not loaded are not touched.
        store(tx, &t, "notes", &self.notes, s)?;
        if self.full {
            store(tx, &t, "loans", &self.loans, s)?;
            store(tx, &t, "docs", &self.docs, s)?;
            store(tx, &t, "cases", &self.cases, s)?;
            store(tx, &t, "alerts", &self.alerts, s)?;
            store(tx, &t, "leads", &self.leads, s)?;
            store(tx, &t, "tasks", &self.tasks, s)?;
            store(tx, &t, "calls", &self.calls, s)?;
            store(tx, &t, "accts", &self.accts, s)?;
            store(tx, &t, "lossmit", &self.lossmit, s)?;
            store(tx, &t, "complaints", &self.complaints, s)?;
            for a in &self.accts {
                for e in &a.ledger {
                    if !self.posted.insert(e.id.clone()) {
                        continue;
                    }
                    tx.prepare_cached("INSERT INTO ledger_entries(tenant_id, account_id, id, eff, posted, actor, code, memo, src, key, periods, reverses) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)")?
                        .execute(params![t, a.id, e.id, e.eff.to_string(), e.posted, e.by, e.code, e.memo, e.src, e.key, e.periods, e.rev])?;
                    for (i, l) in e.lines.iter().enumerate() {
                        let g = serde_json::to_value(l.a)?;
                        tx.prepare_cached("INSERT INTO ledger_lines(tenant_id, entry_id, idx, gl, dr, cr) VALUES (?1,?2,?3,?4,?5,?6)")?
                            .execute(params![t, e.id, i as i64, g.as_str(), l.dr, l.cr])?;
                    }
                }
            }
        }
        for a in std::mem::take(&mut self.audits) {
            append_audit(tx, &t, &a)?;
        }
        Ok(())
    }
}

fn seal(prev: &str, t: &str, a: &AuditEvent) -> Res<String> {
    let mut h = Sha256::new();
    h.update(prev);
    h.update([0]);
    h.update(t);
    h.update([0]);
    h.update(serde_json::to_vec(a)?);
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
fn append_audit(tx: &Transaction, t: &str, a: &AuditEvent) -> Res<()> {
    let prev: String = tx
        .prepare_cached("SELECT hash FROM audit_events WHERE tenant_id = ?1 ORDER BY seq DESC LIMIT 1")?
        .query_row([t], |r| r.get(0))
        .optional()?
        .unwrap_or_default();
    let hash = seal(&prev, t, a)?;
    tx.prepare_cached("INSERT INTO audit_events(tenant_id, id, body, prev, hash) VALUES (?1,?2,?3,?4,?5)")?.execute(params![
        t,
        a.id,
        serde_json::to_string(a)?,
        prev,
        hash
    ])?;
    Ok(())
}
/// Newest first.
pub fn audit_page(db: &Db, t: &str, n: usize) -> Res<Vec<AuditEvent>> {
    let mut q = db.prepare_cached("SELECT body FROM audit_events WHERE tenant_id = ?1 ORDER BY seq DESC LIMIT ?2")?;
    let v = q.query_map(params![t, n as i64], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
    v.iter().map(|s| Ok(serde_json::from_str(s)?)).collect()
}
/// Recompute every link. Returns the number of events, or an error naming the first broken one.
pub fn verify_audit(db: &Db, t: &str) -> Res<Result<usize, String>> {
    let mut q = db.prepare_cached("SELECT id, body, prev, hash FROM audit_events WHERE tenant_id = ?1 ORDER BY seq")?;
    let rows = q
        .query_map([t], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut prev = String::new();
    for (id, body, p, hash) in &rows {
        if *p != prev || seal(&prev, t, &serde_json::from_str(body)?)? != *hash {
            return Ok(Err(id.clone()));
        }
        prev = hash.clone();
    }
    Ok(Ok(rows.len()))
}

pub fn tenant_ids(db: &Db) -> Res<Vec<String>> {
    Ok(db.prepare_cached("SELECT id FROM tenants ORDER BY rowid")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
}
/// Which tenant holds this record. Used only to log refused access; the answer is never shown.
pub fn owner_of(db: &Db, kind: &str, id: &str) -> Res<Option<String>> {
    if !KINDS.contains(&kind) {
        return Err(AppError::NotFound);
    }
    Ok(db.query_row(&format!("SELECT tenant_id FROM {kind} WHERE id = ?1"), [id], |r| r.get(0)).optional()?)
}
/// A single scoped lookup, the same shape every query uses.
pub fn exists_for(db: &Db, tenant: &str, kind: &str, id: &str) -> Res<bool> {
    if !KINDS.contains(&kind) {
        return Err(AppError::NotFound);
    }
    Ok(db.query_row(&format!("SELECT 1 FROM {kind} WHERE tenant_id = ?1 AND id = ?2"), [tenant, id], |_| Ok(())).optional()?.is_some())
}
pub fn meta<T: DeserializeOwned + Default>(db: &Db, k: &str) -> Res<T> {
    Ok(match db.query_row("SELECT value FROM meta WHERE key = ?1", [k], |r| r.get::<_, String>(0)).optional()? {
        Some(s) => serde_json::from_str(&s)?,
        None => T::default(),
    })
}
pub fn set_meta(db: &Db, k: &str, v: &impl Serialize) -> Res<()> {
    db.execute(
        "INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![k, serde_json::to_string(v)?],
    )?;
    Ok(())
}

pub fn open(path: &Path, passphrase: &str) -> Res<Db> {
    let db = Db::open(path)?;
    db.pragma_update(None, "key", passphrase)?;
    // The first read fails unless the key is right.
    db.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0)).map_err(|_| AppError::WrongPassphrase)?;
    db.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA temp_store = MEMORY;")?;
    migrate(&db)?;
    Ok(db)
}
fn migrate(db: &Db) -> Res<()> {
    let v: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if v > 1 {
        return Err(AppError::Refused("This workspace was made by a newer version of MortgageOS.".into()));
    }
    if v < 1 {
        let mut sql = String::from("BEGIN;");
        sql.push_str(include_str!("schema_v1.sql"));
        for k in KINDS {
            sql.push_str(&format!("CREATE TABLE {k}(tenant_id TEXT NOT NULL REFERENCES tenants(id), id TEXT NOT NULL, body TEXT NOT NULL CHECK (json_valid(body)), version INTEGER NOT NULL DEFAULT 1, PRIMARY KEY (tenant_id, id));"));
        }
        sql.push_str("PRAGMA user_version = 1; COMMIT;");
        db.execute_batch(&sql)?;
    }
    Ok(())
}
/// Empty the workspace. Only the sample workspace may call this.
pub fn wipe(db: &Db) -> Res<()> {
    db.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let names: Vec<String> = db
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for n in names {
        db.execute_batch(&format!("DROP TABLE IF EXISTS \"{n}\";"))?;
    }
    db.execute_batch("PRAGMA user_version = 0; PRAGMA foreign_keys = ON;")?;
    migrate(db)
}
