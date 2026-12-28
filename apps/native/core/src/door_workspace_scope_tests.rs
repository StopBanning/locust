//! Electron main/index.ts:10387–10399: an app's list is limited to the project
//! Locust has open, the newest turn of each conversation (at most 20).
use super::*;
use crate::ledger_write::{Continuation, LedgerWriter};

struct Fixture {
    root: PathBuf,
    store: Store,
    a: PathBuf,
    b: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        // Canonicalize so the receipt and the recorded workspace use the same
        // spelling, including on systems where /tmp is a symlink.
        let root = super::tests::temp("workspace-scope").canonicalize().unwrap();
        let a = root.join("project-a");
        let b = root.join("project-b");
        for folder in [&a, &b] { std::fs::create_dir_all(folder).unwrap(); }
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        Self { root, store, a, b }
    }

    fn write_turn(&self, id: &str, workspace: Option<&Path>, cwd: &Path, parent: Option<&str>) {
        let scope = workspace.map(crate::workspace_settings::workspace_id_for).unwrap_or_else(|| "native".into());
        let parent = parent.map(|id| Continuation { mission_id: id.into(), thread: None });
        let mut ledger = LedgerWriter::create_runtime_with(
            &self.store, id, &format!("Title of {id}"), "fixture-model", "fixture-agent",
            "codex", &[], parent.as_ref(), &json!({"workspaceId":scope, "cwd":cwd}),
        ).unwrap();
        ledger.append("run.completed", json!({}), None).unwrap();
    }

    fn choose(&self, folder: &Path) {
        crate::native::set_open_folder(&self.store, folder).unwrap();
    }

    fn cloud_rows(&self) {
        self.store.save_json("claude-cloud.json", &json!({"sessions":[
            {"id":"cc_a1","startedAt":"2026-01-01T00:00:01Z", "prompt":"Cloud in A", "folder":self.a},
            {"id":"cc_b1","startedAt":"2026-01-01T00:00:02Z", "prompt":"Cloud in B", "folder":self.b}
        ]})).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

fn ids(rows: &Value) -> Vec<&str> {
    let mut ids: Vec<_> = rows.as_array().unwrap().iter().map(|r| r["conversation_id"].as_str().unwrap()).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn the_live_door_lists_only_the_open_projects_newest_turns() {
    let f = Fixture::new();
    let _engine = crate::native::hooks::install(f.store.clone(), None);
    f.choose(&f.a);
    // A turn on a copy of A is still part of A, regardless of cwd. B's
    // recorded workspace controls admission even when its cwd is in A.
    f.write_turn("mission_a_first", Some(&f.a), &f.a, None);
    f.write_turn("mission_a_tip", Some(&f.a), &f.b, Some("mission_a_first"));
    f.write_turn("mission_b", Some(&f.b), &f.a, None);
    f.write_turn("mission_unknown", None, &f.a, None);
    f.cloud_rows();
    let door = Door::for_store(f.store.clone(), "fixture-locust");
    assert!(door.set_enabled(true).settings.enabled);
    assert!(door.set_conversations(true).settings.conversations);
    let client = crate::cli_client::LocustClient::new(f.store.root());

    // The caller cannot change the project by supplying an extra argument.
    let list = || client.call("list_conversations", json!({"workspaceId":crate::workspace_settings::workspace_id_for(&f.b)})).unwrap();
    let in_a = list();
    assert_eq!(ids(&in_a), ["cc_a1", "mission_a_tip"], "only A's rows may leave the door");
    let tip = in_a.as_array().unwrap().iter().find(|r| r["conversation_id"] == "mission_a_tip").unwrap();
    assert_eq!(tip["folder"], json!(f.b));
    assert_eq!(tip["title"], "Title of mission_a_tip");
    assert_eq!(tip["state"], "completed");

    // No listener restart, and no cached scope from the previous project.
    f.choose(&f.b);
    assert_eq!(ids(&list()), ["cc_b1", "mission_b"], "the next call uses the window's new project");
    let remote = tools_from_anywhere(f.store.clone());
    let remote_rows: Value = serde_json::from_str(&remote("list_conversations", &json!({})).text).unwrap();
    assert_eq!(ids(&remote_rows), ["cc_b1", "mission_b"], "the same boundary applies to the remote door");

    // `locust status` names the open project, and lists that project's turns alone.
    let shown = client.call("cli/status", json!({})).unwrap();
    let mut turns: Vec<_> = shown["turns"].as_array().unwrap().iter().map(|t| t["missionId"].as_str().unwrap()).collect();
    turns.sort_unstable();
    assert_eq!(turns, ["mission_b"]);

    assert!(!door.set_conversations(false).settings.conversations);
    let off = bridge_call(&door.connection_path(), "list_conversations", &json!({}));
    assert!(off["content"][0]["text"].as_str().unwrap().starts_with("Off: this app sees only"));
    door.dispose();
}

#[test]
fn list_conversations_has_no_rows_without_an_open_project_or_a_readable_choice() {
    let f = Fixture::new();
    let _engine = crate::native::hooks::install(f.store.clone(), None);
    f.write_turn("mission_a", Some(&f.a), &f.a, None);
    f.cloud_rows();
    let tools = tools_over_seeing(f.store.clone());
    let list = || serde_json::from_str::<Value>(&tools.call("list_conversations", &json!({})).text).unwrap();
    assert_eq!(list(), json!([]), "no open project");

    // On first launch the native window can open Electron's remembered
    // folder, before Native has its own receipt. Both stores stay read-only.
    std::fs::create_dir_all(f.store.electron()).unwrap();
    let electron_choice = f.store.electron().join("workspace.json");
    crate::workspace_launch::write_remembered_workspace(&electron_choice, &f.a.to_string_lossy()).unwrap();
    let original = std::fs::read(&electron_choice).unwrap();
    assert_eq!(ids(&list()), ["cc_a1", "mission_a"]);
    assert_eq!(std::fs::read(&electron_choice).unwrap(), original);
    assert!(!f.store.root().join("workspace.json").exists());

    // An explicit own choice which cannot be read is not a license to
    // disclose the other app's last project.
    std::fs::write(f.store.root().join("workspace.json"), "not json").unwrap();
    assert_eq!(list(), json!([]), "unreadable native choice must not fall back");
    f.choose(&f.root.join("no-longer-there"));
    assert_eq!(list(), json!([]), "a vanished native project is not open");
}

#[test]
fn list_conversations_applies_the_twenty_row_cap_after_scoping() {
    let f = Fixture::new();
    let _engine = crate::native::hooks::install(f.store.clone(), None);
    f.choose(&f.a);
    for i in 0..21 {
        f.write_turn(&format!("mission_a_{i:02}"), Some(&f.a), &f.a, None);
    }
    for i in 0..65 {
        f.write_turn(&format!("mission_b_{i:02}"), Some(&f.b), &f.b, None);
    }
    let tools = tools_over_seeing(f.store.clone());
    let rows: Value = serde_json::from_str(&tools.call("list_conversations", &json!({})).text).unwrap();
    let returned = ids(&rows);
    assert_eq!(returned.len(), 20, "cap after the project's filter, not before");
    assert!(returned.iter().all(|id| id.starts_with("mission_a_")), "other projects never take an open project's places");
}

#[test]
fn list_conversations_checks_the_record_it_actually_reads_not_only_its_summary() {
    let f = Fixture::new();
    let _engine = crate::native::hooks::install(f.store.clone(), None);
    f.choose(&f.a);
    f.write_turn("mission_duplicate", Some(&f.b), &f.b, None);

    // An old imported copy has the same mission id but a different workspace.
    // The existing merge takes Electron's summary first when the times agree,
    // while find_ledger reads the Native file first. The summary alone is not
    // permission to send the other file's private words.
    let own = f.store.ledger_dir().unwrap().join("mission_duplicate.jsonl");
    let copy_dir = f.store.electron().join("mission-ledger");
    std::fs::create_dir_all(&copy_dir).unwrap();
    let own_ws = crate::workspace_settings::workspace_id_for(&f.b);
    let old_ws = crate::workspace_settings::workspace_id_for(&f.a);
    let content = std::fs::read_to_string(&own).unwrap();
    assert!(content.contains(&own_ws));
    std::fs::write(copy_dir.join("mission_duplicate.jsonl"), content.replace(&own_ws, &old_ws)).unwrap();
    let summary = crate::native::list_recent(20, true).unwrap().summaries.into_iter()
        .find(|s| s.mission_id == "mission_duplicate").unwrap();
    assert_eq!(summary.workspace_id.as_deref(), Some(old_ws.as_str()), "the listed summary is from the old copy");
    let tools = tools_over_seeing(f.store.clone());
    let rows: Value = serde_json::from_str(&tools.call("list_conversations", &json!({})).text).unwrap();
    assert_eq!(rows, json!([]), "an in-project summary cannot authorize a different project's record");
}
