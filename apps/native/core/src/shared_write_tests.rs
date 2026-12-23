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
        if probe.try_lock().is_err() {
            // Parent may now let the first writer finish; don't wait for our save under contention.
            signal(&root, "b-waiting");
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
