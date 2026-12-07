//! Model chip paint and layout through the mounted app. Electron's Composer.tsx and shell.css set the order,
//! 24ch/9ch cap, the 480px container breakpoint, and the Free badge's own paint.
use super::*;
use super::composer_box_layout_tests::{css, value};

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");

fn width_ch(selector: &str, area: &str) -> f32 {
    let rule = area.split_once(&format!("  {selector} {{")).unwrap().1.split('}').next().unwrap();
    value(rule, "max-width").trim_end_matches("ch").parse().unwrap()
}

fn size(rule: &str, property: &str) -> f32 {
    value(rule, property).split_whitespace().next().unwrap().trim_end_matches("px").parse().unwrap()
}


fn window(model: &str, name: &str) -> rune::Runtime<State> {
    let mut s = State::default();
    s.appearance = Some(true);
    s.layout_pref = "compact".into();
    s.demo = true;
    s.browser.initialized = true;
    s.teammates.push(Teammate {
        id: "tm_wren".into(), name: "Wren".into(), role: "Engineer".into(), runtime: Some("opencode".into()),
        model: Some(model.into()), account: None, busy: false, runs_in: "ask".into(), folder: None,
    });
    s.conversations.insert("tm_wren".into(), Conversation::default());
    s.models.insert("tm_wren".into(), vec![engine::Models {
        teammate: Some("Wren".into()), runtime: "opencode".into(), model: None, effort: Some("high".into()),
        models: vec![engine::Model { id: model.into(), name: name.into(), efforts: vec!["high".into()] }],
    }]);
    // The app's own fonts, as the window draws with them. A runtime with rune's default fonts measured
    // its chip in one face while `rune::text::advance` below took whichever fonts another test in the same
    // process had registered last (cargo test runs them in one process on the Mac job).
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = rune::Runtime::with_text(s, crate::view, (1150.0, 900.0), rune::Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt.frame(0.05);
    rt
}

fn element(rt: &rune::Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

// case: splits a trailing Free off the name
#[test]
fn splits_a_trailing_free_off_the_name_and_draws_it_before_effort() {
    for (id, name, model) in [
        ("opencode/muse-spark-1.3-contributor-free", "Muse Spark 1.3 Contributor Free", "Muse Spark 1.3 Contributor"),
        ("opencode/mimo-v2.6-flash-free", "Mimo V2.6 Flash Free", "Mimo V2.6 Flash"),
    ] {
        let rt = window(id, name);
        let model_el = element(&rt, "model-chip-name").expect("the model name");
        let free = element(&rt, "model-chip-free").expect("a Free badge");
        let effort = element(&rt, "model-chip-effort").expect("the separate effort");
        assert_eq!(model_el.text.as_deref(), Some(model));
        assert_eq!(effort.text.as_deref(), Some("· High"));
        assert!(model_el.rect[0] + model_el.rect[2] <= free.rect[0]);
        assert!(free.rect[0] + free.rect[2] <= effort.rect[0]);
        assert!(rt.elements().iter().any(|e| e.parent.is_some() && e.text.as_deref() == Some("Free")));
    }
}

// case: leaves every other name whole
#[test]
fn free_in_a_name_is_not_a_separate_free_badge() {
    for (id, name) in [("anthropic/haiku-4.5", "Haiku 4.5"), ("openrouter/freehand-2", "Freehand 2"), ("vendor/free", "Free")] {
        let rt = window(id, name);
        assert_eq!(element(&rt, "model-chip-name").unwrap().text.as_deref(), Some(name));
        assert!(element(&rt, "model-chip-free").is_none());
    }
}

#[test]
fn a_long_model_gives_way_at_twenty_four_then_nine_zeros_but_the_effort_stays_whole() {
    // No Electron layout test. The two caps and Free's narrow visibility come from shell.css.
    // Measure in the window's own families: another test's window may change the process-wide ones mid-test.
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut rt = window("opencode/example-contributor-free", "Mystic Nova Workshop Special Contributor Release Free");
    let token = TOKENS.lines().find(|line| line.trim().starts_with("--lc-text-control:")).unwrap();
    let style = rune::TextStyle { size: size(token, "--lc-text-control"), weight: 400.0, line_height: 0.0, ..type_::BODY };
    let zero = rune::text::advance("0", style);
    let check = |rt: &rune::Runtime<State>, ch: f32, free: bool| {
        let name = element(rt, "model-chip-name").unwrap();
        let effort = element(rt, "model-chip-effort").unwrap();
        assert!((name.rect[2] - ch * zero).abs() < 1.0, "{ch}ch = {}: {:?}", ch * zero, name.rect);
        assert_eq!(effort.text.as_deref(), Some("· High"));
        assert!(effort.visible[2] + 1.0 >= rune::text::advance("· High", style), "{effort:?}");
        assert_eq!(element(rt, "model-chip-free").is_some(), free);
    };
    let selector = ".lc-composer__under .lc-control__model";
    let wide = SHELL.split_once(&format!("\n{selector} {{")).unwrap().1.split('}').next().unwrap();
    check(&rt, value(wide, "max-width").trim_end_matches("ch").parse().unwrap(), true);
    rt.set_viewport((470.0, 900.0), 1.0);
    rt.frame(0.05);
    rt.frame(1.0);
    let compact_rule = SHELL.split_once("@container (max-width: 480px)").unwrap().1;
    check(&rt, width_ch(selector, compact_rule), false);
}

#[test]
fn the_free_badge_is_an_unfilled_four_point_round_with_a_one_point_border() {
    // No Electron paint test. shell.css uses a 1px --lc-border-control border, a 4px radius and no fill.
    let rt = window("opencode/mimo-v2.6-flash-free", "Mimo V2.6 Flash Free");
    let badge = element(&rt, "model-chip-free").unwrap();
    let rule = css(".lc-control__free");
    let edge = size(rule, "border");
    assert_eq!(badge.radius, size(rule, "border-radius"));
    assert_eq!(badge.rect[3], size(rule, "line-height") + 2.0 * edge);
    assert_eq!(badge.fill.a, 0.0);
    let art = rt.instances.iter().find(|i| i.border[3] > 0.0 && i.rect.iter().zip(badge.rect)
        .all(|(a, b)| (*a - b).abs() < 0.75)).expect("the badge has a drawn border");
    assert_eq!(art.params[0], edge);
    assert_eq!(art.fill[3], 0.0);
}
