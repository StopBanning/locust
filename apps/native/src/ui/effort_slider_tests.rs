//! Electron's `the-effort-control-is-claude-codes.test.tsx`, `the-effort-thumb-is-claude-codes-shape.test.ts` and
//! `the-effort-track-takes-the-pointer.test.ts`, drawn headless through `effort_panel` and driven with the pointer and
//! the keys. The cases that need no window (the level's words, the stops' numbers, MOVE) are in
//! `core/src/effort_levels_tests.rs`.
use super::*;
use rune::{Env, Runtime};
use serde_json::Value;

const FIVE: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
const T: &str = "tm_effort";

fn levels(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

/// The picked level, kept where the picker keeps it: the turn's pick for this conversation.
fn picked(s: &State) -> Option<String> {
    s.picks.get(T).and_then(|p| p.effort.clone())
}

thread_local! {
    /// The levels, runtime and appearance the view draws (a Runtime's view is a plain fn).
    static CASE: std::cell::RefCell<(Vec<String>, &'static str, bool)> = const { std::cell::RefCell::new((Vec::new(), "claude", true)) };
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let (supported, runtime, dark) = CASE.with(|c| c.borrow().clone());
    let l = crate::look::controls::Look::new(dark);
    let pick: PickLevel = Rc::new(|s: &mut State, level: String| {
        s.picks.insert(T.into(), TurnPick { model: "m".into(), effort: Some(level), runtime: None, account: None });
    });
    let effort = picked(s);
    col().w_full().pt(80.0).px(20.0).child(effort_panel(s, &l, &supported, effort.as_deref(), runtime, pick))
}

fn runtime_on(supported: &[&str], effort: Option<&str>, runtime: &'static str, dark: bool) -> Runtime<State> {
    let mut s = State::default();
    if let Some(e) = effort {
        s.picks.insert(T.into(), TurnPick { model: "m".into(), effort: Some(e.into()), runtime: None, account: None });
    }
    CASE.with(|c| *c.borrow_mut() = (levels(supported), runtime, dark));
    let mut rt = Runtime::new(s, view, (400.0, 400.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn draw(supported: &[&str], effort: &str) -> Runtime<State> {
    runtime_on(supported, Some(effort), "claude", true)
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|n| n.text).collect()
}

fn keyed(rt: &Runtime<State>, prefix: &str) -> usize {
    rt.elements().into_iter().filter(|n| n.key.as_deref().is_some_and(|k| k.starts_with(prefix))).count()
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap_or_else(|| panic!("no {key} drawn")).0
}

fn node<'a>(tree: &'a Value, key: &str) -> Option<&'a Value> {
    if tree["key"] == key {
        return Some(tree);
    }
    tree["children"].as_array()?.iter().find_map(|child| node(child, key))
}

fn a11y(rt: &Runtime<State>, key: &str) -> Value {
    node(&rt.accessibility_json(), key).unwrap_or_else(|| panic!("no {key} in the accessibility tree")).clone()
}

fn has_state(n: &Value, which: &str) -> bool {
    n["states"].as_array().is_some_and(|all| all.iter().any(|s| s == which))
}

// --- the-effort-control-is-claude-codes.test.tsx: the control

// case: reads "Effort Max", with a ? that says what the level costs
#[test]
fn the_control_reads_effort_max_with_a_question_mark_that_says_what_the_level_costs() {
    let mut rt = draw(&FIVE, "max");
    let said = texts(&rt);
    assert!(said.iter().any(|t| t == "Effort"), "{said:?}");
    assert!(said.iter().any(|t| t == "Max"), "{said:?}");
    let (x, y) = rt.find("effort-what").expect("the ?");
    rt.pointer_move(x, y);
    rt.frame(0.1);
    rt.frame(0.6);
    let tip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("effort-what-tooltip")).and_then(|e| e.label);
    assert_eq!(tip.as_deref(), Some("Max: slowest, costliest"));
}

// case: names the ends, Faster to Smarter, and draws a stop for every level the model has
#[test]
fn the_control_names_the_ends_faster_to_smarter_and_draws_a_stop_for_every_level_the_model_has() {
    let rt = draw(&FIVE, "max");
    let said = texts(&rt);
    let faster = said.iter().position(|t| t == "Faster").expect("Faster");
    assert_eq!(said.get(faster + 1).map(String::as_str), Some("Smarter"), "{said:?}");
    assert_eq!(keyed(&rt, "effort-notch-"), 5);
    // Everything up to the level reads as passed.
    assert_eq!(keyed(&rt, "effort-notch-passed-"), 5);
    assert_eq!(keyed(&draw(&FIVE, "medium"), "effort-notch-passed-"), 2);
}

// case: puts the stops end to end along the track, and the thumb on its level
#[test]
fn the_control_puts_the_thumb_on_its_level() {
    let rt = draw(&FIVE, "high");
    let track = rect(&rt, "effort-scale");
    let thumb = rect(&rt, "effort-thumb");
    // EffortSlider.tsx:96–105: 216 track, 16 thumb, 13 end insets. Middle - half thumb = 100.
    let want = 100.0;
    let first = rect(&rt, "effort-notch-passed-0");
    let last = rect(&rt, "effort-notch-4");
    assert_eq!(first[0] + 1.0 - track[0], 13.0);
    assert_eq!(last[0] + 1.0 - track[0], 203.0);
    assert!((thumb[0] - track[0] - want).abs() < 0.01, "thumb at {} of the track, want {want}", thumb[0] - track[0]);
}

// case: has ONE thumb, and it is the liquid (Colin, 2026-09-26: "we gotta pick one")
#[test]
fn the_control_has_one_thumb_and_no_drop() {
    let rt = draw(&FIVE, "max");
    assert_eq!(keyed(&rt, "effort-thumb"), 1);
    assert_eq!(keyed(&rt, "effort-drop"), 0);
}

// case: is a real range input over the track: the browser keeps its keys, its snapping and its name
#[test]
fn the_control_is_a_real_range_control_over_the_track_with_its_keys_its_snapping_and_its_name() {
    let mut rt = draw(&FIVE, "high");
    let slider = a11y(&rt, "effort-scale");
    assert_eq!(slider["role"], "slider", "{slider}");
    assert_eq!(slider["name"], "Reasoning effort");
    assert_eq!(slider["value"], "High", "{slider}");
    // [value, min, max, step]: min 0, max 4, step 1, value 2.
    assert_eq!(slider["range"], serde_json::json!([2.0, 0.0, 4.0, 1.0]), "{slider}");
    // Its keys: one level a press.
    rt.set_tab_visits_controls(true);
    rt.key(rune::KeyEvent { key: rune::Key::Tab, mods: Default::default() });
    rt.frame(0.016);
    assert!(has_state(&a11y(&rt, "effort-scale"), "focused"), "{}", a11y(&rt, "effort-scale"));
    rt.key(rune::KeyEvent { key: rune::Key::Right, mods: Default::default() });
    rt.frame(0.016);
    assert_eq!(picked(&rt.state).as_deref(), Some("xhigh"));
    rt.key(rune::KeyEvent { key: rune::Key::Left, mods: Default::default() });
    rt.frame(0.016);
    assert_eq!(picked(&rt.state).as_deref(), Some("high"));
    // One level: nothing to move.
    let one = draw(&["high"], "high");
    assert!(has_state(&a11y(&one, "effort-scale"), "disabled"), "{}", a11y(&one, "effort-scale"));
}

// case: offers the fast variant as a switch where the model has one, and says it in the name
#[test]
fn the_control_offers_the_fast_variant_as_a_switch_where_the_model_has_one_and_says_it_in_the_name() {
    let rt = draw(&FIVE, "max");
    assert!(!texts(&rt).iter().any(|t| t == "Fast variant"));
    let cursor = ["low", "low-fast", "medium", "medium-fast", "high", "high-fast"];
    let mut rt = draw(&cursor, "high-fast");
    let switch = a11y(&rt, "effort-fast");
    assert_eq!(switch["role"], "switch", "{switch}");
    assert!(has_state(&switch, "checked"), "{switch}");
    assert!(texts(&rt).iter().any(|t| t == "High · Fast"), "{:?}", texts(&rt));
    let (x, y) = rt.find("effort-fast").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(picked(&rt.state).as_deref(), Some("high"), "the switch off is the plain level the runtime listed");
}

// --- the-effort-thumb-is-claude-codes-shape.test.ts

// case: is Claude Code's: a white rounded rectangle, 16 x 20, 4px corners -- painted by the liquid
#[test]
fn the_thumb_is_claude_codes_a_white_rounded_rectangle_16_by_20_with_4px_corners() {
    for dark in [true, false] {
        let rt = runtime_on(&FIVE, Some("medium"), "claude", dark);
        let thumb = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("effort-thumb")).unwrap();
        assert_eq!((thumb.rect[2], thumb.rect[3]), (16.0, 20.0));
        assert_eq!(thumb.radius, 4.0);
        assert_eq!(thumb.fill, rune::color::hex("#ffffff").unwrap(), "dark {dark}");
    }
}

// case: fills the track's height, as Claude Code's does
#[test]
fn the_thumb_fills_the_tracks_height_as_claude_codes_does() {
    let rt = draw(&FIVE, "medium");
    assert_eq!(rect(&rt, "effort-scale")[3], 20.0);
    assert_eq!(rect(&rt, "effort-thumb")[3], rect(&rt, "effort-scale")[3]);
}

// case: is ONE thing (Colin, 2026-09-26: "a rectangle with no gooey with a gooey circle behind it, we gotta pick one")
#[test]
fn the_thumb_is_one_thing_nothing_else_paints_it() {
    let rt = draw(&FIVE, "medium");
    let thumb = rect(&rt, "effort-thumb");
    assert_eq!(keyed(&rt, "effort-drop"), 0);
    // Nothing else filled is drawn on the thumb's box.
    let others: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| e.key.as_deref() != Some("effort-thumb") && e.fill.a > 0.0 && e.rect == thumb)
        .map(|e| e.key)
        .collect();
    assert!(others.is_empty(), "{others:?}");
}

// case: sits on a fill that shows, as Claude Code's does
#[test]
fn the_thumb_sits_on_a_fill_that_shows_as_claude_codes_does() {
    for dark in [true, false] {
        let fill = crate::look::controls::Look::new(dark).c("effort-fill");
        assert!(fill.a >= 0.3, "dark {dark}: {}", fill.a);
        let rt = runtime_on(&FIVE, Some("medium"), "claude", dark);
        let drawn = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("effort-fill")).unwrap();
        assert_eq!(drawn.fill, fill);
    }
}

// --- the-effort-track-takes-the-pointer.test.ts

// case: lets the pointer through the input to the track
#[test]
fn the_track_takes_the_pointer_and_picks_as_the_held_thumb_crosses_each_stop() {
    let mut rt = draw(&FIVE, "low");
    let track = rect(&rt, "effort-scale");
    let y = track[1] + 10.0;
    rt.pointer_down(track[0] + stop_position(0, 5), y);
    rt.frame(0.016);
    assert!(rt.state.effort_held.is_some(), "the track holds the thumb");
    rt.pointer_move(track[0] + stop_position(2, 5), y);
    rt.frame(0.016);
    assert_eq!(picked(&rt.state).as_deref(), Some("high"), "picked as it changes, not only on letting go");
    rt.pointer_move(track[0] + stop_position(3, 5) + 4.0, y);
    rt.frame(0.016);
    assert_eq!(picked(&rt.state).as_deref(), Some("xhigh"));
    rt.pointer_up(track[0] + stop_position(3, 5) + 4.0, y);
    rt.frame(0.016);
    assert_eq!(rt.state.effort_held, None, "let go, it settles on the stop");
    // It eases the last of the way (Electron's 320ms at rest); let it arrive.
    for t in [0.2, 0.5, 1.0, 2.0] {
        rt.frame(t);
    }
    let thumb = rect(&rt, "effort-thumb");
    assert!((thumb[0] - track[0] - (stop_position(3, 5) - THUMB_WIDTH / 2.0)).abs() < 0.01);
}

// case: does not start a scroll or a selection with a drag
#[test]
fn the_track_does_not_start_a_selection_with_a_drag() {
    let mut rt = draw(&FIVE, "low");
    let track = rect(&rt, "effort-scale");
    let ends = rect(&rt, "effort-ends");
    let y = track[1] + 10.0;
    rt.pointer_down(track[0] + 20.0, y);
    rt.pointer_move(track[0] + 120.0, ends[1] + 4.0);
    rt.pointer_move(track[0] + 180.0, y);
    rt.pointer_up(track[0] + 180.0, y);
    rt.frame(0.016);
    let selected: Vec<_> = rt.elements().into_iter().filter_map(|e| e.selected).filter(|t| !t.is_empty()).collect();
    assert!(selected.is_empty(), "{selected:?}");
    // 180 along the track is nearest the last stop (203), not the fourth (155.5).
    assert_eq!(picked(&rt.state).as_deref(), Some("max"), "the drag went to the track");
}

// case: keeps the fill under a held thumb
#[test]
fn the_track_keeps_the_fill_under_a_held_thumb() {
    let mut rt = draw(&FIVE, "low");
    let track = rect(&rt, "effort-scale");
    let y = track[1] + 10.0;
    rt.pointer_down(track[0] + 30.0, y);
    rt.pointer_move(track[0] + 97.0, y);
    rt.frame(0.016);
    let fill = rect(&rt, "effort-fill");
    let thumb = rect(&rt, "effort-thumb");
    assert!((fill[2] - 97.0).abs() < 0.01, "fill {} wide", fill[2]);
    assert!((thumb[0] + THUMB_WIDTH / 2.0 - (fill[0] + fill[2])).abs() < 0.01, "the fill ends at the thumb's centre");
    rt.pointer_up(track[0] + 97.0, y);
}

#[test]
fn the_footer_says_how_cursor_takes_an_effort_and_nothing_elsewhere() {
    let rt = runtime_on(&["low", "high"], Some("low"), "cursor", true);
    assert!(texts(&rt).iter().any(|t| t == "Cursor puts the effort in the model name."));
    let rt = runtime_on(&["low", "high"], Some("low"), "claude", true);
    assert_eq!(keyed(&rt, "effort-footer"), 0);
}

// --- the control where the window draws it: the model picker's foot (Composer.tsx's RoutePicker effort slot)

fn picker_view(s: &State, _: &mut Cx<State>) -> El {
    let mate = locust_core::engine::Teammate {
        id: T.into(),
        name: "Wren".into(),
        role: "Coder".into(),
        runtime: Some("claude".into()),
        model: Some("haiku".into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    };
    let effort = s.picks.get(T).and_then(|p| p.effort.clone());
    let model = s.picks.get(T).map(|p| p.model.clone()).unwrap_or_else(|| "haiku".into());
    col().w_full().child(crate::thread_view::model_picker(s, &crate::look::controls::Look::new(true), T, &mate, None, &model, effort.as_deref(), false))
}

#[test]
fn the_model_pickers_foot_is_the_effort_control_on_the_models_default_level() {
    let mut s = State::default();
    s.models.insert(
        T.into(),
        vec![locust_core::engine::Models {
            runtime: "claude".into(),
            model: Some("haiku".into()),
            effort: None,
            teammate: None,
            models: vec![locust_core::engine::Model { id: "haiku".into(), name: "Haiku 5.5".into(), efforts: levels(&["low", "medium", "high"]) }],
        }],
    );
    let mut rt = Runtime::new(s, picker_view, (600.0, 700.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let said = texts(&rt);
    assert!(!said.iter().any(|t| t == "Level"), "the Level chips are gone: {said:?}");
    assert_eq!(keyed(&rt, "effort-notch-"), 3);
    // No level chosen: the model's default, medium (status.ts defaultEffort).
    assert!(said.iter().any(|t| t == "Medium"), "{said:?}");
    let track = rect(&rt, "effort-scale");
    // The picker fills its slot (RoutePicker.tsx:740–744,
    // shell.css:14311–14329). The high stop is not on the standalone
    // panel's 216px track; press the real painted notch in this picker.
    let high = rect(&rt, "effort-notch-2");
    let (x, y) = (high[0] + high[2] / 2.0, high[1] + high[3] / 2.0);
    assert!(x > track[0] + track[2] / 2.0 && x < track[0] + track[2]);
    assert!(y > track[1] && y < track[1] + track[3]);
    assert!(track[0] + track[2] - x < 20.0, "the last stop is at the track's end");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let pick = rt.state.picks.get(T).expect("a pick for this turn");
    assert_eq!((pick.model.as_str(), pick.effort.as_deref()), ("haiku", Some("high")));
}


fn drawn(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn color(s: &str, a: f32) -> rune::Color {
    // Native tokens store the resolved CSS colours as hex RGBA; match the exact byte.
    rune::color::hex(s).unwrap().alpha((a * 255.0).round() / 255.0)
}

// Electron has no pixel/layout case for shell.css:14323–14330,18330–18349.
#[test]
fn question_and_labels_fit_the_track_and_leave_the_css_gaps() {
    let rt = draw(&FIVE, "high");
    let head = drawn(&rt, "effort-head").rect;
    let mark = drawn(&rt, "effort-question-mark").rect;
    let help = drawn(&rt, "effort-what").rect;
    let ends = drawn(&rt, "effort-ends").rect;
    let track = drawn(&rt, "effort-scale").rect;
    assert_eq!(head[2], 216.0);
    assert_eq!((help[2], help[3]), (16.0, 16.0));
    assert_eq!(head[0] + head[2], help[0] + help[2]);
    assert_eq!(mark[3], 10.0);
    assert_eq!(ends[1] - (head[1] + head[3]), 8.0);
    assert_eq!(track[1] - (ends[1] + ends[3]), 4.0);
}

// Electron has no visual case for .lc-effortpanel__fast.is-on, shell.css:18486–18508.
// The resolved swatches are from tokens.css:232–236,279–282 and 831–854.
#[test]
fn fast_variant_uses_the_on_tint_and_ink_and_the_plain_edge_lifts_on_hover() {
    for (dark, ink, base_border, hover_border, tint, active_border) in [
        (true, "#f2efe9", color("#ffffff", 0.09), color("#ffffff", 0.16), 0.07, 0.2),
        (false, "#1c1e1d", color("#1c1e1d", 0.12), color("#1c1e1d", 0.24), 0.06, 0.22),
    ] {
        let levels = ["low", "low-fast", "high", "high-fast"];
        let rt = runtime_on(&levels, Some("high-fast"), "claude", dark);
        let row = drawn(&rt, "effort-fast");
        assert_eq!(row.rect[2], 216.0);
        assert_eq!(row.radius, 7.0);
        assert_eq!(row.fill, color(ink, tint));
        assert_eq!(row.border, color(ink, active_border));
        assert_eq!(drawn(&rt, "effort-fast-label").text_color, Some(color(ink, 1.0)));
        let mut rt = runtime_on(&levels, Some("high"), "claude", dark);
        let row = drawn(&rt, "effort-fast");
        assert_eq!(row.fill.a, 0.0);
        assert_eq!(row.border, base_border);
        // Hover on the whole row, not the small switch.
        rt.pointer_move(row.rect[0] + 12.0, row.rect[1] + row.rect[3] / 2.0);
        rt.frame(0.2);
        assert_eq!(drawn(&rt, "effort-fast").border, hover_border);
    }
}

// Electron has no layout case for the picker's .lc-menu__foot (shell.css:18148–18154).
#[test]
fn cursor_note_has_a_hairline_before_its_eight_points_of_padding() {
    let rt = runtime_on(&["low", "high"], Some("low"), "cursor", true);
    let foot = drawn(&rt, "effort-footer");
    let text = drawn(&rt, "effort-footer-copy");
    assert_eq!(foot.border_width, 1.0);
    assert_eq!(foot.border, color("#ffffff", 0.06));
    assert_eq!(foot.rect[2], 216.0);
    assert_eq!(text.rect[0] - foot.rect[0], 12.0);
    assert_eq!(text.rect[1] - foot.rect[1], 9.0);
    assert_eq!(foot.rect[1] + foot.rect[3] - text.rect[1] - text.rect[3], 8.0);
    assert_eq!(text.text.as_deref(), Some("Cursor puts the effort in the model name."));
}

// Chromium 152, actual EffortSlider.tsx and liquid-gooey 0.2.1: measured in the
// picker track at rest and 16 ms after pressing at track x=97. SVG has one
// body: [5,0,16,20] at rest; [20.89,1.63,20.8,16.74] at the first moving frame.
// Compare the rendered white silhouette, not the unchanged input's target box.
// case: leaves no tail (Colin, 2026-09-26: "if you cant make the main asset gooey thats fine but no tail")
#[test]
fn the_mounted_thumb_stretches_after_a_press_without_a_second_cap_or_tail() {
    use rune::text::pixel_compare::Image;
    use std::path::Path;
    const NAME: &str = "effort_slider::tests::the_mounted_thumb_stretches_after_a_press_without_a_second_cap_or_tail";
    if let (Ok(dir), Ok(theme), Ok(phase)) = (
        std::env::var("LOCUST_LIQUID_SLIDER_DIR"),
        std::env::var("LOCUST_LIQUID_SLIDER_THEME"),
        std::env::var("LOCUST_LIQUID_SLIDER_PHASE"),
    ) {
        let dir = Path::new(&dir);
        let out = dir.join(format!("{theme}-{phase}.png"));
        let tree = out.with_extension("json");
        let script = dir.join(format!("{theme}-pointer.json"));
        let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
            ..rune::tooling::AppSpec::new("Liquid effort", (460.0, 240.0), State::default, |s, cx| {
                let look = crate::look::controls::Look::new(cx.system_dark());
                let select: PickLevel = Rc::new(|s, level| {
                    s.picks.insert(T.into(), TurnPick { model: "haiku".into(), effort: Some(level), runtime: None, account: None });
                });
                col().w_full().h_full().pt(70.0).px(44.0).fill(look.c("bg-app"))
                    .child(effort_panel(s, &look, &levels(&FIVE), picked(s).as_deref(), "claude", select))
            })
        };
        let app = rune::App::new(spec).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
        let time = match phase.as_str() { "rest" => "0", "down" => "0.192", "held" => "0.24", "release" => "0.352", _ => "1" };
        let mut args = vec!["--snap", out.to_str().unwrap(), "--tree", tree.to_str().unwrap(), "--theme", &theme, "--at", time, "--scale", "1"];
        if phase != "rest" { args.extend(["--script", script.to_str().unwrap(), "--fps", "62.5"]); }
        rune::tooling::headless(app, rune::tooling::Args::parse_from(args.into_iter().map(str::to_owned).collect()));
        return;
    }
    let review = std::env::var_os("LOCUST_KEEP_LIQUID_REVIEW").map(std::path::PathBuf::from);
    let dir = review.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("locust-liquid-thumb-{}-{}", std::process::id(), locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&dir).unwrap();
    for theme in ["dark", "light"] {
        let run = |phase: &str| {
            let result = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", NAME])
                .env("LOCUST_LIQUID_SLIDER_DIR", &dir).env("LOCUST_LIQUID_SLIDER_THEME", theme)
                .env("LOCUST_LIQUID_SLIDER_PHASE", phase).output().unwrap();
            assert!(result.status.success(), "{theme}/{phase}: headless renderer exited {}\nstdout: {}\nstderr: {}",
                result.status, String::from_utf8_lossy(&result.stdout), String::from_utf8_lossy(&result.stderr));
            let img = Image::read_png(&dir.join(format!("{theme}-{phase}.png"))).unwrap();
            let tree: Value = serde_json::from_slice(&std::fs::read(dir.join(format!("{theme}-{phase}.json"))).unwrap()).unwrap();
            (img, tree)
        };
        let (rest, tree) = run("rest");
        let scale = tree["elements"].as_array().unwrap().iter()
            .find(|n| n["key"] == "effort-scale").expect("actual range in the tree");
        let bounds = scale["rect"].as_array().expect("track box");
        let x = bounds[0].as_f64().unwrap();
        let y = bounds[1].as_f64().unwrap();
        let press = x + 97.0;
        std::fs::write(dir.join(format!("{theme}-pointer.json")), serde_json::json!([
            {"t": 0.191, "type": "down", "x": press, "y": y + 10.0},
            {"t": 0.303, "type": "up", "x": press, "y": y + 10.0},
        ]).to_string()).unwrap();
        let white = |img: &Image| {
            let mut points = vec![];
            for i in 0..216 {
                for j in -2..23 {
                    let px = ((y.floor() as i32 + j) as u32 * img.width + x as u32 + i as u32) as usize * 3;
                    if img.rgb[px..px+3].iter().all(|c| *c >= 250) { points.push((i, j)); }
                }
            }
            assert!(points.len() > 250, "the visible white thumb must not be lost");
            [points.iter().map(|p| p.0).min().unwrap(), points.iter().map(|p| p.1).min().unwrap(),
                points.iter().map(|p| p.0).max().unwrap(), points.iter().map(|p| p.1).max().unwrap()]
        };
        let (down, _) = run("down");
        let (held, _) = run("held");
        let (_, release) = run("release");
        let find = |key: &str| release["elements"].as_array().unwrap().iter()
            .find(|n| n["key"] == key).unwrap()["rect"].clone();
        let release_fill = find("effort-fill")[2].as_f64().unwrap();
        let release_x = find("effort-thumb")[0].as_f64().unwrap() - x + 8.0;
        assert!((100.0..107.5).contains(&release_fill), "{theme}: release eases the fill, found {release_fill}");
        assert!((release_x - release_fill).abs() < 1.0, "{theme}: the thumb target and fill ease together");
        let (up, _) = run("up");
        let [a, _, b, _] = white(&rest);
        assert_eq!((a, b), (5, 20), "one thumb at the low stop");
        // EffortSlider.tsx:94 GOO = { blur: 3, contrast: 20 }: the filter's alpha contrast takes
        // the blurred mask's faint skirt to nothing, so beside, above and below the thumb (past
        // its shadows) the panel shows through untouched, exactly as far along the track.
        // Without the filter (blur 0, contrast 1) the whole raster carries a faint lift.
        let px = |img: &Image, i: i32, j: i32| {
            let at = ((y.floor() as i32 + j) as u32 * img.width + (x as i32 + i) as u32) as usize * 3;
            [img.rgb[at], img.rgb[at + 1], img.rgb[at + 2]]
        };
        // Points past the light theme's lift shadow too (it still darkens 10px under the thumb).
        for (i, j) in [(36, -8), (36, 30)] {
            let (near, far) = (px(&rest, i, j), px(&rest, 150, j));
            assert!(near.iter().zip(far).all(|(n, f)| n.abs_diff(f) <= 2),
                "{theme}: the liquid leaves the panel untouched at ({i},{j}): {near:?} vs {far:?}");
        }
        let [a, u, b, d] = white(&down);
        assert!((20..=22).contains(&a) && (40..=43).contains(&b), "{theme}: first liquid frame {a}..{b}");
        assert!((16..=18).contains(&(d - u + 1)), "{theme}: first liquid frame squash {u}..{d}");
        let [a, _, b, _] = white(&held);
        assert!((64..=69).contains(&a) && (85..=90).contains(&b), "{theme}: spring eases toward the pointer, found {a}..{b}");
        let [a, _, b, _] = white(&up);
        assert_eq!((a, b), (100, 115), "release settles to the high stop without a second source");
    }
    if review.is_none() { std::fs::remove_dir_all(&dir).unwrap(); }
}

// Job235 D rank56: EffortSlider.tsx:199–217, shell.css:18358–18376,
// 18396–18398,18446–18459. The actual cursor changes with pointer
// capture, and the single track and thumb follow the held point directly.
#[test]
fn job235_d_effort_track_uses_grabbing_cursor_until_the_real_release() {
    let mut rt=Box::new(draw(&FIVE,"low"));
    let track=rect(&rt,"effort-scale");
    assert_eq!(&track[2..], &[216.0,20.0]);
    let y=track[1]+10.0;
    let x=track[0]+13.0;
    rt.pointer_move(x,y);rt.frame(0.016);
    assert_eq!(rt.cursor(),rune::Cursor::Pointer);
    rt.pointer_down(x,y);rt.frame(0.016);
    assert_eq!(rt.cursor(),rune::Cursor::Grabbing);
    let moved=track[0]+110.0;
    rt.pointer_move(moved,y+30.0);rt.frame(0.016);
    assert_eq!(rt.cursor(),rune::Cursor::Grabbing,"the actual capture holds while outside its track");
    let fill=rect(&rt,"effort-fill");
    let thumb=rt.elements().into_iter().find(|e|e.key.as_deref()==Some("effort-thumb")&&!e.exiting).unwrap();
    assert!((fill[2]-110.0).abs()<0.1,"held fill follows at once");
    assert!((thumb.target[0]+thumb.target[2]/2.0-moved).abs()<0.1,"single thumb target follows at once (liquid follows on its existing motion)");
    assert_eq!(&thumb.target[2..], &[16.0,20.0]);
    assert_eq!(thumb.radius,4.0);
    assert_eq!(keyed(&rt,"effort-thumb"),1);
    rt.pointer_up(moved,y);rt.frame(0.016);
    rt.pointer_move(moved,y);rt.frame(0.016);
    assert_eq!(rt.cursor(),rune::Cursor::Pointer,"release restores the actual pointer cursor");
    assert_eq!(picked(&rt.state).as_deref(),Some("high"));
}
