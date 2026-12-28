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

fn known_empty() -> PresentationReads {
    PresentationReads { live_mission_ids: Some(Vec::new()), ..Default::default() }
}

fn message(writer: &mut LedgerWriter, item: &str, text: &str, final_: bool, operation: &str) {
    writer.append("message.delta", json!({"itemId":item,"operation":operation,"text":text,"final":final_,
        "evidence":{"runtimeEventType":"fixture","redacted":true}}), None).unwrap();
}

#[test]
fn job222_missing_panel_index_cannot_reveal_internal_prompt_to_browser_history(){
    let f=Fixture::new();
    let project=crate::people::workspace_id(&f.workspace);
    drop(f.writer("m_hidden",&json!({"workspaceId":project,"mode":"ask","startedBy":{"kind":"commit-draft"},"panelSlot":true}),None));
    drop(f.writer("m_visible",&json!({"workspaceId":project,"mode":"ask"}),None));
    assert!(!f.store.root().join("panel-runs.json").exists());
    let p=PresentationReads{live_mission_ids:Some(vec!["m_hidden".into(),"m_visible".into()]),..Default::default()};
    let page=f.page(&p,&[]);
    assert_eq!(page["ok"],true,"{page}");
    let ids:Vec<_>=page["data"]["missions"].as_array().unwrap().iter().map(|row|row["missionId"].as_str().unwrap()).collect();
    assert_eq!(ids,["m_visible"]);
    assert_eq!(page["data"]["liveMissionIds"],json!(["m_visible"]));
    assert_eq!(f.one("m_hidden")["ok"],false);
    assert_eq!(f.one("m_visible")["ok"],true);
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
    let p = PresentationReads {
        running: vec!["m_old_anchor".into(), "m_digest".into(), "m_side_slot".into()],
        live_mission_ids: Some(vec!["m_digest".into(), "m_digest".into()]),
        ..Default::default()
    };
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
    let known = known_empty();
    let unknown = f.answer(None, "mission-history:list", &[]);
    assert_eq!(unknown, unavailable(true).to_json_lossy(), "unknown live state cannot pretend runs ended");
    let old = PresentationReads { running: vec!["m_one".into()], ..Default::default() };
    assert_eq!(f.page(&old, &[]), unavailable(true).to_json_lossy(), "an older engine's aliases are not a known live list");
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
    let page = f.page(&known_empty(), &[]);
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

// The page is told a running reply's next words live and never asks for it whole, so its row always carries it.
#[test]
fn running_conversations_are_whole_whatever_their_size_or_place_in_the_list() {
    let f = Fixture::new();
    let old = |id: &str| {
        // The writer's clock is this moment, so what makes a row old is every later one.
        let mut writer = f.writer(id, &Value::Null, None);
        for piece in 0..28 {
            message(&mut writer, &format!("reply_{piece}"), &"x".repeat(110_000), true, "replace");
        }
    };
    old("m_busy_one");
    old("m_busy_two");
    for i in 0..FULL_MISSIONS + 1 {
        let mut writer = f.writer(&format!("m_later_{i:02}"), &Value::Null, None);
        message(&mut writer, "reply", "Small", true, "replace");
    }
    let p = PresentationReads {
        live_mission_ids: Some(vec!["m_busy_one".into(), "m_busy_two".into()]),
        ..Default::default()
    };
    let page = f.page(&p, &[]);
    assert_eq!(page["ok"], true);
    let rows = page["data"]["missions"].as_array().unwrap();
    for id in ["m_busy_one", "m_busy_two"] {
        let row = rows.iter().find(|row| row["missionId"] == id).unwrap();
        assert!(row["digest"].is_string(), "{id} was sent as a bare row");
        assert_eq!(row["events"].as_array().unwrap().len(), 28);
    }
}

#[cfg(unix)]
#[test]
fn one_conversation_that_cannot_be_opened_does_not_hide_the_others() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    drop(f.writer("m_open", &Value::Null, None));
    drop(f.writer("m_shut", &Value::Null, None));
    fs::set_permissions(f.file("m_shut"), fs::Permissions::from_mode(0o000)).unwrap();
    let page = f.page(&known_empty(), &[]);
    fs::set_permissions(f.file("m_shut"), fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(page["ok"], true, "{page}");
    let ids: Vec<_> = page["data"]["missions"].as_array().unwrap().iter().map(|row| row["missionId"].as_str().unwrap()).collect();
    assert_eq!(ids, ["m_open"]);
    assert_eq!(page["data"]["unreadableCount"], 1);
}

// missionView.ts:3879 draws a word given mid-turn from these three fields, and calls it a notice without them.
#[test]
fn words_said_to_a_running_turn_reach_the_browser_as_said() {
    let f = Fixture::new();
    let mut writer = f.writer("m_said", &Value::Null, None);
    writer.append("adapter.diagnostic", json!({"level":"info","code":"host.steered","message":"Given.","terminal":false,
        "evidence":{"redacted":true},"said":"Stop at 100.","from":"app","app":"Codex","messageId":"m1"}), None).unwrap();
    drop(writer);
    let payload = f.one("m_said")["data"]["mission"]["events"][0]["payload"].clone();
    assert_eq!(payload["said"], "Stop at 100.");
    assert_eq!(payload["from"], "app");
    assert_eq!(payload["app"], "Codex");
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
    let page = f.page(&known_empty(), &[]);
    assert_eq!(page["data"]["missions"].as_array().unwrap().len(), 1);
    assert_eq!(page["data"]["unreadableCount"], 1);
    assert_eq!(page["data"]["missions"][0]["events"][0]["payload"]["text"], "Later in Native");
    assert_eq!(f.one("wrong_id"), unavailable(false).to_json_lossy());
}

// Renderer missionView.ts:5112–5117 and 5144–5146 uses the single
// model named in a start. The rest of provider evidence is not its input.
#[test]
fn job219_desk_history_keeps_the_normalized_plan_steps_tool_receipt_and_model_without_raw_provider_data() {
    let f = Fixture::new();
    let mut writer = f.writer("m_kinds", &Value::Null, None);
    writer.append("run.started", json!({"runtimeThreadId":"thread_one",
        "evidence":{"redacted":true,"runtimeEventType":"system","raw":{"model":"fixture-model","private":"DO NOT SEND"}}}), None).unwrap();
    writer.append("plan.updated", json!({"itemId":"plan","plan":[{"step":"Inspect","status":"completed"},{"step":"Write","status":"pending"}],"final":false}), None).unwrap();
    writer.append("step.completed", json!({"stepKind":"reasoning","itemId":"thought","message":"A summary","durationMs":1234,
        "reasoning_content":"DO NOT SEND"}), None).unwrap();
    writer.append("tool.completed", json!({"itemId":"file","toolKind":"file_change","name":"write","command":"fixture.txt",
        "title":"Write file","phase":"completed","parentItemId":"helper","durationMs":80,
        "output":{"summary":"Wrote it","password":"DO NOT SEND"},
        "patch":{"text":"+one","added":1,"removed":0,"truncated":false,"privateInput":"DO NOT SEND"}}), None).unwrap();
    writer.append("tool.started", json!({"itemId":"question","toolKind":"question","name":"ask","phase":"started",
        "question":{"question":"Choose","options":["A","B"],"multiSelect":false,"askedAtStep":3,"privateInput":"DO NOT SEND"}}), None).unwrap();
    // This Native-only setting is not an Electron runtime event. Its
    // receipt must not make all later replies and completion disappear.
    writer.append("context.auto_compact_changed", json!({"level":50}), None).unwrap();
    message(&mut writer, "last", "The final words", true, "replace");
    writer.append("run.completed", json!({"usage":{"inputTokens":42,"outputTokens":17,"usd":0.5},
        "resolvedModel":"fixture-model","process":{"exitCode":0,"recordCount":8,"private":"DO NOT SEND"}}), None).unwrap();
    drop(writer);

    let m = f.one("m_kinds")["data"]["mission"].clone();
    let events = m["events"].as_array().unwrap();
    assert_eq!(m["phase"], "completed");
    assert_eq!(m["eventCount"], 8);
    assert_eq!(events.len(), 7);
    assert_eq!(events[0]["payload"]["evidence"]["raw"], json!({"model":"fixture-model"}));
    assert_eq!(events[1]["payload"]["plan"], json!([{"step":"Inspect","status":"completed"},{"step":"Write","status":"pending"}]));
    assert_eq!(events[2]["payload"], json!({"stepKind":"reasoning","itemId":"thought","message":"A summary","durationMs":1234}));
    assert_eq!(events[3]["payload"]["parentItemId"], "helper");
    assert_eq!(events[3]["payload"]["patch"], json!({"text":"+one","added":1,"removed":0,"truncated":false}));
    assert_eq!(events[3]["payload"]["output"]["password"], "[redacted]");
    assert_eq!(events[4]["payload"]["question"], json!({"question":"Choose","options":["A","B"],"multiSelect":false,"askedAtStep":3}));
    assert_eq!(events[5]["payload"]["text"], "The final words");
    assert_eq!(events[6]["payload"]["usage"], json!({"inputTokens":42,"outputTokens":17,"usd":0.5}));
    assert_eq!(events[6]["payload"]["process"], json!({"exitCode":0,"recordCount":8}));
    assert!(!m.to_string().contains("DO NOT SEND"));
}

// mission-history.ts:311–321: only the last 25 checkpoint receipts and
// each unsettled action's public item/name, not its digest or summary.
#[test]
fn job219_desk_history_exposes_only_the_bounded_checkpoint_projection() {
    let f = Fixture::new();
    let mut writer = f.writer("m_checkpoint", &Value::Null, None);
    writer.append("tool.started", json!({"itemId":"pending","toolKind":"command_execution","name":"shell","phase":"started"}), None).unwrap();
    message(&mut writer, "reply", "Private summary", true, "replace");
    drop(writer);
    let path = f.file("m_checkpoint");
    let recovered = ledger::read_ledger(&path).unwrap();
    let metadata = recovered.records[0]["metadata"].clone();
    let events: Vec<_> = recovered.records.iter().filter_map(|r| r.get("event").cloned()).collect();
    for epoch in 1..=28 {
        let cp = crate::carry_on::reconcile(&metadata, &events, false, "manual", epoch, "2026-01-01T10:00:00.000Z");
        crate::ledger_write::append_checkpoint(&path, &cp).unwrap();
    }
    let m = f.one("m_checkpoint")["data"]["mission"].clone();
    let checkpoints = m["checkpoints"].as_array().unwrap();
    assert_eq!(checkpoints.len(), 25);
    assert_eq!(checkpoints[0]["epoch"], 4);
    assert_eq!(checkpoints[24]["epoch"], 28);
    assert_eq!(checkpoints[24]["unsettledActions"], json!([{"itemId":"pending","name":"shell"}]));
    assert_eq!(checkpoints[24]["resumeSafety"], "approval-required");
    assert!(checkpoints.iter().all(|c| c.get("transcriptDigest").is_none() && c.get("assistantSummary").is_none()));
}

// mission-store index.ts:1395–1414. A mismatched adapter/run is damage,
// never another teammate's normalized event on this run.
#[test]
fn job219_desk_history_a_wrong_runtime_event_cannot_extend_the_public_prefix() {
    let f = Fixture::new();
    let mut writer = f.writer("m_correlated", &Value::Null, None);
    message(&mut writer, "first", "Valid", true, "replace");
    message(&mut writer, "other", "Not this runtime", true, "replace");
    writer.append("run.completed", json!({"process":{"exitCode":0}}), None).unwrap();
    drop(writer);
    let path = f.file("m_correlated");
    let mut records = ledger::read_ledger(&path).unwrap().records;
    records[2]["event"]["sourceAdapter"] = json!("claude");
    fs::write(path, records.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    let m = f.one("m_correlated")["data"]["mission"].clone();
    assert_eq!(m["events"].as_array().unwrap().len(), 1);
    assert_eq!(m["integrityIssueCount"], 1);
    assert_eq!(m["phase"], "interrupted");
    assert_eq!(m["events"][0]["payload"]["text"], "Valid");
}

// Bound whole records even for a small transcript (the byte budget cannot
// be the thing suppressing the twenty-first digest).
#[test]
fn job219_desk_history_at_most_twenty_small_records_have_their_events() {
    let f = Fixture::new();
    for i in 0..22 {
        let mut writer = f.writer(&format!("m_small_{i:02}"), &Value::Null, None);
        message(&mut writer, "reply", "Small text", true, "replace");
    }
    let answer = f.page(&known_empty(), &[]);
    let rows = answer["data"]["missions"].as_array().unwrap();
    assert_eq!(rows.len(), 22);
    assert_eq!(rows.iter().filter(|r| r.get("digest").is_some()).count(), 20);
    assert!(rows[20..].iter().all(|r| r["events"] == json!([]) && r["eventCount"] == 1));
}

// mission-history.ts:54,471–543: the cap is 2,000 files, with at most 200
// extra ancestor identity rows. Neither boundary may make a chain's root
// a different title merely because its old transcript is off the page.
#[test]
fn job219_desk_history_caps_the_list_and_keeps_the_bounded_ancestor_chain() {
    let f = Fixture::new();
    let writer = f.writer("m_template", &Value::Null, None);
    drop(writer);
    let template_path = f.file("m_template");
    let template = ledger::read_ledger(&template_path).unwrap().records.remove(0);
    fs::remove_file(template_path).unwrap();
    let write = |id: &str, parent: Option<&str>, old: bool| {
        let mut row = template.clone();
        row["metadata"]["missionId"] = json!(id);
        row["metadata"]["runId"] = json!(format!("run_{id}"));
        if let Some(parent) = parent {
            row["metadata"]["continuesFrom"] = json!({"missionId":parent,"checkpointEpoch":1,"reason":"follow-up"});
        }
        let path = f.file(id);
        fs::write(&path, format!("{row}\n")).unwrap();
        if old { fs::OpenOptions::new().write(true).open(path).unwrap().set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(10)).unwrap(); }
    };
    for i in 0..220 {
        let parent = (i > 0).then(|| format!("old_{:03}", i - 1));
        write(&format!("old_{i:03}"), parent.as_deref(), true);
    }
    for i in 0..2_000 {
        write(&format!("m_{i:04}"), (i == 1_999).then_some("old_219"), false);
    }
    let answer = f.page(&known_empty(), &[]);
    assert_eq!(answer["ok"], true);
    let data = &answer["data"];
    assert_eq!(data["listedMissions"], 2_000);
    assert_eq!(data["totalMissions"], 2_220);
    let rows = data["missions"].as_array().unwrap();
    assert_eq!(rows.len(), 2_200);
    assert_eq!(rows[2_000]["missionId"], "old_219");
    assert_eq!(rows[2_199]["missionId"], "old_020");
    assert!(rows[2_000..].iter().all(|r| r["events"] == json!([]) && r.get("digest").is_none()));
}

#[cfg(unix)]
#[test]
fn job219_desk_history_an_external_file_link_is_not_a_mission_record() {
    let f = Fixture::new();
    let writer = f.writer("m_one", &Value::Null, None);
    drop(writer);
    // A fake neighbouring data file contains a valid-looking mission id,
    // but is outside either recorded ledger root.
    let outside = f.root.join("elsewhere.jsonl");
    let mut data = ledger::read_ledger(&f.file("m_one")).unwrap().records.remove(0);
    data["metadata"]["missionId"] = json!("m_link");
    data["metadata"]["runId"] = json!("run_m_link");
    fs::write(&outside, format!("{data}\n")).unwrap();
    std::os::unix::fs::symlink(&outside, f.file("m_link")).unwrap();
    let page = f.page(&known_empty(), &[]);
    assert_eq!(page["ok"], true);
    assert_eq!(page["data"]["missions"].as_array().unwrap().len(), 1);
    assert_eq!(f.one("m_link"), unavailable(false).to_json_lossy());
}
