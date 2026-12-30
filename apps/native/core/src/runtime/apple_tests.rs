//! The apple runtime: Apple's on-device model through `locust-apple-model` (runtime/apple.rs). A synthetic helper
//! (scripts/fixtures/apple-model.py) stands in for the Swift one, which needs Apple Intelligence; the one test that asks
//! the real model is ignored unless asked for, and needs this Mac's model to be available.
use super::{
    Event, Runtime, Turn,
    apple::{
        self, Apple, AppleNormalizer, Probe, failure_words, read_probe, refuse_mode, unavailable_words,
    },
};
use crate::{approval::Mode, ledger_write::LedgerWriter, store::Store};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            ".apple-rt-{}-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed),
            crate::invariants::unique_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fake() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).join("scripts/fixtures/apple-model.py")
}

fn lines(normal: &mut AppleNormalizer, lines: &[Value], exit: Option<i32>) -> Vec<Event> {
    let mut out: Vec<Event> = lines.iter().flat_map(|l| normal.accept(l)).collect();
    out.extend(normal.finish(false, exit));
    out
}

fn kinds(events: &[Event]) -> Vec<&str> {
    events.iter().map(|e| e.kind.as_str()).collect()
}

fn failure(events: &[Event]) -> String {
    let last = events.last().unwrap();
    assert_eq!(last.kind, "run.failed");
    last.payload["message"].as_str().unwrap().to_owned()
}

fn turn(folder: PathBuf, prompt: &str, mode: Mode) -> Turn {
    Turn {
        prompt: prompt.into(),
        folder,
        model: Some(apple::APPLE_MODEL.into()),
        effort: None,
        resume: None,
        mode,
        approvals: None,
        mission_id: "apple_turn".into(),
        run_id: "run_apple_turn".into(),
    }
}

/// Drives a runtime to its last event, writing each into a ledger, within the load allowance.
fn drive(rt: &mut dyn Runtime, writer: &mut LedgerWriter) -> Vec<Event> {
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    let mut events = vec![];
    loop {
        assert!(Instant::now() < deadline, "the apple run did not end");
        if let Some(e) = rt.next_event().unwrap() {
            let terminal = matches!(e.kind.as_str(), "run.completed" | "run.failed" | "run.cancelled");
            writer.append(&e.kind, e.payload.clone(), e.thread.as_deref()).unwrap();
            events.push(e);
            if terminal {
                return events;
            }
        }
    }
}

/// Locust's own reader takes the ledger back: the turn ended in `phase`, and its answer reads as `answer`. (Electron's
/// reader is not asked: its ledger schema lists the runtimes it knows, and "apple" is not one until Electron runs it.)
fn reads_back(store: &Store, id: &str, phase: &str, answer: Option<&str>) {
    let mut session = crate::ledger::Session::new(store.ledger_dir().unwrap(), id.into());
    let snap = session.poll().unwrap();
    assert!(!snap.running);
    assert_eq!(session.tip_phase(), phase);
    assert_eq!(snap.turn_metas.last().unwrap().runtime, "apple");
    if let Some(answer) = answer {
        assert!(
            snap.items.iter().any(|i| matches!(i, crate::ledger::Item::Assistant { text, .. } if text == answer)),
            "no answer {answer:?} in {:?}",
            snap.items
        );
    }
}

// ---- reading its lines ----------------------------------------------------------------------------------------------

// case: an answer streams as it comes, then is kept whole, and the turn completes
#[test]
fn an_answer_streams_as_it_comes_then_is_kept_whole_and_the_turn_completes() {
    let mut normal = AppleNormalizer::default();
    let events = lines(
        &mut normal,
        &[json!({"type":"delta","text":"Red, "}), json!({"type":"delta","text":"blue."}), json!({"type":"done","text":"Red, blue."})],
        Some(0),
    );
    assert_eq!(kinds(&events), ["step.started", "message.delta", "message.delta", "message.delta", "step.completed", "run.completed"]);
    assert_eq!(events[1].payload["operation"], "append");
    assert_eq!(events[1].payload["text"], "Red, ");
    assert_eq!(events[2].payload["text"], "blue.");
    assert_eq!(events[3].payload["operation"], "replace");
    assert_eq!(events[3].payload["text"], "Red, blue.");
    assert_eq!(events[3].payload["final"], true);
    // It keeps no session: every follow-up starts cold and is told what was said.
    assert!(events.iter().all(|e| e.thread.is_none()));
}

// case: an answer that rewrites its earlier words replaces them
#[test]
fn an_answer_that_rewrites_its_earlier_words_replaces_them() {
    let mut normal = AppleNormalizer::default();
    let events = lines(
        &mut normal,
        &[json!({"type":"delta","text":"Red, blue"}), json!({"type":"replace","text":"Red, yellow, blue."}), json!({"type":"done","text":""})],
        Some(0),
    );
    assert_eq!(events[2].payload["operation"], "replace");
    assert_eq!(events[2].payload["final"], false);
    // A done with no words of its own keeps what was said.
    assert_eq!(events[3].payload["text"], "Red, yellow, blue.");
    assert_eq!(events.last().unwrap().kind, "run.completed");
}

// case: says in words why the model did not answer
#[test]
fn says_in_words_why_the_model_did_not_answer() {
    for (kind, reason, words) in [
        ("contextSizeExceeded", None, "more than Apple's on-device model can read at once"),
        ("guardrailViolation", None, "its safety rules stopped it"),
        ("refusal", None, "declined to answer this"),
        ("unsupportedLanguageOrLocale", None, "does not read this language yet"),
        ("rateLimited", None, "is busy"),
        ("assetsUnavailable", None, "still downloading"),
        ("unavailable", Some("appleIntelligenceNotEnabled"), "Apple Intelligence is turned off on this Mac"),
        ("whatever", None, "could not answer"),
    ] {
        let mut normal = AppleNormalizer::default();
        let mut line = json!({"type":"error","kind":kind,"message":"synthetic"});
        if let Some(r) = reason {
            line["reason"] = json!(r);
        }
        let said = failure(&lines(&mut normal, &[line], Some(1)));
        assert!(said.contains(words), "{kind}: {said}");
        assert_eq!(said, failure_words(kind, reason));
    }
}

// case: a helper that ends without answering is a failure, never a finished turn
#[test]
fn a_helper_that_ends_without_answering_is_a_failure_never_a_finished_turn() {
    let mut normal = AppleNormalizer::default();
    assert_eq!(failure(&lines(&mut normal, &[], Some(3))), "Apple's on-device model stopped before it answered.");
    let mut normal = AppleNormalizer::default();
    let said = failure(&lines(&mut normal, &[json!({"type":"done","text":"ok"})], Some(5)));
    assert!(said.contains("exited with code 5"), "{said}");
}

// case: a stopped turn is cancelled, once, and reads nothing after
#[test]
fn a_stopped_turn_is_cancelled() {
    let mut normal = AppleNormalizer::default();
    normal.accept(&json!({"type":"delta","text":"Think"}));
    let end = normal.finish(true, None);
    assert_eq!(kinds(&end), ["run.cancelled"]);
    assert!(normal.finish(true, None).is_empty());
    assert!(normal.accept(&json!({"type":"delta","text":"more"})).is_empty());
}

// ---- whether it is there --------------------------------------------------------------------------------------------

// case: reads the probe, and takes anything else as not there
#[test]
fn reads_the_probe_and_takes_anything_else_as_not_there() {
    assert_eq!(read_probe("{\"available\":true,\"contextSize\":8192}\n"), Probe::Available { context: 8192 });
    assert_eq!(
        read_probe("{\"available\":false,\"reason\":\"modelNotReady\"}"),
        Probe::Unavailable { reason: "modelNotReady".into() }
    );
    assert_eq!(read_probe("dyld: Library not loaded: FoundationModels"), Probe::Unavailable { reason: "unknown".into() });
    assert_eq!(read_probe(""), Probe::Unavailable { reason: "unknown".into() });
    // A line that is JSON and no answer is passed over, as Electron's reader passes it.
    assert_eq!(read_probe("7\n{\"available\":true,\"contextSize\":8192}"), Probe::Available { context: 8192 });
}

// case: says what to do for each reason it is not there
#[test]
fn says_what_to_do_for_each_reason_it_is_not_there() {
    assert!(unavailable_words("appleIntelligenceNotEnabled").contains("System Settings, under Apple Intelligence & Siri"));
    assert!(unavailable_words("modelNotReady").contains("still downloading"));
    assert_eq!(unavailable_words("deviceNotEligible"), "This Mac cannot run Apple Intelligence.");
    assert_eq!(unavailable_words("unknown"), "Apple's on-device model is not available on this Mac.");
}

// case: runs in Ask only, because it has no tools
#[test]
fn runs_in_ask_only_because_it_has_no_tools() {
    // Plan runs wherever Ask does (modeRunsOn): it changes nothing, and this model can change nothing.
    assert_eq!(refuse_mode(Mode::Ask), None);
    assert_eq!(refuse_mode(Mode::Plan), None);
    for mode in [Mode::AcceptEdits, Mode::ApproveEach, Mode::Auto] {
        assert!(refuse_mode(mode).is_some_and(|w| w.contains("Ask mode only")), "{mode:?}");
        let refused = apple::command(mode).unwrap_err();
        assert!(refused.to_string().contains("Ask mode only"), "{mode:?}: {refused}");
    }
    assert!(crate::mode_facts::runs_on("ask", "apple"));
    assert!(crate::mode_facts::runs_on("plan", "apple"));
    for mode in ["accept-edits", "approve-each", "auto"] {
        assert!(!crate::mode_facts::runs_on(mode, "apple"), "{mode}");
    }
}

// case: is offered as one model, with no account-default row, only where it answers
#[test]
fn is_offered_as_one_model_with_no_account_default_only_where_it_answers() {
    let none = crate::models::catalog(&crate::models::Listed::default());
    assert!(none.iter().all(|m| m["runtime"] != "apple"));
    let models = crate::models::catalog(&crate::models::Listed { apple: true, ..Default::default() });
    let apple: Vec<&Value> = models.iter().filter(|m| m["runtime"] == "apple").collect();
    assert_eq!(apple.len(), 1, "{apple:?}");
    assert_eq!(apple[0]["id"], "apple-on-device");
    assert_eq!(apple[0]["displayName"], "On-device model");
}

// case: says it may not touch files, commands or the web
#[test]
fn says_it_may_not_touch_files_commands_or_the_web() {
    let may = crate::inspector::what_it_may_do("apple", "read-only", Some("ask"));
    assert!(may.rows.iter().all(|r| r.verdict == "deny"), "{:?}", may.rows.iter().map(|r| &r.text).collect::<Vec<_>>());
    let said: Vec<&str> = may.rows.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(said, ["reading or changing your files", "running commands", "searching the web or opening web pages"]);
    assert!(may.rest.contains("nothing leaves it"));
    assert_eq!(crate::carry_on::display_name("apple"), "Apple Intelligence");
}

// ---- the process ----------------------------------------------------------------------------------------------------

// case: sends the prompt on its input and reads the answer back whole
#[test]
fn sends_the_prompt_on_its_input_and_writes_the_answer_into_the_ledger() {
    let temp = Temp::new();
    let store = Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let saw = temp.0.join("saw.jsonl");
    let mut command = Command::new("python3");
    command.arg(fake()).arg("echo").env("LOCUST_FAKE_APPLE_SAW", &saw).current_dir(&temp.0);
    let mut rt = Apple::spawn(&mut command).unwrap();
    let t = turn(temp.0.clone(), "What is a rebase?", Mode::Ask);
    let mut writer =
        LedgerWriter::create_runtime(&store, "apple_turn", &t.prompt, apple::APPLE_MODEL, "fake-apple", "apple", &[], None)
            .unwrap();
    rt.start(&t).unwrap();
    let events = drive(&mut rt, &mut writer);
    assert_eq!(events.last().unwrap().kind, "run.completed");
    assert_eq!(std::fs::read_to_string(&saw).unwrap().trim(), "\"What is a rebase?\"");
    let last_words = events.iter().rev().find(|e| e.kind == "message.delta").unwrap();
    assert_eq!(last_words.payload["text"], "You said: What is a rebase?");
    reads_back(&store, "apple_turn", "completed", Some("You said: What is a rebase?"));
}

// case: a line it cannot read is said, not dropped
#[test]
fn the_helper_names_an_unreadable_line_and_keeps_the_answer_that_follows() {
    let temp = Temp::new();
    let store = Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let mut command = Command::new("python3");
    command.arg(fake()).arg("malformed").current_dir(&temp.0);
    let mut rt = Apple::spawn(&mut command).unwrap();
    let t = turn(temp.0.clone(), "What happened?", Mode::Ask);
    let mut writer =
        LedgerWriter::create_runtime(&store, "apple_turn", &t.prompt, apple::APPLE_MODEL, "fake-apple", "apple", &[], None)
            .unwrap();
    rt.start(&t).unwrap();
    let events = drive(&mut rt, &mut writer);
    assert_eq!(kinds(&events), [
        "step.started", "message.delta", "adapter.diagnostic", "message.delta",
        "message.delta", "step.completed", "run.completed",
    ]);
    assert_eq!(events[1].payload["text"], "Still ");
    assert_eq!(events[2].payload["level"], "warning");
    assert_eq!(events[2].payload["code"], "apple.malformed_record");
    assert_eq!(events[2].payload["message"], "A line from Apple's on-device model could not be read.");
    assert_eq!(events[2].payload["terminal"], false);
    assert_eq!(events[3].payload["text"], "here.");
    assert_eq!(events[4].payload["text"], "Still here.");
    assert_eq!(events[4].payload["final"], true);
    assert_eq!(events[6].payload["process"]["recordCount"], 4);
    let record = std::fs::read_to_string(store.write_path("apple_turn").unwrap()).unwrap();
    assert!(record.contains("apple.malformed_record"));
    assert!(!record.contains("PRIVATE_UNREADABLE_FIXTURE"));
    reads_back(&store, "apple_turn", "completed", Some("Still here."));
}

// case: a refusal from the helper ends the turn with its words
#[test]
fn a_refusal_from_the_helper_ends_the_turn_with_its_words() {
    let temp = Temp::new();
    let store = Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let mut command = Command::new("python3");
    command.arg(fake()).arg("error:contextSizeExceeded").current_dir(&temp.0);
    let mut rt = Apple::spawn(&mut command).unwrap();
    let t = turn(temp.0.clone(), "A very long brief", Mode::Ask);
    let mut writer =
        LedgerWriter::create_runtime(&store, "apple_turn", &t.prompt, apple::APPLE_MODEL, "fake-apple", "apple", &[], None)
            .unwrap();
    rt.start(&t).unwrap();
    let said = failure(&drive(&mut rt, &mut writer));
    assert_eq!(said, failure_words("contextSizeExceeded", None));
    reads_back(&store, "apple_turn", "failed", None);
}

// case: stopping it mid-answer cancels the turn
#[test]
fn stopping_it_mid_answer_cancels_the_turn() {
    let temp = Temp::new();
    let store = Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let mut command = Command::new("python3");
    command.arg(fake()).arg("slow").current_dir(&temp.0);
    let mut rt = Apple::spawn(&mut command).unwrap();
    let t = turn(temp.0.clone(), "Take your time", Mode::Ask);
    let mut writer =
        LedgerWriter::create_runtime(&store, "apple_turn", &t.prompt, apple::APPLE_MODEL, "fake-apple", "apple", &[], None)
            .unwrap();
    rt.start(&t).unwrap();
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    loop {
        assert!(Instant::now() < deadline, "the first words never came");
        if let Some(e) = rt.next_event().unwrap() {
            writer.append(&e.kind, e.payload.clone(), None).unwrap();
            if e.kind == "message.delta" {
                break;
            }
        }
    }
    rt.stop().unwrap();
    let events = drive(&mut rt, &mut writer);
    assert_eq!(events.last().unwrap().kind, "run.cancelled");
}

#[test]
fn a_mode_with_tools_is_refused_before_anything_is_sent() {
    let temp = Temp::new();
    let saw = temp.0.join("saw.jsonl");
    let mut command = Command::new("python3");
    command.arg(fake()).arg("echo").env("LOCUST_FAKE_APPLE_SAW", &saw).current_dir(&temp.0);
    let mut rt = Apple::spawn(&mut command).unwrap();
    let refused = rt.start(&turn(temp.0.clone(), "Fix the bug", Mode::AcceptEdits)).unwrap_err();
    assert!(refused.to_string().contains("Ask mode only"), "{refused}");
    drop(rt);
    assert!(!saw.exists(), "prompt was written to helper stdin before mode refusal");
}

/// What cannot be read is said, even after an answer: the record would have a gap in it otherwise.
#[test]
fn a_line_too_long_to_read_ends_the_turn_in_words() {
    for done in ["", "print(json.dumps({'type': 'done', 'text': 'ok'}), flush=True)"] {
        let temp = Temp::new();
        let store = Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
        std::fs::create_dir_all(store.electron()).unwrap();
        let mut command = Command::new("python3");
        let script = format!("import json, sys\nsys.stdin.read()\n{done}\nprint('x' * (1024 * 1024 + 10), flush=True)\n");
        command.arg("-c").arg(script).current_dir(&temp.0);
        let mut rt = Apple::spawn(&mut command).unwrap();
        let t = turn(temp.0.clone(), "Hello", Mode::Ask);
        let mut writer =
            LedgerWriter::create_runtime(&store, "apple_long", &t.prompt, apple::APPLE_MODEL, "fake-apple", "apple", &[], None)
                .unwrap();
        rt.start(&t).unwrap();
        let events = drive(&mut rt, &mut writer);
        assert_eq!(failure(&events), "Apple's on-device model sent a line longer than 1 MiB, so the run was stopped.");
    }
}

// case: a helper that says nothing and exits is a failure
#[test]
fn a_helper_that_says_nothing_and_exits_is_a_failure() {
    let temp = Temp::new();
    let store = Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let mut command = Command::new("python3");
    command.arg(fake()).arg("silent").current_dir(&temp.0);
    let mut rt = Apple::spawn(&mut command).unwrap();
    let t = turn(temp.0.clone(), "Hello", Mode::Ask);
    let mut writer =
        LedgerWriter::create_runtime(&store, "apple_turn", &t.prompt, apple::APPLE_MODEL, "fake-apple", "apple", &[], None)
            .unwrap();
    rt.start(&t).unwrap();
    let events = drive(&mut rt, &mut writer);
    assert_eq!(failure(&events), "Apple's on-device model stopped before it answered.");
    assert_eq!(events.last().unwrap().payload["process"]["exitCode"], 3);
    reads_back(&store, "apple_turn", "failed", None);
}

/// A helper that could not start, or gave up, closes its input unread: more than a pipe holds is sent, so the write
/// always meets the closed end. The turn ends in the runtime's own words, not "Broken pipe".
#[cfg(unix)]
#[test]
fn a_helper_that_goes_before_reading_its_request_ends_the_turn_in_words() {
    let temp = Temp::new();
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "exec 0<&-; exit 3"]).current_dir(&temp.0);
    let mut rt = Apple::spawn(&mut command).unwrap();
    rt.start(&turn(temp.0.clone(), &"word ".repeat(200_000), Mode::Ask)).unwrap();
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    let last = loop {
        assert!(Instant::now() < deadline, "the apple run did not end");
        if let Some(e) = rt.next_event().unwrap() {
            break e;
        }
    };
    assert_eq!(last.kind, "run.failed");
    assert_eq!(last.payload["message"], "Apple's on-device model stopped before it answered.");
    assert_eq!(last.payload["process"]["inputDeliveryFailed"], true);
}

// Electron's spec names the input ("apple-json") and the read-only sandbox; here the driver writes the line itself, so
// what reaches the helper's input is read back byte for byte, to its end.
// case: sends the prompt as one request line on its input, and the spec says so
#[cfg(unix)]
#[test]
fn sends_the_prompt_as_one_request_line_on_its_input() {
    assert_eq!(apple::request_line("What is \"rebase\"?"), "{\"prompt\":\"What is \\\"rebase\\\"?\"}\n");
    let temp = Temp::new();
    let mut command = Command::new("/bin/sh");
    // The shell outlives `cat`, so the run's end means the file is whole.
    command.args(["-c", "cat > sent; exit 3"]).current_dir(&temp.0);
    let mut rt = Apple::spawn(&mut command).unwrap();
    rt.start(&turn(temp.0.clone(), "What is \"rebase\"?\nIn a line.", Mode::Ask)).unwrap();
    let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
    while rt.next_event().unwrap().is_none() {
        assert!(Instant::now() < deadline, "the helper never read its input to the end");
    }
    assert_eq!(
        std::fs::read_to_string(temp.0.join("sent")).unwrap(),
        "{\"prompt\":\"What is \\\"rebase\\\"?\\nIn a line.\"}\n"
    );
}

// ---- the helper itself ----------------------------------------------------------------------------------------------

/// A stand-in helper: a shell script at a path of its own, run by that path as the real one is.
#[cfg(unix)]
fn script(folder: &std::path::Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = folder.join("locust-apple-model");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

// case: is asked once a launch, and says why the model is not there in its row
#[cfg(unix)]
#[test]
fn is_asked_once_a_launch_and_says_why_the_model_is_not_there_in_its_row() {
    let temp = Temp::new();
    let asked = temp.0.join("asked");
    let helper = script(
        &temp.0,
        &format!("echo \"$*\" >> '{}'\necho '{{\"available\":false,\"reason\":\"appleIntelligenceNotEnabled\"}}'", asked.display()),
    );
    let host = std::sync::Arc::new(apple::Host::new(Some(helper)));
    let check = crate::agents::apple_check({
        let host = host.clone();
        move || host.probe()
    });
    let pending = (check.pending)();
    assert_eq!((pending.id.as_str(), pending.display_name.as_str(), pending.checking, pending.ready), ("apple", "Apple Intelligence", true, false));
    let row = (check.run)(Box::new(|| {})).expect("a Mac that says why has a row");
    assert_eq!(row.status, crate::agents::Probe::Unsupported);
    assert!(row.unsupported_note.as_deref().is_some_and(|note| note.contains("turned off on this Mac")), "{:?}", row.unsupported_note);
    assert_eq!(host.probe(), Probe::Unavailable { reason: "appleIntelligenceNotEnabled".into() });
    assert_eq!(std::fs::read_to_string(&asked).unwrap(), "--probe\n", "asked once, with --probe");
    // Its row says to turn it on: Check again looks again, once.
    host.ask_again();
    host.probe();
    host.probe();
    assert_eq!(std::fs::read_to_string(&asked).unwrap(), "--probe\n--probe\n");
}

/// Turned off since, the model was still offered after Check again.
#[cfg(unix)]
#[test]
fn a_model_that_was_there_is_looked_for_again_too() {
    let temp = Temp::new();
    let says = temp.0.join("says");
    std::fs::write(&says, "{\"available\":true}").unwrap();
    let host = apple::Host::new(Some(script(&temp.0, &format!("cat '{}'", says.display()))));
    assert!(matches!(host.probe(), Probe::Available { .. }));
    std::fs::write(&says, "{\"available\":false,\"reason\":\"appleIntelligenceNotEnabled\"}").unwrap();
    assert!(matches!(host.probe(), Probe::Available { .. }), "asked once");
    host.ask_again();
    assert_eq!(host.probe(), Probe::Unavailable { reason: "appleIntelligenceNotEnabled".into() });
}

// case: has no row where there is no helper, or it cannot say
// case: has a row among the agents, ready or saying why not, and none where it cannot be asked
// (its "saying why not" half is the test above)
#[cfg(unix)]
#[test]
fn has_no_row_where_there_is_no_helper_or_it_cannot_say() {
    let row = |helper: Option<PathBuf>| crate::agents::apple_found(&apple::Host::new(helper).probe());
    assert!(row(None).is_none());
    let temp = Temp::new();
    assert!(row(Some(temp.0.join("not-there"))).is_none());
    assert!(row(Some(script(&temp.0, "echo 'dyld: Library not loaded'"))).is_none());
    let ready = row(Some(script(&temp.0, "echo '{\"available\":true,\"contextSize\":8192}'"))).expect("a model that answers has a row");
    assert!(ready.ready);
}

/// Electron gives the probe ten seconds (apple-model.ts `runAppleProbe`): one that never answers is ended, and could
/// not say, rather than holding everything that asks.
#[cfg(unix)]
#[test]
fn a_probe_that_never_answers_is_ended_at_its_limit() {
    assert_eq!(apple::PROBE_LIMIT, std::time::Duration::from_secs(10));
    let temp = Temp::new();
    let stuck = script(&temp.0, "exec sleep 300");
    let began = Instant::now();
    assert_eq!(apple::ask_probe(&stuck, std::time::Duration::from_millis(300)), Probe::Unavailable { reason: "unknown".into() });
    assert!(began.elapsed() < crate::load_waits::UNDER_LOAD, "the probe was waited for: {:?}", began.elapsed());
}

// Electron's helper is a file beside its bundle, moved out of the archive so it can be started. Here the build carries
// it inside the program (build.rs), so what is held is that it is put on disk whole, and can be started from there.
// case: is found beside the main bundle, outside the archive in an installed app, and only on a Mac
#[cfg(unix)]
#[test]
fn the_helper_the_build_carries_is_put_on_disk_whole_and_only_where_the_build_has_one() {
    use std::os::unix::fs::PermissionsExt;
    let temp = Temp::new();
    let body = b"#!/bin/sh\necho '{\"available\":true,\"contextSize\":8192}'\n";
    let path = apple::place_helper(&temp.0, body).unwrap();
    assert_eq!(path.parent(), Some(temp.0.as_path()));
    assert!(path.file_name().unwrap().to_string_lossy().starts_with("locust-apple-model-"));
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(apple::ask_probe(&path, crate::load_waits::UNDER_LOAD), Probe::Available { context: 8192 }, "it starts from there");
    // Kept while it is the same, written again when it is not, with nothing left beside it.
    let written = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(apple::place_helper(&temp.0, body).unwrap(), path);
    assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), written);
    std::fs::write(&path, "cut short").unwrap();
    assert_eq!(apple::place_helper(&temp.0, body).unwrap(), path);
    assert_eq!(std::fs::read(&path).unwrap(), body);
    assert_eq!(std::fs::read_dir(&temp.0).unwrap().count(), 1);
    // Another build's helper is another file.
    assert_ne!(apple::place_helper(&temp.0, b"another").unwrap(), path);
    // The app starts the helper this build carries, and nothing where it carries none (not a Mac, or no Swift).
    #[cfg(apple_helper)]
    {
        let real = apple::helper_path().unwrap();
        assert!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o111 != 0);
        assert_eq!(apple::command(Mode::Ask).unwrap().get_program(), real.as_os_str());
    }
    #[cfg(not(apple_helper))]
    {
        assert!(apple::helper_path().is_err());
        assert_eq!(apple::command(Mode::Ask).unwrap_err().to_string(), unavailable_words(""));
    }
}

/// `build.rs` as cargo runs it for a Mac, with a stand-in `xcrun` first on PATH that notes what it was asked and ends
/// with `exit`: what the script told cargo, and what it asked of `xcrun`.
#[cfg(unix)]
fn mac_build(exit: u8) -> (String, String) {
    use std::os::unix::fs::PermissionsExt;
    let temp = Temp::new();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let program = temp.0.join("build-script");
    let built = Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into()))
        .args(["--edition", "2024", "--crate-name", "build_script", "-o"])
        .arg(&program)
        .arg(root.join("build.rs"))
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let bin = temp.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let asked = temp.0.join("asked");
    std::fs::write(bin.join("xcrun"), format!("#!/bin/sh\necho \"$*\" > '{}'\nexit {exit}\n", asked.display())).unwrap();
    std::fs::set_permissions(bin.join("xcrun"), std::fs::Permissions::from_mode(0o755)).unwrap();
    // Another test that starts a program just as the stand-in is written holds it open for a moment, and Linux will not
    // start a file that is open for writing. The script says so and goes on, so it is run again.
    for _ in 0..100 {
        let out = Command::new(&program)
            .current_dir(root)
            .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
            .env("OUT_DIR", &temp.0)
            .env("CARGO_CFG_TARGET_OS", "macos")
            .env_remove("LOCUST_NO_APPLE_HELPER")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        if said.contains("Text file busy") {
            std::thread::sleep(std::time::Duration::from_millis(20));
            continue;
        }
        let asked = std::fs::read_to_string(&asked).unwrap_or_else(|e| panic!("xcrun was never asked ({e}): {said}"));
        return (said, asked);
    }
    panic!("the stand-in xcrun stayed busy");
}

/// build-mac-apple-model.cjs: built for macOS 26 on Apple silicon whatever Mac builds it, or every Mac older than that
/// one could not start it; and a Mac that cannot build it says so and leaves the runtime out, never failing the build.
#[cfg(unix)]
#[test]
fn the_helper_is_built_for_the_first_macos_with_the_model_and_left_out_where_it_cannot_be() {
    let (said, asked) = mac_build(0);
    assert!(asked.starts_with("swiftc "), "{asked}");
    assert!(asked.contains("-target arm64-apple-macos26.0"), "{asked}");
    assert!(asked.contains("helpers/apple-model/main.swift"), "{asked}");
    assert!(said.lines().any(|l| l == "cargo::rustc-cfg=apple_helper"), "{said}");
    let (said, _) = mac_build(1);
    assert!(!said.contains("cargo::rustc-cfg=apple_helper"), "{said}");
    assert!(said.contains("the apple runtime is left out"), "{said}");
}

// ---- as a teammate --------------------------------------------------------------------------------------------------

// case: answers, and a follow-up is told what was said, in its own short brief
#[test]
fn a_teammate_on_apple_answers_and_a_follow_up_is_told_what_was_said() {
    let t = Temp::new();
    let store = Store::new(t.0.join("native"), t.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let saw = t.0.join("saw.jsonl");
    // The fixture learns where to write what it was sent; the hook replaces the program the run would start.
    let _guard = crate::native::hooks::install(
        store.clone(),
        Some((
            "python3".into(),
            // The fixture sees the same private log path without requiring a
            // Unix env executable. Arguments stay separate on every platform.
            vec!["-c".into(), "import os,runpy,sys; os.environ['LOCUST_FAKE_APPLE_SAW']=sys.argv[1]; sys.argv=sys.argv[2:]; runpy.run_path(sys.argv[0],run_name='__main__')".into(), saw.to_string_lossy().into_owned(), fake().to_string_lossy().into_owned(), "echo".into()],
        )),
    );
    let roster = json!({"schemaVersion":1,"teammates":[{"teammateId":"a1","name":"Pippin","role":"Custom","roleTitle":"Test","hue":"lime","createdAt":"2026-11-17T12:00:00Z","instructions":"Answer in one sentence.","folder":t.0,"route":{"runtime":"apple","model":"apple-on-device","mode":"ask"}}],"missionOwners":{},"settings":{}}).to_string();
    // Saved, so the turn reads the teammate's own instructions where the app keeps them.
    std::fs::write(store.electron().join("teammates.json"), &roster).unwrap();
    let team = crate::native::parse_roster(&roster).unwrap();
    assert!(crate::native::supported(&team[0]));
    let first = crate::native::send(crate::native::Send {
        teammate: team[0].clone(),
        conversation: None,
        prompt: "Name a primary colour".into(),
        model: None,
        effort: None,
    })
    .unwrap();
    crate::load_waits::wait_for("the first Apple turn to finish", || !crate::native::owns(&first.conversation_id));
    let ledger = std::fs::read_to_string(store.ledger_dir().unwrap().join(format!("{}.jsonl", first.conversation_id))).unwrap();
    assert!(ledger.contains("run.completed"), "{ledger}");
    let record: Value = serde_json::from_str(ledger.lines().next().unwrap()).unwrap();
    assert_eq!(record["metadata"]["runtime"], "apple");
    assert_eq!(record["metadata"]["sandbox"], "read-only");
    let second = crate::native::send(crate::native::Send {
        teammate: team[0].clone(),
        conversation: Some(first.conversation_id.clone()),
        prompt: "And another".into(),
        model: None,
        effort: None,
    })
    .unwrap();
    crate::load_waits::wait_for("the second Apple turn to finish", || !crate::native::owns(&second.conversation_id));
    let prompts: Vec<String> =
        std::fs::read_to_string(&saw).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(prompts.len(), 2, "{prompts:?}");
    assert!(prompts[0].contains("Name a primary colour"));
    // No session to resume: the follow-up quotes the first turn, question and answer.
    assert!(prompts[1].contains("could not be resumed"), "{}", prompts[1]);
    assert!(prompts[1].contains("Name a primary colour"), "{}", prompts[1]);
    assert!(prompts[1].contains("You said:"), "{}", prompts[1]);
    assert!(prompts[1].contains("And another"), "{}", prompts[1]);
    // Its own short brief: who it is and what it cannot do, never the tag rules a coding agent is taught.
    for prompt in &prompts {
        assert!(prompt.starts_with("You are Pippin, a teammate in Locust (Test)."), "{prompt}");
        assert!(prompt.contains("You can only talk"), "{prompt}");
        assert!(prompt.contains("Your instructions from the person:\nAnswer in one sentence."), "{prompt}");
        assert!(!prompt.contains("<locust-"), "{prompt}");
    }
}

// case: refuses a mode with tools before anything is sent or written
#[test]
fn refuses_a_mode_with_tools_before_anything_is_sent_or_written() {
    let t = Temp::new();
    let store = Store::new(t.0.join("native"), t.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let saw = t.0.join("saw.jsonl");
    let _guard = crate::native::hooks::install(
        store.clone(),
        Some((
            "python3".into(),
            // The fixture sees the same private log path without requiring a
            // Unix env executable. Arguments stay separate on every platform.
            vec!["-c".into(), "import os,runpy,sys; os.environ['LOCUST_FAKE_APPLE_SAW']=sys.argv[1]; sys.argv=sys.argv[2:]; runpy.run_path(sys.argv[0],run_name='__main__')".into(), saw.to_string_lossy().into_owned(), fake().to_string_lossy().into_owned(), "echo".into()],
        )),
    );
    // Auto is on, so what refuses Auto is the model, not the switch in Settings.
    let mut settings = crate::workspace_settings::load(&store).unwrap();
    settings.auto_mode = true;
    crate::workspace_settings::save(&store, &settings).unwrap();
    for mode in ["accept-edits", "auto", "approve-each"] {
        let mut teammate = crate::native::nobody(Some("apple".into()), Some("apple-on-device".into()));
        teammate.folder = Some(t.0.to_string_lossy().into_owned());
        teammate.runs_in = mode.into();
        let refused = crate::native::send(crate::native::Send {
            teammate,
            conversation: None,
            prompt: "Fix the bug".into(),
            model: None,
            effort: None,
        })
        .err();
        assert!(refused.as_deref().is_some_and(|why| why.contains("Ask mode only")), "{mode}: {refused:?}");
    }
    assert!(!saw.exists(), "nothing was sent");
    let written = std::fs::read_dir(store.ledger_dir().unwrap())
        .map_or(0, |dir| dir.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "jsonl")).count());
    assert_eq!(written, 0, "no turn was recorded");
}

/// A conversation with no teammate is Locust's own (codex-mission.ts `peer?.self.name ?? 'Locust'`), never
/// "This conversation", the name such a turn goes by inside the app.
#[test]
fn a_conversation_with_no_teammate_is_briefed_as_locust() {
    let t = Temp::new();
    let store = Store::new(t.0.join("native"), t.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let saw = t.0.join("saw.jsonl");
    let _guard = crate::native::hooks::install(
        store.clone(),
        Some((
            "python3".into(),
            // The fixture sees the same private log path without requiring a
            // Unix env executable. Arguments stay separate on every platform.
            vec!["-c".into(), "import os,runpy,sys; os.environ['LOCUST_FAKE_APPLE_SAW']=sys.argv[1]; sys.argv=sys.argv[2:]; runpy.run_path(sys.argv[0],run_name='__main__')".into(), saw.to_string_lossy().into_owned(), fake().to_string_lossy().into_owned(), "echo".into()],
        )),
    );
    let mut teammate = crate::native::nobody(Some("apple".into()), Some("apple-on-device".into()));
    teammate.folder = Some(t.0.to_string_lossy().into_owned());
    let started = crate::native::send(crate::native::Send {
        teammate,
        conversation: None,
        prompt: "Name a primary colour".into(),
        model: None,
        effort: None,
    })
    .unwrap();
    crate::load_waits::wait_for("the Apple turn to finish", || !crate::native::owns(&started.conversation_id));
    let prompt: String = serde_json::from_str(std::fs::read_to_string(&saw).unwrap().lines().next().unwrap()).unwrap();
    assert!(prompt.starts_with("You are Locust, a teammate in Locust. You run on Apple's on-device model"), "{prompt}");
}

// case: its brief names the teammate, says it only talks, and keeps the person's instructions
#[test]
fn its_brief_names_the_teammate_says_it_only_talks_and_keeps_the_persons_instructions() {
    let said = apple::brief("Pippin", "Researcher", Some("  Answer in French.  "), "What is a tag?");
    assert!(said.starts_with("You are Pippin, a teammate in Locust (Researcher). You run on Apple's on-device model"));
    assert!(said.contains("cannot read or change files, run commands, or open web pages"));
    assert!(said.contains("Your instructions from the person:\nAnswer in French."));
    assert!(said.ends_with("\n\nWhat is a tag?"));
    assert!(!apple::brief("Pippin", " ", None, "Hi").contains("Your instructions"));
    assert!(apple::brief("Pippin", " ", None, "Hi").starts_with("You are Pippin, a teammate in Locust. "));
}

// ---- the real model -------------------------------------------------------------------------------------------------

/// Asks this Mac's own model. Run with `--run-ignored only` and LOCUST_REAL_APPLE=1; needs Apple Intelligence on.
// case: real_apple: answers one line through the helper, as a teammate briefed by Locust
#[test]
#[ignore]
fn real_apple_one_line() {
    assert_eq!(std::env::var("LOCUST_REAL_APPLE").ok().as_deref(), Some("1"), "set LOCUST_REAL_APPLE=1 to run this real test");
    assert!(matches!(apple::probe(), Probe::Available { .. }), "Apple's model is not available here: {:?}", apple::probe());
    let temp = Temp::new();
    let store = Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let mut command = apple::command(Mode::Ask).unwrap();
    let mut rt = Apple::spawn(&mut command).unwrap();
    let t = turn(temp.0.clone(), &apple::brief("Pippin", "Researcher", None, "Reply with exactly the word: ok"), Mode::Ask);
    let mut writer =
        LedgerWriter::create_runtime(&store, "apple_turn", &t.prompt, apple::APPLE_MODEL, "apple", "apple", &[], None).unwrap();
    rt.start(&t).unwrap();
    let events = drive(&mut rt, &mut writer);
    assert_eq!(events.last().unwrap().kind, "run.completed", "{:?}", events.last().unwrap().payload);
    let said = events.iter().rev().find(|e| e.kind == "message.delta").unwrap().payload["text"].as_str().unwrap().to_lowercase();
    assert!(said.contains("ok"), "{said}");
    assert!(!said.contains("<locust-"), "{said}");
    reads_back(&store, "apple_turn", "completed", None);
}

/// A real teammate turn, brief and all, then a follow-up told what was said: both fit in what this Mac's model reads.
/// Run with `--run-ignored only` and LOCUST_REAL_APPLE=1.
// case: real_apple: a follow-up told what was said fits and answers
#[test]
#[ignore]
fn real_apple_teammate_turn_and_follow_up_fit() {
    assert_eq!(std::env::var("LOCUST_REAL_APPLE").ok().as_deref(), Some("1"), "set LOCUST_REAL_APPLE=1 to run this real test");
    let t = Temp::new();
    let store = Store::new(t.0.join("native"), t.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let _guard = crate::native::hooks::install(store.clone(), None);
    let team = crate::native::parse_roster(
        &json!({"schemaVersion":1,"teammates":[{"teammateId":"a1","name":"Pippin","role":"Research & Briefs","roleTitle":"Researcher","hue":"lime","createdAt":"2026-11-17T12:00:00Z","folder":t.0,"route":{"runtime":"apple","model":"apple-on-device","mode":"ask"}}]}).to_string(),
    )
    .unwrap();
    let mut conversation = None;
    for prompt in ["In one sentence, what is a git branch?", "And in one sentence, how is that different from a tag?"] {
        let started = crate::native::send(crate::native::Send {
            teammate: team[0].clone(),
            conversation: conversation.clone(),
            prompt: prompt.into(),
            model: None,
            effort: None,
        })
        .unwrap();
        crate::load_waits::wait_for("the real Apple turn to finish", || !crate::native::owns(&started.conversation_id));
        let mut session = crate::ledger::Session::new(store.ledger_dir().unwrap(), started.conversation_id.clone());
        let snap = session.poll().unwrap();
        let answer = snap.items.iter().rev().find_map(|i| match i {
            crate::ledger::Item::Assistant { text, .. } => Some(text.clone()),
            _ => None,
        });
        eprintln!("{prompt}\n  -> {answer:?}");
        assert_eq!(session.tip_phase(), "completed", "{:?}", snap.items);
        conversation = Some(started.conversation_id);
    }
}

#[test]
fn has_a_row_among_the_agents_ready_or_saying_why_not_and_none_where_it_cannot_be_asked() {
    let ready = crate::agents::apple_found(&Probe::Available { context: 8192 }).unwrap();
    assert_eq!((ready.id.as_str(), ready.display_name.as_str()), ("apple", "Apple Intelligence"));
    assert!(ready.installed && ready.ready);
    assert_eq!(ready.status, crate::agents::Probe::Ready);
    assert_eq!(ready.auth, crate::agents::Auth::NotApplicable);
    let off = crate::agents::apple_found(&Probe::Unavailable { reason: "appleIntelligenceNotEnabled".into() }).unwrap();
    assert!(!off.ready);
    assert_eq!(off.status, crate::agents::Probe::Unsupported);
    assert_eq!(off.unsupported_note.as_deref(), Some(unavailable_words("appleIntelligenceNotEnabled")));
    assert!(crate::agents::apple_found(&Probe::Unavailable { reason: "unknown".into() }).is_none());
    assert_eq!(crate::agents::integration_of("apple"), crate::agents::Integration::Live);
}

#[test]
fn burst_one_under_cap_is_all_kept() {
    assert_eq!(apple::MAX_QUEUED_RECORDS, 2_048);
    let mut command = Command::new("python3");
    command.args([
        "-c",
        "import json, sys\nline = json.dumps({'type':'delta','text':'a'})\nsys.stdout.write((line + '\\n') * 2047)\nsys.stdout.flush()\nsys.stdin.readline()",
    ]);
    let mut rt = Apple::spawn(&mut command).unwrap();
    // Let the producer fill the channel completely before the consumer drains a single record.
    std::thread::sleep(std::time::Duration::from_millis(200));
    let mut kept = 0usize;
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    while kept < 2_047 {
        assert!(Instant::now() < deadline, "timed out after {kept} deltas");
        if let Some(ev) = rt.next_event().unwrap() {
            assert_ne!(ev.kind, "run.failed", "unexpected failure after {kept}: {:?}", ev.payload);
            if ev.kind == "message.delta" {
                kept += 1;
            }
        }
    }
    assert_eq!(kept, 2_047);
}

#[test]
fn burst_one_over_cap_ends_the_run_with_overflow_words() {
    let mut command = Command::new("python3");
    command.args([
        "-c",
        "import json, sys\nline = json.dumps({'type':'delta','text':'a'})\nsys.stdout.write((line + '\\n') * 2049)\nsys.stdout.flush()\nsys.stdin.readline()",
    ]);
    let mut rt = Apple::spawn(&mut command).unwrap();
    // Let the 2049-record burst overflow the 2048-slot channel before draining.
    std::thread::sleep(std::time::Duration::from_millis(250));
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    loop {
        assert!(Instant::now() < deadline, "2049-record burst did not fail");
        if let Some(ev) = rt.next_event().unwrap()
            && ev.kind == "run.failed"
        {
            assert_eq!(
                ev.payload["message"],
                "Apple's on-device model sent more than Locust could record, so the run was stopped rather than leave a gap in its record."
            );
            break;
        }
    }
}
