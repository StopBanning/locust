//! settings-says-what-locust-can-stop.test.tsx: Settings > AI agents says which agents ask first, in the table's own
//! words, drawn headless.
use super::*;
use locust_core::what_locust_can_stop::{StopReach, WHAT_LOCUST_CAN_STOP};
use rune::{Env, Runtime};

fn page() -> Runtime<State> {
    page_appearance(true)
}

fn page_appearance(dark: bool) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::Runtimes);
    let mut rt = Runtime::with_text(s, crate::view, (1450.0, 2400.0), Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    rt.frame(0.0);
    rt
}

fn keys(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key).collect()
}

fn texts(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

// case: is one folded row per AI agent, named, with how much a card can stop
#[test]
fn is_one_folded_row_per_ai_agent_named_with_how_much_a_card_can_stop() {
    let rt = page();
    let keys = keys(&rt);
    let said = texts(&rt);
    for r in WHAT_LOCUST_CAN_STOP {
        assert!(keys.contains(&format!("stops-{}", r.runtime)), "{}", r.runtime);
        assert!(said.iter().any(|t| t == locust_core::carry_on::display_name(r.runtime)), "{}", r.runtime);
        assert!(!keys.contains(&format!("stops-{}-open", r.runtime)), "folded: {}", r.runtime);
    }
    // Shared runtimes.ts:11–20 and what-locust-can-stop.ts:41–45,50–114 at 3f8b2e0b2.
    for (runtime, name, reach) in [
        ("codex", "Codex CLI", "Each action"),
        ("claude", "Claude Code", "Each action"),
        ("opencode", "OpenCode", "Each action"),
        ("copilot", "Copilot CLI", "Each action"),
        ("cursor", "Cursor Agent", "Nothing"),
        ("antigravity", "Antigravity", "Questions only"),
        ("kilo", "Kilo", "Nothing"),
        ("muse", "Muse Code", "Nothing"),
        ("acp", "Your own agent", "Some actions"),
    ] {
        assert_eq!(item(&rt, &format!("stops/{runtime}/name")).text.as_deref(), Some(name));
        assert_eq!(item(&rt, &format!("stops-{runtime}-reach")).text.as_deref(), Some(reach));
        assert_eq!(item(&rt, &format!("stops-{runtime}")).expanded, Some(false));
    }
    let rows = keys.iter().filter(|k| k.starts_with("stops-") && !k.ends_with("-reach") && !k.ends_with("-open")).count();
    assert_eq!(rows, WHAT_LOCUST_CAN_STOP.len());
    // Electron shell.css:2881–2884 uses --lc-green-text (tokens.css:291), not --lc-green.
    let green = Look::new(true).c("green-text");
    let greens = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-reach")) && e.text_color == Some(green)).count();
    assert_eq!(greens, WHAT_LOCUST_CAN_STOP.iter().filter(|r| r.reach == StopReach::EachAction).count());
}

// case: opens to the same sentences the document holds
#[test]
fn opens_to_the_same_sentences_the_document_holds() {
    let mut rt = page();
    for r in WHAT_LOCUST_CAN_STOP {
        let (x, y) = rt.find(&format!("stops-{}", r.runtime)).expect("the row");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    }
    let said = texts(&rt);
    // These rows match the pinned Electron source verbatim. The per-engine assertions below are
    // intentionally retained for native behaviours whose adapters differ.
    for expected in [
        "In Approve each action: every command that does more than read, and every file change, before it runs.",
        "In Approve each action: every command, file change, web page, place outside this folder and tool from your own MCP servers, before it runs.",
        "Nothing: Cursor’s command line has no way to stop and ask Locust.",
        "Whatever its own settings let it do without asking, in the folder it was given.",
    ] {
        assert!(said.iter().any(|t| t == expected), "{expected}");
    }
    for r in WHAT_LOCUST_CAN_STOP {
        for sentence in [Some(r.asks), Some(r.without), r.always].into_iter().flatten() {
            assert!(said.iter().any(|t| t == sentence), "{}: {sentence}", r.runtime);
        }
    }
    assert_eq!(said.iter().filter(|t| *t == "Always").count(), WHAT_LOCUST_CAN_STOP.iter().filter(|r| r.always.is_some()).count());
}


fn item(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str, now: f64) {
    let (x, y) = rt.find(key).expect("row");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(now);
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() <= 0.2, "{actual} != {expected}");
}

// case: Screens.tsx:2721–2727, shell.css:25606–25623,25730–25739,25775–25792,26156–26189 — one outer Settings box, no nested box.
#[test]
fn one_settings_box_keeps_padded_brand_mark_rows_and_dot_reach() {
    for dark in [true, false] {
        let rt = page_appearance(dark);
        let box_ = item(&rt, "what-locust-can-stop");
        let lede = item(&rt, "stop-rules-lede");
        let card = item(&rt, "stop-rules-card");
        let summary = item(&rt, "stops-codex");
        let mark = item(&rt, "stops/codex/mark");
        let name = item(&rt, "stops/codex/name");
        let tag = item(&rt, "stops/codex/reach");
        let dot = item(&rt, "stops/codex/dot");
        let tag_text = item(&rt, "stops-codex-reach");
        let next = item(&rt, "stops-claude");
        let plain_dot = item(&rt, "stops/cursor/dot");
        let plain = item(&rt, "stops-cursor-reach");
        let l = Look::new(dark);

        let panel = rule(".lc-settings__section--line {");
        let vars = rule(".lc-settings__pane {\n  --lc-settings-box:");
        near(box_.radius, css_px(panel, "border-radius: "));
        near(box_.target[2], css_px(panel, "max-width: "));
        assert_eq!(box_.fill, l.c("text-primary").alpha(css_pct(vars, "var(--lc-text-primary) ")));
        assert_eq!(box_.border_width, 0.0, "the CSS inset shadow does not consume layout");
        let pose = rt.presented_pose("what-locust-can-stop").expect("box painter");
        assert!(pose.shadows().iter().any(|shadow| shadow.inset && shadow.spread == 0.5
            && shadow.color == l.c("text-primary").alpha(css_pct(vars, "--lc-settings-box-edge: color-mix(in srgb, var(--lc-text-primary) "))));
        let heading = item(&rt, "stop-rules-heading");
        near(heading.target[1] - box_.target[1], css_px(panel, "padding: "));
        assert_eq!(lede.text_color, Some(l.c("text-secondary")));
        near(card.target[0] - box_.target[0], css_px(vars, "--lc-settings-box-pad: "));
        let first_row = item(&rt, "stop-rules-row-codex");
        let next_row = item(&rt, "stop-rules-row-claude");
        assert_eq!(first_row.border_width, 0.0);
        assert_eq!(next_row.border_width, 1.0);
        assert_eq!(next_row.border, l.c("border-card"));
        near(card.target[1] - (lede.target[1] + lede.target[3]), 14.0);
        assert_eq!(card.fill, rune::Color::TRANSPARENT);
        assert_eq!(card.border_width, 0.0);

        near(mark.target[0] - summary.target[0], 12.0);
        near(mark.target[2], 14.0);
        near(mark.target[3], 14.0);
        let mark_to_name = name.target[0] - (mark.target[0] + 14.0);
        assert!((mark_to_name - (6.0 + 0.42 * 13.5)).abs() < 0.5, "{mark_to_name}");
        near(tag.target[0] - (name.target[0] + name.target[2]), 6.0);
        near(summary.target[0] + summary.target[2] - (tag.target[0] + tag.target[2]), 12.0);
        near(next.target[1] - (summary.target[1] + summary.target[3]), 1.0);

        assert_eq!(tag.fill, rune::Color::TRANSPARENT);
        assert_eq!(tag.border_width, 0.0);
        near(dot.target[2], 6.0);
        near(dot.target[3], 6.0);
        near(tag_text.target[0] - dot.target[0], 12.0);
        assert_eq!(dot.radius, 3.0);
        assert_eq!(dot.fill, l.c("green-text"));
        assert_eq!(tag_text.text_color, Some(l.c("green-text")));
        assert_eq!(plain_dot.fill, l.c("text-muted"));
        assert_eq!(plain.text_color, Some(l.c("text-muted")));
    }
}

// No Electron test for focus, two-column geometry or closing a disclosure. This exercises
// the real pointer handler and measures the summary/description list (shell.css:12515–12547).
#[test]
fn hover_opens_only_the_pressed_row_into_two_columns_and_again_folds_it() {
    let mut rt = page();
    let row = item(&rt, "stops-codex");
    assert!(row.focusable);
    let (x, y) = rt.find("stops-codex").expect("row");
    rt.pointer_move(x, y);
    rt.frame(0.016);
    settle_pointer(&mut rt);
    assert_eq!(item(&rt, "stops-codex").hover, 1.0);

    press(&mut rt, "stops-codex", 1.0 / 60.0);
    assert_eq!(item(&rt, "stops-codex").expanded, Some(true));
    assert_eq!(item(&rt, "stops-claude").expanded, Some(false));
    let body = item(&rt, "stops-codex-open");
    let els = rt.elements();
    let label = els.iter().find(|e| e.text.as_deref() == Some("Asks first")).unwrap();
    let value = els.iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with(
        "In Approve each action: every command that does more than read",
    ))).unwrap();
    let second = els.iter().find(|e| e.text.as_deref() == Some("Without asking")).unwrap();
    near(label.target[0] - body.target[0], 32.0);
    near(value.target[0] - (label.target[0] + label.target[2]), 12.0);
    near(value.target[1], label.target[1]);
    assert!(second.target[1] >= value.target[1] + value.target[3] + 3.8);
    press(&mut rt, "stops-codex", 1.0 / 60.0);
    assert_eq!(item(&rt, "stops-codex").expanded, Some(false));
    assert!(!keys(&rt).contains(&"stops-codex-open".into()));
}

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const COMPONENT: &str = include_str!("../../../desktop/src/renderer/src/components/WhatLocustCanStop.tsx");
const WORDS: &str = include_str!("../../../desktop/src/shared/what-locust-can-stop.ts");

fn rule(opening: &str) -> &str {
    CSS.rsplit_once(opening).unwrap().1.split('}').next().unwrap()
}

fn css_px(src: &str, property: &str) -> f32 {
    src.split_once(property).unwrap().1.split_once("px").unwrap().0.parse().unwrap()
}

fn css_pct(src: &str, before: &str) -> f32 {
    src.split_once(before).unwrap().1.split_once('%').unwrap().0.parse::<f32>().unwrap() / 100.0
}

fn settle_pointer(rt: &mut Runtime<State>) {
    for _ in 0..22 { rt.frame(1.0 / 60.0); }
}

fn row_has_wash(rt: &Runtime<State>, key: &str, tint: Color) -> bool {
    let row = item(rt, key);
    rt.instances.iter().any(|paint| paint.rect == row.rect &&
        paint.fill.into_iter().zip(tint.premul(1.0)).all(|(a,b)| (a - b).abs() < 0.002))
}

// case: WhatLocustCanStop.tsx:21–25, shell.css:12502–12518 — rest is clear and hover does not take keyboard focus.
#[test]
fn stop_summary_has_no_rest_wash_and_paints_only_the_hovered_row_without_taking_focus() {
    assert!(rule(".lc-stops__summary:focus-visible {").contains("background: var(--lc-hover-surface)"));
    for dark in [true, false] {
        let mut rt = page_appearance(dark);
        let tone = Look::new(dark).c("hover-surface");
        assert!(!row_has_wash(&rt, "stops-codex", tone));
        let at = rt.find("stops-codex").unwrap();
        rt.pointer_move(at.0, at.1);
        settle_pointer(&mut rt);
        assert!(row_has_wash(&rt, "stops-codex", tone));
        assert!(!row_has_wash(&rt, "stops-claude", tone));
        assert!(!item(&rt, "stops-codex").focused, "CSS hover must not put focus on a summary");
        rt.pointer_move(0.0, 0.0);
        settle_pointer(&mut rt);
        assert!(!row_has_wash(&rt, "stops-codex", tone));
    }
}

// case: WhatLocustCanStop.tsx:21–37, shell.css:12515–12518 — the keyboard reaches a summary and opens its own facts.
#[test]
fn stop_summary_keyboard_focus_paints_the_wash_and_space_toggles_the_facts() {
    assert!(COMPONENT.contains("<summary className=\"lc-stops__summary\">"));
    let mut rt = page();
    let key = |key| rune::KeyEvent { key, mods: rune::Mods::default() };
    for _ in 0..96 {
        if item(&rt, "stops-codex").focus_visible { break; }
        rt.key(key(rune::Key::Tab));
        rt.frame(1.0 / 60.0);
    }
    settle_pointer(&mut rt);
    assert!(item(&rt, "stops-codex").focus_visible, "the real Settings tab order reaches the summary");
    assert!(row_has_wash(&rt, "stops-codex", Look::new(true).c("hover-surface")));
    rt.key(key(rune::Key::Text(" ".into())));
    rt.frame(1.0 / 60.0);
    assert!(item(&rt, "stops-codex").expanded == Some(true));
    assert!(keys(&rt).contains(&"stops-codex-open".into()));
    assert!(item(&rt, "stops-claude").expanded == Some(false));
    rt.key(key(rune::Key::Text(" ".into())));
    rt.frame(1.0 / 60.0);
    assert!(item(&rt, "stops-codex").expanded == Some(false));
}

// case: shared/what-locust-can-stop.ts:75–76,88–89,101 — facts that the two engines enforce the same way.
#[test]
fn shared_stop_facts_use_the_electron_sentences_after_opening() {
    fn field(runtime: &str, field: &str) -> &'static str {
        WORDS.split_once(&format!("runtime: '{runtime}'")).unwrap().1.split_once(&format!("{field}: '")).unwrap().1
            .split_once("',").map_or_else(|| panic!("missing {runtime} {field}"), |(line, _)| line)
    }
    let mut rt = page();
    for runtime in ["copilot", "antigravity", "muse"] {
        press(&mut rt, &format!("stops-{runtime}"), 1.0 / 60.0);
    }
    let said = texts(&rt);
    for (runtime, property) in [("copilot", "without"), ("antigravity", "asks"), ("muse", "without")] {
        let want = field(runtime, property);
        assert!(said.iter().any(|text| text == want), "{runtime} {property}: {want}");
    }
    let want = field("antigravity", "without");
    assert!(said.iter().any(|text| text == want), "Antigravity: {want}");
}
