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
    let mut rt = Runtime::new(s, crate::view, (1200.0, 9000.0), Env::new(dark, 1.0));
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

// No Electron test for these dimensions. Measure the inner rows from shell.css:25730–25739,
// 25775–25792 and 26142–26175. Keep the approved unboxed Runtimes pane around them.
#[test]
fn the_pane_is_unboxed_and_keeps_padded_brand_mark_rows_and_dot_reach() {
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

        assert_eq!(box_.radius, 0.0, "the approved pane has no rounded card");
        assert_eq!(box_.fill, rune::Color::TRANSPARENT, "the approved pane has no fill");
        assert_eq!(box_.border_width, 0.0, "no outer frame");
        assert!(box_.target[2] <= 680.0);
        assert_eq!(lede.text_color, Some(l.c("text-secondary")));
        near(card.target[0] - box_.target[0], 0.0);
        let first_row = item(&rt, "stop-rules-row-codex");
        let next_row = item(&rt, "stop-rules-row-claude");
        assert_eq!(first_row.border_width, 0.0);
        assert_eq!(next_row.border_width, 1.0);
        assert_eq!(next_row.border, l.c("border-hairline"));
        near(card.target[1] - (lede.target[1] + lede.target[3]), 10.0);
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
    assert_eq!(item(&rt, "stops-codex").hover, 1.0);

    press(&mut rt, "stops-codex", 0.032);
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
    press(&mut rt, "stops-codex", 0.048);
    assert_eq!(item(&rt, "stops-codex").expanded, Some(false));
    assert!(!keys(&rt).contains(&"stops-codex-open".into()));
}
