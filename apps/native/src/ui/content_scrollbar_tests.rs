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
