use super::*;
use std::{fs, io::Write, path::Path, sync::mpsc::SyncSender};

const WAIT: Duration = crate::load_waits::UNDER_LOAD;
const OFFER: &str = "v=0\r\noffer";
const ANSWER: &str = "v=0\r\nanswer";

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Arc<Self> {
        let path = std::env::temp_dir().join(format!(
            "locust-codex-voice-{}",
            crate::invariants::unique_nanos()
        ));
        fs::create_dir_all(path.join("acme")).unwrap();
        fs::write(path.join("notifications"), b"").unwrap();
        Arc::new(Self(path))
    }

    fn wire(&self) -> Vec<Value> {
        fs::read_to_string(self.0.join("wire"))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    fn params(&self, method: &str) -> Value {
        self.wire()
            .into_iter()
            .find(|wire| wire["method"] == method)
            .unwrap_or_else(|| panic!("No {method} on wire"))["params"]
            .clone()
    }

    fn reply(&self, id: u64) -> Value {
        self.wire()
            .into_iter()
            .find(|wire| wire["method"].is_null() && wire["id"] == id)
            .map_or(Value::Null, |wire| wire["result"].clone())
    }

    fn send(&self, wire: Value) {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(self.0.join("notifications"))
            .unwrap();
        writeln!(file, "{wire}").unwrap();
    }

    fn pids(&self) -> Vec<u32> {
        fs::read_to_string(self.0.join("pids"))
            .unwrap_or_default()
            .lines()
            .map(|line| line.parse().unwrap())
            .collect()
    }

    fn assert_gone(&self) {
        for pid in self.pids() {
            // A real child was started and reaped by Codex::drop.
            assert_eq!(unsafe { libc::kill(pid as i32, 0) }, -1);
            assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
        }
    }

    fn ask(&self, id: u64, server: &str, kind: &str, mode: &str) {
        self.send(json!({
            "id":id,"method":"mcpServer/elicitation/request","params":{
                "threadId":"thread_1","serverName":server,"mode":mode,
                "_meta":{"codex_approval_kind":kind,"tool_params_display":[
                    {"display_name":"subject","value":"Status"},{"display_name":"priority","value":1}
                ]},
                "message":format!("Allow the {server} MCP server to run tool \"send_note\"?")
            }
        }));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Lease(Arc<Fixture>, AddOn);
impl CallAddOn for Lease {
    fn configuration(&self) -> &AddOn {
        &self.1
    }

    fn close_scope(&self) {
        fs::write(self.0.0.join("addon-scope-closed"), b"").unwrap();
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        fs::write(self.0.0.join("addon-closed"), b"").unwrap();
    }
}

struct Hold {
    entered: SyncSender<()>,
    resume: Mutex<Receiver<()>>,
}
impl Hold {
    fn wait(&self) {
        // A replacement may look for Codex again after the first hold.
        if self.entered.send(()).is_ok() {
            let _ = crate::invariants::lock(&self.resume).recv_timeout(WAIT);
        }
    }
}
fn hold() -> (Hold, Receiver<()>, SyncSender<()>) {
    let (entered, notice) = mpsc::sync_channel(1);
    let (resume, waiter) = mpsc::sync_channel(1);
    (
        Hold {
            entered,
            resume: Mutex::new(waiter),
        },
        notice,
        resume,
    )
}

struct Host {
    fixture: Arc<Fixture>,
    scenario: &'static str,
    discover_hold: Option<Hold>,
    add_on_hold: Option<Hold>,
    add_on: bool,
    policy: Option<&'static str>,
}

impl CallHost for Host {
    fn policy_refusal(&self, _: &CallOptions) -> Option<String> {
        self.policy.map(str::to_owned)
    }

    fn discover(&self) -> Option<Command> {
        if let Some(hold) = &self.discover_hold {
            hold.wait();
        }
        if self.scenario == "missing" {
            return None;
        }
        let mut command = Command::new("python3");
        command
            .env_clear()
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../scripts/fixtures/voice-app-server.py"
            ))
            .arg(&self.fixture.0)
            .arg(self.scenario);
        Some(command)
    }

    fn open_add_on(&self, _: &CallOptions) -> Option<Box<dyn CallAddOn>> {
        if !self.add_on {
            return None;
        }
        fs::write(self.fixture.0.join("addon-opened"), b"").unwrap();
        if let Some(hold) = &self.add_on_hold {
            hold.wait();
        }
        Some(Box::new(Lease(
            self.fixture.clone(),
            AddOn {
                command: "Locust.exe".into(),
                args: vec!["bridge.mjs".into(), "connection.json".into()],
                env: [("ELECTRON_RUN_AS_NODE".into(), "1".into())].into(),
            },
        )))
    }
}

fn options(folder: &Path) -> CallOptions {
    CallOptions {
        folder: folder.join("acme"),
        offer: OFFER.into(),
        teammate: None,
        voice: None,
        preview: None,
        connectors: false,
        anchor_turn: None,
    }
}

fn setup(scenario: &'static str, changes: impl FnOnce(&mut Host)) -> (Arc<Fixture>, VoiceCalls) {
    let fixture = Fixture::new();
    let mut host = Host {
        fixture: fixture.clone(),
        scenario,
        discover_hold: None,
        add_on_hold: None,
        add_on: false,
        policy: None,
    };
    changes(&mut host);
    let mut voice = VoiceCalls::new(Arc::new(host));
    voice.times.request = WAIT;
    voice.times.answer = WAIT;
    voice.times.stop = Duration::from_millis(150);
    (fixture, voice)
}

fn ready(window: &CallWindow) {
    assert_eq!(
        window.started.recv_timeout(WAIT).unwrap(),
        Ok(ANSWER.into())
    );
}

fn event(window: &CallWindow) -> CallEvent {
    window.events.recv_timeout(WAIT).unwrap()
}

fn done(window: &CallWindow) {
    for _ in 0..40 {
        if matches!(event(window), CallEvent::Ended(_)) {
            return;
        }
    }
    panic!("Call never ended");
}

fn stop(voice: &VoiceCalls, window: &CallWindow, fixture: &Fixture) {
    voice.stop();
    done(window);
    fixture.assert_gone();
}

fn until(what: &str, condition: impl FnMut() -> bool) {
    crate::load_waits::wait_for(what, condition);
}

fn with_call(
    scenario: &'static str,
    changes: impl FnOnce(&mut CallOptions),
) -> (Arc<Fixture>, VoiceCalls, CallWindow) {
    let (fake, voice) = setup(scenario, |_| {});
    let mut opts = options(&fake.0);
    changes(&mut opts);
    let window = voice.start(opts).unwrap();
    ready(&window);
    (fake, voice, window)
}

// case: is asked of Codex on a read-only thread with every add-on off, and the answer comes back
#[test]
fn sends_the_offer_to_the_existing_codex_transport() {
    let (fake, voice, window) = with_call("", |_| {});
    let init = fake.params("initialize");
    assert_eq!(init["capabilities"]["experimentalApi"], true);
    let thread = fake.params("thread/start");
    assert_eq!(thread["cwd"], fake.0.join("acme").to_str().unwrap());
    assert_eq!(thread["sandbox"], "read-only");
    assert_eq!(thread["approvalPolicy"], "untrusted");
    assert_eq!(thread["ephemeral"], true);
    assert_eq!(thread["config"], json!({
        "features.plugins": false,
        "features.hooks": false,
        "notify": [],
        "features.shell_tool": false,
        "features.browser_use": false,
        "features.browser_use_external": false,
        "features.in_app_browser": false,
        "features.computer_use": false,
        "features.apps": false,
        "mcp_servers.robinhood.enabled": false,
        "mcp_servers.remote_notes.enabled": false,
    }));
    let start = fake.params("thread/realtime/start");
    assert_eq!(start["threadId"], "thread_1");
    assert_eq!(start["outputModality"], "audio");
    assert_eq!(start["version"], "v3");
    assert_eq!(start["transport"], json!({"type":"webrtc","sdp":OFFER}));
    assert!(
        start["realtimeStartInstructions"]
            .as_str()
            .unwrap()
            .contains("\"acme\"")
    );
    let wire = fake.wire();
    let methods: Vec<_> = wire
        .iter()
        .filter_map(|wire| wire["method"].as_str())
        .collect();
    assert_eq!(
        &methods[..5],
        &[
            "initialize",
            "initialized",
            "account/read",
            "config/read",
            "thread/start"
        ]
    );
    assert!(!methods.contains(&"mcpServerStatus/list"));
    assert_eq!(fake.pids().len(), 1);
    stop(&voice, &window, &fake);
}

// case: says what is said, refuses whatever Codex asks to do, and ends with End
#[test]
fn relays_words_and_declines_commands() {
    let (fake, voice, window) = with_call("", |_| {});
    for (method, role, key, words) in [
        ("delta", "user", "delta", "What is two"),
        ("done", "user", "text", "What is two plus two"),
        ("done", "assistant", "text", "That’s four."),
    ] {
        fake.send(
            json!({"method":format!("thread/realtime/transcript/{method}"),"params":{
                "threadId":"thread_1","role":role,(key):words
            }}),
        );
    }
    fake.send(json!({"method":"turn/started","params":{"threadId":"other"}}));
    fake.send(json!({"method":"turn/started","params":{"threadId":"thread_1"}}));
    fake.send(json!({"id":99,"method":"item/commandExecution/requestApproval","params":{"threadId":"thread_1"}}));
    assert_eq!(
        event(&window),
        CallEvent::Partial("you", "What is two".into())
    );
    assert_eq!(
        event(&window),
        CallEvent::Said("you", "What is two plus two".into())
    );
    assert_eq!(
        event(&window),
        CallEvent::Said("voice", "That’s four.".into())
    );
    assert_eq!(event(&window), CallEvent::Working(true));
    until("declines the command", || !fake.reply(99).is_null());
    assert_eq!(fake.reply(99), json!({"decision":"decline"}));
    stop(&voice, &window, &fake);
    assert_eq!(fake.params("thread/realtime/stop")["threadId"], "thread_1");
}

fn refused(scenario: &'static str, message: &str) {
    let (fake, voice) = setup(scenario, |_| {});
    let window = voice.start(options(&fake.0)).unwrap();
    assert!(
        window
            .started
            .recv_timeout(WAIT)
            .unwrap()
            .unwrap_err()
            .contains(message)
    );
    done(&window);
    fake.assert_gone();
    if scenario != "service-error" {
        assert!(
            !fake
                .wire()
                .iter()
                .any(|wire| wire["method"] == "thread/start")
        );
    }
}

// case: is not placed on an API key, and says how to fix it
#[test]
fn requires_the_chatgpt_account() {
    refused("key", "Codex is signed in with an API key.");
}

// case: is not placed when the settings cannot be read: nothing is left on by accident (Sol’s #2)
#[test]
fn fails_closed_without_config() {
    refused("no-config", rules::SETTINGS_UNREAD);
}

// case: says the voice service’s refusal in words, and stops the server
#[test]
fn explains_service_errors() {
    refused("service-error", "sign Codex in with ChatGPT");
}

// case: needs a folder, and Codex
#[test]
fn needs_folder_and_codex_before_starting() {
    refused("missing", MISSING_CODEX);
    let (fake, voice) = setup("", |_| {});
    let opts = CallOptions {
        folder: PathBuf::new(),
        ..options(&fake.0)
    };
    let window = voice.start(opts).unwrap();
    assert_eq!(
        window.started.recv_timeout(WAIT).unwrap(),
        Err("Pick a folder first.".into())
    );
    done(&window);
    assert!(fake.pids().is_empty());
}

// case: runs one start at a time: a second press ends the first before it spawns anything (#6)
#[test]
fn replacement_takes_the_start_ticket() {
    let (held, entered, resume) = hold();
    let (fake, voice) = setup("", |host| host.discover_hold = Some(held));
    let first = voice.start(options(&fake.0)).unwrap();
    entered.recv_timeout(WAIT).unwrap();
    let second = voice.start(options(&fake.0)).unwrap();
    resume.send(()).unwrap();
    assert_eq!(
        first.started.recv_timeout(WAIT).unwrap(),
        Err(ENDED_EARLY.into())
    );
    entered.recv_timeout(WAIT).unwrap();
    resume.send(()).unwrap();
    ready(&second);
    assert_eq!(fake.pids().len(), 1);
    stop(&voice, &second, &fake);
}

// case: reaches a start still finding Codex: End then spawns nothing (#6)
#[test]
fn end_cancels_discovery_before_spawn() {
    let (held, entered, resume) = hold();
    let (fake, voice) = setup("", |host| host.discover_hold = Some(held));
    let window = voice.start(options(&fake.0)).unwrap();
    entered.recv_timeout(WAIT).unwrap();
    voice.stop();
    resume.send(()).unwrap();
    assert_eq!(
        window.started.recv_timeout(WAIT).unwrap(),
        Err(ENDED_EARLY.into())
    );
    done(&window);
    assert!(fake.pids().is_empty());
}

// case: reaches a start already talking to Codex: End stops it there and the server goes (#6)
#[test]
fn end_interrupts_a_wait_for_initialize() {
    let (fake, voice) = setup("no-initialize", |_| {});
    let window = voice.start(options(&fake.0)).unwrap();
    until("fake received initialize", || !fake.wire().is_empty());
    stop(&voice, &window, &fake);
    assert_eq!(
        window.started.recv_timeout(WAIT).unwrap(),
        Err(ENDED_EARLY.into())
    );
}

// case: hands back no answer for a call that closed as it came (#11)
#[test]
fn a_closed_call_has_no_answer() {
    let closed = "The voice service closed the call";
    // Both lines come in one write, and the reader hands them on one by one. Now and then on a busy computer the second is
    // a moment behind: that call began and ended at once, with the same words. Only never being refused is a fault.
    let refused = (0..8).any(|_| {
        let (fake, voice) = setup("closed-on-start", |_| {});
        let window = voice.start(options(&fake.0)).unwrap();
        let answer = window.started.recv_timeout(WAIT).unwrap();
        match &answer {
            Err(why) => {
                assert!(why.contains(closed), "{why}");
                done(&window);
            }
            Ok(_) => match event(&window) {
                CallEvent::Ended(Some(why)) => assert!(why.contains(closed), "{why}"),
                other => panic!("{other:?}"),
            },
        }
        fake.assert_gone();
        answer.is_err()
    });
    assert!(refused);
}

// case: does not wait on a Codex that never says it stopped (#12)
#[test]
fn end_reaps_a_server_that_does_not_acknowledge_stop() {
    let (fake, voice, window) = with_call("no-stop", |_| {});
    voice.stop();
    assert_eq!(
        window.events.recv_timeout(Duration::from_secs(5)).unwrap(),
        CallEvent::Ended(None)
    );
    fake.assert_gone();
}

// case: ends at once when the app quits
#[test]
fn quit_skips_the_stop_handshake() {
    let (fake, voice, window) = with_call("no-stop", |_| {});
    voice.dispose();
    done(&window);
    assert!(
        !fake
            .wire()
            .iter()
            .any(|wire| wire["method"] == "thread/realtime/stop")
    );
    fake.assert_gone();
}

// case: gives the call’s thread Locust’s own add-on, under the call’s own name, and tells Codex how to hand over
#[test]
fn add_on_uses_its_own_name_and_instructions() {
    let (fake, voice) = setup("", |host| host.add_on = true);
    let window = voice.start(options(&fake.0)).unwrap();
    ready(&window);
    let cfg = fake.params("thread/start")["config"].clone();
    assert_eq!(cfg["features.plugins"], false);
    assert_eq!(cfg["mcp_servers.locust_call.command"], "Locust.exe");
    assert_eq!(
        cfg["mcp_servers.locust_call.args"],
        json!(["bridge.mjs", "connection.json"])
    );
    assert_eq!(
        cfg["mcp_servers.locust_call.env"],
        json!({"ELECTRON_RUN_AS_NODE":"1"})
    );
    assert_eq!(cfg["mcp_servers.locust_call.enabled"], true);
    let start = fake.params("thread/realtime/start");
    assert!(
        start["realtimeStartInstructions"]
            .as_str()
            .unwrap()
            .contains("locust_call tools")
    );
    assert!(
        start["realtimeStartInstructions"]
            .as_str()
            .unwrap()
            .contains("wait for them to say yes")
    );
    stop(&voice, &window, &fake);
}

// case: lets Codex use that add-on and nothing else, and says a hand-off in the strip
#[test]
fn allows_own_tools_only_and_reports_handoffs() {
    let (fake, voice) = setup("", |host| host.add_on = true);
    let window = voice.start(options(&fake.0)).unwrap();
    ready(&window);
    fake.ask(71, "locust_call", "mcp_tool_call", "form");
    fake.ask(72, "robinhood", "mcp_tool_call", "form");
    fake.ask(73, "locust_call", "something_else", "form");
    fake.send(
        json!({"method":"item/started","params":{"threadId":"thread_1","item":{
            "type":"mcpToolCall","server":"locust_call","tool":"start_conversation",
            "arguments":{"teammate":"Wren","message":"Fix the login redirect loop"}
        }}}),
    );
    assert_eq!(
        event(&window),
        CallEvent::Handed {
            to: "Wren".into(),
            task: "Fix the login redirect loop".into()
        }
    );
    until("all tool replies", || !fake.reply(73).is_null());
    assert_eq!(fake.reply(71), json!({"action":"accept","content":{}}));
    assert_eq!(fake.reply(72), json!({"action":"decline"}));
    assert_eq!(fake.reply(73), json!({"action":"decline"}));
    stop(&voice, &window, &fake);
}

// case: closes the add-on with the call
#[test]
fn the_private_server_has_the_lifetime_of_the_call() {
    let (fake, voice) = setup("", |host| host.add_on = true);
    let window = voice.start(options(&fake.0)).unwrap();
    ready(&window);
    assert!(!fake.0.join("addon-closed").exists());
    stop(&voice, &window, &fake);
    assert!(fake.0.join("addon-closed").exists());
}

// case: still talks without it, and then lets Codex use nothing
#[test]
fn without_an_add_on_the_call_still_starts_sealed() {
    let (fake, voice, window) = with_call("", |_| {});
    assert!(
        fake.params("thread/start")["config"]
            .get("mcp_servers.locust_call.enabled")
            .is_none()
    );
    assert!(
        !fake.params("thread/realtime/start")["realtimeStartInstructions"]
            .as_str()
            .unwrap()
            .contains("locust_call")
    );
    fake.ask(81, "locust_call", "mcp_tool_call", "form");
    until("declines unopened add-on", || !fake.reply(81).is_null());
    assert_eq!(fake.reply(81), json!({"action":"decline"}));
    stop(&voice, &window, &fake);
    assert!(!fake.0.join("addon-closed").exists());
}

// case: keeps the person’s connectors on for the call’s thread, and its thinking quick
#[test]
fn connector_mode_keeps_only_remote_servers_and_uses_low_effort() {
    let (fake, voice, window) = with_call("", |options| options.connectors = true);
    let config = fake.params("thread/start")["config"].clone();
    assert!(config.get("features.apps").is_none());
    assert!(config.get("mcp_servers.remote_notes.enabled").is_none());
    assert_eq!(config["mcp_servers.robinhood.enabled"], false);
    assert_eq!(config["model_reasoning_effort"], "low");
    assert!(
        fake.params("thread/realtime/start")["realtimeStartInstructions"]
            .as_str()
            .unwrap()
            .contains("Allow and Deny in the call’s strip")
    );
    stop(&voice, &window, &fake);
}

fn question(window: &CallWindow) -> (String, String, Vec<(String, String)>) {
    let CallEvent::Asks { id, question } = event(window) else {
        panic!("expected a connector question");
    };
    (id, question.what, question.fields)
}

// case: asks the person before a connector changes anything, and does it only on Allow
#[test]
fn connector_waits_for_exactly_one_explicit_allow() {
    let (fake, voice, window) = with_call("", |options| options.connectors = true);
    fake.ask(50, "codex_apps", "mcp_tool_call", "form");
    let (id, what, fields) = question(&window);
    assert_eq!(what, "ChatGPT: send note");
    assert_eq!(
        fields,
        vec![
            ("subject".into(), "Status".into()),
            ("priority".into(), "1".into())
        ]
    );
    assert!(fake.reply(50).is_null());
    voice.answer(id.clone(), true);
    assert_eq!(
        event(&window),
        CallEvent::Asked {
            id: id.clone(),
            allowed: true
        }
    );
    voice.answer(id, false);
    voice.answer("nobody".into(), true);
    stop(&voice, &window, &fake);
    assert_eq!(fake.reply(50), json!({"action":"accept","content":{}}));
    assert_eq!(
        fake.wire().iter().filter(|wire| wire["id"] == 50).count(),
        1
    );
}

// case: is a Deny on Deny, when nobody answers in time, and when the call ends
#[test]
fn refusal_timeout_and_end_all_decline_the_connector() {
    for id in [51, 52, 53] {
        let (fake, mut voice) = setup("", |_| {});
        voice.times.ask = if id == 52 { Duration::from_secs(1) } else { WAIT * 2 };
        let window = voice
            .start(CallOptions {
                connectors: true,
                ..options(&fake.0)
            })
            .unwrap();
        ready(&window);
        fake.ask(id, "robinhood", "mcp_tool_call", "form");
        let (question, _, _) = question(&window);
        match id {
            51 => voice.answer(question.clone(), false),
            53 => voice.stop(),
            _ => {}
        }
        assert_eq!(
            window.events.recv_timeout(Duration::from_secs(10)).expect("connector decision"),
            CallEvent::Asked {
                id: question,
                allowed: false
            }
        );
        until("connector declined", || !fake.reply(id).is_null());
        assert_eq!(fake.reply(id), json!({"action":"decline"}));
        if id == 53 {
            done(&window);
        } else {
            stop(&voice, &window, &fake);
        }
    }
}

// case: declines unasked what is not a connector’s tool call, and every connector when they are off
#[test]
fn connector_gate_declines_other_questions_and_disabled_connectors() {
    let (fake, voice, window) = with_call("", |options| options.connectors = true);
    fake.ask(60, "robinhood", "mcp_tool_call", "url");
    fake.send(json!({"id":61,"method":"item/fileChange/requestApproval","params":{"threadId":"thread_1"}}));
    until("unsupported requests settled", || !fake.reply(61).is_null());
    assert_eq!(fake.reply(60), json!({"action":"decline"}));
    assert_eq!(fake.reply(61), json!({"decision":"decline"}));
    assert!(window.events.try_recv().is_err());
    stop(&voice, &window, &fake);

    let (fake, voice, window) = with_call("", |_| {});
    fake.ask(62, "robinhood", "mcp_tool_call", "form");
    until("disabled connector refused", || !fake.reply(62).is_null());
    assert_eq!(fake.reply(62), json!({"action":"decline"}));
    assert!(window.events.try_recv().is_err());
    stop(&voice, &window, &fake);
}

// case: is the one chosen, and Codex’s own when none is or it cannot be read
#[test]
fn chosen_voice_is_optional() {
    let (fake, voice, window) = with_call("", |options| options.voice = Some("sol".into()));
    assert_eq!(fake.params("thread/realtime/start")["voice"], "sol");
    stop(&voice, &window, &fake);
    let (fake, voice, window) = with_call("", |_| {});
    assert!(fake.params("thread/realtime/start").get("voice").is_none());
    stop(&voice, &window, &fake);
}

// case: is an ordinary call when the teammate cannot be found
#[test]
fn no_resolved_teammate_uses_ordinary_instructions() {
    let (fake, voice, window) = with_call("", |_| {});
    let start = fake.params("thread/realtime/start");
    assert!(
        !start["realtimeStartInstructions"]
            .as_str()
            .unwrap()
            .contains("You are")
    );
    assert!(
        start["initialItems"][0]["text"]
            .as_str()
            .unwrap()
            .contains("the voice of a call the person started")
    );
    stop(&voice, &window, &fake);
}

// case: is a call with that voice alone, told only to greet
#[test]
fn preview_has_no_connectors_or_context() {
    let (fake, voice) = setup("", |host| host.add_on = true);
    let window = voice
        .start(CallOptions {
            connectors: true,
            preview: Some("sol".into()),
            ..options(&fake.0)
        })
        .unwrap();
    ready(&window);
    assert!(!fake.0.join("addon-opened").exists());
    let config = fake.params("thread/start")["config"].clone();
    assert_eq!(config["features.apps"], false);
    assert_eq!(config["mcp_servers.remote_notes.enabled"], false);
    let params = fake.params("thread/realtime/start");
    assert_eq!(params["voice"], "sol");
    assert_eq!(params["version"], "v3");
    assert_eq!(params["includeStartupContext"], false);
    assert!(params.get("realtimeStartInstructions").is_none());
    assert_eq!(
        params["initialItems"],
        json!([{"role":"developer","text":rules::preview_rules("sol")}])
    );
    assert!(
        params["initialItems"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Your voice is called Sol")
    );
    stop(&voice, &window, &fake);
}

// case: never ends a call that is on, and one preview may take the place of another
#[test]
fn preview_cannot_evict_a_call_but_may_replace_a_preview() {
    let (fake, voice, window) = with_call("", |_| {});
    let preview = |name: &str| CallOptions {
        preview: Some(name.into()),
        ..options(&fake.0)
    };
    assert!(
        matches!(voice.start(preview("sol")), Err(message) if message == "A call is on. End it to hear a voice.")
    );
    assert_eq!(fake.pids().len(), 1);
    stop(&voice, &window, &fake);
    let previous = voice.start(preview("sol")).unwrap();
    ready(&previous);
    let next = voice.start(preview("cove")).unwrap();
    ready(&next);
    done(&previous);
    assert_eq!(fake.pids().len(), 3);
    stop(&voice, &next, &fake);
}

// case: closes the add-on once it has opened
#[test]
fn cancellation_reaps_an_add_on_that_finishes_opening_late() {
    let (held, entered, resume) = hold();
    let (fake, voice) = setup("", |host| {
        host.add_on = true;
        host.add_on_hold = Some(held);
    });
    let window = voice.start(options(&fake.0)).unwrap();
    entered.recv_timeout(WAIT).unwrap();
    voice.stop();
    assert!(!fake.0.join("addon-closed").exists());
    resume.send(()).unwrap();
    assert_eq!(
        window.started.recv_timeout(WAIT).unwrap(),
        Err(ENDED_EARLY.into())
    );
    done(&window);
    assert!(fake.0.join("addon-closed").exists());
    fake.assert_gone();
}

// case: speaks as the teammate, in its voice, into its conversation, and lets go of it when the call ends
#[test]
fn the_teammate_voice_has_its_own_prompt_and_followup() {
    let (fake, voice) = setup("", |host| host.add_on = true);
    let mut opts = options(&fake.0);
    opts.voice = Some("cove".into());
    opts.teammate = Some(Teammate {
        target: rules::Target {
            teammate_id: "tm_wren".into(),
            conversation_id: Some("mission_7".into()),
        },
        name: "Wren".into(),
        role: Some("Code & Migrations".into()),
        runtime: "Claude Code".into(),
        voice: Some("sol".into()),
    });
    let window = voice.start(opts).unwrap();
    ready(&window);
    let started = fake.params("thread/realtime/start");
    assert_eq!(started["voice"], "sol");
    let prompt = started["realtimeStartInstructions"].as_str().unwrap();
    assert!(prompt.contains("You are Wren's voice"));
    assert!(prompt.contains("send_message, conversation_id \"mission_7\""));
    let rules = started["initialItems"][0]["text"].as_str().unwrap();
    assert!(rules.contains("You are the voice of Wren"));
    assert!(rules.contains("Never guess"));
    fake.send(json!({"method":"item/started","params":{"threadId":"thread_1","item":{
        "type":"mcpToolCall","server":"locust_call","tool":"send_message","arguments":{"conversation_id":"mission_7","message":"Fix it and add a test."}
    }}}));
    assert_eq!(
        event(&window),
        CallEvent::Handed {
            to: "Wren".into(),
            task: "Fix it and add a test.".into()
        }
    );
    assert!(!fake.0.join("addon-scope-closed").exists());
    stop(&voice, &window, &fake);
    assert!(fake.0.join("addon-scope-closed").exists());
    assert!(fake.0.join("addon-closed").exists());
}

// case: say in the strip what they would do, from the question Codex asks
#[test]
fn connector_question_names_the_action_and_bounds_the_fields() {
    let mut asked = json!({
        "serverName":"codex_apps",
        "mode":"form",
        "message":"Allow the codex_apps MCP server to run tool \"gmail_send_email\"?",
        "_meta":{
            "codex_approval_kind":"mcp_tool_call",
            "tool_params_display":[
                {"display_name":"to","value":"a@example.com"}, // public-guard: allow (placeholder address in a test)
                {"display_name":"subject","value":"Hi\nthere"}
            ]
        }
    });
    let question = connector_question(&asked).unwrap();
    assert_eq!(question.what, "ChatGPT: gmail send email");
    assert_eq!(question.detail, "to: a@example.com · subject: Hi there"); // public-guard: allow (placeholder address in a test)
    assert_eq!(
        question.fields,
        [
            ("to".into(), "a@example.com".into()),
            ("subject".into(), "Hi there".into())
        ] // public-guard: allow (placeholder address in a test)
    );
    let mut many = vec![
        json!({"display_name":"quantity","value":1}),
        json!({"value":"nameless"}),
    ];
    many.extend((0..9).map(|index| {
        json!({
            "display_name":format!("note {index}"),
            "value":"x".repeat(700),
        })
    }));
    asked["_meta"]["tool_params_display"] = json!(many);
    let question = connector_question(&asked).unwrap();
    assert_eq!(question.fields[0], ("quantity".into(), "1".into()));
    assert_eq!(question.fields[1].0, "note 0");
    assert_eq!(question.fields.len(), 8);
    assert_eq!(
        question.fields.iter().map(|(_, value)| value.len()).max(),
        Some(600)
    );
    assert_eq!(question.detail.chars().count(), 400);
    assert!(
        question
            .detail
            .contains(&format!("{} · note 1: ", "x".repeat(160)))
    );

    for (server, tool, expected) in [
        ("codex_apps", "gmail.send_email", "Gmail: send email"),
        (
            "codex_apps",
            "google_calendar.create_event",
            "Google calendar: create event",
        ),
        ("probe", "notes.send", "probe: notes.send"),
    ] {
        asked["serverName"] = json!(server);
        asked["message"] = json!(format!(
            "Allow the {server} MCP server to run tool \"{tool}\"?"
        ));
        assert_eq!(connector_question(&asked).unwrap().what, expected);
    }
    let mut wrong_mode = asked.clone();
    wrong_mode["mode"] = json!("url");
    assert!(connector_question(&wrong_mode).is_none());
    asked["_meta"] = json!({});
    assert!(connector_question(&asked).is_none());
    assert!(connector_question(&json!("nothing")).is_none());
}

// case: gates voice calls and voice previews before discovering or spawning Codex
#[test]
fn gates_voice_calls_and_voice_previews_before_discovering_or_spawning_codex() {
    struct RefusedHost(std::sync::atomic::AtomicUsize);
    impl CallHost for RefusedHost {
        fn policy_refusal(&self, _options: &CallOptions) -> Option<String> {
            Some("Set by your organization (allowedAgents). Nothing was started.".into())
        }
        fn discover(&self) -> Option<Command> {
            self.0.fetch_add(1, Ordering::SeqCst);
            None
        }
    }

    let fixture = Fixture::new();
    let host = Arc::new(RefusedHost(std::sync::atomic::AtomicUsize::new(0)));
    let voice = VoiceCalls::new(host.clone());

    let call = voice
        .start(CallOptions {
            folder: fixture.0.join("acme"),
            offer: OFFER.into(),
            teammate: None,
            voice: None,
            preview: None,
            connectors: false,
            anchor_turn: None,
        })
        .expect("worker starts");
    let call_err = call.started.recv_timeout(WAIT).unwrap().unwrap_err();
    assert!(call_err.contains("allowedAgents"), "{call_err}");

    let preview = voice
        .start(CallOptions {
            folder: fixture.0.join("acme"),
            offer: OFFER.into(),
            teammate: None,
            voice: None,
            preview: Some("cove".into()),
            connectors: false,
            anchor_turn: None,
        })
        .expect("preview worker starts");
    let preview_err = preview.started.recv_timeout(WAIT).unwrap().unwrap_err();
    assert!(preview_err.contains("allowedAgents"), "{preview_err}");

    assert_eq!(host.0.load(Ordering::SeqCst), 0, "discover must not run when refused");

    // NativeHost::policy_refusal enforces allowedAgents and uses approve-each for calls vs ask for previews.
    let store = crate::store::Store::new(fixture.0.join("store"), fixture.0.join("electron")).unwrap();
    let native_host = NativeHost::new(store, PathBuf::from("locust"));
    let call_opts = CallOptions {
        folder: fixture.0.join("acme"),
        offer: OFFER.into(),
        teammate: None,
        voice: None,
        preview: None,
        connectors: false,
        anchor_turn: None,
    };
    let preview_opts = CallOptions {
        preview: Some("cove".into()),
        ..call_opts.clone()
    };
    let plan_policy = crate::org_policy::PolicyState {
        path: "/admin/policy.json".into(),
        present: true,
        policy: json!({"highestMode": "plan"}).as_object().unwrap().clone(),
        error: None,
    };
    crate::org_policy::use_policy_on_this_thread(Some(plan_policy));
    let call_refused = native_host.policy_refusal(&call_opts);
    let preview_allowed = native_host.policy_refusal(&preview_opts);
    crate::org_policy::use_policy_on_this_thread(None);
    assert!(call_refused.as_deref().is_some_and(|m| m.contains("highestMode")), "{call_refused:?}");
    assert_eq!(preview_allowed, None);
}

// case: cancels a voice start still waiting for its policy check
#[test]
fn cancels_a_voice_start_still_waiting_for_its_policy_check() {
    struct BlockingPolicyHost {
        entered: Mutex<Option<Sender<()>>>,
        release: Mutex<Option<Receiver<()>>>,
        discovered: std::sync::atomic::AtomicUsize,
    }
    impl CallHost for BlockingPolicyHost {
        fn policy_refusal(&self, _options: &CallOptions) -> Option<String> {
            if let Some(tx) = self.entered.lock().unwrap().take() {
                let _ = tx.send(());
            }
            if let Some(rx) = self.release.lock().unwrap().take() {
                let _ = rx.recv_timeout(WAIT);
            }
            None
        }
        fn discover(&self) -> Option<Command> {
            self.discovered.fetch_add(1, Ordering::SeqCst);
            None
        }
    }

    let fixture = Fixture::new();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let host = Arc::new(BlockingPolicyHost {
        entered: Mutex::new(Some(entered_tx)),
        release: Mutex::new(Some(release_rx)),
        discovered: std::sync::atomic::AtomicUsize::new(0),
    });
    let voice = VoiceCalls::new(host.clone());

    let window = voice
        .start(CallOptions {
            folder: fixture.0.join("acme"),
            offer: OFFER.into(),
            teammate: None,
            voice: None,
            preview: None,
            connectors: false,
            anchor_turn: None,
        })
        .expect("worker starts");

    entered_rx.recv_timeout(WAIT).expect("entered policy check");
    voice.stop();
    release_tx.send(()).expect("release policy check");

    let err = window.started.recv_timeout(WAIT).unwrap().unwrap_err();
    assert!(err.contains("ended"), "{err}");
    assert_eq!(host.discovered.load(Ordering::SeqCst), 0, "cancelled start must not discover Codex");
}

// A refused call counts as over the moment its refusal is heard, not only once its worker thread has exited: the
// whole-package race where a preview asked straight after the refusal read "A call is on" (Loose ends 1, 25 Nov).
#[test]
fn a_refused_call_is_already_over_when_its_refusal_arrives() {
    struct RefusedHost;
    impl CallHost for RefusedHost {
        fn policy_refusal(&self, _options: &CallOptions) -> Option<String> {
            Some("Set by your organization (allowedAgents). Nothing was started.".into())
        }
        fn discover(&self) -> Option<Command> {
            None
        }
    }
    let fixture = Fixture::new();
    let voice = VoiceCalls::new(Arc::new(RefusedHost));
    for _ in 0..50 {
        let call = voice
            .start(CallOptions {
                folder: fixture.0.join("acme"),
                offer: OFFER.into(),
                teammate: None,
                voice: None,
                preview: None,
                connectors: false,
                anchor_turn: None,
            })
            .expect("worker starts");
        assert!(call.started.recv_timeout(WAIT).unwrap().is_err());
        // Read the flag, then let the lock go before asserting: a failed assert must not poison it mid-panic.
        let over = crate::invariants::lock(&voice.current)
            .as_ref()
            .map(|active| active.stopping.load(Ordering::Acquire));
        assert_eq!(over, Some(true), "a refused call is over when its refusal is heard");
    }
}

// apps/desktop/src/main/a-voice-call-is-placed-by-codex.test.ts:157–182
// case: refuses fallback %s in its own shape
#[test]
fn refuses_each_voice_fallback_in_its_own_shape() {
    let (fake, voice, window) = with_call("", |_| {});
    let legacy = json!({"decision":{"denied":{"rejection":
        "Locust answers only Codex's current approval requests, so it did not allow this one."}}});
    let cases = [
        ("execCommandApproval", json!({"conversationId":"thread_1","callId":"call_1","command":["ls"],"cwd":"/work","parsedCmd":[]}), Some(legacy.clone())),
        ("applyPatchApproval", json!({"conversationId":"thread_1","callId":"call_1","fileChanges":{"new.txt":{"type":"add","content":"hello"}}}), Some(legacy)),
        ("item/tool/requestUserInput", json!({"threadId":"thread_1","turnId":"turn_1","itemId":"item_1","isBlocking":true,
            "questions":[{"id":"q","header":"Continue","question":"Continue?","options":null}]}), Some(json!({"answers":{}}))),
        ("item/permissions/requestApproval", json!({"threadId":"thread_1","turnId":"turn_1","itemId":"item_1","startedAtMs":1,
            "cwd":"/work","permissions":{"network":{"enabled":true}}}), Some(json!({"permissions":{},"scope":"turn"}))),
        ("item/tool/call", json!({"threadId":"thread_1","turnId":"turn_1","callId":"call_1","tool":"lookup","arguments":{}}), Some(json!({"success":false,"contentItems":[]}))),
        ("account/chatgptAuthTokens/refresh", json!({"reason":"unauthorized"}), None),
        ("attestation/generate", json!({}), None),
        ("unknown/request", json!({}), None),
    ];
    for (at, (method, params, result)) in cases.into_iter().enumerate() {
        let id = 200 + at;
        let reply = || fake.wire().into_iter().find(|v| v["id"] == id && v.get("method").is_none());
        fake.send(json!({"id":id,"method":method,"params":params}));
        until("the fake call's request refusal", || reply().is_some());
        let answer = reply().unwrap();
        assert_eq!(answer["jsonrpc"], "2.0");
        assert_eq!(answer.get("result"), result.as_ref(), "{method}: refusal result shape");
        match result {
            Some(_) => assert!(answer.get("error").is_none(), "{method} received both result and error"),
            None => assert_eq!(answer["error"]["code"], -32601, "{method}: unsupported request error"),
        }
    }
    stop(&voice, &window, &fake);
}
