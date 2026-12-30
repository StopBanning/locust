//! a-decision-is-answered-by-number.test.tsx (4 cases): a decision card numbers its options with the keys that choose
//! them; number keys answer only off a text field, and a typed letter goes to the chat box; no option looks chosen
//! before anyone chooses; each number is drawn as a key, and the card is raised as a pending card, never amber.
use super::*;

const ASK: &str = "<locust-ask>\nWhich file is right?\n- Keep notes.md :: the newer one\n- Keep NOTES.txt\n</locust-ask>";

fn asked() -> State {
    let mut s = State::default();
    s.teammates.push(crate::Teammate { id: "tm".into(), name: "Wren".into(), role: "Custom".into(), model: None, runtime: Some("claude".into()), folder: Some("C:/work".into()), runs_in: "ask".into(), account: None, busy: false });
    s.selected = 0;
    s.conversations.insert("tm".into(), Conversation { conversation_id: None, turns: vec![("You".into(), "Which one?".into()), ("Wren".into(), ASK.into())] });
    s
}

fn drawn(s: State) -> Vec<rune::ElementInfo> {
    let mut rt = rune::Runtime::new(s, |s, _| col().w(700.0).child(card(s, &Palette::new(true)).expect("a decision card")), (800.0, 600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements()
}

fn key(text: &str) -> KeyEvent {
    KeyEvent { key: Key::Text(text.into()), mods: Default::default() }
}

// case: numbers its options with the keys that choose them
#[test]
fn numbers_its_options_with_the_keys_that_choose_them() {
    let els = drawn(asked());
    let at = |t: &str| els.iter().position(|e| e.text.as_deref() == Some(t)).unwrap_or_else(|| panic!("{t}"));
    assert!(at("1") < at("Keep notes.md") && at("Keep notes.md") < at("2") && at("2") < at("Keep NOTES.txt"));
    for n in ["1", "2"] {
        assert!(els.iter().any(|e| e.key.as_deref() == Some(&format!("decision-option-{n}")) && e.role == "button"));
    }
}

/// Changes, Rooms, Routines and the rest cover the conversation, so its question is not on screen to answer.
#[test]
fn no_key_answers_a_question_behind_another_page() {
    let mut tx = Tx::default();
    for page in [crate::pages::Page::Changes, crate::pages::Page::Rooms, crate::pages::Page::Routines] {
        let mut s = asked();
        crate::pages::show(&mut s, page);
        s.draft.focused = false;
        for pressed in ["1", "k"] {
            assert!(!handle_key(&mut s, &key(pressed), &mut tx), "{pressed}");
        }
        assert!(s.flight.is_none() && s.draft.text.is_empty() && s.composer_note.is_none());
    }
}

// case: takes number keys only off a text field, and hands a typed letter to the chat box
#[test]
fn number_keys_only_off_a_text_field_and_a_letter_goes_to_the_chat_box() {
    let mut tx = Tx::default();
    // A letter, with nothing focused: the chat box takes the focus and the letter.
    let mut s = asked();
    assert!(handle_key(&mut s, &key("k"), &mut tx));
    assert!(s.draft.focused && s.draft.text == "k", "{:?}", s.draft.text);
    // The command palette was used and closed: its field keeps its own mark, and the keys are the card's again.
    let mut s = asked();
    s.palette_query.focused = true;
    assert!(handle_key(&mut s, &key("k"), &mut tx));
    s = asked();
    s.palette_query.focused = true;
    s.palette_open = true;
    assert!(!handle_key(&mut s, &key("k"), &mut tx));
    // A space is not a reply.
    let mut s = asked();
    assert!(!handle_key(&mut s, &key(" "), &mut tx));
    // Typing in the chat box, a number is a number.
    let mut s = asked();
    s.draft.focused = true;
    assert!(!handle_key(&mut s, &key("1"), &mut tx));
    // A key past the options chooses nothing.
    let mut s = asked();
    assert!(!handle_key(&mut s, &key("3"), &mut tx));
    // With a modifier held it is a shortcut, not an answer.
    let mut s = asked();
    assert!(!handle_key(&mut s, &KeyEvent { key: Key::Text("1".into()), mods: rune::Mods { cmd: true, ..Default::default() } }, &mut tx));
    // Off a text field, a number key in range answers the card.
    let mut s = asked();
    s.route_can_run = false;
    assert!(handle_key(&mut s, &key("1"), &mut tx));
    assert_eq!(s.draft.text, "Keep notes.md (the newer one). Continue with that.");
    assert!(s.composer_note.is_some());
}

// case: takes the focus itself, so no option looks chosen before anyone chooses
#[test]
fn no_option_looks_chosen_before_anyone_chooses() {
    let els = drawn(asked());
    let options: Vec<_> = els.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("decision-option-"))).collect();
    assert_eq!(options.len(), 2);
    assert!(options.iter().all(|e| !e.focused));
    assert!(els.iter().any(|e| e.key.as_deref() == Some("decision-card") && e.focused));
}

// case: draws each number as a key, and sits raised but never amber
#[test]
fn each_number_is_a_key_and_the_card_is_raised_never_amber() {
    let mut rt = rune::Runtime::new(asked(), |s, _| col().w(700.0).child(card(s, &Palette::new(true)).expect("a decision card")), (800.0, 600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let els = rt.elements();
    let l = crate::look::controls::Look::new(true);
    let one = els.iter().position(|e| e.text.as_deref() == Some("1")).unwrap();
    let badge = &els[els[one].parent.expect("the key around the number")];
    assert_eq!(badge.fill, l.c("bg-window"));
    let card = els.iter().find(|e| e.key.as_deref() == Some("decision-card")).unwrap();
    assert_eq!(card.fill, l.c("bg-pending"));
    assert_ne!(card.fill, l.c("amber-tint"));
    let shadows = l.t.shadows("shadow-pending");
    assert!(!shadows.is_empty(), "the pending shadow is read from tokens.css");
    assert_eq!(rt.presented_pose("decision-card").expect("decision-card pose").shadows(), shadows.as_slice());
}

// DecisionCard.tsx:56–63,78–85: the card itself takes idle focus, not a choice.
#[test]
fn a_decision_arriving_over_an_empty_composer_takes_focus_and_answers_or_returns_typing() {
    for text in ["2", "k"] {
        let mut s = asked();
        s.browser.initialized = true;
        s.route_can_run = false; // Real send path, but this fixture cannot start an agent.
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
        s.conversations.get_mut("tm").unwrap().turns.pop();
        let mut rt = rune::Runtime::new(s, crate::view, (1200., 1200.), rune::Env::new(true, 1.));
        rt.on_key = Some(crate::on_key);
        rt.frame(0.0);
        let (x,y) = rt.find("composer").expect("the message box");
        rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.016);
        assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("composer")));
        rt.update(|s, _| s.conversations.get_mut("tm").unwrap().turns.push(("Wren".into(), ASK.into())));
        rt.frame(0.016);
        assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("decision-card")), "the actual card holds focus");
        assert!(!rt.elements().iter().any(|e| e.focused && e.key.as_deref().is_some_and(|k| k.starts_with("decision-option-"))));
        rt.key(key(text)); rt.frame(0.016);
        if text == "2" {
            assert_eq!(rt.state.draft.text, "Keep NOTES.txt. Continue with that.");
            assert!(rt.state.composer_note.is_some(), "the real composer route guard was reached");
        } else {
            assert_eq!(rt.state.draft.text, "k");
            assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("composer")));
            rt.key(key("2")); rt.frame(0.016);
            assert_eq!(rt.state.draft.text, "k2", "ordinary typing stays in the message box");
        }
    }
}

#[test]
fn a_decision_does_not_take_the_message_box_when_a_reply_is_being_written() {
    let mut s = asked();
    s.browser.initialized = true;
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.conversations.get_mut("tm").unwrap().turns.pop();
    let mut rt = rune::Runtime::new(s, crate::view, (1200., 1200.), rune::Env::new(true, 1.));
    rt.on_key = Some(crate::on_key);
    rt.frame(0.0);
    let (x,y) = rt.find("composer").expect("the message box");
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.016);
    rt.key(key("My reply")); rt.frame(0.016);
    rt.update(|s, _| s.conversations.get_mut("tm").unwrap().turns.push(("Wren".into(), ASK.into())));
    rt.frame(0.016);
    assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("composer")));
    rt.key(key("2")); rt.frame(0.016);
    assert_eq!(rt.state.draft.text, "My reply2");
}

// DecisionCard.tsx:56–63,78–85 and App.tsx:10700–10704: the number
// follows the same reply path as pressing the option, to its own mission.
#[test]
fn a_number_sends_the_decision_reply_to_the_same_conversation_once() {
    use locust_core::{
        approval::{Decision, Request}, approval_rules::RuleEffect, engine_api::EngineApi,
        native::{Origin, Send}, engine::Started,
    };
    use std::{sync::{Arc, mpsc}, time::Duration};
    const CHILD: &str = "LOCUST_TEST_DECISION_ANSWER_CHILD";
    const ANCHOR: &str = "decision_anchor";
    const ANSWER: &str = "Keep NOTES.txt. Continue with that.";
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    if std::env::var_os(CHILD).is_none() {
        // Installing the fake host is process-wide, and the decision's
        // continuation must never read the person's history or credentials.
        let temp = Temp(std::env::temp_dir().join(format!(
            "locust-decision-answer-{}-{}", std::process::id(), locust_core::invariants::unique_nanos(),
        )));
        std::fs::create_dir_all(&temp.0).unwrap();
        let name = concat!(module_path!(), "::a_number_sends_the_decision_reply_to_the_same_conversation_once");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, "1").env("LOCUST_NATIVE_DATA", &temp.0)
            .env_remove("LOCUST_ELECTRON_DATA").output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }
    struct Capture(mpsc::Sender<Send>, std::sync::Mutex<mpsc::Receiver<()>>);
    impl EngineApi for Capture {
        fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
            Some(locust_core::engine_api::PresentationReads::from_local(self))
        }
        fn send(&self, job: Send, _: Origin) -> Result<Started, String> {
            self.0.send(job).unwrap();
            self.1.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            Ok(Started { conversation_id: ANCHOR.into(), mode: "ask".into(), turn: Some("decision_reply".into()) })
        }
        fn stop(&self, _: &str) -> Result<String, String> { unreachable!() }
        fn owns(&self, _: &str) -> bool { false }
        fn running(&self) -> Vec<String> { vec![] }
        fn waiting(&self) -> Vec<Request> { vec![] }
        fn decide(&self, _: &str, _: Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
        fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
        fn save_rule_and_decide(&self, _: &Request, _: RuleEffect) -> Result<(), String> { unreachable!() }
        fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
        fn shut_down(&self) {}
        fn wait_for_shutdown(&self) {}
        fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
    }
    let (sent, received) = mpsc::channel();
    let (release, held) = mpsc::channel();
    locust_core::engine_api::install(Arc::new(Capture(sent, std::sync::Mutex::new(held)))).unwrap();
    let store = locust_core::store::Store::local().unwrap();
    let folder = store.root().join("fixture");
    std::fs::create_dir_all(&folder).unwrap();
    let mut s = asked();
    s.engine = Some(Kind::Native);
    s.browser.initialized = true;
    s.demo = false;
    s.data = Some(store.clone());
    s.teammates[0].folder = Some(folder.canonicalize().unwrap().to_string_lossy().into_owned());
    s.conversations.get_mut("tm").unwrap().conversation_id = Some(ANCHOR.into());
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.conversations.get_mut("tm").unwrap().turns.pop();
    let mut rt = rune::Runtime::new(s, crate::view, (1200., 1200.), rune::Env::new(true, 1.));
    rt.on_key = Some(crate::on_key);
    rt.frame(0.);
    let (x,y) = rt.find("composer").expect("the reply box");
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.016);
    rt.update(|s, _| s.conversations.get_mut("tm").unwrap().turns.push(("Wren".into(), ASK.into())));
    rt.frame(0.016);
    assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("decision-card")));
    rt.key(key("2")); rt.frame(0.016);
    let job = received.recv_timeout(Duration::from_secs(30)).expect("the numbered answer reached the real engine Send boundary");
    assert_eq!(job.conversation.as_deref(), Some(ANCHOR));
    assert_eq!(job.teammate.id, "tm");
    assert_eq!(job.prompt, ANSWER);
    assert!(rt.state.draft.text.is_empty());
    assert!(rt.state.decision_press.is_some(), "the real send records the decision it answers");
    // Repeated key while the send is in flight cannot dispatch a second answer.
    rt.key(key("2")); rt.frame(0.016);
    assert!(rt.state.sending.is_pending());
    assert!(received.try_recv().is_err(), "only one choice is dispatched");
    release.send(()).unwrap();
}

/// The letter that goes to the chat box takes the keyboard with it, so the next one lands there too.
#[test]
fn a_typed_letter_puts_the_cursor_in_the_chat_box() {
    let mut rt = rune::Runtime::new(asked(), |s, _| col().w(700.0)
        .child(card(s, &Palette::new(true)).expect("a decision card"))
        .child(el().key("composer").size(200.0, 30.0).focusable(true)), (800.0, 600.0), rune::Env::new(true, 1.0));
    rt.on_key = Some(|s, event, tx| handle_key(s, event, tx));
    rt.frame(0.0);
    rt.key(key("k"));
    for _ in 0..3 { rt.frame(0.016); }
    assert_eq!(rt.state.draft.text, "k");
    assert_eq!(rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).as_deref(), Some("composer"));
}
