//! TerminalPanel.tsx's creation and clipboard receipts through the real controls.
use super::*;
use std::sync::{Arc, mpsc};

fn draw(s: &State, _: &mut Cx<State>) -> El {
    let p = Palette::new(true);
    col().w_full().h_full().child(toggle(s, &p))
        .children(s.terminal.open.then(|| view_in(s, &p, Some(1215.0))))
}

fn render(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, draw, (1215.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} in terminal window"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn says(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|entry| entry.text.as_deref() == Some(words))
}

fn alert(rt: &rune::Runtime<State>, words: &str) -> bool {
    rt.elements().iter().any(|entry| entry.role == "alert" && entry.text.as_deref() == Some(words))
}

fn disabled(rt: &rune::Runtime<State>, key: &str) -> bool {
    fn find<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if node["key"] == key { return Some(node); }
        node["children"].as_array()?.iter().find_map(|child| find(child, key))
    }
    find(&rt.accessibility_json(), key).and_then(|node| node["states"].as_array())
        .is_some_and(|states| states.iter().any(|state| state == "disabled"))
}

fn fake_shells() -> Vec<Shell> {
    [("login", "Login shell"), ("other", "Other shell")].into_iter().map(|(id, name)| Shell {
        id: id.into(), name: name.into(), file: "/not-used-by-the-test-host".into(), args: vec![],
    }).collect()
}

fn set_waker(s: &mut State) -> mpsc::Receiver<()> {
    let (wake, ready) = mpsc::channel();
    s.review_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    ready
}

fn receive(rt: &mut rune::Runtime<State>, ready: &mpsc::Receiver<()>) {
    ready.recv_timeout(Duration::from_secs(3)).expect("TerminalPanel worker did not wake the window");
    rt.update(|s, _| { assert!(poll(s), "the terminal's landed reply needs a redraw"); });
    rt.frame(0.016);
}

// On Windows finding the shells starts reg.exe, so a panel that is only being drawn must not ask again and again.
#[test]
fn drawing_the_panel_asks_for_the_computers_shells_once() {
    let mut s = State::default();
    s.terminal.open = true;
    let before = SHELL_LISTS.with(std::cell::Cell::get);
    let mut rt = render(s);
    for _ in 0..5 {
        rt.update(|s, _| s.terminal.error = Some(format!("{:?}", s.terminal.error.as_deref().map(str::len))));
        rt.frame(0.016);
    }
    assert_eq!(SHELL_LISTS.with(std::cell::Cell::get) - before, 1);
    assert!(rt.find("terminal-new").is_some());
    // Nor is it asked again by the first press of +, on the frame.
    let ready = set_waker(&mut rt.state);
    rt.state.terminal.test_open = Some(Arc::new(|_, _| Err("Refused for the test.".into())));
    press(&mut rt, "terminal-new");
    assert_eq!(SHELL_LISTS.with(std::cell::Cell::get) - before, 1);
    receive(&mut rt, &ready);
}

// case: TerminalPanel.tsx:41–54,69,76–81,98: the first request opens on a worker, keeps both controls disabled and names the wait.
#[test]
fn terminal_opening_is_readable_and_blocks_both_creation_buttons() {
    let (entered, about_to_open) = mpsc::channel();
    let (finish, can_finish) = mpsc::channel();
    let can_finish = std::sync::Mutex::new(can_finish);
    let mut s = State::default();
    let ready = set_waker(&mut s);
    s.terminal.shells = fake_shells();
    s.terminal.test_open = Some(Arc::new(move |_, _| {
        let _ = entered.send(std::thread::current().id());
        crate::invariants::lock(&can_finish).recv_timeout(Duration::from_secs(3)).expect("test did not release open");
        Err("The host refused this test request.".into())
    }));
    let mut rt = render(s);
    press(&mut rt, "terminal-toggle");
    assert_ne!(about_to_open.recv_timeout(Duration::from_secs(3)).expect("first show starts opening"), std::thread::current().id());
    assert!(says(&rt, "Opening terminal…"), "waiting sentence must appear before the shell starts");
    assert!(disabled(&rt, "terminal-new"), "the main + is disabled while opening");
    assert!(disabled(&rt, "terminal-shells"), "the alternate-shell arrow is disabled while opening");
    assert!(rt.state.terminal.error.is_none());
    let _ = finish.send(());
    receive(&mut rt, &ready);
    assert!(alert(&rt, "The host refused this test request."), "an explicit refusal stays in the host's words");
    assert!(!disabled(&rt, "terminal-new"));
    assert!(!disabled(&rt, "terminal-shells"));
}

// case: TerminalPanel.tsx:41–54 and :97: a thrown create is an alert, not a tab; opening always settles.
#[test]
fn a_thrown_terminal_new_request_says_what_did_not_change() {
    let mut s = State::default();
    s.terminal.open = true;
    let ready = set_waker(&mut s);
    s.terminal.test_open = Some(Arc::new(|_, _| panic!("test host failed without a refusal")));
    let mut rt = render(s);
    press(&mut rt, "terminal-new");
    receive(&mut rt, &ready);
    assert!(alert(&rt, "The terminal could not be opened. Your conversations are unchanged."));
    assert!(says(&rt, "Open a terminal with +. New tabs use the conversation’s folder."));
    assert!(!disabled(&rt, "terminal-new"));
    assert!(rt.state.terminal.tabs.is_empty());
}

// case: TerminalPanel.tsx:41–53,76: a second press delivered before the disabled frame must not replace the pending create.
#[test]
fn a_late_plus_press_during_opening_does_not_replace_the_requested_shell() {
    let (entered, first_started) = mpsc::channel();
    let (finish, can_finish) = mpsc::channel();
    let can_finish = std::sync::Mutex::new(can_finish);
    let mut s = State::default();
    s.terminal.open = true;
    let ready = set_waker(&mut s);
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let worker_calls = calls.clone();
    s.terminal.test_open = Some(Arc::new(move |_, _| {
        if worker_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            let _ = entered.send(());
            let _ = crate::invariants::lock(&can_finish).recv_timeout(Duration::from_secs(3));
            Err("First host answer.".into())
        } else {
            Err("Second host answer.".into())
        }
    }));
    let mut rt = render(s);
    press(&mut rt, "terminal-new");
    first_started.recv_timeout(Duration::from_secs(3)).expect("first create must be in flight before the second press");
    // The same handler a second press had already captured in the earlier frame.
    add(&mut rt.state);
    let _ = finish.send(());
    receive(&mut rt, &ready);
    assert!(alert(&rt, "First host answer."), "the late press must not replace the first pending request");
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[cfg(unix)]
fn fixture_shell() -> terminal::Terminal {
    terminal::Terminal::open(&std::env::temp_dir(), std::path::Path::new("/bin/sh"), &["-c", "exit 0"]).expect("fixture PTY")
}

// case: App.tsx:2070–2076,11139–11141 and TerminalPanel.tsx:55–72,88–98: closing the last tab then Hide and Show keeps the mounted empty panel.
#[cfg(unix)]
#[test]
fn reshown_terminal_stays_empty_after_the_last_tab_is_closed() {
    let mut s = State::default();
    s.terminal.shells = fake_shells();
    s.terminal.test_open = Some(Arc::new(|_, _| Ok(fixture_shell())));
    let ready = set_waker(&mut s);
    let mut rt = render(s);
    press(&mut rt, "terminal-toggle");
    receive(&mut rt, &ready);
    assert_eq!(rt.state.terminal.tabs.len(), 1, "the first show starts one tab");
    // Activate the drawn Close button through Rune's accessibility boundary. Its scroll-strip
    // entry was just inserted, so the raw centre from find() need not be in its pointer hit area.
    for _ in 0..6 { rt.frame(0.05); }
    let close = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("terminal-close-0"))
        .expect("the first tab offers Close");
    assert_eq!(close.label.as_deref(), Some("Close Login shell terminal"));
    assert!(rt.accessibility_action("terminal-close-0", rune::accesskit::Action::Click, None),
        "the drawn Close button exposes its real press");
    rt.frame(0.016);
    receive(&mut rt, &ready);
    assert!(rt.state.terminal.tabs.is_empty(), "Close ends the last tab");
    press(&mut rt, "terminal-hide");
    assert!(rt.find("terminal-panel").is_none());
    press(&mut rt, "terminal-toggle");
    assert!(rt.find("terminal-panel").is_some());
    assert!(rt.state.terminal.open_job.is_none(), "re-show must not start another shell");
    assert!(says(&rt, "Open a terminal with +. New tabs use the conversation’s folder."));
}

// case: TerminalPanel.tsx:130–143 and :97: window copy failure announces a refusal; a normal copy changes the clipboard.
#[cfg(unix)]
#[test]
fn refused_selection_copy_announces_the_error_and_leaves_the_shell_alone() {
    let mut s = State::default();
    s.terminal.open = true;
    let term = fixture_shell();
    let screen = term.screen.clone();
    s.terminal.tabs.push(term.into());
    let mut rt = render(s);
    let board = rune::clipboard::memory();
    board.set_text("held");
    board.fail_writes(Some("fixture: write failed"));
    rt.use_clipboard(&board);
    press(&mut rt, "terminal-screen");
    crate::invariants::lock(&screen).process(b"abc");
    rt.state.terminal.selection = Some((0, 2));
    let copy = KeyEvent { key: Key::Command('c'), mods: rune::Mods { ctrl: true, cmd: true, ..Default::default() } };
    rt.key(copy.clone());
    rt.frame(0.016);
    rt.frame(0.016);
    assert!(alert(&rt, "That selection could not be copied. Your terminal is unchanged."));
    assert_eq!(board.text().map(|s| s.to_string()), Some("held".into()));
    assert_eq!(rt.state.terminal.selection, Some((0, 2)));
    assert_eq!(rt.state.terminal.tabs.len(), 1);
    assert!(Arc::ptr_eq(&rt.state.terminal.tabs[0].screen, &screen));
    board.fail_writes(None);
    rt.key(copy);
    rt.frame(0.016);
    rt.frame(0.016);
    assert_eq!(board.text().map(|s| s.to_string()), Some("abc".into()));
}

// Electron TerminalPanel.tsx:161–165 focuses the tab's terminal after
// it becomes visible. Exercise the actual shell input, not a focus flag.
#[cfg(unix)]
mod keyboard_handoff {
    use super::*;
    use std::path::{Path, PathBuf};

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("locust-terminal-focus-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Scratch { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    fn shell(dir: &Path) -> terminal::Terminal {
        std::fs::create_dir_all(dir).unwrap();
        terminal::Terminal::open(dir, Path::new("/bin/sh"), &["-c",
            "stty raw -echo; printf ready; head -c 1 > typed; while [ ! -f release ]; do sleep 0.02; done; printf late-output; cat >/dev/null"])
            .expect("a real scratch terminal")
    }

    fn window(s: State) -> rune::Runtime<State> {
        let mut rt = rune::Runtime::new(s, crate::view, (1500.0, 900.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }
    fn until(mut ready: impl FnMut() -> bool, reason: &str) {
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while !ready() {
            assert!(std::time::Instant::now() < deadline, "{reason}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn focus(rt: &rune::Runtime<State>, key: &str) -> bool {
        rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key) && e.focused)
    }
    fn key(rt: &mut rune::Runtime<State>, value: &str) {
        rt.key(KeyEvent { key: Key::Text(value.into()), mods: rune::Mods::default() });
        rt.frame(0.016);
    }
    fn settle(rt: &mut rune::Runtime<State>) {
        for _ in 0..6 { rt.frame(0.05); }
    }

    #[test]
    fn opening_the_terminal_gives_its_real_first_shell_the_keyboard_without_an_extra_click() {
        let root = Scratch::new();
        let mut s = State::default();
        crate::composer_base_scene(&mut s, false);
        s.terminal.shells = fake_shells();
        let folder = root.0.clone();
        s.terminal.test_open = Some(Arc::new(move |_, _| Ok(shell(&folder))));
        let mut rt = window(s);
        press(&mut rt, "composer");
        assert!(focus(&rt, "composer"));
        press(&mut rt, "terminal-toggle");
        until(|| {
            rt.update(|s, _| { poll(s); });
            rt.frame(0.016);
            rt.state.terminal.tabs.len() == 1
                && crate::invariants::lock(&rt.state.terminal.tabs[0].screen).screen().contents().contains("ready")
        }, "the created shell never became ready");
        settle(&mut rt);
        assert!(focus(&rt, "terminal-screen"), "opening must transfer actual keyboard focus from the composer");
        key(&mut rt, "a");
        until(|| std::fs::read(root.0.join("typed")).ok().as_deref() == Some(b"a"), "the first key never reached the shell");
        assert!(rt.state.draft.text.is_empty());
    }

    #[test]
    fn changing_terminal_tabs_transfers_keyboard_and_output_never_takes_it_back() {
        let root = Scratch::new();
        let first = root.0.join("first");
        let second = root.0.join("second");
        let mut s = State::default();
        crate::composer_base_scene(&mut s, false);
        s.terminal.open = true;
        s.terminal.tabs = vec![shell(&first).into(), shell(&second).into()];
        let mut rt = window(s);
        until(|| rt.state.terminal.tabs.iter().all(|t| crate::invariants::lock(&t.screen).screen().contents().contains("ready")),
            "both shell inputs are ready");
        settle(&mut rt);
        press(&mut rt, "composer");
        assert!(focus(&rt, "composer"));
        press(&mut rt, "terminal-tab-1");
        settle(&mut rt);
        assert!(focus(&rt, "terminal-screen"), "changing tab gives the new tab keyboard focus");
        key(&mut rt, "b");
        until(|| std::fs::read(second.join("typed")).ok().as_deref() == Some(b"b"), "new active shell never received its key");
        assert!(std::fs::read(first.join("typed")).unwrap_or_default().is_empty(), "the inactive shell did not get the key");
        press(&mut rt, "composer");
        assert!(focus(&rt, "composer"));
        // What the shells said so far is drawn: from here on only the released words are news.
        rt.update(|s, _| { poll(s); });
        rt.update(|s, _| { assert!(!poll(s), "nothing new was said"); });
        std::fs::write(second.join("release"), "").unwrap();
        let mut told = false;
        until(|| {
            rt.update(|s, _| { told |= poll(s); });
            rt.frame(0.016);
            crate::invariants::lock(&rt.state.terminal.tabs[1].screen).screen().contents().contains("late-output")
        }, "shell output was never delivered");
        // The PTY reader can publish between the view's commit and our direct
        // screen observation. Commit once *after* observing those new bytes,
        // just as the window does on its next terminal poll.
        rt.update(|s, _| { told |= poll(s); });
        assert!(told, "the window is told of the new words by one of these looks");
        rt.frame(0.016);
        settle(&mut rt);
        assert!(focus(&rt, "composer"), "terminal output is not a focus request");
        key(&mut rt, "c");
        assert_eq!(rt.state.draft.text, "c");
        assert_eq!(std::fs::read(second.join("typed")).unwrap(), b"b");
    }
}

// TerminalPanel.tsx:88–94: the tab stays mounted until the host has ended
// its shell. Ending the shell never waits in the close button's handler.
#[cfg(unix)]
#[test]
fn job211_close_tab_keeps_the_window_alive_and_retires_after_the_worker_answers() {
    use std::sync::Mutex;
    let here = std::thread::current().id();
    let (started, observed) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    let mut s = State::default();
    s.demo = true;
    s.browser.initialized = true;
    s.terminal.open = true;
    s.terminal.tabs.push(fixture_shell().into());
    s.terminal.test_close = Some(Arc::new(move || {
        let thread = std::thread::current().id();
        started.send(thread).unwrap();
        if thread == here { return; }
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    let woke = set_waker(&mut s);
    let mut rt = rune::Runtime::new(s, |s, _| {
        row().w_full().h_full()
            .child(view_in(s, &Palette::new(true), Some(1000.0)))
            .child(rune::text_input(&s.draft, type_::BODY).key("close-tab-draft").w(320.0).on_edit(|s: &mut State| &mut s.draft))
    }, (1200.0, 800.0), rune::Env::new(true, 1.0));
    for _ in 0..6 { rt.frame(0.05); }
    assert!(rt.accessibility_action("terminal-close-0", rune::accesskit::Action::Click, None));
    rt.frame(0.02);
    assert_ne!(observed.recv_timeout(Duration::from_secs(30)).unwrap(), here);
    assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("terminal-tab-0")));
    assert!(rt.accessibility_action("terminal-close-0", rune::accesskit::Action::Click, None));
    rt.frame(0.02);
    assert!(observed.try_recv().is_err());
    press(&mut rt, "close-tab-draft");
    rt.key(rune::Key::Text("still typing".into()).into());
    rt.frame(0.02);
    assert_eq!(rt.state.draft.text, "still typing");
    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("the shell's end wakes the window");
    rt.update_if(|s, tx| crate::poll_data(s, 0.3, tx));
    for _ in 0..6 { rt.frame(0.05); }
    assert!(rt.find("terminal-tab-0").is_none());
    assert!(says(&rt, "Open a terminal with +. New tabs use the conversation’s folder."));
    assert_eq!(rt.state.draft.text, "still typing");
}
