//! Screens.tsx:3301–3424 has no dedicated renderer case; drive the actual Appearance page and measure its CSS.
use super::*;
use rune::{ElementInfo, Env, Runtime};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const SCREENS: &str = include_str!("../../../desktop/src/renderer/src/components/Screens.tsx");
// This branch's copied settingsPages.ts predates Code font. Keep the pinned referee excerpt byte-for-byte.
const PAGES: &str = include_str!("test_data/appearance-headings-electron-3f8b2e0b2.txt");

fn appearance_headings() -> Vec<&'static str> {
    // settingsPages.ts:128 orders the eight settings after the separate Theme/Look prelude.
    let source = PAGES.split_once("id: 'appearance',").unwrap().1;
    source.split_once("headings: [").unwrap().1.split_once(']').unwrap().0
        .split(',').map(|word| word.trim().trim_matches('\'')).collect()
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("locust-send-metal-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Self(root)
    }

    fn store(&self) -> crate::store::Store {
        crate::store::Store::new(self.0.join("native"), self.0.join("electron")).unwrap()
    }

    fn saved(&self) -> workspace_settings::WorkspaceSettings {
        workspace_settings::load(&self.store()).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn draw(s: &State, _: &mut Cx<State>) -> El {
    super::view(s, &Palette::new(true))
}

fn window(fixture: &Fixture, smoothing: rune::FontSmoothing) -> Runtime<State> {
    let mut s = State::default();
    s.appearance = Some(true);
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Appearance);
    s.settings_panel.theme = ThemeChoice::Dark;
    s.data = Some(fixture.store());
    s.settings_panel.settings = fixture.saved();
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, draw, (1200.0, 2300.0), Env::new(true, 1.0), fonts);
    rt.set_font_smoothing(smoothing);
    rt.frame(0.0);
    rt
}

fn elem(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("could not press {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    crate::settings_panel::finish_io_test(&mut rt.state);
    rt.invalidate(); rt.frame(0.0);
}

fn px(selector: &str, property: &str) -> f32 {
    let block = CSS.rsplit_once(selector).unwrap().1.split('}').next().unwrap();
    block.lines().find_map(|line| line.trim().strip_prefix(property))
        .unwrap().trim().trim_end_matches(';').strip_suffix("px").unwrap().parse().unwrap()
}

fn near(measured: f32, expected: f32) {
    assert!((measured - expected).abs() < 0.2, "{measured} vs {expected}");
}

#[test]
fn send_button_is_a_card_between_sidebar_and_boot_screen_with_electrons_ordered_rows() {
    let section = SCREENS.split_once(">Sidebar</h2>").unwrap().1
        .split_once(">Send button</h2>").unwrap().1.split_once(">Boot screen</h2>").unwrap().0;
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
        let fixture = Fixture::new();
        let rt = window(&fixture, smoothing);
        let headings = appearance_headings();
        assert_eq!(headings.len(), 8);
        let mut drawn: Vec<_> = rt.elements().into_iter().filter_map(|el| {
            let words = el.text?;
            (!el.exiting && el.role == "heading" && headings.contains(&words.as_str())).then_some((el.rect[1], words))
        }).collect();
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(drawn.iter().map(|(_, words)| words.as_str()).collect::<Vec<_>>(), headings);
        let card = elem(&rt, "settings-send-button");
        let sidebar = elem(&rt, "settings-line-sidebar");
        let code_font = elem(&rt, "settings-line-code-font");
        let boot = elem(&rt, "settings-line-boot-screen");
        let title = elem(&rt, "settings-send-button-title");
        let lede = elem(&rt, "settings-send-button-lede");
        let fold = elem(&rt, "how-it-works-send-button");
        let l = crate::look::controls::Look::new(true);
        assert!(code_font.rect[1] < sidebar.rect[1] && sidebar.rect[1] < card.rect[1] && card.rect[1] < boot.rect[1]);
        assert_eq!(title.text.as_deref(), Some("Send button"));
        assert_eq!(lede.text.as_deref(), Some("On hover. Silver, still until you point at it."));
        assert_eq!(fold.label.as_deref(), Some("How it works"));
        assert_eq!(fold.expanded, Some(false));
        near(card.radius, px(".lc-settings__pane .lc-settings__section--line {\n  max-width", "border-radius:"));
        near(title.rect[1] - card.rect[1], 14.0); // shell.css:25618, top padding
        near(title.rect[0] - card.rect[0], 16.0); // shell.css:25610, horizontal padding
        near(boot.rect[1] - card.rect[1] - card.rect[3], 20.0); // shell.css:25617, margin
        assert_eq!(card.fill, l.c("text-primary").alpha(0.035));
        let labels = [
            ("metal", "Which metal", "Which metal"),
            ("strength", "How strong", "How strong the metal is"),
            ("motion", "When it moves", "When the metal moves"),
            ("bend", "Cursor bend: a liquid dent that rides the ring as you move across it", "The cursor bend"),
        ];
        let mut source_pos = 0;
        let mut y = fold.rect[1];
        for (key, words, group_label) in labels {
            source_pos += section[source_pos..].find(words).unwrap() + words.len();
            assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(words)));
            let line = elem(&rt, &format!("settings-send-row-{key}"));
            assert!(line.rect[1] > y);
            y = line.rect[1];
            let group = elem(&rt, &format!("settings-send-{key}"));
            assert_eq!(group.role, "radiogroup");
            assert_eq!(group.label.as_deref(), Some(group_label));
        }
        let mut source_pos = 0;
        let mut x = 0.0;
        for (key, label) in [("off", "Off"), ("chromatic", "Chromatic"), ("silver", "Silver"), ("gold", "Gold")] {
            let word = format!("['{key}', '{label}']");
            source_pos += section[source_pos..].find(&word).unwrap() + word.len();
            let option = elem(&rt, &format!("settings-send-metal-{key}"));
            assert_eq!(option.label.as_deref(), Some(label));
            assert_eq!(option.role, "radio");
            assert_eq!(option.fill == l.c("segment-thumb"), key == "silver");
            assert!(option.rect[0] > x);
            x = option.rect[0];
            near(option.rect[3], px("\n.lc-segmented > .lc-button {", "height:"));
        }
    }
}

#[test]
fn choosing_a_metal_saves_it_without_resetting_strength_motion_bend_or_other_settings() {
    let fixture = Fixture::new();
    workspace_settings::write_settings(&fixture.store(), &serde_json::json!({
        "metalStrength": "strong", "metalMotion": "always", "metalBend": true, "tube": "subtle", "codeFont": "paper"
    })).unwrap();
    let mut rt = window(&fixture, rune::FontSmoothing::Off);
    for (value, name) in [("gold", "Gold"), ("chromatic", "Chromatic"), ("silver", "Silver")] {
        press(&mut rt, &format!("settings-send-metal-{value}"));
        let saved = fixture.saved();
        assert_eq!(saved.metal, value);
        assert_eq!(saved.metal_strength, "strong");
        assert_eq!(saved.metal_motion, "always");
        assert!(saved.metal_bend);
        assert_eq!(saved.tube, "subtle");
        assert_eq!(saved.code_font, "paper");
        assert_eq!(elem(&rt, "settings-send-button-lede").text,
            Some(format!("Always on. {name}, moving whether or not you are there.")));
    }
    press(&mut rt, "settings-send-metal-off");
    assert_eq!(fixture.saved().metal, "off");
    assert_eq!(elem(&rt, "settings-send-button-lede").text.as_deref(),
        Some("Off. A plain button, and no shader running in the composer."));
    // Measure the disabled opacity after Rune settles the transition, not on the press frame.
    rt.settle_all();
    rt.frame(0.0);
    for key in ["strength-strong", "motion-hover", "bend-on"] {
        let disabled = elem(&rt, &format!("settings-send-{key}"));
        assert!(!disabled.focusable);
        near(disabled.opacity, 0.5); // shell.css:710–713
    }
}

#[test]
fn the_strength_radio_writes_the_chosen_strength() {
    let fixture = Fixture::new();
    let mut rt = window(&fixture, rune::FontSmoothing::Off);
    for value in ["strong", "subtle", "standard"] {
        press(&mut rt, &format!("settings-send-strength-{value}"));
        assert_eq!(fixture.saved().metal_strength, value);
        assert_eq!(fixture.saved().metal, "silver");
    }
}

#[test]
fn the_motion_radio_updates_what_it_says_and_saves_the_motion() {
    let fixture = Fixture::new();
    let mut rt = window(&fixture, rune::FontSmoothing::On);
    for (value, lede) in [
        ("always", "Always on. Silver, moving whether or not you are there."),
        ("hover", "On hover. Silver, still until you point at it."),
    ] {
        press(&mut rt, &format!("settings-send-motion-{value}"));
        assert_eq!(fixture.saved().metal_motion, value);
        assert_eq!(elem(&rt, "settings-send-button-lede").text.as_deref(), Some(lede));
    }
}

#[test]
fn the_cursor_bend_is_off_then_remembers_both_choices_through_the_radios() {
    // The store cases are already pinned in core/src/teammate_store_tests.rs:862–881; this drives the new UI.
    let fixture = Fixture::new();
    let mut rt = window(&fixture, rune::FontSmoothing::On);
    assert!(!fixture.saved().metal_bend);
    press(&mut rt, "settings-send-bend-on");
    assert!(fixture.saved().metal_bend);
    press(&mut rt, "settings-send-bend-off");
    assert!(!fixture.saved().metal_bend);
}

#[test]
fn turning_metal_off_between_pointer_down_and_up_refuses_the_old_motion_press() {
    let fixture = Fixture::new();
    let mut rt = window(&fixture, rune::FontSmoothing::Off);
    let (x, y) = rt.find("settings-send-motion-always").unwrap();
    rt.pointer_down(x, y);
    rt.update(|s, _| {
        s.settings_panel.settings.metal = "off".into();
        workspace_settings::write_settings(s.data.as_ref().unwrap(), &serde_json::json!({"metal": "off"})).unwrap();
    });
    rt.pointer_up(x, y);
    rt.frame(0.0);
    let saved = fixture.saved();
    assert_eq!(saved.metal, "off");
    assert_eq!(saved.metal_motion, "hover", "the disabled row accepted a press from its old frame");
}

#[test]
fn send_button_search_finds_the_card_and_its_how_it_works_uses_electrons_words() {
    let fixture = Fixture::new();
    let mut rt = window(&fixture, rune::FontSmoothing::Off);
    rt.update(|s, _| s.settings_panel.search.replace_text("shimmer"));
    rt.frame(0.0);
    elem(&rt, "settings-send-button");
    // The search hides no section (Screens.tsx:3069–3475 render on `shownPage` alone): Boot screen is still drawn.
    elem(&rt, "settings-line-boot-screen");
    press(&mut rt, "how-it-works-send-button");
    assert_eq!(elem(&rt, "how-it-works-send-button").expanded, Some(true));
    let block = SCREENS.split_once("Every option here").unwrap().1.split_once("</More>").unwrap().0;
    let normalized: String = block.split_whitespace().collect::<Vec<_>>().join(" ");
    let texts = rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>();
    for start in ["the design pass put forward", "Its recommendation", "Off is not only a matter of taste"] {
        let words = texts.iter().find(|t| t.contains(start)).unwrap();
        assert!(normalized.contains(words.trim_start_matches("Every option here ")), "{words}");
    }
}

#[test]
fn a_metal_can_be_chosen_again_after_it_was_turned_off() {
    // App.tsx:1714–1740 and Screens.tsx:3328–3335: Off is one of the four metals, not a lock on the others.
    let fixture = Fixture::new();
    workspace_settings::write_settings(&fixture.store(), &serde_json::json!({
        "metal": "off", "metalStrength": "subtle", "metalMotion": "hover", "metalBend": false
    })).unwrap();
    let mut rt = window(&fixture, rune::FontSmoothing::Off);
    press(&mut rt, "settings-send-metal-gold");
    let saved = fixture.saved();
    assert_eq!(saved.metal, "gold");
    assert_eq!(saved.metal_strength, "subtle");
    assert_eq!(saved.metal_motion, "hover");
    assert!(!saved.metal_bend);
    assert_eq!(elem(&rt, "settings-send-button-lede").text.as_deref(), Some("On hover. Gold, still until you point at it."));
}
