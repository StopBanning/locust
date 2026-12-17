//! Through the actual window and its message column, not a second renderer.
use super::*;
use rune::{ElementInfo, Env, FontSmoothing, Key, KeyEvent, Mods, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const HEADING: &str = "Waiting for script output";
const THOUGHT: &str = "The fixture prints only at the end.";
const LINE: &str = "fold/synthetic-ledger/group/thought";
const WORDS: &str = "fold-words/synthetic-ledger/group/thought";
const CHEVRON: &str = "fold-arrow/synthetic-ledger/group/thought";
const LIST: &str = "step-list/synthetic-ledger/group/thought";

fn rule<'a>(sheet: &'a str, selector: &str) -> &'a str {
    sheet.split_once(selector).unwrap().1.split_once('}').unwrap().0
}

fn token_px(name: &str) -> f32 {
    TOKENS.split_once(&format!("--lc-{name}:")).unwrap().1.split(';').next().unwrap()
        .trim().strip_suffix("px").unwrap().parse().unwrap()
}

fn declaration<'a>(rule: &'a str, name: &str) -> &'a str {
    rule.lines().map(str::trim).find_map(|line| {
        line.split_once(':').filter(|(key, _)| *key == name).map(|(_, value)| value)
    }).unwrap_or_else(|| panic!("missing CSS {name}")).trim().trim_end_matches(';')
}

fn length(value: &str) -> f32 {
    if value == "0" {
        0.0
    } else if let Some(name) = value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')) {
        token_px(name)
    } else {
        value.strip_suffix("px").unwrap().parse().unwrap()
    }
}

fn window(inside: Option<&str>, with_tool: bool, open: bool, dark: bool) -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, false, !dark);
    s.browser.initialized = true;
    s.flight = None;
    let pane = s.ledger.as_mut().unwrap();
    let mut items = vec![
        ledger::Item::User("Read the ledger.".into()),
        ledger::Item::Thought {
            id: "thought".into(),
            text: match inside {
                None => format!("**{HEADING}**"),
                Some(inside) => format!("**{HEADING}**\n\n{inside}"),
            },
            duration_ms: Some(2_000),
        },
    ];
    if with_tool {
        items.push(ledger::Item::Tool {
            name: "grep_search".into(),
            status: ledger::Status::Done,
            summary: "Search for the fixture".into(),
            detail: Box::new(ledger::ToolDetail { id: "t1".into(), finished: true, ..Default::default() }),
        });
    }
    pane.items = items.clone();
    pane.snapshot.items = items;
    pane.snapshot.running = false;
    pane.snapshot.live = None;
    s.activity_open.insert("synthetic-ledger/group/thought".into(), open);
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    fonts.set_font_smoothing(if dark { FontSmoothing::Off } else { FontSmoothing::On });
    let mut rt = Runtime::with_text(s, crate::view, (1215.0, 800.0), Env::new(dark, 1.0), fonts);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
}

fn get(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
}
fn node(rt: &Runtime<State>, key: &str) -> ElementInfo {
    get(rt, key).unwrap_or_else(|| panic!("the window did not draw {key}"))
}
fn visible_words(rt: &Runtime<State>, said: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(said) && !e.exiting)
        .unwrap_or_else(|| panic!("the window did not say {said}"))
}
fn press(rt: &mut Runtime<State>, name: &str) {
    let (x, y) = rt.find(name).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}
fn send_key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}
fn near(actual: f32, expected: f32, what: &str) {
    assert!((actual - expected).abs() < 0.6, "{what}: actual {actual}, expected {expected}");
}
fn ink_for(dark: bool, name: &str) -> rune::Color {
    crate::look::tokens(dark).color(name)
}
fn ring(rt: &Runtime<State>, rect: [f32; 4], ink: rune::Color, width: f32, inset: f32) -> bool {
    let out = width + inset;
    let bounds = [rect[0] - out, rect[1] - out, rect[2] + 2.0*out, rect[3] + 2.0*out];
    rt.instances.iter().any(|i| (i.params[0] - width).abs() < 0.01
        && i.border.iter().zip(ink.premul(1.0)).all(|(a, b)| (a - b).abs() < 0.001)
        && i.rect.iter().zip(bounds).all(|(a, b)| (a - b).abs() < 1.01))
}

// case: is a line with no chevron and nothing to open
// a-step-with-nothing-inside-is-a-line.test.tsx:30–38; ActivityCard.tsx:487–499 and shell.css:2018–2029,2037–2042.
#[test]
fn a_headline_only_step_is_a_muted_line_with_neither_a_button_nor_a_body() {
    let (sans, mono) = crate::look::FAMILIES;
    let _fonts = rune::text::with_families(sans, mono);
    let pad: Vec<_> = declaration(rule(CSS, ".lc-steps__line {"), "padding")
        .split_whitespace().map(length).collect();
    assert!(rule(CSS, ".lc-steps__line.is-static:hover {").contains("color: var(--lc-text-muted)"));
    for dark in [true, false] {
        // Electron draws the card with openByDefault even in this case.
        let mut rt = window(None, false, true, dark);
        let line = node(&rt, LINE);
        let words = node(&rt, WORDS);
        assert_eq!(words.text.as_deref(), Some(HEADING));
        assert_ne!(line.role, "button", "static step must not be a button");
        assert!(!line.focusable && line.expanded.is_none());
        assert!(get(&rt, CHEVRON).is_none() && get(&rt, LIST).is_none());
        near(words.rect[0] - line.rect[0], pad[1], "shell.css horizontal padding");
        near(words.rect[1] - line.rect[1], pad[0], "shell.css vertical padding");
        assert_eq!(words.text_color, Some(ink_for(dark, "text-muted")));
        let (x, y) = rt.find(LINE).unwrap();
        rt.pointer_move(x, y);
        settle(&mut rt);
        assert_eq!(node(&rt, WORDS).text_color, Some(ink_for(dark, "text-muted")), "static line keeps its quiet ink on hover");
    }
}

// case: beside other steps draws no empty quote, and the step still opens onto them
// a-step-with-nothing-inside-is-a-line.test.tsx:40–48 and ActivityCard.tsx:487–519,550–557.
#[test]
fn a_headline_only_thought_beside_a_tool_adds_no_empty_quote_to_the_open_step() {
    let (sans, mono) = crate::look::FAMILIES;
    let _fonts = rune::text::with_families(sans, mono);
    for dark in [true, false] {
        let mut rt = window(None, true, true, dark);
        let line = node(&rt, LINE);
        assert_eq!(line.role, "button");
        assert_eq!(line.expanded, Some(true));
        assert!(get(&rt, CHEVRON).is_some(), "the tool still gives this line something to open");
        let tool = visible_words(&rt, "Search for the fixture · Grep · done");
        let list = node(&rt, LIST);
        assert!(tool.path.starts_with(&format!("{}/", list.path)), "the actual tool belongs under this step's list: {tool:?}");
        assert!(tool.rect[1] > line.rect[1] + line.rect[3], "the tool follows the heading, rather than replacing it");
        assert_eq!(rt.elements().iter().filter(|e| e.text.as_deref() == Some(HEADING)).count(), 1);
        assert!(!rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.contains("/steps-thought/"))), "no empty thought quote beside a real tool");
        press(&mut rt, LINE);
        assert_eq!(node(&rt, LINE).expanded, Some(false));
        assert!(get(&rt, LIST).is_none());
        press(&mut rt, LINE);
        assert_eq!(node(&rt, LINE).expanded, Some(true));
        assert!(get(&rt, LIST).is_some());
    }
}

// case: a thought with words under its headline still opens onto them
// a-step-with-nothing-inside-is-a-line.test.tsx:50–55; ActivityCard.tsx:550–553, shell.css:2086–2103.
#[test]
fn an_open_lone_thought_draws_just_its_body_inside_the_hairline_and_inset() {
    let (sans, mono) = crate::look::FAMILIES;
    let _fonts = rune::text::with_families(sans, mono);
    let list_rule = rule(CSS, ".lc-steps__list {");
    let margin: Vec<_> = declaration(list_rule, "margin").split_whitespace().map(length).collect();
    let hairline = length(declaration(list_rule, "border-left").split_whitespace().next().unwrap());
    let pad: Vec<_> = declaration(rule(CSS, ".lc-steps__thought {"), "padding").split_whitespace().map(length).collect();
    assert!(rule(CSS, ".lc-agentline .lc-steps__thought li {").contains("font-size: var(--lc-text-control)"));
    for dark in [true, false] {
        let rt = window(Some(THOUGHT), false, true, dark);
        let head = node(&rt, LINE);
        let list = node(&rt, LIST);
        let text = visible_words(&rt, THOUGHT);
        assert_eq!(head.expanded, Some(true));
        assert_eq!(rt.elements().iter().filter(|e| e.text.as_deref() == Some(HEADING)).count(), 1);
        assert_eq!(list.border, ink_for(dark, "border-hairline"));
        near(list.border_width, hairline, "one-pixel hairline");
        near(list.rect[0] - head.rect[0], margin[3], "list's left margin");
        near(list.rect[1] - head.rect[1] - head.rect[3], margin[0], "list's top margin");
        assert!(text.path.starts_with(&format!("{}/", list.path)), "in a lone-thought step the words belong inside its list");
        near(text.rect[0] - list.rect[0], hairline + pad[3], "quote margin from the border");
        near(text.rect[1] - list.rect[1], pad[0], "quote's inset on top");
        assert_eq!(text.text_color, Some(ink_for(dark, "text-muted")));
        let leading: f32 = declaration(rule(CSS, ".lc-agentline p {"), "line-height").parse().unwrap();
        near(text.rect[3], token_px("text-control") * leading, "control-size prose");
    }
}

// case: a press is the pointer; a key that moves focus or presses is the keyboard; a letter or a shortcut says nothing
// a-step-with-nothing-inside-is-a-line.test.tsx:59–66; inputModality.ts:12–19.
#[test]
fn pointer_letters_and_shortcuts_do_not_show_a_ring_but_each_activation_key_does() {
    let (sans, mono) = crate::look::FAMILIES;
    let _fonts = rune::text::with_families(sans, mono);
    for key in [Key::Enter, Key::Text(" ".into()), Key::Escape, Key::Down] {
        let mut rt = window(Some(THOUGHT), false, false, true);
        press(&mut rt, LINE);
        assert!(node(&rt, LINE).focused && !node(&rt, LINE).focus_visible, "a pointer press focuses without a ring");
        send_key(&mut rt, Key::Text("a".into()), Mods::default());
        assert!(!node(&rt, LINE).focus_visible, "a letter says nothing");
        for mods in [Mods { cmd: true, ..Mods::default() }, Mods { ctrl: true, ..Mods::default() }, Mods { alt: true, ..Mods::default() }] {
            send_key(&mut rt, Key::Enter, mods);
            assert!(!node(&rt, LINE).focus_visible, "a shortcut says nothing");
        }
        send_key(&mut rt, key.clone(), Mods::default());
        assert!(node(&rt, LINE).focus_visible, "{key:?} makes the keyboard the last input");
    }
    let mut rt = window(Some(THOUGHT), false, false, true);
    press(&mut rt, LINE);
    send_key(&mut rt, Key::Tab, Mods { cmd: true, ..Mods::default() });
    assert!(node(&rt, LINE).focused && !node(&rt, LINE).focus_visible, "Cmd+Tab says nothing");
    send_key(&mut rt, Key::Tab, Mods::default());
    assert!(!node(&rt, LINE).focused && rt.elements().iter().any(|e| e.focused && e.focus_visible),
        "plain Tab moves focus with the keyboard modality");
}

// case: keeps the root marked with the hand that moved last, listening in the capture phase
// a-step-with-nothing-inside-is-a-line.test.tsx:68–81; inputModality.ts:22–28.
#[test]
fn input_modality_is_seen_even_when_the_step_button_consumes_return() {
    let (sans, mono) = crate::look::FAMILIES;
    let _fonts = rune::text::with_families(sans, mono);
    let mut rt = window(Some(THOUGHT), false, true, true);
    press(&mut rt, LINE);
    assert_eq!(node(&rt, LINE).expanded, Some(false));
    assert!(!node(&rt, LINE).focus_visible);
    send_key(&mut rt, Key::Enter, Mods::default());
    assert_eq!(node(&rt, LINE).expanded, Some(true), "Return was consumed to open this exact step");
    assert!(node(&rt, LINE).focus_visible, "the window noted the keyboard before the disclosure consumed Return");
    send_key(&mut rt, Key::Text("a".into()), Mods::default());
    assert!(node(&rt, LINE).focus_visible, "a letter leaves the keyboard as the last input");
    press(&mut rt, LINE);
    assert!(!node(&rt, LINE).focus_visible, "the next pointer press changes it back");
}

// case: hides a button ring after the pointer and keeps a field ring; the window installs it
// a-step-with-nothing-inside-is-a-line.test.tsx:83–88, main.tsx:25, shell.css:2044–2047, tokens.css:1007–1022.
#[test]
fn the_real_window_paints_the_web_outline_for_keyboard_steps_and_keeps_the_clicked_field_edge() {
    let (sans, mono) = crate::look::FAMILIES;
    let _fonts = rune::text::with_families(sans, mono);
    let focus = rule(CSS, ".lc-steps__line:focus-visible {");
    let mut outline = declaration(focus, "outline").split_whitespace();
    let step_ring = length(outline.next().unwrap());
    assert_eq!(outline.next(), Some("solid"));
    let step_ink = outline.next().unwrap().strip_prefix("var(--lc-").unwrap().trim_end_matches(')');
    let step_outset = length(declaration(focus, "outline-offset"));
    let hidden = rule(TOKENS, ":root[data-input='pointer'] button:focus-visible,");
    assert!(hidden.contains("outline: none") && !hidden.contains("textarea") && !hidden.contains("input:focus-visible"));
    for dark in [true, false] {
        let mut rt = window(Some(THOUGHT), false, false, dark);
        press(&mut rt, LINE);
        let step = node(&rt, LINE);
        let focus = ink_for(dark, step_ink);
        assert!(!ring(&rt, step.rect, focus, step_ring, step_outset), "no sticky ring after pointer press");
        send_key(&mut rt, Key::Down, Mods::default());
        let step = node(&rt, LINE);
        assert_eq!(step.radius, token_px("radius-control"));
        assert!(ring(&rt, step.rect, focus, step_ring, step_outset), "keyboard restores Electron's token outline, not Rune's default ring");
        rt.window_focus(false);
        rt.frame(0.0);
        rt.window_focus(true);
        press(&mut rt, LINE);
        assert!(!ring(&rt, node(&rt, LINE).rect, focus, step_ring, step_outset), "the click that brings the window forward leaves no outline");
        press(&mut rt, "composer");
        assert!(node(&rt, "composer").focused && node(&rt, "composer").caret.is_some());
        assert!(ring(&rt, node(&rt, "composer-box").rect, ink_for(dark, "focus-edge-box"), 1.0, 0.0),
            "the pointer's quieting of buttons does not remove the field's focus edge");
        assert!(!ring(&rt, node(&rt, LINE).rect, focus, step_ring, step_outset));
    }
}
