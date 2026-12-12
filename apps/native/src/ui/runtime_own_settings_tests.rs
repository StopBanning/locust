//! Electron's renderer/its-own-settings-file.test.ts, from the real saved failed turn.
use super::*;

const HOST: &str = "Cursor Agent ended without a terminal result record.";
const EPERM: &str = r"Error: EPERM: operation not permitted, rename 'C:\Users\<home>\.cursor\cli-config.json.19620.f8d831f1-c13a-42f0-9e58-e03665f51f78.tmp' -> 'C:\Users\<home>\.cursor\cli-config.json'";

fn mounted_failure(stderr: &str) -> String {
    let failed = json!({"id": "failed", "runId": "run-error", "sequence": 1, "occurredAt": AT, "sourceAdapter": "cursor",
        "type": "run.failed", "payload": {"kind": "process-failed", "message": HOST, "runtimeTerminal": "failed",
            "process": {"exitCode": 1, "signal": null, "stderr": stderr, "stderrTruncated": false}}});
    let (dir, worker, snapshot) = read(&[failed], "cursor");
    let fail = errors(&snapshot.items);
    assert_eq!(fail.len(), 1, "the real failed-event reader keeps exactly one failure note");
    let mut s = State::default();
    team_scene(&mut s);
    let header = s.teammates[0].clone();
    s.ledger = Some(LedgerPane {
        header, conversation: Conversation { conversation_id: Some("m_err".into()), turns: vec![] },
        items: snapshot.items.clone(), dir: dir.0.clone(), worker: Some(worker), snapshot, cold_tip: None,
        due: f64::INFINITY, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    let mut rt = Runtime::new(s, |s, _| crate::thread_view(s, &Palette::new(true)), (1000., 1400.), Env::new(true, 1.0));
    rt.frame(0.0);
    let note = &fail[0];
    let matches = rt.elements().into_iter().filter_map(|el| el.text).filter(|words| words == note).count();
    assert_eq!(matches, 1, "the window mounts the recorded failure sentence once: {note}");
    fail.into_iter().next().unwrap()
}

// case: says whose file it was, because that is the part that is misread
// Electron renderer/its-own-settings-file.test.ts:41–45.
#[test]
fn the_mounted_failure_owns_the_settings_file_in_the_home_folder() {
    let note = mounted_failure(EPERM);
    assert!(note.contains("its own settings file") && note.contains("your home folder"), "the note names the runtime's file and its home: {note}");
}

// case: says the workspace was not what it was denied
// Electron renderer/its-own-settings-file.test.ts:47–49.
#[test]
fn the_mounted_failure_does_not_blame_a_workspace_denial() {
    assert!(mounted_failure(EPERM).contains("nothing in this workspace was denied to it"));
}

// case: claims nothing about what the run did before it died
// Electron renderer/its-own-settings-file.test.ts:51–57.
#[test]
fn the_mounted_failure_makes_no_unearned_workspace_guarantee() {
    let note = mounted_failure(EPERM);
    assert!(!note.contains("Nothing in the workspace has changed") && !note.contains("nothing was lost"), "the note must not promise no changes or losses: {note}");
}

// case: names the way forward, because this one is transient
// Electron renderer/its-own-settings-file.test.ts:59–61.
#[test]
fn the_mounted_failure_suggests_starting_again() {
    assert!(mounted_failure(EPERM).contains("Starting the run again usually works."));
}

// case: does not put the raw errno and two absolute paths on the card
// Electron renderer/its-own-settings-file.test.ts:63–67.
#[test]
fn the_mounted_failure_omits_errno_and_raw_paths() {
    let note = mounted_failure(EPERM);
    assert!(!note.contains(".tmp") && !note.contains("EPERM") && !note.contains(r"C:\Users"), "no errno or paths in the displayed failure: {note}");
}

// case: keeps the host sentence it is extending
// Electron renderer/its-own-settings-file.test.ts:69–71.
#[test]
fn the_mounted_failure_starts_with_its_host_sentence() {
    assert!(mounted_failure(EPERM).starts_with(HOST));
}

// case: leaves every other last word exactly as it was
// Electron renderer/its-own-settings-file.test.ts:73–86.
#[test]
fn unrelated_mounted_failures_keep_their_actual_last_word() {
    const LAST_WORD: &str = "The runtime's own last word was:";
    assert!(mounted_failure("Error: ENOENT: no such file or directory").contains(LAST_WORD));
    assert!(mounted_failure("RetriableError: [resource_exhausted]").contains("out of capacity right now"));
    assert!(mounted_failure("Error: EPERM: operation not permitted, rename 'a.txt' -> 'b.txt'").contains(LAST_WORD));
    assert!(mounted_failure("Error: EPERM: operation not permitted, open cli-config.json").contains(LAST_WORD));
}
