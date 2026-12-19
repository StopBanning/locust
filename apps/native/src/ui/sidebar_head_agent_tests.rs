//! Electron's wide sidebar, measured through the mounted application, not a second sidebar.
use super::*;

fn each_window(seed: fn(&mut State), mut check: impl FnMut(&mut rune::Runtime<State>, bool)) {
    let _families = rune::text::with_families("Figtree", "Geist Mono");
    for size in [(1215.0, 800.0), (1900.0, 1000.0)] {
        for dark in [true, false] {
            for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
                let mut s = State::default();
                seed(&mut s);
                s.appearance = Some(dark);
                s.layout_pref = "wide".into();
                s.browser.initialized = true;
                let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
                fonts.set_font_smoothing(smoothing);
                let mut rt = rune::Runtime::with_text(s, crate::view, size, rune::Env::new(dark, 1.0), fonts);
                rt.frame(0.0);
                rt.frame(0.7);
                check(&mut rt, dark);
            }
        }
    }
}

fn by_key(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("the real window draws {key}"))
}

fn close(got: f32, want: f32) {
    assert!((got - want).abs() < 0.08, "drawn {got}px, Electron {want}px");
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.7);
}

// CSS geometry, no Electron unit case: Sidebar.tsx:1062–1098; shell.css:204–241,276–285,17683–17693.
// Chromium's real dump gives Home [16,58,147.52,24] and Add [223,56,28,28].
#[test]
fn the_sidebar_head_hugs_the_two_logos_and_keeps_a_full_size_add() {
    each_window(crate::scenes::empty_scene, |rt, dark| {
        let side = by_key(rt, "sidebar").rect;
        let head = by_key(rt, "sidebar-head").rect;
        let home = by_key(rt, "sidebar-home-button");
        let add = by_key(rt, "sidebar-add-button");
        let mark = by_key(rt, "sidebar-add-mark").rect;
        let search = by_key(rt, "sidebar-search-box").rect;
        let tabs = by_key(rt, "sidebar-places").rect;
        assert!(home.focusable && add.focusable);
        assert_eq!(home.label.as_deref(), Some("Home"));
        assert_eq!(add.label.as_deref(), Some("Add"));
        assert!(!rt.elements().iter().any(|e| e.path.starts_with(&home.path) && e.label.as_deref() == Some("Locust")),
            "the Home button names the lockup, not a second labelled control");
        for (actual, expected) in [
            (head[1] - side[1], 0.0), (head[3], 58.0), (home.rect[0] - side[0], 16.0),
            (home.rect[1] - side[1], 20.0), (home.rect[2], 147.52), (home.rect[3], 24.0),
            (side[0] + side[2] - add.rect[0] - add.rect[2], 17.0), (add.rect[1] - side[1], 18.0),
            (add.rect[2], 28.0), (add.rect[3], 28.0), (add.radius, 8.0),
            (mark[0] - add.rect[0], 7.0), (mark[1] - add.rect[1], 7.0), (mark[2], 14.0), (mark[3], 14.0),
            (search[0] - side[0], 14.0), (search[1] - side[1], 58.0),
            (side[0] + side[2] - search[0] - search[2], 15.0), (search[3], 32.0),
            (tabs[1] - search[1] - search[3], 0.0),
        ] { close(actual, expected); }
        assert_eq!(add.fill, Color::TRANSPARENT);
        let at = (add.rect[0] + 10.0, add.rect[1] + 10.0);
        rt.pointer_move(at.0, at.1);
        rt.frame(1.0);
        let wash = rune::color::hex(if dark { "#ffffff12" } else { "#1c1e1d12" }).unwrap().premul(1.0);
        assert!(rt.instances.iter().any(|i| {
            i.rect.iter().zip(add.rect).all(|(a, b)| (a - b).abs() < 0.08)
                && i.fill.iter().zip(wash).all(|(a, b)| (a - b).abs() < 0.003)
        }), "the 28px Add paints Electron's stronger hover wash");
    });
}

// Sidebar.tsx:1065–1067,1081–1092: the two named buttons do not share their hit area or actions.
#[test]
fn the_sidebar_add_opens_there_and_the_home_lockup_goes_home() {
    each_window(crate::scenes::empty_scene, |rt, _| {
        let add = by_key(rt, "sidebar-add-button").rect;
        press(rt, "sidebar-add-button");
        assert_eq!(by_key(rt, "sidebar-add-button").expanded, Some(true));
        assert!(crate::context_menu::is_anchored_to(&rt.state, "sidebar-add-button"));
        assert_eq!(rt.state.add_menu_at, add);
        rt.update(|s, _| s.row_menu = None);
        rt.frame(0.7);
        press(rt, "sidebar-home-button");
        assert_eq!(crate::page_shown(&rt.state), crate::pages::Page::Home);
    });
}

// CSS geometry: shell.css:19900–19904,20093–20126,25957–25959; tokens.css:570,574–576.
// Sidebar.tsx:1240–1248 keeps the selected face's border as well as its fill.
#[test]
fn the_agent_buttons_sit_below_full_line_boxes_and_only_the_pick_has_a_ring() {
    each_window(crate::scenes::empty_scene, |rt, dark| {
        let side = by_key(rt, "sidebar").rect;
        let tabs = by_key(rt, "sidebar-places").rect;
        let strip = by_key(rt, "sidebar-faces").rect;
        close(tabs[3], 40.6);
        close(strip[1] - tabs[1] - tabs[3], 0.0);
        close(strip[3], 46.0);
        for (i, id) in ["scout", "argon", "codec"].into_iter().enumerate() {
            let face = by_key(rt, &format!("teammate-{id}"));
            close(face.rect[0] - side[0], 6.0 + i as f32 * 40.0);
            close(face.rect[1] - strip[1], 4.0);
            close(face.rect[2], 36.0);
            close(face.rect[3], 36.0);
            close(face.radius, 7.0);
            if id == "codec" {
                assert_eq!(face.fill.hex(), if dark { "#1e2223ff" } else { "#e7e6e1ff" });
                assert_eq!(face.border.hex(), if dark { "#ffffff38" } else { "#1c1e1d3d" });
                close(face.border_width, 1.0);
            } else {
                assert_eq!(face.border, Color::TRANSPARENT);
            }
        }
        let first = by_key(rt, "recent-sample-2").rect;
        let second = by_key(rt, "recent-sample-1").rect;
        close(first[1] - strip[1] - strip[3], 4.0);
        close(second[1] - first[1], 32.0);
    });
}

// Sidebar.tsx:1240–1269 and App.tsx:4214–4227,9416 distinguish the owner of a
// displayed live turn from the teammate the person deliberately picks.
#[test]
fn merely_watching_a_teammates_live_turn_does_not_pick_their_face() {
    each_window(|s| {
        crate::scenes::ledger_scene(s, true, false);
        s.selected = usize::MAX;
        s.ledger_restored = false;
    }, |rt, _| {
        assert_eq!(selected_conversation(&rt.state).unwrap().0.name, "Codec", "the thread still belongs to Codec");
        let codec = by_key(rt, "teammate-codec");
        assert_eq!(codec.border, Color::TRANSPARENT, "the app merely shows the live turn");
        rt.update(|s, _| s.ledger_restored = true);
        rt.frame(0.7);
        let reopened = by_key(rt, "teammate-codec");
        assert_ne!(reopened.border, Color::TRANSPARENT, "opening their saved conversation addresses Codec");
        close(reopened.border_width, 1.0);
    });
}

// Sidebar.tsx:586–595 sorts by the newest conversation. The paired fixture has
// a saved Codec turn open in the workroom and listed once in its history.
#[test]
fn the_saved_turn_from_the_picture_history_puts_codec_first() {
    each_window(crate::scenes::thread_next_scene, |rt, _| {
        let codec = by_key(rt, "teammate-codec").rect;
        let scout = by_key(rt, "teammate-scout").rect;
        let argon = by_key(rt, "teammate-argon").rect;
        close(codec[0], 6.0);
        close(scout[0] - codec[0], 40.0);
        close(argon[0] - scout[0], 40.0);
        let rows = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("conversation-title-synthetic-ledger"))
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 1, "the paired history lists its opened record once");
        assert_eq!(rows[0].text.as_deref(), Some("Clean up the update images."));
        assert_eq!(selected_conversation(&rt.state).unwrap().0.name, "Codec");
    });
}

// Sidebar.tsx:1083–1092 uses .lc-iconbutton; shell.css:248–273 gives its
// ease hover, immediate :active transform and no other transform transition.
#[test]
fn the_sidebar_add_fades_on_both_edges_but_its_active_transform_does_not() {
    let shell = include_str!("../../../desktop/src/renderer/src/shell.css");
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let hover = tokens.split_once("--lc-motion-hover: ").unwrap().1
        .split_once("ms;").unwrap().0.parse::<f64>().unwrap() / 1000.0;
    let block = shell.split_once(".lc-iconbutton:active:not(:disabled) {").unwrap().1;
    let scale = block.split_once("scale(").unwrap().1.split_once(')').unwrap().0.parse::<f32>().unwrap();
    each_window(crate::scenes::empty_scene, |rt, _| {
        let key = "sidebar-add-button";
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_move(x, y);
        for _ in 0..3 { rt.frame(hover / 6.0); }
        let alpha = by_key(rt, key).hover;
        assert!(alpha > 0.0 && alpha < 0.95, "hover mid-flight: {alpha}");
        for _ in 0..6 { rt.frame(hover / 6.0); }
        assert_eq!(by_key(rt, key).hover, 1.0);
        rt.pointer_down(x, y);
        rt.frame(0.0);
        assert!((by_key(rt, key).scale - scale).abs() < 0.0001, "active immediately");
        rt.pointer_move(x - 100.0, y + 100.0);
        rt.pointer_up(x - 100.0, y + 100.0);
        rt.frame(0.0);
        assert_eq!(by_key(rt, key).scale, 1.0, "a release outside does not spring");
        for _ in 0..9 { rt.frame(hover / 6.0); }
        assert_eq!(by_key(rt, key).hover, 0.0);
    });
}

// Sidebar.tsx:2020–2030, shell.css:16994–17012: Settings and Board use
// the footer background transition, not an authored :active scale.
#[test]
fn both_sidebar_footer_buttons_fade_their_wash_without_shrinking() {
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let t = tokens.split_once("--lc-motion-hover: ").unwrap().1.split_once("ms;").unwrap()
        .0.parse::<f64>().unwrap()/1000.0;
    each_window(crate::scenes::empty_scene, |rt, _| {
        for key in ["sidebar-footer-settings", "sidebar-footer-board"] {
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            for _ in 0..3 { rt.frame(t/8.0); }
            let mid = by_key(rt, key).hover;
            assert!(mid > 0.05 && mid < 0.95, "{key} should not snap: {mid}");
            for _ in 0..8 { rt.frame(t/8.0); }
            assert_eq!(by_key(rt, key).hover, 1.0);
            rt.pointer_down(x, y);
            rt.frame(0.0);
            assert_eq!(by_key(rt, key).scale, 1.0);
            rt.pointer_move(0.0, 0.0);
            rt.pointer_up(0.0, 0.0);
            for _ in 0..3 { rt.frame(t/8.0); }
            let mid = by_key(rt, key).hover;
            assert!(mid > 0.05 && mid < 0.95, "{key} should fade out: {mid}");
            for _ in 0..8 { rt.frame(t/8.0); }
            assert_eq!(by_key(rt, key).hover, 0.0);
        }
    });
}
