//! Geometry and actual presses for the release list and upgrade splash. See Electron's WhatsNew.tsx and shell.css.
use super::*;
use rune::{Env, Runtime};

fn window(s: State, height: f32) -> Runtime<State> {
    let mut rt = Runtime::with_text(s, crate::view, (1200.0, height), Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    for _ in 0..12 { rt.frame(0.05); }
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

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const APP: &str = include_str!("../../../desktop/src/renderer/src/App.tsx");
const WHATS_NEW: &str = include_str!("../../../desktop/src/renderer/src/components/WhatsNew.tsx");

fn declaration(source: &'static str, selector: &str, name: &str) -> &'static str {
    let block = source.split_once(selector).unwrap().1.split_once('}').unwrap().0;
    let text = block.lines().map(str::trim).find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
        .unwrap_or_else(|| panic!("no {name} in {selector}")).trim().trim_end_matches(';');
    text
}

fn css_px(value: &str) -> f32 {
    value.strip_suffix("px").unwrap().parse().unwrap()
}

fn compare_token(rule: &str, prop: &str, expected: &str) {
    assert_eq!(declaration(CSS, rule, prop), format!("var(--lc-{expected})"));
}

// case: WhatsNew.tsx:64–66, shell.css:12872–12876 — reading and missing are the same secondary note.
#[test]
fn job156_both_changelog_notes_use_the_settings_note_ink_and_face() {
    compare_token(".lc-settings__note {", "font-size", "text-description");
    compare_token(".lc-settings__note {", "color", "text-secondary");
    for read in [false, true] {
        let mut s = State::default();
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::WhatsNew);
        s.home.changelog_read = read;
        let rt = window(s, 900.0);
        let words = if read { changelog::EMPTY } else { changelog::READING };
        assert!(WHATS_NEW.contains(words));
        let note = rt.elements().into_iter().find(|el| !el.exiting && el.text.as_deref() == Some(words)).expect("the visible note");
        let l = crate::look::controls::Look::new(true);
        assert_eq!(note.text_color, Some(l.c("text-secondary")), "read={read}");
        assert_eq!(note.rect[3], l.t.px("text-description") * type_::LEADING, "{words}");
    }
}

// case: shell.css:10661–10670,10705–10717 — the scrim neither covers nor clips the titlebar.
#[test]
fn job156_whats_new_scrim_starts_below_the_titlebar_and_uses_the_theme_overlay() {
    compare_token(".lc-scrim {", "background", "overlay-scrim");
    let mut rt = splash();
    for dark in [true, false] {
        rt.update(|s, _| s.appearance = Some(dark));
        for _ in 0..6 { rt.frame(0.1); }
        let top = item(&rt, "titlebar");
        let panel = item(&rt, "whats-new-splash");
        let scrim = item(&rt, "dialog-scrim-splash");
        let l = crate::look::controls::Look::new(dark);
        assert_eq!(scrim.rect[1], top.rect[1] + top.rect[3]);
        assert_eq!(scrim.fill, l.c("overlay-scrim"));
        assert!((panel.rect[1] + panel.rect[3] / 2.0 - scrim.rect[1] - scrim.rect[3] / 2.0).abs() < 1.0);
        assert_eq!(panel.fill, l.c("bg-raised-2"));
    }
}

// case: shell.css:10753–10783 — distinct rest, hover, and active inks on the dialog Close.
#[test]
fn job156_whats_new_close_has_distinct_rest_hover_and_active_states() {
    compare_token(".lc-dialog__close:hover {", "background", "hover-surface-strong");
    compare_token(".lc-dialog__close:active {", "background", "lime-tint-strong");
    let mut rt = splash();
    let c = item(&rt, "whats-new-close");
    assert_eq!(c.fill, rune::Color::TRANSPARENT);
    let [x, y, w, h] = c.rect;
    let point = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(point.0, point.1);
    for _ in 0..8 { rt.frame(0.06); }
    let l = crate::look::controls::Look::new(true);
    assert!(same_colour(rt.painted_fill("whats-new-close").unwrap(), l.c("hover-surface-strong")));
    rt.pointer_down(point.0, point.1);
    for _ in 0..8 { rt.frame(0.06); }
    assert!(same_colour(rt.painted_fill("whats-new-close").unwrap(), l.c("lime-tint-strong")));
}

// case: shell.css:6064–6076,10729–10734 — both sizes come from the UI, not an em approximation.
#[test]
fn job156_release_heading_and_splash_title_line_boxes_follow_the_selected_sizes() {
    let normal = declaration(CSS, ".lc-release__date {", "font-size");
    assert_eq!(normal, "var(--lc-text-prose)");
    let size = css_px(declaration(TOKENS, ":root {", "--lc-text-prose"));
    let rt = settings();
    let date = item(&rt, "release-date-0.281.0");
    assert!((date.rect[3] - size * type_::LEADING).abs() < 0.01, "date height {}", date.rect[3]);
    let rt = splash();
    let size = css_px(declaration(CSS, ".lc-dialog__title {", "font-size"));
    let title = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(changelog::SPLASH_TITLE)).unwrap();
    assert!((title.rect[3] - size * type_::LEADING).abs() < 0.01, "title height {}", title.rect[3]);
}

// case: WhatsNew.tsx:64–66 and main/index.ts:9456–9476 — missing source is not a synthetic release.
#[test]
fn job156_unreadable_installed_changelog_draws_only_the_missing_note() {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::WhatsNew);
    changelog::test_missing_notes();
    refresh_changelog(&mut s);
    let rt = window(s, 900.0);
    assert!(rt.elements().into_iter().any(|el| el.text.as_deref() == Some(changelog::EMPTY)));
    assert!(rt.elements().into_iter().all(|el| !el.key.as_deref().is_some_and(|k| k.starts_with("release-"))));
}


fn same_colour(a: rune::Color, b: rune::Color) -> bool {
    a.premul(1.0).into_iter().zip(b.premul(1.0)).all(|(a, b)| (a - b).abs() < 0.002)
}

fn settled(rt: &mut Runtime<State>) {
    for _ in 0..12 { rt.frame(0.05); }
}

// case: WhatsNew.tsx:72–75,113–119; shell.css:686–707,11317–11336 — each real footer button
// keeps its own rest and hover grounds, and both button styles retain the pressed scale.
#[test]
fn job156_release_buttons_use_their_distinct_hover_grounds_and_pressed_scale() {
    for (key, rest, hover, mut rt) in [
        ("whats-new-older", "bg-control", "hover-surface", settings()),
        ("whats-new-all", "bg-control", "hover-surface", splash()),
        ("whats-new-got-it", "primary-bg", "primary-bg-hover", splash()),
    ] {
        let l = crate::look::controls::Look::new(true);
        assert!(same_colour(rt.painted_fill(key).unwrap(), l.c(rest)), "{key} rest");
        let (x, y) = rt.find(key).expect("a visible action");
        rt.pointer_move(x, y);
        settled(&mut rt);
        assert!(same_colour(rt.painted_fill(key).unwrap(), l.c(hover)), "{key} hover");
        rt.pointer_down(x, y);
        settled(&mut rt);
        let rule = if key == "whats-new-got-it" { ".lc-primarybutton:active:not(:disabled) {" } else { ".lc-button:active:not(:disabled) {" };
        let expected = declaration(CSS, rule, "transform").trim_start_matches("scale(").trim_end_matches(')').parse::<f32>().unwrap();
        assert!((rt.presented_pose(key).unwrap().scale() - expected).abs() < 0.003, "{key} pressed");
    }
}

// case: tokens.css:1003–1023; WhatsNew.tsx:94–98 — a keyboard ring on Close, gone after a pointer press.
#[test]
fn job156_splash_close_keeps_its_keyboard_only_focus_ring() {
    let mut rt = splash();
    rt.set_tab_visits_controls(true);
    let key = "whats-new-close";
    rt.key(KeyEvent { key: Key::Tab, mods: rune::Mods::default() });
    settled(&mut rt);
    let e = item(&rt, key);
    assert!(e.focus_visible, "Close is first in modal visitation");
    let l = crate::look::controls::Look::new(true);
    let key_ring = l.c("focus-ring");
    let [x, y, w, h] = e.rect;
    let ring_drawn = |rt: &Runtime<State>| rt.instances.iter().any(|i| {
        (i.rect[0] - x + 4.0).abs() < 0.8 && (i.rect[1] - y + 4.0).abs() < 0.8 &&
        (i.rect[2] - w - 8.0).abs() < 0.8 && i.border.into_iter().zip(key_ring.premul(1.0)).all(|(a,b)| (a-b).abs() < 0.02)
    });
    assert!(ring_drawn(&rt), "the two-point ring is painted two points outside the control");
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    settled(&mut rt);
    assert!(!item(&rt, key).focus_visible, "pointer press suppresses the focus-visible state");
    assert!(!ring_drawn(&rt));
}
