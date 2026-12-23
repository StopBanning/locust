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


fn terminal_key(rt: &mut Runtime<State>) {
    rt.on_key = Some(crate::on_key);
    rt.key(KeyEvent { key: Key::Command('`'), mods: rune::Mods { ctrl: true, ..Default::default() } });
    for _ in 0..4 { rt.frame(0.05); }
}

// case: App.tsx:2093–2111,9450,11250–11255: the title button returns Settings to the workroom; Changes also gives way.
// Closing Browser hides its view, not its already-open tab.
#[test]
fn terminal_opening_shows_the_workroom_and_hides_competing_panes_without_discarding_tabs() {
    for page in [pages::Page::Settings, pages::Page::Changes] {
        let mut s = State::default();
        pages::show(&mut s, page);
        s.terminal.preview = Some(terminal::parser(6, 40));
        let tab = {
            let mut host = crate::invariants::lock(&s.browser.host);
            let tab = host.add(crate::browser::Profile(None)).unwrap();
            host.open = true;
            tab
        };
        s.inspector_open = true;
        s.cloud.open = true;
        s.background_runs.open = true;
        s.review = Some(review_changes::Review {
            teammate_id: "old".into(), name: "Other".into(), folder: Default::default(), review: None,
            preview: None, problem: None, showing: None, turn_text: None, note: None, editing: false,
            message: TextEdit::default(), working: false, was_running: false,
        });
        s.beside = Some(beside::BesideState {
            mission_id: "another".into(), title: "Another conversation".into(), owner_name: None,
            items: vec![ledger::Item::User("First message".into())], ..Default::default()
        });
        s.file_view = Some((reply_actions::FileTarget {
            path: "elsewhere.txt".into(), start: 1, end: 1,
        }, Err("A former viewer refusal.".into())));
        let mut rt = window(s, 1600.0);
        if page == pages::Page::Settings {
            let (x, y) = rt.find("terminal-toggle").expect("the title bar offers Terminal in Settings");
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            for _ in 0..4 { rt.frame(0.05); }
        } else {
            terminal_key(&mut rt);
        }
        assert_eq!(rt.state.page, pages::Page::Conversation);
        assert!(rt.find("terminal-panel").is_some());
        assert!(rt.find("settings-shell").is_none());
        assert!(rt.find("changes-panel").is_none());
        assert!(rt.find("browser-panel").is_none());
        let host = crate::invariants::lock(&rt.state.browser.host);
        assert!(!host.open);
        assert_eq!(host.active, Some(tab));
        assert_eq!(host.tabs.iter().map(|t| t.id).collect::<Vec<_>>(), [tab]);
        assert!(!rt.state.inspector_open, "Activity closed");
        assert!(rt.state.review.is_none(), "Review changes closed");
        assert!(rt.state.beside.is_none(), "conversation beside closed");
        assert!(rt.state.file_view.is_none(), "the viewer and its refusal closed");
        assert!(!rt.state.cloud.open, "Cloud Tasks closed");
        assert!(!rt.state.background_runs.open, "Background Runs closed");
    }
}

// case: App.tsx:2097–2111,9939–9944,11250–11252: Compare stays in the workroom when Terminal opens or hides.
#[test]
fn terminal_opens_and_hides_beside_the_comparison_without_closing_it() {
    let mut s = State::default();
    pages::show(&mut s, pages::Page::Compare);
    s.compare.active_id = Some("compare-in-the-workroom".into());
    s.terminal.preview = Some(terminal::parser(6, 40));
    let mut rt = window(s, 1600.0);
    for open in [true, false] {
        terminal_key(&mut rt);
        assert_eq!(rt.state.page, pages::Page::Compare, "Terminal is beside Compare, not instead of it");
        assert_eq!(rt.state.compare.active_id.as_deref(), Some("compare-in-the-workroom"));
        assert_eq!(rt.find("terminal-panel").is_some(), open);
    }
}

// case: App.tsx:2097–2111,9550–9557,10024–10033,10084,11250: Home already is the workroom; keep it beside Terminal.
#[test]
fn terminal_opens_beside_home_without_replacing_its_cover() {
    let mut s = State::default();
    pages::show(&mut s, pages::Page::Home);
    s.terminal.preview = Some(terminal::parser(6, 40));
    let mut rt = window(s, 1600.0);
    terminal_key(&mut rt);
    assert_eq!(rt.state.page, pages::Page::Home);
    assert!(rt.find("terminal-panel").is_some());
}
