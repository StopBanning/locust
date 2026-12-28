//! An open terminal redraws when it has something new, and only then; new output and a command's end wake the window.
use super::*;
use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
use std::time::Instant;

fn counted(s: &mut State) -> Arc<AtomicUsize> {
    let wakes = Arc::new(AtomicUsize::new(0));
    let count = wakes.clone();
    s.send_waker = Some(Arc::new(move || { count.fetch_add(1, Ordering::SeqCst); }));
    wakes
}

/// A terminal open on the conversation, its shell running `script`.
fn open(script: &str) -> (State, Arc<AtomicUsize>) {
    locust_core::org_policy::use_policy_on_this_thread(None);
    let mut s = State::default();
    let wakes = counted(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.terminal.open = true;
    let term = terminal::Terminal::open(&std::env::temp_dir(), std::path::Path::new("/bin/sh"), &["-c", script]).expect("a terminal");
    s.terminal.tabs.push(term.into());
    (s, wakes)
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Lets a running shell say all it has to say, then takes what that changed.
fn settle(s: &mut State, words: &str) {
    let screen = s.terminal.tabs[0].screen.clone();
    until(words, || crate::invariants::lock(&screen).screen().contents().contains(words));
    poll(s);
}

#[test]
fn a_quiet_terminal_does_not_redraw_the_window() {
    let (mut s, _) = open("printf ready; exec sleep 60");
    settle(&mut s, "ready");
    assert!(!poll(&mut s), "nothing new since the last look");
    assert!(!poll(&mut s));
    s.terminal.selection = None;
    crate::invariants::lock(&s.terminal.tabs[0].screen).process(b" more");
    assert!(poll(&mut s), "new words are drawn");
    assert!(!poll(&mut s), "once");
}

#[test]
fn output_that_comes_by_itself_wakes_the_window() {
    let gate = std::env::temp_dir().join(format!("locust-terminal-wake-{}", native::uuid_v4().unwrap()));
    let (mut s, wakes) = open(&format!("printf ready; while [ ! -e '{}' ]; do sleep 0.05; done; printf later; exec sleep 60", gate.display()));
    settle(&mut s, "ready");
    let before = wakes.load(Ordering::SeqCst);
    std::fs::write(&gate, "").unwrap();
    until("a wake for the later words", || wakes.load(Ordering::SeqCst) > before);
    settle(&mut s, "readylater");
    let _ = std::fs::remove_file(gate);
}

#[test]
fn a_terminal_out_of_sight_neither_redraws_nor_wakes_for_output() {
    let gate = std::env::temp_dir().join(format!("locust-terminal-hidden-{}", native::uuid_v4().unwrap()));
    let (mut s, wakes) = open(&format!("printf ready; while [ ! -e '{}' ]; do sleep 0.05; done; printf later; exec sleep 60", gate.display()));
    settle(&mut s, "ready");
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    poll(&mut s);
    let before = wakes.load(Ordering::SeqCst);
    std::fs::write(&gate, "").unwrap();
    let screen = s.terminal.tabs[0].screen.clone();
    until("the later words", || crate::invariants::lock(&screen).screen().contents().contains("readylater"));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(wakes.load(Ordering::SeqCst), before);
    assert!(!poll(&mut s));
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    assert!(poll(&mut s), "back in sight, the words it missed are drawn");
    let _ = std::fs::remove_file(gate);
}

#[test]
fn a_shell_that_ends_wakes_the_window_even_out_of_sight() {
    let gate = std::env::temp_dir().join(format!("locust-terminal-end-{}", native::uuid_v4().unwrap()));
    let (mut s, wakes) = open(&format!("printf ready; while [ ! -e '{}' ]; do sleep 0.05; done; exit 3", gate.display()));
    settle(&mut s, "ready");
    s.terminal.open = false;
    poll(&mut s);
    let before = wakes.load(Ordering::SeqCst);
    std::fs::write(&gate, "").unwrap();
    until("a wake for its end", || wakes.load(Ordering::SeqCst) > before);
    until("its end", || { poll(&mut s); s.terminal.tabs[0].exit == Some(3) });
    let _ = std::fs::remove_file(gate);
}

#[test]
fn a_refusal_from_the_terminal_is_drawn() {
    let (mut s, _) = open("printf ready; exec sleep 60");
    settle(&mut s, "ready");
    s.terminal.error = Some("The terminal could not be resized.".into());
    assert!(poll(&mut s));
    assert!(!poll(&mut s));
}

#[test]
fn a_command_that_ends_by_itself_wakes_the_window() {
    let gate = std::env::temp_dir().join(format!("locust-bang-wake-{}", native::uuid_v4().unwrap()));
    locust_core::org_policy::use_policy_on_this_thread(None);
    let mut s = State::default();
    let wakes = counted(&mut s);
    let command = format!("while [ ! -e '{}' ]; do sleep 0.05; done; echo done", gate.display());
    let running = own_command::Running::start(&command, &std::env::temp_dir()).expect("a command");
    s.terminal.commands.push(Entry { key: key(&s), command, running: Some(running), result: None, carried: false });
    assert!(!poll(&mut s));
    let before = wakes.load(Ordering::SeqCst);
    std::fs::write(&gate, "").unwrap();
    until("a wake for its end", || wakes.load(Ordering::SeqCst) > before);
    until("its result", || { poll(&mut s); s.terminal.commands[0].result.is_some() });
    assert!(s.terminal.commands[0].result.as_ref().unwrap().output.contains("done"));
    let _ = std::fs::remove_file(gate);
}
