//! Electron's `a-teammates-memory-is-chosen-by-what-was-asked.test.ts` (5 cases): the notes a brief pastes are the ones
//! that bear on what was asked, not on the host's words around it. This machine has no recall here, so the order is the
//! words they share; `memory_recall_send_tests.rs` has the same for the order by meaning.
use super::*;
use crate::peer_exchange::asked_in;
use crate::relay::{PeerRosterEntry, RelayPromptInput, relay_prompt};

/// Shares `pelican` and `page` with the message, and no word with the relay's rules.
const ABOUT_THE_MESSAGE: &str = "The pelican page waits for its fonts.";
/// Shares `receipts` with the relay's rules ("thanks and receipts reach nobody"), and no word with the message.
const ABOUT_THE_RULES: &str = "Receipts live in the finance folder.";
const MESSAGE: &str = "Claude, why does the pelican page stay blank?";

/// The two notes, then more newer ones than any brief pastes: only words shared with the question bring either back.
fn remember(store: &Store) {
    let newer = (1..=26).map(|n| format!("Note number {n} about the build."));
    for text in [ABOUT_THE_MESSAGE.to_owned(), ABOUT_THE_RULES.to_owned()].into_iter().chain(newer) {
        crate::people::add_memory(store, &text, None, "global", "ws_any", json!({"name": "you"}), "kept").unwrap();
    }
}

/// The relay's own words for a run that answers Wren.
fn relays_rules() -> String {
    let entry = |id: &str, name: &str| PeerRosterEntry { teammate_id: id.into(), name: name.into(), role: "Code & Migrations".into(), route: None };
    let (wren, me) = (entry("tm_wren", "Wren"), entry("tm_claude", "Claude"));
    relay_prompt(&RelayPromptInput { sender: &wren, recipient: &me, hop: 2, cap: None, read_by_person: true, reply_number: None, briefed_before: false })
}

/// Wren's message, waiting for the teammate `to`.
fn from_wren(store: &Store, to: &str) -> String {
    let wren = crate::workroom::Party { teammate_id: "tm_wren".into(), name: "Wren".into() };
    let me = crate::workroom::Party { teammate_id: to.into(), name: "Claude".into() };
    crate::workroom::Workroom::for_store(store).post(&wren, "mission_wren", &me, MESSAGE, None).unwrap().message_id
}

/// The notes written down as given are the ones the runtime was sent.
fn noted_as_sent(store: &Store, sent: &str) {
    let kept = crate::people::memories(store).unwrap();
    for memory in kept["memories"].as_array().unwrap() {
        let text = memory["text"].as_str().unwrap();
        assert_eq!(memory["lastBriefedAt"].is_string(), sent.contains(text), "{text} -- noted as given, and sent, together: {sent}");
    }
}

fn started_for(messages: Vec<String>) -> Origin {
    Origin { started_by: Some(json!({"kind": "relay", "hop": 2})), include_messages: messages, ..Default::default() }
}

// case: for a relayed turn, are the message it answers -- not the relay brief
#[test]
fn for_a_relayed_turn_are_the_message_it_answers_not_the_relay_brief() {
    let t = Temp::new();
    let store = t.store();
    let fake = commands_claude(&t);
    let _g = hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    remember(&store);
    let message = from_wren(&store, "tm_claude");
    let run = send_from(claude_job(&t, None, &relays_rules()), started_for(vec![message])).unwrap();
    finished(&run.conversation_id);
    let sent = sent_log(&t, "claude-sent.jsonl")[0].to_string();
    assert!(sent.contains(ABOUT_THE_MESSAGE), "{sent}");
    assert!(!sent.contains(ABOUT_THE_RULES), "{sent}");
    noted_as_sent(&store, &sent);
    // The message still reaches the run, quoted, and waits for nobody after it.
    assert!(sent.contains(MESSAGE), "{sent}");
    assert!(crate::workroom::Workroom::for_store(&store).unread("tm_claude", 5, &[]).unwrap().messages.is_empty());

    // A person's own turn is searched by what they typed.
    let run = send_from(claude_job(&t, None, "Where do the receipts go?"), Origin::default()).unwrap();
    finished(&run.conversation_id);
    let typed = sent_log(&t, "claude-sent.jsonl")[1].to_string();
    assert!(typed.contains(ABOUT_THE_RULES), "{typed}");
    assert!(!typed.contains(ABOUT_THE_MESSAGE), "{typed}");
}

// case: for a relayed turn whose message is gone, are nothing rather than the brief
#[test]
fn for_a_relayed_turn_whose_message_is_gone_are_nothing_rather_than_the_brief() {
    assert_eq!(asked_in(&relays_rules(), Some(&[])), "");
    // Through the send: the newest notes, and not the one the relay's rules would bring back.
    let t = Temp::new();
    let store = t.store();
    let fake = commands_claude(&t);
    let _g = hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![fake.to_string_lossy().into_owned()])));
    remember(&store);
    let run = send_from(claude_job(&t, None, &relays_rules()), started_for(vec!["msg_gone".into()])).unwrap();
    finished(&run.conversation_id);
    let sent = sent_log(&t, "claude-sent.jsonl")[0].to_string();
    assert!(sent.contains("Note number 26 about the build."), "{sent}");
    assert!(!sent.contains(ABOUT_THE_RULES) && !sent.contains(ABOUT_THE_MESSAGE), "{sent}");
    noted_as_sent(&store, &sent);
}

// case: for a handoff, are the whole brief: the account of the work is about the work
#[test]
fn for_a_handoff_are_the_whole_brief_the_account_of_the_work_is_about_the_work() {
    let checkpoint = json!({
        "missionId": "mission_prior", "epoch": 2, "reason": "route-switch", "resumeSafety": "safe", "safetyReason": "settled",
        "createdAt": "2026-09-26T03:00:00.000Z", "unsettledActions": [{"toolKind": "shell", "name": "npm run build"}],
        "settledActions": ["read README.md"], "settledNames": ["read README.md"],
        "assistantSummary": "Orb unit tests 39/39; Luna and Sonnet both passed."
    });
    let earlier = [crate::carry_on::EarlierTurn { asked: "What broke?".into(), answered: Some("The linker.".into()) }];
    let briefing = crate::carry_on::compose_handoff_prompt("Run the orb test.", &checkpoint, "Cursor Agent", Some("Now the free route."), &earlier, None).unwrap();
    assert!(briefing.omitted.is_empty(), "{:?}", briefing.omitted);
    assert_eq!(asked_in(&briefing.prompt, None), briefing.prompt);
}

// case: for a message with files, leave out the line that names them
#[test]
fn for_a_message_with_files_leave_out_the_line_that_names_them() {
    let with_files = crate::attachments::with_attachments("What changed in the pelican?", &["a.md".into(), "b.md".into()]);
    assert_ne!(with_files, "What changed in the pelican?");
    assert_eq!(asked_in(&with_files, None), "What changed in the pelican?");
    assert_eq!(asked_in("What changed in the pelican?", None), "What changed in the pelican?");
}

/// Electron reads its Antigravity source for the option; here a relayed Antigravity run is started and what it was
/// sent is read.
// case: reach Antigravity too, whose relayed runs were not told what they answer
#[test]
fn reach_antigravity_too_whose_relayed_runs_were_not_told_what_they_answer() {
    let t = Temp::new();
    let store = t.store();
    let log = t.0.join("antigravity-sent.jsonl");
    let script = t.0.join("antigravity.py");
    let reply = concat!(env!("CARGO_MANIFEST_DIR"), "/../scripts/fixtures/agy/reads-a-file.jsonl");
    fs::write(&script, format!("import sys\nsent = sys.stdin.readline()\nopen({log:?}, 'a').write(sent)\nprint(open({reply:?}, encoding='utf-8').read(), flush=True)\n")).unwrap();
    let _g = hooks::install(store.clone(), Some((PathBuf::from("python3"), vec![script.to_string_lossy().into_owned()])));
    remember(&store);
    let message = from_wren(&store, "tm_agy");
    let agent = Teammate { id: "tm_agy".into(), runtime: Some("antigravity".into()), model: None, ..codex(&t) };
    let run = send_from(Send { teammate: agent, model: None, ..job(&t, None, &relays_rules()) }, started_for(vec![message])).unwrap();
    finished(&run.conversation_id);
    let sent = sent_log(&t, "antigravity-sent.jsonl")[0].to_string();
    assert!(sent.contains(MESSAGE), "{sent}");
    assert!(sent.contains(ABOUT_THE_MESSAGE), "{sent}");
    assert!(!sent.contains(ABOUT_THE_RULES), "{sent}");
    noted_as_sent(&store, &sent);
}
