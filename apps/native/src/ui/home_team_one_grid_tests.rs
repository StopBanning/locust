//! Home laid out as Electron's FirstLaunch.tsx lays it: the team in one grid (HomeTeam.tsx:102), the folder strip
//! after it (`teamAndFolder`, FirstLaunch.tsx:972-985), the starters' head with no line under it (StarterList.tsx:112),
//! no close button of Home's own, and still bots that follow the plush switch (botLook.ts `plush`).

use super::*;

fn drawn(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| home_view(s, &Palette::new(true)), (1215.0, 1600.0), rune::Env::new(true, 1.0));
    for _ in 0..12 {
        rt.frame(0.25);
    }
    rt
}

fn rect(rt: &rune::Runtime<State>, key: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect).unwrap_or_else(|| panic!("no {key}"))
}

fn words(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn scene() -> State {
    let mut s = State::default();
    home_scene(&mut s);
    // FirstLaunch.tsx:646–652,871–873 mounts starters once discovery has folded.
    crate::scenes::seed_picture_agents(&mut s);
    s.home.splash_open = false;
    s.home.splash_entries.clear();
    s
}

#[test]
fn a_working_teammate_stays_in_the_one_team_grid_with_no_urgency_heads() {
    let mut s = scene();
    assert!(s.teammates.len() >= 3, "the scene has a team");
    s.teammates[0].busy = true;
    let ids: Vec<String> = s.teammates.iter().map(|m| m.id.clone()).collect();
    let rt = drawn(s);
    let grid = rect(&rt, "home-team-grid");
    for id in &ids {
        let card = rect(&rt, &format!("home-card-{id}"));
        assert!(card[1] >= grid[1] - 0.5 && card[1] + card[3] <= grid[1] + grid[3] + 0.5, "{id}'s card {card:?} is in the grid {grid:?}");
    }
    let shown = words(&rt);
    for head in ["Working", "Ready", "Needs you", "Just finished"] {
        assert!(!shown.iter().any(|w| w == head), "no {head:?} head on Home: {shown:?}");
    }
}

#[test]
fn the_missing_folder_strip_comes_after_the_team_and_before_the_starters() {
    let rt = drawn(scene());
    let team = rect(&rt, "home-team");
    let strip = rect(&rt, "home-folder-strip");
    let starter = rt.elements().into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("starter-") && !k.starts_with("starter-compare-"))).map(|e| e.rect).expect("a starter");
    assert!(strip[1] >= team[1] + team[3] - 0.5, "strip {strip:?} below the team {team:?}");
    assert!(starter[1] >= strip[1] + strip[3] - 0.5, "starters {starter:?} below the strip {strip:?}");
}

#[test]
fn home_has_no_close_row_and_no_idle_teammate_line_under_its_starters() {
    let rt = drawn(scene());
    assert!(rt.find("home-close-row").is_none(), "Home has no close button of its own");
    let shown = words(&rt);
    assert!(!shown.iter().any(|w| w.contains(crate::starters::PICK_ONE)), "{shown:?}");
    assert!(shown.iter().any(|w| w == crate::starters::START_A_CONVERSATION), "{shown:?}");
}

#[test]
fn a_still_bot_takes_the_plush_finish_when_the_switch_is_on() {
    let l = crate::look::controls::Look::new(true);
    let id = "tm_plush_still";
    crate::look::faces::set_plush(false);
    let _ = crate::look::faces::face(None, id, "Plush", None, 40.0, false, &l);
    let plastic = format!("{:?}", crate::look::faces::drawn_still_body(id).expect("a body"));
    crate::look::faces::set_plush(true);
    let _ = crate::look::faces::face(None, id, "Plush", None, 40.0, false, &l);
    let plush = format!("{:?}", crate::look::faces::drawn_still_body(id).expect("a body"));
    crate::look::faces::set_plush(false);
    assert!(plastic != plush, "the plush switch changes a still bot's body");
    let (shape, _, hue) = crate::look::faces::bot_of(id, None);
    let wanted = crate::look::bots::bot_body::static_bot_body(&shape, &hue, 40.0, true, false, crate::look::bots::bot_body::BODY_SCALE);
    assert!(plush == format!("{wanted:?}"), "a still bot under plush is the plush body");
}

#[test]
fn the_window_sets_the_plush_switch_from_the_stored_setting_every_frame() {
    for on in [true, false] {
        crate::look::faces::set_plush(!on);
        let mut s = scene();
        s.settings_panel.settings.plush = on;
        let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0));
        rt.frame(0.1);
        assert_eq!(crate::look::faces::plush_on(), on, "the window drew with plush {on}");
    }
    crate::look::faces::set_plush(false);
}
