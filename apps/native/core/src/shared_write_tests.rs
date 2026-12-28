//! Two independent processes writing the same Native file, with a deterministic
//! hold at the first writer's actual final-save boundary. The second probes the
//! same lock without waiting. Without a transaction lock it finishes before the
//! first writes; with it, it signals contention and waits for the first.
//! This avoids a test whose success depends on a lucky scheduler interleaving.
use crate::store::Store;
use serde_json::json;
use std::{fs, path::{Path, PathBuf}, process::{Child, Command}, time::{Duration, Instant}};

const CHILD: &str = "shared_write_tests::a_writer_child";
const ROOT: &str = "LOCUST_SHARED_WRITE_TEST_ROOT";
const FILE: &str = "LOCUST_SHARED_WRITE_TEST_FILE";
const SIDE: &str = "LOCUST_SHARED_WRITE_TEST_SIDE";

fn signal(path: &Path, name: &str) {
    fs::write(path.join(name), []).unwrap();
}
fn wait_for(path: &Path, names: &[&str]) {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        if names.iter().any(|name| path.join(name).exists()) { return; }
        assert!(Instant::now() < until, "the other writer did not reach {names:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Hook from each actual writer's last save, not a stand-in for a writer.
pub(crate) fn before_save(store: &Store, file: &str) {
    if std::env::var(SIDE).as_deref() != Ok("a")
        || std::env::var(FILE).as_deref() != Ok(file) { return; }
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else { return };
    if store.root() != root.join("native").canonicalize().unwrap() { return; }
    signal(&root, "a-read");
    wait_for(&root, &["a-release"]);
}

fn write(store: &Store, file: &str, side: &str) {
    match file {
        "teammates.json" => crate::people::record_owner(store, &format!("m_{side}"), "tm_owner").unwrap(),
        "memories.json" => crate::people::add_memory(
            store, &format!("Fixture fact {side}"), None, "workspace", "ws_fixture", json!({"name":"you"}), "kept"
        ).unwrap(),
        "rooms.json" => { crate::room_store::create(store, &format!("Room {side}"), &["tm_owner".to_owned()]).unwrap(); }
        "routines.json" => crate::routines::save(store, json!({
            "name":format!("Routine {side}"),"steps":["A step"],"teammateId":"tm_owner","workspaceId":"ws_fixture"
        })).unwrap(),
        "groups.json" => { crate::groups::create_group(store, &format!("Group {side}")).unwrap(); }
        "approval-rules.json" => {
            use crate::approval_rules::{ApprovalRuleDraft, RuleEffect, RuleKind};
            crate::approval_rule_store::add(store, ApprovalRuleDraft {
                effect: RuleEffect::Deny, kind: RuleKind::Command, pattern: format!("echo {side}"),
                teammate_id: None, folder: None
            }).unwrap();
        }
        "conversation-references.json" => {
            let path = store.root().join(format!("fixture-{side}"));
            fs::create_dir_all(&path).unwrap();
            crate::references::add_folder(store, &path).unwrap();
        }
        _ => unreachable!(),
    }
}

#[test]
fn a_writer_child() {
    let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else { return };
    let side = std::env::var(SIDE).unwrap();
    let file = std::env::var(FILE).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    if side == "b" {
        let probe = fs::OpenOptions::new().create(true).truncate(false).write(true)
            .open(store.root().join(format!("{file}.lock"))).unwrap();
        match probe.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                // Parent may now let the first writer finish; don't wait for our save under contention.
                signal(&root, "b-waiting");
            }
            Err(error) => panic!("could not probe test gate: {error}"),
        }
        drop(probe);
    }
    write(&store, &file, &side);
    signal(&root, &format!("{side}-done"));
}

// On panic, kill the held child instead of leaving a process behind for 30 seconds.
struct Worker(Child);
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn start(root: &Path, file: &str, side: &str) -> Worker {
    Worker(Command::new(std::env::current_exe().unwrap())
        .args(["--exact", CHILD, "--nocapture"])
        .env(ROOT, root).env(FILE, file).env(SIDE, side)
        .spawn().unwrap())
}
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> (Self, Store) {
        let root = std::env::temp_dir().join(format!("shared-write-{}", crate::native::uuid_v4().unwrap()));
        fs::create_dir_all(root.join("native")).unwrap();
        fs::create_dir_all(root.join("electron")).unwrap();
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        (Self(root), store)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn both_keep_their_change(file: &str, records: &str) {
    let (fixture, store) = Fixture::new();
    if file == "routines.json" {
        store.save_json("teammates.json", &json!({
            "schemaVersion":1,"teammates":[{"teammateId":"tm_owner","name":"Fixture","role":"Custom","hue":"blue","createdAt":"2026-11-01T00:00:00Z",
            "route":{"runtime":"codex","model":"account-default","mode":"ask","effort":"high"}}],
            "missionOwners":{},"settings":{}
        })).unwrap();
    }
    let mut a = start(&fixture.0, file, "a");
    wait_for(&fixture.0, &["a-read"]);
    let mut b = start(&fixture.0, file, "b");
    wait_for(&fixture.0, &["b-waiting", "b-done"]);
    signal(&fixture.0, "a-release");
    assert!(a.0.wait().unwrap().success());
    assert!(b.0.wait().unwrap().success());
    let raw = fs::read(store.root().join(file)).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    let kept = &saved[records];
    let count = kept.as_array().map(Vec::len).or_else(|| kept.as_object().map(|m| m.len())).unwrap();
    assert_eq!(count, 2, "{file}: both admitted writes must survive; {kept}");
    assert!(!store.electron().join(file).exists());
}

#[test]
fn two_processes_keep_both_mission_owners() { both_keep_their_change("teammates.json", "missionOwners"); }
#[test]
fn two_processes_keep_both_memories() { both_keep_their_change("memories.json", "memories"); }
#[test]
fn two_processes_keep_both_rooms() { both_keep_their_change("rooms.json", "rooms"); }
#[test]
fn two_processes_keep_both_routines() { both_keep_their_change("routines.json", "routines"); }
#[test]
fn two_processes_keep_both_groups() { both_keep_their_change("groups.json", "groups"); }
#[test]
fn two_processes_keep_both_approval_rules() { both_keep_their_change("approval-rules.json", "rules"); }
#[test]
fn two_processes_keep_both_references() { both_keep_their_change("conversation-references.json", "items"); }

#[test]
fn a_killed_writer_releases_the_index_gate_without_removing_the_lock_file() {
    let (fixture, store) = Fixture::new();
    let file = "teammates.json";
    let mut a = start(&fixture.0, file, "a");
    wait_for(&fixture.0, &["a-read"]);
    let path = store.root().join(format!("{file}.lock"));
    assert!(path.exists(), "the actual writer has acquired its persistent lock file");
    // The lock is an operating system lease, not an in-memory flag or a PID file.
    assert!(a.0.kill().is_ok());
    let _ = a.0.wait().unwrap();
    crate::people::record_owner(&store, "m_after", "tm_owner").unwrap();
    assert_eq!(crate::people::team(&store).unwrap()["missionOwners"], json!({"m_after":"tm_owner"}));
    assert!(path.exists(), "never unlink a file other callers may already have open");
}

#[test]
fn a_held_writer_gate_does_not_hold_up_index_readers() {
    let (_fixture, store) = Fixture::new();
    let room = crate::room_store::create(&store, "Fixture", &["tm_owner".to_owned()]).unwrap();
    let group = crate::groups::create_group(&store, "Fixture").unwrap();
    crate::people::record_owner(&store, "m_1", "tm_owner").unwrap();
    crate::people::add_memory(&store, "Fixture fact", None, "workspace", "ws_fixture", json!({"name":"you"}), "kept").unwrap();
    let _ = crate::routines::list(&store).unwrap();
    let _ = crate::approval_rule_store::list(&store).unwrap();
    let _ = crate::references::select(&store, None, None).unwrap();

    let gates: Vec<_> = ["rooms.json", "groups.json", "teammates.json", "memories.json",
        "routines.json", "approval-rules.json", "conversation-references.json"]
        .iter().map(|name| crate::shared_write::lock(&store, name).unwrap()).collect();
    assert_eq!(crate::room_store::list(&store).unwrap()[0].room_id, room.room_id);
    assert!(crate::room_store::get(&store, &room.room_id).unwrap().is_some());
    assert_eq!(crate::groups::load_groups(&store).unwrap().groups[0].group_id, group.group_id);
    assert_eq!(crate::people::team(&store).unwrap()["missionOwners"]["m_1"], "tm_owner");
    assert_eq!(crate::people::memories(&store).unwrap()["memories"].as_array().unwrap().len(), 1);
    assert_eq!(crate::routines::list(&store).unwrap()["routines"], json!([]));
    assert!(crate::approval_rule_store::list(&store).unwrap().is_empty());
    assert!(crate::references::select(&store, None, None).unwrap().is_empty());
    drop(gates);
}

#[test]
fn a_busy_writer_returns_plainly_and_changes_nothing() {
    let (_fixture, store) = Fixture::new();
    crate::people::record_owner(&store, "m_1", "tm_owner").unwrap();
    let before = fs::read(store.root().join("teammates.json")).unwrap();
    let gate = crate::shared_write::lock(&store, "teammates.json").unwrap();
    let started = Instant::now();
    let refusal = crate::people::record_owner(&store, "m_2", "tm_owner").unwrap_err();
    assert!(refusal.contains("Another Locust") && refusal.contains("Nothing was changed"), "{refusal}");
    // Give a busy OS extra headroom; the actual timeout is in shared_write's two-second gate.
    assert!(started.elapsed() < Duration::from_secs(30));
    assert_eq!(fs::read(store.root().join("teammates.json")).unwrap(), before);
    drop(gate);
    crate::people::record_owner(&store, "m_2", "tm_owner").unwrap();
}

#[test]
fn a_read_does_not_reseed_a_zero_byte_index_while_a_writer_is_holding_it() {
    let (_fixture, store) = Fixture::new();
    let file = "memories.json";
    fs::write(store.root().join(file), []).unwrap();
    fs::write(store.electron().join(file), br#"{"schemaVersion":1,"memories":[]}"#).unwrap();
    let gate = crate::shared_write::lock(&store, file).unwrap();
    assert!(crate::people::memories(&store).is_err(), "read-side repair cannot bypass the writer");
    assert_eq!(fs::read(store.root().join(file)).unwrap(), b"");
    drop(gate);
    // A writer can itself repair the zero-byte legacy file while holding the lock; no nested lock.
    crate::people::add_memory(&store, "Fixture fact", None, "workspace", "ws_fixture", json!({"name":"you"}), "kept").unwrap();
    assert_eq!(crate::people::memories(&store).unwrap()["memories"].as_array().unwrap().len(), 1);
    assert_eq!(fs::read(store.electron().join(file)).unwrap(), br#"{"schemaVersion":1,"memories":[]}"#);
}

#[test]
fn a_writer_held_in_one_data_folder_does_not_hold_up_another_folders() {
    let (_fixture, store) = Fixture::new();
    let (_other_fixture, other) = Fixture::new();
    let held = crate::people::hold_writes_for(&store).unwrap();
    let other_saved = std::rc::Rc::new(std::cell::Cell::new(false));
    let saved = other_saved.clone();
    // While one writer waits its turn in the first folder, the second folder's writer goes straight through.
    crate::shared_write::on_contention_for_test(move || {
        crate::people::record_owner(&other, "m_b", "tm_owner").unwrap();
        saved.set(true);
    });
    assert!(crate::people::record_owner(&store, "m_a", "tm_owner").is_err(), "the held folder is not written");
    assert!(other_saved.get());
    drop(held);
    crate::people::record_owner(&store, "m_a", "tm_owner").unwrap();
}

/// A program being started holds a copy of every open file until it is running. The copy must not keep a save waiting
/// once the writer before it is done.
#[test]
fn a_lock_let_go_is_free_while_a_program_being_started_still_holds_the_file() {
    let (_fixture, store) = Fixture::new();
    for waits in [true, false] {
        let take = if waits { crate::shared_write::lock } else { crate::shared_write::try_lock };
        let held = take(&store, "routines.json").unwrap();
        let _copy = held.try_clone().unwrap();
        assert!(crate::shared_write::try_lock(&store, "routines.json").is_err(), "held while it is being written");
        drop(held);
        assert!(crate::shared_write::try_lock(&store, "routines.json").is_ok(), "the writer let go");
    }
}

/// A lock that is let go only when its file closes stays taken while a program being started holds a copy of the file.
/// So each lock on a file is handed to a type whose drop unlocks it: `Locked`, or one with the same drop.
#[test]
fn every_lock_on_a_file_is_let_go_by_name() {
    // Locks in memory, no file behind them.
    const MEMORY: [&str; 10] = ["side.try_lock", "self.serial.", "self.wire.", "self.inner.", "self.look_gate.", "self.fix_actions.",
        "self.changing.", "self.ticking.", "self.copy_actions.", "COMPARE_WRITES."];
    fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() { walk(&path, out); }
            else if path.extension().is_some_and(|e| e == "rs") && !path.to_string_lossy().contains("test") { out.push(path); }
        }
    }
    let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    walk(&core.join("src"), &mut files);
    walk(&core.join("../src"), &mut files);
    let (mut seen, mut kept) = (0, Vec::new());
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<_> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let taken = [".try_lock()", ".try_lock_shared()"].iter().any(|call| line.contains(call));
            if !taken || line.contains("assert!") || MEMORY.iter().any(|name| line.contains(name)) { continue; }
            seen += 1;
            let after = lines[i..lines.len().min(i + 30)].join("\n");
            // Or the file was wrapped before it was locked: a field whose own type is `Locked`.
            let owner = line.split(".try_lock").next().unwrap().rsplit(['.', ' ', '(', '!']).next().unwrap();
            let wrapped = line.contains(&format!("self.{owner}.try_lock"))
                && lines.iter().any(|l| l.trim().trim_start_matches("pub ") == format!("{owner}: crate::shared_write::Locked,"));
            if !wrapped && !["Locked::new(", "Lease(file)", "ReceiptLock("].iter().any(|held| after.contains(held)) {
                kept.push(format!("{}:{}", file.display(), i + 1));
            }
        }
    }
    assert!(seen >= 18, "the scan still finds the locks: {seen}");
    assert!(kept.is_empty(), "let go only when the file closes; hand it to shared_write::Locked: {kept:#?}");
}
