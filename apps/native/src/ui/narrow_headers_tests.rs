//! The smallest window at 200%: a header's words give way, and its buttons stay where they can be pressed.
use rune::{Env, Runtime};

use crate::State;

#[inline(never)]
fn window(scene: &str, change: fn(&mut State)) -> Box<Runtime<State>> {
    let mut s = State::default();
    let (_, seed) = crate::SCENES.iter().find(|(name, _)| *name == scene).expect("the scene");
    seed(&mut s);
    change(&mut s);
    s.demo = true;
    s.browser.initialized = true;
    s.settings_panel.view_zoom.set(2f64.ln() / 1.2f64.ln());
    let text = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Box::new(Runtime::with_text(s, crate::view, (1120.0, 720.0), Env::new(true, 1.0), text));
    rt.set_view_zoom(2.0);
    rt.set_system_reduced_motion(true);
    for _ in 0..12 { rt.frame(0.05); }
    rt
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is not drawn")).rect
}

/// All of it is inside the window, which is 560 wide at this size.
fn in_reach(rt: &Runtime<State>, key: &str) {
    let [x, _, w, _] = rect(rt, key);
    assert!(w > 0.0 && x >= 0.0 && x + w <= 560.5, "{key} runs from {x} to {}", x + w);
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    rt.frame(0.05);
}

#[test]
fn a_rooms_buttons_stay_in_reach_beside_long_member_names() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = window("room-exchange", |s| {
        for mate in &mut s.teammates {
            mate.name = format!("{} who has been given a very long name to carry around", mate.name);
        }
    });
    in_reach(&rt, "room-side-by-side");
    in_reach(&rt, "room-menu-btn");
    let (names, button) = (rect(&rt, "room-members"), rect(&rt, "room-side-by-side"));
    assert!(names[2] > 0.0 && names[0] + names[2] <= button[0], "{names:?} runs under {button:?}");
    let before = rt.state.rooms.side_by_side;
    press(&mut rt, "room-side-by-side");
    assert_ne!(rt.state.rooms.side_by_side, before, "the press lands");
}

#[test]
fn the_routines_pages_buttons_stay_in_reach() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = window("routines", |_| {});
    in_reach(&rt, "routine-import-file");
    in_reach(&rt, "routine-new");
    let (meta, bar) = (rect(&rt, "routines-meta"), rect(&rt, "routines-header"));
    assert!(meta[2] > 0.0 && meta[1] >= bar[1] && meta[1] + meta[3] <= bar[1] + bar[3] + 0.5, "{meta:?} in {bar:?}");
    let open = |rt: &Runtime<State>| rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("routine-editor"));
    assert!(!open(&rt));
    press(&mut rt, "routine-new");
    assert!(open(&rt), "the press opens the editor");
}
