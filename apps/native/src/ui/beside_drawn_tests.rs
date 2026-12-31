//! Electron's `a-conversation-opens-beside-another.test.tsx` through the window: the conversation beside as the whole
//! window draws it (`crate::view`, whose panes are the file viewer, the conversation beside, Review changes and the
//! inspector), its thread from a turn's items (what `beside::poll` reads), and the right-click
//! menu that offers it (`context_menu::conversation_menu`). Events and words are Electron's, written out.
use super::*;
use serde_json::json;

/// Electron's run, read by the ledger reader: what was asked, then "1\n2\n3" come back so far.
fn sables_turn() -> Vec<ledger::Item> {
    let mut t = ledger::Transcript::default();
    t.apply(vec![
        json!({"recordType": "mission.event", "event": {"type": "run.started", "sequence": 1, "occurredAt": "2026-09-27T10:00:00.000Z", "sourceAdapter": "opencode", "payload": {}}}),
        json!({"recordType": "mission.event", "event": {"type": "message.delta", "sequence": 2, "occurredAt": "2026-09-27T10:00:01.000Z", "sourceAdapter": "opencode",
            "payload": {"itemId": "m", "operation": "append", "text": "1\n2\n3", "final": false}}}),
    ]);
    let mut items = vec![ledger::Item::User("Count from 1 to 150.".into())];
    items.extend(t.items);
    items
}

/// The window with Wren's conversation `middle` in the middle and Sable's `mission_sable` beside it.
#[inline(never)]
fn beside_fixture_state(middle: &str, prep: impl FnOnce(&mut State)) -> State {
    let mut s = State::default();
    if crate::pages::is(&s, crate::pages::Page::Home) {
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
    }
    s.teammates.push(Teammate { id: "tm_wren".into(), name: "Wren".into(), role: String::new(), runtime: Some("claude".into()), model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
    s.teammates.push(Teammate { id: "tm_sable".into(), name: "Sable".into(), role: String::new(), runtime: Some("opencode".into()), model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
    s.conversations.insert("tm_wren".into(), Conversation { conversation_id: Some(middle.into()), turns: vec![] });
    s.beside = Some(BesideState {
        mission_id: "mission_sable".into(),
        title: "Count from 1 to 150.".into(),
        owner_name: Some("Sable".into()),
        items: sables_turn(),
        ..Default::default()
    });
    prep(&mut s);
    s
}

fn window_with_beside(middle: &str, prep: impl FnOnce(&mut State)) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(beside_fixture_state(middle, prep), crate::view, (1800.0, 1000.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn has_key<T>(rt: &rune::Runtime<T>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

/// The elements drawn inside the panel beside.
fn in_panel<T>(rt: &rune::Runtime<T>) -> Vec<rune::ElementInfo> {
    let els = rt.elements();
    let Some(panel) = els.iter().find(|e| e.key.as_deref() == Some("beside-panel")).map(|e| format!("{}/", e.path)) else { return vec![] };
    els.into_iter().filter(|e| !e.exiting && e.path.starts_with(&panel)).collect()
}

// case: names whose conversation it is, and offers to open it here or close it
#[test]
fn the_panel_beside_names_whose_it_is_and_offers_open_here_and_close() {
    let rt = window_with_beside("mission_wren", |_| {});
    let panel = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("beside-panel")).expect("the panel beside");
    assert_eq!(panel.label.as_deref(), Some("Beside: Count from 1 to 150."));
    let inside = in_panel(&rt);
    assert!(inside.iter().any(|e| e.text.as_deref() == Some("Sable")), "whose it is");
    assert!(inside.iter().any(|e| e.role == "button" && e.label.as_deref() == Some("Open it here")));
    assert!(inside.iter().any(|e| e.role == "button" && e.label.as_deref() == Some("Close")));
}

// case: draws the conversation itself -- what was asked and what has come back so far
#[test]
fn the_panel_beside_draws_what_was_asked_and_what_came_back() {
    let rt = window_with_beside("mission_wren", |_| {});
    let words: Vec<String> = in_panel(&rt).into_iter().filter_map(|e| e.text).collect();
    assert!(words.iter().any(|w| w == "Count from 1 to 150."), "{words:?}");
    assert!(words.iter().any(|w| regex::Regex::new(r"^1\s*2\s*3$").unwrap().is_match(w)), "{words:?}");
}

#[test]
fn what_was_asked_beside_is_written_at_the_reading_size_the_person_chose() {
    let wide = |size: &'static str| {
        let rt = window_with_beside("mission_wren", |s| s.settings_panel.settings.reply_size = size.into());
        let asked = in_panel(&rt).into_iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("beside-asked-"))).expect("what was asked");
        asked.rect[2] - 32.0
    };
    let (standard, largest) = (wide("standard"), wide("largest"));
    let grown = crate::look::reading_size::px("largest") / crate::look::reading_size::px("standard");
    assert!((largest / standard - grown).abs() < 0.03, "{standard} points wide at the standard size, {largest} at the largest");
}

// case: has no chat box of its own: a message goes to the conversation in the middle
#[test]
fn the_panel_beside_has_no_chat_box() {
    let rt = window_with_beside("mission_wren", |_| {});
    let inside = in_panel(&rt);
    assert!(!inside.is_empty());
    assert!(!inside.iter().any(|e| e.role == "textbox" || e.role == "textfield" || e.role == "text field"), "{:?}", inside.iter().map(|e| e.role).collect::<Vec<_>>());
    assert!(!inside.iter().any(|e| e.key.as_deref().is_some_and(|k| k.contains("composer") || k.contains("command-dock"))));
}

// case: is offered on a conversation's right-click menu
#[test]
fn open_beside_is_on_a_conversations_right_click_menu() {
    let mut s = State::default();
    s.recent.push(ConversationRow { id: "mission_sable".into(), title: "Count from 1 to 150.".into(), teammate: "Sable".into(), started_by: "native".into(), state: "running".into(), updated: "2026-09-27T10:00:01.000Z".into() });
    let menu = crate::context_menu::conversation_menu(&s, "mission_sable", "Count from 1 to 150.", (0.0, 0.0));
    let item = menu.items.iter().find(|item| item.label == "Open beside").expect("Open beside is offered");
    assert_eq!(item.shortcut, Some('b'));
    assert_eq!(item.action, "beside");
}

// case: shares the file panel: an open file wins, then the conversation beside, then Review changes (0.439), then the inspector
#[test]
fn the_file_panel_holds_a_file_then_beside_then_review_then_the_inspector() {
    let review = || crate::review_changes::Review {
        teammate_id: "tm_wren".into(), name: "Wren".into(), folder: std::path::PathBuf::from("/work"), review: None, preview: None, problem: None,
        showing: None, turn_text: None, note: None, editing: false, message: TextEdit::default(), working: false, was_running: false,
    };
    // An open file wins: nothing beside, no review, no inspector.
    let rt = window_with_beside("mission_wren", |s| {
        s.file_view = Some((crate::reply_actions::FileTarget { path: "notes.md".into(), start: 1, end: 1 }, Ok("notes\n".into())));
        s.review = Some(review());
        s.inspector_open = true;
    });
    assert!(has_key(&rt, "file-reader") && !has_key(&rt, "beside-panel") && !has_key(&rt, "review-close") && !has_key(&rt, "inspector-panel"));
    // Then the conversation beside, before Review changes and the inspector.
    let rt = window_with_beside("mission_wren", |s| {
        s.review = Some(review());
        s.inspector_open = true;
    });
    assert!(has_key(&rt, "beside-panel") && !has_key(&rt, "review-close") && !has_key(&rt, "inspector-panel"));
    // Then Review changes, before the inspector.
    let rt = window_with_beside("mission_wren", |s| {
        s.beside = None;
        s.review = Some(review());
        s.inspector_open = true;
    });
    assert!(has_key(&rt, "review-close") && !has_key(&rt, "inspector-panel"));
    // And the inspector when it is the only one asked for.
    let rt = window_with_beside("mission_wren", |s| {
        s.beside = None;
        s.inspector_open = true;
    });
    assert!(has_key(&rt, "inspector-panel"));
}

// case: never draws the conversation already in the middle a second time
#[test]
fn the_conversation_in_the_middle_is_never_drawn_beside_it() {
    assert!(has_key(&window_with_beside("mission_wren", |_| {}), "beside-panel"));
    // Opened in the middle after it was put beside: it is drawn once, in the middle.
    assert!(!has_key(&window_with_beside("mission_sable", |_| {}), "beside-panel"));
    // Nor when the middle holds a later turn of the same conversation.
    let rt = window_with_beside("mission_sable_2", |s| {
        for (id, parent) in [("mission_sable", None), ("mission_sable_2", Some("mission_sable"))] {
            s.recent.push(ConversationRow { id: id.into(), title: "Count from 1 to 150.".into(), teammate: "Sable".into(), started_by: "native".into(), state: "completed".into(), updated: "2026-09-27T10:00:01.000Z".into() });
            s.ledger_summaries.insert(id.into(), ledger::Summary { mission_id: id.into(), title: "Count from 1 to 150.".into(), parent: parent.map(Into::into), created_at: "2026-09-27T10:00:00.000Z".into(), ..Default::default() });
        }
    });
    assert!(!has_key(&rt, "beside-panel"));
}

// case: App.tsx:11346–11358, BesideConversation.tsx:62–67 resolve the owner through the current team.
#[test]
fn a_removed_owner_leaves_the_beside_thread_under_conversation_without_a_face() {
    let rt = window_with_beside("mission_wren", |s| s.teammates.retain(|mate| mate.id != "tm_sable"));
    let inside = in_panel(&rt);
    assert!(!inside.is_empty(), "the conversation remains beside, despite the removed owner");
    let name = inside.iter().find(|e| e.key.as_deref() == Some("beside-name")).expect("the name line remains");
    assert_eq!(name.text.as_deref(), Some("Conversation"), "a stale owner label is not a current teammate");
    assert!(inside.iter().any(|e| e.key.as_deref() == Some("beside-title") && e.text.as_deref() == Some("Count from 1 to 150.")));
    assert!(!inside.iter().any(|e| e.key.as_deref() == Some("beside-face")), "a removed owner has no face");
}

/// Two actual threads are longer than their viewports. Moving either
/// scroller cannot displace a drawn line of the other conversation.
#[test]
fn beside_and_middle_keep_independent_scroll_positions(){
    let own_turn=|who:&str|vec![ledger::Item::User(format!("{who} question.")),
        ledger::Item::Assistant{item_id:format!("{who}_answer"),text:(0..70).map(|n|format!("{who} paragraph {n}.\n\n")).collect::<String>(),r#final:true}];
    let mut rt=window_with_beside("mission_wren",|s|{
        let items=own_turn("Middle");
        let owner=s.teammates[0].clone();
        s.ledger=Some(LedgerPane{header:owner,conversation:Conversation{conversation_id:Some("mission_wren".into()),turns:vec![]},
            items:items.clone(),dir:Default::default(),worker:None,snapshot:ledger::Snapshot{tip:"mission_wren".into(),items,..Default::default()},
            cold_tip:None,due:0.,loading:false,after_tip:None,after_tip_deadline:None,backoff:0.});
        s.beside.as_mut().unwrap().items=own_turn("Beside");
    });
    rt.settle_all();rt.frame(0.016);
    fn y(rt:&rune::Runtime<State>,words:&str)->f32{
        rt.elements().iter().find(|e|!e.exiting&&e.text.as_deref()==Some(words))
            .unwrap_or_else(||panic!("missing drawn line {words}")).rect[1]
    }
    let middle_before=y(&rt,"Middle paragraph 69.");
    let side_before=y(&rt,"Beside paragraph 69.");
    let (x,y0)=rt.find("beside-scroll/mission_sable").expect("beside scroller");
    // A settle_all would deliberately repin every stick-bottom viewport (Rune commit/apply.rs:683).
    rt.wheel(x,y0,350.);rt.frame(0.016);
    let side_after=y(&rt,"Beside paragraph 69.");
    assert!(side_after>side_before+50.,"the side reader moved upward in its own transcript");
    assert!((y(&rt,"Middle paragraph 69.")-middle_before).abs()<1.);
    let (x,y0)=rt.find("messages").expect("middle scroller");
    // A settle_all would deliberately repin every stick-bottom viewport (Rune commit/apply.rs:683).
    rt.wheel(x,y0,350.);rt.frame(0.016);
    assert!(y(&rt,"Middle paragraph 69.")>middle_before+50.);
    assert!((y(&rt,"Beside paragraph 69.")-side_after).abs()<1.);
}

#[test]
fn job253_the_busy_note_beside_does_not_offer_to_stop_the_middle_turn() {
    const NOTE: &str = "The model's provider answered: unavailable. OpenCode is trying again on its own.";
    #[inline(never)]
    fn mount() -> Box<rune::Runtime<State>> {
    let s = beside_fixture_state("mission_wren", |s| {
        let items = vec![ledger::Item::User("Middle task".into()), ledger::Item::Note {
            level: "warning".into(), text: NOTE.into(),
        }];
        let owner = s.teammates[0].clone();
        s.ledger = Some(LedgerPane {
            header: owner, conversation: Conversation { conversation_id: Some("mission_wren".into()), turns: vec![] },
            items: items.clone(), dir: Default::default(), worker: None,
            snapshot: ledger::Snapshot { tip: "mission_wren".into(), running: true, busy_note: Some(NOTE.into()), items,
                turn_metas: vec![ledger::Metadata { mission_id: "mission_wren".into(), runtime: "opencode".into(),
                    model: "opencode/glm-5.3-flash-free".into(), prompt: "Middle task".into(), ..Default::default() }],
                ..Default::default() },
            cold_tip: None, due: f64::INFINITY, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.,
        });
        s.models.insert("tm_wren".into(), vec![engine::Models { runtime: "opencode".into(), model: None, effort: None,
            teammate: None, models: vec![
                engine::Model { id: "opencode/glm-5.3-flash-free".into(), name: "GLM 5.3 Flash Free".into(), efforts: vec![] },
                engine::Model { id: "opencode/beam-free".into(), name: "Beam Free".into(), efforts: vec![] },
            ] }]);
        let beside = s.beside.as_mut().unwrap();
        beside.items.push(ledger::Item::Note { level: "warning".into(), text: NOTE.into() });
    });
    let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1800.0, 1000.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    rt
    }
    let rt = mount();
    assert!(has_key(&rt, "busy-free-offer"), "the middle's live turn does own a switch offer");
    let inside = in_panel(&rt);
    assert!(inside.iter().any(|e| e.text.as_deref() == Some(NOTE)), "the other conversation's recorded notice is drawn");
    assert!(!inside.iter().any(|e| e.key.as_deref() == Some("busy-free-offer")),
        "the beside transcript cannot mount a stop-and-switch action that belongs to the middle turn");
}
