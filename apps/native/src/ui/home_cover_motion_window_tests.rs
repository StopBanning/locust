//! The actual Home poll advances the cover rigs while the cover plays.
use super::*;
use rune::{Env, Runtime};

const BOT: &str = include_str!("../../../desktop/src/renderer/src/components/Bot.tsx");

fn cover() -> Runtime<State> {
    let mut s = State::default();
    s.demo = true;
    s.window_focused = true;
    s.settings_panel.agents = Some(Vec::new());
    s.settings_panel.settings.tube = "off".into();
    crate::pages::show(&mut s, crate::pages::Page::Home);
    let mut rt = Runtime::new(
        s,
        |s, _| home_view(s, &Palette::new(true)),
        (1215.0, 1600.0),
        Env::new(true, 1.0),
    );
    rt.poll = Some(crate::poll);
    rt
}

fn sleeper(rt: &Runtime<State>) -> locust_core::bot_rig::BotAvatarPose {
    rt.state.home.cover_bots.borrow()[2]
        .as_ref()
        .unwrap()
        .snapshot()
        .pose
}

fn at(rt: &mut Runtime<State>, time: f64, dt: f64) {
    COVER_CLOCK.with(|clock| clock.set(Some(time)));
    rt.frame(dt);
}

// case: then moves and draws while it is showing, and only then
#[test]
fn home_advances_the_sleeping_rig_on_the_drawing_beat_and_holds_it_on_blur() {
    let fps: f64 = BOT
        .split_once("export const BOT_FRAMES_PER_SECOND = ")
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mut rt = cover();
    at(&mut rt, 1000.0, 0.0);
    at(&mut rt, 1000.0, 0.0);
    let first = sleeper(&rt);
    for frame in 1..=fps as u32 {
        at(&mut rt, 1000.0 + f64::from(frame) / fps, 1.0 / fps);
    }
    assert_ne!(
        sleeper(&rt),
        first,
        "Home's own poll moves the visible sleeper"
    );
    rt.update(|s, _| s.window_focused = false);
    at(&mut rt, 1001.0, 0.0);
    let held = sleeper(&rt);
    at(&mut rt, 1002.0, 1.0);
    assert_eq!(sleeper(&rt), held, "paused Home holds its frame");
    COVER_CLOCK.with(|clock| clock.set(None));
}

// case: the cover's bots keep the bodies they painted while the cover turns ready
#[test]
fn a_cover_turning_ready_keeps_its_painted_bodies() {
    let mut rt = cover();
    rt.update(|s, _| s.settings_panel.agents = None);
    at(&mut rt, 1000.0, 0.0);
    at(&mut rt, 1000.0, 0.0);
    let painted = crate::look::cover_bots::PICTURES_PAINTED.with(std::cell::Cell::get);
    assert!(painted >= 3, "each bot is painted once while the cover is still: {painted}");
    rt.update(|s, _| s.settings_panel.agents = Some(Vec::new()));
    at(&mut rt, 1000.0, 0.0);
    at(&mut rt, 1000.0, 0.0);
    assert_eq!(
        crate::look::cover_bots::PICTURES_PAINTED.with(std::cell::Cell::get),
        painted,
        "the same bodies are shown, not painted again"
    );
    COVER_CLOCK.with(|clock| clock.set(None));
}
