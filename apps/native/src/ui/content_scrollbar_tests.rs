use super::*;
use rune::{Env, Runtime, ScrollBars};

fn thumb(rt: &Runtime<State>, viewport: &str) -> rune::ElementInfo {
    let suffix = format!("/{viewport}-scroll-area/scroll-bar/thumb-slot/thumb");
    rt.elements().into_iter().find(|e| e.path.ends_with(&suffix))
        .unwrap_or_else(|| panic!("no scrollbar attached to {viewport}"))
}

fn roll(rt: &mut Runtime<State>, viewport: &str, dy: f32) {
    let [x, y, w, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(viewport)).unwrap().rect;
    rt.wheel(x + w * 0.5, y + h * 0.5, dy);
    for _ in 0..20 { rt.frame(1.0 / 60.0); }
}

#[test]
// case: M7 motion review: both Settings columns show the same overlay as the thread when scrolled.
fn the_settings_columns_wire_scroll_to_the_inset_overlay() {
    for dark in [true, false] {
        let mut state = State::default();
        crate::settings_panel::scene(&mut state);
        state.appearance = Some(dark);
        let mut rt = Runtime::new(state, crate::view, (1215.0, 390.0), Env::new(dark, 1.0));
        rt.set_system_scroll_bars(ScrollBars::Always);
        rt.frame(0.0);
        for viewport in ["settings-nav", "settings-pane"] {
            assert!(thumb(&rt, viewport).opacity < 0.01, "{viewport} is quiet before a scroll");
            roll(&mut rt, viewport, -80.0);
            let painted = thumb(&rt, viewport);
            assert!(painted.opacity > 0.8, "{viewport} shows its thumb");
            assert_eq!(painted.rect[2], 4.0, "{viewport} paints the inset CSS thumb");
            assert_eq!(painted.fill, crate::look::controls::Look::new(dark).c("scroll-thumb"));
        }
    }
}

#[test]
// case: M7 motion review: the thread shows and fades its scrollbar without taking space when it moves.
fn the_thread_wires_scroll_to_the_inset_overlay() {
    for dark in [true, false] {
        let mut state = State::default();
        crate::scenes::thread_end_scene(&mut state);
        state.appearance = Some(dark);
        let mut rt = Runtime::new(state, crate::view, (1215.0, 390.0), Env::new(dark, 1.0));
        rt.set_system_scroll_bars(ScrollBars::Always);
        rt.frame(0.0);
        assert!(thumb(&rt, "messages").opacity < 0.01, "no bar before a scroll");
        roll(&mut rt, "messages", 100.0);
        let painted = thumb(&rt, "messages");
        assert!(painted.opacity > 0.8);
        assert_eq!(painted.rect[2], 4.0);
        assert_eq!(painted.fill, crate::look::controls::Look::new(dark).c("scroll-thumb"));
    }
}

#[test]
// case: shell.css:18191-18210 and the M7 motion review: Appearance, whose theme segment's thumb reports where it rests,
// still shows the pane's overlay bar when a scroll carries that thumb; the thumb's own arrival is what lands at once.
fn scrolling_appearance_shows_its_bar_while_the_theme_thumb_rides_along() {
    for dark in [true, false] {
        let mut state = State::default();
        crate::settings_panel::scene(&mut state);
        state.settings_panel.page = Some(SettingsPageId::Appearance);
        state.appearance = Some(dark);
        let mut rt = Runtime::new(state, crate::view, (1215.0, 390.0), Env::new(dark, 1.0));
        rt.set_system_scroll_bars(ScrollBars::Always);
        for _ in 0..30 { rt.frame(1.0 / 60.0); }
        let rest = rt.state.settings_panel.theme_thumb_rest.expect("the theme thumb has come to rest once");
        assert!(thumb(&rt, "settings-pane").opacity < 0.01, "the pane is quiet before a scroll");
        roll(&mut rt, "settings-pane", -40.0);
        let now = rt.state.settings_panel.theme_thumb_rest.expect("still at rest");
        assert!((now[1] - rest[1]).abs() > 1.0, "the scroll carried the theme thumb: {rest:?} -> {now:?}");
        assert!(thumb(&rt, "settings-pane").opacity > 0.8, "the pane shows its bar while the thumb rides along");
    }
}
