//! Behavior through the pane's real callbacks. Electron has no rendering tests for this component;
//! the shape tests name the 3f8b2e0b2 CSS rules and resolve their color tokens independently.
use super::*;
use rune::{Color, Env, Runtime};

fn color(hex: &str) -> Color {
    rune::color::hex(hex).unwrap()
}

fn test_policy(value: serde_json::Value) {
    locust_core::org_policy::use_policy_on_this_thread(Some(locust_core::org_policy::PolicyState {
        path: "background-port-test.json".into(), present: true,
        policy: value.as_object().unwrap().clone(), error: None,
    }));
}

const ID: &str = "ad39859a";
const DONE: &str = "bc123456";

fn sample(id: &str, state: BackgroundState) -> BackgroundRun {
    BackgroundRun {
        account: Some("account_read_only".into()),
        id: id.into(),
        session_id: Some("ignored-full-session-id".into()),
        folder: "/tmp/work".into(),
        prompt: "Review the migration notes".into(),
        started_at: "2026-11-28T16:00:00Z".into(),
        conversation: None,
        teammate_id: None,
        model: None,
        state,
        waiting_for: None,
        name: None,
        brought_in: None,
        not_brought_in: None,
    }
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn drawn(s: &State, _: &mut Cx<State>) -> El {
    let now = "2026-11-28T16:02:00Z".parse::<chrono::DateTime<chrono::Utc>>().unwrap();
    let p = Palette::new(true);
    row().w_full().h_full()
        .child(el().grow(1.0))
        .children(view_at(s, &p, 420.0, now))
}

fn pane(runs: Vec<BackgroundRun>, prep: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    s.background_runs.open = true;
    s.background_runs.runs = runs;
    prep(&mut s);
    let mut rt = Runtime::new(s, drawn, (800.0, 720.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn queue_press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no control {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

fn press(rt: &mut Runtime<State>, key: &str) {
    queue_press(rt, key);
    rt.frame(0.016);
}

fn redraw(rt: &mut Runtime<State>) {
    rt.invalidate();
    rt.frame(0.016);
}

#[test]
fn chrome_header_has_clock_stacked_name_and_close_at_the_far_edge() {
    let mut rt = pane(vec![], |_| {});
    let bg = element(&rt, "background-runs-panel");
    let head = element(&rt, "background-runs-head");
    let clock = element(&rt, "background-runs-clock");
    let title = element(&rt, "background-runs-title");
    let subtitle = element(&rt, "background-runs-subtitle");
    let close = element(&rt, "background-runs-close");
    let x = element(&rt, "background-runs-close-glyph");
    // .lc-viewer / .lc-viewer__head / .lc-beside__who: shell.css:20883–20926, 21152–21184.
    // BackgroundRuns.tsx:39–49 specifies the icon sizes; tokens.css:222,233,260,575–577,655 resolves the rest.
    assert_eq!(bg.rect[2], 420.0);
    assert_eq!(bg.fill, color("#16191a"));
    assert_eq!(bg.border_width, 1.0);
    assert_eq!(head.border_width, 1.0);
    assert!((clock.rect[0] - bg.rect[0] - 13.0).abs() < 0.51);
    assert_eq!(clock.rect[2], 14.0);
    assert_eq!(title.text.as_deref(), Some("In the background"));
    assert_eq!(subtitle.text.as_deref(), Some("Claude Code"));
    assert_eq!(subtitle.text_color, Some(color("#8b9190")));
    assert!((title.rect[0] - subtitle.rect[0]).abs() < 0.51);
    assert!((subtitle.rect[1] - title.rect[1] - title.rect[3] - 1.0).abs() < 0.51);
    assert!((head.rect[0] + head.rect[2] - close.rect[0] - close.rect[2] - 12.0).abs() < 0.51);
    assert_eq!(x.rect[2], 13.0);
    assert_eq!(close.label.as_deref(), Some("Close"));
    press(&mut rt, "background-runs-close");
    assert!(!rt.state.background_runs.open);
}

#[test]
fn the_list_has_muted_notes_three_prompt_lines_and_an_unboxed_timed_run() {
    // BackgroundRuns.tsx:62–85; shell.css:22534–22612; tokens.css:259–260,279,300–301.
    let mut rt = pane(vec![], |_| {});
    let trade = element(&rt, "background-runs-trade");
    let empty = element(&rt, "background-runs-empty");
    assert_eq!(trade.text_color, Some(color("#8b9190")));
    assert_eq!(empty.text_color, Some(color("#8b9190")));
    assert_eq!(empty.text.as_deref(), Some("Nothing in the background yet. Pick Background in the chat type menu, then send."));
    assert!((empty.rect[1] - trade.rect[1] - trade.rect[3] - 12.0).abs() < 0.51);

    let mut blocked = sample(ID, BackgroundState::Blocked);
    blocked.prompt = "Review the migration notes, then give a short answer. ".repeat(22);
    blocked.name = Some("Named Claude run".into());
    blocked.waiting_for = Some("Bash".into());
    let mut done = sample(DONE, BackgroundState::Done);
    done.started_at.clear();
    rt = pane(vec![blocked, done], |s| s.reduced_motion.set(true));
    let first = element(&rt, "bg-card-ad39859a");
    let prompt = element(&rt, "bg-prompt-ad39859a");
    let words = element(&rt, "bg-state-ad39859a");
    let time = element(&rt, "bg-ago-ad39859a");
    let dot = element(&rt, "bg-dot-ad39859a");
    let stopped = element(&rt, "bg-state-bc123456");
    assert_eq!(first.label.as_deref(), Some("Named Claude run"));
    assert_eq!(first.fill.a, 0.0);
    assert_eq!(first.border_width, 1.0);
    assert!(prompt.rect[3] > 39.0 && prompt.rect[3] < 68.0, "{:?}", prompt.rect);
    assert_eq!(words.text.as_deref(), Some("Waiting for you (Bash). Open it to answer."));
    assert_eq!(words.text_color, Some(color("#efc969")));
    assert_eq!(stopped.text_color, Some(color("#f2efe9")));
    assert_eq!(time.text.as_deref(), Some("· 2 minutes ago"));
    assert_eq!(dot.rect[2..], [7.0, 7.0]);
    assert_eq!(dot.fill, color("#e9b949"));
    assert_eq!(dot.loop_phase, None, "reduced motion does not breathe");
    assert!(!rt.elements().iter().any(|e| matches!(e.key.as_deref(), Some("bg-dot-bc123456" | "bg-ago-bc123456"))));
    assert_eq!(element(&rt, "bg-open-ad39859a").rect[3], 32.0);
    assert_eq!(element(&rt, "bg-open-ad39859a").fill, color("#f2efe9"));
    assert_eq!(element(&rt, "bg-stop-ad39859a").rect[3], 30.0);
}

#[test]
fn open_it_to_answer_attaches_to_the_same_account_and_refuses_stale_or_finished_rows() {
    // BackgroundRuns.tsx:77–80, main/index.ts:6126–6141, open-in-terminal.ts:130–132.
    test_policy(serde_json::json!({}));
    let mut rt = pane(vec![sample(ID, BackgroundState::Blocked)], |s| {
        s.background_runs.terminal_fixture = Some(Vec::new());
    });
    let original = rt.state.background_runs.runs[0].clone();
    rt.state.background_runs.runs[0].account = Some("different_account".into());
    press(&mut rt, "bg-open-ad39859a");
    assert!(rt.state.background_runs.terminal_fixture.as_ref().unwrap().is_empty());
    rt.state.background_runs.runs[0] = original.clone();
    redraw(&mut rt);
    rt.state.background_runs.runs[0].state = BackgroundState::Done;
    press(&mut rt, "bg-open-ad39859a");
    assert!(rt.state.background_runs.terminal_fixture.as_ref().unwrap().is_empty());
    rt.state.background_runs.runs[0] = original;
    redraw(&mut rt);
    press(&mut rt, "bg-open-ad39859a");
    assert_eq!(rt.state.background_runs.terminal_fixture.as_ref().unwrap(), &[TerminalRequest {
        args: vec!["attach".into(), "ad39859a".into()],
        cwd: "/tmp/work".into(),
        account: Some("account_read_only".into()),
    }]);
    locust_core::org_policy::use_policy_on_this_thread(None);
}

#[test]
fn open_it_to_answer_never_hands_claude_an_id_that_is_not_a_session_id() {
    // open-in-terminal.ts checks the id before `claude attach <id>`; a damaged saved row must not reach the terminal.
    test_policy(serde_json::json!({}));
    let bad = "ad39859g";
    let mut rt = pane(vec![sample(bad, BackgroundState::Blocked)], |s| {
        s.background_runs.terminal_fixture = Some(Vec::new());
    });
    press(&mut rt, "bg-open-ad39859g");
    assert!(rt.state.background_runs.terminal_fixture.as_ref().unwrap().is_empty());
    locust_core::org_policy::use_policy_on_this_thread(None);
}

#[test]
fn the_setup_press_does_not_open_a_different_folder_or_open_twice() {
    // BackgroundRuns.tsx:52–59 and main/index.ts:6142 set up the workspace without attaching or sending.
    test_policy(serde_json::json!({}));
    let mut rt = pane(vec![], |s| {
        s.home.folder_path = Some("/tmp/drawn".into());
        s.background_runs.note = Some(BackgroundNote { text: "Answer the trust question.".into(), set_up: true });
        s.background_runs.terminal_fixture = Some(Vec::new());
    });
    rt.state.home.folder_path = Some("/tmp/not-drawn".into());
    press(&mut rt, "background-runs-setup");
    assert!(rt.state.background_runs.terminal_fixture.as_ref().unwrap().is_empty());
    rt.state.home.folder_path = Some("/tmp/drawn".into());
    redraw(&mut rt);
    queue_press(&mut rt, "background-runs-setup");
    press(&mut rt, "background-runs-setup");
    assert_eq!(rt.state.background_runs.terminal_fixture.as_ref().unwrap(), &[TerminalRequest {
        args: vec![], cwd: "/tmp/drawn".into(), account: None,
    }]);
    locust_core::org_policy::use_policy_on_this_thread(None);
}

#[test]
// case: stops only an id of its own, and a finished run leaves the list while its turn stays
fn stops_only_its_own_run_once_and_removal_keeps_the_conversation() {
    // a-background-turn-comes-back.test.ts:114–130 plus BackgroundRuns.tsx:81–86.
    let (_dir, store) = crate::org::tests::temp_store();
    let runs_file = store.root().join("claude-background.json");
    let calls_file = store.root().join("fake-calls.jsonl");
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/fixtures/claude-bg.py");
    let folder = store.root().to_string_lossy().into_owned();
    let rows = serde_json::json!([
        { "id": ID, "folder": folder, "prompt": "Working", "startedAt": "2026-11-28T16:00:00Z", "state": "working" },
        { "id": DONE, "folder": folder, "prompt": "Done", "startedAt": "2026-11-28T15:59:00Z", "state": "stopped",
          "broughtIn": "mission_back" }
    ]);
    std::fs::write(&runs_file, serde_json::to_vec(&rows).unwrap()).unwrap();
    let mut watcher = native::background_runs_for_with_program(
        &store, "python3", vec![script.to_string_lossy().into_owned()],
        vec![("CLAUDE_BG_CALLS_FILE".into(), calls_file.to_string_lossy().into_owned())],
    );
    let runs = watcher.list();
    let mut rt = pane(runs, |s| {
        s.background_runs.watcher = Some(watcher);
        s.recent.push(ConversationRow {
            id: "mission_back".into(), teammate: "Maya".into(), title: "Kept".into(),
            started_by: "native".into(), state: "completed".into(), updated: String::new(),
        });
    });

    let original = rt.state.background_runs.runs[0].clone();
    rt.state.background_runs.runs[0].state = BackgroundState::Done;
    press(&mut rt, "bg-stop-ad39859a");
    assert!(!calls_file.exists(), "a Stop drawn before the run finished does not stop it");
    rt.state.background_runs.runs[0] = original;
    redraw(&mut rt);
    queue_press(&mut rt, "bg-stop-ad39859a");
    press(&mut rt, "bg-stop-ad39859a");
    let argv: Vec<Vec<String>> = std::fs::read_to_string(&calls_file).unwrap().lines()
        .map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(argv, vec![vec!["stop", "ad39859a"]]);

    rt.state.background_runs.runs[1].started_at = "2026-11-28T15:58:00Z".into();
    press(&mut rt, "bg-dismiss-bc123456");
    assert_eq!(rt.state.background_runs.runs.len(), 2, "a recycled row is not the one the person clicked");
    rt.state.background_runs.runs[1].started_at = "2026-11-28T15:59:00Z".into();
    redraw(&mut rt);
    queue_press(&mut rt, "bg-dismiss-bc123456");
    press(&mut rt, "bg-dismiss-bc123456");
    let after_remove = std::fs::read(&runs_file).unwrap();
    assert_eq!(std::fs::read(&runs_file).unwrap(), after_remove);
    let runs_after: serde_json::Value = serde_json::from_slice(&after_remove).unwrap();
    assert_eq!(runs_after.as_array().unwrap().len(), 1);
    assert_eq!(runs_after[0]["id"], "ad39859a");
    assert_eq!(rt.state.recent[0].id, "mission_back");
}

#[test]
fn show_in_the_conversation_opens_the_exact_finished_turn_not_a_replacement() {
    // BackgroundRuns.tsx:82–84, App.tsx:11225 (there is no direct Electron renderer case).
    let mut done = sample(DONE, BackgroundState::Done);
    done.brought_in = Some("mission_back".into());
    let mut rt = pane(vec![done], |s| {
        s.demo = true;
        s.teammates.push(Teammate {
            id: "mate".into(), name: "Maya".into(), role: "Coder".into(),
            runtime: None, model: None, account: None, busy: false, runs_in: "ask".into(), folder: None,
        });
        for id in ["mission_back", "other"] {
            s.recent.push(ConversationRow {
                id: id.into(), teammate: "Maya".into(), title: "Kept".into(),
                started_by: "native".into(), state: "completed".into(), updated: String::new(),
            });
        }
    });
    rt.state.background_runs.runs[0].brought_in = Some("other".into());
    press(&mut rt, "bg-show-bc123456");
    assert!(!rt.state.conversations.contains_key("mate"));
    rt.state.background_runs.runs[0].brought_in = Some("mission_back".into());
    redraw(&mut rt);
    press(&mut rt, "bg-show-bc123456");
    assert_eq!(rt.state.conversations.get("mate").and_then(|c| c.conversation_id.as_deref()), Some("mission_back"));
}

#[test]
fn a_refused_open_reports_the_failure_and_never_turns_into_a_resumed_or_stopped_run() {
    // App.tsx:11222 and main/index.ts:6127: leave the run unchanged on host or policy refusal.
    test_policy(serde_json::json!({}));
    let current = sample(ID, BackgroundState::Blocked);
    let mut rt = pane(vec![current.clone()], |s| s.demo = true);
    press(&mut rt, "bg-open-ad39859a");
    assert_eq!(
        rt.state.background_runs.note.as_ref().unwrap().text,
        "Claude Code could not be opened. The turn goes on as it was.",
    );
    assert_eq!(rt.state.background_runs.runs, vec![current.clone()]);
    assert!(rt.state.background_runs.last_opened_id.is_none());
    assert!(rt.state.background_runs.last_stopped_id.is_none());

    test_policy(serde_json::json!({"accounts": false}));
    let mut rt = pane(vec![current.clone()], |s| {
        s.background_runs.terminal_fixture = Some(Vec::new());
    });
    press(&mut rt, "bg-open-ad39859a");
    assert!(rt.state.background_runs.terminal_fixture.as_ref().unwrap().is_empty());
    assert_eq!(rt.state.background_runs.runs, vec![current]);
    assert!(rt.state.background_runs.note.as_ref().is_some_and(|n| !n.set_up));
    locust_core::org_policy::use_policy_on_this_thread(None);
}
