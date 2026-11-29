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
