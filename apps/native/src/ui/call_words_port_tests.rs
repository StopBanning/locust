use super::tests::{click, saved_call, settle, state, thread, todo, with_todos, words};
use super::*;
use rune::{Env, Runtime};
use serde_json::json;

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn rule(selector: &str) -> &str {
    CSS.split_once(&format!("{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

fn px(selector: &str, property: &str) -> f32 {
    rule(selector).split_once(&format!("{property}: ")).unwrap().1.split_once("px").unwrap().0.parse().unwrap()
}

fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn atlas_fixture(live: bool, call: serde_json::Value) -> Runtime<State> {
    let mut s = state(&[false, true]);
    s.teammates.push(s.ledger.as_ref().unwrap().header.clone());
    s.calls.saved.push(call);
    if live {
        s.calls.open.insert("test-live".to_owned());
    }
    let mut rt = Runtime::new(s, |s, _| {
        let call = &s.calls.saved[0];
        let lines = call["lines"].as_array().unwrap().iter().collect();
        let piece = Piece { call, lines, first: true, last: true };
        let active = s.calls.open.contains("test-live").then_some(call);
        col().children(draw_with_live(s, &Palette::new(true), &Place::End, &[piece], active))
    }, (560.0, 650.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

// In addition to the named live-call case, measure its CSS geometry and the separate partial line.
#[test]
fn the_live_call_marks_each_finished_line_and_never_calls_the_partial_said() {
    let mut call = saved_call();
    call["lines"][0]["text"] = json!("Ada, check the readme for the secret ingredient.");
    call["lines"].as_array_mut().unwrap().truncate(2);
    call["partial"] = json!({"you":"  ", "voice":" It is cardamom, and "});
    let rt = atlas_fixture(true, call);
    let shown = words(&rt);
    assert!(shown.contains("Call with Ada"), "{shown}");
    assert!(shown.contains("Ada, check the readme for the secret ingredient."));
    assert!(shown.contains("Let me check."));
    assert!(shown.contains("It is cardamom, and"));
    assert_eq!(shown.lines().filter(|line| *line == "Said").count(), 2, "{shown}");
    assert!(!shown.contains("Call ended"));
    assert!(rt.find("call-partial-call_1-voice").is_some());
    assert!(rt.find("call-partial-call_1-you").is_none());
    let dot = element(&rt, "call-live-dot-call_1");
    assert_eq!(dot.rect[2..], [px(".lc-calldivider__dot", "width"), px(".lc-calldivider__dot", "height")]);
    assert_eq!(dot.fill, Look::new(true).c("lime"));
    let gutter = element(&rt, "call-face-gutter");
    assert_eq!(gutter.rect[2], px(".lc-callsaid__gutter", "width"));
    assert_eq!(element(&rt, "call-face").rect[2], 20.0); // CallWords.tsx:45, TeammateBot size.
    let bubble = element(&rt, "call-bubble");
    let width: f32 = rule(".lc-callsaid.is-you").split_once("max-width: ").unwrap().1.split_once('%').unwrap().0.parse().unwrap();
    assert!(bubble.rect[2] <= 560.0 * (width / 100.0) + 1.0, "{bubble:?}");
    assert!(bubble.rect[0] > 0.0, "{bubble:?}");
}

#[test]
fn the_folded_row_uses_the_css_wave_mark_and_the_open_divider_closes_on_hide() {
    let mut s = state(&[false, true]);
    s.calls.saved = vec![saved_call()];
    let mut rt = thread(s);
    let card = element(&rt, "call-words-call_1");
    let wave = element(&rt, "call-wave-mark-call_1");
    assert_eq!(card.expanded, Some(false));
    assert_eq!(card.border_width, px(".lc-callrow", "border"));
    assert_eq!(card.fill, Look::new(true).c("bg-terminal"));
    assert_eq!(wave.rect[2..], [px(".lc-callrow__mark", "width"), px(".lc-callrow__mark", "height")]);
    assert_eq!(wave.rect[0] - card.rect[0], 15.0); // left padding 14 plus the 1-point border.
    click(&mut rt, "call-words-call_1");
    assert!(rt.find("call-words-call_1").is_none(), "the divider replaces the folded row");
    let hide = element(&rt, "call-hide-call_1");
    assert_eq!(hide.expanded, Some(true));
    assert_eq!(hide.text.as_deref(), Some("Hide"));
    assert!(rt.find("call-divider-call_1").is_some());
    let cascade = CSS.rsplit_once(".lc-calltodos__label {").unwrap().1.split_once('}').unwrap().0;
    assert!(cascade.contains("text-transform: none"));
    let title = element(&rt, "call-title-call_1");
    assert!(title.text.as_deref().unwrap().starts_with("Call with Ada · "));
    assert_eq!(title.text_color, Some(Look::new(true).c("text-secondary")));
    click(&mut rt, "call-hide-call_1");
    assert!(rt.find("call-words-call_1").is_some());
    // The transitional exit still paints, but must no longer be in the rendered thread.
    // Electron CallWords.tsx:136–168 makes the lines conditional on not being folded.
    assert!(!rt.elements().into_iter().any(|node| {
        !node.exiting && node.text.as_deref() == Some("Let me check.")
    }));
}

fn opening_fixture() -> State {
    let mut s = with_todos(&[todo("m_note", "Wren", "Draft the release note")]);
    let mut teammate = s.ledger.as_ref().unwrap().header.clone();
    teammate.id = "tm_wren".to_owned();
    teammate.name = "Wren".to_owned();
    s.teammates.push(teammate);
    s.demo = true;
    s.recent.push(ConversationRow {
        id: "m_note".into(), title: "Draft the release note".into(), teammate: "Wren".into(),
        started_by: "voice".into(), state: "completed".into(), updated: String::new(),
    });
    s
}

#[test]
fn the_handed_task_opens_its_exact_conversation_and_not_one_substituted_before_redraw() {
    fn drawn_handoff() -> Runtime<State> {
        let mut rt = Runtime::new(opening_fixture(), |s, _| {
            // A real Open detaches the old ledger and goes to the selected conversation.
            s.ledger.as_ref().map_or_else(col, |pane| {
                crate::messages::message_column(&pane.items, "Ada", &Palette::new(true), s)
            })
        }, (960.0, 1800.0), Env::new(true, 1.0));
        settle(&mut rt);
        rt
    }
    let id = "call-todo-open-m_note";

    let mut stale = drawn_handoff();
    let (x, y) = stale.find(id).expect("the original Open is drawn");
    assert_eq!(element(&stale, id).label.as_deref(), Some("Open Wren’s conversation: Draft the release note"));
    stale.pointer_move(x, y);
    stale.pointer_down(x, y);
    assert!(stale.pressing());
    stale.state.calls.saved[0]["handed"][0]["missionId"] = json!("m_other");
    assert!(stale.find(id).is_some(), "the visible control still belongs to the old frame");
    stale.pointer_up(x, y);
    stale.frame(0.0);
    assert!(stale.state.ledger.is_some(), "a stale press must leave the current conversation on screen");
    assert!(stale.state.conversations.get("tm_wren").and_then(|one| one.conversation_id.as_ref()).is_none());

    let mut already_here = drawn_handoff();
    let (x, y) = already_here.find(id).expect("Open is drawn before the turn appears here");
    already_here.pointer_move(x, y);
    already_here.pointer_down(x, y);
    already_here.state.ledger.as_mut().unwrap().snapshot.turn_metas.push(ledger::Metadata {
        mission_id: "m_note".to_owned(), ..Default::default()
    });
    already_here.pointer_up(x, y);
    already_here.frame(0.0);
    assert!(already_here.state.ledger.is_some(), "the turn now here must not leave the current thread");

    let mut current = drawn_handoff();
    click(&mut current, id);
    assert_eq!(current.state.conversations["tm_wren"].conversation_id.as_deref(), Some("m_note"));
}

// Thread regression only: Electron’s visible live Home handoff strip is separate (VoiceCall.tsx:354).
#[test]
fn the_live_call_offers_no_handed_task_navigation() {
    let mut call = saved_call();
    call["handed"] = json!([todo("mis_note", "Wren", "Draft the release note")]);
    let rt = atlas_fixture(true, call);
    assert!(rt.find("call-todo-open-mis_note").is_none());
    assert!(!words(&rt).contains("From the call"));
}

#[test]
fn the_task_keeps_the_full_hover_words_and_working_has_the_css_blue_pill() {
    let task = "Read the changelog and draft the release note with the changes from all five reviewed worktrees.";
    let mut s = with_todos(&[todo("m_note", "Wren", task)]);
    s.recent.push(ConversationRow {
        id: "m_note".into(), title: "Release notes".into(), teammate: "Wren".into(),
        started_by: "voice".into(), state: "running".into(), updated: String::new(),
    });
    let rt = thread(s);
    let task_el = element(&rt, "call-task-m_note");
    let status = element(&rt, "call-status-m_note");
    assert_eq!(task_el.help.as_deref(), Some(task));
    assert!(rule(".lc-calltodo__task").contains("text-overflow: ellipsis"));
    assert_eq!(status.radius, px(".lc-status", "border-radius"));
    assert_eq!(status.fill, Look::new(true).c("blue-tint"));
    assert_eq!(status.border, Look::new(true).c("blue-border"));
    assert!(status.rect[0] > task_el.rect[0], "the status is its own column");
}
