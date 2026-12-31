//! LOCUST'S DOOR: the local server other apps on this computer use to hand work to the team (locust-mcp-host.ts,
//! app-folder.ts and resources/locust-mcp-bridge.mjs).
//!
//! Off until the person turns it on. On, it listens on 127.0.0.1 at a port the system picks and writes a connection
//! file (the port and a new 64-hex bearer token, owner-only) into the native data folder. Another app runs
//! `locust-native --door-bridge <connection file>`, a stdio MCP server that reads the file on every call and posts
//! `{name, arguments}` to `/tools/call`. The headers are checked before any body is read; a request from a browser
//! (any `Origin`), another method or another path is refused. A crashed process's token is never reused: the file is
//! removed at load and rewritten when the switch comes on.
//!
//! The native app keeps its own connection file in its own data folder, so it and Electron can both run.

use crate::door_tools::{Begun, Locust, Route, StartRequest, ToolResult, Tools, Turn};
use crate::engine::Teammate;
use crate::store::Store;
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The connection file and the settings file, beside each other in the native data folder (MCP_CONNECTION_FILE and
/// MCP_SETTINGS_FILE).
pub const CONNECTION_FILE: &str = "locust-mcp-connection.json";
/// LIVE2 #15: another Locust has this data folder's door open; this one leaves it to that one.
pub const ANOTHER_DOOR: &str = "Another Locust already has the door open on this data folder. This one stays off; no conversation was started.";
pub const SETTINGS_FILE: &str = "locust-mcp.json";
/// The name this door registers under in another app. Electron's is `locust`; both can be added while both run.
pub const SERVER_NAME: &str = "locust-native";

const BODY_LIMIT: usize = 256 * 1024;

/// What runs one tool call: its name and arguments in, the MCP result out.
pub type Caller = Arc<dyn Fn(&str, &Value) -> Value + Send + Sync>;
const HEADER_LIMIT: usize = 16 * 1024;

/// The person's switches, saved as Electron saves them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    pub enabled: bool,
    /// "Use each teammate's own mode": a turn runs in the teammate's mode, or the mode and folder the app names.
    pub own_mode: bool,
    /// "Let apps see your conversations".
    pub conversations: bool,
    /// "Let editors answer cards for their own turns" (0.790): an editor's session may answer its own turn's cards.
    pub editor_answers: bool,
    /// An editor has opened a session here: Settings shows that switch from now on.
    pub editor_seen: bool,
}

impl Settings {
    /// Only a literal true widens anything; a missing or odd value is off.
    fn parse(value: &Value) -> Self {
        Self {
            enabled: value["enabled"] == true,
            own_mode: value["ownMode"] == true,
            conversations: value["conversations"] == true,
            editor_answers: value["editorAnswers"] == true,
            editor_seen: value["editorSeen"] == true,
        }
    }
    fn to_json(&self) -> Value {
        let mut out = json!({"enabled": self.enabled, "ownMode": self.own_mode});
        if self.editor_answers {
            out["editorAnswers"] = json!(true);
        }
        if self.editor_seen {
            out["editorSeen"] = json!(true);
        }
        if self.conversations {
            out["conversations"] = json!(true);
        }
        out
    }
}

/// What the window shows about the door: the switches, the lines that add it to another app while it is on, and a
/// message when a change did not take.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub settings: Settings,
    pub claude_command: Option<String>,
    pub codex_config: Option<String>,
    /// `openclaw mcp add`: OpenClaw's chat apps (WhatsApp, Telegram, iMessage, Slack) can then ask the team here.
    pub openclaw_command: Option<String>,
    pub message: Option<String>,
}

/// mcpSetup: the lines that add this door to Claude Code, Codex and OpenClaw. They carry the connection file's path,
/// never the token or a port, so they stay right across restarts. Single quotes, where a POSIX shell expands nothing.
/// OpenClaw's `mcp add` takes --command and a repeatable --arg, and connects before it saves.
pub fn setup(exe: &str, connection: &str) -> (String, String, String) {
    let quote = |v: &str| format!("'{}'", v.replace('\'', r"'\''"));
    (
        format!("claude mcp add --transport stdio --scope user {SERVER_NAME} -- {} --door-bridge {}", quote(exe), quote(connection)),
        format!(
            "[mcp_servers.{}]\ncommand = {}\nargs = [\"--door-bridge\", {}]",
            SERVER_NAME.replace('-', "_"),
            json!(exe),
            json!(connection)
        ),
        format!("openclaw mcp add {SERVER_NAME} --command {} --arg '--door-bridge' --arg {}", quote(exe), quote(connection)),
    )
}

/// Bearer tokens compared in constant time.
pub(crate) fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub(crate) fn random_hex(bytes: usize) -> std::io::Result<String> {
    let mut b = vec![0u8; bytes];
    crate::secure_random::fill(&mut b)?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Writes `text` to `path` through an owner-only temporary file made fresh, then moved into place: no bearer bytes
/// exist anywhere a second account could read them. If `protect` is given, it runs on the empty file before any
/// bearer bytes are written, failing closed if it errors.
fn write_private_with(
    path: &Path,
    text: &str,
    protect: Option<&(dyn Fn(&Path) -> Result<(), String> + Send + Sync)>,
) -> std::io::Result<()> {
    let temp = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&temp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp)?;
    if let Some(check) = protect
        && let Err(msg) = check(&temp)
    {
        drop(file);
        let _ = std::fs::remove_file(&temp);
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, msg));
    }
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&temp, path)
}

/// One HTTP request, as far as the door needs it.
pub(crate) struct Request {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) headers: Vec<(String, String)>,
    /// Bytes of the body already read with the headers.
    pub(crate) rest: Vec<u8>,
}

impl Request {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// What a request comes in on: a TCP connection, or a Unix socket's (the buddy's private line).
pub(crate) trait Wire: Read + Write {
    fn wait_at_most(&self, time: Duration);
    fn end_writing(&self);
}

impl Wire for TcpStream {
    fn wait_at_most(&self, time: Duration) {
        let _ = self.set_read_timeout(Some(time));
    }
    fn end_writing(&self) {
        let _ = self.shutdown(std::net::Shutdown::Write);
    }
}

#[cfg(unix)]
impl Wire for std::os::unix::net::UnixStream {
    fn wait_at_most(&self, time: Duration) {
        let _ = self.set_read_timeout(Some(time));
    }
    fn end_writing(&self) {
        let _ = self.shutdown(std::net::Shutdown::Write);
    }
}

pub(crate) fn read_head(stream: &mut impl Read) -> Option<Request> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let end = loop {
        if let Some(at) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if buffer.len() > HEADER_LIMIT {
            return None;
        }
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..n]);
    };
    let head = std::str::from_utf8(&buffer[..end]).ok()?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_owned();
    let path = first.next()?.to_owned();
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    Some(Request { method, path, headers, rest: buffer[end + 4..].to_vec() })
}

pub(crate) fn respond(stream: &mut impl Write, status: &str, body: Option<&Value>) {
    let text = body.map(|b| b.to_string()).unwrap_or_default();
    let kind = if body.is_some() { "content-type: application/json\r\n" } else { "" };
    let _ = write!(stream, "HTTP/1.1 {status}\r\n{kind}content-length: {}\r\nconnection: close\r\n\r\n{text}", text.len());
    let _ = stream.flush();
}

/// A refusal that leaves the rest of the request unread would make the close a reset, and a reset can throw away the
/// refusal the client was about to read ("the connection ended" instead of "refused"). Like Node's server under
/// Electron, read out what is still arriving, a bounded amount for a bounded time, then close.
pub(crate) fn refuse(stream: &mut impl Wire, status: &str) {
    respond(stream, status, None);
    stream.end_writing();
    stream.wait_at_most(Duration::from_millis(500));
    let mut sink = [0u8; 16 * 1024];
    let mut left: usize = 1 << 20;
    while left > 0 {
        match stream.read(&mut sink) {
            Ok(0) | Err(_) => break,
            Ok(n) => left = left.saturating_sub(n),
        }
    }
}

/// The bearer token a request supplies: only a 64-hex token counts, anything else is "" (which matches no token).
pub(crate) fn bearer(request: &Request) -> &str {
    request
        .header("authorization")
        .and_then(|a| a.strip_prefix("Bearer "))
        .filter(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        .unwrap_or("")
}

/// The body's length from `Content-Length`, when it is there, within `limit` and not chunked.
pub(crate) fn body_length(request: &Request, limit: usize) -> Option<usize> {
    let length = request.header("content-length").and_then(|l| l.parse::<usize>().ok());
    length.filter(|l| *l <= limit && request.header("transfer-encoding").is_none())
}

/// Reads the rest of a body of `length` bytes (`rest` is what came with the headers). None when the stream ends or
/// errors first, or `started` is over 30 s old.
pub(crate) fn read_body(stream: &mut impl Read, rest: Vec<u8>, length: usize, started: Instant) -> Option<Vec<u8>> {
    let mut body = rest;
    let mut chunk = [0u8; 8192];
    while body.len() < length {
        if started.elapsed() > Duration::from_secs(30) {
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    body.truncate(length);
    Some(body)
}

/// mcpRequestHandler: authenticate the headers before reading any body, refuse a browser or another path, then run the
/// tool. Revoking the token also refuses a request whose body was still arriving.
fn handle(mut stream: TcpStream, token: &Mutex<Option<String>>, call: &(dyn Fn(&str, &Value) -> Value + Send + Sync)) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let started = Instant::now();
    let Some(request) = read_head(&mut stream) else {
        respond(&mut stream, "400 Bad Request", None);
        return;
    };
    let expected = token.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let supplied = bearer(&request);
    let Some(expected) = expected.filter(|e| same(supplied, e)) else {
        refuse(&mut stream, "401 Unauthorized");
        return;
    };
    if request.header("origin").is_some() || request.method != "POST" || request.path != "/tools/call" {
        refuse(&mut stream, "403 Forbidden");
        return;
    }
    let Some(length) = body_length(&request, BODY_LIMIT) else {
        respond(&mut stream, "400 Bad Request", None);
        return;
    };
    let Some(body) = read_body(&mut stream, request.rest, length, started) else {
        respond(&mut stream, "400 Bad Request", None);
        return;
    };
    if token.lock().unwrap_or_else(|e| e.into_inner()).as_deref() != Some(expected.as_str()) {
        respond(&mut stream, "401 Unauthorized", None);
        return;
    }
    let input: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            respond(&mut stream, "400 Bad Request", None);
            return;
        }
    };
    let Some(name) = input["name"].as_str() else {
        respond(&mut stream, "400 Bad Request", None);
        return;
    };
    let arguments = input.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(name, &arguments)));
    match answer {
        Ok(result) => respond(&mut stream, "200 OK", Some(&result)),
        Err(_) => respond(
            &mut stream,
            "500 Internal Server Error",
            Some(&crate::door_tools::ToolResult::refused("Locust could not complete that request. Nothing was retried.").to_json()),
        ),
    }
}

struct Listening {
    stop: Arc<AtomicBool>,
    /// Linux can shut down the listening socket even while its accept worker is parked.
    #[cfg(target_os = "linux")]
    socket: TcpListener,
    /// The listener's port, used to wake its waiting `accept` when socket shutdown is unavailable.
    port: u16,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// The door: its switches, its listener and its tools.
pub struct Door {
    dir: PathBuf,
    exe: String,
    settings: Arc<Mutex<Settings>>,
    token: Arc<Mutex<Option<String>>>,
    listening: Mutex<Option<Listening>>,
    call: Caller,
    /// The organization's word on access from other apps (`policyFeatureRefusal(organizationPolicy, 'otherApps')`):
    /// while it refuses, the door stays shut and says why.
    refusal: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    /// Optional account-only file permission check run on the empty connection file before bearer bytes are written.
    protect_file: Option<Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>>,
    /// Once disposed, the door never reopens.
    disposed: AtomicBool,
    // Pause one listener at startup to exercise a shutdown while its worker is descheduled.
    #[cfg(all(test, target_os = "linux"))]
    before_accept: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The editors' sessions on this door, closed with it.
    editors: Option<Arc<crate::cli_sessions::CliSessions>>,
    /// Sends what apps left waiting: a run's end does it, and that end may have come as the last engine went away.
    send_waiting: Option<Arc<dyn Fn() + Send + Sync>>,
    /// One change of the switches at a time, and whether the saved ones were read.
    changing: Arc<Mutex<bool>>,
}

pub(crate) struct VoiceDoor {
    door: Door,
    scope: Arc<crate::door_tools::VoiceScope>,
    config: crate::voice_call_rules::AddOn,
}

impl crate::runtime::codex_voice::CallAddOn for VoiceDoor {
    fn configuration(&self) -> &crate::voice_call_rules::AddOn { &self.config }

    fn take_handoffs(&self) -> Vec<crate::voice_transcript::Handoff> {
        self.scope.take_handoffs()
    }

    fn close_scope(&self) {
        self.scope.close();
    }
}

impl Drop for VoiceDoor {
    fn drop(&mut self) {
        self.scope.close();
        self.door.stop();
        let _ = std::fs::remove_dir(&self.door.dir);
    }
}

pub(crate) fn open_voice_door(store: Store, exe: &Path, folder: PathBuf, here: Option<&str>) -> Option<VoiceDoor> {
    let scope = Arc::new(crate::door_tools::VoiceScope::new(folder, here));
    let dir = store.check(&store.root().join("voice-call-mcp").join(format!("call-{}", crate::invariants::unique_nanos()))).ok()?;
    let settings = Arc::new(Mutex::new(Settings { own_mode: true, ..Settings::default() }));
    let tools = Tools::new(Engine { store, settings: settings.clone(), voice: true }).with_voice(scope.clone());
    let exe = exe.to_str()?;
    let door = Door::with(dir, exe, settings, Arc::new(move |name, args| call_live_tools(&tools, name, args).to_json()))
        .with_refusal(Arc::new(|| None));
    door.start().ok()?;
    let config = crate::voice_call_rules::AddOn {
        command: exe.into(),
        args: vec!["--voice-call-bridge".into(), door.connection_path().to_str()?.into()],
        env: Default::default(),
    };
    Some(VoiceDoor { door, scope, config })
}

/// The switches saved beside the connection file, through a temporary file moved into place.
fn save_settings(dir: &Path, settings: &Settings) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(SETTINGS_FILE);
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, settings.to_json().to_string()).map_err(|e| e.to_string())?;
    std::fs::rename(&temp, &path).map_err(|e| e.to_string())
}

/// noteEditor: an editor opened a session, kept so Settings shows its switch from now on. Not saved means not kept.
/// It is one of the door's changes, so it waits for the others: a switch being saved must not put back an older record.
fn note_editor(dir: &Path, settings: &Mutex<Settings>, changing: &Mutex<bool>) {
    let _one = changing.lock().unwrap_or_else(|e| e.into_inner());
    let mut held = settings.lock().unwrap_or_else(|e| e.into_inner());
    if held.editor_seen {
        return;
    }
    held.editor_seen = true;
    if save_settings(dir, &held).is_err() {
        held.editor_seen = false;
    }
}

impl Door {
    /// The live door over this machine's native engine.
    pub fn local(exe: &str) -> Result<Self, String> {
        Ok(Self::for_store(Store::local().map_err(|e| e.to_string())?, exe))
    }

    /// The live door over the native engine whose data is in `store` (the engine process's own, E4).
    pub fn for_store(store: Store, exe: &str) -> Self {
        let settings = Arc::new(Mutex::new(Settings::default()));
        let tools = Arc::new(Tools::new(Engine { store: store.clone(), settings: settings.clone(), voice: false }));
        // What apps queued behind a working turn goes as runs end in this engine (app_queue.rs).
        let draining = Arc::downgrade(&tools);
        crate::app_queue::set_drain(Arc::new(move |ended: &str| {
            if let Some(tools) = draining.upgrade() {
                tools.drain(ended);
            }
        }));
        let waiting = Arc::downgrade(&tools);
        let dir = store.root().to_path_buf();
        let changing = Arc::<Mutex<bool>>::default();
        let host = Editors { engine: Engine { store, settings: settings.clone(), voice: false }, dir: dir.clone(), changing: changing.clone() };
        let editors = Arc::new(crate::cli_sessions::CliSessions::live(Arc::new(host)));
        let sessions = editors.clone();
        // The editors' `cli/*` names are answered in front of the tools (index.ts), never listed in the bridge.
        let call: Caller = Arc::new(move |name: &str, args: &Value| {
            if name.starts_with("cli/") { sessions.call(name, args).to_json() } else { call_live_tools(&tools, name, args).to_json() }
        });
        let mut door = Self::with(dir, exe, settings, call);
        door.changing = changing;
        door.editors = Some(editors);
        door.send_waiting = Some(Arc::new(move || {
            let Some(tools) = waiting.upgrade() else { return };
            let _ = std::thread::Builder::new().name("locust-app-queue".into()).spawn(move || tools.drain(""));
        }));
        door
    }

    /// The native engine's tools, answered in this process, under the person's saved door switches (their own mode,
    /// their conversations): for Quick Ask and `--ask` when no door is open to ask.
    /// `ask_only` holds every turn to Ask whatever the saved switch says: for a caller that cannot show a card.
    pub fn native_tools(ask_only: bool) -> Result<Caller, String> {
        let store = Store::local().map_err(|e| e.to_string())?;
        let mut saved = std::fs::read_to_string(store.root().join(SETTINGS_FILE))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|v| Settings::parse(&v))
            .unwrap_or_default();
        if ask_only {
            saved.own_mode = false;
        }
        let settings = Arc::new(Mutex::new(saved));
        let tools = Arc::new(Tools::new(Engine { store, settings, voice: false }));
        Ok(Arc::new(move |name: &str, args: &Value| call_live_tools(&tools, name, args).to_json()))
    }

    /// Where the native window's door writes its connection while it is open.
    pub fn native_connection() -> Option<PathBuf> {
        Store::local().ok().map(|store| store.root().join(CONNECTION_FILE))
    }

    /// A door over any tool caller (the tests use their own).
    pub fn with(
        dir: PathBuf,
        exe: &str,
        settings: Arc<Mutex<Settings>>,
        call: Caller,
    ) -> Self {
        Self {
            dir,
            exe: exe.to_owned(),
            settings,
            token: Arc::new(Mutex::new(None)),
            listening: Mutex::new(None),
            #[cfg(all(test, target_os = "linux"))]
            before_accept: None,
            call,
            refusal: Arc::new(|| crate::org_policy::feature_refusal(Some(&crate::org_policy::current()), "otherApps")),
            protect_file: None,
            disposed: AtomicBool::new(false),
            editors: None,
            send_waiting: None,
            changing: Arc::default(),
        }
    }

    /// The same door, with the organization's refusal given (the tests use their own).
    pub fn with_refusal(mut self, refusal: Arc<dyn Fn() -> Option<String> + Send + Sync>) -> Self {
        self.refusal = refusal;
        self
    }

    /// The same door, with a custom file-protection hook run on the empty connection file before bearer bytes are written.
    pub fn with_protect_file(mut self, protect: Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>) -> Self {
        self.protect_file = Some(protect);
        self
    }

    pub fn connection_path(&self) -> PathBuf {
        self.dir.join(CONNECTION_FILE)
    }

    fn settings(&self) -> Settings {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn state(&self, message: Option<String>) -> State {
        let settings = self.settings();
        let on = self.listening.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        let (claude, codex, openclaw) = setup(&self.exe, &self.connection_path().to_string_lossy());
        State {
            settings: Settings { enabled: on, ..settings },
            claude_command: on.then_some(claude),
            codex_config: on.then_some(codex),
            openclaw_command: on.then_some(openclaw),
            // No message of its own: the organization's refusal, while there is one (locust-mcp-host.ts `state`).
            message: message.or_else(|| (self.refusal)()),
        }
    }

    fn save(&self) -> Result<(), String> {
        save_settings(&self.dir, &self.settings())
    }

    fn stop(&self) {
        // Asked before this door lets go of its token: the file is this door's when it carries this door's token.
        let theirs = self.another_door_owns_the_file();
        *self.token.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if let Some(mut listening) = self.listening.lock().unwrap_or_else(|e| e.into_inner()).take() {
            listening.stop.store(true, Ordering::SeqCst);
            // Electron waits for listener.close (locust-mcp-host.ts:129–137).
            // Shut down the *socket*, not just the worker: join_woken may leave the
            // worker behind on a busy machine. Otherwise a client's handshake can
            // succeed after the switch is off, only to be reset when the fd closes.
            #[cfg(target_os = "linux")]
            let closed = {
                use std::os::fd::AsRawFd;
                // SAFETY: Listening owns this duplicate for the duration of shutdown.
                // On Linux SHUT_RDWR disables handshakes on the listener and wakes accept.
                (unsafe { libc::shutdown(listening.socket.as_raw_fd(), libc::SHUT_RDWR) }) == 0
            };
            #[cfg(not(target_os = "linux"))]
            let closed = false;
            if !closed {
                crate::quiet_listener::wake_tcp(listening.port);
            }
            if let Some(thread) = listening.thread.take() {
                crate::quiet_listener::join_woken(thread);
            }
        }
        if !theirs {
            let _ = std::fs::remove_file(self.connection_path());
        }
    }

    /// LIVE2 #15: the connection file names another door that still answers (another Locust on this data folder, with
    /// another token). Electron keeps one instance per data folder and quitting never removes another process's door
    /// file; here that file is never removed or replaced by this door.
    fn another_door_owns_the_file(&self) -> bool {
        let Some((url, token)) = read_connection(&self.connection_path()) else { return false };
        if self.token.lock().unwrap_or_else(|e| e.into_inner()).as_deref().is_some_and(|mine| same(mine, &token)) {
            return false;
        }
        let Some(port) = url::Url::parse(&url).ok().and_then(|u| u.port()) else { return false };
        if TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(500)).is_err() {
            return false;
        }
        // Another program may have that port by now. A door refuses a wrong key with 401; the file's own is never sent.
        let agent = ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(2)).build();
        match agent.post(&url).set("authorization", &format!("Bearer {}", "0".repeat(64))).send_string("{}") {
            Ok(_) => false,
            Err(ureq::Error::Status(code, _)) => code == 401,
            // No answer: perhaps a busy Locust, whose file is never taken.
            Err(ureq::Error::Transport(_)) => true,
        }
    }

    fn start(&self) -> Result<(), String> {
        if let Some(refused) = (self.refusal)() {
            return Err(refused);
        }
        if self.disposed.load(Ordering::SeqCst) {
            return Err("The local server is closed.".into());
        }
        if self.listening.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            return Ok(());
        }
        if self.another_door_owns_the_file() {
            return Err(ANOTHER_DOOR.into());
        }
        let failed = || "The local server could not be enabled. It is still off; no conversation was started.".to_string();
        let next = random_hex(32).map_err(|_| failed())?;
        std::fs::create_dir_all(&self.dir).map_err(|_| failed())?;
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| failed())?;
        let port = listener.local_addr().map_err(|_| failed())?.port();
        #[cfg(target_os = "linux")]
        let socket = listener.try_clone().map_err(|_| failed())?;
        let connection = json!({"url": format!("http://127.0.0.1:{port}/tools/call"), "token": next});
        if write_private_with(&self.connection_path(), &connection.to_string(), self.protect_file.as_deref()).is_err() {
            let _ = std::fs::remove_file(self.connection_path());
            return Err(failed());
        }
        *self.token.lock().unwrap_or_else(|e| e.into_inner()) = Some(next);
        let stop = Arc::new(AtomicBool::new(false));
        let (stopping, token, call) = (stop.clone(), self.token.clone(), self.call.clone());
        #[cfg(all(test, target_os = "linux"))]
        let before_accept = self.before_accept.clone();
        let thread = std::thread::Builder::new()
            .name("locust-door".into())
            .spawn(move || {
                #[cfg(all(test, target_os = "linux"))]
                if let Some(before_accept) = before_accept {
                    before_accept();
                }
                // Waits in `accept` until a connection comes; `stop` wakes it with one of its own (speed-3 row 5: a
                // 25 ms poll woke the Mac about 40 times a second with nobody connecting).
                crate::quiet_listener::accept_until_stopped(
                    &listener,
                    || stopping.load(Ordering::SeqCst),
                    crate::quiet_listener::OnError::Pause(Duration::from_millis(100)),
                    |(stream, _)| {
                        let _ = stream.set_nonblocking(false);
                        let (token, call) = (token.clone(), call.clone());
                        let _ = std::thread::Builder::new()
                            .name("locust-door-call".into())
                            .spawn(move || handle(stream, &token, call.as_ref()));
                    },
                );
            })
            .map_err(|_| failed())?;
        *self.listening.lock().unwrap_or_else(|e| e.into_inner()) = Some(Listening {
            stop,
            #[cfg(target_os = "linux")]
            socket,
            port,
            thread: Some(thread),
        });
        Ok(())
    }

    /// At start: the old connection file goes (a crashed process's token is never reused), the saved switches are read,
    /// and the door opens if it was on.
    pub fn load(&self) -> State {
        self.load_held(&mut self.changing.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// The saved switches, read if this door has not read them yet.
    pub(crate) fn load_once(&self) {
        let mut loaded = self.changing.lock().unwrap_or_else(|e| e.into_inner());
        if !*loaded { self.load_held(&mut loaded); }
    }

    fn load_held(&self, loaded: &mut bool) -> State {
        *loaded = true;
        // An open door's file is its live one, not a crashed process's: a window joining the engine that serves it
        // (`--serve-door`) loads it again, and that must not cut every app off (LIVE2 #15).
        let open = self.listening.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        if !open && !self.another_door_owns_the_file() {
            let _ = std::fs::remove_file(self.connection_path());
        }
        // Turned off by the organization: nothing is read or opened; the screen says why.
        if (self.refusal)().is_some() {
            return self.state(None);
        }
        let saved = std::fs::read_to_string(self.dir.join(SETTINGS_FILE))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|v| Settings::parse(&v))
            .unwrap_or_default();
        let enabled = saved.enabled;
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = saved;
        if let Some(send) = &self.send_waiting { send(); }
        if enabled && let Err(why) = self.start() {
            return self.state(Some(why));
        }
        self.state(None)
    }

    pub fn set_enabled(&self, enabled: bool) -> State {
        let _one = self.changing.lock().unwrap_or_else(|e| e.into_inner());
        if self.disposed.load(Ordering::SeqCst) {
            return self.state(None);
        }
        // Refused by the organization: nothing is opened or saved, and the switch the person saved stays as it was.
        if enabled && (self.refusal)().is_some() {
            return self.state(None);
        }
        let result = if enabled {
            self.start()
        } else {
            self.stop();
            Ok(())
        };
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).enabled = enabled && result.is_ok();
        match result.and_then(|_| self.save()) {
            Ok(()) => self.state(None),
            Err(why) if why == ANOTHER_DOOR => self.state(Some(why)),
            Err(_) => {
                self.stop();
                self.state(Some("The local server setting could not be saved. The server is off; no conversation was started.".into()))
            }
        }
    }

    /// A switch that is not saved is not changed: a restart must not bring back what the screen no longer shows.
    fn set_flag(&self, change: impl Fn(&mut Settings, bool), next: bool, failed: &str) -> State {
        let _one = self.changing.lock().unwrap_or_else(|e| e.into_inner());
        let before = self.settings();
        change(&mut self.settings.lock().unwrap_or_else(|e| e.into_inner()), next);
        match self.save() {
            Ok(()) => self.state(None),
            Err(_) => {
                *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = before;
                self.state(Some(failed.into()))
            }
        }
    }

    pub fn set_own_mode(&self, next: bool) -> State {
        self.set_flag(|s, v| s.own_mode = v, next, "The mode setting could not be saved. It is unchanged.")
    }

    pub fn set_conversations(&self, next: bool) -> State {
        self.set_flag(|s, v| s.conversations = v, next, "The setting could not be saved. It is unchanged.")
    }

    /// "Let editors answer cards for their own turns".
    pub fn set_editor_answers(&self, next: bool) -> State {
        self.set_flag(|s, v| s.editor_answers = v, next, "The setting could not be saved. It is unchanged.")
    }

    /// An editor opened a session here (`noteEditor`).
    pub fn note_editor(&self) -> State {
        note_editor(&self.dir, &self.settings, &self.changing);
        self.state(None)
    }

    /// Locust is closing: the editors' sessions close, stopping only their own work, then the listener.
    pub fn dispose(&self) {
        self.disposed.store(true, Ordering::SeqCst);
        if let Some(editors) = &self.editors {
            editors.dispose();
        }
        self.stop();
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        if let Some(editors) = &self.editors {
            editors.dispose();
        }
        self.stop();
    }
}

// ---- the folder an app names ---------------------------------------------------------------------------------------

/// git's common directory for a folder, absolute: the repository a worktree belongs to.
fn common_dir(folder: &Path) -> Option<PathBuf> {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .current_dir(crate::child_paths::ordinary(folder).ok()?)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let dir = text.trim();
    (out.status.success() && !dir.is_empty()).then(|| PathBuf::from(dir).canonicalize().unwrap_or_else(|_| PathBuf::from(dir)))
}

/// app-folder.ts checkAppFolder: a folder Locust knows, one inside it, or a worktree of the same repository as one of
/// them. Nothing else: a folder the person never pointed Locust at is not the app's to open.
pub fn check_app_folder(requested: &str, known: &[PathBuf], common: &dyn Fn(&Path) -> Option<PathBuf>) -> Result<PathBuf, String> {
    let asked = Path::new(requested);
    if !asked.is_absolute() {
        return Err("folder is a full path, from the top of the disk.".into());
    }
    let path = asked.canonicalize().map_err(|_| format!("There is no folder at {requested}."))?;
    if !path.is_dir() {
        return Err(format!("{requested} is a file, not a folder."));
    }
    let known: Vec<PathBuf> = known.iter().filter_map(|k| k.canonicalize().ok()).collect();
    if known.iter().any(|base| path.starts_with(base)) {
        return Ok(path);
    }
    if let Some(own) = common(&path)
        && known.iter().any(|base| common(base).is_some_and(|theirs| theirs == own))
    {
        return Ok(path);
    }
    Err(format!(
        "{} is not a folder Locust knows: only the folder it has open, one it worked in, a teammate's own, a folder inside one, or a worktree of one of their repositories.",
        path.display()
    ))
}

/// The folders Locust knows (the ones it worked in, the teammates' own, the open one), and the rule over them.
pub fn check_folder(store: &Store, path: &str) -> Result<PathBuf, String> {
    let mut known: Vec<PathBuf> = crate::folders::list(store).unwrap_or_default().into_iter().map(|f| PathBuf::from(f.path)).collect();
    known.extend(crate::native::roster_in(store).unwrap_or_default().into_iter().filter_map(|t| t.folder.map(PathBuf::from)));
    known.extend(crate::native::open_folder());
    check_app_folder(path, &known, &common_dir)
}

/// This computer's policy-filtered model list, with levels for the Native window's picker.
pub fn list_models_here(teammate: Option<&str>) -> Result<String, String> {
    let store = Store::local().map_err(|e| e.to_string())?;
    list_models_for_picker(Engine { store, settings: Arc::new(Mutex::new(Settings::default())), voice: false }, teammate)
}

pub(crate) fn list_models_for_picker<L: crate::door_tools::Locust>(locust: L, teammate: Option<&str>) -> Result<String, String> {
    let said = Tools::new(locust).list_picker_models(teammate);
    if said.is_error { Err(said.text) } else { Ok(said.text) }
}

/// Read the same saved runs as the window. Project only Electron's PublicBackgroundRun fields.
fn listed_background(store: &Store) -> ToolResult {
    let rows: Vec<_> = crate::native::background_runs_for(store).list().iter().map(crate::claude_background::BackgroundRun::public_json).collect();
    ToolResult::ok(Value::Array(rows).to_string())
}

fn call_live_tools(tools: &Tools<Engine>, name: &str, args: &Value) -> ToolResult {
    // Run the existing voice lifetime/allowlist gate first. Only replace the allowed empty background result.
    let answer = tools.call(name, args);
    if name == "list_background_runs" && !answer.is_error {
        listed_background(&tools.locust.store)
    } else {
        answer
    }
}

/// The door's tools for an app that reaches this computer through Locust's relay (index.ts's `mcpTools`, which
/// remote-mcp.ts calls): what an app on this computer gets, with the same rules. The person's saved switches are read
/// as each call comes, so a turn is Ask unless each teammate's own mode is on.
pub fn tools_from_anywhere(store: Store) -> impl Fn(&str, &Value) -> crate::door_tools::ToolResult + Send + Sync + 'static {
    let tools = AnywhereTools::new(store);
    move |name: &str, arguments: &Value| tools.call_owned(name, arguments, &|| true)
}

struct AnywhereTools {
    settings: Arc<Mutex<Settings>>,
    file: PathBuf,
    tools: Tools<Engine>,
}

impl AnywhereTools {
    fn new(store: Store) -> Self {
        let file = store.root().join(SETTINGS_FILE);
        let settings = Arc::new(Mutex::new(Settings::default()));
        let tools = Tools::new(Engine { store, settings: settings.clone(), voice: false });
        Self { settings, file, tools }
    }

    fn call_owned(&self, name: &str, arguments: &Value, keep_waiting: &dyn Fn() -> bool) -> ToolResult {
        let saved = std::fs::read_to_string(&self.file)
            .ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|v| Settings::parse(&v)).unwrap_or_default();
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = saved;
        if !keep_waiting() { return ToolResult::refused("Locust's connection closed. Nothing was started."); }
        let answer = self.tools.call_cancellable(name, arguments, keep_waiting);
        if name == "list_background_runs" && !answer.is_error {
            listed_background(&self.tools.locust.store)
        } else {
            answer
        }
    }
}

impl crate::remote_mcp::McpTools for AnywhereTools {
    fn call(&self, name: &str, arguments: &Value) -> Result<ToolResult, String> {
        Ok(self.call_owned(name, arguments, &|| true))
    }
    fn call_cancellable(&self, name: &str, arguments: &Value, keep_waiting: &dyn Fn() -> bool) -> Result<ToolResult, String> {
        Ok(self.call_owned(name, arguments, keep_waiting))
    }
}

/// The relay's real tool owner passes its own connection lifetime into
/// waiting reads. Local door and voice callers retain their old behavior.
pub fn cancellable_tools_from_anywhere(store: Store) -> impl crate::remote_mcp::McpTools {
    AnywhereTools::new(store)
}

/// The receiving routine owner checks an outside request with the same door rules again. Read the engine's
/// current switches on the private engine socket (or the saved switches in the in-process test seam). Do not
/// trust an asserted permission in a callback request or start an altered routine just because the sender
/// validated an older saved row. The owner's local runner is already present, so this does not call back out.
pub(crate) fn run_on_routine_owner(store: &Store, request: &Value) -> Result<Value, String> {
    let settings = if crate::engine_api::shared() {
        crate::engine_api::api().door(crate::engine_api::DoorChange::Read)?.settings
    } else {
        std::fs::read_to_string(store.root().join(SETTINGS_FILE))
            .ok().and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|v| Settings::parse(&v)).unwrap_or_default()
    };
    if !settings.enabled {
        return Err("This Locust does not offer routines to other apps. Nothing was started.".into());
    }
    if let Some(why) = crate::org_policy::feature_refusal(Some(&crate::org_policy::current()), "otherApps") {
        return Err(why);
    }
    let tools = Tools::new(Engine { store: store.clone(), settings: Arc::new(Mutex::new(settings)), voice: false });
    let answer = tools.call("run_routine", &json!({"routine":request["routine"], "values":request["values"]}));
    if answer.is_error {
        return Err(answer.text);
    }
    serde_json::from_str::<Value>(&answer.text).ok()
        .and_then(|v| v["first_conversation_id"].as_str().map(|id| Value::String(id.to_owned())))
        .ok_or_else(|| "Locust's routine runner did not return the first conversation. The request was not retried.".to_owned())
}

/// The saved routines, only when the window offered its runner: the door with no window offers none.
#[cfg(test)]
fn routines_if_offered(store: &Store, offered: bool) -> Option<Vec<Value>> {
    if !offered {
        return None;
    }
    crate::routines::progress::all(store).ok()
}

/// The live engine over `store`, for a test that drives the door's tools against the real routine runner.
#[cfg(test)]
pub(crate) fn routines_if_offered_for_test(store: &Store, offered: bool) -> Option<Vec<Value>> {
    routines_if_offered(store, offered)
}

#[cfg(test)]
pub(crate) fn tools_over(store: Store, own_mode: bool) -> Tools<Engine> {
    Tools::new(Engine { store, settings: Arc::new(Mutex::new(Settings { own_mode, ..Settings::default() })), voice: false })
}

/// The live engine over `store`, the person having let apps see their conversations: for a test of the door's list.
#[cfg(test)]
pub(crate) fn tools_over_seeing(store: Store) -> Tools<Engine> {
    let settings = Settings { own_mode: true, conversations: true, ..Settings::default() };
    Tools::new(Engine { store, settings: Arc::new(Mutex::new(settings)), voice: false })
}

// ---- the live engine ------------------------------------------------------------------------------------------------

/// The door's view of this machine's native engine.
pub struct Engine {
    store: Store,
    settings: Arc<Mutex<Settings>>,
    voice: bool,
}

impl Engine {
    /// The window persists its open folder in workspace.json (native::set_open_folder).
    /// Electron main/index.ts:10387–10399 lists the open project's workspaceId,
    /// never an app-supplied folder. Read the receipt fresh for every list.
    fn listing_folder(&self) -> Option<PathBuf> {
        let native = self.store.root().join("workspace.json");
        // On first launch, the Native window can still be using Electron's
        // remembered choice. A *present* but unreadable Native choice is not
        // evidence for that fallback: prefer no disclosure to the wrong project.
        let file = match std::fs::symlink_metadata(&native) {
            Ok(_) => native,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => self.store.electron().join("workspace.json"),
            Err(_) => return None,
        };
        let folder = PathBuf::from(crate::workspace_launch::read_remembered_workspace(&file)?);
        (folder.is_absolute() && folder.is_dir()).then_some(folder)
    }

    fn read_turn(&self, mission: &str, workspace: Option<&str>) -> Option<Turn> {
        let path = crate::native::find_ledger(mission)?;
        let records = crate::ledger::Tail::new(&path, 0).poll();
        if let Some(id) = workspace {
            // A summary is only a hint: check the record actually about to
            // leave the door, even if an imported copy replaced its cached row.
            let meta = records.iter().find(|r| r["recordType"] == "mission.created")?.get("metadata")?;
            if meta["workspaceId"].as_str() != Some(id) || meta["missionId"].as_str() != Some(mission) {
                return None;
            }
        }
        Turn::from_records(&records)
    }

    fn conversations_in(&self, folder: &Path) -> Vec<Turn> {
        let workspace = crate::workspace_settings::workspace_id_for(folder);
        // Electron reads the window's history cap (mission-history.ts:54,
        // 911–912) and then selects 20 newest tips in its open project,
        // rather than exhausting the cap on other projects first.
        let Some(listed) = crate::native::list_recent(crate::native::MAX_LISTED_MISSIONS, true) else {
            return Vec::new();
        };
        listed.summaries.iter()
            .filter(|s| s.workspace_id.as_deref() == Some(workspace.as_str()))
            .filter(|s| self.newest(&s.mission_id).as_deref() == Some(s.mission_id.as_str()))
            .filter_map(|s| self.read_turn(&s.mission_id, Some(&workspace)))
            .take(20)
            .collect()
    }

    fn efforts(&self) -> std::collections::HashMap<String, String> {
        crate::people::team_read_only(&self.store).map_or_else(|_| Default::default(), |team| Self::efforts_in(&team))
    }

    fn efforts_in(file: &Value) -> std::collections::HashMap<String, String> {
        file["teammates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| Some((r["teammateId"].as_str()?.to_owned(), r["route"]["effort"].as_str()?.to_owned())))
            .collect()
    }
}

/// The routes of turns the door started, newest last (index.ts `routeOfTurn`).
static ROUTE_OF_TURN: Mutex<VecDeque<(String, Route)>> = Mutex::new(VecDeque::new());

/// index.ts `rememberRouteOfTurn`: at most 500, the oldest going first.
fn remember_route(mission: &str, route: Route) {
    let mut held = ROUTE_OF_TURN.lock().unwrap_or_else(|e| e.into_inner());
    held.retain(|(id, _)| id != mission);
    held.push_back((mission.to_owned(), route));
    while held.len() > 500 {
        held.pop_front();
    }
}

/// A turn the door started is running: its route is held for the follow-up that continues it.
fn begun(mission_id: String, mode: String, route: Route) -> Begun {
    let (runtime, model) = (Some(route.runtime.clone()).filter(|r| !r.is_empty()), route.model.clone());
    remember_route(&mission_id, route);
    Begun { mission_id, mode, runtime, model }
}

/// index.ts `routeOfTurnOrRecord`, for a turn not held: its record's agent, model, effort and account.
fn recorded_route(turn: Turn) -> Option<Route> {
    Some(Route { runtime: turn.runtime?, model: turn.model, effort: turn.effort, account: turn.account })
}

/// `routeOfTurnOrRecord`: the route held for the turn first, else what its record says.
fn route_for(mission: &str, read: impl FnOnce() -> Option<Turn>) -> Option<Route> {
    held_route(mission).filter(|r| !r.runtime.is_empty()).or_else(|| read().and_then(recorded_route))
}

/// The turn a follow-up's start made: as the start named it, else the conversation's newest. It has started, so a record
/// that cannot be read just then is no error: told one, an app sends its message again.
fn newest_turn(conversation: String, turn: Option<String>, tip: impl FnOnce(&str) -> Result<String, String>) -> String {
    turn.or_else(|| tip(&conversation).ok()).unwrap_or(conversation)
}

fn held_route(mission: &str) -> Option<Route> {
    ROUTE_OF_TURN.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(id, _)| id == mission).map(|(_, r)| r.clone())
}

/// What the engine is asked to send for a door's turn, and the route the turn runs on. A follow-up's account goes as
/// an explicit pick (`routeOverrideFor`): the conversation's own, never the teammate's saved one.
/// The route held is what the turn runs at: with no effort named, on the teammate's own agent, `native::send_from` runs
/// it at the teammate's saved effort (`saved_effort`), as index.ts holds the effort `routeAtStart` resolved.
fn job_of(request: StartRequest, saved_effort: Option<String>) -> (crate::native::Send, crate::native::Origin, Route) {
    let mut started_by = json!({"kind": "mcp"});
    if let Some(f) = &request.folder {
        started_by["folder"] = json!(f.to_string_lossy());
    }
    if let Some(id) = &request.message_id {
        started_by["messageId"] = json!(id);
    }
    let route = Route {
        runtime: request.runtime.clone().or_else(|| request.teammate.runtime.clone()).unwrap_or_default(),
        model: request.model.clone().or_else(|| request.teammate.model.clone()),
        effort: request.effort.clone().or_else(|| {
            let own_agent = request.runtime.is_none() || request.runtime == request.teammate.runtime;
            saved_effort.filter(|_| own_agent)
        }),
        account: request.account.clone().unwrap_or_else(|| request.teammate.account.clone()),
    };
    let job = crate::native::Send {
        teammate: request.teammate,
        conversation: request.follow_up_of,
        prompt: request.prompt,
        model: request.model,
        effort: request.effort,
    };
    let origin = crate::native::Origin {
        mode: Some(request.mode),
        folder: request.folder,
        started_by: Some(started_by),
        runtime: request.runtime,
        account: request.account,
        ..Default::default()
    };
    (job, origin, route)
}

impl Locust for Engine {
    // A2.10 for apps (mid_turn.rs): given to the running turn through the engine that runs it, or queued here.
    fn steer_message(&self, mission: &str, text: &str, message_id: &str) -> crate::mid_turn::Given {
        crate::engine_api::api().steer_message(mission, text, "app", message_id)
    }

    fn app_queue(&self) -> Option<crate::app_queue::AppQueue> {
        // A voice call's copy queues nothing, as Electron's: it says the turn is still working.
        (!self.voice).then(|| crate::app_queue::AppQueue::at(self.store.root()))
    }

    fn note_in_run(&self, mission: &str, payload: Value) {
        crate::mid_turn::note_in_run(mission, payload);
    }

    fn teammates(&self) -> Result<Vec<(Teammate, Option<String>)>, String> {
        let team = crate::people::team_read_only(&self.store)?;
        let efforts = Self::efforts_in(&team);
        Ok(crate::native::parse_roster(&team.to_string())?
            .into_iter()
            .map(|t| {
                let effort = efforts.get(&t.id).cloned();
                (t, effort)
            })
            .collect())
    }

    fn busy(&self, teammate: &str) -> bool {
        crate::engine_api::api().running().iter().any(|id| crate::people::owner_of(&self.store, id).as_deref() == Some(teammate))
    }

    fn start(&self, request: StartRequest) -> Result<Begun, String> {
        let follow_up = request.follow_up_of.clone();
        let saved = self.efforts().get(&request.teammate.id).cloned();
        let (job, mut origin, route) = job_of(request, saved);
        if self.voice && let Some(started_by) = &mut origin.started_by {
            started_by["via"] = json!("voice");
        }
        let started = crate::engine_api::api().send(job, origin)?;
        // The new turn's own id: for a follow-up, the conversation's newest turn now.
        let mission_id = match &follow_up {
            Some(_) => newest_turn(started.conversation_id, started.turn, crate::native::real_tip),
            None => started.conversation_id,
        };
        if follow_up.is_none() {
            // Electron's start: announce after the start was accepted, never on a refused request.
            crate::engine_api::conversation_started(self.store.root());
        }
        Ok(begun(mission_id, started.mode, route))
    }

    fn follow_up_route(&self, mission: &str) -> Option<Route> {
        route_for(mission, || self.read(mission))
    }

    fn read(&self, mission: &str) -> Option<Turn> {
        self.read_turn(mission, None)
    }

    fn newest(&self, mission: &str) -> Option<String> {
        crate::native::real_tip(mission).ok()
    }

    fn earlier_turn_naming(&self, mission: &str, message_id: &str) -> Option<Turn> {
        // As it stands in the record: most turns are told apart by their bytes, without reading what they say.
        let written = serde_json::to_string(message_id).ok()?;
        let named = |id: &String| crate::native::find_ledger(id).and_then(|path| std::fs::read(path).ok())
            .is_some_and(|bytes| String::from_utf8_lossy(&bytes).contains(&written));
        // Back to its first turn, however long it is: a retry not found is sent a second time.
        crate::groups::every_key_before(&self.store, mission).into_iter().skip(1)
            .filter(named)
            .filter_map(|id| self.read(&id))
            .find(|turn| turn.started_by["messageId"] == message_id || crate::mid_turn::steered_before(&turn.events, message_id)
                || crate::mid_turn::unconfirmed_before(&turn.events, message_id))
    }

    fn owner(&self, mission: &str) -> Option<String> {
        crate::people::owner_of(&self.store, mission)
    }

    fn live(&self, mission: &str) -> bool {
        crate::engine_api::api().owns(mission)
    }

    fn waiting(&self, mission: &str) -> bool {
        !crate::engine_api::api().waiting_for(mission).is_empty()
    }

    fn cancel(&self, mission: &str) -> bool {
        crate::engine_api::api().stop(mission).is_ok()
    }

    fn conversations(&self) -> Vec<Turn> {
        self.listing_folder().map(|folder| self.conversations_in(&folder)).unwrap_or_default()
    }

    fn listed_conversations(&self) -> (Vec<Turn>, Vec<crate::door_cloud::CloudChat>) {
        let Some(folder) = self.listing_folder() else {
            return (Vec::new(), Vec::new());
        };
        let turns = self.conversations_in(&folder);
        // Native also lists Claude's cloud sessions, unlike Electron's door.
        // These carry a folder, not a ledger workspaceId. Scope the extension
        // to the same exact folder as the local list (ClaudeCloud::list).
        let cloud = self.cloud_chats().into_iter()
            .filter(|chat| Path::new(&chat.session.folder) == folder.as_path())
            .collect();
        (turns, cloud)
    }

    fn conversation_titles(&self) -> serde_json::Map<String, Value> {
        crate::people::team_read_only(&self.store)
            .ok()
            .map(|team| crate::conversation_names::beneath(team["missionTitles"].as_object().cloned().unwrap_or_default(), &self.store))
            .unwrap_or_default()
    }

    fn check_folder(&self, path: &str) -> Result<PathBuf, String> {
        check_folder(&self.store, path)
    }

    fn models(&self) -> Vec<Value> {
        crate::models::local()
    }

    fn carry_on(
        &self,
        mission: &str,
        runtime: &str,
        model: Option<&str>,
        also: &crate::carry_on::CarryOnAlso,
    ) -> Result<(String, Option<String>), String> {
        crate::engine_api::api().carry_with(mission, runtime, model, also).map(|(id, folder, _)| (id, folder))
    }

    fn folder(&self) -> Option<String> {
        crate::native::open_folder().map(|f| f.to_string_lossy().into_owned())
    }

    fn own_mode(&self) -> bool {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).own_mode
    }

    fn see_all(&self) -> bool {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).conversations
    }

    /// The routines, only where the window offered its runner (door_routines): the door with no window has none.
    fn routines(&self) -> Result<Vec<Value>, String> {
        crate::door_routines::list(&self.store)
    }

    /// The routine card's own Run (index.ts `runRoutine`): the runner checks the values against the routine's inputs,
    /// and its refusal is passed on word for word.
    fn run_routine(&self, routine_id: &str, values: Option<&Value>) -> Result<String, String> {
        crate::door_routines::run(&self.store, routine_id, values)
    }

    fn routine_steps(&self) -> Vec<(String, u64, u64, String)> {
        crate::door_routines::steps(&self.store)
    }

    fn routine_last_step_checked(&self, routine_id: &str) -> Result<Option<String>, String> {
        crate::door_routines::last(&self.store, routine_id)
    }

    fn usage(&self) -> Result<(std::collections::HashMap<String, String>, std::collections::HashMap<String, String>), String> {
        Ok((
            crate::usage_ledger::usage_windows_read_only(&self.store),
            crate::limits::limited_runtimes(&self.store),
        ))
    }

    fn save_model(&self, teammate_id: &str, route: &Value) -> Result<(), String> {
        let text = |key: &str| route.get(key).and_then(Value::as_str);
        let policy = crate::org_policy::current();
        if let Some(why) = crate::org_policy::turn_refusal(
            Some(&policy),
            text("runtime").unwrap_or(""),
            text("model"),
            text("mode").unwrap_or(""),
            false,
            text("account").is_some(),
        ) {
            return Err(why);
        }
        crate::people::remember_route(&self.store, teammate_id, route)
            .map_err(|_| "Locust could not save that model for the teammate.".to_owned())
    }

    fn cloud_where(&self, folder: &str) -> crate::cloud_tasks::FolderOnGitHub {
        crate::door_cloud::where_with(&crate::door_cloud::seams(), folder)
    }

    fn cloud_start(&self, start: &crate::door_cloud::CloudStart) -> crate::claude_cloud::ClaudeCloudAnswer {
        crate::door_cloud::start_with(&(crate::door_cloud::seams().claude)(&self.store), &crate::door_cloud::marks_path(&self.store), start)
    }

    fn cloud_chats(&self) -> Vec<crate::door_cloud::CloudChat> {
        crate::door_cloud::chats_with(&(crate::door_cloud::seams().claude)(&self.store), &crate::door_cloud::marks_path(&self.store))
    }

    fn cloud_chat(&self, id: &str) -> Option<crate::door_cloud::CloudChat> {
        crate::door_cloud::chat_with(&(crate::door_cloud::seams().claude)(&self.store), &crate::door_cloud::marks_path(&self.store), id)
    }

    fn cloud_send(&self, id: &str, message: &str) -> crate::claude_cloud::CloudSendResult {
        crate::door_cloud::send_with(&(crate::door_cloud::seams().claude)(&self.store), &crate::door_cloud::marks_path(&self.store), id, message)
    }

    fn cloud_read(&self, id: &str) -> crate::door_cloud::CloudRead {
        crate::door_cloud::read_with(&(crate::door_cloud::seams().claude)(&self.store), &crate::door_cloud::marks_path(&self.store), id)
    }
}

// ---- the editors' sessions over the live engine ---------------------------------------------------------------------

/// What an editor's session needs of this machine's native engine (index.ts's `createLocustCliSessions` options). A
/// turn's run id is the engine's own (`run_<turn>`), and its cards are those of that turn.
struct Editors {
    engine: Engine,
    dir: PathBuf,
    changing: Arc<Mutex<bool>>,
}

/// The turn a run id names.
fn turn_of_run(run_id: &str) -> &str {
    run_id.strip_prefix("run_").unwrap_or(run_id)
}

/// Follows a started turn's ledger, feeding its events in once each, until it ends or nobody listens.
fn follow(mission: String, update: crate::cli_sessions::CliSink) {
    let mut seen = std::collections::HashSet::new();
    let mut tail: Option<crate::ledger::Tail> = None;
    loop {
        if tail.is_none() {
            tail = crate::native::find_ledger(&mission).map(|path| crate::ledger::Tail::new(path, 0));
        }
        for record in tail.as_mut().map(|t| t.poll()).unwrap_or_default() {
            let Some(event) = record.get("event") else { continue };
            if !seen.insert(event["sequence"].as_u64().unwrap_or(u64::MAX - seen.len() as u64)) {
                continue;
            }
            if !update(crate::cli_sessions::CliUpdate::Event(event.clone())) {
                return;
            }
        }
        if !update(crate::cli_sessions::CliUpdate::Ping) {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

impl crate::cli_sessions::CliHost for Editors {
    fn teammates(&self) -> Result<Vec<crate::cli_sessions::CliTeammate>, String> {
        let own = self.engine.own_mode();
        Ok(Locust::teammates(&self.engine)?
            .into_iter()
            .map(|(t, _)| crate::cli_sessions::CliTeammate {
                runs_in: if own && !t.runs_in.is_empty() { t.runs_in.clone() } else { "ask".into() },
                id: t.id,
                name: t.name,
                runtime: t.runtime,
                model: t.model,
            })
            .collect())
    }

    fn workspace(&self) -> Option<String> {
        self.engine.folder()
    }

    /// The door's own start path (`Engine::start`), on the teammate's saved route, in the mode the session was given.
    fn start(&self, request: crate::cli_sessions::CliStart, update: crate::cli_sessions::CliSink) -> Result<crate::cli_sessions::CliBegun, String> {
        let teammate = Locust::teammates(&self.engine)?
            .into_iter()
            .map(|(t, _)| t)
            .find(|t| t.id == request.teammate_id)
            .ok_or("This teammate is no longer in Locust. Run locust teammates and choose another.")?;
        let begun = Locust::start(
            &self.engine,
            StartRequest {
                teammate,
                prompt: request.prompt,
                follow_up_of: request.follow_up_of,
                mode: crate::approval::Mode::parse(&request.mode).unwrap_or(crate::approval::Mode::Ask),
                folder: None,
                runtime: None,
                model: None,
                effort: None,
                account: None,
                message_id: None,
            },
        )?;
        let run_id = format!("run_{}", begun.mission_id);
        update(crate::cli_sessions::CliUpdate::Run { mission_id: begun.mission_id.clone(), run_id: run_id.clone() });
        let mission = begun.mission_id.clone();
        let _ = std::thread::Builder::new().name("locust-editor-turn".into()).spawn(move || follow(mission, update));
        Ok(crate::cli_sessions::CliBegun { mission_id: begun.mission_id, run_id })
    }

    /// The window's own Stop.
    fn cancel(&self, run_id: &str) {
        let _ = crate::engine_api::api().stop(turn_of_run(run_id));
    }

    fn approvals(&self) -> Vec<crate::cli_sessions::CliCard> {
        crate::engine_api::api()
            .waiting()
            .into_iter()
            .map(|r| crate::cli_sessions::CliCard {
                run_id: format!("run_{}", r.mission_id),
                approval_id: r.approval_id,
                mission_id: r.mission_id,
                kind: r.kind.as_str().to_owned(),
                summary: r.summary,
                detail: r.detail,
                cwd: r.cwd,
                answer_in: r.answer_in,
            })
            .collect()
    }

    /// The window's own decision: approve once, or deny.
    fn answer(&self, approval_id: &str, approve: bool) -> bool {
        let decision = if approve { crate::approval::Decision::ApproveOnce } else { crate::approval::Decision::Deny };
        crate::engine_api::api().decide(approval_id, decision, None).is_ok()
    }

    fn editor_answers(&self) -> bool {
        self.engine.settings.lock().unwrap_or_else(|e| e.into_inner()).editor_answers
    }

    fn opened(&self) {
        note_editor(&self.dir, &self.engine.settings, &self.changing);
    }

    /// `locust status`: the newest turns in the open folder's records, each with its teammate and whether it runs or
    /// waits on the person.
    fn status(&self) -> Result<Value, String> {
        let team = Locust::teammates(&self.engine)?;
        let workspace = self.engine.listing_folder().map(|folder| crate::workspace_settings::workspace_id_for(&folder));
        let listed = crate::native::list_recent(crate::native::MAX_LISTED_MISSIONS, true).map(|l| l.summaries).unwrap_or_default();
        let turns: Vec<Value> = listed
            .iter()
            .filter(|s| workspace.is_some() && s.workspace_id == workspace)
            .take(50)
            .map(|s| {
                let id = &s.mission_id;
                let teammate = Locust::owner(&self.engine, id)
                    .and_then(|owner| team.iter().find(|(t, _)| t.id == owner).map(|(t, _)| t.name.clone()))
                    .unwrap_or_else(|| "A teammate no longer here".into());
                let state = if Locust::waiting(&self.engine, id) {
                    "waiting"
                } else if Locust::live(&self.engine, id) {
                    "running"
                } else {
                    Locust::read(&self.engine, id).map(|t| t.phase()).unwrap_or("interrupted")
                };
                json!({"missionId": id, "teammate": teammate, "state": state})
            })
            .collect();
        Ok(json!({"workspace": self.engine.folder().unwrap_or_default(), "turns": turns}))
    }
}

// ---- the stdio bridge another app runs ------------------------------------------------------------------------------

const NOT_RUNNING: &str = "Locust is not running. Open it and try again.";

fn bridge_result(text: &str, is_error: bool) -> Value {
    crate::door_tools::ToolResult { text: text.into(), is_error, structured: None }.to_json()
}

/// The bridge's shared 15 tools (locust-mcp-bridge.mjs:15–38), with the existing
/// local-door documentation for Claude cloud chats. That local extension is not advertised through the relay.
pub fn tool_list() -> Value {
    let mut tools = crate::remote_mcp::remote_mcp_tools();
    if let Some(list) = tools.as_array_mut() {
        for tool in list {
            let cloud = match tool["name"].as_str() {
                Some("start_conversation") => "cloud true sends the task to Claude's cloud instead, as the Cloud chat type in Locust's window does: it works on Anthropic's machines on a copy of the folder's GitHub repository, starting from the newest pushed commit of the folder's branch (commits not pushed and uncommitted changes are not seen), so the folder must be a git checkout pushed to GitHub. It needs a Claude teammate (any other agent is refused, nothing started), takes model and effort and, with the switch above on, a folder, takes no mode or read_only, and takes a task of up to 4,000 characters. The reply gives the conversation id, the folder, the repository and its claude.ai link; send_message, read_reply and stop_turn then act on that cloud chat.",
                Some("send_message") => "On a Claude cloud chat (a cc_ id) the message goes to the session itself, takes up to 4,000 characters and no mode, folder, model, effort or read_only; if the answer says it could not confirm the send, look at the session before sending again.",
                Some("read_reply") => "A Claude cloud chat (a cc_ id) is read once per call, as the window's Check reads it: Claude Code brings the session into a worktree of its own beside the folder, which can take up to two minutes, and wait_seconds is ignored; it says still working until the session has a reply, and an answer lists the files the session changed.",
                Some("stop_turn") => "A Claude cloud chat (a cc_ id) cannot be stopped from here: the answer says so and gives its claude.ai link.",
                _ => continue,
            };
            if tool["name"] == "start_conversation" {
                tool["inputSchema"]["properties"]["cloud"] = json!({"type": "boolean"});
            }
            let description = tool["description"].as_str().unwrap_or_default();
            tool["description"] = json!(format!("{description} {cloud}"));
        }
    }
    tools
}

pub(crate) fn voice_tool_list() -> Value {
    let mut tools: Vec<_> = tool_list().as_array().into_iter().flatten()
        .filter(|tool| tool["name"].as_str().is_some_and(|name| crate::voice_call_rules::TOOLS.contains(&name)))
        .cloned().collect();
    for tool in &mut tools {
        let args = match tool["name"].as_str() {
            Some("start_conversation") => Some(("teammate", "Ask a named teammate on its own agent, model, mode and folder. Wait for the person's yes before handing over.")),
            Some("send_message") => Some(("conversation_id", "Send the person's words into a conversation this call can continue.")),
            _ => None,
        };
        if let Some((who, description)) = args {
            let previous = &tool["inputSchema"]["properties"];
            let schema = json!({"type":"object","properties":{(who):previous[who],"message":previous["message"]},
                "required":[who,"message"],"additionalProperties":false});
            tool["description"] = json!(description);
            tool["inputSchema"] = schema;
        }
    }
    for (name, field, description) in [
        ("find_files","query","Find files by relative path inside the call's folder."),
        ("read_file","path","Read part of a text file by its relative path in the call's folder."),
        ("search_files","text","Search text files inside the call's folder for words."),
    ] {
        let mut input = json!({"type":"object","properties":{(field):{"type":"string","maxLength":1000}},
            "required":if name == "find_files" { vec![] } else { vec![field] },"additionalProperties":false});
        if name == "read_file" {
            input["properties"]["from_line"] = json!({"type":"integer","minimum":1});
        }
        tools.push(json!({"name":name,"description":description,"inputSchema":input,"annotations":{"readOnlyHint":true}}));
    }
    json!(tools)
}

/// A connection file that could only point at this machine's door: a profile file can never redirect the bearer token.
fn read_connection(path: &Path) -> Option<(String, String)> {
    let value: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let address = value["url"].as_str()?;
    let token = value["token"].as_str()?;
    let url = url::Url::parse(address).ok()?;
    let fine = url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.path() == "/tools/call"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_some()
        && token.len() == 64
        && token.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    fine.then(|| (address.to_owned(), token.to_owned()))
}

#[cfg(test)]
thread_local! {
    static BRIDGE_BUDGET_FOR_TEST: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

/// One tool call through the door, in the bridge's words when it does not come back.
pub fn bridge_call(connection: &Path, name: &str, arguments: &Value) -> Value {
    let Some((url, token)) = read_connection(connection) else {
        return bridge_result(NOT_RUNNING, true);
    };
    // Only the read of an actual cloud-session-shaped id has the longer
    // budget: the local Check can spend up to 120s reading its transcript
    // (claude_cloud.rs). No mutation or other tool gains a retry or budget.
    let cloud_read = name == "read_reply"
        && arguments["conversation_id"].as_str().and_then(|id| id.strip_prefix("cc_"))
            .is_some_and(|id| (1..=32).contains(&id.len())
                && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    let budget = Duration::from_secs(if cloud_read { 150 } else { 60 });
    #[cfg(test)]
    BRIDGE_BUDGET_FOR_TEST.with(|seen| seen.set(Some(budget)));
    let agent = ureq::AgentBuilder::new().redirects(0).timeout(budget).build();
    let answer = agent
        .post(&url)
        .set("authorization", &format!("Bearer {token}"))
        .set("content-type", "application/json")
        .send_string(&json!({"name": name, "arguments": arguments}).to_string());
    match answer {
        Ok(response) => {
            let mut body = Vec::new();
            if response.into_reader().take(5 * 1024 * 1024 + 1).read_to_end(&mut body).is_err() || body.len() > 5 * 1024 * 1024 {
                return bridge_result("Locust's answer could not be read. Nothing was retried.", true);
            }
            match serde_json::from_slice::<Value>(&body) {
                Ok(v) if v["content"].is_array() => v,
                _ => bridge_result("Locust's answer could not be read. Nothing was retried.", true),
            }
        }
        Err(ureq::Error::Status(401, _)) => {
            bridge_result("Locust refused this connection. Check the switch in Settings > General and try again.", true)
        }
        Err(ureq::Error::Status(..)) => bridge_result("Locust could not complete that request. Nothing was retried.", true),
        Err(ureq::Error::Transport(t)) => {
            let refused = t.kind() == ureq::ErrorKind::ConnectionFailed;
            let timed_out = t.to_string().to_lowercase().contains("timed out");
            bridge_result(
                if refused {
                    NOT_RUNNING
                } else if timed_out {
                    "Locust did not answer in time. Nothing was retried; check its history before starting again."
                } else {
                    "The connection to Locust ended without an answer. Nothing was retried; check its history before starting again."
                },
                true,
            )
        }
    }
}

/// The stdio MCP server another app spawns: JSON-RPC lines in, lines out. It never launches Locust, writes another
/// app's config or follows a redirect.
pub fn bridge_main(connection: &Path) {
    bridge_io(connection, std::io::stdin().lock(), std::io::stdout());
}

pub fn voice_bridge_main(connection: &Path) {
    bridge_with_tools(connection, std::io::stdin().lock(), std::io::stdout(), voice_tool_list());
}

fn bridge_io<W: Write + Send + 'static>(connection: &Path, input: impl BufRead, output: W) {
    bridge_with_tools(connection, input, output, tool_list());
}

fn bridge_with_tools<W: Write + Send + 'static>(connection: &Path, input: impl BufRead, output: W, tools: Value) {
    let out = Arc::new(Mutex::new(output));
    let send = |out: &Arc<Mutex<W>>, line: Value| {
        let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(o, "{line}");
        let _ = o.flush();
    };
    let error = |id: Value, code: i64, message: &str| json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}});
    let names: Vec<String> = tools.as_array().into_iter().flatten().filter_map(|t| t["name"].as_str().map(str::to_owned)).collect();
    let mut calls = Vec::new();
    for line in input.lines() {
        let Ok(line) = line else { break };
        if line.len() > BODY_LIMIT {
            send(&out, error(Value::Null, -32600, "MCP request is too large. Nothing was started."));
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(rpc) = serde_json::from_str::<Value>(line) else {
            send(&out, error(Value::Null, -32700, "Invalid JSON"));
            continue;
        };
        if rpc["jsonrpc"] != "2.0" {
            send(&out, error(Value::Null, -32600, "Invalid request"));
            continue;
        }
        let Some(id) = rpc.get("id").cloned() else { continue };
        let method = rpc["method"].as_str().unwrap_or("");
        match method {
            "initialize" => {
                let asked = rpc["params"]["protocolVersion"].as_str().unwrap_or("");
                let version = if ["2024-11-05", "2025-03-26", "2025-06-18"].contains(&asked) { asked } else { "2025-06-18" };
                send(&out, json!({"jsonrpc": "2.0", "id": id, "result": {"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": crate::build_info::mcp_server_info(SERVER_NAME, crate::build_info::version())}}));
            }
            "ping" => send(&out, json!({"jsonrpc": "2.0", "id": id, "result": {}})),
            "tools/list" => send(&out, json!({"jsonrpc": "2.0", "id": id, "result": {"tools": tools}})),
            "tools/call" => {
                let name = rpc["params"]["name"].as_str().unwrap_or("").to_owned();
                if !names.contains(&name) {
                    send(&out, error(id, -32602, "Unknown Locust tool"));
                    continue;
                }
                let arguments = rpc["params"].get("arguments").cloned().unwrap_or_else(|| json!({}));
                let (out, connection) = (out.clone(), connection.to_path_buf());
                calls.push(std::thread::spawn(move || {
                    let answer = bridge_call(&connection, &name, &arguments);
                    let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = writeln!(o, "{}", json!({"jsonrpc": "2.0", "id": id, "result": answer}));
                    let _ = o.flush();
                }));
            }
            _ => send(&out, error(id, -32601, "Method not found")),
        }
    }
    for call in calls {
        let _ = call.join();
    }
}

/// `locust-native --serve-door`: the door on, with no window, until stdin closes or the process is stopped. For
/// scripted checks and the daily driver's first runs.
pub fn serve_main(exe: &str) -> Result<(), String> {
    let (_engine, door) = serve_door_in(Store::local().map_err(|e| e.to_string())?, exe)?;
    eprintln!("Locust's door is open: {}", door.connection_path().display());
    let mut sink = String::new();
    while std::io::stdin().read_line(&mut sink).map(|n| n > 0).unwrap_or(false) {
        sink.clear();
    }
    door.dispose();
    Ok(())
}

/// `--serve-door` runs its turns in this process, so it is this data folder's engine (LIVE2 #15): it holds the engine
/// lock and answers on `engine.sock`, and a window opened later joins it instead of starting a second engine over it.
/// Refused while another engine runs on the folder. The door is open for this run only: the saved switch is left as it
/// was.
pub fn serve_door_in(store: Store, exe: &str) -> Result<(crate::engine_process::Server, &'static Door), String> {
    let engine = crate::engine_process::Server::start(store.root())?;
    let door = crate::engine_process::adopt_door(Door::for_store(store, exe));
    door.load();
    door.start()?;
    Ok((engine, door))
}

#[cfg(test)]
#[path = "door_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "one_locust_per_data_folder_tests.rs"]
mod one_locust_per_data_folder_tests;

#[cfg(test)]
#[path = "an_app_names_a_folder_tests.rs"]
mod an_app_names_a_folder_tests;

#[cfg(test)]
#[path = "a_carried_conversation_tests.rs"]
mod a_carried_conversation_tests;

#[cfg(test)]
#[path = "door_stdio_tests.rs"]
mod door_stdio_tests;

#[cfg(test)]
#[path = "an_app_turn_after_carry_on_tests.rs"]
mod an_app_turn_after_carry_on_tests;

#[cfg(test)]
#[path = "door_background_window_tests.rs"]
mod door_background_window_tests;

#[cfg(test)]
#[path = "door_workspace_scope_tests.rs"]
mod door_workspace_scope_tests;
