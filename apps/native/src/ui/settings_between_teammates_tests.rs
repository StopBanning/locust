//! The three Between teammates controls through the real Settings pane.
//! Existing renderer cases stay in settings_switches_tests.rs; these measure the box and drive its IPC equivalent.
use super::*;
use rune::{Env, FontSmoothing, Runtime};
use std::{path::PathBuf, sync::atomic::{AtomicUsize, Ordering}};

struct StoreFixture(PathBuf);

impl StoreFixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        Self(std::env::temp_dir().join(format!("locust-relay-panel-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))))
    }

    fn open(&self) -> crate::store::Store {
        crate::store::Store::new(self.0.join("native"), self.0.join("electron")).unwrap()
    }
}

impl Drop for StoreFixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn window(store: &crate::store::Store, relay: bool, dark: bool, smoothing: FontSmoothing) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Relay);
    s.settings_panel.landed = (Some(SettingsPageId::Relay), None);
    s.settings_panel.settings.relay = relay;
    s.settings_panel.settings.relay_hop_cap = 12;
    s.data = Some(store.clone());
    workspace_settings::save(store, &s.settings_panel.settings).unwrap();
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(s, |s, cx| view(s, &Palette::new(cx.system_dark())),
        (976.0, 1100.0), Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.2);
    crate::settings_panel::finish_io_test(&mut rt.state);
    rt.invalidate(); rt.frame(0.0);
}

#[test]
fn between_teammates_keeps_three_lines_in_one_box_with_numbers_beside_their_label() {
    // No Electron box assertion. shell.css:3608–3683,12584–12594,25620–25624,25795–25812,25892–25906;
    // Screens.tsx:2248–2331 (row order, 2/4/8/12/16/24 and radiogroup).
    for dark in [true, false] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let root = StoreFixture::new();
            let rt = window(&root.open(), true, dark, smoothing);
            let nodes = rt.elements();
            let node = |key: &str| nodes.iter().find(|n| n.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
            let look = crate::look::controls::Look::new(dark);
            let [x, y, w, h] = node("settings-relay-box").rect;
            let section = node("settings-section-between-teammates").rect;
            assert!((section[1] + section[3] - y - h - 24.0).abs() < 0.05);
            assert_eq!(node("settings-relay-box").radius, 12.0);
            assert_eq!(node("settings-relay-box").fill, look.c("text-primary").alpha(0.035));
            assert_eq!(node("settings-relay-row-auto").rect[1], y + 2.0);
            assert_eq!(node("settings-relay-row-auto").rect[0], x + 16.0);
            assert_eq!(node("settings-relay-row-auto").rect[2], w - 32.0);
            for key in ["auto", "interrupt", "cap"] {
                let row = node(&format!("settings-relay-row-{key}"));
                assert_eq!(row.fill.a, 0.0, "{key}: no second box");
                assert_eq!(row.radius, 0.0);
                assert!(row.rect[3] >= 44.0);
                let words = node(&format!("settings-relay-words-{key}"));
                assert_eq!(words.text_color, Some(look.c("text-primary")));
                let control = node(if key == "cap" { "settings-relay-caps" }
                    else if key == "auto" { "settings-relay-auto" } else { "settings-relay-interrupt" });
                assert!(control.rect[0] >= words.rect[0] + words.rect[2] + 15.9);
                assert!((control.rect[1] + control.rect[3] / 2.0 - words.rect[1] - words.rect[3] / 2.0).abs() < 0.1);
            }
            let cap = node("settings-relay-row-cap");
            assert_eq!(cap.rect[1] + cap.rect[3], y + h - 2.0);
            assert_eq!(node("settings-relay-caps").rect[3], 28.0);
            assert_eq!(node("settings-relay-caps").label.as_deref(), Some("Automatic replies per exchange"));
            for key in ["interrupt", "cap"] {
                let rule = node(&format!("settings-relay-rule-{key}"));
                assert_eq!(rule.rect[3], 1.0);
                assert_eq!(rule.fill, look.c("text-primary").alpha(0.08));
                assert_eq!(rule.rect[1] + rule.rect[3], node(&format!("settings-relay-row-{key}")).rect[1]);
            }
            let radios: Vec<_> = nodes.iter().filter(|n| n.role == "radio" &&
                n.key.as_deref().is_some_and(|key| key.starts_with("settings-relay-cap-"))).collect();
            assert_eq!(radios.iter().map(|item| item.label.as_deref().unwrap()).collect::<Vec<_>>(), ["2", "4", "8", "12", "16", "24"]);
            assert!(radios.iter().all(|item| item.rect[2] >= 34.0 && item.rect[3] == 24.0));
        }
    }
}

#[test]
fn the_replies_press_updates_the_store_and_its_on_and_off_words() {
    // Screens.tsx:2223–2225,2254–2262; App.tsx:9906–9912.
    let root = StoreFixture::new();
    let store = root.open();
    let mut rt = window(&store, false, true, FontSmoothing::Off);
    assert!(rt.elements().iter().any(|n| n.text.as_deref() ==
        Some("Teammates do not answer each other on their own. A message waits until its recipient next runs.")));
    press(&mut rt, "settings-relay-auto");
    assert!(workspace_settings::load(&store).unwrap().relay);
    assert!(rt.elements().iter().any(|n| n.text.as_deref() ==
        Some("Teammates answer each other on their own, each on its own route, and stop after 12 automatic replies.")));
}

#[test]
fn the_urgent_switch_saves_interrupt_without_changing_replies_or_limit() {
    // Screens.tsx:2283–2302; App.tsx:9913–9919.
    let root = StoreFixture::new();
    let store = root.open();
    let mut rt = window(&store, true, true, FontSmoothing::Off);
    press(&mut rt, "settings-relay-interrupt");
    let saved = workspace_settings::load(&store).unwrap();
    assert!((saved.relay, saved.interrupt, saved.relay_hop_cap) == (true, true, 12));
    assert!(rt.elements().iter().any(|n| n.text.as_deref() ==
        Some("Urgent messages interrupt: on. An urgent message stops the recipient part-way. Their unfinished work stays in their own conversation.")));
}

#[test]
fn every_numeric_choice_writes_its_own_limit_and_says_it_in_the_lede() {
    // Screens.tsx:2310–2327,2223–2225; App.tsx:9899–9905.
    for choice in [2, 4, 8, 12, 16, 24] {
        let root = StoreFixture::new();
        let store = root.open();
        let mut rt = window(&store, true, true, FontSmoothing::Off);
        press(&mut rt, &format!("settings-relay-cap-{choice}"));
        assert_eq!(workspace_settings::load(&store).unwrap().relay_hop_cap, choice);
        let words = format!("Teammates answer each other on their own, each on its own route, and stop after {choice} automatic replies.");
        assert!(rt.elements().iter().any(|n| n.text.as_ref() == Some(&words)));
    }
}

#[test]
fn locked_interrupt_and_each_numeric_choice_explain_the_lock() {
    // Screens.tsx:153,2295–2298,2322–2323. A tooltip is available without making a disabled control focusable.
    let root = StoreFixture::new();
    let store = root.open();
    let mut rt = window(&store, false, true, FontSmoothing::Off);
    for key in ["settings-relay-interrupt", "settings-relay-cap-2", "settings-relay-cap-4", "settings-relay-cap-8",
        "settings-relay-cap-12", "settings-relay-cap-16", "settings-relay-cap-24"] {
        let element = rt.elements().into_iter().find(|n| n.key.as_deref() == Some(key)).unwrap();
        assert!(!element.focusable, "{key}");
        assert_eq!(element.help.as_deref(), Some("This applies once teammates reply to each other. Switch that on first."));
        press(&mut rt, key);
    }
    let saved = workspace_settings::load(&store).unwrap();
    assert!((saved.relay, saved.interrupt, saved.relay_hop_cap) == (false, false, 12));
}

#[test]
fn a_press_from_before_replies_turned_off_cannot_change_interrupt_or_the_limit() {
    // The Electron controls are disabled when replies are off (Screens.tsx:2295,2322).
    // Change only the live UI setting before the old pointer releases, with the stored reading still on.
    for key in ["settings-relay-interrupt", "settings-relay-cap-24"] {
        let root = StoreFixture::new();
        let store = root.open();
        let mut rt = window(&store, true, true, FontSmoothing::Off);
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.update(|s, _| s.settings_panel.settings.relay = false);
        rt.pointer_up(x, y);
        rt.frame(0.2);
        let saved = workspace_settings::load(&store).unwrap();
        assert!(!saved.interrupt);
        assert_eq!(saved.relay_hop_cap, 12);
    }
}

#[test]
fn a_reading_from_the_store_can_refuse_a_press_from_the_older_pane() {
    // A paired window may have turned replies off since this UI read it.
    let root = StoreFixture::new();
    let store = root.open();
    let mut rt = window(&store, true, true, FontSmoothing::Off);
    workspace_settings::write_settings(&store, &serde_json::json!({ "relay": false })).unwrap();
    press(&mut rt, "settings-relay-cap-24");
    let saved = workspace_settings::load(&store).unwrap();
    assert_eq!(saved.relay_hop_cap, 12);
    assert!(!rt.state.settings_panel.settings.relay);
}

#[test]
fn an_old_replies_button_cannot_write_a_replacement_store() {
    let first_root = StoreFixture::new();
    let first = first_root.open();
    let second_root = StoreFixture::new();
    let second = second_root.open();
    let mut rt = window(&first, false, true, FontSmoothing::Off);
    workspace_settings::write_settings(&second, &serde_json::json!({ "relay": false })).unwrap();
    let (x, y) = rt.find("settings-relay-auto").unwrap();
    rt.pointer_down(x, y);
    rt.update(|s, _| s.data = Some(second.clone()));
    rt.pointer_up(x, y);
    rt.frame(0.2);
    assert!(!workspace_settings::load(&first).unwrap().relay);
    assert!(!workspace_settings::load(&second).unwrap().relay);
}

#[test]
fn how_it_works_stays_under_the_lede_and_opens_the_three_explanations() {
    // Screens.tsx:1395–1401,2227–2246; shell.css:12435–12469,25771–25778.
    let root = StoreFixture::new();
    let mut rt = window(&root.open(), true, true, FontSmoothing::Off);
    let closed_y = rt.elements().iter().find(|n| n.key.as_deref() == Some("settings-relay-box")).unwrap().rect[1];
    assert!(rt.find("how-it-works-between-teammates-text").is_none());
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let (summary, _) = css.rsplit_once(".lc-settings__pane .lc-settings__more > summary {").unwrap();
    assert!(summary.contains("transition: transform 120ms ease;"));
    let (x, y) = rt.find("how-it-works-between-teammates").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
    rt.frame(0.060);
    let marker = "settings-between-teammates-more-marker";
    let angle = rt.presented_pose(marker).unwrap().rotation();
    assert!(angle > 0.0 && angle < std::f32::consts::FRAC_PI_2);
    for _ in 0..4 { rt.frame(0.06); }
    assert!((rt.presented_pose(marker).unwrap().rotation() - std::f32::consts::FRAC_PI_2).abs() < 0.001);
    assert!(rt.find("how-it-works-between-teammates-text").is_some());
    let tree = rt.elements();
    assert!(tree.iter().any(|n| n.text.as_deref().is_some_and(|t| t.starts_with("When a teammate writes to another"))));
    assert!(tree.iter().any(|n| n.text.as_deref().is_some_and(|t| t.starts_with("Each teammate answers on their own route") && t.contains("not the sender’s — which"))));
    assert!(tree.iter().any(|n| n.text.as_deref().is_some_and(|t| t.starts_with("A teammate does one thing at a time") && t.contains("useless — “stop"))));
    assert!(tree.iter().find(|n| n.key.as_deref() == Some("settings-relay-box")).unwrap().rect[1] > closed_y);
}

#[test]
fn the_first_section_heading_uses_the_same_tracked_type_as_a_page_heading() {
    // shell.css:25709–25716 applies the 22/650 tracked rule to an opening h2 too.
    use super::settings_shell_port_tests::{PAGE_HEAD, text_metrics};
    let _fonts = rune::text::with_families("Figtree", "Geist Mono");
    for dark in [true, false] {
        for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
            let root = StoreFixture::new();
            let rt = window(&root.open(), true, dark, smoothing);
            let title = rt.elements().into_iter().find(|e| {
                e.text.as_deref() == Some("Between teammates") && e.level == Some(2)
            }).expect("opening Between teammates h2");
            let (width, height) = text_metrics("Between teammates", PAGE_HEAD, smoothing);
            assert!((title.rect[2] - width).abs() < 0.2);
            assert!((title.rect[3] - height).abs() < 0.2);
        }
    }
}

#[test]
fn relay_choices_fit_a_narrow_pane_and_draw_the_enabled_and_disabled_states() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let active = css.split_once(".lc-button:active:not(:disabled) {").unwrap().1;
    let scale: f32 = active.split_once("scale(").unwrap().1.split_once(')').unwrap().0.parse().unwrap();
    let switch = css.split_once(".lc-switch:disabled {").unwrap().1.split_once('}').unwrap().0;
    assert!(switch.contains("opacity: 0.45;"));
    assert!(css.contains(".lc-button:disabled {\n  opacity: 0.5;"));
    let root = StoreFixture::new();
    for enabled in [true, false] {
        let mut rt = window(&root.open(), enabled, true, FontSmoothing::Off);
        // A 750px Settings surface leaves roughly 422px inside the box before
        // scrollbar lanes. Six 34–39px segments plus track padding and gaps
        // occupy about 232px, leaving over 150px for the label and its 16px gap.
        rt.set_viewport((750.0, 900.0), 1.0);
        for _ in 0..12 { rt.frame(0.05); }
        let nodes = rt.elements();
        let read = |key: &str| nodes.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
        let [x, _, width, _] = read("settings-relay-row-cap").rect;
        let words = read("settings-relay-words-cap").rect;
        let track = read("settings-relay-caps").rect;
        assert!(words[0] + words[2] + 15.75 <= track[0]);
        assert!(track[0] + track[2] <= x + width + 0.25);
        let selected = read("settings-relay-cap-12");
        let knob = read("settings-relay-interrupt");
        let look = crate::look::controls::Look::new(true);
        assert_eq!(selected.fill, look.c("segment-thumb"));
        assert_eq!(selected.opacity, if enabled { 1.0 } else { 0.5 });
        assert_eq!(knob.opacity, if enabled { 1.0 } else { 0.45 });
        assert_eq!(knob.focusable, enabled);
        assert_eq!(selected.focusable, enabled);
        if enabled {
            let key = "settings-relay-cap-24";
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_down(x, y);
            rt.frame(0.0);
            let pressed = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
            assert!((pressed.scale - scale).abs() < 0.001);
            assert_eq!(rt.state.settings_panel.settings.relay_hop_cap, 12);
        }
    }
}
