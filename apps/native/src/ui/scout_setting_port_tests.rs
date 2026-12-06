use super::*;
use locust_core::scout::types::{ScoutSettings, ScoutQuietHours};
use crate::scout_cards::tests::{click_key, collect_rt_text};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn state() -> State {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    s.scout.state = Some(ScoutState {
        settings: ScoutSettings { on: true, quiet: Some(ScoutQuietHours { from: 22, to: 7 }), ..Default::default() },
        cards: vec![], look_ids: vec![], last_look_at: None, model_said: None, today: None, notes: vec![],
    });
    s
}

fn settings(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)),
        (1240.0, 2800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn px(selector: &str, property: &str) -> f32 {
    let block = CSS.rsplit_once(&format!("{selector} {{")).unwrap().1.split_once('}').unwrap().0;
    let value = block.lines().find_map(|line| line.trim().strip_prefix(&format!("{property}: "))).unwrap();
    value.trim_end_matches(';').trim_end_matches("px").parse().unwrap()
}

// No Electron test measures this CSS; ScoutSetting.tsx:316–348 mounts the controls on the right.
#[test]
fn scout_settings_show_only_the_chosen_cadence_and_anchor_its_options() {
    let mut rt = settings(state());
    let rows = rt.elements();
    let body = rows.iter().find(|e| e.path.contains("scout-cadence-line") && e.key.as_deref() == Some("scout-subline-copy")).unwrap();
    let control = rows.iter().find(|e| e.key.as_deref() == Some("scout-every")).unwrap();
    let gap = px(".lc-settings__pane .lc-settingline", "gap");
    assert!((control.target[0] - body.target[0] - body.target[2] - gap).abs() <= 0.5);
    assert!(collect_rt_text(&rt).contains("Every 10 minutes"));
    assert!(rt.find("scout-every-30").is_none());
    click_key(&mut rt, "scout-every");
    assert!(rt.find("scout-every-30").is_some());
    assert!(rt.find("scout-every-60").is_some());
}

#[test]
fn scout_quiet_hours_and_notifications_use_the_same_words_on_every_os() {
    let rt = settings(state());
    let words = collect_rt_text(&rt);
    assert!(words.contains("No looks on its own and nothing in Windows. The first look after them catches up on everything."));
    assert!(words.contains("Tell me in Windows"));
    assert!(!words.contains("Desktop notifications"));
}

#[test]
fn scout_away_names_the_first_look_and_quotes_your_private_actions_budget() {
    use locust_core::scout_away::ScoutAwayStatus;
    let mut s = state();
    crate::phone_section::set_scout_away_test_status(&mut s, ScoutAwayStatus::On {
        repo: "org/repo".into(), every: 2, private: true, last_look: None, outdated: false, update: None, message: None,
    });
    let rt = settings(s);
    let words = collect_rt_text(&rt);
    assert!(words.contains("No away look yet: the first comes once your computer is off."));
    assert!(words.contains("2,000 free Actions minutes your private repository gets each month."));
    assert!(words.contains("looks every two hours"));
}

#[test]
fn waiting_scout_names_the_merge_that_starts_its_first_away_look() {
    use locust_core::scout_away::ScoutAwayStatus;
    let mut s = state();
    crate::phone_section::set_scout_away_test_status(&mut s, ScoutAwayStatus::Waiting {
        repo: "org/repo".into(), pr: "https://github.com/org/repo/pull/9".into(), message: None,
    });
    let rt = settings(s);
    let words = collect_rt_text(&rt);
    assert!(words.contains("Merge the pull request in org/repo to start. Locust notices once it is merged."));
    assert!(rt.find("scout-away-open-pr").is_some());
}

#[test]
fn scout_says_when_a_setting_could_not_be_changed() {
    let mut rt = settings(state());
    // No profile is present. The actual press cannot change the on-screen selection.
    click_key(&mut rt, "scout-notify");
    assert!(collect_rt_text(&rt).contains("Scout’s setting was not changed. Try again."));
    assert!(!rt.state.scout.setting_busy);
}


// case: shows the voice, the talk voice, and how often Scout looks
#[test]
fn scout_cadence_select_shows_a_saved_hour_without_opening_it() {
    let mut s = state();
    s.scout.state.as_mut().unwrap().settings.every_minutes = 60;
    let rt = settings(s);
    assert!(collect_rt_text(&rt).contains("Every hour"));
    assert!(rt.find("scout-every").is_some());
    assert!(rt.find("scout-every-60").is_none());
}

// The other half of the test above: with somewhere to save, the press saves and no failure line shows.
#[test]
fn a_scout_setting_with_somewhere_to_save_is_saved_and_says_nothing_went_wrong() {
    let root = std::env::temp_dir().join(format!("locust-scout-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let mut s = state();
    s.data = Some(store);
    let before = s.scout.state.as_ref().unwrap().settings.notify;
    let mut rt = settings(s);
    click_key(&mut rt, "scout-notify");
    let started = std::time::Instant::now();
    while rt.state.scout.setting_busy && started.elapsed() < std::time::Duration::from_secs(20) {
        crate::scout_cards::poll(&mut rt.state);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    rt.frame(0.0);
    assert!(!rt.state.scout.setting_busy, "the save never finished");
    assert_eq!(rt.state.scout.setting_message, None);
    assert!(!collect_rt_text(&rt).contains("Scout’s setting was not changed. Try again."));
    assert_eq!(rt.state.scout.state.as_ref().unwrap().settings.notify, !before);
    let _ = std::fs::remove_dir_all(&root);
}
