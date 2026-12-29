//! Servicing: payments, corrections, escrow, default servicing, borrower requests and payoff.
use crate::cmd::Cmd;
use crate::cx::*;
use crate::error::{refuse, AppError, Res};
use mortgage_domain::access::Role;
use mortgage_domain::ledger::{cr, dr, Mode};
use mortgage_domain::model::*;
use mortgage_domain::money::{usd, Cents};
use mortgage_domain::servicing as sv;
use mortgage_domain::{calendar::fmt, NaiveDate};

fn gl_name(g: Gl) -> &'static str {
    match g {
        Gl::Cash => "Clearing cash",
        Gl::Prin => "Principal receivable",
        Gl::Int => "Interest income",
        Gl::Esc => "Escrow liability",
        Gl::Sus => "Suspense",
        Gl::Fee => "Late fee income",
        Gl::Feer => "Fees receivable",
        Gl::Xfer => "Transfer clearing",
    }
}
fn open_acct<'b>(cx: &'b mut Cx, id: &str) -> Res<&'b mut Account> {
    let a = cx.acct(id)?;
    if a.paid.is_some() {
        return refuse("This loan is paid off.");
    }
    Ok(a)
}
fn lm<'b>(cx: &'b mut Cx, id: &str) -> Res<&'b mut LossMit> {
    cx.d.lossmit.iter_mut().find(|x| x.id == id).ok_or(AppError::NotFound)
}
fn lm_event(cx: &mut Cx, id: &str, t: String) -> Res<()> {
    let e = cx.ev(t.clone());
    let x = lm(cx, id)?;
    x.events.push(e);
    let a = x.acct.clone();
    cx.audit_ref(format!("Loss mitigation: {t}"), id, "", &a);
    Ok(())
}
fn req<'b>(cx: &'b mut Cx, id: &str) -> Res<&'b mut Request> {
    let c = cx.d.complaints.iter_mut().find(|x| x.id == id).ok_or(AppError::NotFound)?;
    if c.status == ReqState::Closed {
        return refuse("This request is closed.");
    }
    Ok(c)
}
fn req_event(cx: &mut Cx, id: &str, t: String) -> Res<()> {
    let e = cx.ev(t.clone());
    let c = cx.d.complaints.iter_mut().find(|x| x.id == id).ok_or(AppError::NotFound)?;
    c.events.push(e);
    let a = c.acct.clone();
    cx.audit_ref(format!("Request: {t}"), id, "", &a);
    Ok(())
}
fn good_through(cx: &Cx, s: &str) -> Res<NaiveDate> {
    let d = date(s)?;
    if d < cx.today {
        return refuse("Choose today or a later date.");
    }
    Ok(d)
}

pub fn run(cx: &mut Cx, cmd: Cmd) -> Res<()> {
    use Cmd::*;
    let today = cx.today;
    match cmd {
        Pay { acct, amt, mode, src, eff, key } => {
            let (v, eff) = (pos(&amt)?, date(&eff)?);
            if eff > today {
                return refuse("The effective date can’t be in the future.");
            }
            let key = text(&key, "a key")?.to_string();
            let mut n = cx.entry("PMT", "Payment", src.clone(), key.clone());
            n.eff = eff;
            let a = open_acct(cx, &acct)?;
            // The same request sent twice posts once and is not an error for the person.
            if a.ledger.iter().any(|e| e.key == key) {
                cx.audit("Duplicate payment ignored", &acct, key);
                cx.say("Same key, so nothing was posted twice.");
                return Ok(());
            }
            if mode == Mode::Principal && v > a.principal() {
                return refuse("That is more than the principal. Use a payoff instead.");
            }
            let id = a.pay(v, mode, today, n)?.id.clone();
            let name = a.name.clone();
            cx.audit_ref("Payment posted", &acct, format!("{}, {src}", usd(v)), &id);
            cx.say(format!("Posted {} to {name}.", usd(v)));
        }
        Rev { id, e, reason, c } => {
            let r = why(&reason)?.to_string();
            let n = cx.entry(if c.as_deref() == Some("NSF") { "NSF" } else { "REV" }, format!("Reversal of {e}: {r}"), "Correction", "");
            let a = open_acct(cx, &id)?;
            if !a.ledger.iter().any(|x| x.id == e && x.code.starts_with("PMT")) {
                return Err(AppError::NotFound);
            }
            let nid = a.reverse(&e, n)?.id.clone();
            cx.tour.push("pay");
            cx.audit_ref("Payment reversed", &id, r, &nid);
            cx.say("Reversal posted. The original entry is unchanged.");
        }
        Adj { id, from, to, amt, why: w } => {
            let v = pos(&amt)?;
            let w = why(&w)?.to_string();
            if from == to {
                return refuse("Choose two different accounts.");
            }
            if !matches!(from, Gl::Sus | Gl::Esc) || !matches!(to, Gl::Prin | Gl::Esc | Gl::Sus | Gl::Feer) {
                return refuse("That move isn’t allowed.");
            }
            let n = cx.entry("ADJ", format!("Adjustment: {w}"), "Manual", uid("adj-"));
            let a = open_acct(cx, &id)?;
            if v > a.bal(from) {
                return refuse(format!("Only {} is available there.", usd(a.bal(from))));
            }
            if to == Gl::Prin && v > a.principal() {
                return refuse("That is more than the principal.");
            }
            if to == Gl::Feer && v > a.bal(Gl::Feer) {
                return refuse("That is more than the fees due.");
            }
            a.post(n, vec![dr(from, v), cr(to, v)], 0)?;
            cx.audit("Ledger adjustment", &id, format!("{} to {}, {}: {w}", gl_name(from), gl_name(to), usd(v)));
            cx.say("Adjustment posted.");
        }
        LateRun {} => {
            let pol = cx.pol.clone();
            let (grace, pct) = (pol.get().param("late.grace"), pol.get().param("late.pct"));
            let ids: Vec<String> = cx.d.accts.iter().filter(|a| a.paid.is_none() && a.bk.is_none()).map(|a| a.id.clone()).collect();
            let (mut n, mut sum) = (0, 0);
            for id in ids {
                let a = cx.acct(&id)?;
                // One fee for each missed installment, never a fee on a fee. The key makes a second run harmless.
                let due: Vec<NaiveDate> = (0..a.missed(today))
                    .map(|i| mortgage_domain::calendar::add_months(a.next, i as i32))
                    .filter(|d| mortgage_domain::calendar::diff(*d, today) > grace)
                    .collect();
                let fee = mortgage_domain::money::frac(a.pi, pct, 100);
                for d in due {
                    let key = format!("late-{id}-{d}");
                    if fee == 0 || cx.acct(&id)?.ledger.iter().any(|e| e.key == key) {
                        continue;
                    }
                    let e = cx.entry("FEE", format!("Late fee for {}", fmt(d)), "Rule: late fee", key);
                    cx.acct(&id)?.post(e, vec![dr(Gl::Feer, fee), cr(Gl::Fee, fee)], 0)?;
                    cx.audit("Late fee posted", &id, format!("{} for {d}", usd(fee)));
                    n += 1;
                    sum += fee;
                }
            }
            cx.say(if n == 0 { "No late fees are due.".into() } else { format!("Posted {n} late fees, {} in all.", usd(sum)) });
        }
        ANote { id, x } => {
            let m = cx.msg(text(&x, "a note")?);
            let t = m.x.clone();
            cx.acct(&id)?.notes.push(m);
            cx.audit("Contact note", &id, t);
        }
        Early { id, k } => {
            let live = k == "live";
            let m = cx.msg(if live { "Live contact attempt" } else { "Early intervention notice sent" });
            let a = open_acct(cx, &id)?;
            if a.bk.is_some() {
                return refuse("Outreach is stopped by the bankruptcy hold.");
            }
            if live {
                a.early.live = Some(today)
            } else {
                a.early.write = Some(today)
            }
            a.notes.push(m);
            cx.audit(if live { "Live contact logged" } else { "Written notice sent" }, &id, "");
        }
        Settle { amt } => {
            let v = cents(&amt)?;
            cx.settle = Some(v);
            cx.audit("Settlement compared", "Bank", usd(v));
        }
        Disb { id, i, reason } => {
            let r = why(&reason)?.to_string();
            let b = open_acct(cx, &id)?.bills.get(i).cloned().ok_or(AppError::NotFound)?;
            let n = cx.entry("DISB", format!("{} paid", b.name), format!("Escrow: {r}"), uid("disb-"));
            cx.acct(&id)?.post(n, vec![dr(Gl::Esc, b.amt), cr(Gl::Cash, b.amt)], 0)?;
            cx.audit("Escrow disbursed", &id, format!("{} {}", b.name, usd(b.amt)));
            cx.say("Posted.");
        }
        EscNew { id, reason } => {
            why(&reason)?;
            let pol = cx.pol.clone();
            let a = open_acct(cx, &id)?;
            let n = sv::new_escrow(&sv::escrow_plan(a, &pol.get()));
            let o = std::mem::replace(&mut a.esc_mo, n);
            let m = a.monthly();
            cx.audit("Escrow payment changed", &id, format!("{} to {}", usd(o), usd(n)));
            cx.say(format!("New payment: {}.", usd(m)));
        }
        LmNew { id } => {
            open_acct(cx, &id)?;
            if cx
                .d
                .lossmit
                .iter()
                .any(|x| x.acct == id && matches!(x.status, LmStatus::Incomplete | LmStatus::Complete | LmStatus::Offered))
            {
                return refuse("An application is already open.");
            }
            let x = LossMit {
                id: uid("LM"),
                acct: id.clone(),
                at: Some(today),
                need: need_docs(),
                events: vec![cx.ev("Application started")],
                ..Default::default()
            };
            cx.audit_ref("Loss mitigation started", &x.id, "", &id);
            cx.to(format!("lm-{}", x.id));
            cx.d.lossmit.insert(0, x);
        }
        LmDoc { id, i } => {
            let x = lm(cx, &id)?;
            let n = x.need.get_mut(i).ok_or(AppError::NotFound)?;
            n.rec = Some(today);
            let n = n.n.clone();
            let all = x.need.iter().all(|n| n.rec.is_some()) && x.status == LmStatus::Incomplete;
            if all {
                x.status = LmStatus::Complete;
            }
            lm_event(cx, &id, format!("{n} received"))?;
            if all {
                lm_event(cx, &id, "Application complete".into())?;
                cx.say("Application complete. You can evaluate options.");
            }
        }
        LmLet { id } => {
            lm_event(cx, &id, "Missing documents letter sent".into())?;
            cx.say("Letter recorded.");
        }
        LmOffer { id, n, reason } => {
            let r = why(&reason)?.to_string();
            let x = lm(cx, &id)?;
            if x.status != LmStatus::Complete {
                return refuse("Offers open when the application is complete.");
            }
            let aid = x.acct.clone();
            if !sv::lm_options(cx.acct(&aid)?, today).iter().any(|o| o.0 == n) {
                return Err(AppError::NotFound);
            }
            let x = lm(cx, &id)?;
            x.option = Some(n.clone());
            x.status = LmStatus::Offered;
            lm_event(cx, &id, format!("Offered {}: {r}", n.to_lowercase()))?;
        }
        LmEnd { id, s, reason } => {
            let x = lm(cx, &id)?;
            let label = match (x.status, s) {
                (LmStatus::Complete, LmStatus::Denied) => {
                    why(&reason)?;
                    "Denied"
                }
                (LmStatus::Offered, LmStatus::Accepted) => "Accepted",
                (LmStatus::Offered, LmStatus::Declined) => "Declined",
                _ => return refuse("That step isn’t open."),
            };
            x.status = s;
            lm_event(cx, &id, if reason.trim().is_empty() { label.into() } else { format!("{label}: {}", reason.trim()) })?;
        }
        Poc { id } => {
            bk(cx, &id)?.poc = "Filed".into();
            cx.audit("Proof of claim filed", &id, "");
        }
        Trust { id, amt, voucher } => {
            let v = pos(&amt)?;
            let w = text(&voucher, "the voucher")?.to_string();
            bk(cx, &id)?;
            let n = cx.entry("PMT-TRUST", format!("Trustee payment {w}"), "Trustee", format!("{id}-tr-{w}"));
            open_acct(cx, &id)?.post(n, vec![dr(Gl::Cash, v), cr(Gl::Sus, v)], 0)?;
            bk(cx, &id)?.recv += v;
            cx.audit("Trustee payment posted", &id, usd(v));
            cx.say("Posted to suspense.");
        }
        BkEnd { id, reason } => {
            let r = why(&reason)?;
            bk(cx, &id)?;
            cx.acct(&id)?.bk = None;
            cx.audit("Bankruptcy hold released", &id, r);
            cx.say("Hold released.");
        }
        Mil { id } => {
            let e = cx.ev("Military status checked, simulated");
            let f = open_acct(cx, &id)?.fc.get_or_insert_with(|| Foreclosure { stage: "Referral review".into(), ..Default::default() });
            f.mil = Some(today);
            f.events.push(e);
            cx.audit("Military status checked", &id, "Simulated");
        }
        FcGo { id, s, reason } => {
            let r = why(&reason)?.to_string();
            let e = cx.ev(format!("{s}: {r}"));
            let pol = cx.pol.clone();
            let a = cx.d.accts.iter().find(|a| a.id == id).ok_or(AppError::NotFound)?;
            let now = a.fc.as_ref().map(|f| f.stage.as_str()).unwrap_or_default();
            match (now, s.as_str()) {
                ("Referred to attorney", "Sale held") | ("Sale held", "REO") => {}
                ("Referred to attorney" | "Sale held" | "REO", _) => return refuse("That step isn’t open."),
                (_, "Referred to attorney") => {
                    if let Some(g) = sv::foreclosure_gate(a, &cx.d.lossmit, &pol.get()).iter().find(|g| !g.0) {
                        return refuse(format!("Not met: {}.", g.1.to_lowercase()));
                    }
                }
                _ => return refuse("That step isn’t open."),
            }
            if a.bk.is_some() {
                return refuse("A bankruptcy hold stops this.");
            }
            let f = cx.acct(&id)?.fc.get_or_insert_with(Default::default);
            f.stage = s.clone();
            f.events.push(e);
            cx.audit(format!("Foreclosure: {s}"), &id, r);
        }
        Cr { acct, at, text: t } => {
            let at = date(&at)?;
            if at > today {
                return refuse("The received date can’t be in the future.");
            }
            cx.acct(&acct)?;
            let c = Request { id: uid("CR"), acct: acct.clone(), text: text(&t, "what they said")?.into(), at, ..Default::default() };
            cx.audit_ref("Request received", &c.id, "", &acct);
            cx.to(format!("request-{}", c.id));
            cx.d.complaints.insert(0, c);
        }
        CrCls { id, cls, why: w } => {
            let w = why(&w)?.to_string();
            let c = req(cx, &id)?;
            c.cls = Some(cls);
            c.status = ReqState::Open;
            req_event(cx, &id, format!("Classified as {}: {w}", cls.label().to_lowercase()))?;
        }
        CrAck { id } => {
            let c = req(cx, &id)?;
            if c.cls.is_none() {
                return refuse("Classify it first.");
            }
            c.ack = Some(today);
            req_event(cx, &id, "Acknowledgment sent".into())?;
        }
        CrResp { id, reason } => {
            let r = why(&reason)?.to_string();
            let c = req(cx, &id)?;
            if c.cls.is_none() {
                return refuse("Classify it first.");
            }
            c.resp = Some(today);
            c.status = ReqState::Closed;
            req_event(cx, &id, format!("Response sent: {r}"))?;
            cx.say("Closed.");
        }
        CrExt { id, reason } => {
            let r = why(&reason)?.to_string();
            let pol = cx.pol.clone();
            let c = req(cx, &id)?;
            if c.ack.is_none() || c.ext {
                return refuse("The date can be extended once, after the acknowledgment.");
            }
            if sv::request_due(c, &pol.get()).1 < today {
                return refuse("The response date has already passed, so it can’t be extended.");
            }
            c.ext = true;
            req_event(cx, &id, format!("Extended: {r}"))?;
        }
        QuoteS { id, good } => {
            let g = good_through(cx, &good)?;
            open_acct(cx, &id)?;
            cx.audit("Payoff quote sent", &id, format!("Good through {g}"));
            cx.say("Quote recorded.");
        }
        PayGo { id, good, reason } => {
            let r = why(&reason)?.to_string();
            let g = good_through(cx, &good)?;
            let x = sv::payoff(open_acct(cx, &id)?, g);
            let n = cx.entry("PAYOFF", "Paid in full", r, format!("{id}-payoff"));
            let m = cx.entry("ESC-REF", "Escrow refunded", "Payoff", format!("{id}-escref"));
            let a = cx.acct(&id)?;
            a.post(n, sv::payoff_lines(&x), 0)?;
            let e: Cents = a.bal(Gl::Esc);
            if e > 0 {
                a.post(m, vec![dr(Gl::Esc, e), cr(Gl::Cash, e)], 0)?;
            }
            a.paid = Some(today);
            let name = a.name.clone();
            cx.manual_task("Record the lien release", "payoffs".into(), &id, name, Role::Servicing, 30);
            cx.audit("Loan paid in full", &id, usd(x.total));
            cx.say("Paid in full. A lien release task is open.");
        }
        Rel { id } => {
            let now = cx.now.clone();
            let a = cx.acct(&id)?;
            if a.paid.is_none() {
                return refuse("This loan isn’t paid off.");
            }
            a.release = Some(today);
            for t in cx.d.tasks.iter_mut().filter(|t| t.reference == id && t.title.contains("lien release")) {
                t.done = Some(now.clone());
            }
            cx.audit("Lien release recorded", &id, format!("Simulated, {}", fmt(today)));
        }
        _ => return Err(AppError::NotFound),
    }
    Ok(())
}
pub fn need_docs() -> Vec<LmDoc> {
    ["Hardship statement", "Income documents", "Bank statement", "Tax authorization"].map(|n| LmDoc { n: n.into(), rec: None }).to_vec()
}
fn bk<'b>(cx: &'b mut Cx, id: &str) -> Res<&'b mut Bankruptcy> {
    cx.acct(id)?.bk.as_mut().ok_or(AppError::NotFound)
}
