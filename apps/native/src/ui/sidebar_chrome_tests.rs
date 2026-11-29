//! The wide sidebar's chrome. Read the mounted window instead of searching the Rust source.
use super::*;
use rune::{Env, Runtime};

fn window(mut s: State, dark: bool) -> Runtime<State> {
    s.demo = true;
    s.layout_pref = "wide".into();
    s.appearance = Some(dark);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = Runtime::with_text(s, crate::view, (1400.0, 900.0), Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt.frame(0.05);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no {key} in the window"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key} in the window"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
}

#[test]
fn the_three_places_share_one_row_above_an_ungrouped_list_with_no_refresh() {
    // No Electron layout case. Sidebar.tsx and shell.css put these three buttons in a
    // single row; the Electron reachability cases already have Rust tests.
    let mut s = State::default();
    s.recent.push(ConversationRow {
        id: "m_one".into(), title: "A conversation".into(), teammate: String::new(),
        started_by: "native".into(), state: "completed".into(), updated: "2026-11-28T12:00:00Z".into(),
    });
    let mut rt = window(s, true);
    let conv = element(&rt, "sidebar-place-conversations").rect;
    let rooms = element(&rt, "sidebar-place-rooms").rect;
    let routines = element(&rt, "sidebar-place-routines").rect;
    let list = element(&rt, "team-list").rect;
    assert_eq!(conv[1], rooms[1], "Rooms beside Conversations");
    assert_eq!(conv[1], routines[1], "Routines beside Conversations");
    assert!(conv[0] + conv[2] <= rooms[0] + 0.5 && rooms[0] + rooms[2] <= routines[0] + 0.5);
    assert!(conv[1] + conv[3] <= list[1]);
    let els = rt.elements();
    // Measure the whole word in Electron’s 12px UI face, not Rune’s fallback estimates.
    let mut typesetter = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let font = rune::TextStyle { size: 12.0, weight: 400.0, ..type_::BODY };
    for name in ["Conversations", "Rooms", "Routines"] {
        let fitted = els.iter().find(|e| e.text.as_deref() == Some(name)).unwrap();
        let (width, _) = typesetter.measure(name, font, 1.0);
        assert!(fitted.visible[2] + 0.5 >= width, "the full {name} fits at {width}px: {fitted:?}");
    }
    assert!(!els.iter().any(|e| matches!(e.text.as_deref(), Some("Recent" | "Recents"))));
    assert!(rt.find("refresh-recent").is_none());
    for (key, page) in [
        ("sidebar-place-conversations", crate::pages::Page::Missions),
        ("sidebar-place-rooms", crate::pages::Page::Rooms),
        ("sidebar-place-routines", crate::pages::Page::Routines),
    ] {
        press(&mut rt, key);
        assert_eq!(crate::page_shown(&rt.state), page);
    }
}

fn found(id: &str, ready: bool, status: locust_core::agents::Probe) -> locust_core::agents::Found {
    use locust_core::agents::{Auth, Found};
    Found {
        id: id.into(), display_name: id.into(), installed: true, ready, status,
        version: None, auth: Auth::Authenticated, unsupported_note: None, through_cli: false, checking: false,
    }
}

fn agents(agents: Vec<locust_core::agents::Found>) -> Runtime<State> {
    let mut s = State::default();
    s.settings_panel.agents = Some(agents);
    window(s, true)
}

fn ready_words(rt: &Runtime<State>) -> String {
    element(rt, "sidebar-ready-words").text.unwrap()
}

// case: counts only usable runtimes as connected
#[test]
fn counts_only_usable_runtimes_as_connected_in_the_footer() {
    use locust_core::agents::Probe;
    let mut missing = found("omniroute", false, Probe::Missing);
    missing.installed = false;
    let rt = agents(vec![found("codex", true, Probe::Ready), found("claude", false, Probe::AuthRequired), missing]);
    assert_eq!(ready_words(&rt), "1 agent ready");
    assert_eq!(element(&rt, "sidebar-ready").help.as_deref(), Some("1 AI agent ready"));
}

// case: does not count a runtime this build cannot actually run
#[test]
fn does_not_count_a_runtime_this_build_cannot_actually_run_in_the_footer() {
    use locust_core::agents::Probe;
    let rt = agents(vec![found("codex", true, Probe::Ready), found("gemini", true, Probe::Ready)]);
    assert_eq!(ready_words(&rt), "1 agent ready");
}

// case: counts a runtime whose adapter is finished but unofficial
#[test]
fn counts_a_runtime_whose_adapter_is_finished_but_unofficial_in_the_footer() {
    use locust_core::agents::Probe;
    let rt = agents(vec![found("antigravity", true, Probe::Ready)]);
    assert_eq!(ready_words(&rt), "1 agent ready");
}

#[test]
fn the_footer_says_how_many_are_ready_and_the_dot_is_green_only_when_some_are_ready() {
    // No Electron layout case. Read the words and paint from Sidebar.tsx's footer and tokens.css.
    use locust_core::agents::Probe;
    let mut rt = agents(vec![found("codex", true, Probe::Offline)]);
    assert_eq!(ready_words(&rt), "0 agents ready");
    assert_eq!(element(&rt, "sidebar-ready").help.as_deref(), Some("0 AI agents ready"));
    assert_eq!(element(&rt, "sidebar-ready-dot").fill, rune::color::hex("#4a4f4f").unwrap());
    rt.update(|s, _| {
        s.settings_panel.agents = Some(
            ["codex", "claude", "cursor", "opencode", "copilot", "muse", "antigravity", "kilo"]
                .into_iter().map(|id| found(id, true, Probe::Ready)).collect(),
        );
    });
    rt.frame(0.1);
    // Let the paint transition finish on the virtual clock. The words are already updated.
    assert_eq!(ready_words(&rt), "8 agents ready");
    rt.frame(1.0);
    let dot = element(&rt, "sidebar-ready-dot");
    let status = element(&rt, "sidebar-ready").rect;
    let board = element(&rt, "sidebar-footer-board").rect;
    let footer = element(&rt, "sidebar-footer").rect;
    assert_eq!(dot.fill, rune::color::hex("#7fc97f").unwrap());
    assert_eq!([dot.rect[2], dot.rect[3], dot.radius], [6.0, 6.0, 3.0]);
    assert!(board[0] + board[2] <= status[0]);
    assert!(status[0] + status[2] <= footer[0] + footer[2]);
}
