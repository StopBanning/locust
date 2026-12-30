//! opencode-serve-run.ts: authenticated owned loopback server, SSE, permissions and EOF recovery.
use super::{
    Event, Runtime, Turn,
    held_text::HeldText,
    opencode_events::Normalizer,
    process::{Process, copy_command},
};
use crate::approval::Mode;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{self, BufRead, BufReader, Read},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};
/// Effort words OpenCode accepts as `--variant` / request `variant` (`OPENCODE_EFFORT_VARIANTS` in commands.ts).
pub const EFFORT_VARIANTS: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh", "max"];

/// Validate an OpenCode effort word before sending it as `variant`: OpenCode silently ignores unknown names, so
/// anything outside `EFFORT_VARIANTS` is refused rather than shown as applied.
pub fn validate_effort(effort: &str) -> io::Result<&str> {
    if !EFFORT_VARIANTS.contains(&effort) {
        return Err(err(format!("OpenCode takes no effort level called \"{effort}\"")));
    }
    Ok(effort)
}

fn err(s: impl ToString) -> io::Error {
    io::Error::other(s.to_string())
}
pub fn encoded(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
pub(crate) fn base64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for b in bytes.chunks(3) {
        let n = ((b[0] as u32) << 16)
            | ((b.get(1).copied().unwrap_or(0) as u32) << 8)
            | (b.get(2).copied().unwrap_or(0) as u32);
        out.push(A[(n >> 18) as usize] as char);
        out.push(A[((n >> 12) & 63) as usize] as char);
        out.push(if b.len() > 1 {
            A[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if b.len() > 2 {
            A[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}
pub(crate) fn password() -> io::Result<String> {
    let mut bytes = [0u8; 24];
    crate::secure_random::fill(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
#[derive(Clone)]
pub struct Api {
    base: String,
    auth: String,
    agent: ureq::Agent,
    cloud: bool,
}
impl Api {
    fn builder(cloud: bool) -> ureq::AgentBuilder {
        let builder = ureq::AgentBuilder::new().redirects(0);
        // The password is for the local SSH forward alone. Even a local
        // system proxy must not receive it or the prompt.
        if cloud { builder.try_proxy_from_env(false) } else { builder }
    }
    fn new(base: String, password: &str, cloud: bool) -> Self {
        Self {
            base,
            auth: format!(
                "Basic {}",
                base64(format!("opencode:{password}").as_bytes())
            ),
            cloud,
            agent: Self::builder(cloud)
                .timeout_connect(Duration::from_secs(3))
                .timeout_read(Duration::from_secs(10))
                .timeout_write(Duration::from_secs(10))
                .build(),
        }
    }
    /// The same server, for a call that answers only when a whole turn is over.
    fn patient(&self) -> Api {
        Api {
            base: self.base.clone(),
            auth: self.auth.clone(),
            cloud: self.cloud,
            agent: Self::builder(self.cloud)
                .timeout_connect(Duration::from_secs(3))
                .timeout_read(Duration::from_secs(6 * 60 * 60))
                .timeout_write(Duration::from_secs(10))
                .build(),
        }
    }
    fn request(&self, path: &str, body: Option<&Value>) -> io::Result<Value> {
        self.send(path, body, None)
    }
    /// A session check, bounded as a whole (opencode-serve-run.ts `streamCloseRequestTimeoutMs`, 10 s): the agent's
    /// read timeout is not applied to a connection taken from its pool, so a check that never answers would hold the
    /// run for good.
    fn check(&self, path: &str) -> io::Result<Value> {
        self.send(path, None, Some(Duration::from_secs(10)))
    }
    fn send(&self, path: &str, body: Option<&Value>, within: Option<Duration>) -> io::Result<Value> {
        let mut request = self
            .agent
            .request(
                if body.is_some() { "POST" } else { "GET" },
                &format!("{}{path}", self.base),
            )
            .set("authorization", &self.auth);
        if let Some(d) = within {
            request = request.timeout(d);
        }
        let response = if let Some(body) = body {
            request.send_json(body)
        } else {
            request.call()
        }
        .map_err(|e| err(format!("OpenCode's server request failed: {e}")))?;
        let mut bytes = vec![];
        response
            .into_reader()
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err(err("OpenCode server response exceeds 8 MiB"));
        }
        if bytes.is_empty() {
            Ok(Value::Null)
        } else {
            serde_json::from_slice(&bytes).map_err(err)
        }
    }
}
/// The most of a growing part's new text passed on at once: a partial goes out once this much is new, whatever the pace,
/// so no one step of a reply is bounded (the record bounds each step at 131,072 UTF-16 units).
const PART_END: usize = 65_536;
/// A part's text is held whole, as opencode-serve-run.ts holds it (`held.text += delta`): one cut to its two ends while
/// it grew made the next partial replace the reply with the cut text, and its middle never reached the record.
const WHOLE: usize = usize::MAX / 4;
struct Part {
    kind: String,
    message: String,
    synthetic: bool,
    /// Its text so far (opencode-serve-run.ts `held.text += delta`), held as it grows at the cost of each delta.
    text: HeldText,
    last: Option<Instant>,
    sent: String,
}
/// The guarded connection is not a local server. The port and password are
/// fixed by the host's SSH forward and must not be replaced by stdout.
struct CloudConnection {
    base: String,
    password: String,
    encoded_password: String,
    encoded_auth: String,
    folder: std::path::PathBuf,
    confirmed: bool,
    read_witness: Arc<CloudReadWitness>,
    closing: Option<&'static AtomicBool>,
    abort_sent: bool,
}

/// The reader, not the time a queued frame happens to be consumed by
/// Serve, identifies the first new user message after sending this prompt.
#[derive(Default)]
struct CloudReadWitness {
    sent: AtomicBool,
    first_prompt: Mutex<Option<String>>,
}

impl CloudConnection {
    // A server can include its own password in an error, a tool result or
    // a text part. Scrub the exact per-run credential as well as the shared
    // normalizer's ordinary provider-key patterns, before any event is written.
    fn redact(&self, text: &str) -> Option<String> {
        if !(text.contains(&self.password) || text.contains(&self.encoded_password) || text.contains(&self.encoded_auth)) {
            return None;
        }
        Some(text.replace(&self.password, "[redacted]")
            .replace(&self.encoded_password, "[redacted]")
            .replace(&self.encoded_auth, "[redacted]"))
    }
    fn redact_value(&self, value: &mut Value) -> bool {
        match value {
            Value::String(text) => {
                if let Some(clean) = self.redact(text) { *text = clean; true } else { false }
            }
            // No short circuit: every string in the record must be scrubbed.
            Value::Array(values) => values.iter_mut().fold(false, |changed, value| self.redact_value(value) | changed),
            Value::Object(values) => {
                // Even an untrusted evidence key cannot spell the password.
                let keys: Vec<_> = values.keys().filter_map(|key| self.redact(key).map(|clean| (key.clone(), clean))).collect();
                let changed = !keys.is_empty();
                for (key, clean) in keys {
                    if let Some(value) = values.remove(&key) { values.insert(clean, value); }
                }
                values.values_mut().fold(changed, |changed, value| self.redact_value(value) | changed)
            }
            _ => false,
        }
    }
}

pub struct Serve {
    cloud: Option<CloudConnection>,
    command: Command,
    process: Option<Process>,
    api: Option<Api>,
    rx: Option<Receiver<io::Result<Value>>>,
    cancel: Arc<AtomicBool>,
    stream_ended: Arc<AtomicBool>,
    own_end: Arc<AtomicBool>,
    session_shared: Arc<Mutex<Option<String>>>,
    normal: Normalizer,
    queued: VecDeque<Event>,
    turn: Option<Turn>,
    session: String,
    roles: HashMap<String, String>,
    children: HashSet<String>,
    parts: HashMap<String, Part>,
    emitted: HashSet<String>,
    prompt_id: Option<String>,
    resumed: bool,
    fork: bool,
    /// One of OpenCode's own commands the person typed (0.427): sent to `/session/{id}/command`, not as a message.
    slash: Option<String>,
    /// Why the server refused that command, when it did.
    refused: Arc<Mutex<Option<String>>>,
    /// The message's receipt, once `prompt_async` answers: sent on its own thread, so the run reads its stream (and a
    /// closed stream's session) while the receipt is still out (opencode-serve-run.ts `begin`, which awaits the send
    /// while `readEvents` runs). `Err` holds why the send failed.
    receipt: Arc<Mutex<Option<Result<(), String>>>>,
    /// The receipt came: only then is the never-begun check scheduled (`scheduleBeginCheck()` after `sent.ok`).
    received: bool,
    prompted: bool,
    begun: bool,
    errored: bool,
    ended: bool,
    started: Instant,
    recovery: Option<Instant>,
    last_check: Instant,
    begin_check: Duration,
    /// How long a closed stream's session is polled before the run gives up (opencode-serve-run.ts
    /// `streamCloseTimeoutMs`, 300 s).
    recovery_budget: Duration,
    /// The last status check said the session was busy (or retrying).
    busy: bool,
    stopping: Option<Instant>,
    overflow: Arc<AtomicBool>,
    /// Each record the run made, as its type and its part's id: Electron's `run.records`, which tests read.
    #[cfg(test)]
    pub(super) records: Vec<(String, String)>,
}
impl Serve {
    pub fn new(command: Command, cancel: Arc<AtomicBool>) -> Self {
        Self {
            command,
            cloud: None,
            process: None,
            api: None,
            rx: None,
            cancel,
            stream_ended: Arc::new(AtomicBool::new(false)),
            own_end: Arc::new(AtomicBool::new(false)),
            session_shared: Arc::new(Mutex::new(None)),
            normal: Normalizer::new(None),
            queued: VecDeque::new(),
            turn: None,
            session: String::new(),
            roles: HashMap::new(),
            children: HashSet::new(),
            parts: HashMap::new(),
            emitted: HashSet::new(),
            prompt_id: None,
            resumed: false,
            fork: false,
            slash: None,
            refused: Arc::new(Mutex::new(None)),
            receipt: Arc::new(Mutex::new(None)),
            received: false,
            prompted: false,
            begun: false,
            errored: false,
            ended: false,
            started: Instant::now(),
            recovery: None,
            last_check: Instant::now(),
            begin_check: Duration::from_secs(60),
            recovery_budget: Duration::from_secs(300),
            busy: false,
            stopping: None,
            overflow: Arc::new(AtomicBool::new(false)),
            #[cfg(test)]
            records: Vec::new(),
        }
    }
    /// No command construction from this machine's OpenCode config.
    #[cfg(unix)]
    pub(crate) fn new_cloud(
        command: Command, port: u16, password: String, folder: std::path::PathBuf,
    ) -> Self {
        let mut serve = Self::new(command, Arc::new(AtomicBool::new(false)));
        serve.cloud = Some(CloudConnection {
            base: format!("http://127.0.0.1:{port}"),
            encoded_password: base64(password.as_bytes()),
            encoded_auth: base64(format!("opencode:{password}").as_bytes()),
            password, folder,
            confirmed: false, read_witness: Arc::new(CloudReadWitness::default()), closing: None, abort_sent: false,
        });
        serve
    }

    #[cfg(unix)]
    pub(crate) fn with_cancel(mut self, cancel: Arc<AtomicBool>) -> Self {
        self.cancel = cancel;
        self
    }

    #[cfg(unix)]
    pub(crate) fn with_cloud_closing(mut self, closing: &'static AtomicBool) -> Self {
        if let Some(cloud) = &mut self.cloud { cloud.closing = Some(closing); }
        self
    }

    fn cloud_closing(&self) -> bool {
        self.cloud.as_ref().and_then(|c| c.closing).is_some_and(|f| f.load(Ordering::Acquire))
    }

    /// Closing the transport is distinct from an explicit /abort. Only a
    /// provider end belonging to our admitted prompt certifies settlement.
    #[cfg(unix)]
    pub(crate) fn close_cloud_connection(mut self) -> super::codex::CloudEnd {
        let end = if self.cloud.as_ref().is_some_and(|c| c.confirmed) {
            super::codex::CloudEnd::Confirmed
        } else { super::codex::CloudEnd::Unknown };
        self.own_end.store(true, Ordering::Release);
        if let Some(p) = &mut self.process { p.stop(); }
        end
    }

    pub fn with_fork(mut self, fork: bool) -> Self {
        self.fork = fork;
        self
    }
    pub fn with_command(mut self, name: Option<String>) -> Self {
        self.slash = name;
        self
    }
    #[cfg(test)]
    pub fn with_begin_check(mut self, d: Duration) -> Self {
        self.begin_check = d;
        self
    }
    #[cfg(test)]
    pub fn with_recovery_budget(mut self, d: Duration) -> Self {
        self.recovery_budget = d;
        self
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || self.cloud_closing() || crate::run_cli::interrupted()
    }
    #[cfg(test)]
    pub(super) fn terminal_peer_for_test(&mut self,command:&mut Command) {
        self.process=Some(Process::spawn(command).unwrap());
    }
    #[cfg(test)]
    pub(super) fn expire_stop_for_test(&mut self) {
        self.stop().unwrap();
        self.stopping=Some(Instant::now()-Duration::from_millis(1500));
    }
    fn finish(&mut self, reason: Option<&str>) {
        if self.ended {
            return;
        }
        self.ended = true;
        self.own_end.store(true, Ordering::Relaxed);
        let remote_unknown = self.cloud.as_ref().is_some_and(|c| !c.confirmed);
        let cancelled = (self.stopping.is_some() || self.cancelled()) && !remote_unknown;
        let mut why = if remote_unknown {
            "OpenCode's cloud turn could not be confirmed. It was not sent again.".to_owned()
        } else { reason.unwrap_or("").to_string() };
        let mut confirmed = true;
        if let Some(p) = &mut self.process {
            confirmed = p.stop();
            let tail = crate::invariants::lock(&p.stderr);
            // The transport's stderr is not a remote protocol receipt and
            // may include connection details. Never put it in a cloud ledger.
            if self.cloud.is_none() && !why.is_empty() && !tail.trim().is_empty() {
                why.push('\n');
                why.push_str(tail.trim());
            }
        }
        // A turn stopped in the middle of a thought keeps what was thought so far.
        let cut_short: Vec<Value> = self
            .parts
            .iter()
            .filter(|(id, part)| {
                part.kind == "reasoning"
                    && self.roles.get(&part.message).is_some_and(|r| r == "assistant")
                    && !part.text.is_empty()
                    && !self.emitted.contains(&format!("reasoning:{id}"))
            })
            .map(|(id, part)| json!({"type":"reasoning","part":{"id":id,"type":"reasoning","text":part.text.as_str()}}))
            .collect();
        for thought in cut_short {
            self.push(thought);
        }
        self.queued.extend(self.normal.finish(
            cancelled,
            if cancelled {
                None
            } else {
                Some(if self.errored || reason.is_some() || remote_unknown {
                    1
                } else {
                    0
                })
            },
            &why,
            self.overflow.load(Ordering::Relaxed),
        ));
        if let Some(e) = self.queued.back_mut() {
            e.payload["process"]["terminationUnconfirmed"] = json!(!confirmed || remote_unknown);
            if remote_unknown {
                e.kind = "run.failed".into();
                e.payload["runtimeTerminal"] = json!("missing");
                e.payload["message"] = json!(why);
            }
            // A reason given before any record is the run's account, unless the host stopped it for overflowing: then the
            // sentence opencode-events.ts puts first stands, with no server words after it.
            if reason.is_some() && e.kind == "run.failed" && self.normal.base.records == 0 && !self.overflow.load(Ordering::Relaxed) {
                e.payload["message"] = json!(super::events::text(&why, 16384));
            }
        }
        if let Some(t) = &self.turn
            && let Some(ch) = &t.approvals
        {
            ch.release(&t.mission_id);
        }
    }
    fn begin(&mut self, t: &Turn) -> io::Result<()> {
        if let Some(e) = t.effort.as_deref() {
            validate_effort(e)?;
        }
        self.turn = Some(Turn {
            prompt: t.prompt.clone(),
            folder: t.folder.clone(),
            model: t.model.clone(),
            effort: t.effort.clone(),
            resume: t.resume.clone(),
            mode: t.mode,
            approvals: t.approvals.clone(),
            mission_id: t.mission_id.clone(),
            run_id: t.run_id.clone(),
        });
        // A model of the person's own is priced step by step from the price its config declares (0.810).
        let price = t.model.as_deref().and_then(|model| {
            let config = self.command.get_envs().find(|(k, _)| *k == "OPENCODE_CONFIG_CONTENT").and_then(|(_, v)| v)?;
            let config: Value = serde_json::from_str(&config.to_string_lossy()).ok()?;
            super::opencode_events::listed_price(&config, model)
        });
        self.normal = Normalizer::new(t.model.as_deref()).with_price(price);
        self.normal.base.started_at = crate::ledger_write::now();
        self.resumed = t.resume.is_some();
        let password = if let Some(cloud) = &self.cloud {
            if t.folder != cloud.folder {
                return Err(err("That is not the prepared cloud task."));
            }
            cloud.password.clone()
        } else {
            let password = password()?;
            self.command.env("OPENCODE_SERVER_PASSWORD", &password);
            password
        };
        let until = Instant::now() + Duration::from_secs(30);
        let listening = crate::invariants::regex(r"listening on (http://127\.0\.0\.1:[0-9]+)");
        let mut restarts = 0;
        loop {
            if self.cancelled() {
                return Err(err("OpenCode startup stopped"));
            }
            let mut p = Process::spawn(&mut copy_command(&self.command)).map_err(super::records::owned_launch_error)?;
            let mut output = String::new();
            let mut found = None;
            while Instant::now() < until && !self.cancelled() {
                if p.overflow.load(Ordering::Relaxed) {
                    return Err(err("OpenCode startup output overflow"));
                }
                match p.lines.recv_timeout(Duration::from_millis(50)) {
                    Ok(s) => {
                        output.push_str(&s);
                        if output.len() > 4000 {
                            output = output
                                .chars()
                                .rev()
                                .take(4000)
                                .collect::<String>()
                                .chars()
                                .rev()
                                .collect();
                        }
                        if let Some(m) = listening.captures(&output) {
                            found = Some(m[1].to_owned());
                            break;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => {
                        if p.exited()?.is_some() {
                            break;
                        }
                    }
                }
                if p.exited()?.is_some() {
                    break;
                }
            }
            if let Some(base) = found {
                if self.cloud.as_ref().is_some_and(|c| c.base != base) {
                    p.stop();
                    return Err(err("OpenCode did not name the prepared cloud connection."));
                }
                self.api = Some(Api::new(base, &password, self.cloud.is_some()));
                self.process = Some(p);
                break;
            }
            // Words that trail the exit (still in the pipe, or from a child still holding it) are read before deciding.
            if p.exited()?.is_some() {
                p.stderr_settled(Duration::from_secs(1));
            }
            let said = crate::invariants::lock(&p.stderr).trim().to_owned();
            let busy = said.contains("database is locked") || said.contains("SQLITE_BUSY");
            // It ended by itself, and what it started can be a moment behind: it lets go of the pipe before it is gone.
            // Asked again, `stop` only looks; the ended server is not signalled a second time.
            let ended = p.exited()?.is_some();
            let gone_by = Instant::now() + Duration::from_secs(2);
            let mut gone = p.stop();
            while ended && !gone && Instant::now() < gone_by && !self.cancelled() {
                std::thread::sleep(Duration::from_millis(10));
                gone = p.stop();
            }
            if !gone {
                return Err(err(
                    "OpenCode's server did not confirm its exit; no replacement was started",
                ));
            }
            // Only local OpenCode may restart a busy server. Losing the
            // remote transport is never permission to launch it again.
            if self.cloud.is_none() && busy && restarts < 3 && Instant::now() < until && !self.cancelled() {
                restarts += 1;
                let backoff = Instant::now()
                    + Duration::from_millis(
                        400 * 2u64.pow(restarts - 1)
                            + (std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map_err(io::Error::other)?
                                .subsec_nanos() as u64
                                % 400),
                    );
                while Instant::now() < backoff.min(until) && !self.cancelled() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                continue;
            }
            let sentence = if Instant::now() >= until {
                "OpenCode's server did not say where it was listening."
            } else {
                "OpenCode's server exited before the turn finished."
            };
            // The server's own last words go with it, so the person sees why (a locked database, a config it refused).
            return Err(err(if self.cloud.is_some() || said.is_empty() {
                sentence.to_owned()
            } else {
                format!("{sentence}\n{said}")
            }));
        }
        let api = self
            .api
            .as_ref()
            .ok_or_else(|| err("OpenCode API is unavailable"))?
            .clone();
        let event_agent = Api::builder(self.cloud.is_some())
            .timeout_connect(Duration::from_secs(3))
            .timeout_read(Duration::from_secs(24 * 60 * 60))
            .build();
        let connect_events = {
            let api = api.clone();
            move || event_agent.get(&format!("{}/event", api.base))
                .set("authorization", &api.auth).call().map_err(err)
        };
        // A silent forward (no event-stream headers) is not an excuse to
        // hold Stop or engine closing for the SSE connection's 24-hour
        // read timeout. Keep the long timeout only on the admitted stream.
        let response = if self.cloud.is_some() {
            let (send, receive) = mpsc::channel();
            std::thread::spawn(move || { let _ = send.send(connect_events()); });
            let until = Instant::now() + Duration::from_secs(30);
            loop {
                if self.cancelled() || Instant::now() >= until {
                    return Err(err("OpenCode's cloud event stream did not open."));
                }
                match receive.recv_timeout(Duration::from_millis(50)) {
                    Ok(response) => break response?,
                    Err(mpsc::RecvTimeoutError::Timeout) => (),
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Err(err("OpenCode's cloud event stream did not open.")),
                }
            }
        } else { connect_events()? };
        let (tx, rx) = event_channel();
        self.rx = Some(rx);
        let gone = self.stream_ended.clone();
        let end = self.own_end.clone();
        let sid = self.session_shared.clone();
        let overflow = self.overflow.clone();
        let cloud_prompt = self.cloud.as_ref().map(|c| c.read_witness.clone());
        std::thread::spawn(move || {
            let reader = BufReader::new(response.into_reader());
            if let Some(prompt) = cloud_prompt {
                read_events_inner(reader, &tx, &end, &sid, &overflow, Some(&prompt));
            } else {
                read_events(reader, &tx, &end, &sid, &overflow);
            }
            gone.store(true, Ordering::Release);
        });
        self.session = if let Some(id) = &t.resume {
            if self.fork {
                api.request(&format!("/session/{id}/fork"), Some(&json!({})))?["id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| err("OpenCode's server would not fork the session."))?
                    .into()
            } else {
                id.clone()
            }
        } else {
            api.request("/session", Some(&json!({"title":"Locust"})))?["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| err("OpenCode's server would not start a session."))?
                .into()
        };
        *crate::invariants::lock(&self.session_shared) = Some(self.session.clone());
        self.normal.base.thread = Some(self.session.clone());
        if self.cancelled() {
            return Err(err("OpenCode startup stopped"));
        }
        // A stream lost before the message was sent could never show its turn: nothing is sent
        // (opencode-serve-run.ts readEvents, `sessionId === undefined || !prompted`).
        if self.stream_ended.load(Ordering::Acquire) {
            self.drain_stream();
            if self.ended {
                return Ok(());
            }
            return Err(err(format!("{CLOSED} Its outcome could not be confirmed.")));
        }
        if let Some(name) = self.slash.clone() {
            // Answered only when the command's turn is over, so it is not waited for here: the turn is read from the
            // event stream like any other, and a refusal ends the run with the server's reason.
            let mut body = json!({"command": name, "arguments": t.prompt});
            if let Some(model) = t.model.as_deref().filter(|m| !m.is_empty()) {
                body["model"] = json!(model);
            }
            if let Some(e) = &t.effort {
                body["variant"] = json!(validate_effort(e)?);
            }
            self.prompted = true;
            self.received = true;
            let (api, refused, path) = (api.patient(), self.refused.clone(), format!("/session/{}/command", encoded(&self.session)));
            std::thread::spawn(move || {
                if let Err(e) = api.request(&path, Some(&body)) {
                    *crate::invariants::lock(&refused) = Some(format!("OpenCode's server refused the command ({e})."));
                }
            });
            self.started = Instant::now();
            self.last_check = Instant::now();
            return Ok(());
        }
        let mut body = json!({"parts":[{"type":"text","text":t.prompt}]});
        if let Some((provider, model)) = t.model.as_deref().and_then(|s| s.split_once('/'))
            && !provider.is_empty()
        {
            body["model"] = json!({"providerID":provider,"modelID":model});
        }
        if let Some(e) = &t.effort {
            body["variant"] = json!(validate_effort(e)?);
        }
        // Plan is OpenCode's own `plan` agent (round 32, Colin's ask 50), named on the message as OpenCode's SDK names
        // it (`SessionPromptData.body.agent`). Its permissions are the run's read-only ones (opencode_config).
        if t.mode == Mode::Plan {
            body["agent"] = json!("plan");
        }
        self.prompted = true;
        let (api, receipt, path) = (api.clone(), self.receipt.clone(), format!("/session/{}/prompt_async", encoded(&self.session)));
        let cloud_prompt = self.cloud.as_ref().map(|c| c.read_witness.clone());
        std::thread::spawn(move || {
            if let Some(prompt) = cloud_prompt { prompt.sent.store(true, Ordering::Release); }
            let sent = api.request(&path, Some(&body)).map(|_| ()).map_err(|e| e.to_string());
            *crate::invariants::lock(&receipt) = Some(sent);
        });
        self.started = Instant::now();
        self.last_check = Instant::now();
        Ok(())
    }
    fn push(&mut self, mut record: Value) {
        record["sessionID"] = json!(self.session);
        #[cfg(test)]
        self.records.push((
            record["type"].as_str().unwrap_or("").to_owned(),
            record["part"]["id"].as_str().unwrap_or("").to_owned(),
        ));
        if let Some(cloud) = &self.cloud { cloud.redact_value(&mut record); }
        self.queued.extend(self.normal.accept(&record));
    }
    fn partial(&mut self, id: &str, force: bool) {
        let Some(p) = self.parts.get_mut(id) else {
            return;
        };
        // Never a partial for a part whose finished text already went out (Electron's sendPartial checks
        // emitted `text:<id>`): a paced partial flushed at the step's end after the final text opened a second
        // message with the same words, so every native OpenCode reply showed twice (found live on 11/11).
        if p.kind != "text"
            || p.synthetic
            || self.roles.get(&p.message).is_none_or(|r| r != "assistant")
            || p.text.is_empty()
            || p.sent == p.text.as_str()
            || self.emitted.contains(&format!("text:{id}"))
        {
            return;
        }
        if !force
            && p.last
                .is_some_and(|t| t.elapsed() < Duration::from_millis(120))
            && p.text.as_str().len().saturating_sub(p.sent.len()) < PART_END
        {
            return;
        }
        p.last = Some(Instant::now());
        p.sent = p.text.as_str().to_owned();
        // Scrub the whole text so far, once per paced emission (at most one per 120 ms, or per PART_END new), never only the new end: a key split
        // across two deltas is found only in the whole, and the normalizer writes the difference to the ledger (review of
        // Soak fixes 1 by the dot, finding 1). The cost is per emission, not per delta, so the reply stays linear in deltas.
        let clean = super::events::text(p.text.as_str(), WHOLE);
        let part = json!({"id":id,"type":"text","text":clean,"messageID":p.message});
        self.push(json!({"type":"text_partial","part":part}));
    }
    fn flush(&mut self) {
        let ids: Vec<_> = self.parts.keys().cloned().collect();
        for id in ids {
            self.partial(&id, true);
        }
    }
    fn permission(&mut self, p: &Value) -> io::Result<()> {
        let Some(id) = p["id"].as_str() else {
            return Ok(());
        };
        let t = self
            .turn
            .as_ref()
            .ok_or_else(|| err("Turn has not started"))?;
        let permission = p["permission"].as_str().unwrap_or("unknown");
        let by_subagent = p["sessionID"]
            .as_str()
            .is_some_and(|s| s != self.session && self.children.contains(s));
        let mut asked = json!({
            "permission": permission,
            "patterns": p["patterns"].as_array().cloned().unwrap_or_default(),
            "metadata": p["metadata"].as_object().map(|m| Value::Object(m.clone())).unwrap_or_else(|| json!({})),
            "bySubagent": by_subagent,
        });
        if p["always"].is_array() {
            asked["always"] = p["always"].clone();
        }
        let folder = t.folder.to_string_lossy().into_owned();
        let credential_block = self.cloud.as_ref().is_some_and(|cloud| cloud.redact_value(&mut asked));
        let req = crate::approval::open_code_permission_request(&asked, &folder);
        let reply = if credential_block {
            // A scrubbed command could satisfy a DIFFERENT saved approval
            // rule. Do not present it to the rule engine or the person as
            // an ordinary approval; refuse in safe words, never the secret.
            self.queued.push_back(Event { kind:"adapter.diagnostic".into(), thread:Some(self.session.clone()),
                payload:json!({"level":"warning","code":"opencode.cloud-credential","message":CLOUD_CREDENTIAL_REFUSAL,"terminal":false}) });
            json!("reject")
        } else if t.mode == Mode::Auto {
            json!("once")
        } else if t.mode == Mode::ApproveEach {
            if let Some(ch) = &t.approvals {
                let cancel = self.cancel.clone();
                let gone = self.stream_ended.clone();
                let end = self.own_end.clone();
                let result = ch
                    .ask_codex_with_changes(
                        &t.run_id,
                        &t.mission_id,
                        "opencode",
                        req["method"]
                            .as_str()
                            .unwrap_or("item/commandExecution/requestApproval"),
                        &req["params"],
                        json!(0),
                        None,
                        &|| {
                            crate::run_cli::interrupted()
                                || cancel.load(Ordering::Relaxed)
                                || gone.load(Ordering::Relaxed)
                                || end.load(Ordering::Relaxed)
                                || self.cloud_closing()
                        },
                    )
                    .unwrap_or_else(|_| json!({"decision": "reject"}));
                crate::approval::open_code_reply_for(&result)
            } else {
                json!("reject")
            }
        } else {
            json!("reject")
        };
        if self.cancelled() || self.own_end.load(Ordering::Relaxed) {
            return Ok(());
        }
        let body = if credential_block {
            json!({"reply":"reject","message":CLOUD_CREDENTIAL_REFUSAL})
        } else if let Some(word) = reply.as_str() {
            if word == "reject" {
                json!({"reply":"reject","message":rejection_message(t.mode, t.mode==Mode::ApproveEach&&t.approvals.is_some(), Some((&asked, &folder)))})
            } else {
                json!({"reply": word})
            }
        } else {
            reply
        };
        // OpenCode settles a session's other requests with a refusal: one of them is gone by the time it is answered
        // here, and nothing is owed.
        match self
            .api
            .as_ref()
            .ok_or_else(|| err("OpenCode API is unavailable"))?
            .request(&format!("/permission/{}/reply", encoded(id)), Some(&body))
        {
            Err(why) if !why.to_string().contains("status code 404") => Err(why),
            _ => Ok(()),
        }
    }
    fn accept(&mut self, v: &Value) -> io::Result<()> {
        let kind = v["type"].as_str().unwrap_or("");
        let p = &v["properties"];
        let about = p["sessionID"]
            .as_str()
            .or(p["info"]["sessionID"].as_str())
            .or(p["part"]["sessionID"].as_str());
        if matches!(kind, "session.created" | "session.updated")
            && let (Some(child), Some(parent)) =
                (p["info"]["id"].as_str(), p["info"]["parentID"].as_str())
            && (parent == self.session || self.children.contains(parent))
        {
            self.children.insert(child.into());
        }
        if about != Some(self.session.as_str()) {
            if about.is_some_and(|s| self.children.contains(s)) && kind == "permission.asked" {
                self.permission(p)?;
            }
            return Ok(());
        }
        match kind {
            "message.updated" => {
                if let (Some(id), Some(role)) =
                    (p["info"]["id"].as_str(), p["info"]["role"].as_str())
                {
                    if self.prompted
                        && self.cloud.as_ref().is_none_or(|c| crate::invariants::lock(&c.read_witness.first_prompt).as_deref()==Some(id))
                        && self.prompt_id.is_none()
                        && role == "user"
                        && p["info"]["sessionID"] == self.session.as_str()
                        && !self.roles.contains_key(id)
                    {
                        self.prompt_id = Some(id.into());
                    }
                    self.roles.insert(id.into(), role.into());
                    if role == "assistant" {
                        self.begun = true;
                    }
                }
            }
            "message.part.delta" => {
                if p["field"] == "text"
                    && let (Some(id), Some(delta)) = (p["partID"].as_str(), p["delta"].as_str())
                {
                    let held = self.parts.entry(id.into()).or_insert(Part {
                        kind: String::new(),
                        message: p["messageID"].as_str().unwrap_or("").into(),
                        synthetic: false,
                        text: HeldText::keeping(WHOLE),
                        last: None,
                        sent: String::new(),
                    });
                    // A delta costs its own size: the whole was scrubbed and bounded again with every delta, which made a
                    // long reply cost the square of its length (SOAK-NOTES row 2c). The normalizer scrubs what it writes.
                    held.text.push(delta);
                    self.partial(id, false);
                }
            }
            "message.part.updated" => {
                let part = &p["part"];
                let part_kind = part["type"].as_str().unwrap_or("");
                if let Some(id) = part["id"].as_str() {
                    let held = self.parts.entry(id.into()).or_insert(Part {
                        kind: String::new(),
                        message: String::new(),
                        synthetic: false,
                        text: HeldText::keeping(WHOLE),
                        last: None,
                        sent: String::new(),
                    });
                    held.kind = part_kind.into();
                    held.message = part["messageID"].as_str().unwrap_or(&held.message).into();
                    held.synthetic = part["synthetic"] == true;
                    if let Some(s) = part["text"].as_str()
                        && s.len() >= held.text.as_str().len()
                    {
                        held.text.set(&super::events::text(s, WHOLE));
                    }
                }
                let assistant = part["messageID"]
                    .as_str()
                    .and_then(|id| self.roles.get(id))
                    .is_some_and(|r| r == "assistant");
                if assistant {
                    self.begun = true;
                }
                let record = match part_kind {
                    "step-start" if assistant => "step_start",
                    "step-finish" if assistant => "step_finish",
                    "tool"
                        if assistant
                            && matches!(
                                part["state"]["status"].as_str(),
                                Some("completed" | "error")
                            ) =>
                    {
                        "tool_use"
                    }
                    "text"
                        if part["time"]["end"].is_number()
                            && (assistant || part["synthetic"] == true) =>
                    {
                        "text"
                    }
                    "text" if assistant && part["synthetic"] != true => {
                        if let Some(id) = part["id"].as_str() {
                            self.partial(id, false);
                        }
                        return Ok(());
                    }
                    // Its thinking, as it begins and once it is whole.
                    "reasoning" if assistant && part["time"]["end"].is_number() => "reasoning",
                    "reasoning" if assistant => "reasoning_start",
                    _ => return Ok(()),
                };
                // What grew since the last paced partial of a streamed reply goes out before the finished text replaces it:
                // the record keeps every piece in order, and the finished text, bounded to its two ends, is not the only
                // place its last words are. A reply that never streamed arrives whole, as before.
                if record == "text"
                    && let Some(id) = part["id"].as_str()
                    && self.parts.get(id).is_some_and(|p| p.last.is_some())
                {
                    self.partial(id, true);
                }
                let signature = part["id"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| canonical(part));
                let key = format!("{record}:{signature}");
                if !self.emitted.insert(key) {
                    return Ok(());
                }
                if self.emitted.len() > 20000 {
                    return Err(err("OpenCode record deduplication overflow"));
                }
                if matches!(record, "tool_use" | "step_finish") {
                    self.flush();
                }
                self.push(json!({"type":record,"part":part}));
            }
            "permission.asked" => self.permission(p)?,
            "session.status" => {
                self.begun = true;
                if p["status"]["type"] == "retry" {
                    self.push(json!({"type":"locust.retry","message":p["status"]["message"],"attempt":p["status"]["attempt"]}));
                }
            }
            "session.error" => {
                self.errored = true;
                self.push(json!({"type":"error","error":p["error"]}));
            }
            "session.idle" if self.prompted => {
                // A resumed remote session may still emit the previous
                // turn's idle. Its own user prompt must have been observed.
                if let Some(cloud) = &mut self.cloud {
                    if self.prompt_id.is_none() { return Ok(()); }
                    cloud.confirmed = true;
                }
                self.finish(None);
            }
            _ => {}
        }
        Ok(())
    }
    fn accept_stream_item(&mut self, item: io::Result<Value>) {
        match item {
            Ok(v) => {
                if let Err(e) = self.accept(&v) {
                    self.finish(Some(&e.to_string()));
                }
            }
            Err(error) => {
                // readEvents().catch in Electron is not EOF recovery. Keep text already read, stop,
                // and say the transport's reason rather than guessing what the model did.
                let reason = error.to_string();
                self.flush();
                self.finish(Some(&reason));
                if self.cloud.is_none() && let Some(last) = self.queued.back_mut()
                    && last.kind == "run.failed"
                {
                    last.payload["message"] = json!(super::events::text(&reason, 16384));
                }
            }
        }
    }

    fn drain_stream(&mut self) {
        while !self.ended {
            let Some(Ok(item)) = self.rx.as_ref().map(Receiver::try_recv) else {
                break;
            };
            self.accept_stream_item(item);
        }
    }

    /// The reader publishes its last item before marking the stream ended. Drain it even if an
    /// in-flight watchdog has just got an answer: only a clean EOF permits recovery from that answer.
    fn begin_eof_recovery(&mut self) -> bool {
        if !self.stream_ended.load(Ordering::Acquire) {
            return false;
        }
        self.drain_stream();
        if self.ended || self.recovery.is_some() {
            return false;
        }
        self.flush();
        self.recovery = Some(Instant::now());
        true
    }

    fn recover(&mut self) -> io::Result<()> {
        self.last_check = Instant::now();
        let api = self
            .api
            .as_ref()
            .ok_or_else(|| err("OpenCode API is unavailable"))?
            .clone();
        let statuses = api.check("/session/status");
        // A stop that came while the server was asked is the person's, not the check's (`settled || cancelled`).
        if self.cancelled() || self.stopping.is_some() {
            return Ok(());
        }
        self.begin_eof_recovery();
        if self.ended {
            return Ok(());
        }
        let statuses = statuses?;
        if !statuses.is_object() {
            return Err(err("OpenCode's session status was not readable."));
        }
        let status = &statuses[&self.session];
        let kind = status["type"].as_str();
        self.busy = matches!(kind, Some("busy" | "retry"));
        if self.busy {
            return Ok(());
        }
        if !status.is_null() && kind != Some("idle") {
            return Err(err("OpenCode's session status could not be identified."));
        }
        let messages = api.check(&format!("/session/{}/message", encoded(&self.session)));
        if self.cancelled() || self.stopping.is_some() {
            return Ok(());
        }
        // A stream that closed while this check was out is read as closed: the same check serves both
        // (opencode-serve-run.ts checkBegun, `if (!streamClosed)` after the messages arrive).
        self.begin_eof_recovery();
        if self.ended {
            return Ok(());
        }
        let messages = messages?;
        let messages = messages
            .as_array()
            .ok_or_else(|| err("OpenCode's session messages were not readable."))?;
        if self.recovery.is_none() {
            if messages
                .iter()
                .any(|m| m["info"]["role"] == "assistant" || m["role"] == "assistant")
                || self.begun
            {
                return Ok(());
            }
            self.finish(Some(
                "OpenCode took the message but never began on it: its own storage was likely busy with another OpenCode on this computer. Send it again.",
            ));
            return Ok(());
        }
        let mut owned: Vec<_> = messages
            .iter()
            .filter(|m| {
                let info = &m["info"];
                let id = info["id"].as_str();
                info["role"] == "assistant"
                    && info["sessionID"] == self.session
                    && id.is_some()
                    && if let Some(prompt) = &self.prompt_id {
                        info["parentID"] == prompt.as_str()
                    } else {
                        !self.resumed
                            && id
                                .and_then(|id| self.roles.get(id))
                                .is_some_and(|r| r == "assistant")
                    }
            })
            .collect();
        owned.sort_by(|a, b| {
            a["info"]["time"]["created"]
                .as_f64()
                .unwrap_or(0.)
                .total_cmp(&b["info"]["time"]["created"].as_f64().unwrap_or(0.))
                .then_with(|| a["info"]["id"].as_str().cmp(&b["info"]["id"].as_str()))
        });
        let Some(last) = owned.last() else {
            return Err(err(
                "OpenCode's event stream closed before the turn finished. This turn's completion could not be confirmed.",
            ));
        };
        let info = &last["info"];
        if info["finish"] != "stop"
            || !info["error"].is_null()
            || !info["time"]["completed"].is_number()
            || !last["parts"].as_array().into_iter().flatten().any(|p| {
                p["messageID"] == info["id"]
                    && p["sessionID"] == self.session
                    && p["type"] == "step-finish"
                    && p["reason"] == "stop"
            })
        {
            return Err(err(
                "OpenCode's event stream closed before the turn finished. The session is no longer busy, but this turn's completion could not be confirmed.",
            ));
        }
        for m in owned {
            self.accept(&json!({"type":"message.updated","properties":{"sessionID":self.session,"info":m["info"]}}))?;
            let mut parts: Vec<_> = m["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|p| p["messageID"] == m["info"]["id"] && p["sessionID"] == self.session)
                .collect();
            chronological_parts(&mut parts);
            for p in parts {
                self.accept(&json!({"type":"message.part.updated","properties":{"sessionID":self.session,"part":p}}))?;
            }
        }
        if let Some(cloud) = &mut self.cloud { cloud.confirmed = true; }
        self.finish(None);
        Ok(())
    }

    fn abort_cloud_if_admitted(&mut self) -> bool {
        // While prompt_async is in flight it may not yet have admitted the
        // message. Do not send /abort before that receipt (or the same
        // prompt's event) or an old no-op abort can leave the new run alive.
        if self.cloud_closing() || self.stopping.is_none() || !(self.received || self.prompt_id.is_some()) { return false; }
        let Some(cloud) = &mut self.cloud else { return false; };
        if cloud.abort_sent { return false; }
        let Some(api) = self.api.clone() else { return false; };
        if self.session.is_empty() { return false; }
        cloud.abort_sent = true;
        let closing = cloud.closing;
        let id = encoded(&self.session);
        std::thread::spawn(move || post_cloud_abort(api, id, closing));
        true
    }
}
// The window may quit after the abort worker was scheduled but before it
// gets a thread. Closing can never turn that not-yet-sent request into Stop.
fn post_cloud_abort(api: Api, id: String, closing: Option<&'static AtomicBool>) {
    if closing.is_some_and(|f| f.load(Ordering::Acquire)) { return; }
    let _ = api.request(&format!("/session/{id}/abort"), Some(&json!({})));
}
/// opencode-serve-run.ts `chronologicalParts`: OpenCode's own part ids carry their creation order; imported or
/// id-less parts are put in order by their clock within each step, and step markers stay where they are.
fn chronological_parts(parts: &mut Vec<&Value>) {
    fn at(p: &Value) -> Option<f64> {
        let time = if p["time"].is_object() { &p["time"] } else { &p["state"]["time"] };
        time["start"].as_f64().filter(|t| t.is_finite())
    }
    fn flush<'a>(span: &mut Vec<&'a Value>, ordered: &mut Vec<&'a Value>) {
        if span.iter().all(|p| at(p).is_some()) {
            span.sort_by(|a, b| at(a).unwrap_or(0.).total_cmp(&at(b).unwrap_or(0.)));
        }
        ordered.append(span);
    }
    if parts.iter().all(|p| p["id"].as_str().is_some_and(|id| id.starts_with("prt_"))) {
        parts.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        return;
    }
    let mut ordered = Vec::with_capacity(parts.len());
    let mut span = vec![];
    for p in parts.drain(..) {
        if matches!(p["type"].as_str(), Some("step-start" | "step-finish")) {
            flush(&mut span, &mut ordered);
            ordered.push(p);
        } else {
            span.push(p);
        }
    }
    flush(&mut span, &mut ordered);
    *parts = ordered;
}
const CLOSED: &str = "OpenCode's event stream closed before the turn finished.";
fn canonical(v: &Value) -> String {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Object(o) => {
                let mut pairs: Vec<_> = o.iter().collect();
                pairs.sort_by_key(|(k, _)| *k);
                Value::Object(
                    pairs
                        .into_iter()
                        .map(|(k, v)| (k.clone(), sorted(v)))
                        .collect(),
                )
            }
            Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
            _ => v.clone(),
        }
    }
    serde_json::to_string(&sorted(v)).unwrap_or_default()
}
impl Runtime for Serve {
    fn start(&mut self, t: &Turn) -> io::Result<()> {
        if self.turn.is_some() {
            return Err(err("OpenCode turn already started"));
        }
        if let Err(e) = self.begin(t) {
            self.finish(Some(&e.to_string()));
        }
        Ok(())
    }
    fn next_event(&mut self) -> io::Result<Option<Event>> {
        if let Some(e) = self.queued.pop_front() {
            return Ok(Some(e));
        }
        if self.ended {
            return Ok(None);
        }
        if self.cancelled() {
            self.stop()?;
        }
        let stop_budget = if self.cloud.is_some() { Duration::from_secs(30) } else { Duration::from_millis(1500) };
        if self.stopping.is_some_and(|t| t.elapsed() >= stop_budget) {
            self.finish(None);
            return Ok(self.queued.pop_front());
        }
        if self.overflow.load(Ordering::Relaxed)
            || self
                .process
                .as_ref()
                .is_some_and(|p| p.overflow.load(Ordering::Relaxed))
        {
            self.overflow.store(true, Ordering::Relaxed);
            // `lose` ends the queue, and its reader still yields every event queued before the end: the text they carry
            // is kept, the paced part of it included, then the stop is said.
            self.drain_stream();
            self.flush();
            // opencode-serve-run.ts `lose`: Electron's sentence, whoever notices the overflow first (SOAK-NOTES row 2b).
            self.finish(Some(super::opencode_events::OUTPUT_LIMIT_MESSAGE));
            return Ok(self.queued.pop_front());
        }
        let refused = crate::invariants::lock(&self.refused).take();
        if let Some(why) = refused {
            self.finish(Some(&why));
            return Ok(self.queued.pop_front());
        }
        let receipt = crate::invariants::lock(&self.receipt).take();
        match receipt {
            // A refused send ends the run (`begin` throws, and `lose` ends it unless it already ended).
            Some(Err(why)) => {
                self.finish(Some(&why));
                return Ok(self.queued.pop_front());
            }
            // `scheduleBeginCheck()`: the never-begun check waits for the receipt. It still counts from the send, as
            // it did when the send was waited for (the server answers at once). Once the stream has closed, its own
            // polls go on as they were: a receipt that lands during one adds no check.
            Some(Ok(())) => self.received = true,
            None => {}
        }
        self.abort_cloud_if_admitted();
        let result = self
            .rx
            .as_ref()
            .ok_or_else(|| err("OpenCode's event stream is unavailable"))?
            .recv_timeout(super::line_wait());
        // The reader marks the stream ended only after its last record was sent, so a poll that found nothing
        // after that has read every record (Electron reads the whole stream before it sees the close).
        let drained = result.is_err();
        if let Ok(item) = result {
            self.accept_stream_item(item);
        }
        if !self.ended && drained && self.begin_eof_recovery() {
            self.last_check = Instant::now() - Duration::from_secs(1);
        }
        if self.ended {
            return Ok(self.queued.pop_front());
        }
        if self.stopping.is_some() {
            // Stopped: nothing more is asked of the server; the stop settles the run.
        } else if self
            .recovery
            .is_some_and(|t| t.elapsed() >= self.recovery_budget)
        {
            let said = if self.busy { "The session was still busy" } else { "The status check did not finish" };
            self.finish(Some(&format!(
                "{CLOSED} {said} before the recovery deadline; its outcome could not be confirmed."
            )));
        } else if (self.recovery.is_some()
            && self.last_check.elapsed() >= Duration::from_millis(250)
            || self.received && !self.begun && self.last_check.elapsed() >= self.begin_check)
            && let Err(e) = self.recover()
            // While the stream is open a failed check is asked again later (opencode-serve-run.ts checkBegun's
            // `catch`: `else scheduleBeginCheck()`); once it has closed, a check that fails ends the run.
            && self.recovery.is_some()
        {
            self.finish(Some(&e.to_string()));
        }
        Ok(self.queued.pop_front())
    }
    fn stop(&mut self) -> io::Result<()> {
        if self.cloud_closing() || self.ended || self.stopping.is_some() {
            return Ok(());
        }
        self.cancel.store(true, Ordering::Relaxed);
        self.stopping = Some(Instant::now());
        if self.cloud.is_some() {
            self.abort_cloud_if_admitted();
        } else if let Some(api) = self.api.clone() {
            let id = encoded(&self.session);
            std::thread::spawn(move || {
                let _ = api.request(&format!("/session/{id}/abort"), Some(&json!({})));
            });
        }
        Ok(())
    }
}
impl Drop for Serve {
    fn drop(&mut self) {
        if let Some(p) = &mut self.process {
            p.stop();
        }
        if let Some(t) = &self.turn
            && let Some(ch) = &t.approvals
        {
            ch.release(&t.mission_id);
        }
    }
}

// This is our own fail-closed transport rule, not an Electron UI word.
const CLOUD_CREDENTIAL_REFUSAL: &str = "Locust refused an OpenCode request that contained its cloud connection credential.";
/// A refusal nobody was asked about: the mode's, not the person's (`OPENCODE_REFUSED_UNASKED`, 0.822).
pub const OPENCODE_REFUSED_UNASKED: &str =
    "Locust refused this without asking anyone: this teammate's mode does not allow it, so nothing was run.";

/// The spelling here is for the explanation only; the run's permission decision has already been made.
fn read_outside_folder(asked: &Value, folder: &str) -> Option<String> {
    let kind = asked["permission"].as_str()?;
    if !matches!(kind, "external_directory" | "read" | "glob" | "grep" | "list" | "lsp" | "codesearch") {
        return None;
    }
    let plain = |pattern: &str| {
        pattern.trim().trim_end_matches('*').trim_end_matches(['/', '\\']).to_owned()
    };
    let root = plain(folder);
    let named: Vec<String> = asked["patterns"].as_array().into_iter().flatten()
        .filter_map(Value::as_str).map(plain).filter(|path| !path.is_empty()).collect();
    let away = named.iter().find(|path| {
        !path.strip_prefix(root.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '\\']))
    });
    away.or_else(|| (kind == "external_directory").then(|| named.first()).flatten())
        .cloned().or_else(|| (kind == "external_directory").then(String::new))
}

/// What OpenCode is told when Ask or Plan refuses, with the request's read boundary if it names one.
fn open_code_read_only_refusal(mode: Mode, context: Option<(&Value, &str)>) -> String {
    if let Some((asked, folder)) = context
        && let Some(outside) = read_outside_folder(asked, folder)
    {
        let named = if mode == Mode::Plan { "Plan mode" } else { "Ask mode" };
        let folder = super::events::text(folder, 4_096);
        let what = if outside.is_empty() { String::new() } else {
            let outside = super::events::text(&outside, 4_096);
            format!(", and {outside} is outside it")
        };
        return format!("Locust refused this without asking anyone: in {named} this teammate reads only inside its folder, {folder}{what}, so nothing was read. Read files inside that folder, or ask the person to move or attach the ones you need there.");
    }
    let named = if mode == Mode::Plan { "Plan mode, which reads and plans" } else { "Ask mode, which reads" };
    format!("Locust refused this without asking anyone: this teammate is in {named} and changes nothing, so nothing was run.")
}

/// "Declined" only when a person was asked. Otherwise, explain what the mode refused.
fn rejection_message(mode: Mode, a_person_was_asked: bool, context: Option<(&Value, &str)>) -> String {
    if a_person_was_asked {
        "The person declined this in Locust.".to_owned()
    } else if matches!(mode, Mode::Ask | Mode::Plan) {
        open_code_read_only_refusal(mode, context)
    } else {
        OPENCODE_REFUSED_UNASKED.to_owned()
    }
}

#[cfg(test)]
#[path = "opencode_refusal_tests.rs"]
mod refusal_tests;

/// opencode-serve-run.ts `NotificationQueue(20_000)`: how many server events may wait for the engine before the run
/// ends rather than leave a gap in its record. 256 ended long runs whenever the machine was busy (LIVE2 #12, 23 Nov).
pub(crate) const MAX_QUEUED_EVENTS: usize = 20_000;

pub(crate) fn event_channel() -> (mpsc::SyncSender<io::Result<Value>>, Receiver<io::Result<Value>>) {
    mpsc::sync_channel(MAX_QUEUED_EVENTS)
}

/// Reads the server's event stream into the queue until it ends, overflows or nobody is listening.
pub(crate) fn read_events(
    r: impl BufRead,
    tx: &mpsc::SyncSender<io::Result<Value>>,
    end: &AtomicBool,
    sid: &Mutex<Option<String>>,
    overflow: &AtomicBool,
) {
    read_events_inner(r, tx, end, sid, overflow, None);
}
fn read_events_inner(
    mut r: impl BufRead,
    tx: &mpsc::SyncSender<io::Result<Value>>,
    end: &AtomicBool,
    sid: &Mutex<Option<String>>,
    overflow: &AtomicBool,
    cloud_prompt: Option<&CloudReadWitness>,
) {
    let mut saw_cloud_prompt = false;
    // Keep user ids seen on this stream before the request (including
    // frames that arrived before /session answered). Electron's promptId
    // chooses the first user not in roles (opencode-serve-run.ts:487).
    let mut seen_users = HashSet::new();
    let mut data = String::new();
    loop {
        let mut line = vec![];
        match (&mut r)
            .take(8 * 1024 * 1024 + 1)
            .read_until(b'\n', &mut line)
        {
            Ok(0) => break,
            Err(error) => {
                // Send failures through the same bounded queue, after every record already read.
                if matches!(tx.try_send(Err(error)), Err(mpsc::TrySendError::Full(_))) {
                    overflow.store(true, Ordering::Relaxed);
                }
                break;
            }
            Ok(_) if line.len() > 8 * 1024 * 1024 => {
                overflow.store(true, Ordering::Relaxed);
                break;
            }
            _ => {}
        }
        let line = String::from_utf8_lossy(&line);
        if line.trim().is_empty() {
            if data.is_empty() {
                continue;
            }
            let parsed = serde_json::from_str::<Value>(&data);
            data.clear();
            if let Ok(v) = parsed {
                // The reader can end a blocked approval before the driver
                // reads its terminal. A replayed idle from a previous turn
                // on that same remote session MUST NOT close a new card.
                let props = &v["properties"];
                if let Some(cloud) = cloud_prompt
                    && v["type"] == "message.updated" && props["info"]["role"] == "user"
                    && let (Some(session), Some(id)) = (props["info"]["sessionID"].as_str(), props["info"]["id"].as_str())
                {
                    let fresh = seen_users.insert((session.to_owned(), id.to_owned()));
                    if seen_users.len() > MAX_QUEUED_EVENTS {
                        overflow.store(true, Ordering::Relaxed);
                        break;
                    }
                    if fresh && cloud.sent.load(Ordering::Acquire)
                        && crate::invariants::lock(sid).as_deref() == Some(session)
                    {
                        let mut first = crate::invariants::lock(&cloud.first_prompt);
                        if first.is_none() { *first = Some(id.to_owned()); }
                        saw_cloud_prompt = true;
                    }
                }
                if v["type"] == "session.idle"
                    && (cloud_prompt.is_none() || saw_cloud_prompt)
                    && crate::invariants::lock(sid).as_deref()
                        == props["sessionID"].as_str()
                {
                    end.store(true, Ordering::Relaxed);
                }
                match tx.try_send(Ok(v)) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(_)) => {
                        overflow.store(true, Ordering::Relaxed);
                        break;
                    }
                    Err(_) => break,
                }
            }
        } else if let Some(s) = line.strip_prefix("data:") {
            if data.len() + s.len() > 8 * 1024 * 1024 {
                overflow.store(true, Ordering::Relaxed);
                break;
            }
            data.push_str(s.trim());
        }
    }
}

#[cfg(test)]
mod own_price_wire_tests {
    use super::*;

    #[test]
    fn serve_begin_loads_listed_price_from_opencode_config_content() {
        let config = json!({
            "provider": {
                "own-0a1b2c3d": {
                    "models": {
                        "claude-haiku-5-5": {
                            "cost": {
                                "input": 0.1,
                                "output": 0.5,
                                "cache_read": 0.01,
                                "cache_write": 0.125,
                                "tiers": [{
                                    "input": 0.5,
                                    "output": 2.5,
                                    "cache_read": 0.05,
                                    "cache_write": 0.625,
                                    "tier": { "type": "context", "size": 100_000 }
                                }]
                            }
                        }
                    }
                }
            }
        });
        let mut command = Command::new("opencode");
        command.env("OPENCODE_CONFIG_CONTENT", config.to_string());
        let mut serve = Serve::new(command, Arc::new(AtomicBool::new(true)));
        let turn = Turn {
            prompt: "hi".into(),
            folder: std::env::temp_dir(),
            model: Some("own-0a1b2c3d/claude-haiku-5-5".into()),
            effort: None,
            resume: None,
            mode: Mode::Ask,
            approvals: None,
            mission_id: "m1".into(),
            run_id: "r1".into(),
        };
        // Cancelled before spawning anything, after self.normal is configured with the listed price.
        assert!(serve.begin(&turn).is_err());
        serve.normal.accept(&json!({"type": "step_start", "sessionID": "ses_1", "part": {"type": "step-start"}}));
        serve.normal.accept(&json!({
            "type": "step_finish",
            "sessionID": "ses_1",
            "part": {
                "type": "step-finish",
                "reason": "stop",
                "cost": 0.012,
                "tokens": {"input": 120_000, "output": 0, "reasoning": 0, "cache": {"read": 0, "write": 0}}
            }
        }));
        let done = serve.normal.finish(false, Some(0), "", false);
        let usd = done.last().unwrap().payload["usage"]["usd"].as_f64().unwrap();
        assert!((usd - 0.06).abs() < 1e-9, "got {usd}, expected 0.06 (tiered price)");
    }
}

#[cfg(test)]
mod thinking_tests {
    use super::*;

    fn told(serve: &mut Serve, kind: &str, properties: Value) {
        serve.accept(&json!({"type": kind, "properties": properties})).unwrap();
    }

    /// As OpenCode 1.19.5 writes a thought: the part, its words, then the part again with its end.
    fn thinking(cancelled: bool, ends: bool) -> Vec<Event> {
        let mut serve = Serve::new(Command::new("opencode"), Arc::new(AtomicBool::new(cancelled)));
        serve.session = "ses_1".into();
        let part = |text: &str, time: Value| json!({"sessionID":"ses_1","part":{"id":"prt_1","messageID":"msg_a","sessionID":"ses_1","type":"reasoning","text":text,"time":time}});
        told(&mut serve, "message.updated", json!({"info":{"id":"msg_a","role":"assistant","sessionID":"ses_1"}}));
        told(&mut serve, "message.part.updated", part("", json!({"start":1})));
        for words in ["Nine are left. ", "He buys eighteen."] {
            told(&mut serve, "message.part.delta", json!({"sessionID":"ses_1","messageID":"msg_a","partID":"prt_1","field":"text","delta":words}));
        }
        if ends {
            told(&mut serve, "message.part.updated", part("Nine are left. He buys eighteen.", json!({"start":1,"end":9})));
        }
        serve.finish(None);
        serve.queued.drain(..).collect()
    }

    #[test]
    fn a_thought_is_kept_once_whether_it_ended_or_stop_cut_it_short() {
        for (cancelled, ends) in [(false, true), (true, true), (true, false)] {
            let events = thinking(cancelled, ends);
            let thought: Vec<_> = events.iter().filter(|e| e.payload["stepKind"] == "reasoning").map(|e| (e.kind.as_str(), e.payload["message"].as_str())).collect();
            assert_eq!(
                thought,
                [("step.started", None), ("step.completed", Some("Nine are left. He buys eighteen."))],
                "cancelled {cancelled}, ended {ends}"
            );
            assert!(events.iter().all(|e| e.kind != "message.delta"), "a thought is not the reply");
            assert_eq!(events.last().unwrap().kind == "run.cancelled", cancelled);
        }
    }
}

#[cfg(test)]
mod overflow_words_tests {
    use super::*;

    /// SOAK-NOTES row 2b: an overflow the engine notices before any record is read (it was busy while the burst came)
    /// ends in Electron's sentence, as it does when the reader noticed first, never in words of its own nor with the
    /// server's last words after it. Those go to the process's stderr after the sentence, as opencode-serve-run.ts's
    /// `finish` keeps `why` and the server's tail.
    #[test]
    fn an_overflow_seen_before_any_record_says_electrons_sentence() {
        let said = super::super::opencode_events::OUTPUT_LIMIT_MESSAGE;
        let mut serve = Serve::new(Command::new("opencode"), Arc::new(AtomicBool::new(false)));
        let server = Process::spawn(Command::new("sh").args(["-c", "echo server log >&2; exec sleep 30"])).unwrap();
        let tail = server.stderr.clone();
        crate::load_waits::wait_for("the server's stderr", || crate::invariants::lock(&tail).contains("server log"));
        serve.process = Some(server);
        serve.overflow.store(true, Ordering::Relaxed);
        let mut last = None;
        while let Some(e) = serve.next_event().unwrap() {
            last = Some(e);
        }
        let last = last.expect("the run ends");
        assert_eq!(last.kind, "run.failed", "{:?}", last.payload);
        assert_eq!(last.payload["message"], said);
        assert_eq!(last.payload["process"]["stderr"], format!("{said}\nserver log"));
        assert_eq!(last.payload["process"]["outputLimitExceeded"], true, "{:?}", last.payload);
    }
}

#[cfg(test)]
mod split_secret_tests {
    use super::*;

    /// Review of Soak fixes 1 (the dot, finding 1): a key that arrives split across two paced partials must not reach the
    /// records whole across the two of them. The first piece is too short to be a key; the second piece alone is not one
    /// either, so only scrubbing the whole text so far catches it.
    #[test]
    fn a_key_split_across_two_partials_never_reaches_the_records_in_pieces() {
        let mut serve = Serve::new(Command::new("opencode"), Arc::new(AtomicBool::new(false)));
        serve.roles.insert("m1".into(), "assistant".into());
        let mut text = HeldText::keeping(PART_END);
        text.push("here it is: sk-ant-oat01-QQQQ"); // public-guard: allow
        serve.parts.insert("p1".into(), Part { kind: "text".into(), message: "m1".into(), synthetic: false, text, last: None, sent: String::new() });
        serve.partial("p1", true);
        let rest = "Q".repeat(36);
        serve.parts.get_mut("p1").unwrap().text.push(&rest);
        serve.partial("p1", true);
        let written: String = serve.queued.iter().map(|e| e.payload.to_string()).collect();
        assert!(!serve.queued.is_empty(), "both partials were written");
        assert!(!written.contains(&rest), "the key's second piece reached the records raw: {written}");
    }
}

#[cfg(all(test, unix))]
#[path = "opencode_serve_read_error_tests.rs"]
mod read_error_tests;

#[cfg(all(test,unix))]
#[path = "opencode_cloud_tests.rs"]
mod cloud_tests;

#[cfg(all(test,unix))]
pub(crate) use cloud_tests::SERVER as CLOUD_TEST_SERVER;
