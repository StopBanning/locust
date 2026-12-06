//! Geometry and actual presses for the release list and upgrade splash. See Electron's WhatsNew.tsx and shell.css.
use super::*;
use rune::{Env, Runtime};

fn window(s: State, height: f32) -> Runtime<State> {
    let mut rt = Runtime::new(s, crate::view, (1200.0, height), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.0);
    rt
}

fn settings() -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::WhatsNew);
    s.home.changelog = changelog::entries(
        &(0..17).map(|n| format!("## 0.{}.0 - 2026-09-23\n\n### New\n\n- Change {n}.\n", 281 - n))
            .collect::<String>(),
    );
    s.home.changelog_read = true;
    s.home.changelog_shown = 12;
    window(s, 2900.0)
}

fn splash() -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Home);
    s.home.current_version = "0.281.0".into();
    s.home.splash_open = true;
    s.home.splash_entries = changelog::entries("## 0.281.0 - 2026-09-23\n\n### New\n\n- Every version.\n");
    window(s, 750.0)
}

fn item(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("window did not draw {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = item(rt, key).visible;
    assert!(w > 0.0 && h > 0.0, "visible hit target for {key}");
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.frame(0.1);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
}

#[test]
fn dates_and_badges_fill_a_release_and_later_releases_have_a_rule() {
    // CSS-derived: shell.css:6051–6086; default text size and radius from tokens.css.
    let rt = settings();
    let release = item(&rt, "release-0.281.0");
    let second = item(&rt, "release-0.280.0");
    let date = item(&rt, "release-date-0.281.0");
    let badge = item(&rt, "release-version-0.281.0");
    assert_eq!(release.border_width, 0.0);
    assert_eq!(second.border_width, 1.0);
    assert_eq!(badge.border_width, 1.0);
    assert_eq!(badge.radius, 7.0);
    assert!(badge.rect[0] >= date.rect[0] + date.rect[2] + 16.0);
    assert!((badge.rect[0] + badge.rect[2] - release.rect[0] - release.rect[2]).abs() < 1.0);
}

#[test]
fn older_versions_are_offered_with_a_real_outlined_button() {
    // The older-versions entry is already named in whats_new_reads_tests.rs.
    // CSS-derived: shell.css:686–707,6106–6109.
    let rt = settings();
    let button = item(&rt, "whats-new-older");
    assert_eq!(button.rect[3], 30.0);
    assert_eq!(button.border_width, 1.0);
    assert_eq!(button.role, "button");
    assert_eq!(button.label.as_deref(), Some("Show older versions"));
}

#[test]
fn the_splash_uses_a_close_target_and_two_distinct_footer_buttons() {
    // CSS-derived: shell.css:6112–6114,10705–10735,10753–10793,11262–11270,11317–11336.
    let rt = splash();
    let panel = item(&rt, "whats-new-splash");
    // .lc-dialog at 10705 follows .lc-whatsnew__splash at 6112 with equal specificity.
    assert_eq!(panel.rect[2], 560.0);
    assert_eq!(panel.radius, 14.0);
    assert_eq!(panel.border_width, 1.0);
    let close = item(&rt, "whats-new-close");
    assert_eq!(&close.rect[2..], &[28.0, 28.0]);
    assert_eq!(close.label.as_deref(), Some("Close"));
    assert!(close.text.is_none());
    let head = item(&rt, "whats-new-head");
    assert_eq!(head.rect[3], 56.0);
    assert_eq!(head.rect[0] - panel.rect[0], 1.0);
    assert_eq!(item(&rt, "whats-new-foot").rect[3], 57.0);
    assert_eq!(item(&rt, "whats-new-all").rect[3], 30.0);
    assert_eq!(item(&rt, "whats-new-all").border_width, 1.0);
    assert_eq!(item(&rt, "whats-new-got-it").rect[3], 32.0);
}

#[test]
fn pressing_close_dismisses_the_splash() {
    // WhatsNew.tsx:104–106 invokes onClose; App.tsx:11589–11591 closes the splash.
    let mut rt = splash();
    press(&mut rt, "whats-new-close");
    assert!(!rt.state.home.splash_open);
}

#[test]
fn got_it_dismisses_the_splash_without_opening_settings() {
    // WhatsNew.tsx:116–118 invokes onClose; App.tsx:11589–11591 closes the splash.
    let mut rt = splash();
    press(&mut rt, "whats-new-got-it");
    assert!(!rt.state.home.splash_open);
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Settings));
}

#[test]
fn seeing_every_version_closes_the_splash_and_opens_its_settings_page() {
    // App.tsx:11592–11597 selects the changelog rather than the general settings page.
    let mut rt = splash();
    press(&mut rt, "whats-new-all");
    assert!(!rt.state.home.splash_open);
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings));
    assert_eq!(rt.state.settings_panel.page, Some(crate::settings_pages::SettingsPageId::WhatsNew));
}
