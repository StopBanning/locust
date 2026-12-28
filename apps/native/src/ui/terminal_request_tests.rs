//! Open in terminal from the window goes through Electron's `terminalRequestFor` (`runtime_terminal::terminal_request_for`):
//! a running conversation is refused first, in Electron's words, and a conversation the ledger does not hold is refused
//! as one (main/a-conversation-opens-in-its-own-terminal.test.ts, "which conversation, and where").
use super::*;

/// Wren's conversation on Claude Code, finished or still running, whose ledger tip is `tip`.
fn conversation(tip: &str, running: bool) -> State {
    let mut s = State::default();
    let header = Teammate { id: "tm".into(), name: "Wren".into(), role: "Custom".into(), model: None, runtime: Some("claude".into()), folder: None, runs_in: "ask".into(), account: None, busy: running };
    s.teammates.push(header.clone());
    s.conversations.insert("tm".into(), Default::default());
    if running {
        s.opening_teammate = Some("tm".into());
    }
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header,
        conversation: Conversation { conversation_id: Some(tip.into()), turns: Vec::new() },
        items: Vec::new(),
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot {
            tip: tip.into(),
            turn_metas: vec![ledger::Metadata { mission_id: tip.into(), runtime: "claude".into(), model: "opus".into(), ..Default::default() }],
            ..Default::default()
        },
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    s
}

#[test]
fn opening_a_running_conversation_in_a_terminal_is_refused_and_says_why() {
    let mut s = conversation("mission_running", true);
    open_in_terminal(&mut s, &mut Tx::default());
    wait_resume(&mut s);
    assert_eq!(
        s.row_notices.terminal_error(),
        Some("This conversation is still running. Open it in a terminal once the run finishes: two programs on one session at once would talk over each other.")
    );
}

#[test]
fn opening_a_conversation_the_ledger_does_not_hold_is_refused_as_one() {
    let mut s = conversation("mission_nowhere_0000", false);
    open_in_terminal(&mut s, &mut Tx::default());
    wait_resume(&mut s);
    assert_eq!(s.row_notices.terminal_error(), Some("That conversation is not in the ledger."));
}

fn wait_resume(s: &mut State) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !s.terminal.resume_jobs.is_empty() {
        assert!(std::time::Instant::now() < deadline, "the resume did not answer");
        poll_resume(s, &mut Tx::default());
        std::thread::yield_now();
    }
}

fn notice_window() -> rune::Runtime<State> {
    let mut s = conversation("mission_notice", false);
    s.ledger.as_mut().unwrap().items = vec![
        ledger::Item::User("Fixture question".into()),
        ledger::Item::Assistant { item_id: "answer".into(), text: "Fixture answer".into(), r#final: true },
    ];
    let mut rt = rune::Runtime::new(s, crate::view, (1400.0, 900.0), rune::Env::new(true, 1.0));
    rt.poll = Some(crate::row_notices::poll);
    for _ in 0..10 { rt.frame(0.05); }
    rt
}

fn press_notice(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} not drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn open_terminal_offer(rt: &mut rune::Runtime<State>, answer: Result<(), String>) {
    rt.update(|s, _| s.terminal.test_resume = Some(answer));
    press_notice(rt, "thread-header-more");
    rt.frame(0.1);
    let offer = rt.elements().into_iter().find(|e| e.role == "menuitem" && e.label.as_deref().is_some_and(|label| label.starts_with("Open in terminal"))).expect("the real header offers its terminal");
    press_notice(rt, &offer.key.unwrap());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !rt.state.terminal.resume_jobs.is_empty() {
        assert!(std::time::Instant::now() < deadline, "the resume did not answer");
        rt.update_if(|s, tx| poll_resume(s, tx));
        rt.frame(0.0);
        std::thread::yield_now();
    }
    rt.frame(0.0);
}

fn has_notice(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

// App.tsx:7995–7998 and 8053–8068 — a terminal result answers a press for
// four seconds when opened, eight when refused. It never clears another note.
#[test]
fn job209_terminal_open_receipts_expire_on_their_own_clock() {
    let _isolate = native::hooks::no_saved_rules();
    let mut rt = notice_window();
    const OPENED: &str = "Opened in Terminal. What you do there comes back here when you return.";
    open_terminal_offer(&mut rt, Ok(()));
    assert!(has_notice(&rt, OPENED), "success shown from the real terminal menu");
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("row-action-notice") && e.role == "status"));
    rt.frame(3.999);
    assert!(has_notice(&rt, OPENED));
    rt.frame(0.002);
    assert!(!has_notice(&rt, OPENED), "a success notice goes away at four seconds");
    rt.update(|s, _| { s.status = "Another status".into(); s.status_tone = StatusTone::Amber; s.composer_note = Some("Another composer note".into()); });
    open_terminal_offer(&mut rt, Err("That conversation is not in the ledger.".into()));
    assert!(has_notice(&rt, "That conversation is not in the ledger."));
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("terminal-open-error") && e.role == "alert"));
    rt.frame(7.999);
    assert!(has_notice(&rt, "That conversation is not in the ledger."));
    rt.frame(0.002);
    assert!(!has_notice(&rt, "That conversation is not in the ledger."), "a refusal goes away at eight seconds");
    assert!(has_notice(&rt, "Another status"));
    assert!(has_notice(&rt, "Another composer note"));
}

// App.tsx:1062,7995–7998,8053–8058,10746–10756 — Assign and terminal
// receipts share the workroom's notice lane but never each other's deadline.
#[test]
fn job209_assignment_notice_expires_without_erasing_a_terminal_refusal() {
    let _isolate = native::hooks::no_saved_rules();
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let scratch = Scratch(std::env::temp_dir().join(format!("locust-row-notices-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(scratch.0.join("electron")).unwrap();
    let store = crate::store::Store::new(scratch.0.join("native"), scratch.0.join("electron")).unwrap();
    store.save_json("teammates.json", &serde_json::json!({
        "schemaVersion": 1, "teammates": [{"teammateId":"tm_next","name":"Fixture Mate"}], "missionOwners":{}, "settings":{}
    })).unwrap();

    let mut rt = notice_window();
    const REFUSED: &str = "That conversation is not in the ledger.";
    const MOVED: &str = "Moved to Fixture Mate.";
    open_terminal_offer(&mut rt, Err(REFUSED.into()));
    rt.frame(1.0);
    rt.update(|s, _| {
        s.data = Some(store.clone());
        s.teammates.push(Teammate { id:"tm_next".into(), name:"Fixture Mate".into(), role:"Custom".into(), runtime:Some("claude".into()), model:None, folder:None, runs_in:"ask".into(), account:None, busy:false });
        s.recent.push(ConversationRow {
            id:"mission_notice".into(), teammate:"Wren".into(), title:"Fixture question".into(),
            started_by:"the person".into(), state:"completed".into(), updated:"2026-09-04T21:47:00Z".into(),
        });
        s.row_menu = Some(crate::context_menu::conversation_menu(s, "mission_notice", "Fixture question", (100.0, 100.0)));
    });
    rt.frame(0.0);
    // The menu is laid out afresh when it first appears. This witness uses
    // its real keyboard path (ContextMenu.tsx:264–302) rather than clicking
    // a row while the menu's first placement is still settling.
    rt.settle_all();
    rt.frame(0.0);
    rt.update(|_, tx| tx.focus_key("row-menu-item-assign-to"));
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("row-menu-item-assign-to") && e.focused && e.focusable));
    rt.key(rune::Key::Right.into());
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.find("row-menu-sub-item-fixture-mate").is_some(), "the real Assign submenu opened");
    rt.key(rune::Key::End.into());
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("row-menu-sub-item-fixture-mate") && e.focused));
    rt.key(rune::Key::Enter.into());
    rt.frame(0.0);
    rt.frame(0.0);
    assert_eq!(locust_core::people::mission_owners(&store).unwrap().get("mission_notice").map(String::as_str), Some("tm_next"), "the real Assign action succeeded");
    assert!(has_notice(&rt, MOVED));
    assert!(has_notice(&rt, REFUSED));
    // These belong to the whole window, not to the conversation acted on.
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Missions));
    rt.frame(0.0);
    assert!(has_notice(&rt, MOVED) && has_notice(&rt, REFUSED));
    rt.frame(3.999);
    assert!(has_notice(&rt, MOVED) && has_notice(&rt, REFUSED));
    rt.frame(0.002);
    assert!(!has_notice(&rt, MOVED));
    assert!(has_notice(&rt, REFUSED), "the green notice's deadline cannot clear the amber one");
    rt.frame(3.0);
    assert!(!has_notice(&rt, REFUSED));
}

// App.tsx:8059–8069: the native terminal launcher answers asynchronously;
// its refusal is drawn by App, not stuck on the workroom's event handler.
#[test]
fn job211_resume_is_off_window_and_wakes_its_own_notice() {
    use std::sync::{Arc, Mutex, mpsc};
    let _isolate = native::hooks::no_saved_rules();
    let here = std::thread::current().id();
    let (started, observed) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    let (wake, woke) = mpsc::channel();
    let mut rt = notice_window();
    rt.state.demo = true;
    rt.state.browser.initialized = true;
    rt.state.review_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    rt.state.terminal.test_resume_work = Some(Arc::new(move |id| {
        let thread = std::thread::current().id();
        started.send((id.to_owned(), thread)).unwrap();
        if thread == here { return Err("It waited on the window.".into()); }
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        Err("That conversation is not in the ledger.".into())
    }));
    let offer = |rt: &mut rune::Runtime<State>| {
        press_notice(rt, "thread-header-more");
        rt.frame(0.1);
        let offer = rt.elements().into_iter().find(|e| e.role == "menuitem" && e.label.as_deref().is_some_and(|label| label.starts_with("Open in terminal"))).unwrap();
        press_notice(rt, &offer.key.unwrap());
    };
    offer(&mut rt);
    let (id, worker) = observed.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(id, "mission_notice");
    assert_ne!(worker, here);
    offer(&mut rt);
    assert!(observed.try_recv().is_err(), "same mission has one outstanding opener");
    press_notice(&mut rt, "composer");
    rt.key(rune::Key::Text("still typing".into()).into());
    rt.frame(0.02);
    assert_eq!(rt.state.draft.text, "still typing");
    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("the terminal answer wakes the window");
    rt.update_if(|s, tx| crate::poll_data(s, 0.3, tx));
    rt.frame(0.02);
    assert!(has_notice(&rt, "That conversation is not in the ledger."));
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("terminal-open-error") && e.role == "alert"));
}

// App.tsx:8477–8504: the command row appears before the host answers;
// the actual composer can type while the host decides. A refusal belongs to
// that command's output and must not erase words typed meanwhile.
#[test]
fn job211_bang_start_keeps_the_box_alive_and_wakes_the_command_result() {
    use std::sync::{Arc, Mutex, mpsc};
    let _isolate = native::hooks::no_saved_rules();
    let here = std::thread::current().id();
    let (started, observed) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    let (wake, woke) = mpsc::channel();
    let mut rt = notice_window();
    rt.state.demo = false;
    rt.state.browser.initialized = true;
    rt.state.review_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    rt.state.terminal.test_bang = Some(Arc::new(move |command, context| {
        let thread = std::thread::current().id();
        started.send((command.to_owned(), context.mission_id.clone(), thread)).unwrap();
        if thread == here { return Err("It waited on the window.".into()); }
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        Err("That command could not be started. Nothing was run.".into())
    }));
    press_notice(&mut rt, "composer");
    rt.paste("!echo fixture");
    rt.frame(0.02);
    rt.key(rune::Key::Enter.into());
    rt.frame(0.02);
    let (words, mission, worker) = observed.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(words, "echo fixture");
    assert_eq!(mission.as_deref(), Some("mission_notice"));
    assert_ne!(worker, here);
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("command-status-0") && e.text.as_deref() == Some("Running")));
    assert!(rt.state.draft.text.is_empty());
    rt.key(rune::Key::Enter.into());
    rt.frame(0.02);
    assert!(observed.try_recv().is_err());
    press_notice(&mut rt, "composer");
    rt.key(rune::Key::Text("still typing".into()).into());
    rt.frame(0.02);
    assert_eq!(rt.state.draft.text, "still typing");
    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("the command answer wakes the window");
    rt.state.demo = true; // the command has already been admitted; avoid unrelated host discovery.
    rt.update_if(|s, tx| crate::poll_data(s, 0.3, tx));
    rt.frame(0.02);
    assert!(has_notice(&rt, "That command could not be started. Nothing was run."));
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("command-status-0") && e.text.as_deref() == Some("Exit 1")));
    assert_eq!(rt.state.draft.text, "still typing");
}
