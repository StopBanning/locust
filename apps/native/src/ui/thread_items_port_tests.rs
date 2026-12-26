//! The thread's own items against Electron at main 3f8b2e0b2: ThreadItems.tsx (`PlanSteps`, `DiagnosticLine`) and
//! shell.css `.lc-plan*` (:9914-9966 at 3f8b2e0b2), `.lc-plan__marker` (:10012-10039, :21718-21723) and
//! `.lc-diagnostic` (:10609-10617). These rules are the same text in this tree's shell.css (which sits at other line
//! numbers), so the tests read it. Electron's own cases for the plan answer are credited in messages.rs; these measure
//! what its stylesheet decides, through the thread as the window draws it.
use super::*;
use rune::{Color, ElementInfo, Env, Runtime};
use std::path::PathBuf;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

/// A declaration as the cascade gives it: the last top-level rule, alone or in a list of selectors, that names
/// `selector` and sets `prop` (comments taken out, rules inside `@media` left aside).
fn css(selector: &str, prop: &str) -> String {
    let mut sheet = SHELL.to_owned();
    while let Some(open) = sheet.find("/*") {
        let close = sheet[open..].find("*/").map_or(sheet.len(), |c| open + c + 2);
        sheet.replace_range(open..close, "");
    }
    let mut found = None;
    let mut at = 0;
    while let Some(open) = sheet[at..].find('{').map(|o| at + o) {
        let head = sheet[at..open].trim();
        if head.starts_with('@') {
            let mut depth = 0;
            let mut end = open;
            for (k, c) in sheet[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = open + k;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            at = end + 1;
            continue;
        }
        let close = open + sheet[open..].find('}').unwrap();
        if head.split(',').any(|s| s.trim() == selector) {
            if let Some(value) = sheet[open + 1..close].split(';').map(str::trim).find_map(|d| d.strip_prefix(&format!("{prop}:"))) {
                found = Some(value.trim().to_owned());
            }
        }
        at = close + 1;
    }
    found.unwrap_or_else(|| panic!("no {prop} in {selector}"))
}

fn var(value: &str) -> Option<&str> {
    value.strip_prefix("var(--lc-")?.strip_suffix(')')
}

fn length(value: &str) -> f32 {
    if let Some(name) = var(value) {
        return length(&crate::look::tokens(true).raw(name));
    }
    if value == "0" { 0.0 } else { value.strip_suffix("px").unwrap_or_else(|| panic!("{value}")).parse().unwrap() }
}

fn colour(value: &str) -> Color {
    if let Some(name) = var(value) {
        return crate::look::tokens(true).color(name);
    }
    crate::look::parse_color(value).unwrap_or_else(|| panic!("{value} is not a colour"))
}

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.6, "{what}: {a} against Electron's {b}");
}

/// The app's fonts, glyphs rasterised as `smoothing` has it (`On` is macOS's default, `Off` the default elsewhere).
fn fonts(smoothing: rune::FontSmoothing) -> rune::text::TextSystem {
    // TextSystem::new notes its families for rune::text::measure process-wide; scoped, so a test measuring on another
    // thread of the same process keeps its own (scripts/linux-tests.sh runs a whole test binary in one process).
    let _scope = rune::text::with_families("Figtree", "Geist Mono");
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    fonts
}

const SMOOTHINGS: [rune::FontSmoothing; 2] = [rune::FontSmoothing::On, rune::FontSmoothing::Off];

/// A conversation whose record is `items`, drawn by the thread's own column.
fn thread(items: Vec<ledger::Item>, smoothing: rune::FontSmoothing) -> Runtime<State> {
    let mut s = State::default();
    let header = Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(), model: None, runtime: Some("claude".into()), folder: None, runs_in: "ask".into(), account: None, busy: false };
    s.teammates.push(header.clone());
    s.conversations.insert("tm".into(), Default::default());
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header,
        conversation: Conversation { conversation_id: Some("m".into()), turns: Vec::new() },
        items,
        dir: PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot { turn_metas: vec![ledger::Metadata { mission_id: "m".into(), ..Default::default() }], ..Default::default() },
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    let mut rt = Runtime::with_text(
        s,
        |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s),
        (900.0, 1200.0),
        Env::new(true, 1.0),
        fonts(smoothing),
    );
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    rt
}

fn keyed(rt: &Runtime<State>, ending: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.ends_with(ending))).unwrap_or_else(|| panic!("no {ending}"))
}

fn said(rt: &Runtime<State>, words: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words:?}"))
}

/// The size a drawn text is at, as the window's accessibility tree gives it.
fn size_of(rt: &Runtime<State>, e: &ElementInfo) -> f32 {
    let tree: Vec<serde_json::Value> = serde_json::from_str(&rt.a11y_json()).unwrap();
    let node = tree.iter().find(|n| n["p"] == e.path).unwrap_or_else(|| panic!("{:?} is not in the tree", e.text));
    node["s"].as_f64().unwrap() as f32
}

/// The glyphs painted over `r`, left to right: each mask's place from `r`'s left edge, its width and height.
fn glyphs_over(instances: &[rune::render::Instance], r: [f32; 4]) -> Vec<[f32; 3]> {
    let mut glyphs: Vec<[f32; 3]> = instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .filter(|i| i.rect[0] < r[0] + r[2] && i.rect[0] + i.rect[2] > r[0] && i.rect[1] < r[1] + r[3] && i.rect[1] + i.rect[3] > r[1])
        .map(|i| [i.rect[0] - r[0], i.rect[2], i.rect[3]])
        .collect();
    glyphs.sort_by(|a, b| a[0].total_cmp(&b[0]));
    glyphs
}

/// Electron's `words` painted in `style` and `ink` from `at` across the window, rasterised as `smoothing` has it: masks
/// depend on the ink (the Mac's dilation) and on where a pen falls in the pixel, so words painted alike match the drawn
/// words only where the style does, on every platform.
fn painted_as(words: &str, style: rune::TextStyle, ink: Color, at: f32, smoothing: rune::FontSmoothing) -> Vec<[f32; 3]> {
    let mut probe = Runtime::with_text(
        (words.to_owned(), style, ink, at),
        |(words, style, ink, at): &(String, rune::TextStyle, Color, f32), _| {
            row().pl(*at).child(text(words.clone()).key("probe").font(*style).color(*ink).no_wrap())
        },
        (900.0, 100.0),
        Env::new(true, 1.0),
        fonts(smoothing),
    );
    probe.frame(0.0);
    let r = probe.elements().into_iter().find(|e| e.key.as_deref() == Some("probe")).expect("the probe").rect;
    glyphs_over(&probe.instances, r)
}

/// Where the first glyph painted over `r` ends below: for a digit or a capital, the line's baseline to the pixel.
fn first_foot(instances: &[rune::render::Instance], r: [f32; 4]) -> f32 {
    instances
        .iter()
        .filter(|i| i.params[1] == rune::render::KIND_GLYPH)
        .filter(|i| i.rect[0] < r[0] + r[2] && i.rect[0] + i.rect[2] > r[0] && i.rect[1] < r[1] + r[3] && i.rect[1] + i.rect[3] > r[1])
        .min_by(|a, b| a.rect[0].total_cmp(&b.rect[0]))
        .map(|i| i.rect[1] + i.rect[3])
        .expect("a glyph")
}

fn same_glyphs(a: &[[f32; 3]], b: &[[f32; 3]]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01))
}

fn plan(steps: &[(&str, &str)]) -> ledger::Item {
    ledger::Item::Plan {
        id: "p1".into(),
        steps: steps.iter().map(|(text, state)| ledger::PlanStep { text: (*text).into(), state: (*state).into() }).collect(),
        finished: false,
        stopped: false,
        proposed: false,
    }
}

/// A Plan-mode turn: the question, then only its plan (nothing touched), so the plan is the answer.
fn answer(steps: &[&str]) -> Vec<ledger::Item> {
    vec![ledger::Item::User("Plan the cleanup.".into()), plan(&steps.iter().map(|s| (*s, "pending")).collect::<Vec<_>>())]
}

// `.lc-plan.is-answer` (shell.css:9938-9942 at 3f8b2e0b2): no padding, the steps `--lc-space-3` apart and the list
// `--lc-space-3` under what comes before it; `.lc-plan.is-answer .lc-plan__step` (:9944-9951): the ordinal
// `--lc-space-3` before the words; `.lc-plan__ordinal` (:9953-9960) `flex: 0 0 18px`, right-aligned; past nine steps
// `flex-basis: 24px` (:9964-9966).
#[test]
fn a_plan_answer_numbers_its_steps_in_an_18_gutter_6_apart_and_6_under_the_question() {
    assert_eq!(css(".lc-plan.is-answer", "padding"), "0");
    let gap = length(&css(".lc-plan.is-answer", "gap"));
    let above = length(css(".lc-plan.is-answer", "margin").split_whitespace().next().unwrap());
    let between = length(&css(".lc-plan.is-answer .lc-plan__step", "gap"));
    assert_eq!(css(".lc-plan__ordinal", "text-align"), "right");
    let gutter = length(css(".lc-plan__ordinal", "flex").split_whitespace().nth(2).unwrap());
    let wide = length(&css(".lc-plan.is-answer.is-wide .lc-plan__ordinal", "flex-basis"));
    let rt = thread(answer(&["Read the config", "Write the cleanup", "Run the tests"]), rune::FontSmoothing::default());
    let list = keyed(&rt, "/plan-answer");
    let block = rt.elements()[list.parent.expect("the list's own box")].rect;
    near(list.rect[1] - block[1], above, "the list a --lc-space-3 under what comes before it");
    for k in 0..3 {
        let ordinal = keyed(&rt, &format!("/plan-ordinal/{k}"));
        let step = keyed(&rt, &format!("/plan-answer-step/{k}"));
        assert_eq!(ordinal.rect[2], gutter, "the ordinal's 18 gutter");
        near(step.rect[0] - (ordinal.rect[0] + ordinal.rect[2]), between, "the words a --lc-space-3 after the gutter");
        // Right-aligned: the number's glyphs end at the gutter's right edge, not its left.
        let glyphs = glyphs_over(&rt.instances, ordinal.rect);
        let right = glyphs.iter().map(|g| g[0] + g[1]).fold(f32::MIN, f32::max);
        assert!(right > gutter - 3.0 && right <= gutter + 1.5, "the number at the gutter's right: ends {right} of {gutter}");
        if k > 0 {
            let before = keyed(&rt, &format!("/plan-answer-step/{}", k - 1));
            near(step.rect[1] - (before.rect[1] + before.rect[3]), gap, "the steps --lc-space-3 apart");
        }
    }
    let ten = thread(answer(&["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"]), rune::FontSmoothing::default());
    assert_eq!(keyed(&ten, "/plan-ordinal/9").rect[2], wide, "past nine, the 24 gutter");
    assert_eq!(keyed(&ten, "/plan-ordinal/0").rect[2], wide, "every ordinal in the wider gutter, so the words line up");
}

// `.lc-plan__step` (shell.css:9914-9922 at 3f8b2e0b2): `font-family: var(--lc-font-mono)`, `letter-spacing: -0.01em`;
// `.lc-plan.is-answer .lc-plan__step` (:9944-9951) at `--lc-text-body` in `--lc-text-primary`, `align-items: baseline`;
// `.lc-plan__ordinal` (:9953-9960) at `--lc-text-mono-caption`, muted, in the step's mono face and tracking.
#[test]
fn a_plan_answers_steps_are_mono_at_the_bodys_size_in_primary_and_its_numbers_the_mono_caption_muted() {
    assert_eq!(css(".lc-plan__step", "font-family"), "var(--lc-font-mono)");
    let tracking: f32 = css(".lc-plan__step", "letter-spacing").strip_suffix("em").unwrap().parse().unwrap();
    let size = length(&css(".lc-plan.is-answer .lc-plan__step", "font-size"));
    let ink = colour(&css(".lc-plan.is-answer .lc-plan__step", "color"));
    let small = length(&css(".lc-plan__ordinal", "font-size"));
    let muted = colour(&css(".lc-plan__ordinal", "color"));
    let words = "Write the cleanup script";
    let mono = rune::TextStyle { size, tracking: tracking * size, ..type_::REPLY_LIST.mono() };
    for smoothing in SMOOTHINGS {
        let rt = thread(answer(&[words]), smoothing);
        let step = said(&rt, words);
        assert_eq!(step.text_color, Some(ink), "the step in primary");
        assert_eq!(size_of(&rt, &step), size, "the step at the body's 13.5");
        let drawn = glyphs_over(&rt.instances, step.rect);
        // Electron's words painted alike: in mono and tracked they match; in the UI face, or untracked, they do not.
        assert!(same_glyphs(&drawn, &painted_as(words, mono, ink, step.rect[0], smoothing)), "the step in mono, tracked -0.01em ({smoothing:?})");
        assert!(!same_glyphs(&drawn, &painted_as(words, rune::TextStyle { family: rune::Family::Sans, ..mono }, ink, step.rect[0], smoothing)), "the probe tells the faces apart");
        assert!(!same_glyphs(&drawn, &painted_as(words, rune::TextStyle { tracking: 0.0, ..mono }, ink, step.rect[0], smoothing)), "the probe tells the tracking apart");
        let ordinal = keyed(&rt, "/plan-ordinal/0");
        assert_eq!(ordinal.text.as_deref(), Some("1"));
        assert_eq!(ordinal.text_color, Some(muted), "the number muted");
        assert_eq!(size_of(&rt, &ordinal), small, "the number at the mono caption");
        // On the step's first line, on its baseline (`align-items: baseline`): rune aligns no baselines, so the number
        // shares the step's line height and sits at its top; the digit's foot and the step's capital's foot then fall
        // in the same pixel row.
        near(ordinal.rect[1], step.rect[1], "the number on the step's first line");
        let (digit, capital) = (first_foot(&rt.instances, ordinal.rect), first_foot(&rt.instances, step.rect));
        assert!((digit - capital).abs() <= 1.0, "the number on the step's baseline: foot {digit} against {capital} ({smoothing:?})");
    }
}

// `.lc-plan__step.is-running .lc-plan__marker` (shell.css:21718-21723, after :10036's lime ring): the running step's
// marker is the orb's 20 box with its ring made transparent, whether the orb is in it or not; its dot keeps the
// running step's `--lc-lime-text` (:10036-10039 at 3f8b2e0b2). Done and pending steps keep the 16 ring (:10012-10022).
#[test]
fn a_running_step_without_its_orb_has_its_twenty_point_square_and_no_ring() {
    let big = length(&css(".lc-plan__step.is-running .lc-plan__marker", "width"));
    assert_eq!(length(&css(".lc-plan__step.is-running .lc-plan__marker", "height")), big);
    assert_eq!(css(".lc-plan__step.is-running .lc-plan__marker", "border-color"), "transparent");
    let ring = length(&css(".lc-plan__marker", "width"));
    let lime = colour(&css(".lc-plan__step.is-running .lc-plan__marker", "color"));
    // A turn with work in it (a step after the plan), so the plan is a record and draws its card; no live line, so no orb.
    let items = vec![
        ledger::Item::User("Clean up.".into()),
        plan(&[("Read the config", "done"), ("Write the cleanup", "running"), ("Run the tests", "pending")]),
        ledger::Item::Tool { name: "read".into(), status: ledger::Status::Done, summary: "read".into(), detail: Box::new(ledger::ToolDetail { id: "t1".into(), arguments: "read".into(), finished: true, ..Default::default() }) },
    ];
    let rt = thread(items, rune::FontSmoothing::default());
    let marker = |k: usize| keyed(&rt, &format!("/plan-marker/{k}"));
    let within = |outer: [f32; 4], e: &ElementInfo| e.rect[0] >= outer[0] - 0.01 && e.rect[1] >= outer[1] - 0.01 && e.rect[0] + e.rect[2] <= outer[0] + outer[2] + 0.01 && e.rect[1] + e.rect[3] <= outer[1] + outer[3] + 0.01;
    let rings_in = |outer: [f32; 4]| rt.elements().into_iter().filter(|e| within(outer, e) && (e.rect[2] - ring).abs() < 0.01 && e.border_width > 0.0 && e.border.a > 0.0).count();
    let running = marker(1);
    assert_eq!((running.rect[2], running.rect[3]), (big, big), "the running step reserves its own square");
    assert_eq!([marker(0).rect[2], marker(0).rect[3]], [ring, ring]);
    assert_eq!([marker(2).rect[2], marker(2).rect[3]], [ring, ring]);
    assert_eq!(rings_in(running.rect), 0, "no ring around the running step's dot");
    let dot = rt.elements().into_iter().find(|e| within(running.rect, e) && e.rect[2] < 8.0 && e.fill.a > 0.0).expect("the running step's dot");
    assert_eq!(dot.fill, lime, "the dot in the running step's lime");
    assert!((dot.rect[0] + dot.rect[2] / 2.0 - running.rect[0] - big / 2.0).abs() < 0.01);
    assert!((dot.rect[1] + dot.rect[3] / 2.0 - running.rect[1] - big / 2.0).abs() < 0.01);
    assert_eq!(rings_in(marker(0).rect), 1, "a done step keeps its ring");
    assert_eq!(rings_in(marker(2).rect), 1, "a pending step keeps its ring");
}

// `DiagnosticLine` (ThreadItems.tsx:1443-1462): `lc-diagnostic lc-tone-{red|amber|muted}`, the 12 shield then the
// message. `.lc-diagnostic` (shell.css:10609-10617): `gap` and `padding-left` `--lc-space-4`, `font-size:
// --lc-text-description`, `border-left: 2px solid var(--lc-border-card)` at every level; the tone colours the words and
// the shield (`.lc-tone-red.lc-tone-red` :19023, `.lc-tone-amber.lc-tone-amber` :19019, `.lc-tone-muted.lc-tone-muted`
// :19031).
#[test]
fn a_notice_is_13_point_words_in_its_tone_beside_the_card_rule_at_every_level() {
    let gap = length(&css(".lc-diagnostic", "gap"));
    let inset = length(&css(".lc-diagnostic", "padding-left"));
    let size = length(&css(".lc-diagnostic", "font-size"));
    let rule = css(".lc-diagnostic", "border-left");
    let (rule_width, rule_ink) = rule.split_once(" solid ").unwrap();
    let (rule_width, rule_ink) = (length(rule_width), colour(rule_ink));
    for (level, tone, words) in [
        ("error", ".lc-tone-red.lc-tone-red", "The provider refused the request."),
        ("warning", ".lc-tone-amber.lc-tone-amber", "Skill descriptions were shortened to fit."),
        ("info", ".lc-tone-muted.lc-tone-muted", "Claude Code summarized the conversation so far."),
    ] {
        let rt = thread(vec![ledger::Item::User("Go.".into()), ledger::Item::Note { level: level.into(), text: words.into() }], rune::FontSmoothing::default());
        let line = said(&rt, words);
        let ink = colour(&css(tone, "color"));
        assert_eq!(line.text_color, Some(ink), "{level}: the words in the tone");
        assert_eq!(size_of(&rt, &line), size, "{level}: the words at the description size");
        let row = rt.elements()[line.parent.expect("the line's row")].clone();
        assert_eq!(row.border_width, rule_width, "{level}: the rule's width");
        assert_eq!(row.border, rule_ink, "{level}: the card rule, not the tone");
        let shield = rt
            .elements()
            .into_iter()
            .find(|e| e.parent == line.parent && (e.rect[2] - 12.0).abs() < 0.01 && (e.rect[3] - 12.0).abs() < 0.01)
            .expect("the 12 shield");
        assert_eq!(shield.text_color, Some(ink), "{level}: the shield in the tone");
        near(shield.rect[0] - row.rect[0], rule_width + inset, "the shield inside the rule and --lc-space-4");
        near(line.rect[0] - (shield.rect[0] + shield.rect[2]), gap, "the words --lc-space-4 after the shield");
    }
}

// `.lc-diagnostic__body` and `.lc-diagnostic__action` (shell.css:10621-10642, ThreadItems.tsx:1466-1480): a busy
// provider's note holds its press under its own words, and only the newest one does (Thread.tsx:296).
#[test]
fn a_busy_providers_newest_note_holds_the_switch_under_its_words() {
    const BUSY: &str = "The model's provider answered: unavailable. OpenCode is trying again on its own.";
    let note = || ledger::Item::Note { level: "warning".into(), text: BUSY.into() };
    let mut rt = thread(vec![ledger::Item::User("Go.".into()), note(), note()], rune::FontSmoothing::default());
    assert!(rt.find("busy-free-offer").is_none(), "nothing to press until the record says the provider is busy");
    rt.update(|s, _| {
        let model = |id: &str, name: &str| engine::Model { id: id.into(), name: name.into(), efforts: vec![] };
        s.models.insert("tm".into(), vec![engine::Models { runtime: "opencode".into(), model: None, effort: None, teammate: None,
            models: vec![model("opencode/glm-5.3-flash-free", "GLM 5.3 Flash Free"), model("opencode/beam-free", "Beam Free")] }]);
        let snapshot = &mut s.ledger.as_mut().unwrap().snapshot;
        snapshot.running = true;
        snapshot.busy_note = Some(BUSY.into());
        let turn = snapshot.turn_metas.last_mut().unwrap();
        (turn.runtime, turn.model) = ("opencode".into(), "opencode/glm-5.3-flash-free".into());
    });
    for _ in 0..20 { rt.frame(1.0 / 60.0); }
    let presses: Vec<_> = rt.elements().into_iter().filter(|e| e.key.as_deref() == Some("busy-free-offer")).collect();
    let [press] = presses.as_slice() else { panic!("one press, not {}", presses.len()) };
    let words = rt.elements().into_iter().filter(|e| e.text.as_deref() == Some(BUSY)).max_by(|a, b| a.rect[1].total_cmp(&b.rect[1])).unwrap();
    near(press.rect[0], words.rect[0], "the press starts where the words do");
    let elements = rt.elements();
    let body = &elements[words.parent.unwrap()];
    let shield = elements.iter().find(|e| e.parent == body.parent && (e.rect[2]-12.0).abs()<0.02 && (e.rect[3]-12.0).abs()<0.02).expect("shield beside the note");
    assert!(shield.rect[0] + shield.rect[2] <= words.rect[0]);
    assert!((shield.rect[1] - words.rect[1]).abs() < 1.0, "shield and words share the top edge");

    near(press.rect[1] - (words.rect[1] + words.rect[3]), length(&css(".lc-diagnostic__body", "gap")), "the gap under the words");
    near(press.rect[3], length(&css(".lc-diagnostic__action", "height")), "its height");
    let label = said(&rt, "Stop and switch to Beam Free");
    near(label.rect[0] - press.rect[0], 1.0 + length(css(".lc-diagnostic__action", "padding").strip_prefix("0 ").unwrap()), "its inside");
    assert_eq!(label.text_style.unwrap().size, length(&css(".lc-diagnostic", "font-size")), "`font: inherit`");
    assert_eq!(label.text_color, Some(colour(&css(".lc-diagnostic__action", "color"))));
    assert_eq!(press.fill, colour(&css(".lc-diagnostic__action", "background")));
    assert_eq!(press.border, colour(css(".lc-diagnostic__action", "border").strip_prefix("1px solid ").unwrap()));
}
