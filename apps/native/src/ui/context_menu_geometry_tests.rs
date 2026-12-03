//! The live window against the pinned Electron Context menu, not a screenshot assertion.
use super::*;

const REF: &str = include_str!("context_menu_electron_geometry.json");
const SMOOTHING: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

fn window(scene: fn(&mut State), dark: bool, smoothing: rune::FontSmoothing) -> rune::Runtime<State> {
    window_sized(scene, dark, smoothing, (1215.0, 800.0))
}

fn window_sized(scene: fn(&mut State), dark: bool, smoothing: rune::FontSmoothing, size: (f32, f32)) -> rune::Runtime<State> {
    let mut state = State::default();
    scene(&mut state);
    state.appearance = Some(dark);
    state.browser.initialized = true;
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    let mut rt = rune::Runtime::with_text(state, crate::view, size, rune::Env::new(dark, 1.0), fonts);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..25 {
        rt.frame(1.0 / 60.0);
    }
}

fn item(rt: &rune::Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn near(actual: f32, expected: f64, field: &str) {
    assert!((f64::from(actual) - expected).abs() <= 0.5, "{field}: {actual}, Electron: {expected}");
}

fn scenes() -> [(bool, fn(&mut State)); 2] {
    [(true, crate::scenes::context_menu_scene), (false, crate::scenes::context_menu_light_scene)]
}

// Not a pinned Electron test: Composer.tsx:2721–2751, shell.css:13389–13400 and :18270–18275.
// Width, ring-relative edge/gap, and overlap measured against the real Chromium boxes. No viewport
// magic numbers in the anchor: the two apps' closed composer's ring is not at the same screen y.
#[test]
fn the_context_menu_matches_the_measured_ring_anchor_and_overlaps_the_box() {
    let dump: serde_json::Value = serde_json::from_str(REF).unwrap();
    for (dark, scene) in scenes() {
        let reading = &dump[if dark { "context-menu" } else { "context-menu-light" }];
        let dimension = |name: &str, field: &str| reading[name]["rect"][field].as_f64().unwrap();
        for smoothing in SMOOTHING {
            let rt = window(scene, dark, smoothing);
            let menu = item(&rt, "context-ring-menu").unwrap().rect;
            let ring = item(&rt, "context-ring").unwrap().rect;
            let box_ = item(&rt, "composer-box").unwrap().rect;
            near(menu[2], dimension("menu", "width"), "width");
            near(menu[3], dimension("menu", "height"), "height");
            near(menu[0] + menu[2] - ring[0] - ring[2],
                dimension("menu", "right") - dimension("ring", "right"), "right edge relative to the ring");
            near(ring[1] - (menu[1] + menu[3]),
                dimension("ring", "top") - dimension("menu", "bottom"), "gap from the ring");
            assert!(menu[1] < box_[1] && menu[1] + menu[3] > box_[1] + box_[3] / 2.0);
            assert!(menu[0] >= box_[0] && menu[0] + menu[2] < box_[0] + box_[2]);
        }
    }
}

// shell.css:18270–18275 pins the menu's right edge to the ring's at every width. At 1215 px a menu
// aligned to the ring's left edge would not fit and Rune would flip it back, hiding the mistake;
// in a wide window it fits, so this is where the alignment itself is held.
#[test]
fn in_a_wide_window_the_context_menu_still_meets_the_ring_at_its_right_edge() {
    for (dark, scene) in scenes() {
        for smoothing in SMOOTHING {
            let rt = window_sized(scene, dark, smoothing, (1900.0, 1000.0));
            let menu = item(&rt, "context-ring-menu").unwrap().rect;
            let ring = item(&rt, "context-ring").unwrap().rect;
            near(menu[0] + menu[2] - ring[0] - ring[2], 0.0, "menu and ring meet at the right");
            assert!(menu[1] + menu[3] < ring[1], "the menu opens above the ring");
        }
    }
}

// Native-only option: opening Auto-compact does not move the anchor or the composer.
#[test]
fn the_expanded_auto_compact_picker_keeps_the_ring_anchor() {
    let dump: serde_json::Value = serde_json::from_str(REF).unwrap();
    let expected = &dump["context-menu"];
    let gap = expected["ring"]["rect"]["top"].as_f64().unwrap() - expected["menu"]["rect"]["bottom"].as_f64().unwrap();
    for smoothing in SMOOTHING {
        for dark in [true, false] {
            let rt = window(crate::scenes::context_menu_compact_scene, dark, smoothing);
            assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Recommended")), "the dropdown is expanded");
            let menu = item(&rt, "context-ring-menu").unwrap().rect;
            let ring = item(&rt, "context-ring").unwrap().rect;
            let box_ = item(&rt, "composer-box").unwrap().rect;
            near(menu[0] + menu[2] - ring[0] - ring[2], 0.0, "menu and ring meet at the right");
            near(ring[1] - menu[1] - menu[3], gap, "menu stays above the ring");
            assert!(menu[1] + menu[3] > box_[1] + box_[3] / 2.0);
        }
    }
}

// No interaction test in Electron: App.tsx:10720–10724 and Thread.tsx:1700–1702; the timestamp
// formatter is already pinned by missionView.test.ts:204–227. This measures the rendered condition.
#[test]
fn a_reopened_context_thread_says_when_it_started_before_the_first_message() {
    let dump: serde_json::Value = serde_json::from_str(REF).unwrap();
    for (dark, scene) in scenes() {
        let want = dump[if dark { "context-menu" } else { "context-menu-light" }]["started"]["text"].as_str();
        for smoothing in SMOOTHING {
            let rt = window(scene, dark, smoothing);
            let marker = item(&rt, "mission-started-words").expect("the opened ledger draws its Started line");
            assert_eq!(marker.text.as_deref(), want);
            let parent = item(&rt, "mission-started").unwrap().rect;
            near(marker.rect[0] + marker.rect[2] * 0.5, f64::from(parent[0] + parent[2] * 0.5), "centred in the thread");
            let prompt = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Summarize this context fixture.")).unwrap();
            assert!(marker.rect[1] + marker.rect[3] <= prompt.rect[1]);
        }
    }
}

#[test]
fn only_a_reopened_conversation_with_a_readable_start_has_a_marker() {
    for (dark, scene) in scenes() {
        for smoothing in SMOOTHING {
            let mut rt = window(scene, dark, smoothing);
            rt.state.ledger_restored = false;
            rt.invalidate();
            settle(&mut rt);
            assert!(item(&rt, "mission-started").is_none(), "a known live timestamp is not a restored start");
            rt.state.ledger_restored = true;
            rt.state.ledger.as_mut().unwrap().snapshot.started_label = None;
            rt.invalidate();
            settle(&mut rt);
            assert!(item(&rt, "mission-started").is_none(), "an unreadable timestamp has no marker");
        }
    }
}

// Composer.tsx:2742–2750, ContextRing.tsx:73–89 and shell.css:25141–25153:
// the 26px button's name comes from the separate, centred 14px image.
#[test]
fn the_context_button_keeps_its_name_and_the_pie_inside_its_footer_seat() {
    fn named<'a>(tree: &'a serde_json::Value, key: &str) -> Option<&'a str> {
        if tree["key"].as_str() == Some(key) { return tree["name"].as_str(); }
        tree["children"].as_array()?.iter().find_map(|node| named(node, key))
    }
    for (dark, scene) in scenes() {
        for smoothing in SMOOTHING {
            for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
                let rt = window_sized(scene, dark, smoothing, size);
                let seat = item(&rt, "context-ring").unwrap().rect;
                let pie = item(&rt, "context-ring-disc").unwrap();
                assert_eq!(seat[2..], [26.0, 26.0]);
                assert_eq!(pie.rect[2..], [14.0, 14.0]);
                assert_eq!(pie.rect[0] - seat[0], 6.0);
                assert_eq!(pie.rect[1] - seat[1], 6.0);
                let words = "Context: 118k of 400k used, 30%";
                assert_eq!(pie.label.as_deref(), Some(words));
                assert_eq!(named(&rt.accessibility_json(), "context-ring"), Some(words));
            }
        }
    }
}
