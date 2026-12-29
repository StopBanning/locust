use super::*;
use rune::{ElementInfo, Env, FontSmoothing, Runtime};

fn render(dark: bool, smoothing: FontSmoothing, change: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Memory);
    change(&mut s);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(s,
        |s, cx| view(s, &Palette::new(cx.system_dark())),
        (1215.0, 800.0), Env::new(dark, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn node(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    crate::settings_panel::finish_io_test(&mut rt.state);
    rt.invalidate(); rt.frame(0.0);
}

#[test]
fn settings_memory_draws_the_two_rows_in_one_box() {
    // Screens.tsx:3018–3065; pinned shell.css:25627–25636,25795–25812 (source-derived, not an Electron it()).
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    assert!(css.contains("padding: 11px 0;"));
    for dark in [false, true] {
        for smoothing in [FontSmoothing::Off, FontSmoothing::On] {
            let rt = render(dark, smoothing, |_| {});
            let card = node(&rt, "settings-memory-card");
            let policy = node(&rt, "settings-memory-policy");
            let history = node(&rt, "settings-memory-history");
            assert!((policy.rect[0] - card.rect[0] - 16.0).abs() < 0.3);
            assert!((policy.rect[1] + policy.rect[3] - history.rect[1]).abs() < 0.3);
            assert_eq!(node(&rt, "settings-memory-label").text.as_deref(), Some("When a teammate writes a memory"));
            assert_eq!(node(&rt, "settings-memory-receipt").text.as_deref(), Some("Nothing remembered yet."));
        }
    }
}

#[test]
fn settings_memory_counts_kept_and_waiting_separately() {
    // App.tsx:9896–9897; Screens.tsx:3057–3058 (source-derived).
    let rt = render(true, FontSmoothing::Off, |s| {
        s.people_panel.memories = serde_json::json!({"memories": [
            {"status":"kept","on":false}, {"status":"proposed"}, {"status":"forgotten"}
        ]});
    });
    assert_eq!(node(&rt, "settings-memory-receipt").text.as_deref(), Some("1 memory kept. 1 waiting for you."));
}

#[test]
fn settings_memory_open_goes_to_the_existing_memory_screen() {
    // Screens.tsx:3060–3062 (source-derived). The same shared screen the shortcut opens.
    let mut rt = render(true, FontSmoothing::Off, |_| {});
    press(&mut rt, "open-memory-from-settings");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team) && rt.state.people_panel.memory_tab);
}

#[test]
fn settings_memory_chooses_each_mode_through_its_radio_press() {
    // Screens.tsx:3033–3051 (source-derived).
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!("locust-memory-setting-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    workspace_settings::write_settings(&store, &serde_json::json!({ "memoryMode": "auto", "askConnectors": true })).unwrap();
    let mut rt = render(true, FontSmoothing::Off, |s| s.data = Some(store.clone()));
    for value in ["off", "ask", "auto"] {
        press(&mut rt, &format!("settings-memory-mode-{value}"));
        assert_eq!(rt.state.settings_panel.settings.memory_mode, value);
        let saved = workspace_settings::load(&store).unwrap();
        assert_eq!(saved.memory_mode, value);
        assert!(saved.ask_connectors, "a memory press writes only its own setting");
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn settings_memory_more_only_opens_the_explanation() {
    // Screens.tsx:1395–1401,3024–3030 (source-derived).
    let mut rt = render(true, FontSmoothing::Off, |_| {});
    assert_eq!(node(&rt, "how-it-works-memory").expanded, Some(false));
    press(&mut rt, "how-it-works-memory");
    assert_eq!(node(&rt, "how-it-works-memory").expanded, Some(true));
    assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("The way Claude Code and Cursor do"))));
}

fn css_number(source: &str, prefix: &str, suffix: &str) -> f32 {
    source.split_once(prefix).unwrap().1.split_once(suffix).unwrap().0.trim().parse().unwrap()
}

#[test]
fn job180_a40_memory_collapses_the_lede_margin_and_keeps_the_summarys_anonymous_line() {
    // Screens.tsx:1395–1400,3021–3032; shell.css:12435–12469,25738–25764.
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let pane_details = css.rsplit_once(".lc-settings__pane .lc-settings__more {").unwrap().1;
    let pane_lede = css.split_once(".lc-settings__pane .lc-settings__section > .lc-settings__lede {").unwrap().1;
    let pane_summary = pane_details.split_once(".lc-settings__pane .lc-settings__more > summary {").unwrap().1;
    let lede_bottom = css_number(pane_lede, "margin: 0 0 ", "px");
    let details_top = css_number(pane_details, "margin: ", "px");
    let parent_size = css_number(tokens, "--lc-text-description:", "px");
    let parent_leading = css_number(tokens, "--lc-leading-prose:", ";");
    let summary_size = css_number(pane_summary, "font-size:", "px");
    let close = |drawn: f32, expected: f32| assert!((drawn - expected).abs() < 0.12, "{drawn} != {expected}");
    for dark in [false, true] {
        let mut rt = render(dark, FontSmoothing::Off, |_| {});
        let look = Look::new(dark);
        let lede = node(&rt, "settings-memory-lede").rect;
        let details = node(&rt, "settings-memory-fold").rect;
        let summary = node(&rt, "how-it-works-memory");
        let summary_words = rt.elements().into_iter().find(|el| el.text.as_deref() == Some("How it works")).unwrap();
        close(details[1] - lede[1] - lede[3], lede_bottom.max(details_top));
        close(details[3], parent_size * parent_leading);
        close(summary.rect[3], summary_size * parent_leading);
        close(summary.rect[1] + summary.rect[3] / 2.0, details[1] + details[3] / 2.0);
        assert_eq!(summary_words.text_color, Some(look.c("text-muted")));
        press(&mut rt, "how-it-works-memory");
        let opened = node(&rt, "how-it-works-memory-text").rect;
        close(opened[1], details[1] + details[3]);
        // The detail's painted body appears immediately, while the following
        // settings row animates to its new place. Compare settled layout.
        let prose = node(&rt, "how-it-works-memory-text").target;
        assert!(node(&rt, "settings-memory-policy").target[1] > prose[1] + prose[3]);
    }
}

#[test]
fn settings_memory_rows_use_settingrow_gap_and_minimum_height() {
    // Screens.tsx:3031–3063; shell.css:12584–12594, 25795–25803; tokens.css:578 (`--lc-space-6: 16px`).
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let row_rule = css.split_once("\n.lc-settingrow {").unwrap().1.split_once('}').unwrap().0;
    assert!(row_rule.contains("gap: var(--lc-space-6);"));
    let expected_gap = css_number(tokens, "--lc-space-6:", "px");
    let expected_min_h = css_number(row_rule, "min-height:", "px");
    for dark in [false, true] {
        let rt = render(dark, FontSmoothing::Off, |_| {});
        let policy = node(&rt, "settings-memory-policy");
        let label = node(&rt, "settings-memory-label");
        let modes = node(&rt, "settings-memory-modes");
        let history = node(&rt, "settings-memory-history");
        let receipt = node(&rt, "settings-memory-receipt");
        let browse = node(&rt, "open-memory-from-settings");
        assert!(policy.rect[3] >= expected_min_h - 0.1, "policy height {} < {}", policy.rect[3], expected_min_h);
        assert!(history.rect[3] >= expected_min_h - 0.1, "history height {} < {}", history.rect[3], expected_min_h);
        assert!(
            (modes.rect[0] - (label.rect[0] + label.rect[2]) - expected_gap).abs() < 0.25,
            "policy row gap: {} != {}",
            modes.rect[0] - (label.rect[0] + label.rect[2]),
            expected_gap
        );
        assert!(
            (browse.rect[0] - (receipt.rect[0] + receipt.rect[2]) - expected_gap).abs() < 0.25,
            "history row gap: {} != {}",
            browse.rect[0] - (receipt.rect[0] + receipt.rect[2]),
            expected_gap
        );
    }
}

#[test]
fn settings_memory_open_button_lifts_border_on_hover() {
    // Screens.tsx:3060; shell.css:11272–11288: `.lc-ghostbutton:hover` lifts both fill and border-color.
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let hover_rule = css.split_once("\n.lc-ghostbutton:hover {").unwrap().1.split_once('}').unwrap().0;
    assert!(hover_rule.contains("background: var(--lc-hover-surface-strong);"));
    assert!(hover_rule.contains("border-color: var(--lc-hover-border);"));
    let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 2e-3);
    for dark in [false, true] {
        let look = Look::new(dark);
        let mut rt = render(dark, FontSmoothing::Off, |_| {});
        let rect = node(&rt, "open-memory-from-settings").rect;
        let border_of = |rt: &Runtime<State>| {
            rt.instances
                .iter()
                .find(|i| (0..4).all(|k| (i.rect[k] - rect[k]).abs() < 0.75) && i.border[3] > 0.0)
                .expect("open-memory-from-settings border instance")
                .border
        };
        assert!(near(border_of(&rt), look.c("border-strong").premul(1.0)), "dark {dark}: border-strong at rest");
        let (x, y) = rt.find("open-memory-from-settings").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        assert!(near(border_of(&rt), look.c("hover-border").premul(1.0)), "dark {dark}: hover-border on hover");
        let fill = rt.painted_fill("open-memory-from-settings").unwrap().premul(1.0);
        assert!(near(fill, look.c("hover-surface-strong").premul(1.0)), "dark {dark}: hover-surface-strong on hover");
    }
}


#[test]
fn settings_memory_marker_turns_over_electrons_disclosure_duration() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let marker = css.split_once(".lc-settings__more > summary::before {").unwrap().1;
    let duration: f64 = marker.split_once("transition: transform ").unwrap().1
        .split_once("ms ease;").unwrap().0.parse().unwrap();
    assert!(css.contains(".lc-settings__more[open] > summary::before { transform: rotate(90deg); }"));
    let mut rt = render(true, FontSmoothing::Off, |_| {});
    let angle = |rt: &Runtime<State>| rt.presented_pose("settings-memory-more-marker").unwrap().rotation();
    let open = std::f32::consts::FRAC_PI_2;
    assert_eq!(angle(&rt), 0.0);
    press(&mut rt, "how-it-works-memory");
    rt.frame(duration / 2_000.0);
    assert!((0.0..open).contains(&angle(&rt)) && angle(&rt) > 0.0, "marker is still turning");
    for _ in 0..2 { rt.frame(duration / 2_000.0); }
    assert!((angle(&rt) - open).abs() < 0.001, "marker ends at 90 degrees");
}

#[test]
fn memory_disclosure_keeps_the_pane_color_when_pointed_at() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let pane = css.rsplit_once(".lc-settings__pane .lc-settings__more > summary {").unwrap().1;
    assert!(pane.split_once('}').unwrap().0.contains("color: var(--lc-text-muted);"));
    for dark in [false, true] {
        let mut rt = render(dark, FontSmoothing::Off, |_| {});
        let (x, y) = rt.find("how-it-works-memory").unwrap();
        rt.pointer_move(x, y);
        for _ in 0..10 { rt.frame(0.05); }
        let [x, y, w, h] = node(&rt, "settings-memory-more-label").rect;
        let ink = Look::new(dark).c("text-muted");
        assert!(rt.instances.iter().any(|i| {
            let (gx, gy) = (i.rect[0] + i.rect[2] / 2.0, i.rect[1] + i.rect[3] / 2.0);
            i.params[1] == rune::render::KIND_GLYPH
                && (x..x+w).contains(&gx) && (y..y+h).contains(&gy)
                && [ink.premul(1.0), ink.premul_srgb(1.0)].contains(&i.fill)
        }));
    }
}

#[test]
fn job256_a3_the_settings_count_waits_for_the_real_memory_receipt() {
    let root = std::env::temp_dir().join(format!("locust-memory-unknown-{}", locust_core::invariants::unique_nanos()));
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    std::fs::create_dir_all(store.root()).unwrap();
    std::fs::write(store.root().join("memories.json"), serde_json::json!({"schemaVersion":1,"memories":[
        {"memoryId":"memory_fixture", "text":"A saved thought", "scope":"global", "status":"kept"}
    ]}).to_string()).unwrap();
    let mut rt = Box::new(render(true, FontSmoothing::Off, |s| {
        s.data = Some(store.clone()); s.settings_panel.page = Some(SettingsPageId::App);
    }));
    press(&mut rt, "settings-nav-memory");
    assert_eq!(node(&rt, "settings-memory-receipt").text.as_deref(), Some("Memory has not been read yet."));
    rt.update(|s,tx| crate::settings_panel::land(s,tx));
    crate::people_panel::wait_for_profile_test(&mut rt.state);
    rt.invalidate(); rt.frame(0.0);
    assert_eq!(node(&rt, "settings-memory-receipt").text.as_deref(), Some("1 memory kept."));
    drop(rt);
    let _ = std::fs::remove_dir_all(root);
}
