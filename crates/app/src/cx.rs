//! What a command handler works with: one tenant's records, a verified actor, and the effects to commit.
use crate::error::{refuse, AppError, Res};
use crate::secrets::SecretBroker;
use crate::store::{AuditEvent, Data, Job, JobKind};

use mortgage_domain::calendar::add;
use mortgage_domain::gates::{self, File, Policy};
use mortgage_domain::ledger::NewEntry;
use mortgage_domain::model::*;
use mortgage_domain::money::{parse_cents, Cents};
use mortgage_domain::NaiveDate;
use rand::Rng;

/// Owned copy of the policy, so handlers can change records while consulting it.
#[derive(Clone)]
pub struct Pol {
    pub today: NaiveDate,
    hol: Vec<Holiday>,
    rules: Vec<Rule>,
    docs: Vec<DocReq>,
    flows: Vec<Flow>,
}
impl Pol {
    pub fn of(t: &Tenant, rules: &[Rule], today: NaiveDate) -> Self {
        Pol { today, hol: t.holidays.clone(), rules: rules.to_vec(), docs: t.doc_req.clone(), flows: t.flows.clone() }
    }
    pub fn set_flow(&mut self, f: Flow) {
        self.flows = vec![f];
    }
    pub fn get(&self) -> Policy<'_> {
        Policy { today: self.today, hol: &self.hol, rules: &self.rules, docs: &self.docs, flows: &self.flows }
    }
}

pub fn uid(prefix: &str) -> String {
    const A: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut r = rand::thread_rng();
    prefix.chars().chain((0..10).map(|_| A[r.gen_range(0..A.len())] as char)).collect()
}

pub struct Cx<'a> {
    pub d: Data,
    pub me: User,
    pub today: NaiveDate,
    pub now: String,
    pub pol: Pol,
    pub secrets: &'a mut SecretBroker,
    pub toast: Option<String>,
    pub go: Option<String>,
    pub tour: Vec<&'static str>,
    pub settle: Option<Cents>,
    pub drop_refs: Vec<String>,
}

impl<'a> Cx<'a> {
    pub fn new(d: Data, me: User, today: NaiveDate, now: String, secrets: &'a mut SecretBroker) -> Self {
        let pol = Pol::of(&d.tenant, &d.rules, today);
        Cx { d, me, today, now, pol, secrets, toast: None, go: None, tour: vec![], settle: None, drop_refs: vec![] }
    }
    pub fn day(&self, n: i64) -> NaiveDate {
        add(self.today, n)
    }
    pub fn say(&mut self, s: impl Into<String>) {
        self.toast = Some(s.into());
    }
    pub fn to(&mut self, s: impl Into<String>) {
        self.go = Some(s.into());
    }

    pub fn audit(&mut self, action: impl Into<String>, obj: &str, detail: impl Into<String>) {
        self.audit_ref(action, obj, detail, "")
    }
    pub fn audit_ref(&mut self, action: impl Into<String>, obj: &str, detail: impl Into<String>, r: &str) {
        self.d.audits.push(AuditEvent {
            id: uid("EV"),
            at: self.now.clone(),
            by: self.me.name.clone(),
            action: action.into(),
            obj: obj.into(),
            detail: detail.into(),
            reference: r.into(),
            corr: uid("c"),
        });
    }
    pub fn notify(&mut self, text: impl Into<String>, href: impl Into<String>) {
        self.d.notes.push(Note { id: uid("N"), text: text.into(), href: href.into(), at: self.now.clone(), read: false });
    }
    pub fn job(&mut self, kind: JobKind) {
        self.d.jobs.push(Job { id: uid("J"), actor: self.me.id.clone(), kind });
    }
    pub fn ev(&self, x: impl Into<String>) -> Event {
        Event { at: Some(self.today), x: x.into(), by: self.me.name.clone() }
    }
    pub fn mark(&self, note: &str) -> Mark {
        Mark { by: self.me.id.clone(), name: self.me.name.clone(), at: Some(self.today), note: note.into() }
    }
    pub fn msg(&self, x: &str) -> Message {
        Message { at: self.now.clone(), x: x.into(), by: self.me.name.clone() }
    }
    pub fn entry(&self, code: &str, memo: impl Into<String>, src: impl Into<String>, key: impl Into<String>) -> NewEntry {
        NewEntry {
            id: uid("LE"),
            eff: self.today,
            posted: self.now.clone(),
            by: self.me.name.clone(),
            code: code.into(),
            memo: memo.into(),
            src: src.into(),
            key: key.into(),
        }
    }

    pub fn loan(&mut self, id: &str) -> Res<&mut Loan> {
        self.d.loans.iter_mut().find(|l| l.id == id).ok_or(AppError::NotFound)
    }
    /// A loan that is still open for changes.
    pub fn live(&mut self, id: &str) -> Res<&mut Loan> {
        let l = self.loan(id)?;
        if let Some(c) = &l.closed {
            return refuse(format!("This file is closed: {}.", c.to_lowercase()));
        }
        Ok(l)
    }
    pub fn acct(&mut self, id: &str) -> Res<&mut Account> {
        self.d.accts.iter_mut().find(|l| l.id == id).ok_or(AppError::NotFound)
    }
    pub fn file<'b>(&'b self, id: &str) -> Res<File<'b>> {
        Ok(File { loan: self.d.loans.iter().find(|l| l.id == id).ok_or(AppError::NotFound)?, docs: &self.d.docs, cases: &self.d.cases })
    }

    pub fn hold(&mut self, id: &str, kind: &str, reason: &str) -> Res<()> {
        let h =
            Hold { id: uid("H"), kind: kind.into(), reason: reason.into(), by: self.me.name.clone(), at: Some(self.today), released: None };
        let l = self.loan(id)?;
        l.holds.push(h);
        let name = l.name.clone();
        self.audit("Hold placed", id, format!("{kind}: {reason}"));
        self.notify(format!("{kind} hold on {name}"), format!("loan-{id}"));
        Ok(())
    }

    /// Choose this tenant's own connection for a provider family and log the call. `None` when nothing is connected.
    /// The mock adapters return at once; a real adapter goes behind this one function.
    pub fn call(&mut self, fam: &str, op: &str, purpose: &str) -> Res<Option<String>> {
        let today = self.today;
        let Some(c) = self.d.conns.iter_mut().find(|c| c.cat == fam && matches!(c.status, ConnStatus::Active | ConnStatus::Degraded))
        else {
            return Ok(None);
        };
        if c.exp < today {
            return refuse(format!("The credential for {} has expired. An administrator can replace it.", c.name));
        }
        if !c.scopes.iter().any(|s| s == op) {
            return refuse(format!("{} isn’t allowed to do “{op}”. An administrator chose that when connecting it.", c.name));
        }
        self.secrets.get(&self.d.tenant.id, &c.secret_ref)?;
        c.used += 1;
        c.last_ok = Some(today);
        let (id, name) = (c.id.clone(), c.name.clone());
        self.d.calls.push(ProviderCall {
            id: uid("RQ"),
            conn: id,
            op: op.into(),
            status: "OK".into(),
            ms: rand::thread_rng().gen_range(90..420),
            at: self.now.clone(),
            by: self.me.name.clone(),
            purpose: purpose.into(),
            idem: uid("ik"),
        });
        Ok(Some(name))
    }

    /// Fill in one of the organization's templates. Details follow the text when the template has no place for them.
    pub fn letter(&self, template: &str, l: &Loan, details: &str) -> String {
        let t = &self.d.tenant;
        let body = t.tpl.iter().find(|x| x.n == template).map(|x| x.body.as_str()).unwrap_or("{{details}}");
        let place = body.contains("{{details}}");
        let s = body
            .replace("{{borrower_name}}", &l.name)
            .replace("{{loan_number}}", &l.id)
            .replace("{{tenant_name}}", if t.dba.is_empty() { &t.name } else { &t.dba })
            .replace("{{contact_phone}}", self.d.users.iter().find(|u| u.id == l.lo).map(|u| u.phone.as_str()).unwrap_or_default())
            .replace("{{details}}", details);
        let s = s.trim();
        if place || details.is_empty() {
            s.into()
        } else {
            format!("{s}\n\n{details}")
        }
    }
    pub fn manual_task(&mut self, title: &str, href: String, r: &str, who: String, role: mortgage_domain::access::Role, due: i64) {
        self.d.tasks.push(Task {
            id: uid("TK"),
            key: None,
            title: title.into(),
            href,
            reference: r.into(),
            who,
            role: Some(role),
            due: self.day(due),
            ..Default::default()
        });
    }
}

/// Tasks are projections of unmet gates: they open and close themselves.
pub fn project_tasks(d: &mut Data, p: &Policy, now: &str) {
    let mut live = std::collections::HashSet::new();
    let mut fresh = vec![];
    for l in &d.loans {
        for g in gates::blocking(File { loan: l, docs: &d.docs, cases: &d.cases }, p) {
            let key = format!("{}:{}:{}", l.id, l.stage, g.k);
            if !d.tasks.iter().any(|t| t.done.is_none() && t.key.as_deref() == Some(&key)) {
                fresh.push(Task {
                    id: uid("TK"),
                    key: Some(key.clone()),
                    title: g.task.clone(),
                    why: g.why.clone(),
                    href: format!("loan-{}-{}", l.id, g.tab),
                    reference: l.id.clone(),
                    who: l.name.clone(),
                    role: Some(g.role),
                    due: add(p.today, g.days),
                    ..Default::default()
                });
            }
            live.insert((key, g.role, g.why));
        }
    }
    for t in d.tasks.iter_mut().filter(|t| t.done.is_none()) {
        let Some(k) = &t.key else { continue };
        match live.iter().find(|x| x.0 == *k) {
            Some((_, role, why)) => {
                t.role = Some(*role);
                t.why = why.clone();
            }
            None => {
                t.done = Some(now.into());
                t.done_by = "Workflow".into();
            }
        }
    }
    d.tasks.extend(fresh);
    let cut = add(p.today, -14).to_string();
    d.tasks.retain(|t| t.done.as_ref().is_none_or(|x| x.as_str() >= cut.as_str()));
}

pub fn date(s: &str) -> Res<NaiveDate> {
    s.parse().or_else(|_| refuse("Choose a date."))
}
pub fn cents(s: &str) -> Res<Cents> {
    parse_cents(s).filter(|v| *v >= 0).ok_or_else(|| AppError::Refused("Enter a dollar amount.".into()))
}
pub fn pos(s: &str) -> Res<Cents> {
    let v = cents(s)?;
    if v == 0 {
        refuse("Enter a dollar amount above zero.")
    } else {
        Ok(v)
    }
}
pub fn text<'s>(s: &'s str, what: &str) -> Res<&'s str> {
    let t = s.trim();
    if t.is_empty() {
        refuse(format!("Enter {what}."))
    } else if t.len() > 4000 {
        refuse("That text is too long.")
    } else {
        Ok(t)
    }
}
/// A reason that will be kept in the audit trail.
pub fn why(s: &str) -> Res<&str> {
    let t = s.trim();
    if t.chars().count() < 4 {
        refuse("Give a short reason.")
    } else {
        text(t, "a reason")
    }
}
