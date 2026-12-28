use super::*;
use crate::approval::Mode;
use crate::runtime::cursor;
use sha2::{Digest, Sha256};
use std::time::Duration;

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!(
            "locust-import-{tag}-{}",
            crate::native::uuid_v4().unwrap()
        ));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn store(&self) -> Store {
        let electron = self.0.join("electron");
        fs::create_dir_all(&electron).unwrap();
        Store::new(self.0.join("native"), electron).unwrap()
    }

    fn places(&self) -> SessionPlaces {
        SessionPlaces {
            claude_home: self.0.join(".claude"),
            codex_home: self.0.join(".codex"),
            cursor_home: Some(self.0.join(".cursor")),
        }
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_at(path: &Path, text: &str, ms: i64) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
    let time = UNIX_EPOCH + Duration::from_millis(ms as u64);
    File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
}

fn lines(records: &[Value]) -> String {
    let mut out = String::new();
    for r in records {
        out.push_str(&r.to_string());
        out.push('\n');
    }
    out
}

fn claude_person(id: &str, cwd: &str) -> String {
    lines(&[
        json!({ "type": "user", "entrypoint": "cli", "sessionId": id, "cwd": cwd, "timestamp": "2026-09-28T10:00:00.000Z", "message": { "role": "user", "content": "Plan the sales dashboard" } }),
        json!({ "type": "assistant", "sessionId": id, "cwd": cwd, "timestamp": "2026-09-28T10:00:05.000Z", "message": { "role": "assistant", "model": "claude-opus-5-5", "stop_reason": "end_turn", "content": [{ "type": "text", "text": "Here is the plan." }] } }),
        json!({ "type": "user", "entrypoint": "cli", "sessionId": id, "cwd": cwd, "timestamp": "2026-09-28T10:01:00.000Z", "message": { "role": "user", "content": "Now add a chart" } }),
        json!({ "type": "assistant", "sessionId": id, "cwd": cwd, "timestamp": "2026-09-28T10:01:02.000Z", "message": { "role": "assistant", "stop_reason": "tool_use", "content": [{ "type": "tool_use", "name": "Write", "input": { "file_path": "chart.ts", "content": "x".repeat(5000) } }] } }),
        json!({ "type": "user", "sessionId": id, "cwd": cwd, "timestamp": "2026-09-28T10:01:03.000Z", "message": { "role": "user", "content": [{ "type": "tool_result", "content": "ok" }] } }),
        json!({ "type": "assistant", "sessionId": id, "cwd": cwd, "timestamp": "2026-09-28T10:01:09.000Z", "message": { "role": "assistant", "stop_reason": "end_turn", "content": [{ "type": "text", "text": "Chart added." }] } }),
        json!({ "type": "ai-title", "sessionId": id, "aiTitle": "Sales dashboard plan" }),
    ])
}

#[test]
fn lists_claude_and_codex_sessions_newest_first_excluding_locust_subagent_and_old() {
    let tmp = TempRoot::new("list");
    let places = tmp.places();
    let now_ms = parse_iso_ms("2026-09-29T20:00:00.000Z").unwrap();

    let shop = tmp.0.join("shop");
    let api = tmp.0.join("api");
    fs::create_dir_all(&shop).unwrap();
    fs::create_dir_all(&api).unwrap();
    let shop_s = shop.to_string_lossy().into_owned();
    let api_s = api.to_string_lossy().into_owned();

    let project = places.claude_home.join("projects").join("C--work-shop");
    write_at(
        &project.join("aaaaaaaa-0000-4000-8000-000000000001.jsonl"),
        &claude_person("aaaaaaaa-0000-4000-8000-000000000001", &shop_s),
        parse_iso_ms("2026-09-28T10:02:00.000Z").unwrap(),
    );
    // Locust's own run: sdk-cli
    write_at(
        &project.join("bbbbbbbb-0000-4000-8000-000000000002.jsonl"),
        &lines(&[json!({
            "type": "user",
            "entrypoint": "sdk-cli",
            "sessionId": "bbbbbbbb-0000-4000-8000-000000000002",
            "cwd": shop_s,
            "timestamp": "2026-09-28T11:00:00.000Z",
            "message": { "content": "Locust asked this" }
        })]),
        parse_iso_ms("2026-09-28T11:00:00.000Z").unwrap(),
    );
    // Older than 30 days
    write_at(
        &project.join("cccccccc-0000-4000-8000-000000000003.jsonl"),
        &claude_person("cccccccc-0000-4000-8000-000000000003", &shop_s),
        parse_iso_ms("2026-08-01T10:00:00.000Z").unwrap(),
    );

    let day = places.codex_home.join("sessions").join("2026").join("09").join("29");
    write_at(
        &day.join("rollout-2026-09-29T09-00-00-dddddddd-0000-4000-8000-000000000004.jsonl"),
        &lines(&[
            json!({ "type": "session_meta", "timestamp": "2026-09-29T09:00:00.000Z", "payload": { "id": "dddddddd-0000-4000-8000-000000000004", "cwd": api_s, "originator": "codex_cli_rs", "source": "cli" } }),
            json!({ "type": "response_item", "timestamp": "2026-09-29T09:00:01.000Z", "payload": { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "Fix the login bug" }] } }),
        ]),
        parse_iso_ms("2026-09-29T09:05:00.000Z").unwrap(),
    );
    write_at(
        &day.join("rollout-2026-09-29T10-00-00-eeeeeeee-0000-4000-8000-000000000005.jsonl"),
        &lines(&[
            json!({ "type": "session_meta", "timestamp": "2026-09-29T10:00:00.000Z", "payload": { "id": "eeeeeeee-0000-4000-8000-000000000005", "cwd": api_s, "originator": "locust_desktop", "source": "exec" } }),
        ]),
        parse_iso_ms("2026-09-29T10:05:00.000Z").unwrap(),
    );
    write_at(
        &places.codex_home.join("session_index.jsonl"),
        &lines(&[json!({ "id": "dddddddd-0000-4000-8000-000000000004", "thread_name": "Login bug", "updated_at": "2026-09-29T09:05:00Z" })]),
        now_ms,
    );

    let listed = list_importable_sessions(
        &places,
        ListOptions {
            now_ms: Some(now_ms),
            ..Default::default()
        },
    );
    let summary: Vec<(&str, &str, &str)> = listed
        .iter()
        .map(|s| (s.runtime.as_str(), s.title.as_str(), s.cwd.as_str()))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("codex", "Login bug", api_s.as_str()),
            ("claude", "Sales dashboard plan", shop_s.as_str()),
        ]
    );

    let mut skip = HashSet::new();
    skip.insert("dddddddd-0000-4000-8000-000000000004".to_owned());
    let filtered = list_importable_sessions(
        &places,
        ListOptions {
            now_ms: Some(now_ms),
            skip,
            ..Default::default()
        },
    );
    assert_eq!(filtered.len(), 1);
}

#[test]
fn imports_claude_session_into_resumable_turns_and_refuses_duplicate() {
    let tmp = TempRoot::new("claude-import");
    let store = tmp.store();
    let places = tmp.places();
    let now_ms = parse_iso_ms("2026-09-29T20:00:00.000Z").unwrap();

    let work = tmp.0.join("shop");
    fs::create_dir_all(&work).unwrap();
    let work_s = work.to_string_lossy().into_owned();
    let session_id = "aaaaaaaa-0000-4000-8000-000000000001";
    let file = places
        .claude_home
        .join("projects")
        .join("C--work-shop")
        .join(format!("{session_id}.jsonl"));
    write_at(&file, &claude_person(session_id, &work_s), now_ms);

    let session = ImportableSession {
        runtime: ImportRuntime::Claude,
        session_id: session_id.into(),
        title: "Sales dashboard plan".into(),
        cwd: work_s.clone(),
        folder_name: "shop".into(),
        updated_at: "2026-09-29T20:00:00.000Z".into(),
        bytes: 0,
        open_now: false,
        folder_missing: false,
    };

    let mut seq = 0usize;
    let res = import_session_with_id(&store, &places, &session, None, &mut || {
        seq += 1;
        Ok(seq.to_string())
    })
    .unwrap();
    assert_eq!(res.turns, 2);
    assert_eq!(res.skipped, 0);

    let turn1 = fs::read_to_string(store.ledger_dir().unwrap().join("mission_1.jsonl")).unwrap();
    let turn2 = fs::read_to_string(store.ledger_dir().unwrap().join("mission_3.jsonl")).unwrap();
    let meta1: Value = serde_json::from_str(turn1.lines().next().unwrap()).unwrap();
    let meta2: Value = serde_json::from_str(turn2.lines().next().unwrap()).unwrap();

    assert_eq!(meta1["metadata"]["prompt"], "Plan the sales dashboard");
    assert_eq!(meta2["metadata"]["prompt"], "Now add a chart");
    assert!(meta1["metadata"]["continuesFrom"].is_null());
    assert_eq!(meta2["metadata"]["continuesFrom"]["missionId"], "mission_1");
    assert_eq!(meta2["metadata"]["continuesFrom"]["runtimeThreadId"], session_id);
    assert_eq!(meta1["metadata"]["runtime"], "claude");
    assert_eq!(meta1["metadata"]["workspaceId"], people::workspace_id(&work));

    // Only the words: the second answer is after the tool, never the tool's input.
    assert!(turn2.contains("Chart added."));
    assert!(!turn2.contains("xxxxxxxxxx"));
    assert!(turn1.contains(&format!("\"runtimeThreadId\":\"{session_id}\"")));

    // Folder was learned in native store.
    assert_eq!(
        folders::path_of(&store, &people::workspace_id(&work))
            .unwrap()
            .as_deref(),
        Some(work_s.as_str())
    );

    // Watermark saved; importing again is refused.
    let imports = store.seeded_json("terminal-imports.json", json!({})).unwrap();
    assert_eq!(imports[session_id]["through"], "2026-09-28T10:01:09.000Z");

    let dup = import_session(&store, &places, &session, None);
    assert_eq!(dup.unwrap_err(), "That conversation is already in Locust.");

    // Electron folder was never written to.
    assert!(!store.electron().join("terminal-imports.json").exists());
    assert!(!store.electron().join("mission-ledger").exists());
}

// ---------------------------------------------------------------------------
// OpenCode & Cursor tests (from past-opencode-and-cursor-chats-can-be-imported.test.ts)
// ---------------------------------------------------------------------------

const CURSOR_ID: &str = "026f3a83-d3a2-4e27-865f-0f4d492f7d0a";
const OC_ID: &str = "ses_fixture123";

fn opencode_export(id: &str, now_ms: i64) -> String {
    json!({
        "info": { "id": id },
        "messages": [
            {
                "info": { "id": "u1", "sessionID": id, "role": "user", "time": { "created": now_ms - 10_000 } },
                "parts": [
                    { "type": "text", "text": "Plan the chart" },
                    { "type": "text", "text": "injected", "synthetic": true }
                ]
            },
            {
                "info": { "sessionID": id, "parentID": "u1", "role": "assistant", "time": { "completed": now_ms - 7_000 }, "finish": "tool-calls" },
                "parts": [
                    { "type": "tool", "text": "secret tool output" },
                    { "type": "reasoning", "text": "private reasoning" }
                ]
            },
            {
                "info": { "sessionID": id, "parentID": "u1", "role": "assistant", "time": { "completed": now_ms - 5_000 }, "finish": "stop", "providerID": "provider", "modelID": "model" },
                "parts": [{ "type": "text", "text": "The chart is planned." }]
            },
            {
                "info": { "id": "u2", "sessionID": id, "role": "user", "time": { "created": now_ms - 3_000 } },
                "parts": [{ "type": "text", "text": "Unfinished prompt" }]
            },
            {
                "info": { "sessionID": "ses_other", "parentID": "u2", "role": "assistant", "time": { "completed": now_ms }, "finish": "stop" },
                "parts": [{ "type": "text", "text": "Foreign answer" }]
            }
        ]
    })
    .to_string()
}

#[cfg(windows)]
fn sqlite_exec(db_path: &Path, sql: &str) {
    // Only the test CREATES a synthetic Cursor database. The importer
    // above opens it read-only through the actual Windows SQLite road.
    let db=rusqlite::Connection::open(db_path).unwrap();
    db.execute_batch(sql).unwrap();
}

#[cfg(not(windows))]
fn sqlite_exec(db_path: &Path, sql: &str) {
    let out = Command::new("sqlite3")
        .arg(db_path)
        .arg(sql)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "sqlite3 failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn cursor_fixture(home: &Path, cwd: &str, now_ms: i64) -> PathBuf {
    let folder = home.join("chats").join("0".repeat(32)).join(CURSOR_ID);
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("meta.json"),
        json!({
            "schemaVersion": 1,
            "hasConversation": true,
            "cwd": cwd,
            "createdAtMs": now_ms - 10_000,
            "updatedAtMs": now_ms
        })
        .to_string(),
    )
    .unwrap();

    let messages = vec![
        json!({ "role": "system", "content": "system instructions" }),
        json!({ "role": "user", "content": "<user_info>injected environment</user_info>" }),
        json!({ "role": "user", "content": [{ "type": "text", "text": "<timestamp>today</timestamp>\n<user_query>Plan the chart</user_query>" }] }),
        json!({ "role": "assistant", "content": [{ "type": "reasoning", "text": "private reasoning" }, { "type": "tool-call", "toolName": "Read" }] }),
        json!({ "role": "tool", "content": [{ "type": "tool-result", "text": "secret tool output" }] }),
        json!({ "role": "assistant", "content": [{ "type": "text", "text": "The chart is planned." }] }),
        json!({ "role": "user", "content": [{ "type": "text", "text": "<user_query>Unfinished prompt</user_query>" }] }),
        json!({ "role": "assistant", "content": [{ "type": "text", "text": "Still working" }, { "type": "tool-call" }] }),
    ];

    let db_path = folder.join("store.db");
    let mut sql = String::from(
        "CREATE TABLE blobs (id TEXT PRIMARY KEY, data BLOB); CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);",
    );
    let mut index_bytes = Vec::new();
    for msg in &messages {
        let raw = msg.to_string().into_bytes();
        let hash = Sha256::digest(&raw);
        let hex_id = encode_hex(&hash);
        let hex_data = encode_hex(&raw);
        sql.push_str(&format!(
            "INSERT INTO blobs VALUES ('{hex_id}', X'{hex_data}');"
        ));
        index_bytes.push(10);
        index_bytes.push(32);
        index_bytes.extend_from_slice(&hash);
    }
    let index_hash = Sha256::digest(&index_bytes);
    let index_id = encode_hex(&index_hash);
    let index_hex = encode_hex(&index_bytes);
    sql.push_str(&format!(
        "INSERT INTO blobs VALUES ('{index_id}', X'{index_hex}');"
    ));
    let meta_json = json!({
        "agentId": CURSOR_ID,
        "name": "Chart planning",
        "latestRootBlobId": index_id
    })
    .to_string();
    let meta_hex = encode_hex(meta_json.as_bytes());
    sql.push_str(&format!("INSERT INTO meta VALUES ('0', '{meta_hex}');"));
    sqlite_exec(&db_path, &sql);
    folder
}

#[test]
fn reads_opencode_list_and_export_without_tools_reasoning_foreign_or_unfinished() {
    let now_ms = parse_iso_ms("2026-10-19T12:00:00Z").unwrap();
    let list_json = json!([
        { "id": OC_ID, "title": "Chart planning", "directory": "C:/chart", "updated": now_ms },
        { "id": "ses_child", "parentID": OC_ID, "title": "Child", "directory": "C:/chart", "updated": now_ms }
    ])
    .to_string();
    let listed = open_code_sessions(&list_json, Some(now_ms)).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].runtime, ImportRuntime::Opencode);
    assert_eq!(listed[0].session_id, OC_ID);
    assert_eq!(listed[0].cwd, "C:/chart");
    assert_eq!(listed[0].title, "Chart planning");

    let ex = open_code_exchanges(&opencode_export(OC_ID, now_ms), OC_ID).unwrap();
    assert_eq!(ex.len(), 1);
    assert_eq!(ex[0].prompt, "Plan the chart");
    assert_eq!(ex[0].answer.as_deref(), Some("The chart is planned."));
    assert_eq!(ex[0].started, iso_from_ms(now_ms - 10_000).unwrap());
    assert_eq!(ex[0].finished, iso_from_ms(now_ms - 5_000).unwrap());
    assert_eq!(ex[0].model.as_deref(), Some("provider/model"));

    assert!(
        open_code_exchanges(&opencode_export("ses_foreign", now_ms), OC_ID)
            .unwrap_err()
            .contains("different")
    );
    assert!(open_code_sessions("{}", Some(now_ms)).unwrap_err().contains("session list"));
}

#[test]
fn opencode_reader_uses_documented_commands_and_refuses_failures_and_invalid_ids() {
    use std::cell::RefCell;
    let now_ms = parse_iso_ms("2026-10-19T12:00:00Z").unwrap();

    struct MockRunner {
        calls: RefCell<Vec<Vec<String>>>,
        exit_ok: bool,
        installed: bool,
        now_ms: i64,
    }
    impl OpenCodeRunner for MockRunner {
        fn run_opencode(&self, args: &[&str]) -> Result<Option<String>, String> {
            if !self.installed {
                return Ok(None);
            }
            self.calls
                .borrow_mut()
                .push(args.iter().map(|s| (*s).to_owned()).collect());
            if !self.exit_ok {
                return Err("OpenCode could not read its sessions. Nothing was imported.".into());
            }
            if args.first() == Some(&"export") {
                Ok(Some(opencode_export(OC_ID, self.now_ms)))
            } else {
                Ok(Some("[]".into()))
            }
        }
    }

    let runner = MockRunner {
        calls: RefCell::new(Vec::new()),
        exit_ok: true,
        installed: true,
        now_ms,
    };
    let reader = OpenCodeSessionReader::new(runner);
    assert!(reader.list(Some(now_ms)).unwrap().is_empty());
    assert_eq!(reader.exchanges(OC_ID).unwrap().len(), 1);
    assert_eq!(
        *reader.runner.calls.borrow(),
        vec![
            vec!["session", "list", "--format", "json"],
            vec!["export", OC_ID]
        ]
    );
    assert!(reader.exchanges("../bad").unwrap_err().contains("Invalid"));

    let failed = OpenCodeSessionReader::new(MockRunner {
        calls: RefCell::new(Vec::new()),
        exit_ok: false,
        installed: true,
        now_ms,
    });
    assert!(failed.list(Some(now_ms)).unwrap_err().contains("Nothing was imported"));

    let missing = OpenCodeSessionReader::new(MockRunner {
        calls: RefCell::new(Vec::new()),
        exit_ok: true,
        installed: false,
        now_ms,
    });
    assert!(missing.list(Some(now_ms)).unwrap().is_empty());
}

#[test]
fn reads_cursor_metadata_and_ordered_messages_without_changing_store_or_opening_config() {
    let tmp = TempRoot::new("cursor");
    let home = tmp.0.join(".cursor");
    let now_ms = parse_iso_ms("2026-10-19T12:00:00Z").unwrap();
    let cwd = tmp.0.to_string_lossy().into_owned();
    let folder = cursor_fixture(&home, &cwd, now_ms);
    // A directory named cli-config.json ensures any attempt to read it as a file fails.
    fs::create_dir_all(home.join("cli-config.json")).unwrap();

    let snap = |name: &str| {
        let p = folder.join(name);
        let bytes = fs::read(&p).unwrap();
        let mtime = fs::metadata(&p).unwrap().modified().unwrap();
        (bytes, mtime)
    };
    let before_meta = snap("meta.json");
    let before_db = snap("store.db");

    let sessions = list_cursor_sessions(&home, Some(now_ms));
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].runtime, ImportRuntime::Cursor);
    assert_eq!(sessions[0].session_id, CURSOR_ID);
    assert_eq!(sessions[0].cwd, cwd);
    assert_eq!(sessions[0].title, "Chart planning");

    let ex = cursor_exchanges(&home, &sessions[0].session_id, &sessions[0].cwd).unwrap();
    assert_eq!(ex.len(), 1);
    assert_eq!(ex[0].prompt, "Plan the chart");
    assert_eq!(ex[0].answer.as_deref(), Some("The chart is planned."));
    assert_eq!(ex[0].started, iso_from_ms(now_ms - 10_000).unwrap());
    assert_eq!(ex[0].finished, iso_from_ms(now_ms).unwrap());

    assert_eq!(snap("meta.json"), before_meta);
    assert_eq!(snap("store.db"), before_db);

    assert!(
        cursor_exchanges(&home, CURSOR_ID, "another folder")
            .unwrap_err()
            .contains("could not be found")
    );
    assert!(cursor_message_ids(&[10, 32, 1]).unwrap_err().contains("Truncated"));
    assert!(cursor_message_ids(&[10, 1, 1]).unwrap_err().contains("Unknown"));
}

#[test]
fn lists_huge_cursor_stores_from_metadata_and_keeps_missing_folders_visible() {
    let tmp = TempRoot::new("cursor-huge");
    let home = tmp.0.join(".cursor");
    let now_ms = parse_iso_ms("2026-10-19T12:00:00Z").unwrap();
    let gone = tmp.0.join("gone");
    let folder = cursor_fixture(&home, &gone.to_string_lossy(), now_ms);

    sqlite_exec(
        &folder.join("store.db"),
        "INSERT INTO blobs VALUES ('unused-tool-output', zeroblob(33554432));",
    );

    let sessions = list_cursor_sessions(&home, Some(now_ms));
    assert_eq!(sessions.len(), 1);
    assert!(sessions[0].bytes > 32 * 1024 * 1024);

    let places = tmp.places();
    let listed = list_importable_sessions(
        &places,
        ListOptions {
            now_ms: Some(now_ms),
            other_sessions: sessions.clone(),
            ..Default::default()
        },
    );
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].runtime, ImportRuntime::Cursor);
    assert!(listed[0].folder_missing);

    let mut skip = HashSet::new();
    skip.insert(CURSOR_ID.to_owned());
    assert!(
        list_importable_sessions(
            &places,
            ListOptions {
                now_ms: Some(now_ms),
                skip,
                other_sessions: sessions.clone(),
                ..Default::default()
            }
        )
        .is_empty()
    );
    assert!(
        list_importable_sessions(
            &places,
            ListOptions {
                now_ms: Some(now_ms + 31 * 86_400_000),
                other_sessions: sessions,
                ..Default::default()
            }
        )
        .is_empty()
    );
}

#[test]
fn imports_cursor_and_opencode_as_resumable_on_account_default_and_refuses_duplicates() {
    let now_ms = parse_iso_ms("2026-10-19T12:00:00Z").unwrap();

    for runtime in [ImportRuntime::Cursor, ImportRuntime::Opencode] {
        let tmp = TempRoot::new(runtime.as_str());
        let store = tmp.store();
        let places = tmp.places();
        let cwd = tmp.0.to_string_lossy().into_owned();
        let cursor_home = places.cursor_home.as_ref().unwrap();
        let _folder = cursor_fixture(cursor_home, &cwd, now_ms);

        let session = match runtime {
            ImportRuntime::Cursor => list_cursor_sessions(cursor_home, Some(now_ms))
                .into_iter()
                .next()
                .unwrap(),
            ImportRuntime::Opencode => open_code_sessions(
                &json!([{ "id": OC_ID, "title": "Chart planning", "directory": cwd, "updated": now_ms }]).to_string(),
                Some(now_ms),
            )
            .unwrap()
            .into_iter()
            .next()
            .unwrap(),
            _ => unreachable!(),
        };

        let oc_reader = |_: &str| open_code_exchanges(&opencode_export(OC_ID, now_ms), OC_ID);

        let mut missing = session.clone();
        missing.folder_missing = true;
        let err = import_session(&store, &places, &missing, Some(&oc_reader)).unwrap_err();
        assert!(err.contains("folder"));

        let res = import_session(&store, &places, &session, Some(&oc_reader)).unwrap();
        assert_eq!(res.turns, 1);

        let ledger = fs::read_to_string(
            store
                .ledger_dir()
                .unwrap()
                .join(format!("{}.jsonl", res.mission_id)),
        )
        .unwrap();
        let created: Value = serde_json::from_str(ledger.lines().next().unwrap()).unwrap();
        assert_eq!(created["metadata"]["runtime"], runtime.as_str());
        assert_eq!(created["metadata"]["model"], "account-default");
        assert_eq!(created["metadata"]["requestedRouteId"], runtime.as_str());
        assert_eq!(
            created["metadata"]["resolvedRouteId"],
            format!("{}-account:default", runtime.as_str())
        );
        assert_eq!(created["metadata"]["prompt"], "Plan the chart");
        assert!(ledger.contains(&format!("\"runtimeThreadId\":\"{}\"", session.session_id)));
        assert!(ledger.contains("The chart is planned."));

        let dup = import_session(&store, &places, &session, Some(&oc_reader)).unwrap_err();
        assert!(dup.contains("already"));

        if runtime == ImportRuntime::Cursor {
            let args = cursor::print_args(&tmp.0, Mode::Ask, None, Some(CURSOR_ID), None).unwrap();
            assert!(args.contains(&"--resume".to_owned()));
            assert!(args.contains(&CURSOR_ID.to_owned()));
            assert!(!args.contains(&"--model".to_owned()));
        }
    }
}

// session-import.ts reads a session as UTF-8 with replacement and skips a line it cannot parse: a line the agent left
// with half a character (it was stopped mid-write) costs that line only, never the whole session.
#[test]
fn a_session_with_one_torn_character_still_imports() {
    let tmp = TempRoot::new("claude-torn-byte");
    let store = tmp.store();
    let places = tmp.places();
    let now_ms = parse_iso_ms("2026-09-29T20:00:00.000Z").unwrap();
    let work = tmp.0.join("shop");
    fs::create_dir_all(&work).unwrap();
    let work_s = work.to_string_lossy().into_owned();
    let session_id = "aaaaaaaa-0000-4000-8000-000000000002";
    let file = places.claude_home.join("projects").join("C--work-shop").join(format!("{session_id}.jsonl"));
    let text = claude_person(session_id, &work_s);
    let (first, rest) = text.split_at(text.match_indices('\n').nth(1).unwrap().0 + 1);
    let mut bytes = first.as_bytes().to_vec();
    bytes.extend_from_slice(b"{\"type\":\"progress\",\"text\":\"caf\xC3\n");
    bytes.extend_from_slice(rest.as_bytes());
    write_at(&file, "", now_ms);
    fs::write(&file, &bytes).unwrap();
    let session = ImportableSession {
        runtime: ImportRuntime::Claude,
        session_id: session_id.into(),
        title: "Sales dashboard plan".into(),
        cwd: work_s.clone(),
        folder_name: "shop".into(),
        updated_at: "2026-09-29T20:00:00.000Z".into(),
        bytes: 0,
        open_now: false,
        folder_missing: false,
    };
    let mut seq = 0usize;
    let res = import_session_with_id(&store, &places, &session, None, &mut || {
        seq += 1;
        Ok(seq.to_string())
    })
    .expect("the session imports");
    assert_eq!(res.turns, 2);
    let turn2 = fs::read_to_string(store.ledger_dir().unwrap().join("mission_3.jsonl")).unwrap();
    assert!(turn2.contains("Chart added."));
}

// The Codex index of thread names is read the same way: one torn line does not take every session's name with it.
#[test]
fn codex_names_survive_one_torn_line_in_the_index() {
    let tmp = TempRoot::new("codex-names-torn");
    let home = tmp.0.join(".codex");
    fs::create_dir_all(&home).unwrap();
    let mut bytes = br#"{"id":"thread_a","thread_name":"Fix the build"}"#.to_vec();
    bytes.extend_from_slice(b"\n{\"id\":\"thread_b\",\"thread_name\":\"caf\xC3\n");
    fs::write(home.join("session_index.jsonl"), bytes).unwrap();
    let names = codex_names(&home);
    assert_eq!(names.get("thread_a").map(String::as_str), Some("Fix the build"));
}

// The ledger takes a prompt of 8,000 UTF-16 units (mission-store MAX_PROMPT_LENGTH), and session-import.ts `bounded` cuts by
// `length`. Counted in characters, a long message full of emoji went in too long and the whole conversation was refused.
#[test]
fn a_long_message_full_of_emoji_does_not_stop_the_import() {
    let tmp = TempRoot::new("emoji-import");
    let store = tmp.store();
    let places = tmp.places();
    let work = tmp.0.join("shop");
    fs::create_dir_all(&work).unwrap();
    let work_s = work.to_string_lossy().into_owned();
    let session_id = "aaaaaaaa-0000-4000-8000-000000000001";
    let file = places.claude_home.join("projects").join("C--work-shop").join(format!("{session_id}.jsonl"));
    let said = claude_person(session_id, &work_s);
    assert!(said.contains("Plan the sales dashboard"));
    write_at(&file, &said.replace("Plan the sales dashboard", &"😀".repeat(5_000)), parse_iso_ms("2026-09-29T20:00:00.000Z").unwrap());
    let session = ImportableSession {
        runtime: ImportRuntime::Claude,
        session_id: session_id.into(),
        title: "Emoji".into(),
        cwd: work_s,
        folder_name: "shop".into(),
        updated_at: "2026-09-29T20:00:00.000Z".into(),
        bytes: 0,
        open_now: false,
        folder_missing: false,
    };
    let mut seq = 0usize;
    let turns = import_session_with_id(&store, &places, &session, None, &mut || {
        seq += 1;
        Ok(seq.to_string())
    })
    .unwrap()
    .turns;
    assert_eq!(turns, 2);
    let first = fs::read_to_string(store.ledger_dir().unwrap().join("mission_1.jsonl")).unwrap();
    let meta: Value = serde_json::from_str(first.lines().next().unwrap()).unwrap();
    // 3,999 whole faces and the cut mark: never half a face.
    assert_eq!(meta["metadata"]["prompt"], format!("{}…", "😀".repeat(3_999)));
}

// agent-session-import.ts gives OpenCode 30 seconds. One that hangs held the import window's list for good.
#[test]
fn an_opencode_that_never_answers_is_stopped() {
    let quick = output_within(Command::new("python3").args(["-c", "print('[]')"]), Duration::from_secs(20)).unwrap();
    assert_eq!(String::from_utf8_lossy(&quick.stdout).trim(), "[]");
    let begun = std::time::Instant::now();
    assert!(output_within(Command::new("python3").args(["-c", "import time; time.sleep(60)"]), Duration::from_millis(300)).is_err());
    assert!(begun.elapsed() < Duration::from_secs(20));
    assert_eq!(OPENCODE_LIMIT, Duration::from_secs(30));
}

// Main index.ts:5392–5395 reports a failed listing without withholding the other agents' sessions.
#[test]
fn a_failed_cursor_listing_warns_and_keeps_the_other_sessions() {
    struct NoOpenCode;
    impl OpenCodeRunner for NoOpenCode {
        fn run_opencode(&self, _: &[&str]) -> Result<Option<String>, String> { Ok(None) }
    }

    let temp = TempRoot::new("cursor-list-failure");
    let store = temp.store();
    let places = temp.places();
    let now = parse_iso_ms("2026-10-19T12:00:00Z").unwrap();
    let id = "aaaaaaaa-0000-4000-8000-000000000001";
    let cwd = temp.0.to_string_lossy();
    write_at(
        &places.claude_home.join("projects").join("fixture").join(format!("{id}.jsonl")),
        &claude_person(id, &cwd),
        now,
    );
    let cursor = places.cursor_home.as_ref().unwrap();
    let (without_cursor, warnings) = list_all_for_window(&store, &places, &NoOpenCode, Some(now));
    assert!(warnings.is_empty(), "a runtime without any saved Cursor chats is not an error");
    assert_eq!(without_cursor.len(), 1);
    assert_eq!(without_cursor[0].session_id, id);

    // A plain file where the chats directory belongs is a reproducible real
    // listing failure on Linux and macOS, without chmod assumptions or an agent.
    fs::create_dir_all(cursor).unwrap();
    fs::write(cursor.join("chats"), "not a directory").unwrap();
    let (sessions, warnings) = list_all_for_window(&store, &places, &NoOpenCode, Some(now));
    assert_eq!(sessions, without_cursor, "one failed runtime does not hide the other sessions");
    assert_eq!(warnings, ["Cursor Agent sessions could not be listed. Your other sessions are still shown."]);
}

mod interrupted_imports {
    use super::*;
    use std::{process::{Child, Command}, time::Instant};
    const SIDE: &str = "LOCUST_IMPORT_WITNESS_SIDE";
    const ROOT: &str = "LOCUST_IMPORT_WITNESS_ROOT";
    const SESSION: &str = "ses_importwitness";
    const CONCURRENT: &str = "session_import::tests::interrupted_imports::two_windows_cannot_import_the_same_session_twice";
    const KILLED: &str = "session_import::tests::interrupted_imports::an_import_killed_after_publish_keeps_one_conversation";

    fn inputs(root: &Path) -> (Store, SessionPlaces, ImportableSession) {
        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();
        let electron = root.join("electron");
        fs::create_dir_all(&electron).unwrap();
        let store = Store::new(root.join("native"), electron).unwrap();
        let places = SessionPlaces { claude_home: root.join(".claude"), codex_home: root.join(".codex"), cursor_home: None };
        let session = ImportableSession {
            runtime: ImportRuntime::Opencode, session_id: SESSION.into(), title: "A fixture".into(),
            cwd: work.canonicalize().unwrap().to_string_lossy().into_owned(), folder_name: "work".into(),
            updated_at: "2026-09-29T20:00:00.000Z".into(), bytes: 0, open_now: false, folder_missing: false,
        };
        (store, places, session)
    }

    fn exchanges() -> Vec<Exchange> {
        let now_ms = parse_iso_ms("2026-09-29T20:00:00.000Z").unwrap();
        let mut first = open_code_exchanges(&opencode_export(SESSION, now_ms), SESSION).unwrap();
        let mut second = open_code_exchanges(&opencode_export(SESSION, now_ms + 20_000), SESSION).unwrap();
        second[0].prompt = "Then revise the chart".into();
        first.extend(second);
        assert_eq!(first.len(), 2);
        first
    }

    fn wait_for(path: &Path) {
        let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
        while !path.exists() {
            assert!(Instant::now() < deadline, "the import witness did not ready {}", path.file_name().unwrap().to_string_lossy());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    struct Worker(Child);
    impl Drop for Worker {
        fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); }
    }
    fn spawn(test: &str, root: &Path, side: &str) -> Worker {
        Worker(Command::new(std::env::current_exe().unwrap()).args(["--exact",test,"--nocapture","--test-threads=1"])
            .env(SIDE,side).env(ROOT,root).spawn().unwrap())
    }

    fn missions(store: &Store) -> Vec<PathBuf> {
        let mut paths: Vec<_> = fs::read_dir(store.ledger_dir().unwrap()).unwrap().flatten()
            .map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "jsonl")).collect();
        paths.sort();
        paths
    }

    // Electron session-import.ts:322 and :347–391 read the receipt, publish
    // turns and finally save it; two Native windows must not do that twice.
    #[test]
    fn two_windows_cannot_import_the_same_session_twice() {
        if let Ok(side) = std::env::var(SIDE) {
            let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
            let (store, places, session) = inputs(&root);
            let reader = |_: &str| {
                fs::write(root.join(format!("{side}.ready")), "").unwrap();
                wait_for(&root.join("read.release"));
                Ok(exchanges())
            };
            let result = import_session(&store, &places, &session, Some(&reader));
            fs::write(root.join(format!("{side}.result")), match result {
                Ok(_) => "imported".to_owned(), Err(why) => why,
            }).unwrap();
            return;
        }
        let tmp = TempRoot::new("parallel");
        let mut a = spawn(CONCURRENT, &tmp.0, "first");
        let mut b = spawn(CONCURRENT, &tmp.0, "second");
        wait_for(&tmp.0.join("first.ready"));
        wait_for(&tmp.0.join("second.ready"));
        fs::write(tmp.0.join("read.release"), "").unwrap();
        assert!(a.0.wait().unwrap().success());
        assert!(b.0.wait().unwrap().success());
        let mut results = [fs::read_to_string(tmp.0.join("first.result")).unwrap(), fs::read_to_string(tmp.0.join("second.result")).unwrap()];
        results.sort();
        assert_eq!(results, ["That conversation is already in Locust.", "imported"]);
        assert_eq!(missions(&tmp.store()).len(), 2, "only one chain may become visible");
    }

    // Simulate a real kill after the first ledger is published, not a returned
    // error that lets Rust destructors clean up. Restart through the app's import entry.
    #[test]
    fn an_import_killed_after_publish_keeps_one_conversation() {
        if std::env::var_os(SIDE).is_some() {
            let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
            let (store, places, session) = inputs(&root);
            AFTER_IMPORT_PUBLISH.with(|hook| *hook.borrow_mut() = Some(Box::new(move || {
                fs::write(root.join("published.ready"), "").unwrap();
                wait_for(&root.join("never.release"));
            })));
            let _ = import_session(&store, &places, &session, Some(&|_| Ok(exchanges())));
            panic!("parent must have killed this process");
        }
        let tmp = TempRoot::new("killed");
        let mut old = spawn(KILLED, &tmp.0, "killed");
        wait_for(&tmp.0.join("published.ready"));
        let (store, places, session) = inputs(&tmp.0);
        let first = missions(&store);
        assert_eq!(first.len(), 1);
        assert!(crate::shared_write::try_lock(&store, "terminal-imports.json").is_err(),
            "publication still holds the cross-process import gate");
        let first_id = first[0].file_stem().unwrap().to_string_lossy().into_owned();
        let before = fs::read(&first[0]).unwrap();
        old.0.kill().unwrap();
        assert!(!old.0.wait().unwrap().success());
        let mut missing = session.clone();
        missing.folder_missing = true;
        let recovered = import_session(&store, &places, &missing, Some(&|_| panic!("the saved import must be finished without consulting its vanished source"))).unwrap();
        assert_eq!(recovered.first_mission_id, first_id, "the interrupted import must keep its original first turn");
        assert_eq!(recovered.turns, 2);
        let files = missions(&store);
        assert_eq!(files.len(), 2);
        assert_eq!(fs::read(&first[0]).unwrap(), before);
        let tip = store.write_path(&recovered.mission_id).unwrap();
        let body = fs::read_to_string(tip).unwrap();
        let header: Value = serde_json::from_str(body.lines().next().unwrap()).unwrap();
        assert_eq!(header["metadata"]["continuesFrom"]["missionId"], first_id);
        let kept = store.seeded_json("terminal-imports.json", json!({})).unwrap();
        assert_eq!(kept[SESSION]["through"], "2026-09-29T20:00:15.000Z");
    }
    #[test]
    fn an_interrupted_import_with_a_changed_stage_is_explicit_and_never_replayed() {
        struct NoProvider;
        impl OpenCodeRunner for NoProvider {
            fn run_opencode(&self, _: &[&str]) -> Result<Option<String>, String> { Ok(None) }
        }
        let tmp = TempRoot::new("changed-stage");
        let mut old = spawn(KILLED, &tmp.0, "killed");
        wait_for(&tmp.0.join("published.ready"));
        let (store, places, session) = inputs(&tmp.0);
        old.0.kill().unwrap();
        assert!(!old.0.wait().unwrap().success());
        let visible = missions(&store);
        assert_eq!(visible.len(), 1);
        let first = fs::read(&visible[0]).unwrap();
        let plan = store.seeded_json("terminal-imports.json", json!({})).unwrap();
        let missing = plan[SESSION]["pending"]["turns"][1]["mission"].as_str().unwrap();
        let stage = store.ledger_dir().unwrap().join(format!(".{missing}.tmp"));
        fs::write(stage, "not the staged ledger").unwrap();
        let (_, warnings) = list_all_for_window(&store, &places, &NoProvider, None);
        assert!(warnings.iter().any(|words| words.contains("saved turns could not all be verified")), "{warnings:?}");
        let refused = import_session(&store, &places, &session, Some(&|_| panic!("an interrupted import must not read the source again")));
        assert!(refused.unwrap_err().contains("nothing was imported again"));
        assert_eq!(missions(&store), visible);
        assert_eq!(fs::read(&visible[0]).unwrap(), first);
    }

    // The journal and exact staged bytes survive a native no-replace
    // move whose target appeared after validation. Neither the other file
    // nor the first published turn belongs to this rejected move.
    #[cfg(windows)]
    #[test]
    fn job250_windows_interrupted_import_never_replaces_a_target_that_arrived_at_publish() {
        let tmp=TempRoot::new("target-at-publish");
        let mut old=spawn(KILLED,&tmp.0,"killed");
        wait_for(&tmp.0.join("published.ready"));
        let (store,places,session)=inputs(&tmp.0);
        old.0.kill().unwrap();
        assert!(!old.0.wait().unwrap().success());
        let visible=missions(&store);
        assert_eq!(visible.len(),1);
        let first=fs::read(&visible[0]).unwrap();
        let receipt=store.seeded_json("terminal-imports.json",json!({})).unwrap();
        let missing=receipt[SESSION]["pending"]["turns"][1]["mission"].as_str().unwrap();
        let stage=store.ledger_dir().unwrap().join(format!(".{missing}.tmp"));
        let staged=fs::read(&stage).unwrap();
        let final_path=store.write_path(missing).unwrap();
        let planted=final_path.clone();
        crate::store_windows::before_publish_for_test(move||{
            fs::write(planted,b"another fixture's file").unwrap();
        });
        let refused=import_session(&store,&places,&session,Some(&|_|panic!("pending import must not read source")));
        assert!(refused.unwrap_err().contains("nothing was imported again"));
        assert_eq!(fs::read(&final_path).unwrap(),b"another fixture's file");
        assert_eq!(fs::read(&stage).unwrap(),staged);
        assert_eq!(fs::read(&visible[0]).unwrap(),first);
        assert_eq!(store.seeded_json("terminal-imports.json",json!({})).unwrap(),receipt);
        // The test owner withdraws the other file, not the importer. The
        // same durable pending IDs can now complete without another read.
        fs::remove_file(&final_path).unwrap();
        let recovered=import_session(&store,&places,&session,Some(&|_|panic!("recovery must not start again"))).unwrap();
        assert_eq!(recovered.mission_id,missing);
        assert_eq!(missions(&store).len(),2);
        assert_eq!(fs::read(final_path).unwrap(),staged);
        assert_eq!(fs::read(&visible[0]).unwrap(),first);
        assert!(!stage.exists());
    }

    #[cfg(windows)]
    #[test]
    fn job250_windows_import_rechecks_the_stage_at_the_publication_open() {
        let tmp=TempRoot::new("stage-at-open");
        let mut old=spawn(KILLED,&tmp.0,"killed");
        wait_for(&tmp.0.join("published.ready"));
        let (store,places,session)=inputs(&tmp.0);
        old.0.kill().unwrap();
        assert!(!old.0.wait().unwrap().success());
        let visible=missions(&store);
        assert_eq!(visible.len(),1);
        let first=fs::read(&visible[0]).unwrap();
        let receipt=store.seeded_json("terminal-imports.json",json!({})).unwrap();
        let missing=receipt[SESSION]["pending"]["turns"][1]["mission"].as_str().unwrap();
        let stage=store.ledger_dir().unwrap().join(format!(".{missing}.tmp"));
        let final_path=store.write_path(missing).unwrap();
        let mut changed=fs::read(&stage).unwrap();
        changed.extend_from_slice(b"\n");
        let planted=stage.clone();
        let bytes=changed.clone();
        crate::store_windows::before_import_source_for_test(format!(".{missing}.tmp"),move||fs::write(planted,bytes).unwrap());
        let refused=import_session(&store,&places,&session,Some(&|_|panic!("pending import must not read source")));
        assert!(refused.unwrap_err().contains("nothing was imported again"));
        assert!(!final_path.exists());
        assert_eq!(fs::read(stage).unwrap(),changed);
        assert_eq!(fs::read(&visible[0]).unwrap(),first);
        assert_eq!(store.seeded_json("terminal-imports.json",json!({})).unwrap(),receipt);
    }

    #[cfg(windows)]
    #[test]
    fn job250_windows_import_checks_no_replace_at_the_publication_open() {
        let tmp=TempRoot::new("target-at-open");
        let mut old=spawn(KILLED,&tmp.0,"killed");
        wait_for(&tmp.0.join("published.ready"));
        let (store,places,session)=inputs(&tmp.0);
        old.0.kill().unwrap();
        assert!(!old.0.wait().unwrap().success());
        let visible=missions(&store);
        assert_eq!(visible.len(),1);
        let first=fs::read(&visible[0]).unwrap();
        let receipt=store.seeded_json("terminal-imports.json",json!({})).unwrap();
        let missing=receipt[SESSION]["pending"]["turns"][1]["mission"].as_str().unwrap();
        let stage=store.ledger_dir().unwrap().join(format!(".{missing}.tmp"));
        let staged=fs::read(&stage).unwrap();
        let final_path=store.write_path(missing).unwrap();
        let planted=final_path.clone();
        crate::store_windows::before_import_source_for_test(format!(".{missing}.tmp"),move||fs::write(planted,b"another fixture's file").unwrap());
        let refused=import_session(&store,&places,&session,Some(&|_|panic!("pending import must not read source")));
        assert!(refused.unwrap_err().contains("nothing was imported again"));
        assert_eq!(fs::read(final_path).unwrap(),b"another fixture's file");
        assert_eq!(fs::read(stage).unwrap(),staged);
        assert_eq!(fs::read(&visible[0]).unwrap(),first);
        assert_eq!(store.seeded_json("terminal-imports.json",json!({})).unwrap(),receipt);
    }

    #[test]
    fn opening_the_import_list_finishes_the_interrupted_conversation_without_the_provider() {
        struct NoProvider;
        impl OpenCodeRunner for NoProvider {
            fn run_opencode(&self, _: &[&str]) -> Result<Option<String>, String> { Ok(None) }
        }
        let tmp = TempRoot::new("recover-list");
        let mut old = spawn(KILLED, &tmp.0, "killed");
        wait_for(&tmp.0.join("published.ready"));
        let (store, places, session) = inputs(&tmp.0);
        old.0.kill().unwrap();
        assert!(!old.0.wait().unwrap().success());
        let before = missions(&store);
        let (_, warnings) = list_all_for_window(&store, &places, &NoProvider, None);
        assert!(warnings.iter().any(|w| w.contains("interrupted import was finished")), "{warnings:?}");
        let names = crate::conversation_names::names(&store);
        assert_eq!(names.values().collect::<Vec<_>>(), ["A fixture"], "it is called what it was called where it came from");
        let visible = missions(&store);
        assert_eq!(visible.len(), 2);
        assert!(visible.contains(&before[0]));
        let again = import_session(&store, &places, &session, Some(&|_| panic!("a completed receipt must prevent source access")));
        assert_eq!(again.unwrap_err(), "That conversation is already in Locust.");
    }

}

#[cfg(windows)]
#[test]
fn job252_cursor_sqlite_reads_the_real_store_but_never_creates_or_writes_it() {
    let tmp=TempRoot::new("cursor-readonly");
    let missing=tmp.0.join("missing.db");
    assert!(run_sqlite_readonly(&missing,"SELECT 1;").is_err());
    assert!(!missing.exists(),"absence must not create a database");
    let db=tmp.0.join("store.db");
    sqlite_exec(&db,"CREATE TABLE meta(key TEXT PRIMARY KEY,value TEXT); INSERT INTO meta VALUES('0','first');");
    let before=fs::read(&db).unwrap();
    let modified=fs::metadata(&db).unwrap().modified().unwrap();
    assert_eq!(run_sqlite_readonly(&db,"SELECT value FROM meta WHERE key='0';").unwrap(),"first\n");
    assert_eq!(run_sqlite_readonly(&db,"SELECT NULL;").unwrap(),"\n");
    assert_eq!(run_sqlite_readonly(&db,"SELECT 'first' UNION ALL SELECT 'second';").unwrap(),"first\nsecond\n");
    assert_eq!(run_sqlite_readonly(&db,"SELECT value FROM meta WHERE key='absent';").unwrap(),"");
    // Read SQLite's effective setting through the actual connection,
    // not elapsed wall time or a test-only flag.
    assert_eq!(run_sqlite_readonly(&db,"PRAGMA busy_timeout;").unwrap(),"0\n");
    // RETURNING requires the same reader to step the write statement. The
    // file itself must refuse; a read/write-open mutation would change it.
    let refused=run_sqlite_readonly(&db,"UPDATE meta SET value='other' WHERE key='0' RETURNING value;");
    assert!(refused.is_err(),"the actual connection opened the store for writing");
    assert_eq!(run_sqlite_readonly(&db,"SELECT value FROM meta WHERE key='0';").unwrap(),"first\n");
    assert_eq!(fs::read(&db).unwrap(),before);
    assert_eq!(fs::metadata(&db).unwrap().modified().unwrap(),modified);
}

#[cfg(windows)]
#[test]
fn job252_cursor_sqlite_preserves_broken_unknown_and_missing_blob_refusals() {
    let tmp=TempRoot::new("cursor-refusal");
    let home=tmp.0.join(".cursor");
    let now_ms=parse_iso_ms("2026-10-19T12:00:00Z").unwrap();
    let cwd=tmp.0.to_string_lossy().into_owned();
    let folder=cursor_fixture(&home,&cwd,now_ms);
    let db=folder.join("store.db");
    assert_eq!(list_cursor_sessions(&home,Some(now_ms)).len(),1);
    let before=fs::read(&db).unwrap();
    assert!(cursor_exchanges(&home,CURSOR_ID,&cwd).is_ok());
    assert_eq!(fs::read(&db).unwrap(),before);
    // The root row still exists and the chat still lists, but its blobs
    // disappeared. Do not import a prefix of a conversation.
    sqlite_exec(&db,"DELETE FROM blobs;");
    assert_eq!(list_cursor_sessions(&home,Some(now_ms)).len(),1);
    assert_eq!(cursor_exchanges(&home,CURSOR_ID,&cwd).unwrap_err(),"A Cursor message is unavailable or too large to import.");
    // Invalid metadata stays a refusal, not a synthetic empty conversation.
    sqlite_exec(&db,"UPDATE meta SET value='not hex' WHERE key='0';");
    assert!(list_cursor_sessions(&home,Some(now_ms)).is_empty());
    assert_eq!(cursor_exchanges(&home,CURSOR_ID,&cwd).unwrap_err(),"Unknown Cursor session format.");
    fs::write(&db,b"not sqlite").unwrap();
    let broken=fs::read(&db).unwrap();
    assert!(list_cursor_sessions(&home,Some(now_ms)).is_empty());
    assert!(cursor_exchanges(&home,CURSOR_ID,&cwd).is_err());
    assert_eq!(fs::read(&db).unwrap(),broken);
}

#[cfg(windows)]
#[test]
fn job252_cursor_sqlite_busy_read_is_refused_and_never_becomes_empty_data() {
    let tmp=TempRoot::new("cursor-held");
    let db=tmp.0.join("store.db");
    sqlite_exec(&db,"CREATE TABLE meta(key TEXT PRIMARY KEY,value TEXT); INSERT INTO meta VALUES('0','first');");
    let held=rusqlite::Connection::open(&db).unwrap();
    held.execute_batch("BEGIN EXCLUSIVE;").unwrap();
    let held_result=run_sqlite_readonly(&db,"SELECT value FROM meta WHERE key='0';");
    assert!(held_result.is_err(),"a held store is unknown, not an empty list");
    held.execute_batch("ROLLBACK;").unwrap();
    assert_eq!(run_sqlite_readonly(&db,"SELECT value FROM meta WHERE key='0';").unwrap(),"first\n");
}
