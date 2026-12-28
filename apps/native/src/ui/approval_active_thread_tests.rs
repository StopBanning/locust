use super::*;
use locust_core::approval::{Answer, Channel};
use rune::{Env, Runtime};
use serde_json::{Value, json};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::{Duration, Instant};

pub(super) fn pane(mission: &str, name: &str) -> LedgerPane {
    LedgerPane {
        header: Teammate {
            id: format!("tm_{name}"), name: name.into(), role: "Writer".into(), runtime: Some("claude".into()),
            model: None, account: None, busy: false, runs_in: "local".into(), folder: Some("/work/app".into()),
        },
        conversation: Conversation { conversation_id: Some(mission.into()), ..Default::default() },
        items: vec![ledger::Item::User(format!("{name}'s request"))],
        dir: std::env::temp_dir(),
        worker: None,
        snapshot: ledger::Snapshot { tip: mission.into(), ..Default::default() },
        cold_tip: None,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    }
}

pub(super) fn settle(rt: &mut Runtime<State>) {
    for _ in 0..14 {
        rt.frame(0.05);
    }
}

fn ask(ch: Arc<Channel>, mission: String, stop: Arc<AtomicBool>) -> std::thread::JoinHandle<Result<Value, String>> {
    std::thread::spawn(move || ch.ask_claude(
        &mission, &mission, "permission", "mcp__claude_ai_Gmail__send_message", &json!({}), "/work/app",
        &|| stop.load(Ordering::SeqCst),
    ))
}

fn wait_for_card(ch: &Channel, mission: &str) -> approval::Request {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(card) = ch.waiting_for_mission(mission).pop() { return card }
        assert!(Instant::now() < until, "card for {mission} never arrived");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is missing"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn drawn(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

// These rendered tests share the already allowed native test fixture, only while they hold the engine's test lock.
fn real_approval_test_channel() -> Arc<Channel> {
    native::approvals_channel()
}

struct Stop(Arc<AtomicBool>);
impl Drop for Stop {
    fn drop(&mut self) { self.0.store(true, Ordering::SeqCst); }
}

// case: carries the person’s reason for a denial, when they gave one (0.374)
#[test]
fn approval_routes_a_denial_to_the_active_thread_and_only_its_request() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let ch = real_approval_test_channel();
    let stop = Stop(Arc::new(AtomicBool::new(false)));
    let suffix = locust_core::invariants::unique_nanos();
    let first = format!("approval_wren_{suffix}");
    let second = format!("approval_fern_{suffix}");
    let wren = ask(ch.clone(), first.clone(), stop.0.clone());
    let fern = ask(ch.clone(), second.clone(), stop.0.clone());
    let wren_card = wait_for_card(&ch, &first);
    let fern_card = wait_for_card(&ch, &second);
    let wren_key = format!("approval-{}", wren_card.approval_id);
    let fern_key = format!("approval-{}", fern_card.approval_id);
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.ledger = Some(pane(&first, "Wren"));
    sync_approvals(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1440., 1500.), Env::new(true, 1.));
    settle(&mut rt);
    assert!(drawn(&rt, &wren_key) && !drawn(&rt, &fern_key), "only Wren's request is visible on Wren's thread");

    press(&mut rt, "deny");
    press(&mut rt, "approval-reason");
    rt.paste("wrong thread");
    settle(&mut rt);
    rt.update(|s, _| s.ledger = Some(pane(&second, "Fern")));
    settle(&mut rt);
    assert!(!drawn(&rt, &wren_key), "Wren's card must not appear on Fern before the next poll");
    assert!(!drawn(&rt, "approval-reason"), "Wren's denial draft must not appear on Fern");
    rt.update(|s, _| decide_pending(s, approval::Decision::Deny));
    assert_eq!(ch.waiting_for_mission(&first).len(), 1, "a late click must not deny the other thread's card");

    rt.update(|s, _| { sync_approvals(s); });
    settle(&mut rt);
    assert!(!drawn(&rt, &wren_key) && drawn(&rt, &fern_key), "the real poll selects Fern's card");
    press(&mut rt, "deny");
    press(&mut rt, "approval-reason");
    rt.paste("draft it instead of sending");
    settle(&mut rt);
    let [x, y, w, h] = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("Deny and say why"))
        .expect("confirmation when a reason is entered").rect;
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.pointer_up(x + w / 2., y + h / 2.);
    settle(&mut rt);
    let until = Instant::now() + Duration::from_secs(5);
    while !fern.is_finished() && Instant::now() < until { std::thread::sleep(Duration::from_millis(5)); }
    assert!(fern.is_finished(), "Deny and say why must answer Fern's original request");
    assert_eq!(fern.join().unwrap().unwrap(), json!({
        "behavior": "deny", "message": "Denied in Locust. The person declined this, and said: draft it instead of sending"
    }));
    rt.update(|s, _| { sync_approvals(s); });
    settle(&mut rt);
    assert!(!drawn(&rt, &fern_key));
    assert!(ch.waiting_for_mission(&second).is_empty());
    assert_eq!(ch.waiting_for_mission(&first).len(), 1);
    let recorded = ch.take_recorded_for(&second);
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].approval_id, fern_card.approval_id);
    assert_eq!(recorded[0].answer, "denied");
    assert_eq!(recorded[0].words.as_deref(), Some("draft it instead of sending"));
    assert!(ch.take_recorded_for(&first).is_empty(), "Fern's denial must never be recorded for Wren");

    ch.decide(Answer::Decision { approval_id: wren_card.approval_id, decision: approval::Decision::Deny, reason: None }).unwrap();
    wren.join().unwrap().unwrap();
    ch.take_recorded_for(&first);
}

// case: sends answers keyed by question id, not a decision
#[test]
fn approval_a_question_sends_its_answers_only_from_its_own_thread() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let ch = native::approvals_channel();
    let stop = Stop(Arc::new(AtomicBool::new(false)));
    let mission = format!("approval_question_{}", locust_core::invariants::unique_nanos());
    let handle = {
        let (ch, mission, stop) = (ch.clone(), mission.clone(), stop.0.clone());
        std::thread::spawn(move || ch.ask_codex(&mission, &mission, "item/tool/requestUserInput", &json!({
            "questions": [{ "id": "database", "question": "Which database?", "options": [
                {"label": "SQLite", "description": "Use a file."}, {"label": "Postgres", "description": "Use a server."}
            ] }, { "id": "notes", "question": "Anything to keep?", "options": [] }]
        }), json!(4), &|| stop.load(Ordering::SeqCst)))
    };
    let card = wait_for_card(&ch, &mission);
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.ledger = Some(pane(&mission, "Wren"));
    sync_approvals(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1440., 1500.), Env::new(true, 1.));
    rt.on_key = Some(crate::on_key);
    settle(&mut rt);
    assert!(drawn(&rt, "questions") && !drawn(&rt, "approve-once"));
    rt.update(|s, _| s.ledger = Some(pane("another_question_thread", "Fern")));
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Text("1".into()), mods: Default::default() });
    settle(&mut rt);
    assert!(rt.state.approval_forms.get(&card.approval_id).is_none_or(|form| form.answers.chosen.is_empty()), "a number key on Fern must not choose an answer for Wren");

    rt.update(|s, _| { sync_approvals(s); });
    rt.update(|s, _| { s.ledger = Some(pane(&mission, "Wren")); sync_approvals(s); });
    settle(&mut rt);
    press(&mut rt, "question-database-option-0");
    press(&mut rt, "question-notes-free");
    rt.paste("Keep the existing migration names.");
    settle(&mut rt);
    press(&mut rt, "send-answers");
    let until = Instant::now() + Duration::from_secs(5);
    while !handle.is_finished() && Instant::now() < until { std::thread::sleep(Duration::from_millis(5)); }
    assert!(handle.is_finished(), "Send answer must reach the question");
    assert_eq!(handle.join().unwrap().unwrap(), json!({"answers": {"database": {"answers": ["SQLite"]}, "notes": {"answers": ["Keep the existing migration names."]}}}));
    let record = ch.take_recorded_for(&mission);
    assert_eq!(record.len(), 1);
    assert_eq!(record[0].approval_id, card.approval_id);
    assert_eq!(record[0].answer, "answered");
}

/// A fake request that can record an answer but cannot run the command. Use the existing engine test lock and temp store.
fn a_command_button(key: &str, answer: &str, saved: Option<crate::approval_rules::RuleEffect>) {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let ch = real_approval_test_channel();
    let stop = Stop(Arc::new(AtomicBool::new(false)));
    let mission = format!("approval_command_{}", locust_core::invariants::unique_nanos());
    ch.register_teammate(&mission, "tm_codec");
    let handle = {
        let (ch, mission, stop) = (ch.clone(), mission.clone(), stop.0.clone());
        std::thread::spawn(move || ch.ask_codex(
            &mission, &mission, "item/commandExecution/requestApproval",
            &json!({ "command": "touch hello.txt", "cwd": "/work/app" }), json!(5),
            &|| stop.load(Ordering::SeqCst),
        ))
    };
    let card = wait_for_card(&ch, &mission);
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.ledger = Some(pane(&mission, "Codec"));
    sync_approvals(&mut s);
    let mut rt =
        Runtime::new(s, |s, _| approval_card(s, &Palette::new(true)), (1200., 1200.), Env::new(true, 1.));
    settle(&mut rt);
    if key == "approve-once" || key == "approve-always" {
        // A double click meant for the old card must not approve the new one (ApprovalCard.tsx:286–298).
        rt.update(|s, _| s.approval_forms.get_mut(&card.approval_id).unwrap().shown = Instant::now() + Duration::from_secs(60));
        press(&mut rt, key);
        assert_eq!(ch.waiting_for_mission(&mission).len(), 1, "nothing approved a fresh card");
    }
    if key == "dont-ask-again" {
        rt.update(|s, _| s.approval_forms.get_mut(&card.approval_id).unwrap().shown = Instant::now() + Duration::from_secs(60));
        press(&mut rt, key);
        assert_eq!(ch.waiting_for_mission(&mission).len(), 1, "nothing answered a fresh card");
        let store = native::store().expect("the engine test uses its own store");
        assert!(crate::approval_rule_store::list(&store).unwrap().is_empty(), "nothing granted a fresh card");
    }
    rt.update(|s, _| s.approval_forms.get_mut(&card.approval_id).unwrap().shown = Instant::now() - Duration::from_secs(2));
    if key == "approval-save-deny" {
        press(&mut rt, "deny");
        assert_eq!(ch.waiting_for_mission(&mission).len(), 1, "opening the reason does not deny");
    }
    press(&mut rt, key);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !handle.is_finished() && Instant::now() < deadline {
        rt.update(|s, _| { sync_approvals(s); });
        std::thread::yield_now();
    }
    assert!(ch.waiting_for_mission(&mission).is_empty(), "the clicked action answered the request");
    assert_eq!(handle.join().unwrap().unwrap(), json!({ "decision": answer }));
    let records = ch.take_recorded_for(&mission);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].approval_id, card.approval_id);
    assert_eq!(records[0].answer, match key {
        "approve-always" => "allowed-always",
        "approval-save-deny" => "denied",
        _ => "allowed",
    });
    let store = native::store().expect("the engine test uses its own store");
    let rules = crate::approval_rule_store::list(&store).unwrap();
    if let Some(effect) = saved {
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].effect, effect);
        assert_eq!(rules[0].pattern, "touch hello.txt");
        assert_eq!(rules[0].folder.as_deref(), Some("/work/app"));
        assert_eq!(rules[0].teammate_id.as_deref(), Some("tm_codec"));
    } else {
        assert!(rules.is_empty(), "no rule was asked for");
    }
}

// ApprovalCard.tsx:292–298,528–535. The referee has no focused renderer test for this ordinary press.
#[test]
fn approving_once_waits_for_the_guard_and_does_not_save_a_rule() {
    a_command_button("approve-once", "accept", None);
}

// ApprovalCard.tsx:544–547: the session choice. Codex's grant is recorded in Locust and
// leaves the runtime asking on its wire. The receipt distinguishes it from Approve once.
#[test]
fn approving_this_session_sends_the_sessions_decision_and_does_not_save_a_rule() {
    a_command_button("approve-always", "accept", None);
}

// ApprovalCard.tsx:260–273,549–552; the chosen approval applies to this request and later matching ones.
#[test]
fn the_saved_allow_press_keeps_only_the_exact_scoped_rule() {
    a_command_button("dont-ask-again", "accept", Some(crate::approval_rules::RuleEffect::Allow));
}

// Retained native press while the protected app state prevents porting Electron's two-step checkbox.
#[test]
fn the_saved_deny_press_keeps_a_refusal_not_a_grant() {
    a_command_button("approval-save-deny", "decline", Some(crate::approval_rules::RuleEffect::Deny));
}

// case: maps every waiting card and decides only the card pressed (Thread.tsx:1918–1935, App.tsx:4082–4097)
#[test]
fn job181_each_pending_card_on_the_same_thread_answers_independently() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let ch = real_approval_test_channel();
    let stop = Stop(Arc::new(AtomicBool::new(false)));
    let mission = format!("approval_parallel_{}", locust_core::invariants::unique_nanos());
    let command = |wire: i64, detail: &'static str| {
        let (ch, mission, stop) = (ch.clone(), mission.clone(), stop.0.clone());
        std::thread::spawn(move || ch.ask_codex(
            &mission, &mission, "item/commandExecution/requestApproval",
            &json!({ "command": detail, "cwd": "/work/app" }), json!(wire),
            &|| stop.load(Ordering::SeqCst),
        ))
    };
    let first = command(1, "echo first");
    let first_card = wait_for_card(&ch, &mission);
    let first_key = format!("approval-{}", first_card.approval_id);
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.browser.initialized = true;
    s.ledger = Some(pane(&mission, "Codec"));
    sync_approvals(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1440., 1500.), Env::new(true, 1.));
    settle(&mut rt);
    press(&mut rt, "deny");
    press(&mut rt, "approval-reason");
    rt.paste("keep the first reason");
    settle(&mut rt);

    let second = command(2, "echo second");
    let deadline = Instant::now() + Duration::from_secs(5);
    let second_key = loop {
        if let Some(card) = ch.waiting_for_mission(&mission).into_iter().find(|c| c.approval_id != first_card.approval_id) {
            break format!("approval-{}", card.approval_id);
        }
        assert!(Instant::now() < deadline, "the second request did not reach the engine");
        std::thread::yield_now();
    };
    rt.update(|s, _| assert!(sync_approvals(s), "a second same-turn request changes the mounted view"));
    settle(&mut rt);

    fn press_in(rt: &mut Runtime<State>, card: &str, key: &str) {
        let all = rt.elements();
        let within = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(card)).expect(card).rect;
        let [x, y, w, h] = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)
            && e.rect[1] >= within[1] && e.rect[1] + e.rect[3] <= within[1] + within[3]).expect(key).rect;
        rt.pointer_down(x + w / 2., y + h / 2.);
        rt.pointer_up(x + w / 2., y + h / 2.);
        settle(rt);
    }

    assert!(drawn(&rt, &first_key) && drawn(&rt, &second_key), "both requests must remain visible");
    press_in(&mut rt, &second_key, "deny");
    press_in(&mut rt, &second_key, "approval-reason");
    rt.paste("only the second reason");
    settle(&mut rt);
    press_in(&mut rt, &second_key, "approval-confirm-denial");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !second.is_finished() && Instant::now() < deadline {
        rt.update(|s, _| { sync_approvals(s); });
        settle(&mut rt);
        std::thread::yield_now();
    }
    assert!(second.is_finished() && !first.is_finished(), "the second press must not decide the first request");
    assert_eq!(second.join().unwrap().unwrap(), json!({ "decision": "decline" }));
    rt.update(|s, _| { sync_approvals(s); });
    settle(&mut rt);
    assert!(drawn(&rt, &first_key) && !drawn(&rt, &second_key));
    let records = ch.take_recorded_for(&mission);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].words.as_deref(), Some("only the second reason"));
    press_in(&mut rt, &first_key, "approval-confirm-denial");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !first.is_finished() && Instant::now() < deadline {
        rt.update(|s, _| { sync_approvals(s); });
        settle(&mut rt);
        std::thread::yield_now();
    }
    assert!(first.is_finished());
    assert_eq!(first.join().unwrap().unwrap(), json!({ "decision": "decline" }));
    assert_eq!(ch.take_recorded_for(&mission)[0].words.as_deref(), Some("keep the first reason"));
}

// case: an in-flight or refused answer affects only that card (Thread.tsx:1932–1934, App.tsx:4082–4100)
#[test]
fn job181_a_pending_reply_disables_its_own_card_then_a_refusal_reopens_it() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let ch = real_approval_test_channel();
    let stop = Stop(Arc::new(AtomicBool::new(false)));
    let mission = format!("approval_busy_{}", locust_core::invariants::unique_nanos());
    let _first = ask(ch.clone(), mission.clone(), stop.0.clone());
    let first = wait_for_card(&ch, &mission);
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.browser.initialized = true;
    s.ledger = Some(pane(&mission, "Codec"));
    sync_approvals(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1440., 1500.), Env::new(true, 1.));
    settle(&mut rt);

    let (entered, start) = std::sync::mpsc::channel();
    let (release, gated) = std::sync::mpsc::channel::<()>();
    let gated = std::sync::Mutex::new(gated);
    let first_id = first.approval_id.clone();
    rt.update(|s, _| {
        s.before_approval_reply = Some(Arc::new(move |id| {
            assert_eq!(id, first_id);
            entered.send(id.to_owned()).unwrap();
            gated.lock().unwrap().recv_timeout(Duration::from_secs(5)).unwrap();
            Err("The approval bridge refused the answer".into())
        }));
    });
    press(&mut rt, "deny");
    press(&mut rt, "approval-confirm-denial");
    assert_eq!(start.recv_timeout(Duration::from_secs(5)).unwrap(), first.approval_id);

    let _second = ask(ch.clone(), mission.clone(), stop.0.clone());
    let deadline = Instant::now() + Duration::from_secs(5);
    while ch.waiting_for_mission(&mission).len() != 2 {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    rt.update(|s, _| { sync_approvals(s); });
    settle(&mut rt);
    let disabled = |rt: &Runtime<State>, key: &str| {
        rt.accessibility_tree().nodes.into_iter()
            .find(|(_, node)| node.author_id() == Some(key)).expect(key).1.is_disabled()
    };
    assert!(disabled(&rt, "approval-confirm-denial"), "the pressed card waits for its own reply");
    assert!(!disabled(&rt, "deny"), "the other card is independently answerable");

    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while rt.state.approval_replies.contains_key(&first.approval_id) {
        assert!(Instant::now() < deadline);
        rt.update(|s, _| { sync_approvals(s); });
        std::thread::yield_now();
    }
    settle(&mut rt);
    assert_eq!(ch.waiting_for_mission(&mission).len(), 2);
    assert!(!disabled(&rt, "approval-confirm-denial"), "delivery failure leaves the pressed request on screen and retryable");
}

// ApprovalCard.tsx:61–95: a real runtime question takes idle focus; the numbers
// advance, and Enter on the focused Send answers that same waiting request.
#[test]
fn question_numbers_move_to_the_next_question_and_enter_reaches_the_runtime() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let ch = native::approvals_channel();
    let stop = Stop(Arc::new(AtomicBool::new(false)));
    let mission = format!("approval_keyboard_{}", locust_core::invariants::unique_nanos());
    let mut s = State::default();
    s.browser.initialized = true;
    s.engine = Some(Kind::Native);
    s.ledger = Some(pane(&mission, "Wren"));
    let mut rt = Runtime::new(s, crate::view, (1440., 1500.), Env::new(true, 1.));
    rt.on_key = Some(crate::on_key);
    settle(&mut rt);
    press(&mut rt, "composer");
    let focused = |rt: &Runtime<State>, key: &str| rt.elements().iter()
        .any(|e| !e.exiting && e.focused && e.key.as_deref() == Some(key));
    assert!(focused(&rt, "composer"));

    let handle = {
        let (ch, mission, stop) = (ch.clone(), mission.clone(), stop.0.clone());
        std::thread::spawn(move || ch.ask_codex(&mission, &mission, "item/tool/requestUserInput", &json!({
            "questions": [
                {"id":"database","question":"Which database?","options":[{"label":"SQLite","description":"Use a file."},{"label":"Postgres","description":"Use a server."}]},
                {"id":"tests","question":"Run tests?","options":[{"label":"Yes","description":"Run them."},{"label":"No","description":"Not now."}]}
            ]
        }), json!(4), &|| stop.load(Ordering::SeqCst)))
    };
    let until = Instant::now() + Duration::from_secs(30);
    let card = loop {
        if let Some(card) = ch.waiting_for_mission(&mission).pop() { break card; }
        assert!(Instant::now() < until, "runtime question did not arrive");
        std::thread::sleep(Duration::from_millis(5));
    };
    rt.update(|s, _| { sync_approvals(s); });
    settle(&mut rt);
    assert!(focused(&rt, "question-database-option-0"));
    rt.key(KeyEvent::from(Key::Text("2".into())));
    settle(&mut rt);
    assert!(focused(&rt, "question-tests-option-0"));
    assert_eq!(rt.state.approval_forms[&card.approval_id].answers.chosen["database"], "Postgres");
    rt.key(KeyEvent::from(Key::Text("1".into())));
    settle(&mut rt);
    assert!(focused(&rt, "send-answers"));
    assert_eq!(rt.state.approval_forms[&card.approval_id].answers.chosen["tests"], "Yes");
    assert!(rt.state.draft.text.is_empty());

    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt);
    let until = Instant::now() + Duration::from_secs(30);
    while !handle.is_finished() {
        assert!(Instant::now() < until, "Enter on Send did not reach the runtime");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(handle.join().unwrap().unwrap(), json!({
        "answers":{"database":{"answers":["Postgres"]},"tests":{"answers":["Yes"]}}
    }));
    let recorded = ch.take_recorded_for(&mission);
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].approval_id, card.approval_id);
    assert_eq!(recorded[0].answer, "answered");
}
