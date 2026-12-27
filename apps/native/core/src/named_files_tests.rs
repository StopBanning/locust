//! Electron `main/a-file-written-elsewhere-opens.test.ts`: what a turn names as its own, and the host's lookup in its own
//! ledger. The events are that turn's, from Colin's ledger (2026-10-18): the patch's target as a whole path, the handover
//! in fragments. The cases that ask the host's whole decision are in the app's `src/named_file_tests.rs`.
use super::*;
use serde_json::json;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(not(windows))]
const REPORT: &str = "/work/scratch/toaster-review2/Codex.md";
#[cfg(windows)]
const REPORT: &str = r"c:\work\scratch\toaster-review2\codex.md";
#[cfg(not(windows))]
const NEVER_NAMED: &str = "/home/someone/.ssh/id_rsa";
#[cfg(windows)]
const NEVER_NAMED: &str = r"c:\home\someone\.ssh\id_rsa";

// Synthetic whole paths, not paths read from the host. Electron
// named-files.ts:40–51 accepts a drive-rooted path on Windows, normalizes
// separators and case; the negative network/relative examples stay as-is.
fn host_path(unix:&str)->String{
    #[cfg(windows)]
    return format!("c:{}",unix.replace('/',"\\"));
    #[cfg(not(windows))]
    unix.to_owned()
}

fn event(sequence: u64, kind: &str, payload: Value) -> Value {
    let mut payload = payload;
    payload["evidence"] = json!({"redacted": false});
    json!({"id": format!("run_review:{sequence}"), "runId": "run_review", "missionId": "mission_review", "sequence": sequence,
        "type": kind, "occurredAt": "2026-10-18T20:00:00.000Z", "sourceAdapter": "codex", "payload": payload})
}
fn said(sequence: u64, text: &str, last: bool) -> Value {
    event(sequence, "message.delta", json!({"itemId": "msg_1", "operation": "append", "text": text, "final": last}))
}
fn step(sequence: u64, kind: &str, command: &str, status: Option<&str>) -> Value {
    let mut p = json!({"itemId": "item_patch", "toolKind": "fileChange", "name": "apply_patch", "command": command,
        "phase": if kind == "tool.started" { "started" } else { "completed" }});
    if let Some(s) = status {
        p["status"] = json!(s);
    }
    event(sequence, kind, p)
}
fn wrote() -> Vec<Value> {
    vec![step(1, "tool.started", REPORT, None), step(2, "tool.completed", REPORT, Some("completed"))]
}
fn handed_over() -> Vec<Value> {
    vec![
        said(3, "The review found four issues.\n\n<locust-", false),
        said(4, &format!("file>\n{REPORT} :: Review findings, evidence, fixes and verification limits\n</locust-file>"), true),
    ]
}
fn the_turn() -> Vec<Value> {
    [wrote(), handed_over()].concat()
}
fn key(path: &str) -> Vec<String> {
    vec![named_file_key(path).unwrap()]
}

// ---- what a turn names as its own --------------------------------------------------------------------------------

// case: names the file its finished step wrote and the file it handed over, as one file
#[test]
fn names_the_file_its_finished_step_wrote_and_the_file_it_handed_over_as_one_file() {
    assert_eq!(files_named_in(&the_turn()), key(REPORT));
    // The handover alone, in its own spelling, is the same file.
    assert_eq!(files_named_in(&handed_over()), key(REPORT));
    assert_eq!(files_named_in(&wrote()), key(REPORT));
    // A message rewritten whole names what it says at the end, not what it said before.
    let replaced = vec![
        said(1, &format!("<locust-file>\n{}\n</locust-file>",host_path("/work/scratch/draft.md")), false),
        event(2, "message.delta", json!({"itemId": "msg_1", "operation": "replace", "text": format!("<locust-file>\n{REPORT}\n</locust-file>"), "final": true})),
    ];
    assert_eq!(files_named_in(&replaced), key(REPORT));
    // One spelling per file: resolved.
    assert_eq!(named_file_key(&host_path("/work/scratch/./x/../toaster-review2/Codex.md")).as_deref(), Some(REPORT));
}

// case: names nothing for a step that was declined, failed, or never finished
#[test]
fn names_nothing_for_a_step_that_was_declined_failed_or_never_finished() {
    assert!(files_named_in(&[step(1, "tool.started", REPORT, None)]).is_empty());
    assert!(files_named_in(&[step(1, "tool.failed", REPORT, None)]).is_empty());
    assert!(files_named_in(&[step(1, "tool.completed", REPORT, Some("declined"))]).is_empty());
    for status in ["Refused", "denied", "rejected", "failed", "error", "cancelled"] {
        assert!(files_named_in(&[step(1, "tool.completed", REPORT, Some(status))]).is_empty(), "{status}");
    }
    // A finished step with no status at all names its target.
    assert_eq!(files_named_in(&[step(1, "tool.completed", REPORT, None)]), key(REPORT));
}

// case: does not read a shell command for paths, nor take a network path or a relative one
#[test]
fn does_not_read_a_shell_command_for_paths_nor_take_a_network_path_or_a_relative_one() {
    let shell = format!("powershell -Command \"Get-Content '{REPORT}'\"");
    assert!(files_named_in(&[step(1, "tool.completed", &shell, Some("completed"))]).is_empty());
    assert!(files_named_in(&[step(1, "tool.completed", "\\\\server\\share\\report.md", Some("completed"))]).is_empty());
    assert!(files_named_in(&[said(1, "<locust-file>\n//server/share/report.md\ndocs/report.md\n</locust-file>", true)]).is_empty());
    assert_eq!(named_file_key("\\\\?\\C:\\x.md"), None);
    // A step's target that is a path line by line names each line that is one; a line in a sentence names nothing.
    let lines = format!("{REPORT}\nsee {NEVER_NAMED}\n");
    assert_eq!(files_named_in(&[step(1, "tool.completed", &lines, Some("completed"))]), key(REPORT));
    // Nothing past 400 characters, and nothing with a control character in it.
    let root=host_path("/");
    let long = format!("{root}{}", "a".repeat(400-root.len()));
    assert!(named_file_key(&long).is_some());
    assert_eq!(named_file_key(&format!("{long}a")), None);
    assert_eq!(named_file_key(&host_path("/work/a\u{7}b.md")), None);
    assert_eq!(named_file_key("   "), None);
}

// case: reads a handover only from what the teammate said, never a file block quoted in code
#[test]
fn reads_a_handover_only_from_what_the_teammate_said_never_a_file_block_quoted_in_code() {
    let quoted = format!("Write it like this:\n\n```\n<locust-file>\n{REPORT}\n</locust-file>\n```");
    assert!(files_named_in(&[said(1, &quoted, true)]).is_empty());
}

// ---- the host's lookup in its own ledger -------------------------------------------------------------------------

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Ledger(PathBuf);
impl Drop for Ledger {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
impl Ledger {
    /// A ledger folder holding `mission_review`, created as the turn was, in `workspace_id`'s folder.
    fn new(workspace_id: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("locust-named-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let head = json!({"schemaVersion": 1, "recordType": "mission.created", "metadata": {
            "missionId": "mission_review", "runId": "run_review",
            "prompt": "Review the Toaster changes and write the report to D:\\work\\scratch\\toaster-review2\\Codex.md",
            "runtime": "codex", "model": "gpt-6.1-sol", "requestedRouteId": "codex:gpt-6.1-sol", "resolvedRouteId": "codex:gpt-6.1-sol",
            "cliVersion": "0.160.0", "workspaceId": workspace_id, "createdAt": "2026-10-18T20:00:00.000Z",
            "sandbox": "workspace-write", "executionPolicyVersion": 1}});
        std::fs::write(dir.join("mission_review.jsonl"), format!("{head}\n")).unwrap();
        Self(dir)
    }
    fn append(&self, events: &[Value]) {
        let mut f = std::fs::OpenOptions::new().append(true).open(self.0.join("mission_review.jsonl")).unwrap();
        for e in events {
            writeln!(f, "{}", json!({"schemaVersion": 1, "recordType": "mission.event", "event": e})).unwrap();
        }
    }
    fn dirs(&self) -> Vec<PathBuf> {
        vec![self.0.clone()]
    }
}

// case: finds a file handed over while the turn is still running
#[test]
fn finds_a_file_handed_over_while_the_turn_is_still_running() {
    let ledger = Ledger::new("ws_claude");
    ledger.append(&[said(1, "Working on it. ", false)]);
    assert!(!named_by_a_teammate(&ledger.dirs(), REPORT, &[]));
    // The same record, grown: the cache reads a changed file again.
    ledger.append(&[
        said(2, "The review found four issues.\n\n<locust-", false),
        said(3, &format!("file>\n{REPORT} :: Review findings\n</locust-file>"), true),
    ]);
    assert!(named_by_a_teammate(&ledger.dirs(), REPORT, &[]));
}

// case: stops opening it once the conversation is deleted
#[test]
fn stops_opening_it_once_the_conversation_is_deleted() {
    let ledger = Ledger::new("ws_claude");
    ledger.append(&the_turn());
    assert!(named_by_a_teammate(&ledger.dirs(), REPORT, &[]));
    assert!(!named_by_a_teammate(&ledger.dirs(), NEVER_NAMED, &[]));
    std::fs::remove_file(ledger.0.join("mission_review.jsonl")).unwrap();
    assert!(!named_by_a_teammate(&ledger.dirs(), REPORT, &[]));
}

// ---- a file handed over by a path from the folder its turn ran in (0.868) ----------------------------------------

#[cfg(not(windows))]
const FOLDER: &str = "/work/now-coding";
#[cfg(windows)]
const FOLDER: &str = r"c:\work\now-coding";
#[cfg(not(windows))]
const ELSEWHERE_FOLDER: &str = "/work/other";
#[cfg(windows)]
const ELSEWHERE_FOLDER: &str = r"c:\work\other";
#[cfg(not(windows))]
const WORKTREE_REPORT: &str = "/work/locust-wt/spotify-artist/REPORT.md";
#[cfg(windows)]
const WORKTREE_REPORT: &str = r"c:\work\locust-wt\spotify-artist\report.md";
fn handed_relative() -> Vec<Value> {
    vec![said(
        1,
        "Committed on `exec/spotify-artist`.\n\n<locust-file>\n../locust-wt/spotify-artist/REPORT.md :: Implementation and verification limits\n</locust-file>",
        true,
    )]
}
fn relative_ledger() -> Ledger {
    let ledger = Ledger::new(&crate::workspace_settings::workspace_id_for(Path::new(FOLDER)));
    ledger.append(&handed_relative());
    ledger
}

// case: keeps the relative path a file block hands over, and no whole path for it
#[test]
fn keeps_the_relative_path_a_file_block_hands_over_and_no_whole_path_for_it() {
    assert_eq!(relative_files_named_in(&handed_relative()), vec!["../locust-wt/spotify-artist/REPORT.md".to_owned()]);
    assert!(files_named_in(&handed_relative()).is_empty());
    assert!(relative_files_named_in(&[said(1, "<locust-file>\n//server/share/report.md\n</locust-file>", true)]).is_empty());
    // A whole path is not a relative one; a drive spelling is never one.
    assert!(relative_files_named_in(&[said(1, &format!("<locust-file>\n{REPORT}\nC:/x.md\n</locust-file>"), true)]).is_empty());
    assert_eq!(relative_named_key(FOLDER, "../locust-wt/spotify-artist/REPORT.md").as_deref(), Some(WORKTREE_REPORT));
}

// case: resolves it against that folder only, never another one it knows
#[test]
fn resolves_it_against_that_folder_only_never_another_one_it_knows() {
    let ledger = relative_ledger();
    // From the other folder the same words would name /work/locust-wt/... too, so ask for a file only another folder
    // resolves to.
    let from_other = host_path("/locust-wt/spotify-artist/REPORT.md");
    assert!(!named_by_a_teammate(&ledger.dirs(), &from_other, &[FOLDER.into(), host_path("/work/deep/other")]));
    // And without the folder it ran in among the known ones, nothing counts.
    assert!(!named_by_a_teammate(&ledger.dirs(), WORKTREE_REPORT, &[ELSEWHERE_FOLDER.into()]));
    assert!(!named_by_a_teammate(&ledger.dirs(), WORKTREE_REPORT, &[]));
    // The control: with it, the file counts.
    assert!(named_by_a_teammate(&ledger.dirs(), WORKTREE_REPORT, &[ELSEWHERE_FOLDER.into(), FOLDER.into()]));
}

fn write_named_ledger(dir: &Path, index: usize, handover: Option<&str>, running: bool, mtime_secs: u64) -> PathBuf {
    let id = format!("named_{index:05}");
    let head = json!({"schemaVersion": 1, "recordType": "mission.created", "metadata": {
        "missionId": id, "runId": format!("run_{index}"), "prompt": "Task", "runtime": "codex",
        "model": "gpt-6.1-sol", "requestedRouteId": "codex:gpt-6.1-sol", "resolvedRouteId": "codex:gpt-6.1-sol",
        "cliVersion": "0.160.0", "workspaceId": "ws_test", "createdAt": "2026-10-18T20:00:00.000Z",
        "sandbox": "workspace-write", "executionPolicyVersion": 1}});
    let path = dir.join(format!("{id}.jsonl"));
    let mut f = std::fs::File::create(&path).unwrap();
    writeln!(f, "{head}").unwrap();
    if let Some(target) = handover {
        let ev = said(1, &format!("<locust-file>\n{target}\n</locust-file>"), true);
        writeln!(f, "{}", json!({"schemaVersion": 1, "recordType": "mission.event", "event": ev})).unwrap();
    }
    let kind = if running { "run.started" } else { "run.completed" };
    writeln!(f, "{}", json!({"schemaVersion": 1, "recordType": "mission.event", "event": event(2, kind, json!({}))})).unwrap();
    let mtime = UNIX_EPOCH + std::time::Duration::from_secs(mtime_secs);
    f.set_modified(mtime).unwrap();
    path
}

#[test]
fn named_files_cache_stops_growing_past_electron_file_limit_and_keeps_newest_and_running() {
    let dir = std::env::temp_dir().join(format!("locust-named-cap-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let _cleanup = Ledger(dir.clone());
    let base = 1_700_000_000u64;
    let old=host_path("/work/old.md");
    let live=host_path("/work/live.md");
    let new=host_path("/work/new.md");
    for i in 0..2_020usize {
        let target = match i {
            0 => Some(old.as_str()),
            2_015 => Some(live.as_str()),
            2_019 => Some(new.as_str()),
            _ => None,
        };
        write_named_ledger(&dir, i, target, i == 2_015, base + i as u64);
    }
    let dirs = vec![dir.clone()];
    assert!(named_by_a_teammate(&dirs, &new, &[]));
    assert!(named_by_a_teammate(&dirs, &live, &[]));
    let in_dir = lock(cache()).keys().filter(|p| p.starts_with(&dir)).count();
    assert_eq!(in_dir, 2_000, "named_files::CACHE must stop at Electron's 2,000 newest per folder");
    assert!(!lock(cache()).contains_key(&dir.join("named_00000.jsonl")));
    assert!(lock(cache()).contains_key(&dir.join("named_02019.jsonl")));
    assert!(lock(cache()).contains_key(&dir.join("named_02015.jsonl")));
}

#[test]
fn a_running_turn_that_writes_a_handover_is_found_when_folder_is_past_the_limit() {
    let dir = std::env::temp_dir().join(format!("locust-named-live-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let _cleanup = Ledger(dir.clone());
    let base = 1_700_100_000u64;
    for i in 0..2_005usize {
        write_named_ledger(&dir, i, None, false, base + i as u64);
    }
    let dirs = vec![dir.clone()];
    let late=host_path("/work/late-handover.md");
    assert!(!named_by_a_teammate(&dirs, &late, &[]));

    // An older conversation gets a new running handover, bumping its mtime to the newest.
    let path = dir.join("named_00000.jsonl");
    let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    let ev = said(3, &format!("<locust-file>\n{late}\n</locust-file>"), true);
    writeln!(f, "{}", json!({"schemaVersion": 1, "recordType": "mission.event", "event": ev})).unwrap();
    f.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(base + 5_000)).unwrap();
    drop(f);

    assert!(named_by_a_teammate(&dirs, &late, &[]), "live turn handover must not be dropped");
}

#[test]
fn job225_named_file_cache_has_a_cross_profile_limit_without_losing_any_proof() {
    let dir = std::env::temp_dir().join(format!("locust-named-budget-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    let _cleanup = Ledger(dir.clone());
    let here = dir.join("here");
    let other = dir.join("other");
    std::fs::create_dir_all(&here).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let own=host_path("/work/own-proof.md");
    let remote_name=host_path("/work/remote-proof.md");
    let path = write_named_ledger(&here, 1, Some(&own), false, 1_700_000_000);
    let remote = write_named_ledger(&other, 2, Some(&remote_name), false, 1_700_000_000);
    let entry = read_entry(&path, (0, 0));
    let remote_entry = read_entry(&remote, (0, 0));
    let mut held = HashMap::new();
    keep_entry(&mut held, remote.clone(), remote_entry, std::slice::from_ref(&other), 1);
    keep_entry(&mut held, path.clone(), entry.clone(), std::slice::from_ref(&here), 1);
    assert_eq!(held.len(), 1);
    assert!(held.get(&path).unwrap().named.contains(&named_file_key(&own).unwrap()));
    let another = here.join("another.jsonl");
    keep_entry(&mut held, another, entry, std::slice::from_ref(&here), 1);
    assert_eq!(held.len(), 1);
    // Eviction is only of the memo. The same real read still proves a file in either profile.
    assert!(named_by_a_teammate(&[other], &remote_name, &[]));
    assert!(named_by_a_teammate(&[here], &own, &[]));
}
