//! a-comparison-keeps-each-columns-instructions.test.ts:97 (Electron 3f8b2e0b2): "drafts only from an owned finished
//! conversation on the teammate's own route and effort". Electron's draft handler (index.ts:5597-5607) asks for the two
//! alternatives only when the turn's ledger holds a finished run, the conversation is the teammate's own
//! (`missionOwners`), and the turn ran on the teammate's saved runtime, model and account; the card still opens, with
//! the refusal's words in place of the drafts (App.tsx:4936-4943). Expected words are Electron's, written out.
use super::*;
use serde_json::json;

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const TIP: &str = "m_tune_admission";

/// Wren's finished conversation on screen. Wren is saved on Gemini (a runtime the native engine refuses by name, so
/// a draft that is asked for never starts a process); `ran` is the turn's own metadata, `owner` the conversation's
/// recorded teammate, `finished` whether its ledger holds a run's end, `account` the one Wren's saved route names.
fn wren(ran: serde_json::Value, owner: &str, finished: bool, account: Option<&str>) -> (Temp, State) {
    let dir = Temp(std::env::temp_dir().join(format!("tune-admission-{}", locust_core::invariants::unique_nanos())));
    let store = locust_core::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let ledger = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger).unwrap();
    let mut meta = json!({"missionId": TIP, "prompt": "Explain the cause.", "createdAt": "2026-10-20T12:00:00Z"});
    for (k, v) in ran.as_object().unwrap() {
        meta[k] = v.clone();
    }
    let mut rows = vec![
        json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": meta}),
        json!({"schemaVersion": 27, "recordType": "mission.event", "event": {"sequence": 1, "occurredAt": "2026-10-20T12:00:01Z", "type": "run.started", "payload": {}}}),
    ];
    if finished {
        rows.push(json!({"schemaVersion": 27, "recordType": "mission.event", "event": {"sequence": 2, "occurredAt": "2026-10-20T12:00:02Z", "type": "run.completed", "payload": {}}}));
    }
    std::fs::write(ledger.join(format!("{TIP}.jsonl")), rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    let mut route = json!({"runtime": "gemini", "model": "gemini-3.8-flash", "mode": "ask"});
    if let Some(account) = account {
        route["account"] = json!(account);
    }
    let team = json!({"schemaVersion": 1, "teammates": [
        {"teammateId": "tm_wren", "name": "Wren", "role": "Custom", "instructions": "Be concise.", "route": route},
        {"teammateId": "tm_ash", "name": "Ash", "role": "Custom", "instructions": "", "route": {"runtime": "gemini", "model": "gemini-3.8-flash", "mode": "ask"}},
    ], "missionOwners": {TIP: owner}, "settings": {}});
    store.save_json("teammates.json", &team).unwrap();
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.teammates.push(Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Custom".into(),
        runtime: Some("gemini".into()), model: Some("gemini-3.8-flash".into()), account: None, busy: false, runs_in: "ask".into(), folder: None });
    s.selected = 0;
    s.conversations.insert("tm_wren".into(), Conversation { conversation_id: Some(TIP.into()), turns: vec![] });
    s.status_tone = StatusTone::Green;
    s.data = Some(store);
    (dir, s)
}

fn its_own() -> serde_json::Value {
    json!({"runtime": "gemini", "model": "gemini-3.8-flash", "resolvedRouteId": "gemini"})
}

/// The card opened with nothing asked for, and what it says in place of the drafts.
fn refused(s: &mut State) -> String {
    let (wake, landed) = std::sync::mpsc::channel();
    s.sending.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    open_from_composer(s);
    landed.recv_timeout(std::time::Duration::from_secs(30)).expect("saved draft setup wakes");
    poll_launch(s);
    let card = s.tune_card.as_ref().expect("the tune card opens, as Electron's does before its draft is answered");
    assert!(!card.drafting, "no draft was asked for");
    assert!(card.draft_mission_id.is_none(), "no side turn was started");
    assert_eq!(card.work_inst.text, "Be concise.", "the drafts stay copies of Current");
    card.draft_note.clone().unwrap_or_default()
}

// case: drafts only from an owned finished conversation on the teammate’s own route and effort
#[test]
fn drafts_only_from_an_owned_finished_conversation_on_the_teammates_own_route_and_effort() {
    // index.ts:5601: a turn whose ledger holds no run.completed, run.failed or run.cancelled.
    let (_dir, mut s) = wren(its_own(), "tm_wren", false, None);
    assert_eq!(refused(&mut s), "Finish a turn in this conversation first. Nothing was started.");

    // index.ts:5602-5604: the conversation is another teammate's.
    let (_dir, mut s) = wren(its_own(), "tm_ash", true, None);
    assert_eq!(refused(&mut s), "Open a teammate’s conversation first. Nothing was started.");

    // index.ts:5605: the turn ran on another model, runtime or account than the teammate's saved route.
    const ANOTHER: &str = "This conversation uses another model or account. Drafts were not requested; you can write the two alternatives yourself.";
    let (_dir, mut s) = wren(json!({"runtime": "gemini", "model": "gemini-3.1-pro", "resolvedRouteId": "gemini"}), "tm_wren", true, None);
    assert_eq!(refused(&mut s), ANOTHER);
    let (_dir, mut s) = wren(json!({"runtime": "codex", "model": "gemini-3.8-flash", "resolvedRouteId": "codex"}), "tm_wren", true, None);
    assert_eq!(refused(&mut s), ANOTHER);
    // Wren's route names an account; the turn ran on the agent's own sign-in.
    let (_dir, mut s) = wren(its_own(), "tm_wren", true, Some("account_work"));
    assert_eq!(refused(&mut s), ANOTHER);
}


use std::{sync::{mpsc, Mutex}, time::Duration};
use locust_core::{approval::{Decision, Request}, approval_rules::RuleEffect, engine::Started};

struct HeldTune {
    window: std::thread::ThreadId,
    entering: mpsc::Sender<&'static str>,
    start: Mutex<mpsc::Receiver<Result<Started, String>>>,
    stop: Mutex<mpsc::Receiver<()>>,
    stopped: Mutex<Vec<String>>,
    sent_accounts: Mutex<Vec<Option<Option<String>>>>,
}
impl EngineApi for HeldTune {
    fn presentation_snapshot(&self) -> Option<Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, _: native::Send, origin: Origin) -> Result<Started, String> {
        assert_ne!(std::thread::current().id(), self.window, "Tune start must not wait on the window");
        assert!(origin.slot.as_ref().is_some_and(|slot| slot.sealed));
        self.sent_accounts.lock().unwrap().push(origin.account);
        self.entering.send("start").unwrap();
        self.start.lock().unwrap().recv_timeout(Duration::from_secs(30)).expect("release the start")
    }
    fn stop(&self, run: &str) -> Result<String, String> {
        assert_ne!(std::thread::current().id(), self.window, "Tune close must not wait on the window");
        self.stopped.lock().unwrap().push(run.into());
        self.entering.send("stop").unwrap();
        self.stop.lock().unwrap().recv_timeout(Duration::from_secs(30)).expect("release the stop");
        Ok(run.into())
    }
    fn owns(&self, _: &str) -> bool { true }
    fn running(&self) -> Vec<String> { vec![] }
    fn waiting(&self) -> Vec<Request> { vec![] }
    fn decide(&self, _: &str, _: Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &Request, _: RuleEffect) -> Result<(), String> { unreachable!() }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
}

fn click(rt: &mut rune::Runtime<State>, key: &str) {
    for _ in 0..12 { rt.frame(0.05); }
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.016);
}
fn started() -> Started { Started { conversation_id: "mission_tune_draft".into(), mode: "ask".into(), turn: None } }

// App.tsx:4935–4944 mounts the editable card before admission, and
// 4962–4967 dismisses at once; an admission after dismissal is cancelled.
#[test]
fn job211_tune_opens_while_held_and_closes_both_named_and_late_admissions() {
    for close_before_answer in [true, false] {
        let (_dir, mut s) = wren(its_own(), "tm_wren", true, None);
        let (enter, entering) = mpsc::channel();
        let (start, starting) = mpsc::channel();
        let (stop, stopping) = mpsc::channel();
        let (wake, landed) = mpsc::channel();
        let engine = Arc::new(HeldTune { window: std::thread::current().id(), entering: enter,
            start: Mutex::new(starting), stop: Mutex::new(stopping), stopped: Mutex::default(), sent_accounts: Mutex::default() });
        s.tune_test_engine = Some(engine.clone());
        s.browser.initialized = true;
        s.sending.set_waker(Arc::new(move || { let _ = wake.send(()); }));
        let mut rt = rune::Runtime::new(s, crate::view, (1280.0, 880.0), rune::Env::new(true, 1.0));
        rt.on_key = Some(crate::on_key);
        click(&mut rt, "composer");
        rt.paste("/tune Check this");
        rt.frame(0.016);
        rt.key(Key::Enter.into());
        rt.frame(0.016);
        assert!(rt.find("tune-modal").is_some(), "real /tune opens immediately");
        landed.recv_timeout(Duration::from_secs(30)).expect("setup wakes");
        rt.update(|s, _| { poll_launch(s); });
        rt.frame(0.016);
        assert_eq!(entering.recv_timeout(Duration::from_secs(30)).unwrap(), "start");
        click(&mut rt, "tune-ask");
        rt.paste("extra words");
        rt.frame(0.016);
        assert!(rt.state.tune_card.as_ref().unwrap().ask.text.contains("extra words"));
        assert!(!rt.elements().iter().find(|e| e.key.as_deref() == Some("tune-run-all")).unwrap().focusable);
        if !close_before_answer {
            start.send(Ok(started())).unwrap();
            landed.recv_timeout(Duration::from_secs(30)).unwrap();
            rt.update(|s, _| { poll_launch(s); });
            rt.frame(0.016);
        }
        click(&mut rt, "tune-close");
        assert!(rt.state.tune_card.is_none());
        if close_before_answer {
            start.send(Ok(started())).unwrap();
            landed.recv_timeout(Duration::from_secs(30)).unwrap();
            rt.update(|s, _| { poll_launch(s); });
            rt.frame(0.016);
        }
        assert_eq!(entering.recv_timeout(Duration::from_secs(30)).unwrap(), "stop");
        click(&mut rt, "composer");
        rt.paste("typing while Stop waits");
        rt.frame(0.016);
        assert!(rt.state.draft.text.contains("typing while Stop waits"));
        stop.send(()).unwrap();
        landed.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.update(|s, _| { poll_launch(s); });
        assert!(rt.state.tune_card.is_none());
        assert_eq!(*engine.stopped.lock().unwrap(), ["mission_tune_draft"]);
    }
}

// App.tsx:4932–4944 and main/index.ts:5597–5608: the saved route
// validated against this finished turn is the route of the draft itself.
#[inline(never)]
fn tune_passes_validated_account(account: Option<&str>) {
    let route = format!("codex:synthetic-model-account:{}",account.unwrap_or("default"));
    let (_dir, mut s) = wren(json!({"runtime":"codex","model":"synthetic-model","resolvedRouteId":route}),
        "tm_wren",true,account);
    let store = s.data.as_ref().unwrap();
    let mut team = locust_core::people::team(store).unwrap();
    team["teammates"][0]["route"]["runtime"] = json!("codex");
    team["teammates"][0]["route"]["model"] = json!("synthetic-model");
    store.save_json("teammates.json",&team).unwrap();
    s.teammates[0].runtime = Some("codex".into());
    s.teammates[0].model = Some("synthetic-model".into());
    s.teammates[0].account = account.map(str::to_owned);
    let (enter, entering) = mpsc::channel();
    let (start, starting) = mpsc::channel();
    let (_stop, stopping) = mpsc::channel();
    let (wake, landed) = mpsc::channel();
    let engine = Arc::new(HeldTune { window: std::thread::current().id(), entering: enter,
        start: Mutex::new(starting), stop: Mutex::new(stopping), stopped: Mutex::default(), sent_accounts: Mutex::default() });
    s.tune_test_engine = Some(engine.clone());
    s.browser.initialized = true;
    s.sending.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1280.0,880.0), rune::Env::new(true,1.0)));
    rt.on_key = Some(crate::on_key);
    click(&mut rt,"composer");
    rt.paste("/tune Check this");
    rt.frame(0.016);
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    assert!(rt.find("tune-modal").is_some());
    landed.recv_timeout(Duration::from_secs(30)).expect("setup wakes");
    rt.update(|s,_| {poll_launch(s);});
    assert_eq!(entering.recv_timeout(Duration::from_secs(30)).unwrap(),"start");
    // The fake refuses the draft; no actual provider or account is consulted.
    start.send(Err("Fixture stopped at admission.".into())).unwrap();
    landed.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s,_| {poll_launch(s);});
    assert_eq!(*engine.sent_accounts.lock().unwrap(),[Some(account.map(str::to_owned))],
        "the engine must see the explicitly validated account, not a default chosen for a different turn");
}

#[test]
fn job254_c603_tune_pins_the_recorded_named_account() {
    tune_passes_validated_account(Some("account_0123456789abcdef0123456789abcdef")); // made-up account; public-guard: allow
}

#[test]
fn job254_c603_tune_pins_the_machine_signin_instead_of_a_new_default() {
    tune_passes_validated_account(None);
}
