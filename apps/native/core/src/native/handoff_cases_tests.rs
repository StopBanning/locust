//! codex-mission.test.ts `mid-mission handoff` (lines 1797-2041) and the two handoff cases outside it (258, 2582), at
//! the tree's apps/desktop: a running conversation handed to another runtime through the engine's own handoff
//! (`live_handoff::handoff`, Electron's `handOff` at codex-mission.ts:3708-3810). Synthetic fakes only.
use super::*;
use crate::engine_api::EngineApi;
use std::sync::mpsc;

fn request(id: &str, runtime: &str) -> super::super::live_handoff::Request {
    super::super::live_handoff::Request {
        anchor: id.to_owned(), mission: id.to_owned(), run: format!("run_{id}"),
        runtime: runtime.into(), mode: "ask".into(), model: Some("sonnet".into()),
        effort: None, account: None,
    }
}

/// A Codex run for nobody in the test's folder, held at its start until the returned sender is used (or dropped).
fn held_source(t: &Temp, prompt: &str) -> (String, mpsc::Sender<()>) {
    let (arrived, at_start) = mpsc::channel();
    let (go_on, let_start) = mpsc::channel::<()>();
    *crate::invariants::lock(&hooks::ON_BEFORE_RUNTIME) = Some(Box::new(move || {
        if arrived.send(()).is_ok() { let _ = let_start.recv(); }
    }));
    let mut source = job(t, None, prompt);
    source.teammate = nobody(Some("codex".into()), Some("synthetic-model".into()));
    source.teammate.folder = Some(t.0.join("work").to_string_lossy().into_owned());
    let id = send(source).unwrap().conversation_id;
    at_start.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
    (id, go_on)
}

/// The successor's fake Claude Code: it reads one message, which must be the handoff brief, and answers once.
fn claude_takes_the_brief(t: &Temp, original: &str) {
    let target = t.0.join("claude-handoff.py");
    fs::write(&target, format!(r#"import json, sys
request = json.loads(sys.stdin.readline())
words = request["message"]["content"]
assert request["type"] == "user" and {original:?} in words and words != {original:?}, words
def say(value):
    print(json.dumps(value), flush=True)
say({{"type": "system", "subtype": "init", "session_id": "session_handoff_fake", "model": "sonnet"}})
say({{"type": "assistant", "message": {{"id": "msg_handoff_fake", "content": [{{"type": "text", "text": "Carried on."}}]}}}})
say({{"type": "result", "subtype": "success", "is_error": False, "result": "Carried on."}})
sys.stdin.read()
"#)).unwrap();
    crate::invariants::lock(&hooks::STATE).1 = Some((PathBuf::from("python3"), vec![target.to_string_lossy().into_owned()]));
}

fn checkpoints(path: &Path) -> usize {
    records(path).iter().filter(|r| r["recordType"] == "mission.checkpoint").count()
}

struct WindDown;
impl Drop for WindDown {
    fn drop(&mut self) {
        hooks::HOLD_WIND_DOWN.store(false, Ordering::Release);
    }
}

// codex-mission.test.ts:2033-2040; codex-mission.ts:3715-3720 (RUN_NOT_ACTIVE, its words).
// case: refuses when there is no active run to hand off
#[test]
fn a_handoff_of_a_run_that_is_not_active_is_refused_in_electrons_words() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let said = "That mission is no longer active, so there is nothing to hand off.";
    assert_eq!(crate::engine_api::InProcess.handoff(request("mission_nope", "claude")).unwrap_err(), said);
    // A conversation that ran and ended has nothing to hand off either.
    let mut ended = job(&t, None, "Synthetic prompt");
    ended.teammate = nobody(Some("codex".into()), Some("synthetic-model".into()));
    ended.teammate.folder = Some(t.0.join("work").to_string_lossy().into_owned());
    let id = send(ended).unwrap().conversation_id;
    finished(&id);
    assert_eq!(crate::engine_api::InProcess.handoff(request(&id, "claude")).unwrap_err(), said);
    assert_eq!(ledgers(&t).len(), 1, "nothing was started for a refused handoff");
}

// codex-mission.test.ts:1904-1916; codex-mission.ts:3722-3729: the same runtime and account is refused before
// anything is stopped or reconciled.
// case: refuses a handoff to the runtime already running it, without stopping anything
#[test]
fn a_handoff_to_the_runtime_already_running_it_stops_and_reconciles_nothing() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let (source, let_start) = held_source(&t, "Synthetic prompt");
    let mut same = request(&source, "codex");
    same.model = Some("synthetic-model".into());
    assert_eq!(
        crate::engine_api::InProcess.handoff(same).unwrap_err(),
        "That mission is already on this runtime. Nothing was changed."
    );
    assert!(!with_running(|m| m[&source].load(Ordering::Acquire)), "the run was not told to stop");
    assert!(owns(&source), "the run is still this window's");
    let_start.send(()).unwrap();
    finished(&source);
    let path = path_of(&t, &source);
    assert_eq!(checkpoints(&path), 0, "nothing was reconciled");
    assert_eq!(kinds(&path).last().map(String::as_str), Some("run.completed"), "the run went on to its own end: {:?}", records(&path));
    assert_eq!(ledgers(&t).len(), 1);
}

// codex-mission.test.ts:258-280; codex-mission.ts:3735-3744 (targetRefusal's policy check before the abort).
// case: keeps a running mission untouched when organization policy refuses the handoff target
#[test]
fn a_handoff_the_organization_refuses_leaves_the_running_mission_untouched() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let (source, let_start) = held_source(&t, "Work");
    let _managed = ManagedHere::with(json!({"allowedAgents": ["codex"]}));
    let refused = crate::engine_api::InProcess.handoff(request(&source, "claude")).unwrap_err();
    assert!(refused.contains("allowedAgents"), "{refused}");
    assert!(refused.ends_with(" Nothing was stopped: the mission is still running on Codex CLI."), "{refused}");
    assert!(!with_running(|m| m[&source].load(Ordering::Acquire)), "the run was not told to stop");
    assert!(owns(&source));
    let_start.send(()).unwrap();
    finished(&source);
    assert_eq!(checkpoints(&path_of(&t, &source)), 0, "nothing was reconciled");
    assert_eq!(ledgers(&t).len(), 1);
}

/// A start readiness whose held answer is `found`, fresh, so a start asks nothing more.
fn readiness_with(found: Vec<crate::agents::Found>) -> Arc<crate::agents::StartReadiness> {
    let held = Arc::new(Mutex::new(Some(crate::agents::HeldAnswer { at: 0, value: found })));
    Arc::new(crate::agents::StartReadiness::new(crate::agents::StartReadinessOptions {
        ttl_ms: 5 * 60_000,
        now: Box::new(|| 1),
        held: Box::new({ let held = held.clone(); move || held.lock().unwrap().clone() }),
        store: Box::new({ let held = held.clone(); move |value| { held.lock().unwrap().as_mut().unwrap().value = value; } }),
        sweep: Box::new({ let held = held.clone(); move || held.lock().unwrap().as_ref().map(|h| h.value.clone()).unwrap_or_default() }),
        ask_one: Box::new(|_| Ok(None)),
        sweep_only: Default::default(),
    }))
}

fn found(id: &str, ready: bool) -> crate::agents::Found {
    crate::agents::Found {
        id: id.into(), display_name: id.into(), installed: true, version: None,
        auth: if ready { crate::agents::Auth::Authenticated } else { crate::agents::Auth::Unauthenticated },
        ready,
        status: if ready { crate::agents::Probe::Ready } else { crate::agents::Probe::AuthRequired },
        unsupported_note: None, through_cli: false, checking: false,
    }
}

// codex-mission.test.ts:1977-2010 (M9); codex-mission.ts:3735-3744: a refusal the target would give whatever the run
// did is asked before the run is stopped. The unreadable runtime (Gemini) is refused by native's mode check, which the
// handoff asks before anything else (live_handoff.rs, `mode_facts::runs_on`), in that check's words.
// case: refuses a handoff to %s before stopping anything
#[test]
fn a_handoff_to_an_unreadable_or_signed_out_runtime_is_refused_before_anything_is_stopped() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let (source, let_start) = held_source(&t, "Synthetic prompt");
    let mut unreadable = request(&source, "gemini");
    unreadable.mode = "accept-edits".into();
    unreadable.model = None;
    // Native's mode facts give Gemini no mode it runs in (mode_facts.rs, as mode-facts.ts), and the handoff asks them
    // first (live_handoff.rs): refused before the stop, in that check's words.
    let refused = crate::engine_api::InProcess.handoff(unreadable).unwrap_err();
    assert_eq!(refused, "The AI agent cannot run in that mode. Nothing was changed.");
    *crate::invariants::lock(&hooks::READINESS) = Some(readiness_with(vec![found("codex", true), found("claude", false)]));
    let refused = crate::engine_api::InProcess.handoff(request(&source, "claude")).unwrap_err();
    *crate::invariants::lock(&hooks::READINESS) = None;
    assert_eq!(
        refused,
        "Claude Code is signed out. Sign in to it, then retry discovery. Nothing was stopped: the mission is still running on Codex CLI."
    );
    assert!(!with_running(|m| m[&source].load(Ordering::Acquire)), "the run was not told to stop");
    assert!(owns(&source), "the one live mission is still the source");
    let_start.send(()).unwrap();
    finished(&source);
    assert_eq!(checkpoints(&path_of(&t, &source)), 0);
    assert_eq!(ledgers(&t).len(), 1);
}

// a-teammate-on-apple-intelligence-only-talks.test.ts; codex-mission.ts targetRefusal: asked before the run is stopped,
// so the Codex run goes on.
// case: refuses a hand-off into a mode with tools before the running mission is stopped
#[test]
fn refuses_a_hand_off_to_apples_model_in_a_mode_with_tools_before_the_running_mission_is_stopped() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    // Auto is on, so what refuses it is Apple's model, not the switch in Settings.
    let mut settings = crate::workspace_settings::load(&t.store()).unwrap();
    settings.auto_mode = true;
    crate::workspace_settings::save(&t.store(), &settings).unwrap();
    let (source, let_start) = held_source(&t, "Synthetic prompt");
    for mode in ["auto", "accept-edits", "approve-each"] {
        let mut to_apple = request(&source, "apple");
        to_apple.mode = mode.into();
        to_apple.model = Some("apple-on-device".into());
        let refused = crate::engine_api::InProcess.handoff(to_apple).unwrap_err();
        assert_eq!(
            refused,
            "Apple's on-device model only talks: it cannot read or change files, so it runs in Ask mode only. \
             Nothing was stopped: the mission is still running on Codex CLI.",
            "{mode}"
        );
    }
    assert!(!with_running(|m| m[&source].load(Ordering::Acquire)), "the run was not told to stop");
    assert!(owns(&source), "the one live mission is still the source");
    let_start.send(()).unwrap();
    finished(&source);
    assert_eq!(checkpoints(&path_of(&t, &source)), 0);
    assert_eq!(ledgers(&t).len(), 1);
}

// The Windows-only handoffs to Cursor are later-platform (Windows and Linux stay on Electron until the Mac switch is
// done, as the ledger's later-platform rows say); the Rust app runs on a Mac, where Cursor's sandbox is real and the
// ordinary Cursor handoffs hold. Not ported:
// later-platform: hands off to Cursor read-only on Windows too, in %s (0.485: its ask mode holds)
// later-platform: still hands off to Cursor on Windows when the run may edit

// codex-mission.test.ts:1854-1881; codex-mission.ts:3793-3809: the continuation is a separate mission that points back
// at the one it continues, started on the brief (the original ask and what was done), not the bare original.
// case: starts a NEW mission that records what it continues from
#[test]
fn a_handoff_starts_a_new_mission_that_records_what_it_continues_from() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let (source, let_start) = held_source(&t, "Synthetic prompt");
    claude_takes_the_brief(&t, "Synthetic prompt");
    let handing = std::thread::spawn({ let source = source.clone(); move || crate::engine_api::InProcess.handoff(request(&source, "claude")) });
    wait("the handoff to stop its own runtime", || with_running(|m| m.get(&source).is_some_and(|f| f.load(Ordering::Acquire))));
    let_start.send(()).unwrap();
    let accepted = handing.join().unwrap().unwrap();
    assert_eq!(accepted.started.conversation_id, source, "the conversation is the same one");
    assert_ne!(accepted.mission, source, "the continuation is a NEW mission");
    finished(&accepted.mission);
    let first = &records(&path_of(&t, &source))[0]["metadata"];
    assert!(first.get("continuesFrom").is_none(), "the first mission is not changed: {first}");
    let next = &records(&path_of(&t, &accepted.mission))[0]["metadata"];
    assert_eq!(next["runtime"], "claude");
    assert_eq!(next["continuesFrom"]["missionId"], source.as_str());
    assert_eq!(next["continuesFrom"]["checkpointEpoch"], 1);
    assert_eq!(next["continuesFrom"]["reason"], "route-switch");
    assert_eq!(next["prompt"], "Synthetic prompt", "the original ask is recorded");
    // The fake Claude asserted it was handed more than the bare original; the run completing is that assertion.
    assert_eq!(kinds(&path_of(&t, &accepted.mission)).last().map(String::as_str), Some("run.completed"));
}

// codex-mission.test.ts:1883-1902; codex-mission.ts:3746-3754: the stop is followed by a wait for that run's own
// records to settle, and only then is it reconciled.
// case: reconciles only after the stopped run has settled
#[test]
fn a_handoff_reconciles_only_after_the_stopped_run_has_settled() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let (source, let_start) = held_source(&t, "Synthetic prompt");
    claude_takes_the_brief(&t, "Synthetic prompt");
    let hold = WindDown;
    hooks::HOLD_WIND_DOWN.store(true, Ordering::Release);
    let handing = std::thread::spawn({ let source = source.clone(); move || crate::engine_api::InProcess.handoff(request(&source, "claude")) });
    wait("the handoff to stop its own runtime", || with_running(|m| m.get(&source).is_some_and(|f| f.load(Ordering::Acquire))));
    let_start.send(()).unwrap();
    wait("the stopped run's writer to reach its wind-down", || crate::invariants::lock(&hooks::AT_WIND_DOWN).contains(&source));
    let path = path_of(&t, &source);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(checkpoints(&path), 0, "nothing is reconciled while the stopped run is still settling");
    assert!(!handing.is_finished());
    drop(hold);
    let accepted = handing.join().unwrap().unwrap();
    finished(&accepted.mission);
    let rows = records(&path);
    let end = rows.iter().rposition(|r| r["recordType"] == "mission.event" && r["event"]["payload"]["toolKind"] != "observed_edit"
        && r["event"]["payload"]["code"] != "host.start-timing").unwrap();
    let checkpoint = rows.iter().position(|r| r["recordType"] == "mission.checkpoint").expect("reconciled");
    assert!(checkpoint > end, "the checkpoint follows every record the stopped run wrote: {rows:?}");
}

// codex-mission.test.ts:1918-1932; codex-mission.ts:3766-3774 with mission-store checkpoint.ts:215-219: a ledger that
// stops short of its end is reconciled `unsafe`, and the refusal says the run was stopped and why.
// case: refuses when the ledger cannot be reconciled, and says the run is stopped
#[test]
fn a_handoff_whose_stopped_run_left_a_torn_ledger_says_it_was_stopped_and_why() {
    use std::io::Write as _;
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let (source, let_start) = held_source(&t, "Synthetic prompt");
    claude_takes_the_brief(&t, "Synthetic prompt");
    let hold = WindDown;
    hooks::HOLD_WIND_DOWN.store(true, Ordering::Release);
    let handing = std::thread::spawn({ let source = source.clone(); move || crate::engine_api::InProcess.handoff(request(&source, "claude")) });
    wait("the handoff to stop its own runtime", || with_running(|m| m.get(&source).is_some_and(|f| f.load(Ordering::Acquire))));
    let_start.send(()).unwrap();
    wait("the stopped run's writer to reach its wind-down", || crate::invariants::lock(&hooks::AT_WIND_DOWN).contains(&source));
    let path = path_of(&t, &source);
    // A record cut off mid-line: the ledger now stops short of its end.
    fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"recordType\":\"mission.ev").unwrap();
    drop(hold);
    let refused = handing.join().unwrap().unwrap_err();
    assert_eq!(
        refused,
        "The mission was stopped, but it could not be handed off safely: The mission ledger stopped short of its end during recovery, so the recorded history is incomplete."
    );
    finished(&source);
    assert_eq!(ledgers(&t).len(), 1, "nothing was handed off");
}

// codex-mission.test.ts:1934-1952; codex-mission.ts:3796-3806: a failure nothing could know before the stop keeps the
// stop visible. Here the stopped run's record cannot take its checkpoint once the run has settled (its file is gone and a
// folder stands in its place), so the new run is never recorded.
// case: says both things when the stop worked and the new run did not start
#[test]
fn a_handoff_whose_new_run_did_not_start_says_the_stop_worked_too() {
    let t = Temp::new();
    let _installed = hooks::install(t.store(), fake("success"));
    let (source, let_start) = held_source(&t, "Synthetic prompt");
    claude_takes_the_brief(&t, "Synthetic prompt");
    let path = path_of(&t, &source);
    let kept = t.0.join("kept-source.jsonl");
    *crate::invariants::lock(&super::super::live_handoff::BEFORE_SUCCESSOR) = Some(Box::new({
        let (path, kept) = (path.clone(), kept.clone());
        move || {
            fs::rename(&path, &kept).unwrap();
            fs::create_dir(&path).unwrap();
        }
    }));
    let handing = std::thread::spawn({ let source = source.clone(); move || crate::engine_api::InProcess.handoff(request(&source, "claude")) });
    wait("the handoff to stop its own runtime", || with_running(|m| m.get(&source).is_some_and(|f| f.load(Ordering::Acquire))));
    let_start.send(()).unwrap();
    let refused = handing.join().unwrap().unwrap_err();
    assert!(refused.starts_with("The mission was stopped for the handoff, but the new run did not start. "), "{refused}");
    assert!(refused.len() > "The mission was stopped for the handoff, but the new run did not start. ".len(), "and why: {refused}");
    finished(&source);
    assert!(!owns(&source), "nothing runs in the conversation now");
    fs::remove_dir(&path).unwrap();
    fs::rename(&kept, &path).unwrap();
    assert_eq!(ledgers(&t).len(), 1, "the new run was never recorded");
}

// codex-mission.test.ts:2582-2637; codex-mission.ts:3746-3754 ("THIS run's loop only"): another teammate's run that
// is still working does not hold the handoff back, and is not stopped by it.
// case: hands off one teammate’s run without waiting for another teammate’s to finish
#[test]
fn a_handoff_of_one_teammates_run_does_not_wait_for_anothers() {
    let t = Temp::new();
    let store = t.store();
    store.save_json("teammates.json", &json!({"schemaVersion": 1, "teammates": [
        teammate_json("tm_atlas", "Atlas", "Research & Briefs", json!({"runtime": "codex", "model": "synthetic-model", "mode": "ask"})),
        teammate_json("tm_wren", "Wren", "Code & Migrations", json!({"runtime": "codex", "model": "synthetic-model", "mode": "ask"})),
    ], "missionOwners": {}, "settings": {}})).unwrap();
    // Both runs last until they are stopped.
    let _installed = hooks::install(store, fake("interrupt"));
    let start = |id: &str, name: &str, prompt: &str| {
        let mut mine = job(&t, None, prompt);
        mine.teammate.id = id.into();
        mine.teammate.name = name.into();
        send(mine).unwrap().conversation_id
    };
    let atlas = start("tm_atlas", "Atlas", "Synthetic prompt");
    let wren = start("tm_wren", "Wren", "Synthetic prompt");
    claude_takes_the_brief(&t, "Synthetic prompt");
    let accepted = crate::engine_api::InProcess.handoff(request(&atlas, "claude")).expect("handed off while Wren still works");
    assert!(owns(&wren), "Wren's run is still running");
    assert!(!with_running(|m| m[&wren].load(Ordering::Acquire)), "and was never told to stop");
    finished(&accepted.mission);
    assert_eq!(checkpoints(&path_of(&t, &atlas)), 1, "Atlas's run was reconciled once, as a route switch");
    assert_eq!(records(&path_of(&t, &atlas)).iter().find(|r| r["recordType"] == "mission.checkpoint").unwrap()["checkpoint"]["reason"], "route-switch");
}
