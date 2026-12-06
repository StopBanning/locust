//! The terminal in the whole window (main.rs `view`), as App.tsx places it: on the workroom only
//! (`visible={terminalOpen && screen === 'workroom'}`, App.tsx:11144), at 42% of the window clamped 520-900
//! (shell.css:7885-7887), and in the compact layout floating over the right edge with the conversation kept clear of
//! it (shell.css:9816 `.lc-shell.is-compact.has-viewer .lc-workroom { padding-right: var(--lc-viewer-width) }`).
use super::*;
use rune::{Env, Runtime};

fn window(s: State, width: f32) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (width, 900.0), Env::new(true, 1.0));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    rt
}
fn rect(rt: &Runtime<State>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect)
}
fn open() -> State {
    let mut s = State::default();
    s.terminal.open = true;
    s
}

#[test]
fn the_terminal_takes_its_share_of_the_window_on_the_conversation() {
    let rt = window(open(), 1600.0);
    let panel = rect(&rt, "terminal-panel").expect("open on the conversation, the terminal is drawn");
    assert!((panel[2] - 1600.0 * 0.42).abs() < 1.0, "42% of a 1600 window: {panel:?}");
    let wide = window(open(), 2400.0);
    assert!((rect(&wide, "terminal-panel").unwrap()[2] - 900.0).abs() < 1.0, "never wider than 900");
}

#[test]
fn the_terminal_shows_on_the_workroom_only_not_over_another_page() {
    let mut s = open();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    let rt = window(s, 1600.0);
    assert!(rect(&rt, "terminal-panel").is_none(), "Settings is open: the terminal waits for the workroom");
}

#[test]
fn in_the_compact_layout_the_conversation_keeps_clear_of_the_terminal() {
    let mut s = open();
    s.layout_pref = "compact".into();
    // A conversation open, so its message box is drawn (the seam tests' pane, terminal_thread_tests.rs).
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Engineer".into(), runtime: None, model: None, account: None, busy: false, runs_in: "local".into(), folder: None },
        conversation: Conversation { conversation_id: Some("mission_1".into()), turns: Vec::new() },
        items: Vec::new(), dir: std::path::PathBuf::new(), worker: None,
        snapshot: Default::default(),
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    let rt = window(s, 1400.0);
    let panel = rect(&rt, "terminal-panel").expect("drawn in the compact layout too");
    let composer = rect(&rt, "composer").expect("the message box is drawn");
    assert!(composer[0] + composer[2] <= panel[0] + 1.0, "the message box ends where the terminal begins: {composer:?} {panel:?}");
}

