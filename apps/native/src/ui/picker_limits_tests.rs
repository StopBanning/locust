use super::*;
use locust_core::engine::{Model, Models};
use rune::{Env, Runtime};

const TARGET: &str = "tm_agy";
const MODEL: &str = "gemini-3.8-flash";
const AGY_ROW: &str = "model-antigravity-gemini-3.8-flash";
const CODEX_ROW: &str = "model-codex-gpt-6.1-sol";
const NO_TIME: &str = "weekly limit reached, resets 01:48";
const OUT: &str = "Antigravity's quota is used up · resets 2026-11-22T05:28:22Z";

fn ms(at: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(at).unwrap().timestamp_millis()
}

fn open(why: &str) -> Runtime<State> {
    let mut s = State::default();
    s.model_menu = Some(TARGET.into());
    s.teammates.push(Teammate {
        id: TARGET.into(), name: "Scout".into(), role: "Code".into(), runtime: Some("antigravity".into()),
        model: Some(MODEL.into()), account: None, busy: false, runs_in: "ask".into(), folder: None,
    });
    s.selected = 0;
    s.conversations.insert(TARGET.into(), Conversation::default());
    s.limited_runtimes = HashMap::from([
        ("antigravity".into(), why.into()), ("codex".into(), NO_TIME.into()),
    ]);
    let agent = |id: &str, model: &str, name: &str| Models {
        runtime: id.into(), model: None, effort: None, teammate: None,
        models: vec![Model { id: model.into(), name: name.into(), efforts: vec![] }],
    };
    s.models.insert(TARGET.into(), vec![
        agent("antigravity", MODEL, "Gemini 3.8 Flash"),
        agent("codex", "gpt-6.1-sol", "GPT-6.1-Sol"),
    ]);
    let mut rt = Runtime::new(s, |s, _| thread_view(s, &Palette::new(true)), (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn at_limit(rt: &Runtime<State>, row: &str) -> bool {
    let ([x, y, w, h], _) = rt.presented(row).unwrap_or_else(|| panic!("missing picker row {row}"));
    rt.elements().iter().any(|e| {
        let [ex, ey, ew, eh] = e.rect;
        !e.exiting && (x..=x+w).contains(&(ex+ew/2.0)) && (y..=y+h).contains(&(ey+eh/2.0))
            && e.text.as_deref() == Some("AT LIMIT")
    })
}

fn tick(rt: &mut Runtime<State>, now_ms: i64) {
    rt.update(|s, tx| { poll(s, now_ms, tx); });
    rt.frame(0.0);
}

fn land(rt: &mut Runtime<State>, reading: &str) {
    // The real poll consumes this answer only while the picker is open. Wait for the
    // request to settle even when closed, so that reopening tests the stale answer,
    // not an answer that has never been produced. No CLI or account is used.
    let reading = reading.to_owned();
    rt.state.picker_usage_job.request((), move |()| Some(reading));
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let now = ms("2026-11-17T20:11:00Z");
    while rt.state.picker_usage_job.is_pending() {
        tick(rt, now);
        assert!(std::time::Instant::now() < deadline, "the fixture lands its usage answer");
        std::thread::sleep(Duration::from_millis(1));
    }
    // Poll after observing completion, even if it settled between the previous poll
    // and the condition check.
    tick(rt, now);
}

#[test]
fn fresh_usage_clears_only_antigravity_while_the_same_picker_stays_open() {
    let mut rt = open(OUT);
    assert!(at_limit(&rt, AGY_ROW));
    // Electron main/a-limit-lifts-when-the-account-says-so.test.ts:33 and shared limit-lifts.ts.
    land(&mut rt, "Gemini: 5-hour window 40% left · Gemini: weekly window 40% left");
    assert!(!at_limit(&rt, AGY_ROW));
    assert!(at_limit(&rt, CODEX_ROW), "not a reading for this account");
    assert_eq!(rt.state.model_menu.as_deref(), Some(TARGET));
}

#[test]
fn an_open_picker_keeps_the_badge_when_any_window_is_empty_or_no_window_is_known() {
    let mut rt = open(OUT);
    // Electron main/a-limit-lifts-when-the-account-says-so.test.ts:38,43.
    land(&mut rt, "Gemini: 5-hour window 100% left · Claude and GPT: weekly window 0% left");
    assert!(at_limit(&rt, AGY_ROW));
    land(&mut rt, "as of 2026-11-18T01:00:00.000Z");
    assert!(at_limit(&rt, AGY_ROW));
}

#[test]
fn the_open_picker_arms_a_wake_and_lifts_the_badge_at_its_exact_reset() {
    let mut rt = open(OUT);
    // Electron main/a-limit-lifts-when-the-account-says-so.test.ts:48,53,58,64.
    // One logical second remains; even an idle window has to check it again.
    tick(&mut rt, ms("2026-11-22T05:28:21Z"));
    assert!(at_limit(&rt, AGY_ROW));
    assert_eq!(rt.wake_deadline(), Some(1.0));
    tick(&mut rt, ms("2026-11-22T05:28:22Z"));
    assert!(!at_limit(&rt, AGY_ROW));
    assert!(at_limit(&rt, CODEX_ROW), "an unreadable local-time reset does not lift");
    assert_eq!(rt.state.model_menu.as_deref(), Some(TARGET));
}

#[test]
fn a_closed_pickers_positive_answer_cannot_clear_the_reopened_picker() {
    let mut rt = open(OUT);
    rt.update(|s, _| s.model_menu = None);
    land(&mut rt, "Gemini: weekly window 100% left");
    assert_eq!(rt.state.limited_runtimes.get(ANTIGRAVITY).map(String::as_str), Some(OUT));

    rt.update(|s, _| {
        s.model_menu = Some(TARGET.into());
        opened(s);
    });
    tick(&mut rt, ms("2026-11-17T20:11:00Z"));
    assert!(at_limit(&rt, AGY_ROW), "not an answer for the new request");
}

// The window's own poll lifts a badge whose reset has passed (main.rs `poll` -> picker_limits::poll). My lane check of
// job 38 removed that call, and the tests above, which call poll themselves, still passed.
#[test]
fn the_windows_poll_lifts_a_badge_whose_reset_has_passed() {
    let mut rt = open(OUT);
    // Set up already, so the poll installs no browser tools for the whole test process.
    rt.state.browser.initialized = true;
    assert!(at_limit(&rt, AGY_ROW));
    rt.update(|s, tx| {
        crate::poll(s, 0.0, tx);
    });
    rt.frame(0.0);
    assert!(!at_limit(&rt, AGY_ROW), "the window's poll took off a badge whose reset passed on 22 Nov");
}

// Opening the picker for real reads the store's limits (main.rs `open_models` -> picker_limits::opened). My lane check
// of job 38 removed that call and no test noticed. Codex, not Antigravity: opening on an Antigravity limit also starts a
// live usage read, which a test must not.
#[test]
fn opening_the_picker_reads_the_stores_limits() {
    let dir = std::env::temp_dir().join(format!("locust-picker-open-{}", locust_core::invariants::unique_nanos()));
    let ledger = dir.join("native/mission-ledger");
    std::fs::create_dir_all(&ledger).unwrap();
    std::fs::create_dir_all(dir.join("desktop")).unwrap();
    let records = [
        serde_json::json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": {
            "missionId": "mission_1", "runId": "run_1", "prompt": "Look.", "runtime": "codex", "model": "account-default",
            "requestedRouteId": "codex", "resolvedRouteId": "codex-account:default", "workspaceId": "ws_test",
            "createdAt": "2026-11-27T05:00:00.000Z"}}),
        serde_json::json!({"schemaVersion": 27, "recordType": "mission.event", "event": {"id": "limit-1", "runId": "run_1",
            "missionId": "mission_1", "sequence": 1, "type": "route.limit_detected", "occurredAt": "2026-11-27T05:01:00.000Z",
            "sourceAdapter": "codex", "payload": {"kind": "quota-exhausted", "message": "You have hit your usage limit.",
            "evidence": {"redacted": true}}}}),
    ];
    std::fs::write(ledger.join("mission_1.jsonl"), records.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    let mut s = State::default();
    s.data = Some(locust_core::store::Store::new(dir.join("native"), dir.join("desktop")).unwrap());
    s.conversations.insert(TARGET.into(), Conversation::default());
    // A stand-in for the model read the opener asks for.
    crate::MODEL_REQUEST.with(|r| r.set(Some(|_, _| {})));
    crate::open_models(&mut s, TARGET.into());
    crate::MODEL_REQUEST.with(|r| r.set(None));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(s.model_menu.as_deref(), Some(TARGET));
    assert!(s.limited_runtimes.contains_key("codex"), "the opened picker read the store's limits: {:?}", s.limited_runtimes);
}

/// Read at start-up alone, a plan spent since then was still offered to carry a stopped turn on.
#[test]
fn a_turn_that_ends_says_whether_its_agents_plan_ran_out() {
    let dir = std::env::temp_dir().join(format!("locust-ended-turn-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    struct Gone(std::path::PathBuf);
    impl Drop for Gone { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let _gone = Gone(dir.clone());
    let store = locust_core::store::Store::new(dir.join("native"), dir.join("electron")).unwrap();
    let folder = store.root().join("mission-ledger");
    std::fs::create_dir_all(&folder).unwrap();
    let record = |id: &str, kind: &str, at: &str, payload: serde_json::Value| {
        let lines = [
            serde_json::json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": {"missionId": id, "runtime": "codex",
                "resolvedRouteId": "codex-account:default", "prompt": "Look.", "model": "gpt-5", "createdAt": "2026-12-01T05:00:00.000Z"}}),
            serde_json::json!({"schemaVersion": 27, "recordType": "mission.event", "event": {"id": "e1", "runId": "r1", "missionId": id,
                "sequence": 1, "type": kind, "occurredAt": at, "sourceAdapter": "codex", "payload": payload}}),
        ];
        std::fs::write(folder.join(format!("{id}.jsonl")), lines.iter().map(|line| format!("{line}\n")).collect::<String>()).unwrap();
    };
    record("m_spent", "route.limit_detected", "2026-12-01T05:01:00.000Z", serde_json::json!({"kind": "quota-exhausted", "message": "5-hour limit reached, resets 3:05 PM",
        "resetsAt": "2999-01-01T00:00:00.000Z"}));
    record("m_works", "run.completed", "2026-12-01T05:01:00.000Z", serde_json::json!({}));
    let row = |id: &str, state: &str| ConversationRow { id: id.into(), teammate: "Codec".into(), title: "Look.".into(),
        started_by: "the person".into(), state: state.into(), updated: "2026-12-01T05:01:00.000Z".into() };
    let (wake, woke) = std::sync::mpsc::channel();
    let mut s = State { data: Some(store), recent: vec![row("m_spent", "running"), row("m_works", "running")], ..Default::default() };
    s.ended_turns_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    let land = |s: &mut State| {
        woke.recv_timeout(std::time::Duration::from_secs(20)).expect("the turn's record was read");
        take_ended(s, 0)
    };
    note_ended(&mut s, &[row("m_spent", "running"), row("m_works", "running")]);
    assert!(!s.ended_turns_job.is_pending(), "nothing ended: nothing is read");
    note_ended(&mut s, &[row("m_spent", "failed"), row("m_works", "running")]);
    assert!(land(&mut s));
    assert_eq!(s.limited_runtimes.get("codex").map(String::as_str), Some("5-hour limit reached, resets 2999-01-01T00:00:00.000Z"));
    // One that completes says the plan works again, by the window's own reading of the list.
    s.recents.request_staged(row("m_works", "completed"), |row, _| Ok((RecentBatch { rows: vec![row], summaries: Default::default(),
        workroom_messages: Default::default(), mission_owners: Default::default(), relay_hop_cap: 0, local: false, total: None,
        damage: Default::default() }, true)));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while s.recents.is_pending() { assert!(std::time::Instant::now() < until); std::thread::yield_now(); }
    assert!(crate::land_recent(&mut s, &mut Tx::default(), 0.0));
    assert!(land(&mut s));
    assert!(s.limited_runtimes.is_empty());
    // One that was slow to finish says what was so before that.
    let spent = || serde_json::json!({"kind": "quota-exhausted", "message": "5-hour limit reached", "resetsAt": "2999-01-01T00:00:00.000Z"});
    record("m_slow", "route.limit_detected", "2026-12-01T05:00:30.000Z", spent());
    s.recent.push(row("m_slow", "running"));
    note_ended(&mut s, &[row("m_slow", "failed")]);
    assert!(!land(&mut s) && s.limited_runtimes.is_empty(), "{:?}", s.limited_runtimes);
    // One that failed at once was never seen running. An older conversation listed for the first time is no news.
    record("m_fast", "route.limit_detected", "2026-12-01T05:02:00.000Z", spent());
    note_ended(&mut s, &[ConversationRow { updated: "2026-11-30T05:01:00.000Z".into(), ..row("m_old", "failed") }]);
    assert!(!s.ended_turns_job.is_pending());
    note_ended(&mut s, &[ConversationRow { updated: "2026-12-01T05:02:00.000Z".into(), ..row("m_fast", "failed") }]);
    assert!(land(&mut s) && s.limited_runtimes.contains_key("codex"));
    // Opening the picker reads every record afresh: a read begun before that has nothing to add.
    turn_ended(&mut s, "m_works");
    opened(&mut s);
    assert!(!s.ended_turns_job.is_pending() && s.ended_turns.is_empty());
}
