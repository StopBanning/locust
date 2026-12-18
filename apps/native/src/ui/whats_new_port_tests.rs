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
    source.match_indices(selector)
        .filter(|(i, _)| *i == 0 || source.as_bytes()[*i - 1] == b'\n')
        .filter_map(|(i, _)| {
            let block = source[i + selector.len()..].split_once('}')?.0;
            block.lines().map(str::trim).find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
        })
        .last().unwrap_or_else(|| panic!("no {name} in {selector}")).trim().trim_end_matches(';')
}

fn css_px(value: &str) -> f32 {
    value.strip_suffix("px").unwrap().parse().unwrap()
}

fn compare_token(rule: &str, prop: &str, expected: &str) {
    assert_eq!(declaration(CSS, rule, prop), format!("var(--lc-{expected})"));
}

// case: WhatsNew.tsx:64–66, shell.css:25743–25759 — the Settings override wins over the base note.
#[test]
fn job156_both_changelog_notes_use_the_settings_note_ink_and_face() {
    let rule = ".lc-settings__pane .lc-settings__note {";
    compare_token(rule, "color", "text-secondary");
    let height = css_px(declaration(CSS, rule, "font-size")) * declaration(CSS, rule, "line-height").parse::<f32>().unwrap();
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
        assert!((note.rect[3] - height).abs() < 0.03, "{words}: expected a {height}px line, got {}", note.rect[3]);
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
    assert!(same_colour(rt.painted_fill("whats-new-close").unwrap(), l.c("hover-surface-strong")), "close hover fill");
    rt.pointer_down(point.0, point.1);
    for _ in 0..8 { rt.frame(0.06); }
    assert!(same_colour(rt.painted_fill("whats-new-close").unwrap(), l.c("lime-tint-strong")), "close active fill");
}

// case: shell.css:6064–6076,10729–10734 — both sizes come from the UI, not an em approximation.
#[test]
fn job156_release_heading_and_splash_title_line_boxes_follow_the_selected_sizes() {
    let normal = declaration(CSS, ".lc-release__date {", "font-size");
    assert_eq!(normal, "var(--lc-text-prose)");
    let size = css_px(declaration(TOKENS, ":root {", "--lc-text-prose"));
    let rt = settings();
    let date = item(&rt, "release-date-0.281.0");
    assert!((date.rect[3] - size * type_::LEADING).abs() < 0.03, "date height {}", date.rect[3]);
    let rt = splash();
    let size = css_px(declaration(CSS, ".lc-dialog__title {", "font-size"));
    let title = rt.elements().into_iter().find(|e| e.text.as_deref() == Some(changelog::SPLASH_TITLE)).unwrap();
    assert!((title.rect[3] - size * type_::LEADING).abs() < 0.03, "title height {}", title.rect[3]);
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
    // Keep just one widget runtime on the test thread's stack. This table
    // carries constructors, not three fully built windows.
    let cases: [(_, _, _, fn() -> Runtime<State>); 3] = [
        ("whats-new-older", "bg-control", "hover-surface", settings),
        ("whats-new-all", "bg-control", "hover-surface", splash),
        ("whats-new-got-it", "primary-bg", "primary-bg-hover", splash),
    ];
    for (key, rest, hover, make) in cases {
        let mut rt = make();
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
    for _ in 0..4 {
        if item(&rt, key).focus_visible { break; }
        rt.key(Key::Tab.into());
        settled(&mut rt);
    }
    let e = item(&rt, key);
    assert!(e.focus_visible, "Tab visits Close while the modal holds focus");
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

struct SeenProfile(std::path::PathBuf);
impl SeenProfile {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("whats-new-{}", locust_core::invariants::unique_nanos()));
        Self(path)
    }

    fn store(&self) -> crate::store::Store {
        crate::store::Store::new(self.0.join("native"), self.0.join("electron")).unwrap()
    }

    fn stamp(&self) -> String {
        let file = self.store().root().join("seen-version.json");
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        value["version"].as_str().unwrap().to_owned()
    }
}

impl Drop for SeenProfile {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

const UPGRADE_NOTES: &str = "## 0.281.0 - 2026-09-23\n\n<!-- big -->\n\n### New\n\n- A big change.\n\n## 0.280.0\n\n- A quieter change.\n";

fn opening_upgrade(profile: &SeenProfile, page: crate::pages::Page) -> State {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    s.demo = false;
    s.browser.initialized = true;
    s.home.current_version = "0.281.0".into();
    s.data = Some(profile.store());
    crate::pages::show(&mut s, page);
    changelog::test_notes(UPGRADE_NOTES.to_owned());
    refresh_changelog(&mut s);
    s
}

fn data_poll(rt: &mut Runtime<State>) {
    rt.update_if(|s, tx| crate::poll_data(s, 1.0, tx));
    settled(rt);
}

// case: App.tsx:8969–8970,8987–9007; main/index.ts:9438–9445,9474–9486. Held big updates
// do not spend the previous version until the ready workroom draws them.
#[test]
fn job156_a_big_update_waits_for_readiness_and_the_workroom_then_stays_seen_across_windows() {
    use crate::pages::Page;
    assert!(APP.contains("&& !noRuntimeReady && shownKey === undefined"));
    let profile = SeenProfile::new();
    profile.store().save_json("seen-version.json", &serde_json::json!({"version":"0.280.0"})).unwrap();
    let mut rt = window(opening_upgrade(&profile, Page::Settings), 900.0);
    data_poll(&mut rt);
    assert!(rt.find("whats-new-splash").is_none(), "a read does not show the splash");
    assert_eq!(profile.stamp(), "0.280.0");
    rt.update(|s, _| crate::scenes::seed_picture_agents(s));
    data_poll(&mut rt);
    assert!(rt.find("whats-new-splash").is_none(), "Settings is not the workroom");
    assert_eq!(profile.stamp(), "0.280.0");
    rt.update(|s, _| {
        s.settings_panel.agents = None;
        crate::pages::show(s, Page::Home);
    });
    data_poll(&mut rt);
    assert!(rt.find("whats-new-splash").is_none(), "a workroom with no usable runtime holds the splash");
    assert_eq!(profile.stamp(), "0.280.0");
    rt.update(|s, _| crate::scenes::seed_picture_agents(s));
    data_poll(&mut rt);
    assert!(rt.find("whats-new-splash").is_some(), "seeing Home with a ready runtime shows the big change");
    assert_eq!(profile.stamp(), "0.281.0", "seen before dismissal");
    press(&mut rt, "whats-new-got-it");
    data_poll(&mut rt);
    assert!(rt.find("whats-new-splash").is_none(), "dismissal stays dismissed");
    let mut s = opening_upgrade(&profile, Page::Home);
    crate::scenes::seed_picture_agents(&mut s);
    let mut rt = window(s, 900.0);
    data_poll(&mut rt);
    assert!(rt.find("whats-new-splash").is_none(), "the next window reads the saved version");
}

// case: App.tsx:8987–9007 — an ordinary update spends after the workroom qualifies without opening a dialog.
#[test]
fn job156_a_small_update_marks_the_workroom_seen_without_an_upgrade_dialog() {
    use crate::pages::Page;
    let profile = SeenProfile::new();
    profile.store().save_json("seen-version.json", &serde_json::json!({"version":"0.280.0"})).unwrap();
    let mut s = opening_upgrade(&profile, Page::Home);
    crate::scenes::seed_picture_agents(&mut s);
    changelog::test_notes(UPGRADE_NOTES.replace("<!-- big -->", ""));
    refresh_changelog(&mut s);
    let mut rt = window(s, 900.0);
    data_poll(&mut rt);
    assert!(rt.find("whats-new-splash").is_none());
    assert_eq!(profile.stamp(), "0.281.0");
}

// case: shell.css:10705–10717,10785–10794 — a short viewport keeps both buttons visible while the release scrolls.
#[test]
fn job156_a_long_splash_scrolls_just_its_body_in_a_short_window() {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Home);
    s.home.splash_open = true;
    s.home.splash_entries = changelog::entries(&format!("{}{}", UPGRADE_NOTES, "Another paragraph.\n\n".repeat(35)));
    let mut rt = window(s, 420.0);
    let body = item(&rt, "whats-new-body");
    let head = item(&rt, "whats-new-head");
    let foot = item(&rt, "whats-new-foot");
    let panel = item(&rt, "whats-new-splash");
    let l = crate::look::controls::Look::new(true);
    assert!(panel.rect[3] <= 420.0 - l.t.px("titlebar-height") - l.t.px("space-8") + 0.5, "the panel is capped");
    let (x, y) = (body.rect[0] + body.rect[2] / 2.0, body.rect[1] + body.rect[3] / 2.0);
    rt.pointer_move(x, y);
    rt.wheel(x, y, -240.0);
    settled(&mut rt);
    assert_eq!(item(&rt, "whats-new-head").rect, head.rect);
    assert_eq!(item(&rt, "whats-new-foot").rect, foot.rect);
    assert_eq!(item(&rt, "whats-new-got-it").visible[3], 32.0);
    assert!(rt.elements().iter().any(|e| e.path.contains("/whats-new-body/") && e.scrolled[1].abs() > 5.0),
        "the release and not its containing controls scrolls");
}

// Opt-in only: draw the true window and crop the active component, never paint a substitute ground.
#[test]
fn render_job156_whats_new() {
    let Some(out) = std::env::var_os("LOCUST_JOB156_WHATS_NEW").map(std::path::PathBuf::from) else { return };
    std::fs::create_dir_all(&out).unwrap();
    fn base(mode: &str) -> State {
        use crate::pages::Page;
        let mut s = State::default();
        s.demo = true;
        let splash = mode.starts_with("upgrade");
        crate::pages::show(&mut s, if splash { Page::Home } else { Page::Settings });
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::WhatsNew);
        s.home.current_version = if mode == "loading" { "".into() } else { "0.281.0".into() };
        s.home.changelog_read = mode != "loading";
        if splash {
            s.home.splash_entries = changelog::entries(UPGRADE_NOTES);
            s.home.splash_entries.truncate(1);
            s.home.splash_open = true;
        } else if mode.starts_with("list") {
            let older = (269..=279).rev().map(|version| format!("## 0.{version}.0\n\n- An older change.\n\n")).collect::<String>();
            s.home.changelog = changelog::entries(&format!("{UPGRADE_NOTES}{older}"));
            s.home.changelog_shown = if mode == "list-full" { 13 } else { changelog::WHATS_NEW_PAGE };
        }
        s
    }
    for theme in ["dark", "light"] {
        for (mode, init, crop, target, event) in [
            ("list-rest", (|| base("list-rest")) as fn() -> State, "whats-new-list", "", ""),
            ("list-hover", || base("list-hover"), "whats-new-list", "whats-new-older", "move"),
            ("list-pressed", || base("list-pressed"), "whats-new-list", "whats-new-older", "down"),
            ("list-focus", || base("list-focus"), "whats-new-list", "whats-new-older", "tab"),
            ("list-full", || base("list-full"), "whats-new-list", "", ""),
            ("missing", || base("missing"), "whats-new-note", "", ""),
            ("loading", || base("loading"), "whats-new-note", "", ""),
            ("upgrade-rest", || base("upgrade-rest"), "whats-new-splash", "", ""),
            ("upgrade-close-hover", || base("upgrade-close-hover"), "whats-new-splash", "whats-new-close", "move"),
            ("upgrade-close-held", || base("upgrade-close-held"), "whats-new-splash", "whats-new-close", "down"),
            ("upgrade-close-focus", || base("upgrade-close-focus"), "whats-new-splash", "whats-new-close", "tab"),
            ("upgrade-see-hover", || base("upgrade-see-hover"), "whats-new-splash", "whats-new-all", "move"),
            ("upgrade-see-held", || base("upgrade-see-held"), "whats-new-splash", "whats-new-all", "down"),
            ("upgrade-see-focus", || base("upgrade-see-focus"), "whats-new-splash", "whats-new-all", "tab"),
            ("upgrade-got-hover", || base("upgrade-got-hover"), "whats-new-splash", "whats-new-got-it", "move"),
            ("upgrade-got-held", || base("upgrade-got-held"), "whats-new-splash", "whats-new-got-it", "down"),
            ("upgrade-got-focus", || base("upgrade-got-focus"), "whats-new-splash", "whats-new-got-it", "tab"),
        ] {
            let height = if mode.starts_with("list") { 2200.0 } else { 820.0 };
            let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
                ..rune::tooling::AppSpec::new("What's New", (1215.0, height), init, crate::view)
            };
            let file = out.join(format!("whats-{mode}-{theme}"));
            let img = file.with_extension("png");
            let tree = file.with_extension("tree");
            let mut cli = vec!["--snap", img.to_str().unwrap(), "--crop", crop, "--tree", tree.to_str().unwrap(),
                "--theme", theme, "--at", "1.0", "--scale", "1", "--fps", "12"];
            let script = file.with_extension("json");
            if event != "" {
                let input = match event {
                    "move" => serde_json::json!([{"t":0.4,"type":"move","key":target}]),
                    "down" => serde_json::json!([{"t":0.4,"type":"move","key":target},{"t":0.55,"type":"down","key":target}]),
                    _ => {
                        let mut rt = window(base(mode), height);
                        rt.set_tab_visits_controls(true);
                        let mut tabs = Vec::new();
                        for n in 0..50 {
                            if item(&rt, target).focus_visible { break; }
                            tabs.push(serde_json::json!({"t":0.26 + n as f64 * 0.012,"type":"key","name":"Tab"}));
                            rt.key(Key::Tab.into());
                            rt.frame(0.0);
                        }
                        assert!(item(&rt, target).focus_visible, "visit {target}");
                        serde_json::Value::Array(tabs)
                    },
                };
                std::fs::write(&script, input.to_string()).unwrap();
                cli.extend(["--script", script.to_str().unwrap()]);
            }
            rune::tooling::headless(rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING)
                .tab_visits_controls(true), rune::tooling::Args::parse_from(cli.into_iter().map(str::to_owned).collect()));
        }
    }
}

// case: shell.css:6064–6086; tokens.css:534,989–997 — use the actual first baseline at each reply size.
#[test]
fn job156_release_date_and_badge_share_the_first_baseline_at_every_reply_size() {
    assert_eq!(declaration(CSS, ".lc-release__head {", "align-items"), "baseline");
    for (mode, root) in [("normal", ":root {"), ("large", ":root[data-replysize='large'] {"), ("largest", ":root[data-replysize='largest'] {")] {
        let size = css_px(declaration(TOKENS, root, "--lc-text-prose"));
        let mut rt = settings();
        rt.update(|s, _| s.settings_panel.settings.reply_size = mode.into());
        settled(&mut rt);
        let date = item(&rt, "release-date-0.281.0");
        let badge = item(&rt, "release-version-0.281.0");
        let mut ts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut baseline = |e: &rune::ElementInfo, f| {
            ts.layout_rich(e.text.as_deref().unwrap(), &[], f, 1.0, None).get(0).unwrap().metrics().baseline
        };
        let date_f = rune::TextStyle { size, ..type_::WHATS_NEW_TITLE }.lh(size * type_::LEADING);
        let edge = declaration(CSS, ".lc-release__version {", "border").split_ascii_whitespace().next().unwrap();
        let pad = declaration(CSS, ".lc-release__version {", "padding").split_ascii_whitespace().next().unwrap();
        let a = date.rect[1] + baseline(&date,date_f);
        let b = badge.rect[1] + css_px(edge) + css_px(pad) + baseline(&badge,type_::BODY.mono());
        assert!((a-b).abs() < 0.6, "{mode} first baseline date={a}, badge={b}");
    }
}

// case: WhatsNew.tsx:49–51, ThreadItems.tsx:392–407, shell.css:16327–16343 — AgentText's
// global list rule also applies in Settings, not the browser's one-em default list margins.
#[test]
fn job156_release_notes_use_the_global_zero_margin_list_with_outside_markers() {
    let rt = settings();
    let release = item(&rt, "release-0.281.0");
    let label = item(&rt, "release-label-0.281.0-0");
    let list = rt.elements().into_iter().find(|e| !e.exiting && e.role == "list" && e.path.contains("release-0.281.0")).unwrap();
    let message = rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("Change 0.")).unwrap();
    let l = crate::look::controls::Look::new(true);
    assert_eq!(declaration(CSS, ".lc-list {", "margin"), "0");
    let list_indent = css_px(declaration(CSS, ".lc-list {", "padding-left"));
    assert!((list.rect[1] - label.rect[1] - label.rect[3] - l.t.px("space-2")).abs() < 0.6,
        "the list adds no top margin after the group label");
    assert!((message.rect[0] - release.rect[0] - list_indent).abs() < 0.6, "agent list text inset");
}
