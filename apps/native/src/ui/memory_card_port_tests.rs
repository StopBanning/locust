//! The memory disclosure through Rune, with Electron main 3f8b2e0b2 as the referee.
use super::*;
use crate::{Palette, State, message_column};
use rune::{ElementInfo, Env, Key, Runtime};
use serde_json::json;

const SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const CARD: &str = include_str!("../../../desktop/src/renderer/src/components/MemoryCard.tsx");
const BASE: &str = "turn-memory-mission_2";
const HEAD: &str = "memory-card-head-mission_2";
const SUMMARY: &str = "memory-card-summary-mission_2";
const FIRST: &str = "memory-card-line-mission_2-0";
const SECOND: &str = "memory-card-line-mission_2-1";

fn line(text: &str, by: &str, status: &str) -> Value {
    json!({"missionId": "mission_2", "by": {"name": by}, "text": text, "status": status})
}

fn proposed(text: &str) -> Value {
    line(text, "Yurt", "proposed")
}

fn state(lines: Vec<Value>) -> State {
    let mut s = State::default();
    s.people_panel.memories = json!({"memories": lines});
    s
}

fn card(lines: Vec<Value>, width: f32) -> Runtime<State> {
    let mut rt = Runtime::new(
        state(lines),
        |s, _| rune::col().w_full().children(view(s, Some("mission_2"), &Palette::new(true))),
        (width, 600.0),
        Env::new(true, 1.0),
    );
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..16 {
        rt.frame(0.025);
    }
}

fn node(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn shown(rt: &Runtime<State>, key: &str) -> ElementInfo {
    node(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = shown(rt, key).rect;
    rt.pointer_down(x + w * 0.5, y + h * 0.5);
    rt.pointer_up(x + w * 0.5, y + h * 0.5);
    settle(rt);
}

fn declaration(selector: &str, property: &str) -> &'static str {
    let body = SHELL.split_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0;
    body.lines()
        .filter_map(|line| line.trim().split_once(':'))
        .find_map(|(key, value)| (key == property).then(|| value.trim().trim_end_matches(';')))
        .expect("declaration in Electron shell.css")
}

fn resolved(value: &str) -> String {
    if let Some(name) = value.strip_prefix("var(--lc-").and_then(|v| v.strip_suffix(')')) {
        crate::look::tokens(true).raw(name)
    } else {
        value.to_owned()
    }
}

fn px(value: &str) -> f32 {
    resolved(value).strip_suffix("px").unwrap().parse().unwrap()
}

fn near(actual: f32, css: f32) {
    // Rune and Chromium lay out subpixels; the displayed boxes can snap to the device grid.
    assert!((actual - css).abs() <= 0.5, "Rune {actual} vs. CSS {css}");
}

#[test]
fn the_summary_uses_the_button_font_size_and_inherits_the_bodys_leading() {
    // Electron has no test for this measurement: body and button inheritance at shell.css:24-38,1958-1972.
    let rt = card(vec![line("Tests run with pnpm test.", "Yurt", "kept")], 720.0);
    let size = px(declaration(".lc-activity", "font-size"));
    let leading: f32 = resolved(declaration("body", "line-height")).parse().unwrap();
    let [x, y, w, h] = shown(&rt, HEAD).target;
    let [_, _, _, text_height] = shown(&rt, SUMMARY).target;
    let pad: Vec<_> = declaration(".lc-activity", "padding").split_whitespace().map(px).collect();
    let edge = px(declaration(".lc-activity", "border").split_whitespace().next().unwrap());
    near(text_height, size * leading);
    near(h, size * leading + 2.0 * (pad[0] + edge));
    let [left, top, width, _] = shown(&rt, BASE).target;
    let inset = px(declaration(".lc-memorycard", "padding-left"));
    let rule = px(declaration(".lc-memorycard", "border-left").split_whitespace().next().unwrap());
    near(x, left + inset + rule);
    near(y, top);
    near(x + w, left + width);
}

#[test]
fn open_words_use_the_bodys_type_and_a_waiting_line_has_the_mono_suffix() {
    // Electron has no measuring case: shell.css:24-31,3925-3937,9461-9466 and MemoryCard.tsx:83-98.
    let mut rt = card(vec![line("Tests run with pnpm test.", "Yurt", "kept"), proposed("Deploys go out on Thursdays.")], 720.0);
    assert!(node(&rt, FIRST).is_none());
    assert!(node(&rt, SECOND).is_none());
    click(&mut rt, HEAD);
    assert_eq!(shown(&rt, HEAD).expanded, Some(true));
    let first = shown(&rt, FIRST);
    let second = shown(&rt, SECOND);
    let size = px(declaration("body", "font-size"));
    let leading: f32 = resolved(declaration("body", "line-height")).parse().unwrap();
    near(first.target[3], size * leading);
    near(second.target[3], size * leading);
    assert_eq!(first.text.as_deref(), Some("Tests run with pnpm test."));
    let caption = CARD.split_once("<span className=\"lc-rail__meta\">").unwrap().1.split_once("</span>").unwrap().0;
    let expected = format!("Deploys go out on Thursdays.{caption}");
    assert_eq!(second.text.as_deref(), Some(expected.as_str()));
    let look = crate::look::controls::Look::new(true);
    let (range, font) = waiting_span(&expected, &look).unwrap();
    assert_eq!(&expected[range], caption);
    assert_eq!(declaration(".lc-rail__meta", "font-family"), "var(--lc-font-mono)");
    assert!(font.mono);
    near(font.size, px(declaration(".lc-rail__meta", "font-size")));
    click(&mut rt, HEAD);
    assert_eq!(shown(&rt, HEAD).expanded, Some(false));
    assert!(node(&rt, SECOND).is_none());
}

#[test]
fn the_disclosure_can_be_opened_with_enter_and_folded_with_space() {
    // Electron's native <button> (MemoryCard.tsx:76), and keyboard-only focus in tokens.css:1003-1022.
    assert!(CARD.contains("<button type=\"button\" className=\"lc-activity\""));
    let mut rt = card(vec![line("Tests run with pnpm test.", "Yurt", "kept")], 720.0);
    rt.key(Key::Tab.into());
    settle(&mut rt);
    let focus = shown(&rt, HEAD);
    assert!(focus.focusable && focus.focus_visible);
    assert_eq!(focus.role, "button");
    assert_eq!(focus.expanded, Some(false));
    rt.key(Key::Enter.into());
    settle(&mut rt);
    assert_eq!(shown(&rt, HEAD).expanded, Some(true));
    assert_eq!(shown(&rt, FIRST).text.as_deref(), Some("Tests run with pnpm test."));
    rt.key(Key::Text(" ".into()).into());
    settle(&mut rt);
    assert_eq!(shown(&rt, HEAD).expanded, Some(false));
    assert!(node(&rt, FIRST).is_none());
}

fn summary(rt: &Runtime<State>) -> String {
    shown(rt, SUMMARY).text.unwrap()
}

// case: is named for what it asks, not as something to remember
#[test]
fn the_folded_card_names_a_proposed_rewrite_and_forget_for_what_they_ask() {
    let mut rewrite = proposed("Deploys go out on Thursdays.");
    rewrite["replaces"] = json!("mem_kept");
    let mut forget = proposed("Deploys go out on Fridays.");
    forget["forgets"] = json!("mem_kept");
    let rt = card(vec![rewrite, forget, proposed("Tests run with pnpm test.")], 900.0);
    assert_eq!(summary(&rt), "Yurt wants to remember 1 thing and wants to change 1 thing it already knew and wants to forget 1 thing — answer it on the Memory screen");
}

// case: a card of new proposals only reads as it always did
#[test]
fn a_card_of_new_memories_alone_says_keep_or_forget() {
    let rt = card(vec![proposed("Tests run with pnpm test.")], 720.0);
    assert_eq!(summary(&rt), "Yurt wants to remember 1 thing — keep or forget it on the Memory screen");
}

fn rewritten() -> Value {
    let mut rewrite = line("Deploys go out on Thursdays.", "you", "kept");
    rewrite["previousText"] = json!("Deploys go out on Fridays.");
    rewrite["updatedBy"] = json!({"name": "Booty"});
    rewrite
}

// case: credits the rewrite to its writer
#[test]
fn a_rewrite_names_the_writer_of_the_new_words() {
    let rt = card(vec![rewritten()], 720.0);
    assert_eq!(summary(&rt), "Booty updated 1 thing it already knew");
}

// case: names every writer when the lines are more than one person’s
#[test]
fn a_shared_card_names_every_writer() {
    let rt = card(vec![line("Tests run with pnpm test.", "Wren", "kept"), rewritten()], 720.0);
    assert_eq!(summary(&rt), "Wren and Booty remembered 1 thing and updated 1 thing it already knew");
}

// This rendered fold extends the matching Electron case already named in people_panel.rs.
#[test]
fn a_tidy_suggestion_says_merge_and_forget_before_and_after_opening() {
    let mut merge = line("Deploys go out every Thursday.", "Wren", "proposed");
    merge["merges"] = json!(["mem_a", "mem_b"]);
    let mut forget = line("The API is on port 3000.", "Wren", "proposed");
    forget["forgets"] = json!("mem_c");
    let mut rt = card(vec![merge, forget], 720.0);
    assert_eq!(summary(&rt), "Wren wants to forget 1 thing and wants to merge 1 set of memories — answer it on the Memory screen");
    click(&mut rt, HEAD);
    assert_eq!(shown(&rt, FIRST).text.as_deref(),
        Some("Merge into: Deploys go out every Thursday. · waiting for you on the Memory screen"));
    assert_eq!(shown(&rt, SECOND).text.as_deref(),
        Some("Forget: The API is on port 3000. · waiting for you on the Memory screen"));
}

#[test]
fn the_current_turns_call_site_mounts_a_working_memory_disclosure() {
    use crate::{Conversation, LedgerPane, Teammate, ledger};
    // Thread.tsx:1904-1912: the current turn owns its card. No engine or window poll is needed.
    let mut s = state(vec![line("Tests run with pnpm test.", "Yurt", "kept")]);
    s.demo = true;
    let header = Teammate {
        id: "tm_yurt".into(), name: "Yurt".into(), role: "Code".into(), runtime: None, model: None,
        account: None, busy: false, runs_in: "ask".into(), folder: None,
    };
    let items = vec![
        ledger::Item::User("Can you check the tests?".into()),
        ledger::Item::Assistant { item_id: "answer".into(), text: "I checked them.".into(), r#final: true },
    ];
    s.ledger = Some(LedgerPane {
        cold_tip: None, header, conversation: Conversation { conversation_id: Some("mission_2".into()), turns: vec![] },
        items, dir: Default::default(), worker: None, due: 0.0, loading: false, after_tip: None,
        after_tip_deadline: None, backoff: 0.0,
        snapshot: ledger::Snapshot {
            turn_metas: vec![ledger::Metadata { mission_id: "mission_2".into(), ..Default::default() }],
            tip: "mission_2".into(), ..Default::default()
        },
    });
    let mut rt = Runtime::new(
        s,
        |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Yurt", &Palette::new(true), s),
        (800.0, 1200.0),
        Env::new(true, 1.0),
    );
    settle(&mut rt);
    assert_eq!(shown(&rt, HEAD).label.as_deref(), Some("Yurt remembered 1 thing"));
    assert!(node(&rt, FIRST).is_none());
    click(&mut rt, HEAD);
    assert_eq!(shown(&rt, FIRST).text.as_deref(), Some("Tests run with pnpm test."));
}

#[test]
fn the_open_note_is_a_read_only_list_of_memories() {
    // Electron has no measuring case for the semantic list: MemoryCard.tsx:75–99, shell.css:3925–3937.
    assert!(CARD.contains("<ul className=\"lc-memorycard__list\">"));
    assert!(CARD.contains("className={`lc-memorycard__line"));
    let mut rt = card(vec![line("Tests run with pnpm test.", "Yurt", "kept"), proposed("Deploy on Thursdays.")], 720.0);
    let before = rt.state.people_panel.memories.clone();
    click(&mut rt, HEAD);
    let list = shown(&rt, "memory-card-list-mission_2");
    assert_eq!(list.role, "list");
    for key in [FIRST, SECOND] {
        let item = shown(&rt, key);
        assert_eq!(item.role, "listitem");
        assert!(!item.focusable, "an item is a note, not a Keep or Forget control");
    }
    assert_eq!(rt.elements().iter().filter(|e| !e.exiting && e.role == "button").count(), 1);
    assert_eq!(rt.state.people_panel.memories, before, "opening the note cannot keep or forget anything");
}

#[test]
fn a_kept_sentence_cannot_be_mistaken_for_the_proposals_mono_caption() {
    // Electron has no measuring case for the inline caption: MemoryCard.tsx:96, shell.css:9461–9466.
    assert!(CARD.contains("line.status === 'proposed' && <span className=\"lc-rail__meta\">"));
    let literal = "A quoted label · waiting for you on the Memory screen";
    let mut rt = card(vec![line(literal, "Yurt", "kept"), proposed("Deploy on Thursdays.")], 720.0);
    click(&mut rt, HEAD);
    let saved = shown(&rt, FIRST).text.unwrap();
    let pending = shown(&rt, SECOND).text.unwrap();
    assert_eq!(saved, literal);
    let l = crate::look::controls::Look::new(true);
    assert!(proposal_meta(&saved, false, &l).is_none(), "the saved sentence has no special caption");
    let meta = proposal_meta(&pending, true, &l).expect("the proposal's reply needs its own caption");
    assert_eq!(&pending[meta.start as usize..meta.end as usize], WAITING);
    assert!(meta.mono);
    assert_eq!(meta.color, Some(l.c("text-muted")));
    near(meta.size.unwrap(), px(declaration(".lc-rail__meta", "font-size")));
}

#[test]
fn a_release_after_the_last_memory_is_gone_does_not_open_the_old_disclosure() {
    // MemoryCard.tsx:65–66 unmounts the disclosure as soon as nothing is left.
    let mut rt = card(vec![proposed("Deploy on Thursdays.")], 720.0);
    let [x, y, w, h] = shown(&rt, HEAD).rect;
    rt.pointer_down(x + w * 0.5, y + h * 0.5);
    rt.state.people_panel.memories = json!({"memories": []});
    // Deliberately release over the still-painted button, without another frame.
    rt.pointer_up(x + w * 0.5, y + h * 0.5);
    // A frame dispatches the queued release against the old drawing before it commits the new one.
    settle(&mut rt);
    assert!(!rt.state.activity_open.contains_key(BASE));
    assert_eq!(rt.state.people_panel.memories, json!({"memories": []}));
    assert!(node(&rt, HEAD).is_none());
}

#[test]
fn a_long_memory_list_draws_only_this_conversations_lines_and_is_left_as_it_was() {
    // The card reads the Memory screen's list by reference on every build: another conversation's memories are not drawn
    // and not touched, however many there are.
    let mut all: Vec<Value> = (0..200).map(|i| json!({"missionId": format!("mission_other_{i}"), "by": {"name": "Wren"}, "text": format!("Other {i}"), "status": "kept"})).collect();
    all.push(line("Tests run with pnpm test.", "Yurt", "kept"));
    let before = json!({"memories": all.clone()});
    let mut rt = card(all, 720.0);
    assert_eq!(summary(&rt), "Yurt remembered 1 thing");
    click(&mut rt, HEAD);
    assert_eq!(shown(&rt, FIRST).text.as_deref(), Some("Tests run with pnpm test."));
    assert!(node(&rt, SECOND).is_none());
    assert_eq!(rt.state.people_panel.memories, before);
}


#[test]
fn the_workroom_replaces_the_memory_button_background_on_hover_and_back_at_once() {
    // case: MemoryCard.tsx:75–82 and shell.css:1958–1976 — on hover,
    // the same rounded button uses the alpha wash *instead of* raised.
    // It has no transition, and the rest/hover backgrounds share one edge.
    let current = "memory-card-head-synthetic-ledger";
    for dark in [true, false] {
        let mut state = State::default();
        crate::scenes::thread_end_scene(&mut state);
        state.appearance = Some(dark);
        state.mac_glass = false;
        let mut rt = Runtime::new(state, crate::view, (1219.0, 800.0), Env::new(dark, 1.0));
        settle(&mut rt);
        let l = crate::look::controls::Look::new(dark);
        let token = |decl: &str| l.c(decl.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap());
        let resting = token(declaration(".lc-activity", "background"));
        let pointer = token(declaration(".lc-activity:hover", "background"));
        let ground = l.c("bg-window");
        let paint = |rt: &Runtime<State>| {
            // The final instances, not the authored fill: their opacity
            // includes the hover group's contribution. Sample the interiors
            // of the rounded rects at the exact bounds of the real button.
            let bounds = shown(rt, current).rect;
            rt.instances.iter()
                .filter(|i| i.params[1] == rune::render::KIND_RECT
                    && i.rect.iter().zip(bounds).all(|(a, b)| (a - b).abs() < 1.0))
                .fold(ground.premul(1.0), |under, i| rune::color::over(i.fill, under))
        };
        let same = |actual: [f32; 4], expected: [f32; 4], at: &str| {
            assert!(actual.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.002),
                "{at}, dark={dark}: {actual:?} vs {expected:?}");
        };
        let expected = rune::color::over(resting.premul(1.0), ground.premul(1.0));
        same(paint(&rt), expected, "resting button");
        let [x, y, w, h] = shown(&rt, current).rect;
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        rt.frame(0.0);
        same(paint(&rt), rune::color::over(pointer.premul(1.0), ground.premul(1.0)),
            "the alpha hover wash does not sit over the resting fill");
        rt.pointer_move(15.0, 750.0);
        rt.frame(0.0);
        same(paint(&rt), expected, "the untransitioned hover returns immediately");
    }
}
