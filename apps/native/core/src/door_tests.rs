//! The door's listener, files and folder rule (locust-mcp-host.ts, app-folder.ts, the stdio bridge).
use super::*;
use std::io::{Read, Write};

pub(super) fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("locust-door-{name}-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub(super) fn echo_door(dir: &Path) -> Door {
    let call: Caller = Arc::new(|name: &str, args: &Value| crate::door_tools::ToolResult::ok(format!("{name} {args}")).to_json());
    Door::with(dir.to_path_buf(), "/Applications/Locust Native.app/x", Arc::new(Mutex::new(Settings::default())), call)
}

fn post(url: &str, token: Option<&str>, extra: &str, body: &str) -> String {
    let address = url.trim_start_matches("http://").split('/').next().unwrap().to_owned();
    let mut s = TcpStream::connect(address).unwrap();
    let auth = token.map(|t| format!("authorization: Bearer {t}\r\n")).unwrap_or_default();
    write!(s, "POST /tools/call HTTP/1.1\r\nhost: x\r\n{auth}{extra}content-length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

#[test]
fn the_door_is_off_until_turned_on_and_answers_only_its_current_token() {
    let dir = temp("token");
    let door = echo_door(&dir);
    std::fs::write(door.connection_path(), "{\"stale\":true}").unwrap();
    let state = door.load();
    assert!(!state.settings.enabled);
    assert!(!door.connection_path().exists(), "a crashed process's token is never reused");
    assert!(state.claude_command.is_none());
    assert!(state.openclaw_command.is_none(), "no setup lines while off");

    let on = door.set_enabled(true);
    assert!(on.settings.enabled, "{:?}", on.message);
    assert!(on.claude_command.as_deref().unwrap().contains("--door-bridge '"));
    assert!(on.openclaw_command.as_deref().unwrap().starts_with("openclaw mcp add locust-native --command '"));
    let connection: Value = serde_json::from_str(&std::fs::read_to_string(door.connection_path()).unwrap()).unwrap();
    let (url, token) = (connection["url"].as_str().unwrap(), connection["token"].as_str().unwrap());
    assert_eq!(token.len(), 64);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(door.connection_path()).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let body = r#"{"name":"list_teammates","arguments":{}}"#;
    assert!(post(url, None, "", body).starts_with("HTTP/1.1 401"));
    assert!(post(url, Some(&"0".repeat(64)), "", body).starts_with("HTTP/1.1 401"));
    assert!(post(url, Some(token), "origin: https://evil.example\r\n", body).starts_with("HTTP/1.1 403"));
    assert!(post(url, Some(token), "", "not json").starts_with("HTTP/1.1 400"));
    let ok = post(url, Some(token), "", body);
    assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
    assert!(ok.contains("list_teammates {}"));

    // The bridge reads the same file and gets the same answer.
    let through = bridge_call(&door.connection_path(), "list_teammates", &json!({}));
    assert_eq!(through["content"][0]["text"], "list_teammates {}");

    // Off: the listener and the file are gone, and the bridge says Locust is not running.
    let off = door.set_enabled(false);
    assert!(!off.settings.enabled);
    assert!(!door.connection_path().exists());
    assert_eq!(bridge_call(&door.connection_path(), "list_teammates", &json!({}))["content"][0]["text"], NOT_RUNNING);
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap()).unwrap();
    assert_eq!(saved["enabled"], false);
}

/// An engine that was started again reads the saved switches while the person turns the door off: off is what stands.
#[test]
fn a_door_turned_off_while_it_is_being_opened_stays_off() {
    let dir = temp("off-meanwhile");
    std::fs::write(dir.join(SETTINGS_FILE), r#"{"enabled":true}"#).unwrap();
    let (opening, at) = std::sync::mpsc::channel();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let (opening, wait) = (Mutex::new(opening), Mutex::new(wait));
    let door = Arc::new(echo_door(&dir).with_protect_file(Arc::new(move |_: &Path| {
        let _ = opening.lock().unwrap().send(());
        let _ = wait.lock().unwrap().recv();
        Ok(())
    })));
    let loading = door.clone();
    let loading = std::thread::spawn(move || loading.load());
    at.recv_timeout(crate::load_waits::UNDER_LOAD).expect("the door is being opened");
    let switch = door.clone();
    let (done, off) = std::sync::mpsc::channel();
    let switch = std::thread::spawn(move || { switch.set_enabled(false); let _ = done.send(()); });
    // Time enough for a switch that does not wait for the opening.
    let _ = off.recv_timeout(Duration::from_millis(500));
    go.send(()).unwrap();
    loading.join().unwrap();
    switch.join().unwrap();
    assert!(!door.state(None).settings.enabled, "the person turned it off");
    assert!(!door.connection_path().exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// An editor's first session is written down in the same file as the switches: not while one of them is being changed.
#[test]
fn an_editors_first_session_waits_for_a_switch_that_is_being_saved() {
    let dir = temp("editor-waits");
    let door = Arc::new(echo_door(&dir));
    let one = door.changing.lock().unwrap();
    let opened = door.clone();
    let (done, noted) = std::sync::mpsc::channel();
    let opened = std::thread::spawn(move || { let _ = done.send(opened.note_editor().settings.editor_seen); });
    assert!(noted.recv_timeout(Duration::from_millis(300)).is_err(), "it did not wait");
    drop(one);
    assert!(noted.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap());
    opened.join().unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_door_reads_what_was_saved_once_before_its_first_change() {
    let dir = temp("load-once");
    std::fs::write(dir.join(SETTINGS_FILE), r#"{"enabled":false,"conversations":true}"#).unwrap();
    let door = echo_door(&dir);
    door.load_once();
    assert!(door.state(None).settings.conversations);
    door.set_conversations(false);
    std::fs::write(dir.join(SETTINGS_FILE), r#"{"enabled":false,"conversations":true}"#).unwrap();
    door.load_once();
    assert!(!door.state(None).settings.conversations, "it was read already");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn f608_only_a_cloud_read_receives_the_long_bridge_budget_and_is_sent_once() {
    let dir = temp("f608");
    let seen = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let log = seen.clone();
    let call: Caller = Arc::new(move |name, args| {
        log.lock().unwrap().push((name.to_owned(), args.clone()));
        ToolResult::ok("fixture answer").to_json()
    });
    let door = Door::with(dir.clone(), "/Applications/Locust Native.app/x", Arc::new(Mutex::new(Settings::default())), call);
    assert!(door.set_enabled(true).settings.enabled);
    let cloud = "cc_0123456789abcdef0123";
    let cases = [
        ("read_reply", json!({"conversation_id":cloud}), 150),
        ("read_reply", json!({"conversation_id":"mission_local","wait_seconds":20}), 60),
        ("read_reply", json!({"conversation_id":"cc_not_hex"}), 60),
        ("read_reply", json!({"conversation_id":"cc_"}), 60),
        ("read_reply", json!({"conversation_id":42}), 60),
        ("send_message", json!({"conversation_id":cloud,"message":"made-up"}), 60),
        ("start_conversation", json!({"cloud":true,"message":"made-up"}), 60),
        ("stop_turn", json!({"conversation_id":cloud}), 60),
        ("unknown_tool", json!({"conversation_id":cloud}), 60),
    ];
    for (name, args, seconds) in &cases {
        BRIDGE_BUDGET_FOR_TEST.with(|slot| slot.set(None));
        let answer = bridge_call(&door.connection_path(), name, args);
        assert_eq!(answer["content"][0]["text"], "fixture answer");
        assert_eq!(BRIDGE_BUDGET_FOR_TEST.with(|slot| slot.get()), Some(Duration::from_secs(*seconds)), "{name} {args}");
    }
    assert_eq!(*seen.lock().unwrap(), cases.iter().map(|(name, args, _)| (name.to_string(), args.clone())).collect::<Vec<_>>(),
        "each bridge request arrives only once; this fixture never calls a provider");
    door.dispose();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_saved_switch_opens_the_door_at_load_with_a_new_token() {
    let dir = temp("reload");
    let first = echo_door(&dir);
    first.load();
    first.set_enabled(true);
    first.set_own_mode(true);
    let old: Value = serde_json::from_str(&std::fs::read_to_string(first.connection_path()).unwrap()).unwrap();
    first.dispose();
    drop(first);
    let again = echo_door(&dir);
    let state = again.load();
    assert!(state.settings.enabled && state.settings.own_mode);
    let new: Value = serde_json::from_str(&std::fs::read_to_string(again.connection_path()).unwrap()).unwrap();
    assert_ne!(old["token"], new["token"]);
}

#[test]
fn a_connection_file_can_only_point_at_this_machine() {
    let dir = temp("redirect");
    let file = dir.join(CONNECTION_FILE);
    for url in ["http://evil.example:1/tools/call", "https://127.0.0.1:1/tools/call", "http://127.0.0.1/tools/call", "http://127.0.0.1:1/other", "http://u:p@127.0.0.1:1/tools/call"] {
        std::fs::write(&file, json!({"url": url, "token": "a".repeat(64)}).to_string()).unwrap();
        assert!(read_connection(&file).is_none(), "{url}");
    }
    std::fs::write(&file, json!({"url": "http://127.0.0.1:1/tools/call", "token": "short"}).to_string()).unwrap();
    assert!(read_connection(&file).is_none());
    std::fs::write(&file, json!({"url": "http://127.0.0.1:1/tools/call", "token": "a".repeat(64)}).to_string()).unwrap();
    assert!(read_connection(&file).is_some());
}

#[test]
fn an_app_may_name_a_known_folder_one_inside_it_or_a_worktree_of_its_repository() {
    let root = temp("folders");
    let known = root.join("project");
    let inside = known.join("src");
    let worktree = root.join("wt");
    let stranger = root.join("stranger");
    for d in [&inside, &worktree, &stranger] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(root.join("file.txt"), "x").unwrap();
    let repo = root.join("project/.git");
    let common = |p: &Path| -> Option<PathBuf> {
        let p = p.canonicalize().ok()?;
        (p.ends_with("project") || p.ends_with("wt")).then(|| repo.clone())
    };
    let known_list = [known.clone()];
    assert_eq!(check_app_folder(inside.to_str().unwrap(), &known_list, &common).unwrap(), inside.canonicalize().unwrap());
    assert!(check_app_folder(worktree.to_str().unwrap(), &known_list, &common).is_ok());
    assert!(check_app_folder(stranger.to_str().unwrap(), &known_list, &common).unwrap_err().contains("is not a folder Locust knows"));
    assert_eq!(check_app_folder("relative/path", &known_list, &common).unwrap_err(), "folder is a full path, from the top of the disk.");
    assert!(check_app_folder(root.join("file.txt").to_str().unwrap(), &known_list, &common).unwrap_err().ends_with("is a file, not a folder."));
    assert!(check_app_folder(root.join("gone").to_str().unwrap(), &known_list, &common).unwrap_err().starts_with("There is no folder at"));
}

#[test]
fn the_bridge_lists_the_tools_and_marks_those_that_only_read() {
    let tools = tool_list();
    let names: Vec<&str> = tools.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    // Electron's bridge order: answer_question after read_reply, carry_on, read_usage, set_teammate_model after list_conversations (0.882).
    assert_eq!(
        names,
        ["list_teammates", "start_conversation", "send_message", "read_reply", "answer_question", "stop_turn", "list_conversations", "carry_on", "read_usage", "set_teammate_model", "list_models", "list_background_runs", "list_routines", "run_routine", "routine_status"]
    );
    for t in tools.as_array().unwrap() {
        let reads = t["annotations"]["readOnlyHint"] == true;
        let writes = ["start_conversation", "send_message", "answer_question", "stop_turn", "carry_on", "set_teammate_model", "run_routine"].contains(&t["name"].as_str().unwrap());
        assert_eq!(reads, !writes, "{}", t["name"]);
    }
    // Electron 0.879: start_conversation needs only a message; with no teammate it takes the agent as runtime.
    let start = tools.as_array().unwrap().iter().find(|t| t["name"] == "start_conversation").unwrap();
    assert_eq!(start["inputSchema"]["required"], json!(["message"]));
    assert_eq!(start["inputSchema"]["properties"]["runtime"]["maxLength"], 40);
    assert!(start["description"].as_str().unwrap().contains("or start a conversation with no teammate on an AI agent you name as runtime, from list_models with no teammate"));
}

// locust-mcp-host.ts mcpSetup (0.754): OpenClaw's line names the server (locust-native, beside Electron's), the program and the bridge's arguments one
// --arg each, POSIX-quoted, and carries the connection file's path, never a token.
#[test]
fn the_openclaw_line_adds_the_door_by_command_and_one_arg_each() {
    let (_, _, openclaw) = super::setup("/Apps/Locust Native/locust-native", "/Users/x/it's here/connection.json");
    assert_eq!(
        openclaw,
        "openclaw mcp add locust-native --command '/Apps/Locust Native/locust-native' --arg '--door-bridge' --arg '/Users/x/it'\\''s here/connection.json'"
    );
}

/// every-turn-start-crosses-the-organization-policy.test.ts: "checks voice, phone, MCP and CLI access in the main process,
/// including saved opt-ins". The door asks the organization's `otherApps` at load and at every turn-on: refused, it stays
/// shut, writes nothing, keeps the person's saved switch, and says why.
// case: checks voice, phone, MCP and CLI access in the main process, including saved opt-ins
// case: ignores a saved MCP opt-in, removes the old connection, and refuses forged enabling
#[test]
fn the_organization_keeps_the_door_shut_even_when_the_person_saved_it_open() {
    let dir = temp("policy");
    let first = echo_door(&dir);
    first.load();
    first.set_enabled(true);
    first.set_own_mode(true);
    first.dispose();
    drop(first);
    let said = "Access from other AI apps, the locust command and editors is off. Set by your organization (otherApps in /etc/locust/policy.json). Nothing was started.";
    let refused = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let gate = refused.clone();
    let managed = echo_door(&dir).with_refusal(Arc::new(move || gate.load(Ordering::Relaxed).then(|| said.to_owned())));
    // An old connection file, a crashed process's, goes at load even while refused.
    std::fs::write(managed.connection_path(), "{}").unwrap();
    let state = managed.load();
    assert!(!state.settings.enabled, "a saved opt-in does not open it");
    assert!(!state.settings.own_mode, "nothing saved is read while refused (locust-mcp-host.ts load)");
    assert_eq!(state.message.as_deref(), Some(said));
    assert!(state.claude_command.is_none() && !managed.connection_path().exists());
    // Turning it on is refused before anything opens or is saved.
    let saved = std::fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap();
    let state = managed.set_enabled(true);
    assert!(!state.settings.enabled && state.message.as_deref() == Some(said));
    assert!(!managed.connection_path().exists());
    assert_eq!(std::fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap(), saved, "the person's saved switch is kept");
    // Lifted: the next load opens it as the person left it.
    refused.store(false, Ordering::Relaxed);
    let state = managed.load();
    assert!(state.settings.enabled && state.settings.own_mode && state.message.is_none());
    assert!(managed.connection_path().exists());
    // Set again while open: the door's own start refuses too.
    refused.store(true, Ordering::Relaxed);
    managed.dispose();
    assert_eq!(managed.start().unwrap_err(), said);
}

#[test]
fn the_door_reads_the_organizations_other_apps_setting() {
    let dir = temp("policy-real");
    let mut policy = serde_json::Map::new();
    policy.insert("otherApps".into(), json!(false));
    policy.insert("phone".into(), json!(true));
    crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState { path: "/etc/locust/policy.json".into(), present: true, policy, error: None }));
    let door = echo_door(&dir);
    let state = door.set_enabled(true);
    crate::org_policy::use_policy_on_this_thread(None);
    assert!(!state.settings.enabled);
    assert_eq!(
        state.message.as_deref(),
        Some("Access from other AI apps, the locust command and editors is off. Set by your organization (otherApps in /etc/locust/policy.json). Nothing was started.")
    );
    // No policy, no refusal.
    assert!(door.set_enabled(true).settings.enabled);
    door.dispose();
}

// case: lets an editor answer cards only once the person turns it on, and keeps that and the editor across a restart
#[test]
fn an_editor_answers_cards_only_once_turned_on_and_both_switches_survive_a_restart() {
    let dir = temp("editors-switch");
    // Only a literal true turns it on.
    for odd in [json!("true"), json!(1), Value::Null] {
        std::fs::write(dir.join(SETTINGS_FILE), json!({"enabled": false, "ownMode": false, "editorAnswers": odd, "editorSeen": odd}).to_string()).unwrap();
        let door = echo_door(&dir);
        let state = door.load();
        assert!(!state.settings.editor_answers && !state.settings.editor_seen, "{odd}");
    }
    std::fs::remove_file(dir.join(SETTINGS_FILE)).unwrap();
    let door = echo_door(&dir);
    assert!(!door.load().settings.editor_answers);
    assert!(door.note_editor().settings.editor_seen);
    assert!(door.set_editor_answers(true).settings.editor_answers);
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap()).unwrap();
    assert_eq!(saved, json!({"enabled": false, "ownMode": false, "editorAnswers": true, "editorSeen": true}));
    let again = echo_door(&dir);
    let state = again.load();
    assert!(state.settings.editor_answers && state.settings.editor_seen);
    assert!(!again.set_editor_answers(false).settings.editor_answers);
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap()).unwrap();
    assert_eq!(saved, json!({"enabled": false, "ownMode": false, "editorSeen": true}));
}

/// index.ts: `cli/*` names go to the editors' sessions in front of the tools, and close with the door.
#[test]
fn an_editors_names_are_answered_by_its_sessions_and_close_with_the_door() {
    let dir = temp("editors-route");
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    let door = Door::for_store(store, "/x");
    let answer = (door.call)("cli/keepalive", &json!({"sessionId": "x", "key": "a".repeat(64)}));
    assert!(answer["content"][0]["text"].as_str().unwrap().contains("no longer connected"), "{answer}");
    let tool = (door.call)("keepalive", &json!({}));
    assert_eq!(tool["content"][0]["text"], "That tool is not offered by Locust.");
    door.dispose();
    let closed = (door.call)("cli/status", &json!({}));
    assert!(closed["content"][0]["text"].as_str().unwrap().contains("Locust is closing"), "{closed}");
}

// locust-mcp-tools.ts:579–581 — listing uses the saved team title, not the turn prompt.
#[test]
fn the_live_door_reads_titles_from_its_own_store() {
    let dir = temp("engine-conversation-titles");
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    crate::people::set_mission_title(&store, "mission_1", "Fix the drums").unwrap();
    let engine = Engine { store, settings: Arc::new(Mutex::new(Settings::default())), voice: false };
    assert_eq!(engine.conversation_titles(), serde_json::Map::from_iter([("mission_1".into(), json!("Fix the drums"))]));
    let _ = std::fs::remove_dir_all(dir);
}

/// Another app is told the short name the window shows, with or without a team file.
#[test]
fn the_live_door_reads_the_short_names_beneath_the_persons() {
    let dir = temp("engine-short-names");
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    for id in ["mission_1", "mission_2"] {
        crate::conversation_names::keep(&store, id, &crate::conversation_names::Named { name: Some("Receipt tax rounding".into()), tried: 1 }).unwrap();
    }
    let engine = Engine { store: store.clone(), settings: Arc::new(Mutex::new(Settings::default())), voice: false };
    assert_eq!(engine.conversation_titles()["mission_1"], "Receipt tax rounding");
    crate::people::set_mission_title(&store, "mission_1", "Mine").unwrap();
    assert_eq!(engine.conversation_titles()["mission_1"], "Mine");
    assert_eq!(engine.conversation_titles()["mission_2"], "Receipt tax rounding");
    let _ = std::fs::remove_dir_all(dir);
}

// locust-mcp-tools.ts:444–453,573–580 — list reads names and saved titles, not a migration.
#[test]
fn the_doors_readers_do_not_import_the_electron_team_into_native() {
    let dir = temp("engine-team-read-only");
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    std::fs::write(
        store.electron().join("teammates.json"),
        json!({"schemaVersion": 1, "teammates": [], "missionTitles": {"mission_1": "Fix the drums"}}).to_string(),
    ).unwrap();
    let engine = Engine { store: store.clone(), settings: Arc::new(Mutex::new(Settings::default())), voice: false };
    assert!(engine.teammates().unwrap().is_empty());
    assert_eq!(engine.conversation_titles()["mission_1"], "Fix the drums");
    assert!(!store.teammates_json_path().unwrap().exists(), "readers must not import the team");
    std::fs::create_dir_all(store.root()).unwrap();

    std::fs::write(store.teammates_json_path().unwrap(), "damaged, do not replace").unwrap();
    assert!(engine.teammates().is_err(), "cannot read an old Electron roster after a corrupt Native file");
    assert!(engine.conversation_titles().is_empty());
    assert_eq!(std::fs::read_to_string(store.teammates_json_path().unwrap()).unwrap(), "damaged, do not replace");
    let _ = std::fs::remove_dir_all(dir);
}

// an-app-reads-usage-and-sets-a-teammates-model.test.ts:31–37; locust-mcp-tools.ts:589–592
// case: gives the window’s own readings, dated by their run, and the agents at their limit
#[test]
fn read_usage_answers_from_the_real_store_without_creating_or_updating_its_cache() {
    let dir = temp("door-read-usage-no-write");
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    const READING: &str = "5-hour window 78% used · from a run at 2026-11-22T05:13:36.175Z";
    let source = json!({"codex": READING}).to_string();
    let source_file = store.electron().join("usage-readings.json");
    std::fs::write(&source_file, &source).unwrap();
    let target = store.root().join("usage-readings.json");
    let call = tools_from_anywhere(store.clone());
    let check = || {
        let result = call("read_usage", &json!({}));
        assert!(!result.is_error, "{}", result.text);
        let value: Value = serde_json::from_str(&result.text).unwrap();
        assert_eq!(value, json!({"usage": {"codex": READING}, "at_limit": {}}));
    };
    check();
    assert!(!target.exists(), "read_usage must not create the usage cache");
    std::fs::create_dir_all(store.root()).unwrap();
    let stale = r#"{"codex":"5-hour window 12% used · from a run at 2026-11-21T05:13:36.175Z"}"#;
    std::fs::write(&target, stale).unwrap();
    check();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), stale, "read_usage must not update the usage cache");
    assert_eq!(std::fs::read_to_string(&source_file).unwrap(), source);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn engine_reads_usage_and_saves_teammate_model_under_org_policy() {
    let dir = temp("engine-usage-model");
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    store
        .save_json(
            "usage-readings.json",
            &json!({"codex": "5-hour window 78% used · from a run at 2026-11-22T05:13:36.175Z"}),
        )
        .unwrap();
    std::fs::create_dir_all(dir.join("native/mission-ledger")).unwrap();
    std::fs::write(
        dir.join("native/mission-ledger/m_lim.jsonl"),
        format!(
            "{}\n{}\n",
            json!({"recordType": "mission.created", "metadata": {"missionId": "m_lim", "runtime": "codex", "resolvedRouteId": "codex:gpt-5-account:default"}}),
            json!({"recordType": "mission.event", "event": {"type": "route.limit_detected", "occurredAt": "2026-11-22T05:14:00.000Z", "sourceAdapter": "codex", "payload": {"kind": "quota-exhausted", "message": "Codex is at its limit."}}}),
        ),
    )
    .unwrap();
    store
        .save_json(
            "teammates.json",
            &json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "name": "Codec", "role": "Custom", "hue": "lime", "createdAt": "2026-11-22T00:00:00.000Z",
                "route": {"runtime": "codex", "model": "gpt-6.1-sol", "mode": "auto", "effort": "high"}}], "missionOwners": {}}),
        )
        .unwrap();
    let engine = Engine { store: store.clone(), settings: Arc::new(Mutex::new(Settings { own_mode: true, conversations: true, ..Default::default() })), voice: false };
    let (windows, at_limit) = engine.usage().unwrap();
    assert_eq!(windows.get("codex").map(String::as_str), Some("5-hour window 78% used · from a run at 2026-11-22T05:13:36.175Z"));
    assert_eq!(at_limit.get("codex").map(String::as_str), Some("Codex is at its limit."));

    // Organization policy refuses a disallowed model before touching teammates.json.
    let mut policy = serde_json::Map::new();
    policy.insert("allowedModels".into(), json!({"codex": ["gpt-6.1-*"]}));
    crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState { path: "/etc/locust/policy.json".into(), present: true, policy, error: None }));
    let denied = engine.save_model("tm_codec", &json!({"runtime": "codex", "model": "gpt-6.2-sol", "mode": "auto", "effort": "high"})).unwrap_err();
    crate::org_policy::use_policy_on_this_thread(None);
    assert!(denied.contains("gpt-6.2-sol") && denied.contains("not allowed"), "{denied}");
    assert_eq!(crate::people::team(&store).unwrap()["teammates"][0]["route"]["model"], "gpt-6.1-sol", "the refused model was not saved");

    // Without policy refusal, the new model is saved to teammates.json.
    engine.save_model("tm_codec", &json!({"runtime": "codex", "model": "gpt-6.2-sol", "mode": "auto", "effort": "high"})).unwrap();
    let team = crate::people::team(&store).unwrap();
    assert_eq!(team["teammates"][0]["route"]["model"], "gpt-6.2-sol");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- other-apps-need-a-current-local-token.test.ts (all remaining cases) --------------------------------------------

/// Sends headers only with an unfinished body (`content-length: 9999`), asserting a rejection arrives before any body.
fn headers_only(url: &str, method: &str, token: Option<&str>, extra: &str) -> String {
    let address = url.trim_start_matches("http://").split('/').next().unwrap().to_owned();
    let mut s = TcpStream::connect(address).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let auth = token.map(|t| format!("authorization: Bearer {t}\r\n")).unwrap_or_default();
    write!(
        s,
        "{method} /tools/call HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-type: application/json\r\ncontent-length: 9999\r\n{auth}{extra}\r\n"
    )
    .unwrap();
    s.flush().unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out
}

// case: keeps each teammate's own mode off by default, saves the switch, and keeps it across a restart and the server switch
#[test]
fn keeps_each_teammates_own_mode_off_by_default_saves_the_switch_and_keeps_it_across_a_restart_and_the_server_switch()
{
    let dir = temp("own-mode");
    // Only a literal true enables ownMode.
    for odd in [json!("true"), json!(1), Value::Null] {
        std::fs::write(dir.join(SETTINGS_FILE), json!({"enabled": false, "ownMode": odd}).to_string()).unwrap();
        let door = echo_door(&dir);
        assert!(!door.load().settings.own_mode, "{odd}");
    }
    std::fs::remove_file(dir.join(SETTINGS_FILE)).unwrap();
    let door = echo_door(&dir);
    assert!(!door.load().settings.own_mode);
    assert!(door.set_own_mode(true).settings.own_mode);
    door.set_enabled(true);
    door.set_enabled(false);
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap()).unwrap();
    assert_eq!(saved, json!({"enabled": false, "ownMode": true}));
    let again = echo_door(&dir);
    assert!(again.load().settings.own_mode);
    assert!(!again.set_own_mode(false).settings.own_mode);
    let _ = std::fs::remove_dir_all(&dir);
}

// case: is off by default, with no connection file or listening socket
#[test]
fn is_off_by_default_with_no_connection_file_or_listening_socket() {
    let dir = temp("default-off");
    let called = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c = called.clone();
    let door = Door::with(
        dir.clone(),
        "/Applications/Locust.app/x",
        Arc::new(Mutex::new(Settings::default())),
        Arc::new(move |_, _| {
            c.fetch_add(1, Ordering::SeqCst);
            json!({})
        }),
    );
    let state = door.load();
    assert!(!state.settings.enabled);
    assert!(!state.settings.own_mode);
    assert!(!door.connection_path().exists());
    assert_eq!(called.load(Ordering::SeqCst), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

// Electron: apps/desktop/src/main/other-apps-need-a-current-local-token.test.ts:72–80.
// case: rejects unauthorized headers without invoking any body reader (%s)
#[test]
fn rejects_unauthorized_headers_before_reading_any_body_or_calling_a_tool() {
    let dir = temp("unauthorized-headers");
    let called = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls = called.clone();
    let door = Door::with(
        dir.clone(),
        "/Applications/Locust.app/x",
        Arc::new(Mutex::new(Settings::default())),
        Arc::new(move |_, _| {
            calls.fetch_add(1, Ordering::SeqCst);
            crate::door_tools::ToolResult::ok("called").to_json()
        }),
    );
    assert!(door.set_enabled(true).settings.enabled);
    let connection: Value = serde_json::from_str(&std::fs::read_to_string(door.connection_path()).unwrap()).unwrap();
    let url = connection["url"].as_str().unwrap();
    let current = connection["token"].as_str().unwrap();
    let wrong = if current == "b".repeat(64) { "c".repeat(64) } else { "b".repeat(64) };
    for (label, token) in [("missing", None), ("wrong", Some(wrong.as_str())), ("stale", Some("old-token"))] {
        // The socket supplies no body bytes and remains open while awaiting the reply.
        // A read-before-authorization would block here instead of returning 401.
        let reply = headers_only(url, "POST", token, "");
        assert!(reply.starts_with("HTTP/1.1 401 Unauthorized\r\n"), "{label}: no immediate 401: {reply:?}");
        let (headers, _) = reply.split_once("\r\n\r\n").unwrap();
        assert!(headers.lines().any(|line| line.eq_ignore_ascii_case("connection: close")), "{label}: no connection close receipt");
        assert_eq!(called.load(Ordering::SeqCst), 0, "{label}: reached the tool");
    }
    let good = post(url, Some(current), "", r#"{"name":"list_teammates","arguments":{}}"#);
    assert!(good.starts_with("HTTP/1.1 200"), "{good}");
    assert_eq!(called.load(Ordering::SeqCst), 1, "the control request must actually reach the tool");
    door.dispose();
    let _ = std::fs::remove_dir_all(&dir);
}

// case: binds only loopback, rejects no/wrong/stale tokens before an unfinished body, and closes while off
#[test]
fn binds_only_loopback_rejects_no_wrong_stale_tokens_before_an_unfinished_body_and_closes_while_off()
{
    let dir = temp("loopback-headers-only");
    let called = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let c = called.clone();
    let door = Door::with(
        dir.clone(),
        "/Applications/Locust.app/x",
        Arc::new(Mutex::new(Settings::default())),
        Arc::new(move |name, args| {
            c.lock().unwrap().push((name.to_owned(), args.clone()));
            crate::door_tools::ToolResult::ok("hello").to_json()
        }),
    );
    assert!(door.set_enabled(true).settings.enabled);
    let first: Value = serde_json::from_str(&std::fs::read_to_string(door.connection_path()).unwrap()).unwrap();
    let first_url = first["url"].as_str().unwrap().to_owned();
    let first_tok = first["token"].as_str().unwrap().to_owned();
    assert!(first_url.starts_with("http://127.0.0.1:"));

    // Rejects missing and wrong tokens BEFORE an unfinished 9999-byte body.
    assert!(headers_only(&first_url, "POST", None, "").starts_with("HTTP/1.1 401"));
    assert!(headers_only(&first_url, "POST", Some(&"f".repeat(64)), "").starts_with("HTTP/1.1 401"));
    assert!(headers_only(&first_url, "POST", Some("old-token"), "").starts_with("HTTP/1.1 401"));
    assert!(called.lock().unwrap().is_empty());

    // Closes while off: connection refused and connection file removed.
    let off = door.set_enabled(false);
    assert!(!off.settings.enabled && !off.settings.own_mode);
    let addr = first_url.trim_start_matches("http://").split('/').next().unwrap();
    assert!(TcpStream::connect(addr).is_err());
    assert!(!door.connection_path().exists());

    // Re-enabled: fresh token, stale token rejected before unfinished body, valid request succeeds.
    assert!(door.set_enabled(true).settings.enabled);
    let second: Value = serde_json::from_str(&std::fs::read_to_string(door.connection_path()).unwrap()).unwrap();
    let second_url = second["url"].as_str().unwrap().to_owned();
    let second_tok = second["token"].as_str().unwrap().to_owned();
    assert_ne!(second_tok, first_tok);
    assert!(headers_only(&second_url, "POST", Some(&first_tok), "").starts_with("HTTP/1.1 401"));
    assert!(called.lock().unwrap().is_empty());

    let ok = post(&second_url, Some(&second_tok), "", r#"{"name":"list_teammates","arguments":{}}"#);
    assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
    assert!(ok.contains("hello"));
    assert_eq!(*called.lock().unwrap(), vec![("list_teammates".to_owned(), json!({}))]);
    door.dispose();
    let _ = std::fs::remove_dir_all(&dir);
}

// case: writes no bearer bytes until account-only file permissions succeed, and fails closed if they cannot
#[test]
fn writes_no_bearer_bytes_until_account_only_file_permissions_succeed_and_fails_closed_if_they_cannot()
{
    let dir = temp("protect-fail");
    let protect_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let pc = protect_calls.clone();
    let door = echo_door(&dir).with_protect_file(Arc::new(move |path| {
        pc.fetch_add(1, Ordering::SeqCst);
        let content = std::fs::read_to_string(path).unwrap();
        assert_eq!(content, "", "no bearer bytes may be written before permissions succeed");
        Err("ACL refused".into())
    }));
    let state = door.set_enabled(true);
    assert!(!state.settings.enabled);
    assert_eq!(protect_calls.load(Ordering::SeqCst), 1);
    assert!(!door.connection_path().exists());
    let _ = std::fs::remove_dir_all(&dir);
}

// case: revokes a valid request while its body is still arriving
#[test]
fn revokes_a_valid_request_while_its_body_is_still_arriving() {
    let dir = temp("revoke-mid-body");
    let called = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c = called.clone();
    let door = Door::with(
        dir.clone(),
        "/Applications/Locust.app/x",
        Arc::new(Mutex::new(Settings::default())),
        Arc::new(move |_, _| {
            c.fetch_add(1, Ordering::SeqCst);
            json!({})
        }),
    );
    assert!(door.set_enabled(true).settings.enabled);
    let conn: Value = serde_json::from_str(&std::fs::read_to_string(door.connection_path()).unwrap()).unwrap();
    let url = conn["url"].as_str().unwrap();
    let tok = conn["token"].as_str().unwrap();
    let addr = url.trim_start_matches("http://").split('/').next().unwrap();

    let body = r#"{"name":"start_conversation","arguments":{}}"#;
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    write!(
        s,
        "POST /tools/call HTTP/1.1\r\nhost: 127.0.0.1\r\nauthorization: Bearer {tok}\r\ncontent-length: {}\r\n\r\n{}",
        body.len(),
        &body[..5]
    )
    .unwrap();
    s.flush().unwrap();
    // Give the handler thread time to read headers and block waiting for the rest of the body.
    std::thread::sleep(Duration::from_millis(60));
    // Revoke the token while the body is still arriving.
    *door.token.lock().unwrap() = None;
    write!(s, "{}", &body[5..]).unwrap();
    s.flush().unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    assert!(out.starts_with("HTTP/1.1 401"), "{out}");
    assert_eq!(called.load(Ordering::SeqCst), 0);
    door.dispose();
    let _ = std::fs::remove_dir_all(&dir);
}

// case: refuses browser origins and non-tool routes before reading their bodies
#[test]
fn refuses_browser_origins_and_non_tool_routes_before_reading_their_bodies() {
    let dir = temp("origin-route");
    let called = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c = called.clone();
    let door = Door::with(
        dir.clone(),
        "/Applications/Locust.app/x",
        Arc::new(Mutex::new(Settings::default())),
        Arc::new(move |_, _| {
            c.fetch_add(1, Ordering::SeqCst);
            json!({})
        }),
    );
    assert!(door.set_enabled(true).settings.enabled);
    let conn: Value = serde_json::from_str(&std::fs::read_to_string(door.connection_path()).unwrap()).unwrap();
    let url = conn["url"].as_str().unwrap();
    let tok = conn["token"].as_str().unwrap();

    assert!(headers_only(url, "POST", Some(tok), "origin: https://example.test\r\n").starts_with("HTTP/1.1 403"));
    assert!(headers_only(url, "GET", Some(tok), "").starts_with("HTTP/1.1 403"));
    assert_eq!(called.load(Ordering::SeqCst), 0);
    door.dispose();
    let _ = std::fs::remove_dir_all(&dir);
}

// case: keeps setup text token-free and safely quotes spaces, backslashes and PowerShell expansion
#[test]
fn keeps_setup_text_token_free_and_safely_quotes_spaces_backslashes_and_powershell_expansion() {
    let (claude, codex, openclaw) = super::setup(
        "/Applications/Locust.app/Contents/MacOS/Locust",
        "/Users/ian/Library/Application Support/Locust/it's $HOME`x`\\conn.json",
    );
    assert_eq!(
        claude,
        "claude mcp add --transport stdio --scope user locust-native -- '/Applications/Locust.app/Contents/MacOS/Locust' --door-bridge '/Users/ian/Library/Application Support/Locust/it'\\''s $HOME`x`\\conn.json'"
    );
    assert!(codex.contains("[mcp_servers.locust_native]"));
    assert!(codex.contains("\\\\conn.json"));
    assert_eq!(
        openclaw,
        "openclaw mcp add locust-native --command '/Applications/Locust.app/Contents/MacOS/Locust' --arg '--door-bridge' --arg '/Users/ian/Library/Application Support/Locust/it'\\''s $HOME`x`\\conn.json'"
    );
    for line in [&claude, &codex, &openclaw] {
        assert!(!line.contains("token"));
    }
}

// case: remembers enabling across app restarts but never reuses the old token, and disposes without reopening
#[test]
fn remembers_enabling_across_app_restarts_but_never_reuses_the_old_token_and_disposes_without_reopening()
{
    let dir = temp("restart-dispose");
    let first = echo_door(&dir);
    assert!(first.set_enabled(true).settings.enabled);
    let old: Value = serde_json::from_str(&std::fs::read_to_string(first.connection_path()).unwrap()).unwrap();
    first.dispose();

    let next = echo_door(&dir);
    assert!(next.load().settings.enabled);
    let fresh: Value = serde_json::from_str(&std::fs::read_to_string(next.connection_path()).unwrap()).unwrap();
    assert_ne!(fresh["token"], old["token"]);

    next.dispose();
    assert!(!next.set_enabled(true).settings.enabled);
    assert!(!next.connection_path().exists());
    let _ = std::fs::remove_dir_all(&dir);
}

// A wrong token is refused before the body is read; the refusal must still reach a client that is sending a long body,
// rather than the close resetting the connection and losing it (the CLI read that as "the connection ended", the
// release-only cli_client flake). Node's server under Electron reads the rest out before closing; so does the door.
#[test]
fn a_refused_request_still_hears_its_refusal_while_its_body_is_arriving() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let token = Mutex::new(Some("a".repeat(64)));
        handle(stream, &token, &|_, _| json!(null));
    });
    let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
    client.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
    let body = vec![b'x'; 256 * 1024];
    let head = format!(
        "POST /tools/call HTTP/1.1\r\nhost: 127.0.0.1\r\nauthorization: Bearer {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n",
        "b".repeat(64),
        body.len()
    );
    client.write_all(head.as_bytes()).unwrap();
    let _ = client.write_all(&body);
    let mut answer = String::new();
    let read = client.read_to_string(&mut answer);
    server.join().unwrap();
    assert!(read.is_ok(), "the refusal was lost to a reset: {read:?}");
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
}

// case: the door's engine hands an app's message to the running turn itself (steer #55 break 03: a door that refused
// without asking the engine went unseen, since every steer test used a fake door)
#[test]
fn the_doors_engine_gives_an_apps_message_to_the_running_turn() {
    let dir = temp("steer");
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    let engine = Engine { store, settings: Arc::new(Mutex::new(Settings { own_mode: true, ..Settings::default() })), voice: false };
    let mission = format!("mission_door_steer_{}", crate::invariants::unique_nanos());
    // Every engine test resets the runs that take a message mid-turn as it takes and lets go of the engine: hold it
    // too, or one running beside this test wipes this run before its message is given.
    let _engine = crate::native::hooks::install(engine.store.clone(), None);
    crate::mid_turn::run_began(&mission, true);
    let loop_side = {
        let mission = mission.clone();
        std::thread::spawn(move || {
            let deadline = Instant::now() + crate::load_waits::UNDER_LOAD;
            while Instant::now() < deadline {
                let (offered, _) = crate::mid_turn::take_for(&mission);
                if let Some(one) = offered.into_iter().next() {
                    let seen = (one.text.clone(), one.from.clone());
                    one.answer(true);
                    return Some(seen);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            None
        })
    };
    let given = Locust::steer_message(&engine, &mission, "Stop at 100.", "msg_door_1");
    let seen = loop_side.join().unwrap();
    crate::mid_turn::run_ended(&mission);
    assert_eq!(given, crate::mid_turn::Given::Steered);
    assert_eq!(seen, Some(("Stop at 100.".to_owned(), "app".to_owned())), "the run's loop got it, marked as the app's");
}

// case: apps/desktop/src/main/index.ts:10445–10449 (an app's start through the door sends mission-started once the start
// was accepted). The door's own engine on the in-process engine with a fake agent: the window's start flag is raised by
// the door's start itself, not only by the relay's.
// Uses soak_tests's POSIX #!/bin/sh fake agent script.
#[cfg(unix)]
#[test]
fn an_apps_accepted_start_through_the_door_reaches_the_windows_list() {
    let _flag = crate::invariants::lock(&crate::engine_api::STARTS_FLAG);
    let t = crate::soak_tests::Temp::new("door-start");
    let _engine = crate::native::hooks::install(t.store(), crate::soak_tests::fake("quick"));
    let engine = Engine { store: t.store(), settings: Arc::new(Mutex::new(Settings { own_mode: true, ..Settings::default() })), voice: false };
    let _ = crate::engine_api::take_conversation_starts();
    let request = StartRequest {
        teammate: crate::soak_tests::codex(&t),
        prompt: "Review the notes.".into(),
        follow_up_of: None,
        mode: crate::approval::Mode::Ask,
        folder: None,
        runtime: None,
        model: None,
        effort: None,
        account: None,
        message_id: None,
    };
    let begun = engine.start(request).expect("the fake agent's start is accepted");
    assert!(crate::engine_api::take_conversation_starts(), "the door's accepted start tells the window to refresh its list");
    crate::soak_tests::finished(&begun.mission_id);
}

#[test]
fn job249_c0_door_entropy_failure_keeps_the_listener_off_with_no_connection_file() {
    let dir = temp("entropy");
    let door = echo_door(&dir);
    let state = crate::secure_random::failing(|| door.set_enabled(true));
    assert!(!state.settings.enabled);
    assert_eq!(state.message.as_deref(), Some("The local server setting could not be saved. The server is off; no conversation was started."));
    assert!(state.claude_command.is_none() && state.openclaw_command.is_none());
    assert!(!door.connection_path().exists());
    assert!(!dir.join(SETTINGS_FILE).exists());
    assert!(door.listening.lock().unwrap().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// Switching the door off, not a hand-cleared token, refuses a request already arriving: its tool never runs.
#[test]
fn switching_the_door_off_refuses_a_request_whose_body_is_still_arriving() {
    let dir = temp("off-mid-body");
    let called = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c = called.clone();
    let door = Door::with(
        dir.clone(),
        "/Applications/Locust.app/x",
        Arc::new(Mutex::new(Settings::default())),
        Arc::new(move |_, _| {
            c.fetch_add(1, Ordering::SeqCst);
            json!({})
        }),
    );
    assert!(door.set_enabled(true).settings.enabled);
    let conn: Value = serde_json::from_str(&std::fs::read_to_string(door.connection_path()).unwrap()).unwrap();
    let url = conn["url"].as_str().unwrap();
    let tok = conn["token"].as_str().unwrap();
    let addr = url.trim_start_matches("http://").split('/').next().unwrap();

    let body = r#"{"name":"start_conversation","arguments":{}}"#;
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    write!(
        s,
        "POST /tools/call HTTP/1.1\r\nhost: 127.0.0.1\r\nauthorization: Bearer {tok}\r\ncontent-length: {}\r\n\r\n{}",
        body.len(),
        &body[..5]
    )
    .unwrap();
    s.flush().unwrap();
    // Give the handler thread time to read headers and block waiting for the rest of the body.
    std::thread::sleep(Duration::from_millis(60));
    // The person switches the door off while the body is still arriving.
    assert!(!door.set_enabled(false).settings.enabled);
    write!(s, "{}", &body[5..]).unwrap();
    s.flush().unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    assert!(out.starts_with("HTTP/1.1 401"), "{out}");
    assert_eq!(called.load(Ordering::SeqCst), 0);
    door.dispose();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder whose name only begins with a known folder's is not inside it.
#[test]
fn a_folder_whose_name_begins_like_a_known_one_is_not_known() {
    let root = temp("folders-prefix");
    let known = root.join("project");
    let private = root.join("project-private");
    for d in [&known, &private] {
        std::fs::create_dir_all(d).unwrap();
    }
    let none = |_: &Path| -> Option<PathBuf> { None };
    let known_list = [known.clone()];
    assert!(check_app_folder(known.to_str().unwrap(), &known_list, &none).is_ok());
    assert!(
        check_app_folder(private.to_str().unwrap(), &known_list, &none).unwrap_err().contains("is not a folder Locust knows")
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// The live door finds a message in the record of the turn it started or was handed to, behind the newest one.
#[test]
fn a_message_id_is_found_in_the_conversations_earlier_turns() {
    let dir = temp("earlier-message-ids");
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    let ledger = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger).unwrap();
    let given = json!({"schemaVersion": 27, "recordType": "mission.event", "event": {"sequence": 1, "occurredAt": "2026-01-01T00:00:01Z", "type": "adapter.diagnostic",
        "payload": crate::mid_turn::steered_payload("And the docs.", "app", "say \"hi\"")}});
    for (id, before, message, more) in [("m1", None, "first", Some(given)), ("m2", Some("m1"), "second", None), ("m3", Some("m2"), "third", None)] {
        let mut meta = json!({"missionId": id, "prompt": "Synthetic prompt", "runtime": "codex", "model": "sample", "createdAt": "2026-01-01T00:00:00Z", "startedBy": {"kind": "mcp", "messageId": message}});
        if let Some(before) = before { meta["continuesFrom"] = json!({"missionId": before}); }
        let mut lines = json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": meta}).to_string() + "\n";
        if let Some(more) = more { lines += &(more.to_string() + "\n"); }
        std::fs::write(ledger.join(format!("{id}.jsonl")), lines).unwrap();
    }
    let _engine = crate::native::hooks::install(store.clone(), None);
    let engine = Engine { store, settings: Arc::new(Mutex::new(Settings::default())), voice: false };
    let found = |from: &str, id: &str| engine.earlier_turn_naming(from, id).map(|turn| turn.mission_id);
    assert_eq!(found("m3", "first").as_deref(), Some("m1"));
    assert_eq!(found("m3", "second").as_deref(), Some("m2"));
    assert_eq!(found("m3", "say \"hi\"").as_deref(), Some("m1"));
    assert_eq!(found("m3", "third"), None, "the newest turn is looked at by itself");
    assert_eq!(found("m3", "docs"), None, "words in a message are not its id");
    assert_eq!(found("m1", "first"), None);
    // Back to its first turn, past where a conversation is followed for anything else.
    let long = crate::groups::MAX_CHAIN_HOPS + 8;
    for n in 4..=long {
        let meta = json!({"missionId": format!("m{n}"), "prompt": "Synthetic prompt", "runtime": "codex", "model": "sample", "createdAt": "2026-01-01T00:00:00Z",
            "continuesFrom": {"missionId": format!("m{}", n - 1)}});
        std::fs::write(ledger.join(format!("m{n}.jsonl")), json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": meta}).to_string() + "\n").unwrap();
    }
    assert_eq!(found(&format!("m{long}"), "first").as_deref(), Some("m1"));
    drop(_engine);
    let _ = std::fs::remove_dir_all(dir);
}
