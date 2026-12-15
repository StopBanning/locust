//! The 13 Dec sweep's O74: after the agent finished, a turn's end read its whole ledger 9 to 16 times -- the run's own
//! events for what it reported, three passes for each host note appended, the transcript, then the transcript and
//! the file twice more for an own-branch receipt -- while it still held the turn's slot, so a message queued behind
//! the turn waited and one sent meanwhile was told the conversation was still running. It now reads it twice: the
//! run's events once, the transcript once; every append after reads only the ledger's tail.
//! These count passes over the ledger; they never time the end.
use super::*;

/// What a turn's end may cost: one pass for the run's events, one for the transcript.
const PASSES: u64 = 2;

fn observed_rows(path: &Path) -> Vec<String> {
    records(path)
        .iter()
        .filter(|r| r["event"]["type"] == "tool.completed" && r["event"]["payload"]["toolKind"] == "observed_edit")
        .map(|r| r["event"]["payload"]["command"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn timing_notes(path: &Path) -> usize {
    records(path).iter().filter(|r| r["event"]["payload"]["code"] == "host.start-timing").count()
}

/// A turn that edits a file in the person's own repository: its end reads the ledger whole at most twice, and still
/// records what it changed and where its start's seconds went.
#[test]
fn a_turns_end_reads_its_ledger_whole_at_most_twice() {
    let t = Temp::new();
    let (store, _git) = branch_project(&t, false);
    let _hook = hooks::install(store.clone(), fake("cards-edit-check"));
    let mate = Teammate { runs_in: "accept-edits".into(), ..codex(&t) };
    let started = send(Send { teammate: mate, conversation: None, prompt: "Fix it".into(), model: None, effort: None }).unwrap();
    finished(&started.conversation_id);
    let path = path_of(&t, &started.conversation_id);
    let passes = crate::ledger_write::counts::whole_reads(&path);
    assert!(passes <= PASSES, "the turn's end passed over its whole ledger {passes} times");
    assert_eq!(observed_rows(&path), vec!["notes.txt".to_owned()]);
    assert_eq!(timing_notes(&path), 1);
    let read = crate::ledger::read_ledger(&path).unwrap();
    assert!(read.issues.is_empty() && !read.unreadable);
}

/// A turn on the teammate's own branch: committing it and writing the receipt reads nothing more, and the receipt
/// still names how the turn ended and what was saved.
#[test]
fn an_own_branch_turns_receipt_reads_the_ledger_no_more() {
    let t = Temp::new();
    let (store, git) = branch_project(&t, true);
    let _hook = hooks::install(store.clone(), fake("cards-edit-check"));
    let mate = Teammate { runs_in: "accept-edits".into(), ..codex(&t) };
    let started = send(Send { teammate: mate, conversation: None, prompt: "Write the notes. Then stop.".into(), model: None, effort: None }).unwrap();
    finished(&started.conversation_id);
    let path = path_of(&t, &started.conversation_id);
    let passes = crate::ledger_write::counts::whole_reads(&path);
    assert!(passes <= PASSES, "the turn's end passed over its whole ledger {passes} times");
    let saved = receipts(&path);
    assert_eq!(saved.len(), 1);
    assert!(saved[0]["message"].as_str().unwrap().starts_with("Saved this turn on locust/codec as "), "{}", saved[0]);
    let trailers = git(&["log", "-1", "--format=%B", "locust/codec"]);
    assert!(trailers.contains("Locust-Turn: completed"), "{trailers}");
    let read = crate::ledger::read_ledger(&path).unwrap();
    assert!(read.issues.is_empty() && !read.unreadable);
}
