//! Big Brother M10: the theme segment's thumb slides to the new choice. Electron moves the chosen segment's raised look
//! (`.lc-segmented > .lc-button.is-active`, shell.css:3630-3635) from one segment to the next over the segment's own
//! transition, `background …, box-shadow var(--lc-motion-hover) var(--lc-ease)` (shell.css:3624; tokens.css:586 140 ms,
//! :588 `ease`); one thumb travelling that far over that time is the slide. `.lc-segmented` itself has no transition
//! (shell.css:3598-3608), so Big Brother's ~150 ms is not used. In the real Settings window, Appearance.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const STEP: f64 = 1.0 / 120.0;
const TRACK: &str = "settings-theme-choice";
const THUMB: &str = "settings-theme-choice-thumb";

fn view(s: &State, _: &mut Cx<State>) -> El {
    super::view(s, &Palette::new(s.appearance.unwrap_or(true)))
}

fn window() -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Appearance);
    s.settings_panel.theme = ThemeChoice::Dark;
    s.appearance = Some(true);
    let mut rt = Runtime::new(s, view, (1200.0, 900.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt
}

fn item(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).all(|k| (a[k] - b[k]).abs() < 0.01)
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let r = item(rt, key).rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
}

/// CSS `ease` (`cubic-bezier(0.25, 0.1, 0.25, 1)`) at time fraction `t`.
fn ease(t: f32) -> f32 {
    let (x1, y1, x2, y2) = (0.25_f32, 0.1_f32, 0.25_f32, 1.0_f32);
    let bez = |a: f32, b: f32, s: f32| 3.0 * a * s * (1.0 - s) * (1.0 - s) + 3.0 * b * s * s * (1.0 - s) + s * s * s;
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if bez(x1, x2, mid) < t { lo = mid } else { hi = mid }
    }
    bez(y1, y2, (lo + hi) / 2.0)
}

// case: shell.css:3624 + 3630-3635 (the raised look moves over --lc-motion-hover, tokens.css:586, on --lc-ease,
// tokens.css:588): pressing Light, the thumb passes through the positions between Dark and Light, never past them,
// on the ease curve, and lands under Light at 140 ms, its size that of the segment it is under.
#[test]
fn the_thumb_passes_through_the_positions_in_between() {
    let mut rt = window();
    let dark = item(&rt, "settings-theme-dark").rect;
    let light = item(&rt, "settings-theme-light").rect;
    let track = item(&rt, TRACK).rect;
    let thumb = item(&rt, THUMB).rect;
    assert!(near(thumb, dark), "at rest the thumb is under the chosen segment: {thumb:?} {dark:?}");
    assert!(thumb[0] > track[0] && thumb[0] + thumb[2] < track[0] + track[2], "inside its track");
    let thumb_fill = crate::look::tokens(true).color("segment-thumb");
    assert_eq!(item(&rt, "settings-theme-dark").fill, thumb_fill, "at rest the chosen segment is raised itself, as Electron's is");

    press(&mut rt, "settings-theme-light");
    let mut xs = vec![];
    let mut t = 0.0;
    while t < 0.2 {
        rt.frame(STEP);
        t += STEP;
        xs.push((t as f32, item(&rt, THUMB).rect[0]));
        if t < 0.12 {
            // While the thumb travels, Light is not raised ahead of it: Light's own look stays out (in the light
            // theme the window is fading to, segment-thumb is the light token).
            let light_thumb = crate::look::tokens(false).color("segment-thumb");
            assert!(item(&rt, "settings-theme-light").fill.a < 0.5 * light_thumb.a, "at {t:.3} s Light is not raised before the thumb gets there");
        }
    }
    let between: Vec<_> = xs.iter().filter(|(_, x)| *x > dark[0] + 0.5 && *x < light[0] - 0.5).collect();
    assert!(between.len() >= 8, "the thumb passes through the positions in between: {xs:?}");
    assert!(xs.windows(2).all(|w| w[1].1 >= w[0].1 - 1e-3), "it only moves one way: {xs:?}");
    assert!(xs.iter().all(|(_, x)| *x <= light[0] + 1e-3), "it never passes Light: {xs:?}");
    let half = xs.iter().min_by(|a, b| (a.0 - 0.07).abs().total_cmp(&(b.0 - 0.07).abs())).unwrap();
    let done = (half.1 - dark[0]) / (light[0] - dark[0]);
    let want = ease(half.0 / crate::look::motion::SEGMENT_THUMB_SLIDE_SECONDS);
    assert!((done - want).abs() < 0.1, "on --lc-ease: {done} of the way at {} s, ease says {want}", half.0);
    let landed = xs.iter().find(|(_, x)| (*x - light[0]).abs() < 0.01).expect("it lands under Light");
    assert!(landed.0 <= 0.15 && landed.0 >= 0.13, "it lands at 140 ms, not {} s", landed.0);
    assert!(near(item(&rt, THUMB).rect, light), "and takes Light's place and size: {:?}", item(&rt, THUMB).rect);
    assert_eq!(crate::look::motion::SEGMENT_THUMB_SLIDE_SECONDS, crate::look::motion::SEGMENT_HOVER_SECONDS);
    // Once it has landed, Light owns its raised look again and Dark has none.
    for _ in 0..60 {
        rt.frame(STEP);
    }
    assert_eq!(item(&rt, "settings-theme-light").fill, crate::look::tokens(false).color("segment-thumb"), "Light is raised itself at rest");
    assert_eq!(item(&rt, "settings-theme-dark").fill, Color::TRANSPARENT, "and Dark is not");
    assert!(!rt.frame(STEP), "and nothing moves");
}
