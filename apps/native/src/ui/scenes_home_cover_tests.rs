//! Row 16 (`home-cover`): Home with its cover unobstructed (splash dismissed, agents ready), rendered beside
//! Electron's `HomeCover.tsx` (claim line, lower-edge glass glow, shaded plastic bots).
use super::*;
use rune::{Env, Runtime};

const ELECTRON_REFS: &str = include_str!("../../scripts/electron-refs.mjs");
const HOME_COVER_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/HomeCover.tsx");

#[test]
fn home_cover_scene_draws_claim_line_glass_and_three_bots_without_splash() {
    assert!(
        HOME_COVER_TSX.contains("Autonomous teammates on your own machine"),
        "HomeCover.tsx carries the claim line"
    );
    let mut s = State::default();
    home_cover_scene(&mut s);
    assert!(!s.home.splash_open, "home_cover_scene dismisses the What's New splash");
    assert!(
        !s.recent.iter().any(|r| r.state == "running"),
        "home_cover_scene has no running conversation so the cover shows the claim line"
    );
    assert!(
        s.teammates.iter().all(|t| !t.busy),
        "home_cover_scene has no busy teammate so the cover shows the claim line"
    );
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    for _ in 0..8 {
        rt.frame(0.125);
    }
    let els: Vec<rune::ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    let find = |key: &str| {
        els.iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("expected element {key:?} on Home cover"))
    };
    let glass = find("home-cover-glass");
    let lockup = find("home-cover-lockup");
    let claim = find("home-cover-line");
    let scan = find("home-cover-scan");
    assert_eq!(claim.text.as_deref(), Some("AUTONOMOUS TEAMMATES ON YOUR OWN MACHINE"));
    assert!(lockup.rect[1] + lockup.rect[3] <= claim.rect[1] + 0.5, "claim sits below lockup");
    assert!(glass.rect[2] > 0.0 && scan.rect[2] > 0.0, "glass and scan layers draw");
    for bot in ["home-cover-face-wren", "home-cover-face-atlas", "home-cover-face-sable"] {
        let face = find(bot);
        assert!(face.rect[2] > 0.0 && face.rect[3] > 0.0, "{bot} draws on the cover");
    }
}

#[test]
fn main_scene_table_registers_home_cover_matching_electron_refs() {
    let (_, build) = crate::SCENES
        .iter()
        .find(|(name, _)| *name == "home-cover")
        .expect("main.rs SCENES must register home-cover");
    let mut s = State::default();
    build(&mut s);
    assert!(crate::pages::is(&s, crate::pages::Page::Home) && !s.home.splash_open, "home-cover opens unobstructed Home");
    assert!(
        ELECTRON_REFS.contains("'home-cover': { theme: 'dark', idle: true, go: ['home'] }"),
        "scripts/electron-refs.mjs SCENES must carry home-cover"
    );
}
