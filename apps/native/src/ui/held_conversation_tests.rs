//! a-held-conversation-says-so-where-it-was-pressed.test.tsx (3 cases, main 3dd0bca): the other Locust app is running
//! this conversation, so the start is refused with `session_lock::held_by`'s words (Electron's SESSION_HELD). Nothing
//! starts and nothing is queued; the refusal is said where the person pressed. The composer gets its words back with
//! the line (App.tsx:6010-6019 `startRefusal`); a decision card, whose words were never in the box, keeps its options
//! and says why on that card only (App.tsx:10700-10705, DecisionCard.tsx:143-147).
//!
//! Each case presses the real card or the real composer send, through `main.rs`'s `send` and `poll`, against an
//! engine that refuses every start as held. `engine_api::install` chooses the engine for the whole process, so each
//! case runs in a process of its own (as stop_press_ui_tests.rs does).
use super::*;
use rune::{Env, Runtime};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const ASK: &str = "<locust-ask>\nWhich file is right?\n- Keep notes.md :: the newer one\n- Keep NOTES.txt\n</locust-ask>";
/// The card's line for the Rust app's own words (the Electron test's `line`, with this app's holder named).
const ON_THE_CARD: &str =
    "Not sent: Locust is running this conversation right now. Choose again once it finishes there.";
const IN_THE_BOX: &str = "Not sent: Locust is running this conversation right now. Your message is back in the box.";

/// An engine whose every start finds the conversation held by the Electron app (native.rs `Start::Refused`).
#[derive(Default)]
struct HeldElsewhere {
    prompts: Mutex<Vec<String>>,
}

impl locust_core::engine_api::EngineApi for HeldElsewhere {
    fn presentation_snapshot(&self) -> Option<std::sync::Arc<locust_core::engine_api::PresentationReads>> {
        Some(locust_core::engine_api::PresentationReads::from_local(self))
    }
    fn send(&self, job: native::Send, _: native::Origin) -> Result<Started, String> {
        self.prompts.lock().unwrap().push(job.prompt);
        Err(locust_core::session_lock::held_by(locust_core::session_lock::App::Electron).into())
    }
    fn stop(&self, _: &str) -> Result<String, String> { unreachable!() }
    fn owns(&self, _: &str) -> bool { false }
    fn running(&self) -> Vec<String> { Vec::new() }
    fn waiting(&self) -> Vec<locust_core::approval::Request> { Vec::new() }
    fn decide(&self, _: &str, _: locust_core::approval::Decision, _: Option<String>) -> Result<(), String> { unreachable!() }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { unreachable!() }
    fn save_rule_and_decide(&self, _: &locust_core::approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { unreachable!() }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { Vec::new() }
}

const CHILD: &str = "LOCUST_HELD_CONVERSATION_CHILD";

/// Runs `test` in a process of its own and says so; false in that process, where the case itself runs.
fn ran_in_its_own_process(test: &str) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return false;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
    true
}

fn held_engine() -> Arc<HeldElsewhere> {
    let engine = Arc::new(HeldElsewhere::default());
    locust_core::engine_api::install(engine.clone()).unwrap();
    engine
}

struct Folder(std::path::PathBuf);
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn teammate(id: &str, name: &str) -> Teammate {
    Teammate {
        id: id.into(), name: name.into(), role: "Custom".into(), account: None, model: None,
        runtime: Some("claude".into()), runs_in: "ask".into(), folder: Some("/held-unused".into()), busy: false,
    }
}

/// Wren asked a question and the turn ended; on the native engine, with a data folder of its own for the queue.
fn asked() -> (Folder, State) {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("locust-held-pressed-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let mut s = State::default();
    s.engine = Some(Kind::Native);
    s.data = Some(crate::store::Store::new(root.join("native"), root.join("electron")).unwrap());
    s.teammates.push(teammate("tm", "Wren"));
    s.selected = 0;
    s.conversations.insert("tm".into(), Conversation {
        conversation_id: None,
        turns: vec![("You".into(), "Which one?".into()), ("Wren".into(), ASK.into())],
    });
    (Folder(root), s)
}

fn thread(s: &State, _: &mut Cx<State>) -> El {
    crate::messages::message_column(&[], "Wren", &Palette::new(true), s)
}

fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, thread, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

/// The refused start lands and the window polls it, as `main.rs`'s `poll` does every frame.
fn lands(rt: &mut Runtime<State>) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while rt.state.sending.is_pending() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!rt.state.sending.is_pending(), "the refusal did not land");
    rt.update(|s, tx| {
        crate::poll(s, 0.0, tx);
    });
    rt.frame(0.02);
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

fn refusal(rt: &Runtime<State>) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("decision-refusal"))
}

// case: says on the decision card why the choice was not sent, and keeps every option pressable
#[test]
fn says_on_the_decision_card_why_the_choice_was_not_sent_and_keeps_every_option_pressable() {
    if ran_in_its_own_process(concat!(module_path!(), "::says_on_the_decision_card_why_the_choice_was_not_sent_and_keeps_every_option_pressable")) {
        return;
    }
    let engine = held_engine();
    let (_folder, s) = asked();
    let mut rt = window(s);
    // No refusal, no alert (the Electron case's `card()`).
    assert!(refusal(&rt).is_none());
    assert!(!rt.elements().iter().any(|e| e.role == "alert"));

    press(&mut rt, "decision-option-1");
    lands(&mut rt);
    assert_eq!(*engine.prompts.lock().unwrap(), ["Keep notes.md (the newer one). Continue with that."]);
    let line = refusal(&rt).expect("the card says why");
    assert_eq!(line.text.as_deref(), Some(ON_THE_CARD));
    assert_eq!(line.role, "alert");
    // shell.css:1665 `.lc-resume__refusal`: `--lc-red-text`.
    assert_eq!(line.text_color, Some(crate::look::controls::Look::new(true).c("red-text")));
    // The card's words were never in the box, so none go back there, and the box says nothing of it.
    assert!(rt.state.draft.text.is_empty(), "{:?}", rt.state.draft.text);
    assert!(rt.state.composer_note.is_none(), "{:?}", rt.state.composer_note);
    // Every option is still there and still pressable: nothing disables them but a running turn.
    let els = rt.elements();
    for key in ["decision-option-1", "decision-option-2"] {
        let option = els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}"));
        assert!(option.role == "button" && option.focusable && !option.inert, "{key}");
    }
    press(&mut rt, "decision-option-2");
    lands(&mut rt);
    assert_eq!(engine.prompts.lock().unwrap().len(), 2, "the second option was pressed and tried");
    assert_eq!(refusal(&rt).and_then(|e| e.text).as_deref(), Some(ON_THE_CARD));
}

// case: gives the composer its words back and queues nothing
#[test]
fn gives_the_composer_its_words_back_and_queues_nothing() {
    if ran_in_its_own_process(concat!(module_path!(), "::gives_the_composer_its_words_back_and_queues_nothing")) {
        return;
    }
    let engine = held_engine();
    let (_folder, s) = asked();
    let mut rt = window(s);
    // Typed in the box and sent.
    rt.update(|s, tx| {
        s.draft.replace_text("Keep the newer one");
        submit_composer(s, tx, false);
    });
    assert!(rt.state.flight.is_some(), "the box's send went");
    lands(&mut rt);
    assert_eq!(*engine.prompts.lock().unwrap(), ["Keep the newer one"]);
    assert_eq!(rt.state.draft.text, "Keep the newer one");
    assert_eq!(rt.state.composer_note.as_deref(), Some(IN_THE_BOX));
    assert!(rt.state.queue_rows.is_empty() && rt.state.queue_in_flight.is_none(), "nothing is queued");
    assert!(rt.state.flight.is_none());
    // Said in the box, not on the card.
    assert!(refusal(&rt).is_none());

    // A message the queue sent, refused as held: never back in line as a busy one would be (App.tsx's SESSION_HELD
    // branch comes before RUN_ALREADY_ACTIVE's requeue), but back in the box with the line.
    rt.update(|s, _| {
        s.draft.clear();
        s.composer_note = None;
        s.status_tone = StatusTone::Muted;
        let key = queue_key_now(s).expect("a conversation on screen");
        s.queue_rows.push(composer::QueuedRow {
            id: "q_held".into(), key, text: "Then run the tests".into(), origin: composer::Origin::Person,
            attachments: Vec::new(), issue: None, restored: false, held: None, retry_at: None, wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
        });
    });
    rt.update(|s, tx| drain_queue_after_turn(s, tx));
    assert!(rt.state.queue_in_flight.is_some(), "the queue sent its row");
    lands(&mut rt);
    assert_eq!(engine.prompts.lock().unwrap().last().map(String::as_str), Some("Then run the tests"));
    assert!(rt.state.queue_rows.is_empty(), "{:?}", rt.state.queue_rows.iter().map(|r| &r.text).collect::<Vec<_>>());
    assert!(rt.state.queue_in_flight.is_none());
    assert_eq!(rt.state.draft.text, "Then run the tests");
    assert_eq!(rt.state.composer_note.as_deref(), Some(IN_THE_BOX));
}

// case: a decision press clears the last refusal before it starts, and shows a new one on its own card only
#[test]
fn a_decision_press_clears_the_last_refusal_before_it_starts_and_shows_a_new_one_on_its_own_card_only() {
    if ran_in_its_own_process(concat!(
        module_path!(),
        "::a_decision_press_clears_the_last_refusal_before_it_starts_and_shows_a_new_one_on_its_own_card_only"
    )) {
        return;
    }
    let engine = held_engine();
    let (_folder, mut s) = asked();
    // Sol asked the same question in a conversation of their own.
    s.teammates.push(teammate("other", "Sol"));
    s.conversations.insert("other".into(), Conversation {
        conversation_id: None,
        turns: vec![("You".into(), "Which one?".into()), ("Sol".into(), ASK.into())],
    });
    let mut rt = window(s);
    press(&mut rt, "decision-option-1");
    lands(&mut rt);
    assert_eq!(refusal(&rt).and_then(|e| e.text).as_deref(), Some(ON_THE_CARD));

    // Its own card only: Sol's card asks the same and says nothing of Wren's refusal.
    // Switching as a person does (main.rs select_teammate): it leaves Wren's open conversation pane.
    rt.update(|s, tx| select_teammate(s, "other", tx));
    rt.frame(0.04);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Sol needs a decision to continue")));
    assert!(refusal(&rt).is_none(), "Wren's refusal is not Sol's");
    rt.update(|s, tx| select_teammate(s, "tm", tx));
    rt.frame(0.06);
    assert_eq!(refusal(&rt).and_then(|e| e.text).as_deref(), Some(ON_THE_CARD), "still on Wren's card");

    // The next press clears it before it starts: this one never leaves (the box cannot start this route), and the
    // old refusal is gone with nothing new on the card.
    rt.state.route_can_run = false;
    press(&mut rt, "decision-option-2");
    assert_eq!(engine.prompts.lock().unwrap().len(), 1, "nothing was started");
    assert!(rt.state.flight.is_none());
    assert!(refusal(&rt).is_none(), "the last refusal is cleared before the press starts");

    // A press that is refused again says so anew, on Wren's card, and still not on Sol's.
    rt.state.route_can_run = true;
    rt.state.draft.clear();
    rt.state.composer_note = None;
    press(&mut rt, "decision-option-2");
    lands(&mut rt);
    assert_eq!(engine.prompts.lock().unwrap().last().map(String::as_str), Some("Keep NOTES.txt. Continue with that."));
    assert_eq!(refusal(&rt).and_then(|e| e.text).as_deref(), Some(ON_THE_CARD));
    rt.update(|s, tx| select_teammate(s, "other", tx));
    rt.frame(0.08);
    assert!(refusal(&rt).is_none());
}
