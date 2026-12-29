//! End-to-end checks through the same entry point the screens use.
use mortgage_app::{invoke, store, App};
use serde_json::{json, Value};
use std::sync::OnceLock;
use tempfile::TempDir;

const PASS: &str = "correct horse battery";
struct W {
    app: App,
    dir: TempDir,
}
impl W {
    /// Building the sample is slow, so it is made once and copied.
    fn sample() -> W {
        static MADE: OnceLock<TempDir> = OnceLock::new();
        let src = MADE.get_or_init(|| {
            let d = tempfile::tempdir().unwrap();
            let mut a = App::new(d.path());
            let r = invoke(&mut a, "create", json!({ "passphrase": PASS, "start": "sample" }));
            assert_eq!(r["ok"], true, "{}", r["error"]);
            d
        });
        let dir = tempfile::tempdir().unwrap();
        for f in ["workspace.db", "secrets.vault"] {
            std::fs::copy(src.path().join(f), dir.path().join(f)).unwrap();
        }
        let mut w = W { app: App::new(dir.path()), dir };
        w.ok("unlock", json!({ "passphrase": PASS }));
        w
    }
    fn call(&mut self, op: &str, a: Value) -> Value {
        invoke(&mut self.app, op, a)
    }
    fn ok(&mut self, op: &str, a: Value) -> Value {
        let r = self.call(op, a.clone());
        assert_eq!(r["ok"], true, "{op} {a}: {}", r["error"]);
        r
    }
    fn act(&mut self, who: &str) -> Value {
        self.ok("actAs", json!({ "id": who }))["snapshot"].clone()
    }
    fn x(&mut self, name: &str, args: Value) -> Value {
        self.ok("execute", json!({ "name": name, "args": args }))
    }
    fn no(&mut self, name: &str, args: Value) -> Value {
        let r = self.call("execute", json!({ "name": name, "args": args }));
        assert_eq!(r["ok"], false, "{name} should have been refused");
        r
    }
    fn snap(&mut self) -> Value {
        self.ok("snapshot", json!({}))["snapshot"].clone()
    }
    fn loan(&mut self, id: &str) -> Value {
        find(&self.snap()["loans"], id)
    }
    fn db(&self) -> rusqlite::Connection {
        store::open(&self.dir.path().join("workspace.db"), PASS).unwrap()
    }
}
fn find(v: &Value, id: &str) -> Value {
    v.as_array().unwrap().iter().find(|x| x["id"] == id).unwrap_or_else(|| panic!("{id} is missing")).clone()
}

#[test]
fn one_tenant_never_sees_another() {
    let mut w = W::sample();
    w.act("u-b2");
    let mut s = w.snap();
    s["personas"] = json!([]); // the list used to switch person names everyone in this workspace
    for word in ["AF1042", "Avery Sample", "SV2201", "Tessa Quill", "LC301"] {
        assert!(!s.to_string().contains(word), "{word} leaked");
    }
    assert_eq!(s["loans"].as_array().unwrap().len(), 2);
    for (cmd, args) in [
        ("note", json!({ "id": "AF1042", "x": "hello" })),
        ("order", json!({ "id": "AF1042", "k": "credit" })),
        ("ingest", json!({ "id": "AF1042", "types": ["W-2"] })),
        ("hold", json!({ "id": "AF1042", "type": "Legal", "reason": "testing" })),
    ] {
        assert_eq!(w.no(cmd, args)["error"], "That record isn’t in this workspace.");
    }
    assert_eq!(w.ok("openRecord", json!({ "kind": "loans", "id": "AF1042" }))["value"]["found"], false);
    let owner = w.act("u-comp");
    let n = owner["audit"].as_array().unwrap().iter().filter(|e| e["action"] == "Access refused" && e["obj"] == "AF1042").count();
    assert_eq!(n, 5, "every attempt is written to the owner’s trail");
}

#[test]
fn portals_and_console_get_only_their_part() {
    let mut w = W::sample();
    let b = w.act("u-bor");
    assert_eq!(b["loans"].as_array().unwrap().len(), 1);
    assert!(!b.to_string().contains("Address on file differs"), "internal review is hidden from the borrower");
    w.no("msg", json!({ "id": "AF1043", "x": "hi" }));
    assert_eq!(w.no("advance", json!({ "id": "AF1042" }))["need"], "advance");
    assert_eq!(w.act("u-part")["loans"].as_array().unwrap().len(), 0);
    w.act("u-proc");
    w.x("tAsk", json!({ "id": "AF1042", "x": "E1" }));
    let p = w.act("u-part");
    assert_eq!(p["loans"].as_array().unwrap().len(), 1);
    assert!(p["loans"][0].get("amount").is_none() && p["loans"][0].get("name").is_none());
    let o = w.act("u-op");
    assert_eq!(o["loans"].as_array().unwrap().len(), 0);
    for word in ["AF1042", "8,450", "secret-ref", "SV2201"] {
        assert!(!o.to_string().contains(word), "{word} reached the console");
    }
    assert_eq!(w.no("note", json!({ "id": "AF1042", "x": "hi" }))["ok"], false);
    w.x("isoRun", json!({}));
    let iso = w.snap()["iso"]["rows"].clone();
    assert!(iso.as_array().unwrap().len() >= 12 && iso.as_array().unwrap().iter().all(|r| r["ok"] == true), "{iso}");
    // Roles without the servicing area get no accounts, and can't act on one they know the number of.
    assert_eq!(w.act("u-uw")["accts"].as_array().unwrap().len(), 0);
    w.no("aNote", json!({ "id": "SV2201", "x": "hi" }));
}

#[test]
fn credentials_stay_out_of_the_database_and_the_screens() {
    let mut w = W::sample();
    w.act("u-admin");
    let secret = "SUPER-SECRET-99";
    let r = w.x("connNew", json!({ "fam": 10, "acct": "demo", "branch": "All branches", "scopes": "Policy verification", "exp": "2099-01-01", "credential": secret }));
    assert!(!r.to_string().contains(secret));
    let id = r["go"].as_str().unwrap().trim_start_matches("conn-").to_string();
    w.no("cAct", json!({ "id": id }));
    w.x("cTest", json!({ "id": id }));
    w.ok("runJobs", json!({}));
    w.x("cAct", json!({ "id": id }));
    let db = w.db();
    for t in store::KINDS.iter().chain(&["tenants", "meta", "audit_events"]) {
        let n: i64 = db
            .query_row(
                &format!("SELECT count(*) FROM {t} WHERE {} LIKE ?1", if *t == "meta" { "value" } else { "body" }),
                [format!("%{secret}%")],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0, "{t}");
    }
    drop(db);
    for f in std::fs::read_dir(w.dir.path()).unwrap() {
        let b = std::fs::read(f.unwrap().path()).unwrap();
        for word in [secret, "Avery Sample", "SQLite format"] {
            assert!(!b.windows(word.len()).any(|x| x == word.as_bytes()), "{word} is readable on disk");
        }
    }
    // The reference is hidden from people who don't administer connections.
    assert!(!w.act("u-proc").to_string().contains("secret-ref"));
}

#[test]
fn workspace_opens_only_with_its_passphrase() {
    let mut w = W::sample();
    w.ok("lock", json!({}));
    assert_eq!(w.call("snapshot", json!({}))["locked"], true);
    assert_eq!(w.no("readAll", json!({}))["locked"], true);
    assert_eq!(w.call("unlock", json!({ "passphrase": "wrong one entirely" }))["error"], "That passphrase doesn’t open this workspace.");
    w.ok("unlock", json!({ "passphrase": PASS }));
    assert_eq!(w.call("create", json!({ "passphrase": PASS, "start": "clean", "operator": "Pat" }))["ok"], false);
    let d = tempfile::tempdir().unwrap();
    let mut a = App::new(d.path());
    assert_eq!(invoke(&mut a, "create", json!({ "passphrase": "short", "start": "sample" }))["ok"], false);
    let r = invoke(&mut a, "create", json!({ "passphrase": PASS, "start": "clean", "operator": "Pat Demo" }));
    assert_eq!(
        (&r["ok"], &r["snapshot"]["me"]["name"], r["snapshot"]["tenants"].as_array().unwrap().len()),
        (&json!(true), &json!("Pat Demo"), 0)
    );
    assert_eq!(invoke(&mut a, "reset", json!({}))["ok"], false, "a real workspace can't be wiped");
    assert_eq!(invoke(&mut a, "clock", json!({ "days": 3 }))["ok"], false);
}

#[test]
fn money_history_and_audit_cannot_be_rewritten() {
    let mut w = W::sample();
    let s = w.act("u-serv");
    let a = find(&s["accts"], "SV2201");
    let (due, prin) = (a["x"]["monthly"].as_i64().unwrap(), a["x"]["bal"]["prin"].as_i64().unwrap());
    let today = s["today"].as_str().unwrap().to_string();
    let pay = json!({ "acct": "SV2201", "amt": format!("{}.{:02}", due / 100, due % 100), "mode": "regular", "src": "Check", "eff": today, "key": "k-1" });
    w.x("pay", pay.clone());
    assert_eq!(w.x("pay", pay)["toast"], "Same key, so nothing was posted twice.");
    let b = find(&w.snap()["accts"], "SV2201");
    assert_eq!(b["ledger"].as_array().unwrap().len(), a["ledger"].as_array().unwrap().len() + 1);
    let e = b["ledger"].as_array().unwrap().last().unwrap()["id"].clone();
    w.x("rev", json!({ "id": "SV2201", "e": e, "reason": "bank return" }));
    w.no("rev", json!({ "id": "SV2201", "e": e, "reason": "bank return" }));
    let c = find(&w.snap()["accts"], "SV2201");
    assert_eq!((c["x"]["bal"]["prin"].as_i64().unwrap(), &c["next"]), (prin, &a["next"]));
    assert!(c["x"]["problems"].as_array().unwrap().is_empty());
    let db = w.db();
    for q in [
        "UPDATE ledger_entries SET memo = 'x'",
        "DELETE FROM ledger_entries",
        "UPDATE ledger_lines SET dr = 1",
        "DELETE FROM ledger_lines",
        "UPDATE audit_events SET body = '{}'",
        "DELETE FROM audit_events",
    ] {
        assert!(db.execute(q, []).is_err(), "{q}");
    }
    // Even with the guards removed, an edited event breaks the chain.
    db.execute_batch("DROP TRIGGER audit_no_update").unwrap();
    assert_eq!(w.ok("verifyAudit", json!({}))["value"]["ok"], true);
    db.execute("UPDATE audit_events SET body = replace(body, 'Leo Marsh', 'Someone') WHERE seq = (SELECT min(seq) FROM audit_events WHERE tenant_id = 'alder')", []).unwrap();
    assert_eq!(w.ok("verifyAudit", json!({}))["value"]["ok"], false);
}

#[test]
fn servicing_rules_hold() {
    let mut w = W::sample();
    let s = w.act("u-serv");
    let today = s["today"].clone();
    // Bankruptcy stops outreach and foreclosure.
    w.no("early", json!({ "id": "SV2205", "k": "live" }));
    w.act("u-comp");
    w.no("fcGo", json!({ "id": "SV2205", "s": "Referred to attorney", "reason": "reviewed file" }));
    assert!(w.no("fcGo", json!({ "id": "SV2209", "s": "Referred to attorney", "reason": "reviewed file" }))["error"]
        .as_str()
        .unwrap()
        .starts_with("Not met"));
    w.act("u-serv");
    for k in ["live", "write"] {
        w.x("early", json!({ "id": "SV2209", "k": k }));
    }
    w.x("mil", json!({ "id": "SV2209" }));
    assert_eq!(w.no("fcGo", json!({ "id": "SV2209", "s": "Referred to attorney", "reason": "reviewed file" }))["need"], "legal");
    w.act("u-comp");
    w.x("fcGo", json!({ "id": "SV2209", "s": "Referred to attorney", "reason": "reviewed file" }));
    // Loss mitigation offers wait for a complete application.
    w.act("u-serv");
    w.no("lmOffer", json!({ "id": "LM41", "n": "Forbearance", "reason": "best fit" }));
    for i in 2..4 {
        w.x("lmDoc", json!({ "id": "LM41", "i": i }));
    }
    w.x("lmOffer", json!({ "id": "LM41", "n": "Forbearance", "reason": "best fit" }));
    w.x("lmEnd", json!({ "id": "LM41", "s": "accepted" }));
    // Requests are classified, acknowledged and answered.
    w.no("crAck", json!({ "id": "CR81" }));
    w.x("crCls", json!({ "id": "CR81", "cls": "NOE", "why": "says it was misapplied" }));
    w.x("crAck", json!({ "id": "CR81" }));
    w.x("crResp", json!({ "id": "CR81", "reason": "corrected" }));
    // Payoff empties the account.
    w.x("payGo", json!({ "id": "SV2202", "good": today, "reason": "wire 1" }));
    let a = find(&w.snap()["accts"], "SV2202");
    for g in ["prin", "esc", "sus", "feer"] {
        assert_eq!(a["x"]["bal"][g], 0, "{g}");
    }
    w.no("pay", json!({ "acct": "SV2202", "amt": "10", "mode": "regular", "src": "Check", "eff": today, "key": "k-9" }));
}

#[test]
fn a_loan_goes_from_application_to_payoff() {
    let mut w = W::sample();
    w.act("u-lo");
    let r = w.x("submitApp", json!({ "draft": { "name": "Taylor Mocksmith", "email": "t@example.com", "purpose": "Purchase", "occ": "Primary residence", "ptype": "Single family", "addr": "9 Demo Way", "city": "Testville", "state": "TX", "zip": "00001", "value": "400,000", "amount": "320000", "product": "Conventional 30-year", "score": "750", "emp": "Specimen Co", "inc": "9,000", "ass": "130000", "card": "450", "d1": "Yes", "d2": "No", "d3": "No", "consent": "1", "i": 6, "owner": "u-lo" } }));
    let id = r["go"].as_str().unwrap().trim_start_matches("loan-").to_string();
    let i = id.as_str();
    w.no("advance", json!({ "id": i }));
    w.x("disc", json!({ "id": i, "k": "LE", "m": "E-sign" }));
    w.no("cb", json!({ "id": i, "reason": "early" }));
    w.x("discRecv", json!({ "id": i, "k": "LE" }));
    w.x("itp", json!({ "id": i, "reason": "by phone" }));
    w.x("advance", json!({ "id": i }));
    // processing
    w.act("u-proc");
    w.x("ingest", json!({ "id": i, "types": ["Pay stub", "W-2", "Bank statement", "Photo ID", "Purchase contract"] }));
    w.ok("runJobs", json!({}));
    let docs: Vec<Value> = w.snap()["docs"].as_array().unwrap().iter().filter(|d| d["loan"] == i).cloned().collect();
    assert_eq!(docs.len(), 5);
    for d in &docs {
        for f in d["fields"].as_array().unwrap().iter().filter(|f| f["status"] == "conflict") {
            w.x("resolve", json!({ "l": i, "d": d["id"], "f": f["k"], "use": "doc" }));
        }
        w.x("confAll", json!({ "l": i, "d": d["id"] }));
    }
    assert_eq!(w.loan(i)["incomes"][0]["mo"], 873_000, "the chosen document value is on the loan");
    for k in ["credit", "identity", "employment", "assets", "transcript", "flood"] {
        w.x("order", json!({ "id": i, "k": k }));
    }
    w.ok("runJobs", json!({}));
    w.x("tOrder", json!({ "id": i }));
    w.x("tRecv", json!({ "id": i }));
    w.x("apOrder", json!({ "id": i }));
    w.x("apRecv", json!({ "id": i }));
    w.x("advance", json!({ "id": i }));
    // underwriting
    assert_eq!(w.no("dec", json!({ "id": i, "type": "Approved", "note": "looks fine" }))["need"], "decide");
    w.act("u-uw");
    w.x("apOk", json!({ "id": i }));
    w.no("dec", json!({ "id": i, "type": "Approved", "note": "looks fine" }));
    w.x("aus", json!({ "id": i }));
    w.x("dec", json!({ "id": i, "type": "Approved", "note": "Meets program settings", "std": "1" }));
    w.x("advance", json!({ "id": i }));
    // conditions: the person who submits evidence can't clear it
    let conds: Vec<Value> = w.loan(i)["conds"].as_array().unwrap().clone();
    assert_eq!(conds.len(), 4);
    w.x("cSub", json!({ "id": i, "c": conds[0]["id"], "reason": "uploaded" }));
    w.no("cClr", json!({ "id": i, "c": conds[0]["id"] }));
    w.x("cBack", json!({ "id": i, "c": conds[0]["id"], "reason": "wrong month" }));
    w.act("u-proc");
    for c in &conds {
        w.x("cSub", json!({ "id": i, "c": c["id"], "reason": "uploaded" }));
    }
    w.act("u-uw");
    for c in &conds {
        w.x("cClr", json!({ "id": i, "c": c["id"] }));
    }
    w.act("u-proc");
    w.x("tAsk", json!({ "id": i, "x": "E1" }));
    w.act("u-part");
    w.x("agent", json!({ "id": i, "x": "E1", "ev": "Release TEST-1" }));
    w.act("u-proc");
    w.x("tClear", json!({ "id": i, "x": "E1", "reason": "release recorded" }));
    w.act("u-lo");
    w.x("lockReq", json!({ "id": i, "days": "30", "pts": "0" }));
    assert_eq!(w.no("lockOk", json!({ "id": i }))["need"], "lock.confirm");
    w.act("u-fund");
    w.x("lockOk", json!({ "id": i }));
    // a hold beats everything
    w.act("u-uw");
    w.x("hold", json!({ "id": i, "type": "Compliance", "reason": "checking" }));
    w.no("advance", json!({ "id": i }));
    assert_eq!(w.no("release", json!({ "id": i, "h": "x", "reason": "done now" }))["need"], "hold.release");
    let h = w.loan(i)["holds"][0]["id"].clone();
    w.act("u-comp");
    w.x("release", json!({ "id": i, "h": h, "reason": "checked" }));
    w.act("u-uw");
    w.x("advance", json!({ "id": i }));
    // closing waits out the disclosure period
    w.act("u-close");
    w.x("disc", json!({ "id": i, "k": "CD", "m": "E-sign" }));
    w.x("discRecv", json!({ "id": i, "k": "CD" }));
    let l = w.loan(i);
    let (first, today) = (l["x"]["earliest"].as_str().unwrap().to_string(), w.snap()["today"].as_str().unwrap().to_string());
    assert!(w.no("clo", json!({ "id": i, "date": today, "agent": "Specimen Title Agency", "hazard": "1" }))["error"]
        .as_str()
        .unwrap()
        .contains("waiting period"));
    w.x("clo", json!({ "id": i, "date": first, "agent": "Specimen Title Agency", "hazard": "1" }));
    w.x("advance", json!({ "id": i }));
    w.no("sign", json!({ "id": i }));
    let d = |s: &str| s.parse::<chrono::NaiveDate>().unwrap();
    let n = (d(&first) - d(&today)).num_days();
    w.ok("clock", json!({ "days": n }));
    w.x("sign", json!({ "id": i }));
    w.x("cash", json!({ "id": i, "reason": "wire received" }));
    // two people for the wire, even if one holds both permissions
    w.act("u-admin");
    w.x("rperm", json!({ "r": "closer", "k": "fund", "v": true }));
    let ask = w.snap()["tenants"][0]["asks"][0]["id"].clone();
    assert_eq!(w.no("askOk", json!({ "id": ask }))["error"], "Someone else must approve this.");
    w.act("u-comp");
    w.x("askOk", json!({ "id": ask }));
    w.act("u-close");
    w.no("fapp", json!({ "id": i }));
    w.x("cb", json!({ "id": i, "reason": "called the known number" }));
    assert_eq!(w.no("fapp", json!({ "id": i }))["error"], "The person who made the callback can’t also authorize.");
    w.act("u-fund");
    w.no("ffund", json!({ "id": i }));
    w.x("fapp", json!({ "id": i }));
    w.x("ffund", json!({ "id": i }));
    w.x("advance", json!({ "id": i }));
    // after closing
    w.act("u-close");
    w.x("recS", json!({ "id": i }));
    let now = w.snap()["today"].clone();
    w.x("rec", json!({ "id": i, "inst": "TEST-1", "at": now }));
    w.x("advance", json!({ "id": i }));
    w.x("trail", json!({ "id": i, "i": 1 }));
    w.act("u-uw");
    w.x("qc", json!({ "id": i, "r": "Pass" }));
    w.act("u-fund");
    w.x("dlv", json!({ "id": i }));
    w.x("dlp", json!({ "id": i }));
    w.act("u-serv");
    let sv = w.x("board", json!({ "id": i }))["snapshot"]["accts"].as_array().unwrap().last().unwrap().clone();
    w.no("board", json!({ "id": i }));
    assert_eq!((&sv["loan"], sv["x"]["bal"]["prin"].as_i64()), (&json!(i), Some(32_000_000)));
    w.act("u-fund");
    w.x("advance", json!({ "id": i }));
    assert_eq!(w.loan(i)["stage"], 8);
    let s = w.act("u-serv");
    let sid = sv["id"].as_str().unwrap();
    w.x("payGo", json!({ "id": sid, "good": s["today"], "reason": "wire 7" }));
    w.x("rel", json!({ "id": sid }));
    let a = find(&w.snap()["accts"], sid);
    assert!(a["x"]["bal"]["prin"] == 0 && a["x"]["problems"].as_array().unwrap().is_empty() && !a["release"].is_null());
    // it is all still there after locking and opening again
    w.ok("lock", json!({}));
    w.ok("unlock", json!({ "passphrase": PASS }));
    assert!(!find(&w.snap()["accts"], sid)["paid"].is_null());
}

#[test]
fn a_new_organization_goes_live_only_when_both_sides_sign() {
    let mut w = W::sample();
    w.act("u-op");
    let r = w.x("tNew", json!({ "name": "Test Harbor Mortgage LLC", "type": "Lender", "an": "Ada Admin", "ae": "ada@example.com", "tier": "Pooled", "mods": ["originate", "process", "close"] }));
    let t = r["go"].as_str().unwrap().trim_start_matches("tenant-").to_string();
    let ada = format!("u-{t}");
    assert_eq!(w.call("actAs", json!({ "id": ada }))["ok"], false);
    w.no("tLive", json!({ "id": t }));
    w.x("tSub", json!({ "id": t }));
    w.x("tProv", json!({ "id": t }));
    for _ in 0..6 {
        w.ok("runJobs", json!({}));
    }
    w.act(&ada);
    w.no("tNext", json!({}));
    w.x("org", json!({ "name": "Test Harbor Mortgage LLC", "dba": "", "type": "Lender", "entity": "LLC", "nmls": "DEMO-9", "addr": "1 Test", "contact": "Ada", "email": "a@example.com", "states": "TX" }));
    w.x("br", json!({ "name": "Main", "state": "TX", "addr": "1 Test", "mgr": "" }));
    let mut ids = vec![];
    for (n, role) in [("Lee Loan", "lo"), ("Cam Comp", "compliance")] {
        let s =
            w.x("inv", json!({ "name": n, "email": format!("{role}@example.com"), "role": role, "branch": "Main" }))["snapshot"].clone();
        let u = s["users"].as_array().unwrap().last().unwrap()["id"].as_str().unwrap().to_string();
        w.x("uAcc", json!({ "id": u }));
        ids.push(u);
    }
    w.x("prod", json!({ "items": (0..5).map(|_| json!({ "on": true, "ltv": "95", "dti": "45", "fico": "620", "base": "6.5" })).collect::<Vec<_>>() }));
    w.x("tNext", json!({}));
    w.x(
        "connNew",
        json!({ "fam": 0, "acct": "d", "branch": "Main", "scopes": ["Tri-merge report"], "exp": "2099-01-01", "credential": "abcdef" }),
    );
    let c = w.snap()["conns"][0]["id"].clone();
    w.x("cTest", json!({ "id": c }));
    w.ok("runJobs", json!({}));
    w.x("cAct", json!({ "id": c }));
    w.x("tNext", json!({}));
    w.x("tplOk", json!({}));
    w.x("secu", json!({ "mfa": "Required for everyone", "session": "30", "issuer": "", "client": "" }));
    w.x("ret", json!({ "loan": "7", "serv": "7", "comms": "3", "audit": "7" }));
    let rule = w.snap()["rules"][0]["id"].clone();
    w.x("rEd", json!({ "id": rule, "param": "2", "eff": "2099-01-01", "why": "stricter policy" }));
    assert_eq!(w.no("rOk", json!({ "id": rule }))["need"], "rule");
    w.act(&ids[0]);
    w.no("newLead", json!({ "name": "A", "phone": "", "purpose": "Purchase", "value": "300000", "src": "Web form" }));
    w.act(&ids[1]);
    w.x("rAll", json!({}));
    // Approved today for a later date: the old value holds until then.
    let r = w.snap()["rules"][0].clone();
    assert_eq!((&r["param"], &r["later"]["param"]), (&json!(3), &json!(2)));
    w.x("rEd", json!({ "id": rule, "param": "3", "eff": "2027-01-01", "why": "back again" }));
    w.no("rOk", json!({ "id": rule }));
    w.x("rNo", json!({ "id": rule }));
    w.act(&ada);
    w.x("tNext", json!({}));
    w.act("u-op");
    w.x("tLive", json!({ "id": t }));
    w.act(&ids[0]);
    w.x("newLead", json!({ "name": "A Person", "phone": "", "purpose": "Purchase", "value": "300000", "src": "Web form" }));
    // Suspending shuts everyone out; servicing was never included.
    w.act("u-op");
    w.x("tSt", json!({ "id": t, "s": "suspended", "reason": "requested" }));
    assert_eq!(w.call("actAs", json!({ "id": ada }))["ok"], false);
}

/// A complete application, with a few fields replaced.
fn draft(over: Value) -> Value {
    let mut d = json!({ "name": "Robin Fixture", "email": "r@example.com", "purpose": "Purchase", "occ": "Primary residence", "ptype": "Single family", "addr": "1 Demo Way", "city": "Testville", "state": "TX", "zip": "00001", "value": "400000", "amount": "300000", "product": "Conventional 30-year", "score": "750", "emp": "Specimen Co", "inc": "9000", "ass": "130000", "card": "0", "d1": "Yes", "d2": "No", "d3": "No", "consent": "1" });
    for (k, v) in over.as_object().unwrap() {
        d[k] = v.clone();
    }
    json!({ "draft": d })
}
fn gone(r: &Value) -> String {
    r["go"].as_str().unwrap().trim_start_matches("loan-").to_string()
}

#[test]
fn a_designed_flow_drives_new_loans_and_leaves_old_ones_alone() {
    let mut w = W::sample();
    w.act("u-lo");
    let old = gone(&w.x("submitApp", draft(json!({}))));
    w.act("u-admin");
    w.no("fStage", json!({ "title": "Early", "after": "0" }));
    w.x("fNew", json!({}));
    let s = w.x("fStage", json!({ "title": "Manager review", "after": "0" }));
    let st = s["snapshot"]["tenants"][0]["draft"]["stages"][0]["id"].as_str().unwrap().to_string();
    let step = |at: &str, title: &str, min: &str| json!({ "at": at, "title": title, "role": "lo", "days": "2", "purpose": "Purchase", "products": [], "states": ["TX"], "min": min, "max": "" });
    assert!(w.no("fSend", json!({ "note": "bigger loans get a review" }))["error"].as_str().unwrap().contains("Manager review"));
    w.x("fStep", step(&st, "Manager signs off", "250000"));
    w.x("fStep", step("0", "Call the borrower", ""));
    assert!(w.no("fBuilt", json!({ "k": "cd", "role": "closer", "days": "1" }))["error"].as_str().unwrap().contains("can’t be left out"));
    w.x("fBuilt", json!({ "k": "appr", "role": "processor", "days": "4" }));
    let path = w.ok(
        "preview",
        json!({ "kind": "flow", "args": { "v": "draft", "purpose": "Purchase", "state": "TX", "amount": "300000", "product": "" } }),
    )["value"]
        .clone();
    assert_eq!((&path[1]["name"], &path[1]["own"]), (&json!("Manager review"), &json!(true)));
    assert!(!path.to_string().contains("Appraisal"), "both appraisal steps are left out together");
    w.x("fSend", json!({ "note": "bigger loans get a review" }));
    w.no("fStep", step("0", "Too late", ""));
    assert!(w.no("fOk", json!({}))["error"].as_str().unwrap().contains("Someone other"));
    w.act("u-comp");
    w.x("fOk", json!({}));

    w.act("u-lo");
    let (big, small) = (gone(&w.x("submitApp", draft(json!({})))), gone(&w.x("submitApp", draft(json!({ "amount": "200000" })))));
    assert_eq!((w.loan(&old)["flow"].as_i64(), w.loan(&big)["flow"].as_i64()), (Some(0), Some(1)));
    assert_eq!((&w.loan(&small)["x"]["next"], &w.loan(&big)["x"]["next"]), (&json!("Processing"), &json!("Manager review")));
    let i = big.as_str();
    w.x("disc", json!({ "id": i, "k": "LE", "m": "E-sign" }));
    w.x("discRecv", json!({ "id": i, "k": "LE" }));
    w.x("itp", json!({ "id": i, "reason": "by phone" }));
    assert_eq!(w.no("advance", json!({ "id": i }))["error"], "1 thing left before this loan can move.");
    let key = |w: &mut W| w.loan(i)["x"]["gates"].as_array().unwrap().iter().find(|g| g["own"] == true).unwrap()["k"].clone();
    let k = key(&mut w);
    w.act("u-proc");
    assert!(w.no("stepDone", json!({ "id": i, "s": k, "reason": "called them" }))["error"].as_str().unwrap().contains("loan officer"));
    w.act("u-lo");
    w.x("stepDone", json!({ "id": i, "s": k, "reason": "called them" }));
    w.x("advance", json!({ "id": i }));
    let l = w.loan(i);
    assert_eq!((&l["stage"], &l["x"]["place"]), (&json!(0), &json!("Manager review")));
    assert!(w.snap()["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["ref"] == i && t["title"] == "Manager signs off" && t["done"].is_null()));
    w.no("advance", json!({ "id": i }));
    let k = key(&mut w);
    w.x("stepDone", json!({ "id": i, "s": k, "reason": "manager agreed" }));
    w.x("advance", json!({ "id": i }));
    assert_eq!(w.loan(i)["x"]["place"], "Processing");
    w.x("sendBack", json!({ "id": i, "reason": "wrong property" }));
    assert_eq!(w.loan(i)["x"]["place"], "Application");
}

#[test]
fn authority_needs_a_second_person_and_scope_hides_other_loans() {
    let mut w = W::sample();
    w.act("u-admin");
    // An administrator can't quietly give themselves the power to fund.
    w.x("rperm", json!({ "r": "admin", "k": "fund", "v": true }));
    assert!(!w.snap()["can"].as_array().unwrap().contains(&json!("fund")));
    let s = w.x("cRole", json!({ "title": "Junior processor", "base": "processor", "perms": ["doc", "order"] }))["snapshot"].clone();
    let role = s["tenants"][0]["custom"][0]["id"].clone();
    w.x("uRole", json!({ "id": "u-proc", "role": "processor", "custom": role }));
    assert_eq!(w.act("u-proc")["can"].as_array().unwrap().len(), 2);
    assert_eq!(w.no("advance", json!({ "id": "AF1042" }))["need"], "advance");
    w.act("u-admin");
    w.no("cRoleX", json!({ "id": role }));
    w.x("uRole", json!({ "id": "u-proc", "role": "processor", "extra": "underwriter" }));
    assert_eq!(w.act("u-proc")["can"].as_array().unwrap().len(), 2, "underwriting power waits for approval");
    let ask = find_title(&w.snap(), "Processor and Underwriter");
    w.act("u-comp");
    w.x("askOk", json!({ "id": ask }));
    assert!(w.act("u-proc")["can"].as_array().unwrap().contains(&json!("decide")));
    // Someone limited to their own branch.
    w.act("u-admin");
    let edit = |id: &str, scope: &str, limit: &str| json!({ "id": id, "name": "Someone Else", "email": format!("{id}@example.com"), "phone": "", "branch": "Mountain", "nmls": "", "scope": scope, "limit": limit });
    w.x("uEdit", edit("u-proc", "branch", ""));
    let s = w.act("u-proc");
    assert!(s["loans"].as_array().unwrap().is_empty() && s["docs"].as_array().unwrap().is_empty());
    assert!(!s["notes"].to_string().contains("AF1042") && !s["audit"].to_string().contains("AF1042"));
    w.no("note", json!({ "id": "AF1042", "x": "hello" }));
    assert_eq!(w.ok("openRecord", json!({ "kind": "loans", "id": "AF1042" }))["value"]["found"], false);
    w.act("u-admin");
    assert_eq!(w.snap()["loans"].as_array().unwrap().iter().filter(|l| l["id"] == "AF1042").count(), 1, "hiding never deletes");
    // An approval limit.
    let id = w.snap()["loans"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["stage"] == 2 && l["closed"].is_null() && l["holds"].as_array().unwrap().iter().all(|h| !h["released"].is_null()))
        .unwrap()["id"]
        .clone();
    w.x("uEdit", edit("u-uw", "all", "1000"));
    w.act("u-uw");
    w.x("aus", json!({ "id": id }));
    assert!(w.no("dec", json!({ "id": id, "type": "Approved", "note": "looks fine" }))["error"]
        .as_str()
        .unwrap()
        .contains("approval limit"));
}
fn find_title(s: &Value, part: &str) -> Value {
    s["tenants"][0]["asks"].as_array().unwrap().iter().find(|a| a["title"].as_str().unwrap().contains(part)).unwrap()["id"].clone()
}

#[test]
fn parameters_change_what_happens() {
    let mut w = W::sample();
    w.act("u-lo");
    assert!(w.no("submitApp", draft(json!({ "state": "HI" })))["error"].as_str().unwrap().contains("isn’t licensed"));
    w.act("u-admin");
    w.x("prodPut", json!({ "title": "Texas starter", "ltv": "97", "dti": "50", "fico": "600", "base": "6", "term": "360", "min": "100,000", "max": "350,000", "states": ["TX"], "purpose": "Purchase", "mi": "none" }));
    w.x(
        "par",
        json!({ "prefix": "zz", "taxPct": "2", "insPct": "0.42", "miPct": "0.55", "reserves": "2", "point": "0.25", "lockTwo": "1" }),
    );
    w.x("pFee", json!({ "title": "Doc prep", "pct": "0", "amt": "500", "purpose": "all" }));
    w.x("pPick", json!({ "k": "docs", "v": "Gift letter" }));
    w.x("dReq", json!({ "kind": "Gift letter", "applies": "all", "product": "Texas starter" }));
    w.no("pAdj", json!({ "k": "score", "min": "710", "max": "720", "add": "0.5" }));
    w.x("uLic", json!({ "id": "u-lo", "state": "CO", "no": "TEST-1", "exp": "2099-01-01" }));
    w.act("u-lo");
    let new = |o: Value| draft(json!({ "product": "Texas starter", "amount": o["amount"], "state": o["state"] }));
    assert!(w.no("submitApp", new(json!({ "amount": "300000", "state": "TX" })))["error"].as_str().unwrap().contains("no current license"));
    w.act("u-admin");
    w.x("uLic", json!({ "id": "u-lo", "state": "TX", "no": "TEST-2", "exp": "2099-01-01" }));
    w.act("u-lo");
    assert!(w.no("submitApp", new(json!({ "amount": "360000", "state": "TX" })))["error"].as_str().unwrap().contains("350,000"));
    assert!(w.no("submitApp", new(json!({ "amount": "300000", "state": "CO" })))["error"].as_str().unwrap().contains("isn’t offered"));
    let id = gone(&w.x("submitApp", new(json!({ "amount": "300000", "state": "TX" }))));
    let l = w.loan(&id);
    assert!(id.starts_with("ZZ"));
    assert_eq!((l["taxYr"].as_i64(), l["x"]["calc"]["costs"].as_i64()), (Some(800_000), Some(720_000 + 50_000)));
    assert!(l["x"]["missing"].as_array().unwrap().contains(&json!("Gift letter")));
}

#[test]
fn late_fees_post_once_per_missed_payment() {
    let mut w = W::sample();
    w.act("u-serv");
    let fees = |s: &Value| s["accts"].as_array().unwrap().iter().map(|a| a["x"]["bal"]["feer"].as_i64().unwrap()).sum::<i64>();
    let before = fees(&w.snap());
    let a = fees(&w.x("lateRun", json!({}))["snapshot"]);
    let b = fees(&w.x("lateRun", json!({}))["snapshot"]);
    assert!(a > before && a == b);
    assert!(w.snap()["accts"].as_array().unwrap().iter().all(|a| a["x"]["problems"].as_array().unwrap().is_empty()));
}
