//! Electron `.lc-headicon` (shell.css:15856-15879 at 3f8b2e0b2): Activity and Browser header icons rest in
//! `--lc-text-muted` and lift to primary ink when active (`.is-active`).
use super::*;
use rune::{Env, Runtime};

fn icon_color(elements: &[rune::ElementInfo], key: &str) -> Color {
    let idx = elements
        .iter()
        .position(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"));
    let icon = elements
        .iter()
        .find(|e| !e.exiting && e.parent == Some(idx))
        .unwrap_or_else(|| panic!("missing icon child for {key}"));
    icon.text_color.unwrap_or_else(|| panic!("no icon colour for {key}"))
}

#[test]
fn header_activity_and_browser_icons_rest_in_muted_ink_and_lift_when_open() {
    // shell.css:15856-15879 at 3f8b2e0b2: .lc-headicon rests in --lc-text-muted and .is-active lifts to primary ink.
    for dark in [true, false] {
        let mut s = crate::State::default();
        if dark {
            crate::scenes::thread_rich_scene(&mut s);
        } else {
            crate::scenes::thread_rich_light_scene(&mut s);
        }
        s.browser.initialized = true;
        let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(dark, 1.0));
        for _ in 0..5 {
            rt.frame(0.05);
        }
        let l = Look::new(dark);
        let elements = rt.elements();
        for key in ["inspector-open", "browser-toggle", "terminal-toggle", "thread-header-more"] {
            assert_eq!(
                icon_color(&elements, key),
                l.c("text-muted"),
                "{key} must rest in --lc-text-muted (dark={dark}, shell.css:15866)"
            );
        }

        rt.update(|s, _| {
            s.inspector_open = true;
            crate::invariants::lock(&s.browser.host).open = true;
        });
        for _ in 0..5 {
            rt.frame(0.05);
        }
        let active = rt.elements();
        // shell.css:15878 at 3f8b2e0b2 is `color: var(--lc-text-primary)`: the primary ink this file's header names (this
        // asked for the kit's `icon_base`, `--lc-text-control-fg`, before the header icons shared one builder, M3).
        assert_eq!(
            icon_color(&active, "inspector-open"),
            l.c("text-primary"),
            "open Activity lifts to primary ink (dark={dark}, shell.css:15878)"
        );
        assert_eq!(
            icon_color(&active, "browser-toggle"),
            l.c("text-primary"),
            "open Browser lifts to primary ink (dark={dark}, shell.css:15878)"
        );
    }
}

#[test]
fn title_bar_browser_icon_rests_in_muted_ink() {
    for dark in [true, false] {
        let mut s = crate::State::default();
        if dark {
            crate::scenes::empty_scene(&mut s);
        } else {
            crate::scenes::empty_light_scene(&mut s);
        }
        s.browser.initialized = true;
        let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(dark, 1.0));
        for _ in 0..5 {
            rt.frame(0.05);
        }
        let l = Look::new(dark);
        let elements = rt.elements();
        assert_eq!(
            icon_color(&elements, "browser-toggle"),
            l.c("text-muted"),
            "title bar Browser rests in --lc-text-muted (dark={dark})"
        );
    }
}
