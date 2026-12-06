//! Settings Appearance as mounted, compared with the pinned Electron shell.css.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../tests/fixtures/settings-theme-voice-3f8b2e0b2.css");

fn view(s: &State, _: &mut Cx<State>) -> El {
    super::view(s, &Palette::new(s.appearance.unwrap_or(true)))
}

fn from_settings(theme: ThemeChoice, resolved: bool) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Appearance);
    s.settings_panel.theme = theme;
    s.appearance = Some(resolved);
    let mut rt = Runtime::new(s, view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn item(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("Settings did not draw {key}"))
}

fn words(rt: &Runtime<State>, label: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("Settings did not say {label}"))
}

fn rule(selector: &str, prop: &str) -> &'static str {
    CSS.split_once(selector).unwrap_or_else(|| panic!("no CSS rule {selector}")).1
        .split('}').next().unwrap().lines().map(str::trim)
        .find_map(|line| line.strip_prefix(prop).and_then(|v| v.strip_prefix(':')))
        .unwrap_or_else(|| panic!("no {prop} in {selector}")).trim().trim_end_matches(';')
}

fn px(selector: &str, prop: &str) -> f32 {
    rule(selector, prop).strip_suffix("px").unwrap().parse().unwrap()
}

// case: offers the three, and marks Dark until the saved choice is read
#[test]
fn theme_offers_three_and_dark_is_chosen_first() {
    let rt = from_settings(ThemeChoice::Dark, true);
    assert_eq!(item(&rt, "settings-theme-choice").label.as_deref(), Some("Which theme Locust is drawn in"));
    let a11y = rt.accessibility_json().to_string();
    for (key, label) in [
        ("settings-theme-dark", "Dark"), ("settings-theme-light", "Light"),
        ("settings-theme-system", "Match computer"),
    ] {
        let b = item(&rt, key);
        assert_eq!(b.role, "radio");
        assert_eq!(b.label.as_deref(), Some(label));
        assert_eq!(b.fill == crate::look::tokens(true).color("segment-thumb"), label == "Dark");
    }
    assert!(a11y.contains("\"checked\""));
    words(&rt, "Dark. Locust as it was first drawn.");
}

// case: says what each choice means, and what the computer is now under Match computer
#[test]
fn theme_lede_names_each_choice_and_the_computer_in_system_mode() {
    for (choice, resolved, expected) in [
        (ThemeChoice::Dark, true, "Dark. Locust as it was first drawn."),
        (ThemeChoice::Light, false, "Light. For a bright room, or a desktop that is light."),
        (ThemeChoice::System, false, "Matches your computer, and changes when it does. It is light now."),
        (ThemeChoice::System, true, "Matches your computer, and changes when it does. It is dark now."),
    ] {
        words(&from_settings(choice, resolved), expected);
    }
}

// Code-only: Screens.tsx:3068–3073 and shell.css:25606–25623,25722–25755.
#[test]
fn theme_boxes_the_words_and_the_choice_on_one_row() {
    let rt = from_settings(ThemeChoice::Dark, true);
    let frame = item(&rt, "settings-theme").rect;
    let line = item(&rt, "settings-theme-row").rect;
    assert_eq!(line[0] - frame[0], px(".lc-settings__pane {\n  --lc-settings-box:", "--lc-settings-box-pad"));
    let pagehead = ".lc-settings__pane .lc-settings__pagehead + .lc-settings__section--line {";
    let top_pad = rule(pagehead, "padding-top").strip_prefix("var(--lc-").unwrap().trim_end_matches(')');
    assert_eq!(line[1] - frame[1], crate::look::tokens(true).px(top_pad));
    assert_eq!(frame[2], px(".lc-settings__pane .lc-settings__section--line {", "max-width"));
    assert_eq!(item(&rt, "settings-theme").radius, px(".lc-settings__pane .lc-settings__section--line {", "border-radius"));
    let primary = crate::look::tokens(true).color("text-primary");
    assert_eq!(item(&rt, "settings-theme").fill, primary.alpha(0.035));
    let heading = words(&rt, "Theme").rect;
    let choice = item(&rt, "settings-theme-choice").rect;
    assert!(heading[0] < choice[0] && heading[1] < choice[1] + choice[3] && choice[1] < heading[1] + heading[3]);
    assert!(heading[0] + heading[2] + px(".lc-settings__pane .lc-settingline {", "gap") <= choice[0]);
}

// Code-only: the literal Electron .lc-segmented and child rules determine every measured dimension.
#[test]
fn theme_uses_the_electron_track_and_its_raised_thumb() {
    let rt = from_settings(ThemeChoice::Dark, true);
    let track = item(&rt, "settings-theme-choice");
    let dark = item(&rt, "settings-theme-dark");
    let light = item(&rt, "settings-theme-light");
    let system = item(&rt, "settings-theme-system");
    let selector = ".lc-segmented {";
    let child = ".lc-segmented > .lc-button {";
    assert_eq!(track.radius, px(selector, "border-radius"));
    assert_eq!(track.fill, crate::look::tokens(true).color("segment-track"));
    assert_eq!(dark.rect[0] - track.rect[0], px(selector, "padding"));
    assert_eq!(light.rect[0] - (dark.rect[0] + dark.rect[2]), px(selector, "gap"));
    assert_eq!(system.rect[1], light.rect[1]);
    assert_eq!(dark.rect[3], px(child, "height"));
    assert_eq!(dark.radius, px(child, "border-radius"));
    assert_eq!(light.border_width, 0.0);
    assert_eq!(light.fill, Color::TRANSPARENT);
}


// Code-only: the CSS row heading has its own smaller, medium-weight face.
#[test]
fn theme_heading_uses_electrons_drawn_size_and_weight() {
    let rt = from_settings(ThemeChoice::Dark, true);
    let title = words(&rt, "Theme");
    let heading = ".lc-settings__pane .lc-settingline .lc-settings__heading:not(.lc-settings__heading--section) {";
    let font = rune::TextStyle {
        size: px(heading, "font-size"),
        weight: rule(heading, "font-weight").parse().unwrap(),
        line_height: px(heading, "font-size") * 1.55,
        ..type_::BODY
    };
    let mut expected = Runtime::new(font, |font, _| text("Theme").font(*font), (200., 80.), Env::new(true, 1.));
    expected.frame(0.);
    let glyph_widths = |instances: &[rune::render::Instance], rect: [f32; 4]| {
        instances.iter().filter(|g| {
            g.params[1] == rune::render::KIND_GLYPH && g.rect[0] >= rect[0] - 0.5
                && g.rect[0] < rect[0] + rect[2] && g.rect[1] >= rect[1]
                && g.rect[1] < rect[1] + rect[3]
        }).map(|g| g.rect[2]).collect::<Vec<_>>()
    };
    let want = glyph_widths(&expected.instances, [0., 0., 200., 80.]);
    let got = glyph_widths(&rt.instances, title.rect);
    assert_eq!(want.len(), 5, "{want:?}");
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (a, b) in got.into_iter().zip(want) {
        assert!((a-b).abs() < 0.2, "glyph width {a} differs from {b}");
    }
}
