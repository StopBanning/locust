//! the-plan-marks-the-step-underway.test.tsx (5 cases): while a turn is underway the plan's running step carries an orb
//! of its own in place of the pulsing pip; with no turn running the pip stays; a done step is never marked; and the
//! plan is told only whether a turn is underway, never which orb the live line draws.

use super::*;

const STEPS: [(&str, &str); 3] = [("Read the ledger", "done"), ("Fix the parser", "running"), ("Write it up", "pending")];

fn plan() -> ledger::Item {
    let steps = STEPS.iter().map(|(text, state)| ledger::PlanStep { text: (*text).into(), state: (*state).into() }).collect();
    ledger::Item::Plan { id: "plan".into(), steps, finished: false, stopped: false, proposed: false }
}

/// A conversation whose turn is still running (`running`), with the live line up or not (`live`, in the register
/// named): the thread drawn in a window, the plan card among its items.
fn state(running: bool, live: Option<&str>) -> State {
    let mut s = State::default();
    let mut line = locust_core::thread_view::live_line(&[], true, "2026-09-04T21:47:00.000Z", false);
    if let (Some(register), Some(l)) = (live, line.as_mut()) {
        l.register = register.into();
        l.label = if register == "tool" { "shell".into() } else { "Thinking".into() };
        l.orb = if register == "tool" { "working" } else { "thinking" };
    }
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_codec".into(), name: "Codec".into(), role: "Engineer".into(), runtime: None, model: None, account: None, busy: false, runs_in: "local".into(), folder: None },
        conversation: Conversation { conversation_id: Some("m_1".into()), turns: Vec::new() },
        items: Vec::new(), dir: std::path::PathBuf::new(), worker: None,
        snapshot: ledger::Snapshot {
            running,
            live: if live.is_some() { line } else { None },
            turn_metas: vec![ledger::Metadata { mission_id: "m_1".into(), ..Default::default() }],
            ..Default::default()
        },
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    s
}

/// Every element of the thread, in draw order, with the plan card in it.
fn drawn(mut s: State) -> Vec<rune::ElementInfo> {
    // A turn that did something, so its plan is a list of work with states (not the answer of one that only planned).
    let call = ledger::Item::Tool { name: "shell".into(), status: ledger::Status::Done, summary: "cat ledger.rs".into(), detail: Box::default() };
    s.ledger.as_mut().unwrap().items = vec![ledger::Item::User("fix it".into()), plan(), call];
    let mut rt = rune::Runtime::new(s, |s, _| super::super::messages::message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s), (800.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt.elements()
}

fn underway() -> Vec<rune::ElementInfo> {
    drawn(state(true, Some("thinking")))
}

fn at(els: &[rune::ElementInfo], part: &str) -> Option<usize> {
    els.iter().position(|e| e.key.as_deref().is_some_and(|k| k.contains(part)))
}

fn keys(els: &[rune::ElementInfo]) -> Vec<String> {
    els.iter().filter_map(|e| e.key.clone()).filter(|k| k.contains("plan")).collect()
}

// case: draws the orb on the running step when a turn is still going
#[test]
fn draws_the_orb_on_the_running_step_when_a_turn_is_still_going() {
    let els = underway();
    assert!(at(&els, &format!("plan/plan-orb/{PLAN_ORB}")).is_some(), "{:?}", keys(&els));
    // The plan is drawn as the card (a list of work), not as an answer.
    assert!(els.iter().any(|e| e.text.as_deref() == Some("PLAN")));
}

// case: replaces the pulsing pip rather than joining it
#[test]
fn replaces_the_pulsing_pip_rather_than_joining_it() {
    let els = underway();
    assert!(at(&els, "plan-orb").is_some());
    assert!(at(&els, "is-pulsing").is_none(), "{:?}", keys(&els));
}

// case: keeps the pip when no turn is running
#[test]
fn keeps_the_pip_when_no_turn_is_running() {
    // The run has not ended (an approval or the turn's opening holds the live line back), but nothing is underway.
    let els = drawn(state(true, None));
    assert!(at(&els, "plan-orb").is_none(), "{:?}", keys(&els));
    assert!(at(&els, "plan-dot/1/is-pulsing").is_some(), "{:?}", keys(&els));
    // And once the run has ended, neither: nothing says a step is running after the fact.
    let ended = drawn(state(false, None));
    assert!(at(&ended, "plan-orb").is_none() && at(&ended, "is-pulsing").is_none(), "{:?}", keys(&ended));
}

// case: never marks a done step as underway
#[test]
fn never_marks_a_done_step_as_underway() {
    let els = underway();
    let orb = at(&els, "plan-orb").expect("the orb");
    let first = els.iter().position(|e| e.text.as_deref() == Some("Read the ledger")).unwrap();
    let second = els.iter().position(|e| e.text.as_deref() == Some("Fix the parser")).unwrap();
    assert!(orb > first && orb < second, "the orb sits on the second (running) row: {orb} vs {first}, {second}");
    assert_eq!(els.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.ends_with(&format!("plan-orb/{PLAN_ORB}")))).count(), 1);
}

// case: is not told which orb to draw
#[test]
fn is_not_told_which_orb_to_draw() {
    // The same plan whatever the live line is doing: thinking or running a tool, the step's orb is the plan's own.
    let plan_part = |els: Vec<rune::ElementInfo>| -> Vec<(Option<String>, Option<String>)> {
        let from = els.iter().position(|e| e.text.as_deref() == Some("PLAN")).unwrap();
        let to = els.iter().position(|e| e.text.as_deref() == Some("Write it up")).unwrap();
        els[from..=to].iter().map(|e| (e.key.clone(), e.text.clone())).collect()
    };
    let thinking = plan_part(drawn(state(true, Some("thinking"))));
    let tool = plan_part(drawn(state(true, Some("tool"))));
    assert!(thinking.iter().any(|(k, _)| k.as_deref().is_some_and(|k| k.ends_with(&format!("plan-orb/{PLAN_ORB}")))));
    assert_eq!(thinking, tool);
    assert!(!thinking.iter().any(|(k, _)| k.as_deref().is_some_and(|k| k.contains("thinking") || k.contains("working"))));
}

/// `.lc-plancard__head` is `justify-content: space-between` (ThreadItems.tsx PlanCard: the orb, "PLAN", the counts).
/// Electron has no test of the head's layout; this measures what its rule decides.
const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn head_rule() -> &'static str {
    let at = SHELL_CSS.rfind("\n.lc-plancard__head {").expect("shell.css has .lc-plancard__head");
    let rest = &SHELL_CSS[at..];
    &rest[..rest.find('}').unwrap()]
}

fn rect_of<'a>(els: &'a [rune::ElementInfo], part: &str) -> [f32; 4] {
    els[at(els, part).unwrap_or_else(|| panic!("no {part}"))].rect
}

#[test]
fn plan_stands_at_the_heads_left_edge_and_the_orb_comes_and_goes_after_it() {
    assert!(head_rule().contains("justify-content: space-between;"), "{}", head_rule());
    let working = underway();
    let idle = drawn(state(false, None));
    let orb = rect_of(&working, "plan-head-orb");
    let word = rect_of(&working, "plan-head-word");
    let idle_word = rect_of(&idle, "plan-head-word");
    assert!(at(&idle, "plan-head-orb").is_none());
    assert!((orb[0] - word[0] - word[2] - 8.0).abs() < 0.6, "the orb follows PLAN: {word:?} {orb:?}");
    assert!((word[0] - idle_word[0]).abs() < 0.6, "PLAN stays put when the orb goes");
    let tall = |els: &[rune::ElementInfo]| rect_of(els, "plan-head")[3];
    assert!((tall(&working) - tall(&idle)).abs() < 0.1, "the orb never makes the head taller");
    for els in [&working, &idle] {
        let head = rect_of(els, "plan-head");
        let counts = rect_of(els, "plan-head-counts");
        assert!((rect_of(els, "plan-head-word")[0] - head[0] - 12.0).abs() < 0.6, "PLAN at the head's padding, no hole before it");
        assert!((head[0] + head[2] - 12.0 - counts[0] - counts[2]).abs() < 0.6, "the count stays at the right");
    }
}

/// Electron ThreadItems.tsx:791–833,869–905; shell.css:29,9859–9902,
/// 9914–9927,10012–10020,21718–21723 (3f8b2e0b2).
#[test]
fn the_plan_keeps_its_border_head_and_each_steps_own_marker_box() {
    let css = |selector: &str| {
        SHELL_CSS.rsplit_once(&format!("\n{selector} {{")).unwrap().1.split('}').next().unwrap()
    };
    let decl = |block: &'static str, property: &str| {
        block.lines().map(str::trim).find_map(|line| line.strip_prefix(property))
            .and_then(|value| value.strip_prefix(':')).unwrap().trim().trim_end_matches(';')
    };
    let token = |name: &str| -> f32 {
        const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
        TOKENS.split_once(&format!("--lc-{name}:")).unwrap().1.split(';').next().unwrap()
            .trim().trim_end_matches("px").parse().unwrap()
    };
    let px = |value: &str| -> f32 { value.trim_end_matches("px").parse().unwrap() };
    let near = |a: f32, b: f32, meaning: &str| assert!((a - b).abs() < 0.08, "{meaning}: {a} vs {b}");
    let head_css = css(".lc-plancard__head");
    assert_eq!(decl(head_css, "padding"), "var(--lc-space-4) var(--lc-space-5)");
    let border = px(decl(css(".lc-plancard"), "border").split_whitespace().next().unwrap());
    let head_edge = px(decl(head_css, "border-bottom").split_whitespace().next().unwrap());
    let leading = token("leading-prose");
    let head_height = token("text-mono-caption") * leading + 2.0 * token("space-4") + head_edge;
    let els = underway();
    let head_index = |els: &[rune::ElementInfo]| {
        at(els, "plan-head").expect("the plan's head")
    };
    let head = &els[head_index(&els)];
    let [cx, cy, _, _] = els[head.parent.expect("the head belongs to the card")].rect;
    let [hx, hy, _, hh] = head.rect;
    near(hx - cx, border, "head inside card edge (x)");
    near(hy - cy, border, "head inside card edge (y)");
    near(hh, head_height, "orb does not expand the head");
    let orb = rect_of(&els, "plan-head-orb");
    near(orb[3], px(decl(css(".lc-plancard__orb"), "height")), "whole orb");
    near(orb[1] + orb[3] / 2.0, hy + (hh - head_edge) / 2.0, "orb centered above divider");
    let idle = drawn(state(false, None));
    near(idle[head_index(&idle)].rect[3], head_height, "same head height without orb");
    let list = css(".lc-plancard .lc-plan");
    assert_eq!(decl(list, "padding-top"), "var(--lc-space-5)");
    let marker_index = |i| at(&els, &format!("plan/plan-marker/{i}")).expect("the step's marker");
    let row_of = |i| els[els[marker_index(i)].parent.expect("the marker belongs to the step")].rect;
    let first = row_of(0);
    let first_words_x = els.iter().find(|e| e.text.as_deref() == Some(STEPS[0].0)).unwrap().rect[0];
    near(first[1] - (hy + hh), token("space-5"), "list inset below divider");
    for (index, (word, state)) in STEPS.into_iter().enumerate() {
        let row = row_of(index);
        let marker = els[marker_index(index)].rect;
        let words = els.iter().find(|e| e.text.as_deref() == Some(word)).unwrap().rect;
        let marker_css = css(if state == "running" {
            ".lc-plan__step.is-running .lc-plan__marker"
        } else {
            ".lc-plan__marker"
        });
        near(marker[2], px(decl(marker_css, "width")), "each marker has its own width");
        near(marker[3], px(decl(marker_css, "height")), "marker height");
        near(marker[1] - row[1], px(decl(marker_css, "margin-top")), "marker top offset");
        near(words[0] - (marker[0] + marker[2]), token("space-4"), "word gap");
        // The running square is four points wider than the other markers;
        // flex gap stays the same, so its words begin four points later.
        near(words[0], first_words_x + marker[2] - px(decl(css(".lc-plan__marker"), "width")),
            "the running row reserves the larger marker before the words");
        near(words[3], token("text-description") * leading, "inherited line-height");
    }
}

/// ThreadItems.tsx:869–905 and shell.css:9891–9922: the rows are a flex
/// column, not spaced by the marker diameter. Measure the second and third
/// from the first in the mounted conversation regardless of the scroll offset.
#[test]
fn the_second_and_third_plan_words_keep_the_card_row_pitch() {
    const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let token = |name| TOKENS.split_once(&format!("--lc-{name}:")).unwrap().1
        .split(';').next().unwrap().trim().trim_end_matches("px").parse::<f32>().unwrap();
    let pitch = token("text-description") * token("leading-prose") + token("space-4");
    for els in [underway(), drawn(state(false, None))] {
        let y = |name| els.iter().find(|e| e.text.as_deref() == Some(name)).unwrap().rect[1];
        let top = y(STEPS[0].0);
        for (index, (word, _)) in STEPS.iter().enumerate().skip(1) {
            assert!((y(word) - top - pitch * index as f32).abs() < 0.08,
                "{word}: y {}, first {top}, CSS row pitch {pitch}", y(word));
        }
    }
}

/// ThreadItems.tsx:1143–1171,1198 and shell.css:10043–10047,
/// 10123–10129,21743–21748: the orb and live word share a register.
/// Its CSS gutter and the orb's own margin both apply; the outer row's
/// wider gutter applies from the face to the register, not inside it.
#[test]
fn the_live_word_takes_the_register_gap_not_the_thread_gap_after_its_orb() {
    const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
    let value = |selector: &str, property: &str| SHELL_CSS
        .split_once(selector).unwrap().1.split('}').next().unwrap()
        .split_once(property).unwrap().1.split(';').next().unwrap().trim();
    let token = |name: &str| -> f32 {
        TOKENS.split_once(&format!("{name}:")).unwrap().1.split(';').next().unwrap()
            .trim().trim_end_matches("px").parse().unwrap()
    };
    let gap = value("\n.lc-livestep__register {", "gap:");
    let gap = token(gap.strip_prefix("var(").unwrap().strip_suffix(')').unwrap());
    let margin: f32 = value("\n.lc-livestep__register .lc-livestep__orb {", "margin-right:")
        .trim_end_matches("px").parse().unwrap();
    let mut state = State::default();
    crate::scenes::thread_plan_scene(&mut state);
    let mut rt = rune::Runtime::new(state, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let els = rt.elements();
    let orb = rect_of(&els, "live-step-orb");
    let word = rect_of(&els, "live-step-label");
    let seen = word[0] - orb[0] - orb[2];
    assert!((seen - (gap + margin)).abs() < 0.08, "live register gap {seen}, Electron {}", gap + margin);
}
