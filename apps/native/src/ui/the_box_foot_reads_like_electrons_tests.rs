//! The box and its foot as Electron 0.882 draws them (Colin's look of 28 Nov 2026, docs/LIVE-ROWS-2026-11-28.md rows 28
//! and 51): nothing said over the box while it rests; under it, the chat mode first, its glyph alone while it is Direct
//! (Composer.tsx `lc-control--chatmode`), then the permission mode, then the folder.
use super::*;
use locust_core::ledger::{Item, Snapshot};

fn state(status: &str) -> State {
    let mut s = State::default();
    s.selected_ready = true;
    s.route_can_run = true;
    let header = Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Engineer".into(), runtime: Some("claude".into()),
        model: None, account: None, busy: false, runs_in: "ask".into(), folder: None };
    s.teammates = vec![header.clone()];
    let items = vec![
        Item::User("A quick check".into()),
        Item::Assistant { item_id: "a".into(), text: "Done.".into(), r#final: true },
    ];
    let snapshot = Snapshot { tip: "mission_b1".into(), ..Default::default() };
    let conversation = Conversation { conversation_id: Some("mission_b1".into()), turns: vec![("You".into(), "A quick check".into())] };
    s.ledger = Some(LedgerPane { cold_tip: None, header, conversation, items, dir: std::path::PathBuf::new(), worker: None, snapshot,
        due: f64::INFINITY, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0 });
    s.status = status.into();
    s
}

fn window(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| crate::thread_view(s, &Palette::new(true)), (1000.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn texts(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn keyed(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}: {:?}", texts(rt)))
}

#[test]
fn nothing_is_said_over_the_box_while_it_rests() {
    let rt = window(state("Ready"));
    assert!(!texts(&rt).iter().any(|t| t == "Ready"), "the resting word over the box: {:?}", texts(&rt));
    // Words that say something still show there.
    let rt = window(state("Claude Code could not start"));
    assert!(texts(&rt).iter().any(|t| t == "Claude Code could not start"));
}

#[test]
fn the_chat_mode_leads_the_foot_as_its_glyph_alone_while_it_is_direct() {
    let rt = window(state("Ready"));
    let chat = keyed(&rt, "compare-mode-chip");
    let mode = keyed(&rt, "mode-chip");
    assert_eq!(chat.label.as_deref(), Some("Chat mode: Direct"));
    assert!(chat.rect[0] < mode.rect[0], "the chat mode before the permission mode: {:?} {:?}", chat.rect, mode.rect);
    assert!((chat.rect[1] - mode.rect[1]).abs() < 4.0, "on the same row");
    assert!(!texts(&rt).iter().any(|t| t == "Direct"), "Direct is its glyph, not the word: {:?}", texts(&rt));
}

#[test]
fn a_chat_mode_other_than_direct_says_its_name_beside_its_glyph() {
    let mut s = state("Ready");
    s.compare.composer_mode = crate::compare_view::CompareComposerMode::Compare;
    let rt = window(s);
    assert_eq!(keyed(&rt, "compare-mode-chip").label.as_deref(), Some("Chat mode: Compare"));
    assert!(texts(&rt).iter().any(|t| t == "Compare"), "{:?}", texts(&rt));
}
