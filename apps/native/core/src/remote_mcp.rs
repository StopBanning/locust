//! OTHER APPS, FROM ANYWHERE (Electron `main/remote-mcp.ts`, `shared/remote-mcp.ts`, 0.841).
//!
//! Claude on the web, Claude Duet and any app that takes a remote MCP server use the person's Locust team at an address
//! on Locust's relay. The relay passes each request here and this computer decides every one of them:
//!
//! - An app signs in the way MCP asks (OAuth 2.1 with PKCE). Its sign-in becomes a card in Locust's window naming it,
//!   where it sends the person back to, and six digits the sign-in page shows too. Only Allow there makes a code.
//! - The code, and the keys the app trades it for, are made here and kept here as SHA-256 hashes (never the key itself,
//!   so no secret box is needed: there is no secret to seal). The relay passes keys on and never holds one. A key lasts
//!   a day; the app renews it with its refresh key, which lasts ninety days of not being used, and is replaced each time.
//! - The tools are exactly what an app on this computer gets (`locust-mcp-bridge.mjs`), run through [`McpTools`].
//! - Remove takes one app's keys away at once. Turning this off takes every app's.
//!
//! Every network call goes behind [`McpRelay`]; the relay's own side (room, pages, held requests) is not here. The live
//! relay is the phone link's own line (`PhoneAnywhere` is an `McpRelay`), and the tools are the door's
//! (`door::tools_from_anywhere`).

use crate::door_tools::ToolResult;
use crate::routine_hooks::{iso_millis, random_base64url, sha256_base64url};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

pub const REMOTE_MCP_FILE: &str = "remote-mcp.json";
pub const REMOTE_MCP_GET: &str = "remote-mcp:get";
pub const REMOTE_MCP_SET: &str = "remote-mcp:set";
pub const REMOTE_MCP_REMOVE: &str = "remote-mcp:remove";
pub const REMOTE_MCP_DECIDE: &str = "remote-mcp:decide";
pub const REMOTE_MCP_CHANGED: &str = "remote-mcp:changed";

/// An access key's life: renewed by the app with its refresh key, while this computer is on. Thirty days, not one
/// (30 Nov 2026, Electron's remote-mcp.ts too): every renewal that met a closed or frozen Locust cost the person a fresh
/// sign-in, and a key is checked here on every call, so Remove still takes it away at once.
pub const ACCESS_MS: i64 = 30 * 24 * 60 * 60_000;
pub const REFRESH_MS: i64 = 90 * 24 * 60 * 60_000;
/// How long the person has to answer the card, and a code to be traded once allowed.
pub const ASKING_MS: i64 = 5 * 60_000;
pub const CODE_MS: i64 = 5 * 60_000;
/// How long the refresh key a renewal replaced still renews: a retry after a lost answer comes within minutes.
pub const BEFORE_MS: i64 = 10 * 60_000;
/// Apps connected at once: the one used longest ago goes, past this.
pub const MAX_APPS: usize = 10;
/// The most keys the relay takes in one list (apps/relay/src/protocol.ts MAX_MCP_KEYS): a longer list is refused whole,
/// and the relay keeps the old one, so a Remove would not reach it. Never more are sent, the most lately used first.
pub const RELAY_MAX_KEYS: usize = 10;
/// The longest answer sent back through the relay; a tool's answer past it is said to be too long.
pub const MAX_ANSWER_CHARS: usize = 240 * 1024;
/// An app's last use is kept at most once a minute: a call is not a disk write.
pub const USED_SAVE_MS: i64 = 60_000;
const PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

pub const NEEDS_FROM_ANYWHERE: &str = "Turn on From anywhere under Your phone first: apps reach Locust through the same relay.";
pub const RELAY_UNREACHED: &str = "The relay could not be reached. Nothing was turned on; try again in a moment.";
pub const NOT_SAVED: &str = "The setting could not be saved. It may change back when Locust restarts.";
/// Native-only: revocation stopped authorization, but the old disk record may remain.
pub const REMOVAL_NOT_SAVED: &str = "This app is blocked for now, but its removal could not be saved. It may return when Locust restarts. Try Remove again.";
pub const TOO_LONG: &str = "That answer is too long to send through Locust\u{2019}s relay. Read it in Locust.";
pub const NOT_COMPLETED: &str = "Locust could not complete that request. Nothing was retried.";

/// The tools, as the bridge an app on this computer runs lists them: word for word, which a test checks against
/// `resources/locust-mcp-bridge.mjs`, so an app is never told something different from anywhere.
pub fn remote_mcp_tools() -> Value {
    let schema = |properties: Value, required: &[&str]| json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false});
    let name = json!({"type": "string", "minLength": 1, "maxLength": 200});
    let message = json!({"type": "string", "minLength": 1, "maxLength": 8000});
    let effort = json!({"type": "string", "minLength": 1, "maxLength": 40});
    let flag = json!({"type": "boolean"});
    let mode = json!({"type": "string", "enum": ["ask", "plan", "accept-edits", "approve-each", "auto"]});
    let folder = json!({"type": "string", "minLength": 1, "maxLength": 1000});
    let tools: [(&str, &str, Value, bool); 15] = [
        ("list_teammates", r#"List Locust teammates: id, name, role, the folder Locust has open (every turn works there; the person changes it in Locust), runtime, model, whether busy, and runs_in: the mode a turn started from here would use. Read only."#, schema(json!({}), &[]), true),
        ("start_conversation", r#"Ask a Locust teammate by name or id, or start a conversation with no teammate on an AI agent you name as runtime, from list_models with no teammate, as the person can in Locust's window. Ask mode (read only), unless the person has turned on "Use each teammate's own mode" in Locust; then the mode the teammate is set to there, or the mode you name: ask, plan, accept-edits, approve-each or auto (Auto only if Locust's Settings allow it). With that switch on you may also name a folder, a full path: one Locust knows, a folder inside one, or a worktree of one of their repositories; the turn works there instead of the open folder, and the conversation stays there. Any approval is answered by the person in Locust's window, never from here. Optionally a model and effort for this turn alone, from list_models; left out, the teammate's own, or with no teammate the account's default model. read_only true runs it in Ask whatever else is named. The reply says the mode and folder used. No automatic teammate handoffs. Shares remain visible in Locust. API/account usage and Locust monthly limits apply. Returns a conversation id; use read_reply to poll."#,
            schema(json!({"teammate": name, "runtime": effort, "message": message, "model": name, "effort": effort, "read_only": flag, "mode": mode, "folder": folder}), &["message"]), false),
        ("send_message", r#"Continue a conversation started by this server, or, while the person lets apps see their conversations, any of theirs, a teammate's or one with no teammate, with no automatic teammate handoffs: in the conversation's own mode and folder, unless you name others as start_conversation takes them. Optionally a model, effort and read_only for this turn, as start_conversation takes them. While it is working, the message is given to its running turn, which sees it at its next step without stopping (status steered), where its AI agent can take one; otherwise it waits and goes as the next turn once this one finishes (status queued, with its place in line). Give message_id, an id of your own, so a retried call is the same message, steered or queued once."#,
            schema(json!({"conversation_id": name, "message": message, "model": name, "effort": effort, "read_only": flag, "mode": mode, "folder": folder, "message_id": name}), &["conversation_id", "message"]), false),
        ("read_reply", r#"Read the newest finished answer, current activity while still working (including a wait for the person to approve an action in Locust), or Locust's own failure words. An answer that asks the person to choose also gives the question and its numbered options, for answer_question. Optionally wait_seconds, up to 20, to wait for the turn to finish first. Read only."#,
            schema(json!({"conversation_id": name, "wait_seconds": {"type": "integer", "minimum": 0, "maximum": 20}}), &["conversation_id"]), true),
        ("answer_question", r#"Answer the question a finished turn asked with choices (its card in Locust), by the option's number or label from read_reply: the next turn is sent exactly what pressing that option in Locust sends, in the conversation's own mode and folder. Approvals of an action are never answered from here."#,
            schema(json!({"conversation_id": name, "choice": {"oneOf": [{"type": "integer", "minimum": 1, "maximum": 4}, {"type": "string", "minLength": 1, "maxLength": 90}]}}), &["conversation_id", "choice"]), false),
        ("stop_turn", r#"Stop a turn started from here that is still working, by its conversation id. What it already changed stays, and the person can undo it in Locust. Never stops a turn the person started, unless they let apps see their conversations."#,
            schema(json!({"conversation_id": name}), &["conversation_id"]), false),
        ("list_conversations", r#"List the recent conversations in the folder Locust has open, the person's own too, newest first: id, teammate, title, who started it, AI agent, model, and state, including a turn stopped because its plan ran out or because Locust closed while it worked, which carry_on can pick up. Only while the person has turned on "Let apps see your conversations" in Locust. Read only."#, schema(json!({}), &[]), true),
        ("carry_on", r#"Carry a conversation whose turn stopped because its plan ran out, or its provider failed first, on to another AI agent and model from list_models, as that turn's card in Locust does: the new turn is told what was already done. A turn Locust closed under while it worked is carried on too, on its own agent or another. A finished turn moves to another agent with a message for its next turn; a message also follows the carry-on words of a stopped turn. It runs in the stopped turn's own mode, and only an Ask turn unless the person has turned on "Use each teammate's own mode" in Locust."#,
            schema(json!({"conversation_id": name, "runtime": name, "model": name, "message": message}), &["conversation_id", "runtime"]), false),
        ("read_usage", r#"What Locust last read of each AI agent's usage: how much of each window is used and when it resets, from that agent's newest run here and dated by it, and which agents are at their limit now. Read only."#, schema(json!({}), &[]), true),
        ("set_teammate_model", r#"Set the model, and optionally the effort, a teammate runs on from now on, from list_models: its agent, account and mode stay. Only while the person has turned on both "Let apps see your conversations" and "Use each teammate's own mode" in Locust."#,
            schema(json!({"teammate": name, "model": name, "effort": name}), &["teammate", "model"]), false),
        ("list_models", r#"List the models a teammate's AI agent offers in this Locust, with the efforts each takes, and the model and effort it runs on now. With no teammate, every AI agent this Locust can run and its models, for carry_on. Read only."#, schema(json!({"teammate": name}), &[]), true),
        ("list_background_runs", r#"List Claude turns running in the background. Read only; never starts or stops them."#, schema(json!({}), &[]), true),
        ("list_routines", r#"List Locust routines (saved multi-step workflows): each step's teammate and mode, the inputs a run asks for, whether it changes files, and whether run_routine can start it from here. Read only."#, schema(json!({}), &[]), true),
        ("run_routine", r#"Run a Locust routine by id or name, with values for its inputs. A routine that changes files runs only if the person has turned on "Use each teammate's own mode" in Locust; any approval is answered by the person in Locust's window, never from here. A routine that asks for a folder runs only from Locust. API/account usage and Locust monthly limits apply. Returns the routine id; poll routine_status."#,
            schema(json!({"routine": name, "values": {"type": "object", "additionalProperties": {"type": "string", "maxLength": 4000}, "maxProperties": 12}}), &["routine"]), false),
        ("routine_status", r#"The step a routine started by run_routine is on, a wait for the person in Locust, or, once it ends, its last answer. Read only."#, schema(json!({"routine": name}), &["routine"]), true),
    ];
    Value::Array(
        tools
            .into_iter()
            .map(|(name, description, input, reads)| {
                let mut tool = json!({"name": name, "description": description, "inputSchema": input});
                if reads {
                    tool["annotations"] = json!({"readOnlyHint": true});
                }
                tool
            })
            .collect(),
    )
}

/// What the relay passes on: an app's request, and what this computer sends back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskKind {
    Connect,
    Token,
    Call,
}
#[derive(Debug, Clone)]
pub struct RemoteMcpAsk {
    pub ask: String,
    pub kind: AskKind,
    pub body: String,
    pub auth: Option<String>,
}
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteMcpReply {
    pub status: u16,
    pub body: String,
}

/// An app with keys: what it called itself, where it sends the person back, and when.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteMcpApp {
    pub id: String,
    pub name: String,
    pub host: String,
    pub added: String,
    pub used: Option<String>,
}
/// A sign-in waiting on the person's card.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteMcpAsking {
    pub request: String,
    pub name: String,
    /// Where the app sends the person back, as a host: the app is who that is.
    pub host: String,
    /// Six digits the sign-in page shows too.
    pub match_digits: String,
    pub until: i64,
}
/// What Settings and the window's card are told.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteMcpState {
    pub enabled: bool,
    /// The address an app is given, while this and From anywhere are both on.
    pub address: Option<String>,
    pub apps: Vec<RemoteMcpApp>,
    /// Retry receipts for blocked apps. Never grants or public apps JSON.
    pub pending_removals: Vec<RemoteMcpApp>,
    pub asking: Vec<RemoteMcpAsking>,
    pub message: Option<String>,
}

impl RemoteMcpState {
    /// `RemoteMcpState` as the renderer reads it (shared/remote-mcp.ts).
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("enabled".into(), json!(self.enabled));
        if let Some(address) = &self.address {
            out.insert("address".into(), json!(address));
        }
        out.insert(
            "apps".into(),
            Value::Array(
                self.apps
                    .iter()
                    .map(|app| {
                        let mut one = json!({"id": app.id, "name": app.name, "host": app.host, "added": app.added});
                        if let Some(used) = &app.used {
                            one["used"] = json!(used);
                        }
                        one
                    })
                    .collect(),
            ),
        );
        out.insert(
            "asking".into(),
            Value::Array(self.asking.iter().map(|a| json!({"request": a.request, "name": a.name, "host": a.host, "match": a.match_digits, "until": a.until})).collect()),
        );
        if let Some(message) = &self.message {
            out.insert("message".into(), json!(message));
        }
        Value::Object(out)
    }
}

pub const OTHER_LOCUST: &str = "Another Locust already answers here";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpOpening {
    Accepted,
    Unreachable,
    Occupied,
}

/// The relay, behind a trait: tests bring a fake, and the real transport comes later (see [`StubMcpRelay`]).
pub trait McpRelay: Send + Sync {
    /// Where apps connect, while From anywhere is on: `None` otherwise.
    fn address(&self) -> Option<String>;
    /// The relay is told it may take apps, or no longer. `false` when it could not be reached.
    fn open(&self, on: bool) -> bool;
    /// The live relay can refuse because someone already holds the room.
    fn opening(&self, on: bool) -> McpOpening {
        if self.open(on) { McpOpening::Accepted } else { McpOpening::Unreachable }
    }
    /// The relay can refuse the authenticated PC connection, before it accepts MCP commands.
    fn occupied(&self) -> bool { false }
    /// The relay is told the apps' live keys, by hash, with when each runs out (30 Nov 2026, Electron's `share`): it
    /// answers an app's hello for these only while this computer is off, so Remove, a renewal or Off ends that at once.
    /// `keys` is `[{"h": <hash>, "until": <ms>}]`. Never blocks the caller on the relay.
    fn share(&self, _keys: Value) {}
}

/// The live relay transport is not here yet: Apple's NSURLSession transport (the chat-apps lane) is not in
/// `core/Cargo.toml`, and `ureq` has no TLS. With this, From anywhere is never on, so nothing can be turned on.
pub struct StubMcpRelay;
impl McpRelay for StubMcpRelay {
    fn address(&self) -> Option<String> {
        None
    }
    fn open(&self, _on: bool) -> bool {
        false
    }
}

/// Locust's tool calls, as an app on this computer makes them (the door's engine).
pub trait McpTools: Send + Sync {
    fn call(&self, name: &str, arguments: &Value) -> Result<ToolResult, String>;
    fn call_cancellable(&self, name: &str, arguments: &Value, keep_waiting: &dyn Fn() -> bool) -> Result<ToolResult, String> {
        if !keep_waiting() { return Err(NOT_COMPLETED.into()); }
        self.call(name, arguments)
    }
}

/// The door's own tools (`door::tools_from_anywhere`), or any function that answers a call as they do.
impl<F> McpTools for F
where
    F: Fn(&str, &Value) -> ToolResult + Send + Sync,
{
    fn call(&self, name: &str, arguments: &Value) -> Result<ToolResult, String> {
        Ok(self(name, arguments))
    }
}

type Now = Arc<dyn Fn() -> i64 + Send + Sync>;

pub struct Options {
    pub file: PathBuf,
    pub relay: Arc<dyn McpRelay>,
    pub tools: Arc<dyn McpTools>,
    /// Why apps may not use this Locust from anywhere (a company's rule), when they may not.
    pub refusal: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    /// Told whenever what Settings and the card show changed.
    pub changed: Arc<dyn Fn(&RemoteMcpState) + Send + Sync>,
    /// An app asks to connect: said where the person may be, besides the card.
    pub asked: Arc<dyn Fn(&str) + Send + Sync>,
    pub now: Now,
    pub version: String,
    /// How long a sign-in card waits for the person (ASKING_MS; shorter in tests).
    pub asking_wait: Duration,
    /// Which computer this is, as an app is told it (`computer_label`): with Locust on two computers, each is a
    /// connector of its own (remote-mcp.ts:146 on Electron main, 3dd0bca). None says nothing of it.
    pub computer: Arc<dyn Fn() -> Option<String> + Send + Sync>,
}

impl Options {
    pub fn new(file: PathBuf, relay: Arc<dyn McpRelay>, tools: Arc<dyn McpTools>) -> Self {
        Self {
            file,
            relay,
            tools,
            refusal: Arc::new(|| None),
            changed: Arc::new(|_| {}),
            asked: Arc::new(|_| {}),
            now: Arc::new(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)),
            version: crate::build_info::version().into(),
            asking_wait: Duration::from_millis(ASKING_MS as u64),
            // index.ts:10744 on Electron main: computerLabel(hostname(), process.platform).
            computer: Arc::new(|| Some(computer_label(&crate::build_info::host_name().unwrap_or_default(), this_platform()))),
        }
    }
}

/// This computer's kind in Node's words (process.platform), for `computer_label`.
fn this_platform() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    }
}

/// The computer's name as its owner knows it: the host name without its network domain, and Mac, Windows or Linux
/// (remote-mcp.ts:119-124 `computerLabel` on Electron main, 3dd0bca).
pub fn computer_label(host: &str, platform: &str) -> String {
    let bare = crate::invariants::regex(r"(?i)\.(local|lan|home|localdomain)$").replace(host, "");
    let name: String = bare.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '\'' | '-')).collect();
    let name: String = name.trim().chars().take(60).collect();
    let kind = match platform {
        "darwin" => Some("Mac"),
        "win32" => Some("Windows"),
        "linux" => Some("Linux"),
        _ => None,
    };
    match (name.is_empty(), kind) {
        (true, None) => "this computer".into(),
        (true, Some(kind)) => format!("this {kind}"),
        (false, None) => name,
        (false, Some(kind)) => format!("{name} ({kind})"),
    }
}

/// What an app is told of the computer it reached (remote-mcp.ts:114-116 `onComputer`).
fn on_computer(computer: &str) -> String {
    format!(
        "This is Locust on {computer}. Its teammates work in folders on that computer only. When the person has Locust on more \
         than one computer, each is a connector of its own: use the one on the computer they name, and say which one you used."
    )
}

#[derive(Debug, Clone)]
struct Grant {
    id: String,
    name: String,
    client_id: String,
    host: String,
    added: i64,
    used: Option<i64>,
    access: String,
    access_until: i64,
    refresh: String,
    refresh_until: i64,
    /// The refresh key this one replaced, by hash: it still renews until the app uses what it was given, so a renewal
    /// whose answer was lost on the way (a frozen Locust, the relay's wait run out) does not cost the app its sign-in.
    before: Option<String>,
    /// When `before` stops renewing: BEFORE_MS after the renewal that replaced it, never stretched by a retry.
    before_until: Option<i64>,
}
impl Grant {
    fn to_json(&self) -> Value {
        let mut one = json!({"id": self.id, "name": self.name, "clientId": self.client_id, "host": self.host, "added": self.added});
        if let Some(used) = self.used {
            one["used"] = json!(used);
        }
        one["access"] = json!(self.access);
        one["accessUntil"] = json!(self.access_until);
        one["refresh"] = json!(self.refresh);
        one["refreshUntil"] = json!(self.refresh_until);
        if let Some(before) = &self.before {
            one["before"] = json!(before);
        }
        if let Some(until) = self.before_until {
            one["beforeUntil"] = json!(until);
        }
        one
    }
    fn from_json(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        let number = |key: &str| value.get(key).and_then(Value::as_f64).map(|n| n as i64);
        Some(Self {
            id: text("id")?,
            name: text("name").unwrap_or_default(),
            client_id: text("clientId").unwrap_or_default(),
            host: text("host").unwrap_or_default(),
            added: number("added").unwrap_or(0),
            used: number("used"),
            access: text("access")?,
            access_until: number("accessUntil").unwrap_or(0),
            refresh: text("refresh")?,
            refresh_until: number("refreshUntil").unwrap_or(0),
            before: text("before"),
            before_until: number("beforeUntil"),
        })
    }
}

struct Code {
    hash: String,
    client_id: String,
    redirect: String,
    challenge: String,
    name: String,
    host: String,
    until: i64,
}

type Decision = Arc<(Mutex<Option<bool>>, Condvar)>;
struct Asking {
    request: String,
    name: String,
    host: String,
    match_digits: String,
    until: i64,
    decision: Decision,
}

struct Inner {
    enabled: bool,
    occupied: bool,
    grants: Vec<Grant>,
    pending_removals: Vec<RemoteMcpApp>,
    message: Option<String>,
    codes: Vec<Code>,
    asking: Vec<Asking>,
    /// When an app's last use is next written down.
    used_due: Option<i64>,
}

/// Where an app sends the person back, as the card names it: the host, never a whole address.
pub fn host_of(redirect: &str) -> String {
    match url::Url::parse(redirect) {
        Ok(url) if url.scheme() == "http" => "an app on the computer it was started on".into(),
        Ok(url) => {
            let host = url.host_str().unwrap_or("");
            match url.port() {
                Some(port) => format!("{host}:{port}"),
                None => host.to_owned(),
            }
        }
        Err(_) => "an address it did not make clear".into(),
    }
}

fn same_hash(one: &str, other: &str) -> bool {
    one.len() == other.len() && one.bytes().zip(other.bytes()).fold(0u8, |diff, (a, b)| diff | (a ^ b)) == 0
}
fn reply(status: u16, body: Value) -> RemoteMcpReply {
    RemoteMcpReply { status, body: body.to_string() }
}
fn oauth_error(error: &str, words: &str) -> RemoteMcpReply {
    reply(400, json!({"error": error, "error_description": words}))
}
fn rpc_error(id: Option<&Value>, code: i64, words: &str) -> RemoteMcpReply {
    reply(200, json!({"jsonrpc": "2.0", "id": id.cloned().unwrap_or(Value::Null), "error": {"code": code, "message": words}}))
}
fn mcp_text(text: &str, is_error: bool) -> Value {
    ToolResult { text: text.into(), is_error, structured: None }.to_json()
}
fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}
fn is_key(text: &str) -> bool {
    text.len() == 43 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
fn is_verifier(text: &str) -> bool {
    (43..=128).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-'))
}

pub struct RemoteMcp {
    options: Options,
    inner: Mutex<Inner>,
    // Do not send an old enabled snapshot after a newer settings change.
    relay_transition: Mutex<()>,
    /// Serializes grant decisions and durable snapshots, not waiting for a person or tool.
    grant_changes: Mutex<()>,
    #[cfg(test)]
    before_keys_write: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    #[cfg(test)]
    before_remove_write: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Writes to the file one at a time, in order.
    writing: Mutex<()>,
}

impl RemoteMcp {
    pub fn new(options: Options) -> Self {
        Self {
            options,
            inner: Mutex::new(Inner { enabled: false, occupied: false, grants: Vec::new(), pending_removals: Vec::new(), message: None, codes: Vec::new(), asking: Vec::new(), used_due: None }),
            relay_transition: Mutex::new(()),
            grant_changes: Mutex::new(()),
            #[cfg(test)]
            before_keys_write: Mutex::new(None),
            #[cfg(test)]
            before_remove_write: Mutex::new(None),
            writing: Mutex::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
    fn now(&self) -> i64 {
        (self.options.now)()
    }

    fn occupied(&self, inner: &Inner) -> bool {
        inner.occupied || self.options.relay.occupied()
    }

    fn state_of(&self, inner: &Inner) -> RemoteMcpState {
        let occupied = self.occupied(inner);
        let enabled = inner.enabled && !occupied;
        let address = self.options.relay.address();
        let now = self.now();
        RemoteMcpState {
            enabled,
            address: if enabled { address } else { None },
            apps: inner
                .grants
                .iter()
                .map(|g| RemoteMcpApp { id: g.id.clone(), name: g.name.clone(), host: g.host.clone(), added: iso_millis(g.added), used: g.used.map(iso_millis) })
                .collect(),
            pending_removals: inner.pending_removals.clone(),
            asking: inner
                .asking
                .iter()
                .filter(|a| !occupied && a.until > now)
                .map(|a| RemoteMcpAsking { request: a.request.clone(), name: a.name.clone(), host: a.host.clone(), match_digits: a.match_digits.clone(), until: a.until })
                .collect(),
            message: if !inner.pending_removals.is_empty() { Some(REMOVAL_NOT_SAVED.into()) }
                else if occupied { Some(OTHER_LOCUST.into()) } else { inner.message.clone() },
        }
    }
    /// What the settings are now, without the due write: the window reads them through `look`.
    pub(crate) fn settings(&self) -> RemoteMcpState {
        let inner = self.lock();
        self.state_of(&inner)
    }
    /// Never called with the lock held: a listener may ask for the state.
    fn tell(&self) {
        let state = self.settings();
        (self.options.changed)(&state);
    }

    fn write(&self, enabled: bool, grants: &[Grant]) -> Result<(), String> {
        let _one_at_a_time = self.writing.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(parent) = self.options.file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let text = json!({"v": 1, "enabled": enabled, "grants": grants.iter().map(Grant::to_json).collect::<Vec<_>>()}).to_string();
        let temp = PathBuf::from(format!("{}.tmp", self.options.file.display()));
        {
            use std::io::Write;
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(&temp).map_err(|e| e.to_string())?;
            file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&temp, &self.options.file).map_err(|e| e.to_string())
    }
    fn persist(&self) -> Result<(), String> {
        let (enabled, grants) = {
            let mut inner = self.lock();
            inner.used_due = None;
            (inner.enabled, inner.grants.clone())
        };
        self.write(enabled, &grants)?;
        {
            let mut inner = self.lock();
            inner.pending_removals.clear();
            if inner.message.as_deref() == Some(NOT_SAVED) { inner.message = None; }
        }
        Ok(())
    }

    /// A card the person answers: Allow makes a code the app trades for keys; Deny, or no answer, makes none.
    fn connect(&self, body: &str, accepting: &dyn Fn() -> bool) -> RemoteMcpReply {
        let Ok(Value::Object(asked)) = serde_json::from_str::<Value>(body) else { return reply(400, json!({"error": "bad-ask"})) };
        let text = |key: &str| asked.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
        let client_id = text("client_id");
        let redirect = text("redirect");
        let challenge = text("challenge");
        let digits = text("match");
        let digits = if digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit()) { digits } else { String::new() };
        let shown_name = match asked.get("client").and_then(Value::as_str) {
            Some(name) if !name.trim().is_empty() => name.chars().take(80).collect::<String>(),
            _ => "An app".to_owned(),
        };
        let enabled = self.lock().enabled;
        if !enabled || (self.options.refusal)().is_some() || client_id.is_empty() || redirect.is_empty() || !is_key(&challenge) || digits.is_empty() {
            return reply(403, json!({"error": "denied"}));
        }
        let Ok(request) = random_base64url(12) else { return reply(500, json!({"error": "server_error"})) };
        let decision: Decision = Arc::new((Mutex::new(None), Condvar::new()));
        {
            let mut inner = self.lock();
            // The phone closes admission before draining this same lock. A queued worker cannot
            // register a new card after the drain, even if it has not entered this function yet.
            if !accepting() || !inner.enabled {
                return reply(403, json!({"error": "denied"}));
            }
            let until = self.now() + ASKING_MS;
            inner.asking.push(Asking { request: request.clone(), name: shown_name.clone(), host: host_of(&redirect), match_digits: digits, until, decision: decision.clone() });
        }
        self.tell();
        (self.options.asked)(&shown_name);
        let allowed = {
            let (answer, bell) = &*decision;
            let guard = answer.lock().unwrap_or_else(|p| p.into_inner());
            let (guard, _timeout) = bell.wait_timeout_while(guard, self.options.asking_wait, |answer| answer.is_none()).unwrap_or_else(|p| p.into_inner());
            *guard
        };
        let Some(allowed) = allowed else {
            // No answer: the card goes, and no code is made.
            let was_there = {
                let mut inner = self.lock();
                let before = inner.asking.len();
                inner.asking.retain(|a| a.request != request);
                before != inner.asking.len()
            };
            if was_there {
                self.tell();
            }
            return reply(403, json!({"error": "denied"}));
        };
        if !allowed || { let inner = self.lock(); !inner.enabled || self.occupied(&inner) } {
            return reply(403, json!({"error": "denied"}));
        }
        let Ok(code) = random_base64url(32) else { return reply(500, json!({"error": "server_error"})) };
        let mut inner = self.lock();
        if !accepting() || !inner.enabled {
            return reply(403, json!({"error": "denied"}));
        }
        let until = self.now() + CODE_MS;
        inner.codes.push(Code { hash: sha256_base64url(&code), client_id, redirect: redirect.clone(), challenge, name: shown_name, host: host_of(&redirect), until });
        drop(inner);
        reply(200, json!({"code": code}))
    }

    /// Keys for an app: its access and refresh keys made, only their hashes kept, the oldest-used app gone past MAX_APPS.
    fn keys(&self, mut grant: Grant) -> RemoteMcpReply {
        let (Ok(access), Ok(refresh)) = (random_base64url(32), random_base64url(32)) else { return reply(500, json!({"error": "server_error"})) };
        let now = self.now();
        grant.access = sha256_base64url(&access);
        grant.access_until = now + ACCESS_MS;
        grant.refresh = sha256_base64url(&refresh);
        grant.refresh_until = now + REFRESH_MS;
        let (enabled, next) = {
            let inner = self.lock();
            let mut others: Vec<&Grant> = inner.grants.iter().filter(|one| one.id != grant.id).collect();
            // Past MAX_APPS, the app used longest ago goes.
            others.sort_by_key(|one| std::cmp::Reverse(one.used.unwrap_or(one.added)));
            let kept: Vec<&str> = others.iter().take(MAX_APPS - 1).map(|one| one.id.as_str()).collect();
            let mut next: Vec<Grant> = inner.grants.iter().filter(|one| kept.contains(&one.id.as_str())).cloned().collect();
            next.push(grant);
            (inner.enabled, next)
        };
        #[cfg(test)]
        if let Some(hold) = self.before_keys_write.lock().unwrap().take() { hold(); }
        if self.write(enabled, &next).is_err() {
            // Keys the computer could not keep are keys it must not give.
            return reply(500, json!({"error": "server_error"}));
        }
        {
            let mut inner = self.lock();
            inner.grants = next;
            inner.pending_removals.clear();
            if inner.message.as_deref() == Some(NOT_SAVED) { inner.message = None; }
            inner.used_due = None;
        }
        self.share_keys();
        reply(200, json!({"access_token": access, "token_type": "Bearer", "expires_in": ACCESS_MS / 1000, "refresh_token": refresh, "scope": "locust"}))
    }

    /// RFC 6749 with PKCE: a code for keys, once; or a refresh key for new keys, the old ones gone.
    fn token(&self, body: &str) -> RemoteMcpReply {
        let changes = self.grant_changes.lock().unwrap_or_else(|p| p.into_inner());
        let answer = self.token_locked(body);
        drop(changes);
        if answer.status == 200 { self.tell(); }
        answer
    }

    fn token_locked(&self, body: &str) -> RemoteMcpReply {
        if !self.lock().enabled || (self.options.refusal)().is_some() {
            return oauth_error("invalid_grant", "This Locust no longer takes apps from anywhere.");
        }
        let fields: Vec<(String, String)> = if body.trim_start().starts_with('{') {
            match serde_json::from_str::<Value>(body) {
                Ok(Value::Object(map)) => map.into_iter().map(|(k, v)| (k, v.as_str().map_or_else(|| v.to_string(), str::to_owned))).collect(),
                _ => return oauth_error("invalid_request", "The request could not be read."),
            }
        } else {
            url::form_urlencoded::parse(body.as_bytes()).into_owned().collect()
        };
        let field = |key: &str| fields.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        let now = self.now();
        match field("grant_type") {
            Some("authorization_code") => {
                let presented = sha256_base64url(field("code").unwrap_or(""));
                let found = {
                    let mut inner = self.lock();
                    let at = inner.codes.iter().position(|one| same_hash(&one.hash, &presented));
                    // Good once, right or wrong: a code tried is gone.
                    at.map(|at| inner.codes.remove(at))
                };
                let Some(found) = found else { return oauth_error("invalid_grant", "That code is not one this Locust made, or it was used already.") };
                let verifier = field("code_verifier").unwrap_or("");
                if found.until <= now {
                    return oauth_error("invalid_grant", "That code ran out. Connect again from the app.");
                }
                if field("client_id") != Some(found.client_id.as_str()) || field("redirect_uri").unwrap_or(&found.redirect) != found.redirect {
                    return oauth_error("invalid_grant", "That code was made for another app.");
                }
                if !is_verifier(verifier) || !same_hash(&sha256_base64url(verifier), &found.challenge) {
                    return oauth_error("invalid_grant", "The app could not prove it started this sign-in.");
                }
                let Ok(id) = random_base64url(9) else { return reply(500, json!({"error": "server_error"})) };
                self.keys(Grant { id, name: found.name, client_id: found.client_id, host: found.host, added: now, used: None, access: String::new(), access_until: 0, refresh: String::new(), refresh_until: 0, before: None, before_until: None })
            }
            Some("refresh_token") => {
                let presented = sha256_base64url(field("refresh_token").unwrap_or(""));
                // The current key, or the one it replaced while the app has not yet used what replaced it.
                let grant = {
                    let inner = self.lock();
                    inner.grants.iter().find(|one| same_hash(&one.refresh, &presented)).or_else(|| inner.grants.iter().find(|one| one.before_until.is_some_and(|until| until > now) && one.before.as_deref().is_some_and(|before| same_hash(before, &presented)))).cloned()
                };
                let Some(grant) = grant.filter(|one| one.refresh_until > now) else {
                    return oauth_error("invalid_grant", "That refresh key is not one this Locust holds. Connect again from the app.");
                };
                if field("client_id").is_some_and(|given| given != grant.client_id) {
                    return oauth_error("invalid_grant", "That refresh key was made for another app.");
                }
                // A renewal with the replaced key keeps that key's first deadline: retrying never stretches it.
                let again = grant.before.as_deref().is_some_and(|before| same_hash(before, &presented));
                let before_until = if again { grant.before_until } else { Some(now + BEFORE_MS) };
                self.keys(Grant { used: Some(now), before: Some(presented), before_until, ..grant })
            }
            _ => reply(400, json!({"error": "unsupported_grant_type"})),
        }
    }

    /// The app's last use, kept at most once a minute: a call is not a disk write ([`RemoteMcp::tick`] writes it).
    fn note_use(&self, id: &str) {
        let _changes = self.grant_changes.lock().unwrap_or_else(|p| p.into_inner());
        let at = self.now();
        let mut inner = self.lock();
        for one in inner.grants.iter_mut().filter(|one| one.id == id) {
            one.used = Some(at);
            // The app has what the last renewal gave it: the refresh key that renewal replaced renews nothing any more.
            one.before = None;
            one.before_until = None;
        }
        if inner.used_due.is_none() {
            inner.used_due = Some(at + USED_SAVE_MS);
        }
    }
    /// The window's look, every poll: writes an app's last use once it is a minute old (`tick`), then says the settings.
    /// One call, so a window cannot read the settings and forget the write.
    pub fn look(&self) -> RemoteMcpState {
        self.tick();
        self.settings()
    }

    /// Called now and then by whoever owns this: writes an app's last use once it is a minute old, and tells the window.
    pub fn tick(&self) {
        let changes = self.grant_changes.lock().unwrap_or_else(|p| p.into_inner());
        let due = { self.lock().used_due.is_some_and(|due| due <= self.now()) };
        if due { let _ = self.persist(); }
        drop(changes);
        if due { self.tell(); }
    }

    fn rpc(&self, id: Option<&Value>, result: Value) -> RemoteMcpReply {
        let id = id.cloned().unwrap_or(Value::Null);
        let text = json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string();
        if utf16_len(&text) <= MAX_ANSWER_CHARS {
            return RemoteMcpReply { status: 200, body: text };
        }
        reply(200, json!({"jsonrpc": "2.0", "id": id, "result": mcp_text(TOO_LONG, true)}))
    }

    /// One MCP request, with the key it came with. JSON-RPC, one at a time, answered as JSON.
    fn call(&self, auth: Option<&str>, body: &str, keep_waiting: &dyn Fn() -> bool) -> RemoteMcpReply {
        let presented = auth.filter(|key| is_key(key)).map(sha256_base64url);
        let now = self.now();
        let grant = presented.and_then(|presented| self.lock().grants.iter().find(|one| same_hash(&one.access, &presented)).cloned());
        let enabled = self.lock().enabled;
        let Some(grant) = grant.filter(|one| enabled && (self.options.refusal)().is_none() && one.access_until > now) else {
            return reply(401, json!({"error": "invalid_token"}));
        };
        let request = match serde_json::from_str::<Value>(body) {
            Ok(Value::Object(map)) => map,
            Ok(_) => return rpc_error(None, -32600, "Send one JSON-RPC request at a time."),
            Err(_) => return rpc_error(None, -32700, "The request is not JSON."),
        };
        self.note_use(&grant.id);
        let id = request.get("id");
        let method = request.get("method").and_then(Value::as_str);
        let Some(method) = method.filter(|_| request.get("jsonrpc") == Some(&json!("2.0"))) else { return rpc_error(id, -32600, "Invalid request.") };
        // A notification is answered with nothing.
        if id.is_none() {
            return RemoteMcpReply { status: 202, body: String::new() };
        }
        let empty = Map::new();
        let params = request.get("params").and_then(Value::as_object).unwrap_or(&empty);
        match method {
            "initialize" => {
                let asked = PROTOCOLS.iter().find(|one| params.get("protocolVersion").and_then(Value::as_str) == Some(**one)).unwrap_or(&PROTOCOLS[0]);
                // Which computer it reached, in its title and its instructions (remote-mcp.ts:299-300). The title keeps this
                // app's own "Locust Native (preview)" name (the_remote_hello_names_the_native_preview_machine_and_build).
                match (self.options.computer)() {
                    Some(computer) => self.rpc(id, json!({"protocolVersion": asked, "capabilities": {"tools": {}}, "serverInfo": crate::build_info::mcp_server_info_on("locust", &self.options.version, &computer), "instructions": on_computer(&computer)})),
                    None => self.rpc(id, json!({"protocolVersion": asked, "capabilities": {"tools": {}}, "serverInfo": crate::build_info::mcp_server_info("locust", &self.options.version)})),
                }
            }
            "ping" => self.rpc(id, json!({})),
            // Every tool says which computer it reaches (remote-mcp.ts:308), so two computers' tools can be told apart.
            "tools/list" => {
                let mut tools = remote_mcp_tools();
                if let Some(computer) = (self.options.computer)()
                    && let Some(all) = tools.as_array_mut()
                {
                    for tool in all {
                        let said = tool["description"].as_str().unwrap_or_default().to_owned();
                        tool["description"] = json!(format!("{said} (Locust on {computer}.)"));
                    }
                }
                self.rpc(id, json!({"tools": tools}))
            }
            "tools/call" => {
                let tools = remote_mcp_tools();
                let wanted = params.get("name").and_then(Value::as_str);
                let Some(tool) = tools.as_array().and_then(|all| all.iter().find(|one| one["name"].as_str() == wanted && wanted.is_some())) else {
                    return rpc_error(id, -32602, "Unknown Locust tool.");
                };
                let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                // The list offers no cloud from here, and a cloud chat is work on the person's own account.
                if tool["name"] == "start_conversation" && !arguments["cloud"].is_null() && arguments["cloud"] != false {
                    return self.rpc(id, mcp_text("Starting a Claude cloud chat is not offered from here. Nothing was started.", true));
                }
                let result = match self.options.tools.call_cancellable(tool["name"].as_str().unwrap_or(""), &arguments, keep_waiting) {
                    Ok(result) => result.to_json(),
                    Err(_) => mcp_text(NOT_COMPLETED, true),
                };
                self.rpc(id, result)
            }
            _ => rpc_error(id, -32601, "Method not found."),
        }
    }

    /// The saved state, read when Locust starts; an expired app is not kept.
    pub fn load(&self) -> RemoteMcpState {
        let _changes = self.grant_changes.lock().unwrap_or_else(|p| p.into_inner());
        if let Ok(text) = std::fs::read_to_string(&self.options.file)
            && let Ok(read) = serde_json::from_str::<Value>(&text)
        {
            let now = self.now();
            let grants: Vec<Grant> = read["grants"].as_array().map(|all| all.iter().filter_map(Grant::from_json).filter(|g| g.refresh_until > now).collect()).unwrap_or_default();
            let mut inner = self.lock();
            inner.enabled = read["enabled"] == json!(true) && (self.options.refusal)().is_none();
            // Reloading this owner cannot revive a failed revocation.
            inner.grants = grants.into_iter().filter(|g| !inner.pending_removals.iter().any(|app| app.id == g.id)).collect();
        }
        self.settings()
    }

    /// The relay is told again, as the PC connects: it answers apps only while this says so.
    pub fn sync(&self) {
        let transition = self.relay_transition.lock().unwrap_or_else(|p| p.into_inner());
        let (enabled, locally_occupied) = {
            let inner = self.lock();
            (inner.enabled, inner.occupied)
        };
        // Off on the refused app must not send Off to the answering app.
        if !enabled && locally_occupied {
            return;
        }
        let answer = self.options.relay.opening(enabled);
        let (changed, waiting) = {
            let mut inner = self.lock();
            let before = inner.occupied;
            let mut waiting = Vec::new();
            match answer {
                McpOpening::Occupied => {
                    inner.occupied = enabled;
                    inner.codes.clear();
                    waiting.extend(inner.asking.drain(..).map(|a| a.decision));
                }
                McpOpening::Accepted => inner.occupied = false,
                McpOpening::Unreachable => {}
            }
            (before != inner.occupied, waiting)
        };
        for decision in waiting {
            settle(&decision, false);
        }
        if answer == McpOpening::Accepted {
            let _changes = self.grant_changes.lock().unwrap_or_else(|p| p.into_inner());
            self.share_keys();
        }
        drop(transition);
        if changed {
            self.tell();
        }
    }

    /// The relay's list of live keys: told after every change, and on every line to it (`sync`).
    fn share_keys(&self) {
        let now = self.now();
        let keys: Vec<Value> = {
            let inner = self.lock();
            if self.occupied(&inner) {
                return; // Never replace the answering Locust's hello keys.
            }
            if !inner.enabled {
                Vec::new()
            } else {
                let mut live: Vec<&Grant> = inner.grants.iter().filter(|g| g.access_until > now).collect();
                live.sort_by_key(|g| std::cmp::Reverse(g.used.unwrap_or(g.added)));
                live.into_iter().take(RELAY_MAX_KEYS).map(|g| json!({"h": g.access, "until": g.access_until})).collect()
            }
        };
        self.options.relay.share(Value::Array(keys));
    }

    pub fn set_enabled(&self, next: &Value) -> RemoteMcpState {
        let transition = self.relay_transition.lock().unwrap_or_else(|p| p.into_inner());
        self.lock().message = None;
        let Some(next) = next.as_bool() else { return self.settings() };
        if next {
            if let Some(refused) = (self.options.refusal)() {
                self.lock().message = Some(refused);
                return self.settings();
            }
            if self.options.relay.occupied() {
                return self.settings();
            }
            if self.options.relay.address().is_none() {
                self.lock().message = Some(NEEDS_FROM_ANYWHERE.into());
                return self.settings();
            }
            match self.options.relay.opening(true) {
                McpOpening::Occupied => {
                    self.lock().occupied = true;
                    return self.settings();
                }
                McpOpening::Unreachable => {
                    self.lock().message = Some(RELAY_UNREACHED.into());
                    return self.settings();
                }
                McpOpening::Accepted => {
                    let _changes = self.grant_changes.lock().unwrap_or_else(|p| p.into_inner());
                    {
                        let mut inner = self.lock();
                        inner.occupied = false;
                        inner.enabled = true;
                    }
                    if self.persist().is_err() { self.lock().message = Some(NOT_SAVED.into()); }
                    self.share_keys();
                }
            }
        } else {
            // Off takes every app's keys away. Keep decision/write together, but
            // do not hold the grant gate over the relay's request/answer.
            let changes = self.grant_changes.lock().unwrap_or_else(|p| p.into_inner());
            let waiting: Vec<Decision> = {
                let mut inner = self.lock();
                let waiting = inner.asking.drain(..).map(|a| a.decision).collect();
                inner.codes.clear();
                inner.enabled = false;
                inner.grants.clear();
                waiting
            };
            for decision in waiting {
                settle(&decision, false);
            }
            self.share_keys();
            if self.persist().is_err() { self.lock().message = Some(NOT_SAVED.into()); }
            drop(changes);
            if !self.occupied(&self.lock()) {
                self.options.relay.open(false);
            }
        }
        drop(transition);
        self.tell();
        self.settings()
    }

    pub fn remove(&self, id: &str) -> RemoteMcpState {
        let changes = self.grant_changes.lock().unwrap_or_else(|p| p.into_inner());
        {
            let mut inner = self.lock();
            if let Some(at) = inner.grants.iter().position(|grant| grant.id == id) {
                let grant = inner.grants.remove(at);
                inner.pending_removals.push(RemoteMcpApp { id: grant.id, name: grant.name, host: grant.host,
                    added: iso_millis(grant.added), used: grant.used.map(iso_millis) });
            }
        }
        // Even a failed write must not leave the relay answering with the revoked app's keys.
        self.share_keys();
        #[cfg(test)]
        if let Some(hold) = self.before_remove_write.lock().unwrap().take() { hold(); }
        let _ = self.persist(); // On failure the retry receipt stays, never a live grant.
        drop(changes);
        self.tell();
        self.settings()
    }

    /// The person's answer to a card.
    pub fn answer_sign_in(&self, request: &str, allow: bool) -> RemoteMcpState {
        let one = {
            let mut inner = self.lock();
            let enabled = inner.enabled && !self.occupied(&inner);
            inner.asking.iter().position(|a| a.request == request).map(|at| (inner.asking.remove(at).decision, enabled))
        };
        if let Some((decision, enabled)) = one {
            settle(&decision, allow && enabled);
            self.tell();
        }
        self.settings()
    }

    /// An app's request the relay passed on. A connect waits here for the person's answer on the card.
    pub fn answer(&self, asked: &RemoteMcpAsk) -> RemoteMcpReply {
        self.answer_connection(asked, &|| true)
    }

    /// A phone session may stop admitting cards while an existing request is on its way here.
    pub fn answer_connection(&self, asked: &RemoteMcpAsk, accepting: &dyn Fn() -> bool) -> RemoteMcpReply {
        // Connect retains its existing explicit 403 denial/card rules.
        if asked.kind != AskKind::Connect && !accepting() { return reply(503, json!({"error": "pc-offline"})); }
        if self.occupied(&self.lock()) {
            return reply(503, json!({"error": "mcp-already-open"}));
        }
        match asked.kind {
            AskKind::Connect => self.connect(&asked.body, accepting),
            AskKind::Token => self.token(&asked.body),
            AskKind::Call => self.call(asked.auth.as_deref(), &asked.body, accepting),
        }
    }

    pub fn dispose(&self) {
        let waiting: Vec<Decision> = self.lock().asking.drain(..).map(|a| a.decision).collect();
        for decision in waiting {
            settle(&decision, false);
        }
    }
}

fn settle(decision: &Decision, allowed: bool) {
    let (answer, bell) = &**decision;
    let mut guard = answer.lock().unwrap_or_else(|p| p.into_inner());
    if guard.is_none() {
        *guard = Some(allowed);
    }
    bell.notify_all();
}

#[cfg(test)]
#[path = "remote_mcp_tests.rs"]
mod tests;
