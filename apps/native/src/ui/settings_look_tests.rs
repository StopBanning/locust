//! the-look-is-offered-only-where-it-can-be-drawn.test.tsx, drawn: the Look row is nothing until the window says the
//! glass is offered, and once offered it sits under the theme on the Appearance page.
use super::*;
use rune::{Env, Runtime};

fn appearance(offered: bool) -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Appearance);
    s.settings_panel.liquid_offered = offered;
    let mut rt = Runtime::new(s, crate::view, (1200.0, 4000.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

#[test]
fn draws_nothing_before_the_window_has_said_the_glass_is_offered() {
    let all = appearance(false);
    assert!(!all.iter().any(|e| e.key.as_deref() == Some("settings-look-liquid")));
    assert!(!all.iter().any(|e| e.text.as_deref() == Some("Look")));
    // The control: offered, it is drawn.
    assert!(appearance(true).iter().any(|e| e.key.as_deref() == Some("settings-look-liquid")));
}

// Rust has no browser view of Settings, so "hidden in a browser" has nothing to hold; the place under the theme does.
#[test]
fn is_hidden_in_a_browser_and_sits_under_the_theme_on_the_appearance_page() {
    let all = appearance(true);
    let top = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect[1]).unwrap_or_else(|| panic!("no {key}"));
    assert!(top("settings-look-standard") > top("settings-theme-dark"), "the look sits under the theme");
}

fn look_drawn(look: LookChoice, dark: bool) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Appearance);
    s.settings_panel.liquid_offered = true;
    s.settings_panel.look = look;
    s.appearance = Some(dark);
    let mut rt = Runtime::new(s, crate::view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn item(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("Appearance did not draw {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Appearance has no {key} to press"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

// case: LookSetting.tsx:76–97; shell.css:25766–25772, Behind the glass is a flush sub-row under a full-width rule
#[test]
fn behind_the_glass_has_a_full_width_rule_and_no_left_inset() {
    let css = include_str!("../../tests/fixtures/settings-look-sub-3f8b2e0b2.css");
    let px = |after: &str| css.split_once(after).unwrap().1.split("px").next().unwrap().parse::<f32>().unwrap();
    for dark in [true, false] {
        let rt = look_drawn(LookChoice::Liquid, dark);
        let look = item(&rt, "settings-line-look-row").rect;
        let sub = item(&rt, "settings-line-look-ground-row");
        let rule = item(&rt, "settings-line-look-ground-hairline");
        assert_eq!(rule.rect[1] - (look[1] + look[3]), px("margin-top: "), "space before the sub-row rule");
        assert_eq!(sub.rect[1] - rule.rect[1], px("padding: "), "space below the sub-row rule");
        let hairline_width = px("100% ");
        assert_eq!([rule.rect[0], rule.rect[2], rule.rect[3]], [look[0], look[2], hairline_width]);
        assert_eq!([sub.rect[0], sub.rect[2]], [look[0], look[2]], "the sub-row is not indented");
        assert_eq!(sub.border_width, 0.0);
        assert_eq!(rule.fill, crate::look::tokens(dark).color("text-primary").alpha(0.08));
        let track = item(&rt, "settings-look-ground");
        assert_eq!(track.role, "radiogroup");
        assert_eq!(track.label.as_deref(), Some("What the glass shows through it"));
        assert!((track.rect[0] + track.rect[2] - (sub.rect[0] + sub.rect[2])).abs() < 0.02);
    }
}

// case: LookSetting.tsx:59–76, both Look choices use the same row and Liquid alone exposes Behind the glass
#[test]
fn the_look_radio_writes_the_choice_in_place() {
    let mut rt = look_drawn(LookChoice::Standard, true);
    let group = item(&rt, "settings-look");
    assert_eq!(group.role, "radiogroup");
    assert_eq!(group.label.as_deref(), Some("How the window is drawn"));
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("settings-look-ground")));
    press(&mut rt, "settings-look-liquid");
    for _ in 0..36 { rt.frame(0.016); }
    assert_eq!(rt.state.settings_panel.look, LookChoice::Liquid, "the real Look radio writes Liquid");
    assert_eq!(item(&rt, "settings-look-ground").role, "radiogroup");
    press(&mut rt, "settings-look-standard");
    for _ in 0..36 { rt.frame(0.016); }
    assert_eq!(rt.state.settings_panel.look, LookChoice::Standard, "the real Look radio writes Standard");
    assert!(!rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("settings-look-ground")));
}

// case: LookSetting.tsx:82–95, each ground radio changes what the glass shows
#[test]
fn the_ground_radio_writes_only_the_ground_and_does_not_leave_appearance() {
    let mut rt = look_drawn(LookChoice::Liquid, false);
    press(&mut rt, "settings-ground-rainbow");
    rt.frame(0.016);
    assert_eq!(rt.state.settings_panel.glass_ground, GlassGround::Rainbow, "the ground press writes Rainbow");
    assert_eq!(rt.state.settings_panel.look, LookChoice::Liquid);
    assert!(appearance_active(&rt.state));
    press(&mut rt, "settings-ground-desktop");
    rt.frame(0.016);
    assert_eq!(rt.state.settings_panel.glass_ground, GlassGround::Desktop);
}

// case: LookSetting.tsx:50, 76; an unavailable Look control cannot apply a press from the old pane
#[test]
fn a_ground_press_from_a_frame_that_no_longer_has_glass_is_ignored() {
    let mut rt = look_drawn(LookChoice::Liquid, true);
    let (x, y) = rt.find("settings-ground-rainbow").unwrap();
    rt.pointer_down(x, y);
    rt.state.settings_panel.look = LookChoice::Standard;
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.settings_panel.glass_ground, GlassGround::Desktop, "a stale ground press cannot set Rainbow");
}
