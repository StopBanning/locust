//! The normalized Electron roster: Codec selected and working, Argon working, Scout idle.
use super::*;
use rune::{Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const CODEC: &str = "teammate-codec";
const MARK: &str = "bot-mark-roster-codec-codex";

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..14 { rt.frame(1.0 / 30.0); }
}

fn window(dark: bool) -> Box<Runtime<State>> {
    let mut state = State::default();
    crate::scenes::thread_rich_scene(&mut state);
    for mate in &mut state.teammates {
        mate.busy = matches!(mate.id.as_str(), "codec" | "argon");
    }
    state.selected = state.teammates.iter().position(|mate| mate.id == "codec").unwrap();
    state.browser.initialized = true;
    state.appearance = Some(dark);
    state.layout_pref = "wide".into();
    let mut rt = Box::new(Runtime::with_text(
        state, crate::view, (1219.0, 800.0), Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    ));
    rt.set_full_keyboard_access(true);
    settle(&mut rt);
    rt
}

fn item(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key} in the mounted roster"))
}

fn mark_visible(rt: &Runtime<State>, visible: bool) {
    let mark = item(rt, MARK);
    assert!((mark.opacity - if visible {1.0} else {0.0}).abs() < 0.01,
        "the mounted mark must be {} (opacity {})", if visible {"shown"} else {"hidden"}, mark.opacity);
}

// Electron Sidebar.tsx:1236–1252,1283–1296; shell.css:20123–20126,20134–20141,26204–26215.
#[test]
fn the_roster_keeps_its_selected_edge_without_adding_availability_spots() {
    use crate::look::{bot_stage::PresenceDot, faces::drawn_presence};
    for dark in [false, true] {
        let rt = window(dark);
        let colors = crate::look::tokens(dark);
        let codec = item(&rt, CODEC);
        let idle = item(&rt, "teammate-scout");
        assert_eq!(codec.border, colors.color("focus-edge"));
        assert_eq!(codec.fill, colors.color("bg-selected"));
        assert_eq!(codec.border_width, 1.0);
        assert_eq!(idle.border.a, 0.0, "only the addressed teammate has the edge");
        let pip_rule = CSS.split_once("\n.lc-faces__pip {").unwrap().1.split_once('}').unwrap().0;
        assert!(!pip_rule.contains("background"), "the separate CSS pip has no normal paint");
        for id in ["codec", "argon", "scout"] {
            assert_eq!(item(&rt, &format!("roster-pip-{id}")).fill.a, 0.0, "not a second visible status mark for {id}");
        }
        assert_eq!(drawn_presence("roster-codec"), Some(Some(PresenceDot::Working)));
        assert_eq!(drawn_presence("roster-argon"), Some(Some(PresenceDot::Working)));
        assert_eq!(drawn_presence("roster-scout"), Some(None));
        mark_visible(&rt, false);
    }
}

// Electron Sidebar.tsx:1241–1243,1257–1262,1288–1293; shell.css:5354–5369,26204–26215.
#[test]
fn a_roster_maker_badge_is_revealed_by_that_faces_hover_and_keyboard_focus_only() {
    for dark in [true, false] {
        let mut rt = window(dark);
        mark_visible(&rt, false);
        let (x, y) = rt.find(CODEC).unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        mark_visible(&rt, true);
        // Only this group reveals a badge. Argon's actual configured badge
        // is untouched; the roster fixture's route could evolve independently.
        let other = rt.elements().into_iter().find(|e| e.key.as_deref()
            .is_some_and(|k| k.starts_with("bot-mark-roster-argon-"))).expect("Argon's own configured badge");
        assert!(other.opacity < 0.01, "hover does not light up another teammate's badge");
        let badge = item(&rt, MARK);
        let bot_css = CSS.split_once("\n.lc-bot__mark {").unwrap().1.split_once('}').unwrap().0;
        let width: f32 = bot_css.split_once("width: ").unwrap().1.split_once('%').unwrap().0.parse().unwrap();
        let bot = item(&rt, "bot-roster-codec");
        assert!((badge.rect[2] - bot.rect[2] * width / 100.0).abs() < 0.1, "measured badge disc");
        let colors = crate::look::tokens(dark);
        assert_eq!(badge.fill, colors.color("bg-sidebar"));
        let maker = rt.elements().into_iter().find(|e| e.key.as_deref()==Some("bot-maker-icon")
            && e.path.contains(MARK)).expect("the hovered badge contains the maker's mark");
        assert_eq!(maker.text_color, Some(colors.color("text-secondary")));
        rt.pointer_move(700.0, 100.0);
        settle(&mut rt);
        mark_visible(&rt, false);
        for _ in 0..35 {
            rt.key(Key::Tab.into());
            settle(&mut rt);
            if item(&rt, CODEC).focus_visible { break; }
        }
        assert!(item(&rt, CODEC).focus_visible, "the real Tab order reaches the face");
        mark_visible(&rt, true);
        rt.key(Key::Tab.into());
        settle(&mut rt);
        assert!(!item(&rt, CODEC).focused);
        mark_visible(&rt, false);
    }
}
