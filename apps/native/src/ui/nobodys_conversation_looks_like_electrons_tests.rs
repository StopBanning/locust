//! A conversation no teammate owns, as Electron 0.882 draws it (Colin's look of 28 Nov 2026, rows 31, 32, 47 and 48 of
//! docs/LIVE-ROWS-2026-11-28.md, checked against Electron's own window showing the same conversation):
//! - the box says "Write a message…" (App.tsx `teammateName={pickedTeammate?.name}`, undefined for such a conversation),
//!   never "Message Claude Code…": the agent's name is not a teammate's;
//! - the header wears the plain chat's pearl ghost at 32 (App.tsx `<AgentAvatar size={32} />`);
//! - a reply carries no name, in any conversation: its 24 face hangs in a gutter beside the words, which start 16
//!   inside the column and stop 16 inside its right edge (shell.css `.lc-thread__column .lc-agentline`, 0.529);
//! - a routine finished turn closes with a quiet "Details" that opens its receipt in its place (Thread.tsx `ReceiptCard`,
//!   `routine && !open`).
use super::*;
use locust_core::ledger::{Item, Snapshot};

fn meta() -> ledger::Metadata {
    ledger::Metadata {
        mission_id: "mission_a1".into(),
        prompt: "A quick check".into(),
        runtime: "claude".into(),
        model: "opus".into(),
        cli_version: Some("2.1.322".into()),
        ..Default::default()
    }
}

/// What main.rs makes for a conversation opened from the sidebar with no owner on record: named after its agent.
fn nobodys() -> Teammate {
    Teammate { id: LEDGER_TARGET.into(), name: "Claude Code".into(), role: "Conversation".into(), runtime: Some("claude".into()),
        model: Some("opus".into()), account: None, busy: false, runs_in: String::new(), folder: None }
}

fn wrens() -> Teammate {
    Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Engineer".into(), runtime: Some("claude".into()), model: None,
        account: None, busy: false, runs_in: "local".into(), folder: None }
}

fn reply_items() -> Vec<Item> {
    vec![
        Item::User("A quick check".into()),
        Item::Assistant { item_id: "a".into(), text: "No tools of that name here.".into(), r#final: true },
    ]
}

fn state(header: Teammate, items: Vec<Item>) -> State {
    let mut s = State::default();
    s.selected_ready = true;
    s.route_can_run = true;
    if header.id != LEDGER_TARGET {
        s.teammates = vec![header.clone()];
    }
    let snapshot = Snapshot { turn_metas: vec![meta()], tip: "mission_a1".into(), ..Default::default() };
    let conversation = Conversation { conversation_id: Some("mission_a1".into()), turns: vec![("You".into(), "A quick check".into())] };
    s.ledger = Some(LedgerPane { cold_tip: None, header, conversation, items, dir: std::path::PathBuf::new(), worker: None, snapshot,
        due: f64::INFINITY, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0 });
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

fn keyed(rt: &rune::Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn keyed_prefix(rt: &rune::Runtime<State>, prefix: &str) -> Vec<rune::ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with(prefix))).collect()
}

fn the_reply_words(rt: &rune::Runtime<State>) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some("No tools of that name here."))
        .unwrap_or_else(|| panic!("the reply's words: {:?}", texts(rt)))
}

// case: a conversation no teammate owns asks for a message, not for the agent by name (Composer.tsx placeholder)
#[test]
fn nobodys_conversation_says_write_a_message_in_the_box() {
    let s = state(nobodys(), reply_items());
    assert_eq!(crate::composer_wiring::composer_placeholder(&s), "Write a message…");
    // A teammate's conversation still names the teammate.
    let s = state(wrens(), reply_items());
    assert_eq!(crate::composer_wiring::composer_placeholder(&s), "Message Wren…");
}

#[test]
fn nobodys_conversation_wears_the_pearl_ghost_at_32_in_its_header() {
    let rt = window(state(nobodys(), reply_items()));
    let face = keyed(&rt, "thread-header-plain-face").unwrap_or_else(|| panic!("no plain face in the header: {:?}", texts(&rt)));
    assert!((face.rect[2] - 32.0).abs() < 0.5 && (face.rect[3] - 32.0).abs() < 0.5, "32 square: {:?}", face.rect);
    // It has no role to say beside its name (App.tsx `missionOwner === undefined ? '' : roleLabelOf(...)`).
    assert!(!texts(&rt).iter().any(|t| t == "Conversation"), "a role for nobody's conversation: {:?}", texts(&rt));
    // A teammate's header keeps the teammate's own face and role.
    let rt = window(state(wrens(), reply_items()));
    assert!(keyed(&rt, "thread-header-plain-face").is_none());
    // Electron App.tsx:10260–10269 writes the role, separator and runtime in this order.
    assert_eq!(keyed(&rt, "thread-header-role").and_then(|e| e.text).as_deref(), Some("Engineer · "));
    assert_eq!(keyed(&rt, "thread-header-runtime").and_then(|e| e.text).as_deref(), Some("Claude Code"));
}

#[test]
fn a_reply_carries_no_name_in_nobodys_conversation_or_a_teammates() {
    let rt = window(state(nobodys(), reply_items()));
    the_reply_words(&rt);
    // Electron App.tsx:10260–10269 names the runtime in the header, not over the reply
    // (Thread.tsx:323–343). Require its one occurrence to be that header mark.
    let agents: Vec<_> = rt.elements().into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some("Claude Code"))
        .collect();
    assert_eq!(agents.len(), 1, "only the header names the runtime: {:?}", texts(&rt));
    assert_eq!(agents[0].key.as_deref(), Some("thread-header-runtime"));
    let rt = window(state(wrens(), reply_items()));
    the_reply_words(&rt);
    // "Wren" may be the header's name; it must not be said again over the reply.
    let named = texts(&rt).iter().filter(|t| *t == "Wren").count();
    assert!(named <= 1, "the teammate named over its reply too: {:?}", texts(&rt));
}

#[test]
fn the_reply_face_hangs_beside_the_words_which_start_16_inside_the_column() {
    let rt = window(state(nobodys(), reply_items()));
    let words = the_reply_words(&rt);
    let faces = keyed_prefix(&rt, "thread-face-");
    let face = faces.first().unwrap_or_else(|| panic!("no face beside the reply: {:?}", texts(&rt)));
    // Beside the words, not above them: the face's top is level with the words' line, 8 to their left.
    assert!((face.rect[1] - words.rect[1]).abs() < 6.0, "face {:?} beside words {:?}", face.rect, words.rect);
    assert!((words.rect[0] - (face.rect[0] + face.rect[2] + 8.0)).abs() < 1.0, "8 between: face {:?} words {:?}", face.rect, words.rect);
    // Use the box's edge, not the +, whose own inset is set by the composer.
    let box_left = keyed(&rt, "composer-box").expect("the message box").rect[0];
    assert!((words.rect[0] - (box_left + 16.0)).abs() < 1.0, "words at {} for a box at {box_left}", words.rect[0]);
    assert!(face.rect[0] < box_left, "the face hangs in the margin: face {:?}, box at {box_left}", face.rect);
}

#[test]
fn a_routine_finished_turn_closes_with_a_quiet_details_that_opens_its_receipt() {
    let mut rt = window(state(nobodys(), reply_items()));
    let details = keyed(&rt, "receipt-details").unwrap_or_else(|| panic!("no Details under the turn: {:?}", texts(&rt)));
    assert!(texts(&rt).iter().any(|t| t == "Details"));
    assert!(keyed(&rt, "durable-receipt").is_none(), "a routine receipt is a link, not a card");
    // On the reply's own edge: the word starts where the reply's words start.
    let words = the_reply_words(&rt);
    let word = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("Details")).unwrap();
    assert!((word.rect[0] - words.rect[0]).abs() < 1.0, "Details at {} under words at {}", word.rect[0], words.rect[0]);
    assert!(details.rect[1] > words.rect[1]);
    let (x, y) = (details.rect[0] + details.rect[2] / 2.0, details.rect[1] + details.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.1);
    assert!(keyed(&rt, "durable-receipt").is_some(), "the press opens the receipt: {:?}", texts(&rt));
    assert!(keyed(&rt, "receipt-details").is_none(), "and the card takes the link's place");
}
