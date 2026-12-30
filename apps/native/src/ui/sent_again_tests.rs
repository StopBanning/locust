//! `an-ended-run-offers-the-way-on.test.tsx`, drawn: the stopped card and Send again under the newest turn, the stopped
//! copy that gives way to the one sent again, the note under a kept one, the fresh-session note, and Continue on a run
//! the provider dropped. The logic's own cases are in core/src/sent_again_tests.rs.
use super::*;
use serde_json::{json, Value};

/// One turn: the person's words, then what the runtime recorded, read by the ledger's own reader.
fn turn(prompt: &str, adapter: &str, events: &[(&str, Value)]) -> Vec<ledger::Item> {
    let records: Vec<Value> = events
        .iter()
        .enumerate()
        .map(|(n, (kind, payload))| json!({ "event": { "id": format!("evt_{n}"), "runId": "run_1", "missionId": "m", "sequence": n + 1,
            "occurredAt": "2026-09-29T12:00:00.000Z", "sourceAdapter": adapter, "type": kind, "payload": payload } }))
        .collect();
    let mut transcript = ledger::Transcript::default();
    transcript.apply(records);
    std::iter::once(ledger::Item::User(prompt.into())).chain(transcript.items).collect()
}
fn stopped(prompt: &str, adapter: &str, before: &[(&str, Value)]) -> Vec<ledger::Item> {
    let mut events = vec![("run.started", json!({}))];
    events.extend(before.iter().cloned());
    events.push(("run.cancelled", json!({})));
    turn(prompt, adapter, &events)
}
fn said(prompt: &str, words: &str) -> Vec<ledger::Item> {
    turn(prompt, "claude", &[("run.started", json!({})), ("message.delta", json!({ "itemId": "m1", "text": words, "final": true })), ("run.completed", json!({}))])
}
fn read_tool() -> Vec<(&'static str, Value)> {
    vec![
        ("tool.started", json!({ "itemId": "c1", "toolKind": "file_read", "name": "Read", "command": "a.txt" })),
        ("tool.completed", json!({ "itemId": "c1", "toolKind": "file_read", "name": "Read", "command": "a.txt", "exitCode": 0 })),
    ]
}

struct Drawn {
    texts: Vec<String>,
    keys: Vec<String>,
}
impl Drawn {
    fn has(&self, words: &str) -> bool {
        self.texts.iter().any(|t| t.contains(words))
    }
    fn count(&self, words: &str) -> usize {
        self.texts.iter().filter(|t| t.contains(words)).count()
    }
    fn key(&self, key: &str) -> bool {
        self.keys.iter().any(|k| k == key)
    }
}

/// The thread drawn in a window: `turns` in order, on `runtime`, the newest one `cold` if so.
fn draw(turns: &[Vec<ledger::Item>], runtime: &str, cold: bool, busy_continue: bool) -> (Box<rune::Runtime<State>>, Drawn) {
    draw_with(turns, runtime, cold, busy_continue, |_| {})
}

/// The whole conversation view, as the person sees it: the failure card's offers stand under the thread there.
fn draw_whole(turns: &[Vec<ledger::Item>], runtime: &str, tweak: impl FnOnce(&mut State)) -> (Box<rune::Runtime<State>>, Drawn) {
    let (rt, _) = draw_with(turns, runtime, false, false, tweak);
    let mut rt = Box::new(rune::Runtime::new(rt.state, |s, _| crate::thread_view::thread_view(s, &Palette::new(true)), (1200.0, 3000.0), rune::Env::new(true, 1.0)));
    rt.frame(0.0);
    rt.frame(0.05);
    let d = drawn(&rt);
    (rt, d)
}

fn drawn(rt: &rune::Runtime<State>) -> Drawn {
    let els = rt.elements();
    Drawn { texts: els.iter().filter_map(|e| e.text.clone()).collect(), keys: els.iter().filter_map(|e| e.key.clone()).collect() }
}

fn draw_with(turns: &[Vec<ledger::Item>], runtime: &str, cold: bool, busy_continue: bool, tweak: impl FnOnce(&mut State)) -> (Box<rune::Runtime<State>>, Drawn) {
    let items: Vec<ledger::Item> = turns.concat();
    let metas: Vec<ledger::Metadata> = turns
        .iter()
        .enumerate()
        .map(|(n, t)| ledger::Metadata {
            mission_id: format!("m_{n}"),
            prompt: match &t[0] { ledger::Item::User(words) => words.clone(), _ => String::new() },
            ..Default::default()
        })
        .collect();
    let tip = metas.last().map(|m| m.mission_id.clone()).unwrap_or_default();
    let mut s = State::default();
    s.ledger = Some(LedgerPane {
        cold_tip: cold.then(|| (tip.clone(), true)),
        header: Teammate { id: "tm_codec".into(), name: "Codec".into(), role: "Engineer".into(), runtime: Some(runtime.into()), model: None, account: None, busy: false, runs_in: "local".into(), folder: None },
        conversation: Conversation { conversation_id: Some("c_1".into()), turns: Vec::new() },
        items,
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot { running: false, tip, turn_metas: metas, busy_continue, ..Default::default() },
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    tweak(&mut s);
    // The window's whole state lives on the heap: a test's thread has 2 MB.
    let mut rt = Box::new(rune::Runtime::new(
        s,
        |s, _| col().w_full().child(message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s)).children(crate::busy_continue::view(s, &Palette::new(true), 720.0)),
        (800.0, 3000.0),
        rune::Env::new(true, 1.0),
    ));
    rt.frame(0.0);
    rt.frame(0.05);
    let d = drawn(&rt);
    (rt, d)
}

// case: offers Send again
#[test]
fn offers_send_again() {
    let (_, d) = draw(&[stopped("Summarize the turns", "claude", &[])], "claude", false, false);
    assert!(d.has("Stopped before it used any tools"), "{:?}", d.texts);
    assert!(d.has("Send again") && d.key("send-again-button"), "{:?}", d.texts);
    assert!(d.has("No tool had run, so sending it again cannot repeat anything."), "{:?}", d.texts);
    // The press sends the same words again; what is in the box stays.
    let (mut rt, _) = draw_with(&[stopped("Summarize the turns", "claude", &[])], "claude", false, false, |s| s.draft.replace_text("half a thought"));
    press(&mut rt, "send-again-button");
    let flight = rt.state.flight.as_ref().expect("Send again sent nothing");
    assert_eq!((flight.teammate_id.as_str(), flight.conversation_id.as_deref(), flight.message.as_deref()), ("tm_codec", Some("c_1"), Some("Summarize the turns")));
    assert_eq!(rt.state.draft.text, "half a thought");
}

// App.tsx:10742-10750 starts the run's own prompt, with nothing from the box.
#[test]
fn sends_the_whole_prompt_again_and_leaves_the_boxs_files_and_notes() {
    let whole = "Summarize the turns, then list every file each of them changed.";
    let note = locust_core::diff_notes::DiffNote {
        key: "app.ts:add::1".into(), path: "app.ts".into(), line: Some(1), kind: '+', code: String::new(), text: "Read it.".into(),
    };
    let (mut rt, _) = draw_with(&[stopped("Summarize the turns", "claude", &[])], "claude", false, false, |s| {
        s.ledger.as_mut().unwrap().snapshot.turn_metas[0].prompt = whole.into();
        s.draft.replace_text("half a thought");
        s.attached = vec!["mine.md".into()];
        s.diff_notes.waiting = vec![note.clone()];
    });
    press(&mut rt, "send-again-button");
    let flight = rt.state.flight.as_ref().expect("Send again sent nothing");
    assert_eq!(flight.message.as_deref(), Some(whole));
    assert_eq!(rt.state.draft.text, "half a thought");
    assert_eq!(rt.state.attached, ["mine.md"]);
    assert_eq!(rt.state.diff_notes.waiting, [note]);
}

#[test]
fn job253_send_again_sends_only_the_stopped_turn_not_the_next_drafts_files() {
    let (mut rt, _) = draw_with(&[stopped("Summarize the turns", "claude", &[])], "claude", false, false, |s| {
        s.draft.replace_text("A different thought");
        s.attached = vec!["next-draft-only.txt".into()];
        s.test_send = Some(std::sync::Arc::new(|_, _| Err("Synthetic refusal".into())));
    });
    press(&mut rt, "send-again-button");
    let flight = rt.state.flight.as_ref().expect("Send again offered no admission");
    assert_eq!(flight.message.as_deref(), Some("Summarize the turns"),
        "Send again is not Send on the unrelated draft's attached files");
    assert_eq!(rt.state.draft.text, "A different thought");
    assert_eq!(rt.state.attached, vec!["next-draft-only.txt".to_owned()]);
}

#[test]
fn job254_send_again_retains_its_original_attachment_and_the_next_message() {
    let original = locust_core::attachments::with_attachments("Read the report", &["original.txt".into()]);
    let (mut rt, _) = draw_with(&[stopped(&original, "claude", &[])], "claude", false, false, |s| {
        s.draft.replace_text("Different message");
        s.attached = vec!["next.txt".into()];
        s.test_send = Some(std::sync::Arc::new(|_, _| Err("Synthetic refusal".into())));
    });
    press(&mut rt, "send-again-button");
    assert_eq!(rt.state.flight.as_ref().unwrap().message.as_deref(), Some(original.as_str()));
    assert_eq!(rt.state.attached, ["next.txt"]);
    // The failed explicit card send is still represented by its own card;
    // the composer cannot restore over unrelated words/files.
    assert!(crate::composer_wiring::requeued_after_busy(&mut rt.state, "Synthetic refusal"));
    assert_eq!(rt.state.draft.text,"Different message");
    assert_eq!(rt.state.attached,["next.txt"]);
}

#[test]
fn job254_send_again_held_refusal_does_not_say_the_separate_draft_was_returned() {
    let (mut rt, _) = draw_with(&[stopped("Old words", "claude", &[])], "claude", false, false, |s| {
        s.draft.replace_text("New words");
        s.attached = vec!["next.txt".into()];
        let why = locust_core::session_lock::held_by(locust_core::session_lock::App::Electron);
        s.test_send = Some(std::sync::Arc::new(move |_, _| Err(why.into())));
    });
    press(&mut rt, "send-again-button");
    assert!(rt.state.flight.is_some());
    let why = locust_core::session_lock::held_by(locust_core::session_lock::App::Electron);
    assert!(crate::composer_wiring::requeued_after_busy(&mut rt.state, why));
    assert_eq!(rt.state.draft.text, "New words");
    assert_eq!(rt.state.attached, ["next.txt"]);
    assert!(!rt.state.composer_note.as_deref().is_some_and(|note| note.contains("back in the box")));
}

// case: on OpenCode, which reports a tool only once it finishes, does not promise nothing ran (Sol, 0.532)
#[test]
fn on_opencode_which_reports_a_tool_only_once_it_finishes_does_not_promise_nothing_ran() {
    let (_, d) = draw(&[stopped("Summarize the turns", "opencode", &[])], "opencode", false, false);
    assert!(!d.has("Stopped before it used any tools"), "{:?}", d.texts);
    assert!(!d.has("cannot repeat anything"), "{:?}", d.texts);
    assert!(d.has("An unreported OpenCode command may have been running when stopped."), "{:?}", d.texts);
    // Said once: the card says to check the folder; the Send again line does not say it again (0.696).
    assert_eq!(d.count("check the folder"), 1, "{:?}", d.texts);
    assert!(!d.has("Look at the folder before sending it again"), "{:?}", d.texts);
    assert!(d.key("send-again-button"), "{:?}", d.texts);
}

// case: on OpenCode with something finished, never says no tool call was open (0.536 drive)
#[test]
fn on_opencode_with_something_finished_never_says_no_tool_call_was_open() {
    let (_, d) = draw(&[stopped("Summarize the turns", "opencode", &read_tool())], "opencode", false, false);
    assert!(!d.has("No tool call was open"), "{:?}", d.texts);
    assert!(d.has("An unreported OpenCode command may have been running when stopped."), "{:?}", d.texts);
}

// case: does not, when a tool had run
#[test]
fn does_not_when_a_tool_had_run() {
    let (_, d) = draw(&[stopped("Summarize the turns", "claude", &read_tool())], "claude", false, false);
    assert!(d.has("This run was stopped"), "{:?}", d.texts);
    assert!(!d.has("Stopped before it used any tools"), "{:?}", d.texts);
    assert!(!d.has("Send again"), "{:?}", d.texts);
}

// case: does not, when the run was not stopped
#[test]
fn does_not_when_the_run_was_not_stopped() {
    let (_, d) = draw(&[said("Summarize the turns", "Two turns.")], "claude", false, false);
    assert!(!d.has("Send again"), "{:?}", d.texts);
}

// case: says nothing of undoing changes that were never made (0.496)
#[test]
fn says_nothing_of_undoing_changes_that_were_never_made() {
    let (_, d) = draw(&[stopped("Summarize the turns", "claude", &[])], "claude", false, false);
    assert!(!d.has("undoing a change is yours to do"), "{:?}", d.texts);
    // A run that did something still says it.
    let started = [("tool.started", json!({ "itemId": "c1", "toolKind": "file_read", "name": "Read", "command": "a.txt" }))];
    let (_, d) = draw(&[stopped("Summarize the turns", "claude", &started)], "claude", false, false);
    assert!(d.has("undoing a change is yours to do"), "{:?}", d.texts);
}

// case: draws the message once: the stopped copy gives way to the one sent again
#[test]
fn draws_the_message_once_the_stopped_copy_gives_way_to_the_one_sent_again() {
    let (_, d) = draw(&[stopped("Summarize the turns", "claude", &[]), said("Summarize the turns", "Two turns.")], "claude", false, false);
    assert_eq!(d.count("Summarize the turns"), 1, "{:?}", d.texts);
    // The stopped copy's card went with it.
    assert!(!d.has("Stopped before it used any tools") && !d.has("Stopped before it replied"), "{:?}", d.texts);
    assert!(d.has("Two turns."), "{:?}", d.texts);
}

// case: and says no fresh session began when nothing before it is lost
#[test]
fn and_says_no_fresh_session_began_when_nothing_before_it_is_lost() {
    let (_, d) = draw(&[stopped("Summarize the turns", "claude", &[]), said("Summarize the turns", "Two turns.")], "claude", true, false);
    assert!(!d.has("A fresh session"), "{:?}", d.texts);
    // It still says so when a turn before it is on screen.
    let (_, d) = draw(&[said("Start here", "Started."), stopped("Summarize the turns", "claude", &[]), said("Summarize the turns", "Two turns.")], "claude", true, false);
    assert!(d.has("A fresh session"), "{:?}", d.texts);
}

// case: keeps a stopped turn that said something, or that was followed by other words
#[test]
fn keeps_a_stopped_turn_that_said_something_or_that_was_followed_by_other_words() {
    let spoke = stopped("Summarize the turns", "claude", &[("message.delta", json!({ "itemId": "m1", "text": "Starting", "final": true }))]);
    let (_, d) = draw(&[spoke, said("Summarize the turns", "Two turns.")], "claude", false, false);
    assert_eq!(d.count("Summarize the turns"), 2, "{:?}", d.texts);
    // Kept, it is not the newest turn: Send again is the newest turn's alone.
    assert!(!d.has("Send again"), "{:?}", d.texts);
    let (_, d) = draw(&[stopped("Summarize the turns", "claude", &[]), said("Something else", "Done.")], "claude", false, false);
    assert_eq!(d.count("Summarize the turns"), 1, "{:?}", d.texts);
    assert!(d.has("Something else"), "{:?}", d.texts);
}

// case: says a kept turn that was stopped before it replied was stopped, and only that one
#[test]
fn says_a_kept_turn_that_was_stopped_before_it_replied_was_stopped_and_only_that_one() {
    let (rt, d) = draw(&[stopped("Summarize the turns", "claude", &[]), said("Something else", "Done.")], "claude", false, false);
    let nodes=rt.elements();
    let words=nodes.iter().find(|e|e.text.as_deref()==Some("Stopped before it replied")).unwrap();
    // message_column assigns the enclosing ledger row its stable item key.
    // Measure the actual parent of these specific words, not a replaced key.
    let note=&nodes[words.parent.expect("stopped note has a drawn parent")];
    assert_eq!(note.role,"note");
    assert_eq!(words.text_style.unwrap().size,type_::BODY.size);
    assert!((words.rect[0]-note.rect[0]-12.0).abs()<0.6);
    assert!(note.rect[2]<=640.5);
    assert!(d.has("Stopped before it replied"), "{:?}", d.texts);
    // The kept turn's note is not the newest turn's receipt: no Send again under it.
    assert!(!d.has("Send again"), "{:?}", d.texts);
    let (_, d) = draw(&[stopped("Summarize the turns", "claude", &[]), said("Summarize the turns", "Two turns.")], "claude", false, false);
    assert!(!d.has("Stopped before it replied"), "{:?}", d.texts);
    let spoke = stopped("Summarize the turns", "claude", &[("message.delta", json!({ "itemId": "m1", "text": "Starting", "final": true }))]);
    let (_, d) = draw(&[spoke, said("Something else", "Done.")], "claude", false, false);
    assert!(!d.has("Stopped before it replied"), "{:?}", d.texts);
}

// case: offers Continue on the failure card, saying it was the provider
#[test]
fn offers_continue_on_the_failure_card_saying_it_was_the_provider() {
    let failed = json!({ "type": "run.failed", "payload": { "message": "Selected model is at capacity. Please try a different model." } });
    let offers = locust_core::failure_words::offers_continue([&failed], false);
    let (_, d) = draw(&[said("Summarize the turns", "Working on it.")], "claude", false, offers);
    assert!(d.has("The model's servers were busy: not your account, and nothing you did."), "{:?}", d.texts);
    assert!(d.key("busy-continue-action") && d.has("Continue"), "{:?}", d.texts);
}

// case: offers nothing of the kind without it
#[test]
fn offers_nothing_of_the_kind_without_it() {
    let failed = json!({ "type": "run.failed", "payload": { "message": "Error: ENOENT: no such file" } });
    let offers = locust_core::failure_words::offers_continue([&failed], false);
    let (_, d) = draw(&[said("Summarize the turns", "Working on it.")], "claude", false, offers);
    assert!(!d.has("servers were busy"), "{:?}", d.texts);
}

/// A turn on `runtime`/`model` that ended failed with `payload`, its snapshot read as the ledger reads it.
fn failed_turn(runtime: &str, model: &str, payload: Value, tweak: impl FnOnce(&mut State)) -> (Box<rune::Runtime<State>>, Drawn) {
    let events = [("run.started", json!({})), ("run.failed", payload)];
    let records: Vec<Value> = events.iter().map(|(kind, payload)| json!({ "type": kind, "payload": payload })).collect();
    let (next_model, sign_in) = (locust_core::failure_words::offers_next_model(&records, false), locust_core::failure_words::offers_sign_in(&records, false));
    let (on, runtime, model) = (runtime, runtime.to_owned(), model.to_owned());
    draw_whole(&[turn("Summarize the turns", on, &events)], on, move |s| {
        let pane = s.ledger.as_mut().unwrap();
        pane.snapshot.next_model = next_model;
        pane.snapshot.sign_in = sign_in;
        for meta in &mut pane.snapshot.turn_metas {
            meta.runtime = runtime.clone();
            meta.model = model.clone();
        }
        let models = ["opencode/glm-5.3-flash-free", "opencode/beam-free", "opencode/longcat-2.5-preview-free", "opencode/big-pickle"]
            .map(|id| locust_core::engine::Model { id: id.into(), name: id.into(), efforts: Vec::new() })
            .to_vec();
        s.models.insert("tm_codec".into(), vec![locust_core::engine::Models { teammate: None, runtime: "opencode".into(), model: None, effort: None, models }]);
        tweak(s);
    })
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

const RATE_LIMITED: &str = r#"timestamp=2026-09-29T03:40:47.596Z level=ERROR message="stream error" error.error="AI_APICallError: Rate limit exceeded""#;

// case: offers the next model on the failure card
#[test]
fn offers_the_next_model_on_the_failure_card() {
    let payload = json!({ "kind": "unknown", "message": "OpenCode ended. The runtime reported that it is out of capacity right now.", "process": { "stderr": RATE_LIMITED } });
    let (mut rt, d) = failed_turn("opencode", "opencode/beam-free", payload, |s| {
        s.draft.replace_text("half a thought");
        s.attached = vec!["/made-up/mine.txt".into()];
        let last = s.ledger.as_mut().unwrap().snapshot.turn_metas.last_mut().unwrap();
        last.prompt = locust_core::attachments::with_attachments("Summarize the turns", &["/made-up/table.csv".to_owned()]);
    });
    // Rust's failure card is the error line under the turn (no "The run could not continue" heading): it is drawn.
    assert!(d.has("out of capacity right now"), "{:?}", d.texts);
    assert!(d.has("Switch to Longcat 2.5 Preview Free") && d.key("next-model-action"), "{:?}", d.texts);
    assert!(d.has("puts your message back in the chat box"), "{:?}", d.texts);
    assert!(!d.has("servers were busy"), "{:?}", d.texts);
    // The press moves the teammate's next turn there and puts the words back in the chat box; nothing is sent.
    press(&mut rt, "next-model-action");
    let s = &rt.state;
    assert_eq!(s.picks.get("tm_codec").map(|p| (p.runtime.as_deref(), p.model.as_str())), Some((Some("opencode"), "opencode/longcat-2.5-preview-free")));
    assert_eq!(s.draft.text, "Summarize the turns\n\nhalf a thought", "what was being written is still there, below");
    assert_eq!(s.attached, ["/made-up/mine.txt", "/made-up/table.csv"], "its file comes back as a file, beside the one waiting");
    assert!(s.flight.is_none() && !s.sending.is_pending());
    // A paid model, or one with no other free model listed, offers no next model.
    let paid = json!({ "kind": "unknown", "message": "OpenCode ended.", "process": { "stderr": RATE_LIMITED } });
    let (_, d) = failed_turn("opencode", "opencode/big-pickle", paid, |_| {});
    assert!(!d.key("next-model-action"), "{:?}", d.texts);
    // Not for a failure that is not its limit.
    let (_, d) = failed_turn("opencode", "opencode/beam-free", json!({ "kind": "unknown", "message": "OpenCode ended.", "process": { "stderr": "Error: ENOENT: no such file" } }), |_| {});
    assert!(!d.key("next-model-action") && !d.has("Switch to"), "{:?}", d.texts);
}

// case: offers that runtime's sign-in on the failure card
#[test]
fn offers_that_runtimes_sign_in_on_the_failure_card() {
    let payload = json!({ "kind": "authentication-failed", "message": "Your access token could not be refreshed. Please log out and sign in again." });
    let (mut rt, d) = failed_turn("codex", "gpt-5", payload, |_| {});
    assert!(d.has("is signed out. Sign in again, then send your message."), "{:?}", d.texts);
    assert!(d.has("Codex CLI is signed out"), "{:?}", d.texts);
    assert!(d.key("sign-in-action") && d.has("Sign in"), "{:?}", d.texts);
    // The press opens that runtime's own sign-in, and the card says to finish there.
    press(&mut rt, "sign-in-action");
    assert_eq!(rt.state.agents_signed_in.len(), 1, "{:?}", rt.state.agents_signed_in);
    assert!(rt.state.agents_signed_in[0].starts_with("codex"), "{:?}", rt.state.agents_signed_in);
    let d = drawn(&rt);
    assert!(!d.key("sign-in-action") && d.has(&locust_core::agents::sign_in_opened_line("codex", false)), "{:?}", d.texts);
}

// case: offers nothing of the kind otherwise
#[test]
fn offers_nothing_of_the_kind_otherwise() {
    let (_, d) = failed_turn("codex", "gpt-5", json!({ "kind": "unknown", "message": "The model returned an unexpected response." }), |_| {});
    assert!(d.has("The model returned an unexpected response."), "{:?}", d.texts);
    assert!(!d.has("is signed out") && !d.key("sign-in-action"), "{:?}", d.texts);
    // A runtime with no sign-in of its own (OpenCode's free models need no account) offers none, signed out or not.
    let (_, d) = failed_turn("opencode", "opencode/beam-free", json!({ "kind": "authentication-failed", "message": "Unauthorized." }), |_| {});
    assert!(!d.has("is signed out") && !d.key("sign-in-action"), "{:?}", d.texts);
}

// case: Thread.tsx:2150-2154; SignInButton.tsx:102-112 — command on hover, not in the idle failure row.
#[test]
fn job153_failure_sign_in_has_the_same_short_label_and_command_title() {
    let payload = json!({ "kind": "authentication-failed", "message": "Your access token could not be refreshed. Please log out and sign in again." });
    let (rt, _) = failed_turn("codex", "gpt-5", payload, |_| {});
    let action = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("sign-in-action")).unwrap();
    assert_eq!((action.label.as_deref(), action.help.as_deref()), (Some("Sign in"), Some("Opens a window that runs: codex login")));
}

// case: Thread.tsx:2150-2154; SignInButton.tsx:56-61,102-112 — render the entire SignInButton beside the failure.
#[test]
fn job153_thread_failure_draws_the_command_with_the_refusal_help_in_place_of_its_press() {
    let payload = json!({ "kind": "authentication-failed", "message": "Your access token could not be refreshed. Please log out and sign in again." });
    let (mut rt, _) = failed_turn("codex", "gpt-5", payload, |_| {});
    let read = |rt: &rune::Runtime<State>, key: &str| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting);
    const HELP: &str = "The sign-in window could not be opened. Run the command shown in a terminal.";
    rt.update(|s, _| {
        s.agents_sign_in_rows.insert("codex".into(), crate::agents_section::SignInRow::Failed { again: false, why: "A different press in Settings".into() });
    });
    rt.frame(0.0);
    assert!(read(&rt, "sign-in-action").is_some(), "a Settings refusal does not replace Thread’s Sign in");
    let (wake, woke) = std::sync::mpsc::channel();
    rt.update(|s, _| {
        s.settings_panel.agents_job.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
        crate::agents_section::sign_in_test_opener(s, std::sync::Arc::new(|program, args| {
            assert_eq!(program, "codex");
            assert_eq!(args, ["login"], "the login command itself");
            Err(HELP.into())
        }));
    });
    press(&mut rt, "sign-in-action");
    woke.recv_timeout(std::time::Duration::from_secs(10)).expect("sign-in worker answered");
    assert!(rt.update_if(|s, _| crate::agents_section::poll(s)), "real poll lands the refusal");
    for _ in 0..8 { rt.frame(0.016); }
    assert!(read(&rt, "sign-in-action").is_none(), "the failed press is replaced, not reoffered");
    let command = read(&rt, "sign-in-action-failed").expect("standalone fallback command");
    assert_eq!((command.text.as_deref(), command.help.as_deref()), (Some("run codex login"), Some(HELP)));
    assert!(command.path.contains("/sign-in/"), "the refusal belongs to the failure offer");
    assert!(!drawn(&rt).texts.iter().any(|s| s.contains(HELP)), "explanation is help, not an extra visible warning");
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.turn_metas.last_mut().unwrap().mission_id = "another_failed_turn".into());
    rt.frame(0.0);
    assert!(read(&rt, "sign-in-action-failed").is_none(), "another failed turn does not inherit this refusal");
    assert!(read(&rt, "sign-in-action").is_some());
}

#[test]
fn render_job153_failure_reference() {
    let Some(dir) = std::env::var_os("LOCUST_JOB153_RUST_PICTURES").map(std::path::PathBuf::from) else { return };
    let state = || {
        let payload = json!({ "kind": "authentication-failed", "message": "Your access token could not be refreshed. Please log out and sign in again." });
        failed_turn("codex", "gpt-5", payload, |s| {
            crate::pages::show(s, crate::pages::Page::Conversation);
            s.appearance = Some(true);
        }).0.state
    };
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Thread sign-in evidence", (1215.0, 900.0), state, crate::view)
    };
    let img = dir.join("signin-failure.png");
    let args = ["--snap", img.to_str().unwrap(), "--crop", "sign-in", "--theme", "dark", "--at", "0.2", "--scale", "1"];
    rune::tooling::headless(rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING),
        rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}

// case: apps/desktop/src/renderer/src/components/Thread.tsx:2150-2154; shell.css:742-746,16494-16529
#[test]
fn job154_thread_sign_in_offer_is_the_inset_left_ruled_note_in_both_themes() {
    const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
    let rule = CSS.split_once(".lc-rerun {").unwrap().1.split_once('}').unwrap().0;
    let property = |name: &str| {
        rule.split_once(&format!("  {name}: ")).unwrap().1.split_once(';').unwrap().0
    };
    let px = |s: &str| s.trim_end_matches("px").parse::<f32>().unwrap();
    let token = |s: &'static str| s.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap();
    let left = property("border-left").split_whitespace().collect::<Vec<_>>();
    let padding = property("padding").split_whitespace().collect::<Vec<_>>();
    assert!(!rule.contains("background:"), "the note inherits its shell's ground, not a boxed fill");
    let fixture = || failed_turn("codex", "gpt-5", json!({ "kind": "authentication-failed", "message": "Unauthorized." }), |_| {}).0.state;
    for dark in [true, false] {
        let mut rt = rune::Runtime::new(fixture(), |s, cx| crate::thread_view::thread_view(s, &Palette::new(cx.system_dark())),
            (1200.0, 3000.0), rune::Env::new(dark, 1.0));
        rt.frame(0.0);
        rt.frame(0.05);
        let nodes = rt.elements();
        let find = |key: &str| nodes.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap();
        let offer = find("sign-in");
        let press = find("sign-in-action");
        let words = nodes.iter().find(|e| e.text.as_deref().is_some_and(|text| text.contains("is signed out. Sign in again"))).unwrap();
        let tokens = crate::look::tokens(dark);
        let close = |got: f32, want: f32| assert!((got - want).abs() < 0.6, "got {got}, want {want}");
        close(offer.border_width, px(left[0]));
        assert_eq!(offer.border, tokens.color(token(left[2])));
        assert_eq!(offer.fill, rune::Color::TRANSPARENT);
        close(offer.radius, px(property("border-radius")));
        close(offer.rect[0] - find("sign-in-column").rect[0], px(property("margin-left")) + 24.0); // Native message_column's extra gutter.
        close(words.rect[0] - offer.rect[0], px(padding[3]) + px(left[0]));
        close(offer.rect[3], press.rect[3] + 2.0 * tokens.px(token(padding[0])));
        close(press.rect[0] - (words.rect[0] + words.rect[2]), tokens.px(token(property("gap"))));
        assert_eq!(words.text_color, Some(tokens.color(token(property("color")))));
    }
}

#[test]
fn render_job154_thread_failure_reference() {
    let Some(dir) = std::env::var_os("LOCUST_JOB154_RUST_PICTURES").map(std::path::PathBuf::from) else { return };
    let state = || {
        let payload = json!({ "kind": "authentication-failed", "message": "Your access token could not be refreshed. Please log out and sign in again." });
        failed_turn("codex", "gpt-5", payload, |s| crate::pages::show(s, crate::pages::Page::Conversation)).0.state
    };
    for theme in ["dark", "light"] {
        let spec = rune::tooling::AppSpec {
            fonts: crate::look::FONTS, families: crate::look::FAMILIES,
            ..rune::tooling::AppSpec::new("Thread sign-in note reference", (1215.0, 900.0), state, crate::view)
        };
        let img = dir.join(format!("thread-failure-{theme}.png"));
        let args = ["--snap", img.to_str().unwrap(), "--crop", "sign-in", "--theme", theme, "--at", "0.2", "--scale", "1"];
        rune::tooling::headless(rune::App::new(spec).srgb_blend(true).font_smoothing(type_::SMOOTHING),
            rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
    }
}

// case: Electron 3f8b2e0b2 apps/desktop/src/renderer/src/components/Thread.tsx:1688,2135–2139;
// shell.css:741–747,16494–16504,16527–16529,17084–17087.
#[test]
fn the_mounted_sign_in_offer_shares_the_measured_transcript_width() {
    let mut seen = Vec::new();
    for window_width in [1180.0, 1500.0] {
        let mut s = failed_turn("codex", "gpt-5",
            json!({ "kind": "authentication-failed", "message": "Unauthorized." }), |_| {}
        ).0.state;
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
        // Hold the workroom's wide layout while resizing; in auto, one
        // viewport would switch to the rail and both columns hit the cap.
        s.layout_pref = "wide".into();
        s.browser.initialized = true;
        let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        let mut rt = rune::Runtime::with_text(s, crate::view, (window_width, 900.0),
            rune::Env::new(true, 1.0), fonts);
        for _ in 0..5 { rt.frame(0.016); }
        let nodes = rt.elements();
        let offer = nodes.iter().find(|e| e.key.as_deref() == Some("sign-in-column") && !e.exiting)
            .expect("the failed turn shows its sign-in offer in the real window");
        let (common, _) = offer.path.rsplit_once('/').expect("the offer is inside the thread");
        let prefix = format!("{common}/");
        let message = nodes.iter().find(|e| !e.exiting && e.path.starts_with(&prefix)
            && e.text.as_deref() == Some("Summarize the turns"))
            .expect("the original message is drawn in the same thread as the offer");
        let sibling = message.path.strip_prefix(&prefix).unwrap().split('/').next().unwrap();
        let sibling_path = format!("{prefix}{sibling}");
        let column = nodes.iter().find(|e| !e.exiting && e.path == sibling_path).unwrap();
        let parent = nodes.iter().find(|e| !e.exiting && e.path == common).unwrap();
        assert!(parent.rect[2] > column.rect[2] + 1.0,
            "fixture must leave spare width outside the transcript");
        assert!((offer.rect[2] - column.rect[2]).abs() < 0.5 && (offer.rect[0] - column.rect[0]).abs() < 0.5,
            "sign-in offer must share the measured transcript column: offer {:?}; transcript {:?}", offer.rect, column.rect);
        seen.push(offer.rect[2]);
    }
    assert!(seen[1] > seen[0] + 1.0, "the sign-in offer follows the thread as it gets wider: {seen:?}");
}

const SIGNED_OUT: &str = "Your access token could not be refreshed. Please log out and sign in again.";

/// Signing in done, the row went back to "is signed out", as if nothing had happened.
#[test]
fn a_sign_in_that_is_done_says_so_under_the_failed_turn_and_gives_the_message_back() {
    use locust_core::agents::{Auth, Probe, pending_found};
    let found = |auth, status, ready| {
        let mut one = pending_found("codex", "Codex CLI");
        (one.auth, one.status, one.ready, one.checking) = (auth, status, ready, false);
        one
    };
    let payload = || json!({ "kind": "authentication-failed", "message": SIGNED_OUT });
    let signed_out = found(Auth::Unauthenticated, Probe::AuthRequired, false);
    let (mut rt, _) = failed_turn("codex", "gpt-5", payload(), |s| {
        s.settings_panel.agents = Some(vec![signed_out.clone()]);
    });
    let (wake, woke) = std::sync::mpsc::channel();
    rt.update(|s, _| s.agents_install.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); })));
    crate::agents_section::use_ask_alone(std::sync::Arc::new(move |_, _| Some(found(Auth::Authenticated, Probe::Ready, true))));
    press(&mut rt, "sign-in-action");
    rt.update_if(|s, _| crate::agents_section::poll(s));
    woke.recv_timeout(std::time::Duration::from_secs(10)).expect("the agent is asked while its sign-in is open");
    rt.update_if(|s, _| crate::agents_section::poll(s));
    for _ in 0..8 { rt.frame(0.016); }
    let d = drawn(&rt);
    assert!(d.has("Codex CLI is signed in.") && !d.has("is signed out"), "{:?}", d.texts);
    rt.update(|s, _| s.draft.replace_text("half a thought"));
    rt.frame(0.0);
    // Pressed just as the page changes, it leaves the box of the new one alone.
    rt.state.page_visit += 1;
    let at = rt.find("signed-in-action").expect("the button");
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    rt.frame(0.0);
    assert_eq!(rt.state.draft.text, "half a thought");
    press(&mut rt, "signed-in-action");
    let prompt = rt.state.ledger.as_ref().unwrap().snapshot.turn_metas.last().unwrap().prompt.clone();
    assert!(!prompt.is_empty());
    assert_eq!(rt.state.draft.text, format!("{prompt}\n\nhalf a thought"));
    assert!(rt.state.flight.is_none() && !rt.state.sending.is_pending(), "nothing is sent without the person");
    // Signed out since: its button is there again, and the word goes once it is so no more.
    rt.update(move |s, _| s.settings_panel.agents.as_mut().unwrap()[0] = signed_out);
    rt.frame(0.0);
    for _ in 0..40 { rt.frame(0.05); }
    let d = drawn(&rt);
    assert!(d.has("Codex CLI is signed out.") && !d.has("is signed in"), "{:?}", d.texts);
    // It was for that turn: one that fails after it asks again.
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.turn_metas.last_mut().unwrap().mission_id = "failed_after".into());
    rt.frame(0.0);
    assert!(drawn(&rt).has("Codex CLI is signed out."));
}

/// Two turns failed on one signed-out agent: one sign-in answers both. The person may be back in Locust before the
/// sign-in shows, and the word still comes.
#[test]
fn one_sign_in_answers_every_turn_that_asked_for_it_also_when_it_shows_late() {
    use locust_core::agents::{Auth, Probe, pending_found};
    let found = |auth, status, ready| {
        let mut one = pending_found("codex", "Codex CLI");
        (one.auth, one.status, one.ready, one.checking) = (auth, status, ready, false);
        one
    };
    let out = found(Auth::Unauthenticated, Probe::AuthRequired, false);
    let (mut rt, _) = failed_turn("codex", "gpt-5", json!({ "kind": "authentication-failed", "message": SIGNED_OUT }), |s| {
        s.settings_panel.agents = Some(vec![out.clone()]);
    });
    let sweep = |rt: &mut rune::Runtime<State>, answer: locust_core::agents::Found| {
        rt.update(move |s, _| s.settings_panel.agents_job.request((), move |()| Ok(vec![answer])));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while rt.state.settings_panel.agents_job.is_pending() {
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        rt.update_if(|s, _| crate::agents_section::poll(s));
        for _ in 0..40 { rt.frame(0.05); }
    };
    let shown = |rt: &mut rune::Runtime<State>, mission: &str| {
        let mission = mission.to_owned();
        rt.update(move |s, _| s.ledger.as_mut().unwrap().snapshot.turn_metas.last_mut().unwrap().mission_id = mission);
        rt.frame(0.0);
        for _ in 0..40 { rt.frame(0.05); }
    };
    crate::agents_section::use_ask_alone(std::sync::Arc::new(|_, _| None));
    shown(&mut rt, "failed_one");
    press(&mut rt, "sign-in-action");
    // While that sign-in is only opening, the other turn's button waits with it.
    let waits = |rt: &rune::Runtime<State>| !rt.elements().iter().any(|e| e.key.as_deref() == Some("sign-in-action") && !e.exiting && e.focusable);
    let opened = rt.state.agents_sign_in_rows.get("failure:codex").cloned();
    rt.update(|s, _| { s.agents_sign_in_rows.insert("failure:codex".into(), crate::agents_section::SignInRow::Opening { again: false }); });
    shown(&mut rt, "failed_two");
    assert!(waits(&rt));
    rt.update(move |s, _| { s.agents_sign_in_rows.insert("failure:codex".into(), opened.expect("it was opened")); });
    rt.frame(0.0);
    assert!(!waits(&rt));
    press(&mut rt, "sign-in-action");
    rt.update(|s, _| crate::agents_section::window_focused(s, std::time::Instant::now() + std::time::Duration::from_secs(2)));
    sweep(&mut rt, out.clone());
    assert!(drawn(&rt).has("Codex CLI is signed out."));
    sweep(&mut rt, found(Auth::Authenticated, Probe::Ready, true));
    for mission in ["failed_two", "failed_one"] {
        shown(&mut rt, mission);
        let d = drawn(&rt);
        assert!(d.has("Codex CLI is signed in."), "{mission}: {:?}", d.texts);
    }
}

/// The button under a turn that ran on an added account signed this computer's own sign-in in, and left the account out.
#[test]
fn a_turn_on_an_added_account_offers_that_accounts_own_sign_in() {
    use locust_core::agent_accounts::{Accounts, AccountState};
    use std::sync::{Arc, Mutex};
    let _guard = crate::agent_accounts_card::test_guard();
    struct Gone(std::path::PathBuf);
    impl Drop for Gone { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let root = Gone(std::env::temp_dir().join(format!("locust-thread-account-{}-{}", std::process::id(), locust_core::invariants::unique_nanos())));
    let store = locust_core::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    type Done = Box<dyn FnOnce(bool) + Send>;
    let asked: Arc<Mutex<Vec<(std::path::PathBuf, Done)>>> = Arc::default();
    let seen = asked.clone();
    let accounts = Accounts::new(store.root(), Arc::new(move |_, home, _, done| {
        seen.lock().unwrap().push((home.to_path_buf(), done));
        Ok(Box::new(|| {}))
    }), Box::new(|| None), Box::new(|_, _| false));
    let work = accounts.add("codex", "Work").unwrap().id;
    let client = accounts.add("claude", "Client").unwrap().id;
    std::fs::write(accounts.root().join("accounts.json"),
        json!([{ "id": work, "runtime": "codex", "name": "Work", "state": "ready" },
            { "id": client, "runtime": "claude", "name": "Client", "state": "ready" }]).to_string()).unwrap();
    crate::agent_accounts_card::use_accounts(accounts);
    let (mut rt, d) = failed_turn("codex", "gpt-5", json!({ "kind": "authentication-failed", "message": SIGNED_OUT }), |s| {
        s.data = Some(store.clone());
        crate::agent_accounts_card::reload(s);
        s.ledger.as_mut().unwrap().snapshot.turn_metas.last_mut().unwrap().resolved_route_id = format!("codex-account:{work}");
        s.picks.insert("tm_codec".into(), TurnPick { runtime: Some("codex".into()), model: "gpt-5".into(), effort: None, account: Some(Some(work.clone())) });
    });
    assert!(d.has("Codex CLI is signed out of \u{201c}Work\u{201d}."), "{:?}", d.texts);
    assert_eq!(crate::composer_wiring::discovered_ready(&rt.state), Some(true));
    let land = |rt: &mut rune::Runtime<State>, want: AccountState| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while rt.state.agent_accounts.accounts.first().map(|a| a.state) != Some(want) {
            assert!(std::time::Instant::now() < end, "{want:?}: {:?}", rt.state.agent_accounts.accounts);
            std::thread::sleep(std::time::Duration::from_millis(10));
            rt.update_if(|s, _| crate::agent_accounts_card::poll(s));
        }
        // What it replaces has faded away by then.
        for _ in 0..40 { rt.frame(0.05); }
    };
    press(&mut rt, "sign-in-action");
    land(&mut rt, AccountState::Waiting);
    assert!(rt.state.agents_signed_in.is_empty(), "never this computer's own sign-in");
    let (home, done) = asked.lock().unwrap().pop().expect("the account's sign-in was started");
    assert!(home.ends_with(&work), "{home:?}");
    let d = drawn(&rt);
    assert!(d.has("Finish signing in in your browser.") && d.has("Cancel sign-in"), "{:?}", d.texts);
    assert_eq!(crate::composer_wiring::discovered_ready(&rt.state), Some(false), "no message goes out signed out");
    // Another failed turn's account is signed in meanwhile: neither forgets the other.
    let turn = |rt: &mut rune::Runtime<State>, mission: &str, route: String| {
        let mission = mission.to_owned();
        rt.update(move |s, _| {
            let last = s.ledger.as_mut().unwrap().snapshot.turn_metas.last_mut().unwrap();
            (last.mission_id, last.resolved_route_id) = (mission, route);
        });
        rt.frame(0.0);
        for _ in 0..40 { rt.frame(0.05); }
    };
    let first = rt.state.ledger.as_ref().unwrap().snapshot.turn_metas.last().unwrap().mission_id.clone();
    turn(&mut rt, "another", format!("claude-account:{client}"));
    press(&mut rt, "sign-in-action");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while asked.lock().unwrap().is_empty() {
        assert!(std::time::Instant::now() < end, "the second sign-in was started");
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.update_if(|s, _| crate::agent_accounts_card::poll(s));
    }
    // The person finishes; no Settings page is open to notice it.
    done(true);
    land(&mut rt, AccountState::Ready);
    turn(&mut rt, &first, format!("codex-account:{work}"));
    let d = drawn(&rt);
    assert!(d.has("Work is signed in.") && d.key("signed-in-action") && !d.key("sign-in-action"), "{:?}", d.texts);
}
