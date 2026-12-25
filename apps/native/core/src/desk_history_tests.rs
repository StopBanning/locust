use super::*;
use crate::ledger_write::{Continuation, LedgerWriter};

struct Fixture {
    root: PathBuf,
    store: Store,
    workspace: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-desk-history-{}", crate::invariants::unique_nanos()));
        let own = root.join("native");
        let electron = root.join("electron");
        let workspace = root.join("project");
        fs::create_dir_all(&own).unwrap();
        fs::create_dir_all(&electron).unwrap();
        fs::create_dir_all(&workspace).unwrap();
        let store = Store::new(own, electron).unwrap();
        Self { root, store, workspace }
    }

    fn answer(&self, presentation: Option<&PresentationReads>, channel: &str, args: &[Value]) -> Value {
        let args = args.iter().cloned().map(DeskValue::Json).collect::<Vec<_>>();
        let DeskValue::Json(value) = read(&self.store, &self.workspace, presentation, channel, &args).unwrap() else {
            panic!("the answer must be a JSON IPC reply");
        };
        value
    }

    fn one(&self, id: &str) -> Value {
        self.answer(None, "mission-history:read", &[json!(id)])
    }

    fn page(&self, p: &PresentationReads, args: &[Value]) -> Value {
        self.answer(Some(p), "mission-history:list", args)
    }

    /// A valid header using the actual ledger writer. The tests that put
    /// thousands of events on disk build the contiguous body in one write,
    /// rather than fsync every row in a synthetic fixture.
    fn writer(&self, id: &str, extra: &Value, parent: Option<&Continuation>) -> LedgerWriter {
        LedgerWriter::create_runtime_with(&self.store, id, "Fixture prompt", "account-default", "codex", "codex", &[], parent, extra).unwrap()
    }

    fn file(&self, id: &str) -> PathBuf {
        self.store.root().join("mission-ledger").join(format!("{id}.jsonl"))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); }
}

fn message(writer: &mut LedgerWriter, item: &str, text: &str, final_: bool, operation: &str) {
    writer.append("message.delta", json!({"itemId":item,"operation":operation,"text":text,"final":final_,
        "evidence":{"runtimeEventType":"fixture","redacted":true}}), None).unwrap();
}

// mission-history.ts:267–375,844–863: public fields only.
#[test]
fn job219_desk_history_projects_the_record_without_private_header_or_peer_fields() {
    let f = Fixture::new();
    let project_id = crate::people::workspace_id(&f.workspace);
    let parent = Continuation { mission_id: "m_prior".into(), thread: Some("private-thread".into()) };
    let mut writer = f.writer("m_one", &json!({"workspaceId":project_id,"mode":"accept-edits",
        "startedBy":{"kind":"mcp","via":"voice","folder":"/example/project","privateOwnerKey":"DO NOT SEND"},
        "privateMeta":"DO NOT SEND"}), Some(&parent));
    writer.append("message.delta", json!({"itemId":"reply","operation":"replace","text":"A reply","final":true,
        "evidence":{"runtimeEventType":"fixture","redacted":true,"raw":{"private":"DO NOT SEND"}},
        "privateInput":"DO NOT SEND"}), None).unwrap();
    writer.append("run.completed", json!({"usage":{"usd":1.25}, "process":{"exitCode":0}}), None).unwrap();
    drop(writer);
    let room = crate::workroom::Workroom::for_store(&f.store);
    let from = crate::workroom::Party { teammate_id: "mate_one".into(), name: "Fixture One".into() };
    let to = crate::workroom::Party { teammate_id: "mate_two".into(), name: "Fixture Two".into() };
    let sent = room.post(&from, "m_one", &to, "A public peer note", Some(&["private-file".into()])).unwrap();
    crate::ledger_write::append_peer_links(&f.file("m_one"), &[
        ("posted", &sent.message_id, &to.teammate_id, &sent.posted_at),
        ("received", "missing_peer", &from.teammate_id, &sent.posted_at),
    ]).unwrap();

    let answer = f.one("m_one");
    assert_eq!(answer["ok"], true, "{answer}");
    let m = &answer["data"]["mission"];
    assert_eq!(m["workspaceId"], project_id);
    assert_eq!(m["missionId"], "m_one");
    assert_eq!(m["phase"], "completed");
    assert_eq!(m["mode"], "accept-edits");
    assert_eq!(m["eventCount"], 2);
    assert_eq!(m["money"], json!({"usd":1.25}));
    assert_eq!(m["continuesFrom"], json!({"missionId":"m_prior","checkpointEpoch":1,"reason":"follow-up"}));
    assert_eq!(m["startedBy"], json!({"kind":"mcp","via":"voice","folder":"/example/project"}));
    assert_eq!(m["peerMessages"][0], json!({"messageId":sent.message_id,"direction":"posted",
        "from":{"teammateId":"mate_one","name":"Fixture One","missionId":"m_one"},
        "to":{"teammateId":"mate_two","name":"Fixture Two"},"text":"A public peer note","at":sent.posted_at}));
    assert_eq!(m["peerMessages"][1]["text"], Value::Null);
    assert_eq!(m["peerMessages"][1]["from"], json!({"teammateId":"mate_one","name":"a teammate"}));
    assert_eq!(m["events"][0]["payload"]["text"], "A reply");
    assert_eq!(m["events"][0]["payload"]["evidence"], json!({"runtimeEventType":"fixture","redacted":true}));
    let wire = m.to_string();
    for hidden in ["DO NOT SEND", "private-file", "private-thread", "executablePath", "windowSendId"] {
        assert!(!wire.contains(hidden), "the public reply carries {hidden}");
    }
    assert_eq!(m["digest"].as_str().unwrap().len(), 24);
}

// mission-history.ts:271–274, shared/event-window.ts:29–39,
// shared/messageFragments.ts:60–158: join before keeping opening+recent.
#[test]
fn job219_desk_history_joins_fragments_before_its_exact_event_window() {
    let f = Fixture::new();
    let writer = f.writer("m_long", &Value::Null, None);
    drop(writer);
    let path = f.file("m_long");
    let header: Value = serde_json::from_str(fs::read_to_string(&path).unwrap().lines().next().unwrap()).unwrap();
    let mut data = header.to_string() + "\n";
    let mut seq = 0;
    let mut append = |kind: &str, payload: Value| {
        seq += 1;
        data.push_str(&json!({"schemaVersion":header["schemaVersion"],"recordType":"mission.event","ledgerSequence":seq+1,
            "occurredAt":header["occurredAt"],"event":{"id":format!("e{seq}"),"runId":header["metadata"]["runId"],
            "missionId":"m_long","sequence":seq,"occurredAt":header["occurredAt"],"sourceAdapter":"codex",
            "type":kind,"payload":payload}}).to_string());
        data.push('\n');
    };
    append("message.delta", json!({"itemId":"reply","operation":"append","text":"first ","final":false}));
    for i in 1..=3_010 {
        append("tool.started", json!({"itemId":format!("tool_{i}"),"toolKind":"command","name":"Fixture","phase":"started"}));
    }
    append("message.delta", json!({"itemId":"reply","operation":"append","text":"last","final":true}));
    append("run.completed", json!({"process":{"exitCode":0}}));
    fs::write(path, data).unwrap();
    let row = f.one("m_long")["data"]["mission"].clone();
    let events = row["events"].as_array().unwrap();
    assert_eq!(row["eventCount"], 3_013);
    assert_eq!(row["eventsTruncated"], true);
    assert_eq!(events.len(), 3_000);
    assert_eq!(events[0]["id"], "e1");
    assert_eq!(events[0]["payload"], json!({"itemId":"reply","operation":"replace","text":"first last","final":true}));
    assert_eq!(events[749]["payload"]["itemId"], "tool_749");
    assert_eq!(events[750]["payload"]["itemId"], "tool_762");
    assert_eq!(events.last().unwrap()["type"], "run.completed");
}

#[test]
fn job219_desk_history_the_window_keeps_a_digest_only_until_that_record_moves() {
    let f = Fixture::new();
    let mut writer = f.writer("m_digest", &Value::Null, None);
    message(&mut writer, "reply", "First", false, "append");
    let p = PresentationReads { running: vec!["m_digest".into(), "m_digest".into()], ..Default::default() };
    let initial = f.page(&p, &[]);
    let m = &initial["data"]["missions"][0];
    assert_eq!(initial["ok"], true);
    assert_eq!(initial["data"]["liveMissionIds"], json!(["m_digest"]));
    assert_eq!(m["phase"], "interrupted");
    let known = json!({"m_digest":m["digest"]});
    let same = f.page(&p, &[known.clone()]);
    assert_eq!(same["data"]["missions"][0]["eventsKept"], true);
    assert_eq!(same["data"]["missions"][0]["events"], json!([]));
    message(&mut writer, "reply", " and last", true, "append");
    let newer = f.page(&p, &[known]);
    let row = &newer["data"]["missions"][0];
    assert!(row.get("eventsKept").is_none());
    assert_ne!(row["digest"], m["digest"]);
    assert_eq!(row["events"][0]["payload"]["text"], "First and last");
    assert_eq!(f.one("m_digest")["data"]["mission"]["digest"], row["digest"]);
}

#[test]
fn job219_desk_history_an_unknown_owner_unreadable_store_or_bad_id_is_refused() {
    let f = Fixture::new();
    let writer = f.writer("m_one", &Value::Null, None);
    drop(writer);
    let known = PresentationReads::default();
    let unknown = f.answer(None, "mission-history:list", &[]);
    assert_eq!(unknown, unavailable(true).to_json_lossy(), "unknown live state cannot pretend runs ended");
    assert_eq!(f.one("../outside"), unavailable(false).to_json_lossy());
    fs::rename(f.store.root().join("mission-ledger"), f.root.join("held")).unwrap();
    fs::write(f.store.root().join("mission-ledger"), "not a folder").unwrap();
    assert_eq!(f.page(&known, &[]), unavailable(true).to_json_lossy(), "a non-folder cannot return an empty list");
    fs::remove_file(f.store.root().join("mission-ledger")).unwrap();
    fs::create_dir_all(f.store.root().join("mission-ledger")).unwrap();
    fs::write(f.file("broken"), "not a ledger").unwrap();
    assert_eq!(f.page(&known, &[]), unavailable(true).to_json_lossy());
    assert_eq!(f.one("broken"), unavailable(false).to_json_lossy());
}

// mission-history.ts:25,54,66,399–426,944–965. Whole records have two caps;
// the row's identity, money and count survive either one.
#[test]
fn job219_desk_history_keeps_every_listed_identity_when_the_transcripts_exceed_budget() {
    let f = Fixture::new();
    for i in 0..22 {
        let mut writer = f.writer(&format!("m_{i:02}"), &Value::Null, None);
        if i >= 10 {
            for piece in 0..8 {
                message(&mut writer, &format!("reply_{piece}"), &"x".repeat(110_000), true, "replace");
            }
        } else {
            message(&mut writer, "reply", "Small", true, "replace");
        }
        writer.append("run.completed", json!({"usage":{"usd":0.25},"process":{"exitCode":0}}), None).unwrap();
    }
    let page = f.page(&PresentationReads::default(), &[]);
    assert_eq!(page["ok"], true, "{page}");
    let rows = page["data"]["missions"].as_array().unwrap();
    assert_eq!(rows.len(), 22);
    assert!(rows[0]["events"].as_array().is_some_and(|e| !e.is_empty()));
    let with_digest = rows.iter().filter(|m| m.get("digest").is_some()).count();
    assert!(with_digest < FULL_MISSIONS, "the byte budget cut even before the whole-record count: {with_digest}");
    assert!(rows[with_digest..].iter().all(|m| m["events"] == json!([]) && m["money"]["usd"] == 0.25 && m["eventCount"].as_u64().unwrap() >= 2));
    let last = rows.last().unwrap()["missionId"].as_str().unwrap();
    assert_eq!(f.one(last)["ok"], true, "an older row can be opened whole");
}

#[test]
fn job219_desk_history_native_copy_wins_and_a_mismatched_filename_never_names_another_turn() {
    let f = Fixture::new();
    let mut writer = f.writer("m_copy", &Value::Null, None);
    message(&mut writer, "reply", "Earlier", true, "replace");
    fs::create_dir_all(f.store.electron().join("mission-ledger")).unwrap();
    fs::copy(f.file("m_copy"), f.store.electron().join("mission-ledger/m_copy.jsonl")).unwrap();
    message(&mut writer, "reply", "Later in Native", true, "replace");
    drop(writer);
    fs::copy(f.file("m_copy"), f.file("wrong_id")).unwrap();
    let page = f.page(&PresentationReads::default(), &[]);
    assert_eq!(page["data"]["missions"].as_array().unwrap().len(), 1);
    assert_eq!(page["data"]["unreadableCount"], 1);
    assert_eq!(page["data"]["missions"][0]["events"][0]["payload"]["text"], "Later in Native");
    assert_eq!(f.one("wrong_id"), unavailable(false).to_json_lossy());
}
