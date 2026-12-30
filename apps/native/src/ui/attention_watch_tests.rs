//! The window's half of Electron's `attention-reader.test.ts` and `a-waiting-notification-opens-its-conversation.test.ts`:
//! what `poll` shows for a card or a turn that ended is named for the turn's owner in the roster and for its
//! conversation as the sidebar titles it, and opens that turn.
use super::*;
use serde_json::json;

struct Gone(std::path::PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mate(id: &str, name: &str) -> crate::Teammate {
    crate::Teammate { id: id.into(), name: name.into(), role: "Custom".into(), model: None, runtime: Some("codex".into()), folder: None, runs_in: "ask".into(), account: None, busy: false }
}

/// A window on the native engine whose team file names each turn's owner and its conversation's title.
fn window(label: &str) -> (State, Gone) {
    // One folder per window: the finish tests all ask for "finish", and tests of one binary run side by side.
    static WINDOWS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = WINDOWS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("locust-attention-watch-{label}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    store
        .save_json(
            "teammates.json",
            &json!({"schemaVersion": 1, "teammates": [], "missionOwners": {"approval": "tm_sage", "question": "tm_wren"}, "missionTitles": {"approval": "Check storage", "question": "Choose storage"}, "settings": {}}),
        )
        .unwrap();
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.data = Some(store);
    s.teammates = vec![mate("tm_sage", "Sage"), mate("tm_wren", "Wren")];
    (s, Gone(root))
}

// case: names the teammate and conversation and opens exactly the card that raised it
#[test]
fn names_the_teammate_and_conversation_and_opens_exactly_the_card_that_raised_it() {
    let (mut s, _gone) = window("card");
    s.demo = true;
    s.recent = [
        ("approval", "Check storage", "Sage"),
        ("question", "Choose storage", "Wren"),
    ].map(|(id, title, teammate)| ConversationRow {
        id: id.into(), title: title.into(), teammate: teammate.into(),
        state: "completed".into(), started_by: "native".into(), updated: "2026-11-10T08:00:00Z".into(),
    }).into();
    let card = locust_core::approval::Request {
        approval_id: "ap_1".into(),
        mission_id: "approval".into(),
        runtime: "codex".into(),
        kind: locust_core::approval::Kind::Command,
        summary: "Run a command".into(),
        detail: String::new(),
        cwd: None,
        requested_at: String::new(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        claude_input: None,
        skippable: false,
        answer_in: None,
        questions: Vec::new(),
    };
    let question = turn("question", vec![
        said("<locust-ask>\nWhich database?\n- SQLite :: local\n- Postgres :: server\n</locust-ask>"),
        end("run.completed", None),
    ]);
    let mut shown = Shown::new();
    assert!(say_ended(&s, "question", &question, true, &mut recorder(&mut shown)));
    say_card(&mut s, &card, true, &mut recorder(&mut shown));
    assert_eq!(shown.iter().map(|(title, _, _)| title.as_str()).collect::<Vec<_>>(), [
        "Wren is asking you something · Choose storage", "Sage needs your approval · Check storage",
    ]);
    let mut rt = rune::Runtime::new(s, |_, _| el(), (600.0, 400.0), rune::Env::new(true, 1.0));
    for ((_, _, opens), (teammate, expected)) in shown.into_iter().zip([("tm_wren", "question"), ("tm_sage", "approval")]) {
        rt.update(|s, tx| assert!(crate::open_pressed_notification(s, tx, opens)));
        assert_eq!(rt.state.conversations[teammate].conversation_id.as_deref(), Some(expected));
    }
}

// case: a decision card in a completed reply is a question from the teammate
#[test]
fn a_decision_card_in_a_completed_reply_is_a_question_from_the_teammate() {
    let (s, _gone) = window("ended");
    let ask = "I can do this two ways.\n<locust-ask>\nWhich database?\n- Postgres :: what we run today\n- SQLite :: no server\n</locust-ask>";
    let turn = native::TurnRecords {
        path: std::path::PathBuf::new(),
        metadata: json!({"missionId": "question", "runtime": "claude"}),
        events: vec![
            json!({"type": "message.delta", "sourceAdapter": "claude", "payload": {"itemId": "m1", "operation": "append", "text": ask, "final": true}}),
            json!({"type": "run.completed", "sourceAdapter": "claude", "payload": {}}),
        ],
        checkpoints: 0,
        incomplete: false,
    };
    let notice = ended_turn_notice(&s, "question", &turn).unwrap();
    assert_eq!(
        (notice.title.as_str(), notice.body.as_str(), notice.opens.as_deref()),
        ("Wren is asking you something · Choose storage", "Which database? · the run waits for your answer.", Some("question"))
    );
}

fn card(id: &str, mission: &str) -> locust_core::approval::Request {
    locust_core::approval::Request {
        approval_id: id.into(),
        mission_id: mission.into(),
        runtime: "codex".into(),
        kind: locust_core::approval::Kind::FileChange,
        summary: "Change 2 files".into(),
        detail: String::new(),
        cwd: None,
        requested_at: String::new(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        claude_input: None,
        skippable: false,
        answer_in: None,
        questions: Vec::new(),
    }
}
type Shown = Vec<(String, String, Option<String>)>;
fn recorder(shown: &mut Shown) -> impl FnMut(&str, &str, Option<&str>) + '_ {
    |t: &str, b: &str, o: Option<&str>| shown.push((t.to_owned(), b.to_owned(), o.map(str::to_owned)))
}
fn turn(id: &str, events: Vec<serde_json::Value>) -> native::TurnRecords {
    native::TurnRecords {
        path: std::path::PathBuf::new(),
        metadata: json!({"missionId": id, "runtime": "claude"}),
        events,
        checkpoints: 0,
        incomplete: false,
    }
}

// case: when an approval earns a notification > shows the notification and brings the window forward on click
#[test]
fn shows_the_notification_and_brings_the_window_forward_on_click() {
    let (mut s, _gone) = window("click");
    let mut shown = Shown::new();
    say_card(&mut s, &card("ap_1", "approval"), true, &mut recorder(&mut shown));
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].0, "Sage needs your approval · Check storage");
    // The click: macOS brings Locust forward, and the window opens the card's own conversation.
    assert_eq!(shown[0].2.as_deref(), Some("approval"));
    // A card is said once, however many polls see it waiting.
    say_card(&mut s, &card("ap_1", "approval"), true, &mut recorder(&mut shown));
    assert_eq!(shown.len(), 1);
}

// case: when an approval earns a notification > stays quiet while the window has attention
#[test]
fn stays_quiet_while_the_window_has_attention() {
    let (mut s, _gone) = window("quiet");
    let mut shown = Shown::new();
    say_card(&mut s, &card("ap_2", "approval"), false, &mut recorder(&mut shown));
    assert!(shown.is_empty());
    // Seen while in front is not said later either: the person saw the card in the window.
    say_card(&mut s, &card("ap_2", "approval"), true, &mut recorder(&mut shown));
    assert!(shown.is_empty());
}

// case: the two other ways a run ends waiting for a person > both are shown at once when the window is elsewhere, and not at all when it has attention
#[test]
fn both_are_shown_at_once_when_the_window_is_elsewhere_and_not_at_all_when_it_has_attention() {
    let (s, _gone) = window("both");
    let ask = "Two ways.\n<locust-ask>\nWhich database?\n- Postgres :: today\n- SQLite :: no server\n</locust-ask>";
    let asked = turn("question", vec![
        json!({"type": "message.delta", "sourceAdapter": "claude", "payload": {"itemId": "m1", "operation": "append", "text": ask, "final": true}}),
        json!({"type": "run.completed", "sourceAdapter": "claude", "payload": {}}),
    ]);
    let limited = turn("question", vec![json!({"type": "route.limit_detected", "sourceAdapter": "claude", "payload": {"kind": "quota-exhausted"}})]);
    let mut shown = Shown::new();
    assert!(say_ended(&s, "question", &asked, true, &mut recorder(&mut shown)), "a question replaces its finish");
    assert!(say_ended(&s, "question", &limited, true, &mut recorder(&mut shown)), "a limit is said instead of the finish");
    let titles: Vec<&str> = shown.iter().map(|(t, _, _)| t.as_str()).collect();
    assert_eq!(titles, ["Wren is asking you something · Choose storage", "Wren hit the Claude Code limit"]);
    let before = shown.len();
    say_ended(&s, "question", &asked, false, &mut recorder(&mut shown));
    assert!(say_ended(&s, "question", &limited, false, &mut recorder(&mut shown)), "still a limit: no finish toast either");
    assert_eq!(shown.len(), before);
}

// case: a finished run, told once > says nothing while the person is looking at the window
#[test]
fn says_nothing_while_the_person_is_looking_at_the_window() {
    let (mut s, _gone) = window("looking");
    let now = std::time::Instant::now();
    s.finishes = vec![("Wren finished".into(), "Done.".into())];
    s.finish_ids = vec!["m1".into()];
    s.finishes_due = Some(now);
    let mut shown = Shown::new();
    say_finishes(&mut s, now, false, &mut recorder(&mut shown));
    assert!(shown.is_empty());
    assert!(s.finishes.is_empty() && s.finishes_due.is_none(), "let go, not said when the person looks away");
    // Elsewhere, and only once due: the burst is one toast, and a click opens the newest.
    s.finishes = vec![("Wren finished".into(), "Moved the port. · took 4 min".into()), ("Juno stopped".into(), "Not signed in. · after 2 min".into())];
    s.finish_ids = vec!["m1".into(), "m2".into()];
    s.finishes_due = Some(now + std::time::Duration::from_millis(locust_core::attention::FINISH_WINDOW_MS));
    say_finishes(&mut s, now, true, &mut recorder(&mut shown));
    assert!(shown.is_empty(), "not before its four seconds");
    say_finishes(&mut s, now + std::time::Duration::from_millis(locust_core::attention::FINISH_WINDOW_MS), true, &mut recorder(&mut shown));
    assert_eq!(shown, vec![("2 teammates are done".to_owned(), "Wren finished: Moved the port. · took 4 min\nJuno stopped: Not signed in. · after 2 min".to_owned(), Some("m2".to_owned()))]);
}

// ---- "Wren finished" in the window: what poll_ended gathers from a turn's record (finishedToast.test.ts) ----

fn ago(minutes: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::minutes(minutes)).to_rfc3339()
}
fn said(text: &str) -> serde_json::Value {
    json!({"type": "message.delta", "payload": {"itemId": "m", "operation": "replace", "text": text, "final": true}})
}
/// One turn, `question` (Wren's), that was running at the last look and now has this record. The finishes the window
/// gathered, and whether the record was read at all.
fn gathered(metadata: serde_json::Value, events: Vec<serde_json::Value>, was_running: bool) -> (Vec<(String, String)>, bool) {
    let (mut s, _gone) = window("finish");
    if was_running {
        s.live_turns.insert("question".into());
    }
    let read = std::cell::Cell::new(false);
    let mut shown = Shown::new();
    poll_ended(&mut s, Default::default(), true, &mut recorder(&mut shown), |id| {
        read.set(true);
        Some(native::TurnRecords { path: std::path::PathBuf::new(), metadata: metadata.clone(), events: events.clone(), checkpoints: 0, incomplete: false }).filter(|_| id == "question")
    });
    (s.finishes, read.get())
}
fn meta(created: Option<String>, started_by: serde_json::Value) -> serde_json::Value {
    let mut m = json!({"missionId": "question", "runtime": "claude", "startedBy": started_by});
    if let Some(created) = created {
        m["createdAt"] = json!(created);
    }
    m
}
fn end(kind: &str, message: Option<&str>) -> serde_json::Value {
    json!({"type": kind, "payload": message.map(|m| json!({"message": m})).unwrap_or(json!({}))})
}

// case: carries a recorded decision destination and the chosen conversation name into attention
#[test]
fn a_completed_decision_tells_you_where_to_answer_instead_of_saying_finished() {
    let (mut s, _gone) = window("completion");
    s.live_turns.insert("question".into());
    let mut shown = Shown::new();
    let records = |id: &str| {
        assert_eq!(id, "question");
        Some(native::TurnRecords {
            path: std::path::PathBuf::new(),
            metadata: meta(Some(ago(4)), serde_json::Value::Null),
            events: vec![
                said("<locust-ask>\nWhich database?\n- SQLite :: local\n- Postgres :: server\n</locust-ask>"),
                end("run.completed", None),
            ],
            checkpoints: 0,
            incomplete: false,
        })
    };
    poll_ended(&mut s, Default::default(), true, &mut recorder(&mut shown), records);
    assert_eq!(shown, vec![(
        "Wren is asking you something · Choose storage".to_owned(),
        "Which database? · the run waits for your answer.".to_owned(),
        Some("question".to_owned()),
    )]);
    assert!(s.finishes.is_empty() && s.finishes_due.is_none(), "there was no regular finish to tell");
}

// case: says who finished, the first line of what they said, and how long it took
#[test]
fn a_turn_the_person_started_that_ran_four_minutes_is_gathered_as_wren_finished_with_its_first_line() {
    let (finishes, _) = gathered(
        meta(Some(ago(4)), serde_json::Value::Null),
        vec![said("Moved the port to 3001.\nAll 12 tests pass."), end("run.completed", None)],
        true,
    );
    assert_eq!(finishes, vec![("Wren finished".to_owned(), "Moved the port to 3001. · took 4 min".to_owned())]);
}

// case: says a failed run stopped, and why, in its own first line
#[test]
fn a_failed_turn_is_gathered_as_wren_stopped_with_the_first_line_of_why() {
    let (finishes, _) = gathered(
        meta(Some(ago(4)), serde_json::Value::Null),
        vec![end("run.failed", Some("Copilot CLI is not signed in.\nRun copilot login."))],
        true,
    );
    assert_eq!(finishes, vec![("Wren stopped".to_owned(), "Copilot CLI is not signed in. · after 4 min".to_owned())]);
}

// case: stays quiet for a stop the person pressed, and for anything not theirs or not new
#[test]
fn a_stop_a_rooms_or_relays_turn_one_with_no_start_time_and_a_restored_run_are_not_gathered() {
    let talked = vec![said("Moved the port."), end("run.completed", None)];
    // The stop the person pressed.
    assert!(gathered(meta(Some(ago(4)), serde_json::Value::Null), vec![said("Half."), end("run.cancelled", None)], true).0.is_empty());
    // A room member's turn (the room gathers its own toasts) and another app's relayed one.
    assert!(gathered(meta(Some(ago(4)), json!({"kind": "room", "roomId": "r", "postId": "p"})), talked.clone(), true).0.is_empty());
    assert!(gathered(meta(Some(ago(4)), json!({"kind": "relay"})), talked.clone(), true).0.is_empty());
    // No start time reads as 0 ms, and a reply the person was likely watching arrive is under the minute.
    assert!(gathered(meta(None, serde_json::Value::Null), talked.clone(), true).0.is_empty());
    assert!(gathered(meta(Some(ago(0)), serde_json::Value::Null), talked.clone(), true).0.is_empty());
    // A run restored from the records was never one this process ran: its record is not even read.
    let (finishes, read) = gathered(meta(Some(ago(4)), serde_json::Value::Null), talked.clone(), false);
    assert!(finishes.is_empty() && !read, "a restored run is not told as a finish");
    // And the clean control: the same turn, run here, is gathered.
    assert_eq!(gathered(meta(Some(ago(4)), serde_json::Value::Null), talked, true).0.len(), 1);
}

// case: gathers finishes that land together into one toast, and a click opens the newest / one finish is said as itself
// (attention.test.ts: the first finish starts the burst's one four-second timer; nothing is shown before it runs)
#[test]
fn a_turn_that_ends_is_gathered_once_and_said_as_itself_when_its_four_seconds_are_up() {
    let (mut s, _gone) = window("burst");
    let record = |id: &str| {
        Some(native::TurnRecords {
            path: std::path::PathBuf::new(),
            metadata: meta(Some(ago(4)), serde_json::Value::Null),
            events: vec![said("Moved the port to 3001.\nAll 12 tests pass."), end("run.completed", None)],
            checkpoints: 0,
            incomplete: false,
        })
        .filter(|_| id == "question")
    };
    let running: std::collections::HashSet<String> = ["question".to_owned()].into();
    let mut shown = Shown::new();
    // It is running at one look: nothing has ended.
    poll_ended(&mut s, running, true, &mut recorder(&mut shown), &record);
    assert!(s.finishes.is_empty());
    // At the next it is gone: its finish is gathered, and not said yet.
    poll_ended(&mut s, Default::default(), true, &mut recorder(&mut shown), &record);
    assert_eq!(s.finishes, vec![("Wren finished".to_owned(), "Moved the port to 3001. · took 4 min".to_owned())]);
    // A turn that ended is not read again at every look after.
    poll_ended(&mut s, Default::default(), true, &mut recorder(&mut shown), &record);
    assert_eq!(s.finishes.len(), 1, "told once");
    let looked = std::time::Instant::now();
    say_finishes(&mut s, looked, true, &mut recorder(&mut shown));
    assert!(shown.is_empty(), "the toast waits for the burst's four seconds");
    say_finishes(&mut s, looked + std::time::Duration::from_millis(locust_core::attention::FINISH_WINDOW_MS), true, &mut recorder(&mut shown));
    assert_eq!(shown, vec![("Wren finished".to_owned(), "Moved the port to 3001. · took 4 min".to_owned(), Some("question".to_owned()))]);
}

/// main/index.ts:2733–2740 and attention-reader.ts:40–78: first wait for
/// carry-on's decision, then read the actual ending outside the renderer.
/// A second ending while the first read is held stays in its own order.
#[test]
fn job211_held_end_reads_keep_the_window_responsive_and_never_invent_an_end() {
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;
    let (mut s, _gone) = window("held-ending");
    s.window_focused = false;
    s.browser.initialized = true;
    s.engine_presentation_poll = true;
    let present = |running: &[&str]| {
        let mut result = locust_core::engine_api::PresentationReads::default();
        result.running = running.iter().map(|id| id.to_string()).collect();
        result.end_attention = Some((vec![], vec![]));
        Arc::new(result)
    };
    s.engine_presentation_known = true;
    s.engine_presentation = Some(present(&["question", "approval"]));
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    let header = s.teammates[0].clone();
    s.ledger = Some(LedgerPane {
        header,
        conversation: Conversation { conversation_id: Some("question".into()), ..Default::default() },
        items: vec![ledger::Item::User("Question in the thread".into())],
        dir: std::env::temp_dir(), worker: None,
        snapshot: ledger::Snapshot { tip: "question".into(), ..Default::default() },
        cold_tip: None, due: f64::INFINITY, loading: false, after_tip: None,
        after_tip_deadline: None, backoff: 0.0,
    });
    let (called, calls) = mpsc::channel();
    let (released, release) = mpsc::channel();
    let release = Arc::new(Mutex::new(release));
    s.attention_reads.test_read = Some(Arc::new(move |id| {
        called.send(id.to_owned()).unwrap();
        release.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        Some(turn(if id == "wrong" { "question" } else { id }, vec![
            said("<locust-ask>\nWhich database?\n- SQLite :: local\n- Postgres :: server\n</locust-ask>"),
            end("run.completed", None),
        ]))
    }));
    let shown = Arc::new(Mutex::new(Shown::new()));
    let notices = shown.clone();
    s.attention_reads.test_notify = Some(Arc::new(move |title, body, opens| {
        notices.lock().unwrap().push((title.to_owned(), body.to_owned(), opens.map(str::to_owned)));
    }));
    let (wake, woke) = mpsc::channel();
    set_waker(&s, Arc::new(move || { let _ = wake.send(()); }));
    let mut rt = rune::Runtime::new(s, crate::view, (1440.0, 1300.0), rune::Env::new(true, 1.0));
    rt.set_system_reduced_motion(true);
    rt.poll = Some(|s, _, _| poll(s));
    rt.frame(0.0);
    rt.update(|s, _| s.engine_presentation = Some(present(&["approval"])));
    rt.frame(0.0);
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "question");
    rt.update(|s, _| s.engine_presentation = Some(present(&[])));
    rt.frame(0.0);
    let (x, y) = rt.find("composer").expect("the window still draws its real input");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.key(rune::Key::Text("While the ledger is held".into()).into());
    rt.frame(0.0);
    assert_eq!(rt.state.draft.text, "While the ledger is held");
    assert!(calls.try_recv().is_err(), "new ending waits behind the old read");
    assert!(shown.lock().unwrap().is_empty());
    assert!(woke.try_recv().is_err());
    // A missing engine answer is not permission to show the now-read ending.
    rt.update(|s, _| s.engine_presentation_known = false);
    rt.frame(0.0);
    released.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    assert!(shown.lock().unwrap().is_empty());
    assert!(calls.try_recv().is_err());
    rt.update(|s, _| s.engine_presentation_known = true);
    rt.frame(0.0);
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "approval", "the exact first mission was read only once");
    {
        let shown = shown.lock().unwrap();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].0, "Wren is asking you something · Choose storage");
        assert_eq!(shown[0].2.as_deref(), Some("question"));
    }
    released.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    {
        let shown = shown.lock().unwrap();
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[1].0, "Sage is asking you something · Check storage");
        assert_eq!(shown[1].2.as_deref(), Some("approval"));
    }
    for _ in 0..3 { rt.frame(0.0); }
    assert!(calls.try_recv().is_err());
    assert_eq!(shown.lock().unwrap().len(), 2);
    // A file bearing another mission's metadata is not this ending, even
    // if the same valid decision words happen to be in it.
    rt.update(|s, _| s.engine_presentation = Some(present(&["wrong"])));
    rt.frame(0.0);
    rt.update(|s, _| s.engine_presentation = Some(present(&[])));
    rt.frame(0.0);
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "wrong");
    released.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    assert_eq!(shown.lock().unwrap().len(), 2, "a mismatched ledger cannot say another mission ended");
}

/// Only a turn that completed shows its agent works: one that failed or was stopped leaves the agent list as it was.
#[test]
fn only_a_completed_turn_marks_its_agent_ready() {
    for (last, ready) in [("run.completed", true), ("run.failed", false), ("run.cancelled", false)] {
        let mut s = State::default();
        s.settings_panel.agents = Some(vec![locust_core::agents::pending_found("claude", "Claude Code")]);
        let turn = || native::TurnRecords {
            path: std::path::PathBuf::new(),
            metadata: json!({"missionId": "ended", "runtime": "claude", "resolvedRouteId": "claude-account:default"}),
            events: vec![json!({"type": "run.started", "payload": {}}), json!({"type": last, "payload": {}})],
            checkpoints: 0,
            incomplete: false,
        };
        let ended = classify_end("ended".into(), chrono::Utc::now(), None, &[], &|_| Some(turn()));
        land_words(&mut s, ended, false, &mut |_, _, _| {});
        assert_eq!(s.settings_panel.agents.as_ref().unwrap()[0].ready, ready, "{last}");
    }
}
