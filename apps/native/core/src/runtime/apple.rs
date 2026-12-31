//! APPLE INTELLIGENCE, ON THIS MAC (17 Nov 2026). Colin, passing on a friend's question: "could you add Siri AI to
//! Locust?" Siri itself takes no messages from another app, but the model behind Apple Intelligence does: since macOS
//! 26 any app may ask it through Foundation Models, on the Mac itself, free, with no account and nothing sent away.
//!
//! The framework is Swift's alone, so a small helper (`helpers/apple-model/main.swift`, built by `build.rs` and
//! embedded here) asks it: one JSON request on stdin, the answer as JSON lines on stdout. The model reads about 8,000
//! tokens at a time, too few for a coding agent's instructions and tools (OpenCode's alone are ~13,000), so this runtime
//! only talks: no tools, Ask (and Plan) only. It keeps no session: every follow-up starts cold and is told what was said
//! (`carry_on::compose_cold_follow_up`), which is what a runtime without a thread id gets.
use super::process::Control;
use super::{Event, Runtime, Turn};
use crate::approval::Mode;
use crate::runtime::events::{evidence_of, text};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{self, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

pub const APPLE_RUNTIME: &str = "apple";
pub const APPLE_DISPLAY_NAME: &str = "Apple Intelligence";
pub const APPLE_MODEL: &str = "apple-on-device";
pub const APPLE_MODEL_NAME: &str = "On-device model";
const MAX_LINE: u64 = 1024 * 1024;
/// Matches Electron's default process runner queue cap (`records::MAX_QUEUED_RECORDS`, 2,048).
pub const MAX_QUEUED_RECORDS: usize = super::records::MAX_QUEUED_RECORDS;
pub const OVERFLOW_MESSAGE: &str = "Apple's on-device model sent more than Locust could record, so the run was stopped rather than leave a gap in its record.";

/// What a person reads when the model is not there, by the reason Foundation Models gives.
pub fn unavailable_words(reason: &str) -> &'static str {
    match reason {
        "appleIntelligenceNotEnabled" => {
            "Apple Intelligence is turned off on this Mac. Turn it on in System Settings, under Apple Intelligence & Siri."
        }
        "modelNotReady" => "Apple's on-device model is still downloading. Try again once it is ready.",
        "deviceNotEligible" => "This Mac cannot run Apple Intelligence.",
        _ => "Apple's on-device model is not available on this Mac.",
    }
}

/// What a person reads when the model would not or could not answer, by the kind the helper names.
pub fn failure_words(kind: &str, reason: Option<&str>) -> String {
    match kind {
        "contextSizeExceeded" => "This is more than Apple's on-device model can read at once (about 8,000 tokens, with \
            what was said before). Start a new conversation, or carry on with another teammate."
            .into(),
        "guardrailViolation" => "Apple's on-device model would not answer this: its safety rules stopped it.".into(),
        "refusal" => "Apple's on-device model declined to answer this.".into(),
        "unsupportedLanguageOrLocale" => "Apple's on-device model does not read this language yet.".into(),
        "rateLimited" => "Apple's on-device model is busy. Try again in a moment.".into(),
        "assetsUnavailable" => unavailable_words("modelNotReady").into(),
        "unavailable" => unavailable_words(reason.unwrap_or_default()).into(),
        _ => "Apple's on-device model could not answer.".into(),
    }
}

/// What Apple's model is told before the conversation. Not Locust's usual brief: its rules for the tags an agent writes
/// (`<locust-ask>`, `<locust-memory>`, `<locust-next>`, shares, files) and its folder and roster sections cost much of
/// the 8,000 tokens this model reads, and a model this small copies the tags into its answers as words (measured
/// 17 Nov: asked what a git branch is, it answered and then wrote out a `<locust-ask>` with the template's own
/// placeholders). So: who it is, what it cannot do, the teammate's own instructions, then what was said.
pub fn brief(name: &str, role: &str, instructions: Option<&str>, words: &str) -> String {
    let mut out = format!(
        "You are {name}, a teammate in Locust{}. You run on Apple's on-device model, on this Mac. You can only talk: you \
         cannot read or change files, run commands, or open web pages, so never say you did. Answer plainly and briefly, \
         in the person's language.",
        if role.trim().is_empty() { String::new() } else { format!(" ({})", role.trim()) }
    );
    if let Some(own) = instructions.map(str::trim).filter(|i| !i.is_empty()) {
        out.push_str("\n\nYour instructions from the person:\n");
        out.push_str(own);
    }
    out.push_str("\n\n");
    out.push_str(words);
    out
}

/// The one line the helper reads on stdin: the whole prompt Locust composed, brief and what was said included
/// (apple-model.ts `appleRequestLine`).
pub fn request_line(prompt: &str) -> String {
    format!("{}\n", json!({ "prompt": prompt }))
}

// ---- the helper, embedded -----------------------------------------------------------------------------------------

#[cfg(apple_helper)]
static HELPER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/locust-apple-model"));

/// The helper on disk, written from the copy this build carries the first time it is needed. An error where this build
/// carries none: not a Mac, or built without Swift.
#[cfg(apple_helper)]
pub fn helper_path() -> io::Result<PathBuf> {
    place_helper(&std::env::temp_dir(), HELPER)
}

/// `bytes` as a program in `folder`, named for what it holds: kept while it is byte for byte the same, else written anew.
#[cfg(any(apple_helper, all(test, unix)))]
pub(crate) fn place_helper(folder: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::AtomicU64;
    // Two threads may both find it missing: each writes a copy of its own, and either one's rename is the whole file.
    static STAGED: AtomicU64 = AtomicU64::new(0);
    let digest = Sha256::digest(bytes);
    let short: String = digest.iter().take(6).map(|b| format!("{b:02x}")).collect();
    let path = folder.join(format!("locust-apple-model-{short}"));
    if std::fs::read(&path).is_ok_and(|on_disk| on_disk == bytes) {
        return Ok(path);
    }
    let staged = path.with_extension(format!("{}-{}.part", std::process::id(), STAGED.fetch_add(1, Ordering::Relaxed)));
    {
        let mut file = std::fs::File::create(&staged)?;
        file.write_all(bytes)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&staged, &path)?;
    Ok(path)
}

#[cfg(not(apple_helper))]
pub fn helper_path() -> io::Result<PathBuf> {
    Err(io::Error::other(unavailable_words("")))
}

/// What the helper's `--probe` said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    Available { context: u64 },
    Unavailable { reason: String },
}

impl Probe {
    /// Not there, for a reason nobody knows: no helper to ask, or one that could not say.
    fn unknown() -> Self {
        Self::Unavailable { reason: "unknown".into() }
    }
}

/// Reads a `--probe` answer. Anything else (a helper that would not start, on a Mac too old for the framework, says
/// nothing JSON) is unavailable.
pub fn read_probe(stdout: &str) -> Probe {
    let value: Value =
        stdout.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find(Value::is_object).unwrap_or(Value::Null);
    if value["available"] == true {
        Probe::Available { context: value["contextSize"].as_u64().unwrap_or(0) }
    } else {
        Probe::Unavailable { reason: value["reason"].as_str().unwrap_or("unknown").to_owned() }
    }
}

/// How long the helper may take to say whether the model is there (apple-model.ts `runAppleProbe`): ten seconds, as every
/// other agent's check.
pub const PROBE_LIMIT: Duration = crate::agents::PROBE_TIMEOUT;

/// Asks a helper whether the model is there. One that will not start, or has not answered within `limit` (it is ended
/// then, so a stuck helper never holds the model list or the agents screen), could not say.
pub(crate) fn ask_probe(helper: &Path, limit: Duration) -> Probe {
    crate::agents::run_bounded(helper, &["--probe"], limit).map_or_else(Probe::unknown, |answer| read_probe(&answer.stdout))
}

/// A helper, and what its probe said (apple-model.ts `createAppleModelHost`): asked once, and the same answer after,
/// until the person asks again.
pub(crate) struct Host {
    helper: Option<PathBuf>,
    asked: std::sync::Mutex<Option<Probe>>,
    again: AtomicBool,
}

impl Host {
    pub(crate) fn new(helper: Option<PathBuf>) -> Self {
        Self { helper, asked: std::sync::Mutex::new(None), again: AtomicBool::new(false) }
    }

    pub(crate) fn probe(&self) -> Probe {
        let Some(helper) = &self.helper else { return Probe::unknown() };
        let mut asked = crate::invariants::lock(&self.asked);
        if self.again.swap(false, Ordering::AcqRel) {
            *asked = None;
        }
        asked.get_or_insert_with(|| ask_probe(helper, PROBE_LIMIT)).clone()
    }

    /// Its words say "turn it on" and "try again once it is ready": Check again has to look again.
    pub(crate) fn ask_again(&self) {
        self.again.store(true, Ordering::Release);
    }
}

static THIS_MAC: LazyLock<Host> = LazyLock::new(|| Host::new(helper_path().ok()));

/// Whether Apple's model can answer on this Mac, asked once a launch: a probe costs a process start.
pub fn probe() -> Probe {
    THIS_MAC.probe()
}

/// The person asked for every agent again: a model that was not there may be by now, and one that was may be off.
pub fn ask_again() {
    THIS_MAC.ask_again();
}

pub fn available() -> bool {
    matches!(probe(), Probe::Available { .. })
}

/// One short question to the model outside any conversation: its whole answer, or none when it gave none within
/// `limit` (the helper is ended then) or said it could not.
pub(crate) fn ask_once(helper: &Path, instructions: &str, prompt: &str, limit: Duration) -> Option<String> {
    use std::process::Stdio;
    let mut child = Command::new(helper).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let line = format!("{}\n", json!({ "instructions": instructions, "prompt": prompt }));
    // Dropped at the end of the statement: the helper reads to the end of its input.
    let sent = child.stdin.take().is_some_and(|mut input| input.write_all(line.as_bytes()).is_ok());
    let mut output = child.stdout.take()?;
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut all = String::new();
        let _ = std::io::Read::read_to_string(&mut output, &mut all);
        let _ = tell.send(all);
    });
    let all = if sent { told.recv_timeout(limit).ok() } else { None };
    let _ = child.kill();
    let _ = child.wait();
    all?.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["type"] == "done")
        .and_then(|v| v["text"].as_str().map(str::to_owned))
}

/// The modes this runtime runs in: it has no tools, so Ask, and Plan, which runs wherever Ask does (`modeRunsOn`).
pub fn refuse_mode(mode: Mode) -> Option<&'static str> {
    (!matches!(mode, Mode::Ask | Mode::Plan)).then_some(
        "Apple's on-device model only talks: it cannot read or change files, so it runs in Ask mode only.",
    )
}

pub fn command(mode: Mode) -> io::Result<Command> {
    if let Some(words) = refuse_mode(mode) {
        return Err(io::Error::other(words));
    }
    Ok(Command::new(helper_path()?))
}

// ---- reading the helper's lines -------------------------------------------------------------------------------------

#[derive(Default)]
pub struct AppleNormalizer {
    pub ended: bool,
    said: String,
    step_open: bool,
    done: bool,
    failure: Option<(String, Option<String>)>,
    /// The helper closed its input before it had read the whole request.
    undelivered: bool,
    records: u64,
    /// What the program said on stderr, for the run's last event (process-runner.ts keeps every runtime's).
    pub stderr: Option<super::records::KeptStderr>,
}

impl AppleNormalizer {
    fn event(kind: &str, payload: Value) -> Event {
        Event { kind: kind.into(), payload, thread: None }
    }

    fn open_step(&mut self, out: &mut Vec<Event>, kind: &str) {
        if !self.step_open {
            self.step_open = true;
            out.push(Self::event("step.started", json!({"stepKind": "turn", "evidence": evidence_of(kind, None)})));
        }
    }

    pub fn accept(&mut self, line: &Value) -> Vec<Event> {
        if self.ended {
            return vec![];
        }
        self.records += 1;
        let kind = line["type"].as_str().unwrap_or_default();
        let words = line["text"].as_str().unwrap_or_default();
        let mut out = Vec::new();
        match kind {
            "delta" if !words.is_empty() => {
                self.open_step(&mut out, kind);
                self.said.push_str(words);
                out.push(Self::event(
                    "message.delta",
                    json!({"itemId": "msg_0", "operation": "append", "text": text(words, 131_072), "final": false, "evidence": evidence_of(kind, None)}),
                ));
            }
            "replace" => {
                self.open_step(&mut out, kind);
                self.said = words.to_owned();
                out.push(Self::event(
                    "message.delta",
                    json!({"itemId": "msg_0", "operation": "replace", "text": text(words, 131_072), "final": false, "evidence": evidence_of(kind, None)}),
                ));
            }
            "done" => {
                self.open_step(&mut out, kind);
                self.done = true;
                let whole = if words.is_empty() { self.said.clone() } else { words.to_owned() };
                if !whole.is_empty() {
                    out.push(Self::event(
                        "message.delta",
                        json!({"itemId": "msg_0", "operation": "replace", "text": text(&whole, 131_072), "final": true, "evidence": evidence_of(kind, None)}),
                    ));
                }
                out.push(Self::event("step.completed", json!({"stepKind": "turn", "evidence": evidence_of(kind, None)})));
                self.step_open = false;
            }
            "error" => {
                self.failure = Some((
                    line["kind"].as_str().unwrap_or("other").to_owned(),
                    line["reason"].as_str().map(str::to_owned),
                ));
            }
            _ => {}
        }
        out
    }

    /// The run's last event, once the helper has exited (or was stopped).
    pub fn finish(&mut self, cancelled: bool, exit_code: Option<i32>) -> Vec<Event> {
        self.finish_with_control(cancelled, exit_code, None)
    }

    pub(crate) fn finish_with_control(
        &mut self,
        cancelled: bool,
        exit_code: Option<i32>,
        control_failure: Option<&str>,
    ) -> Vec<Event> {
        if self.ended {
            return vec![];
        }
        self.ended = true;
        let (said, cut) = self.stderr.as_ref().map(|kept| kept.said()).unwrap_or_default();
        let process = json!({
            "exitCode": exit_code.map(Value::from).unwrap_or(Value::Null),
            "signal": null, "stderr": text(&said, 16_384), "stderrTruncated": cut,
            "recordCount": self.records, "inputDeliveryFailed": self.undelivered,
        });
        if cancelled {
            return vec![Self::event("run.cancelled", json!({"process": process}))];
        }
        if self.done && self.failure.is_none() && control_failure.is_none() && exit_code == Some(0) {
            return vec![Self::event("run.completed", json!({"process": process}))];
        }
        let message = match (&self.failure, control_failure) {
            (Some((kind, reason)), _) => failure_words(kind, reason.as_deref()),
            (None, Some(msg)) => msg.to_owned(),
            (None, None) if self.done => format!(
                "Apple's on-device model answered, then its helper exited with code {}.",
                exit_code.map(|c| c.to_string()).unwrap_or_else(|| "null".into())
            ),
            (None, None) => "Apple's on-device model stopped before it answered.".into(),
        };
        vec![Self::event(
            "run.failed",
            json!({"kind": "process-failed", "message": text(&message, 16_384), "runtimeTerminal": if self.done {"completed"} else {"failed"}, "process": process}),
        )]
    }
}

// ---- the process ----------------------------------------------------------------------------------------------------

/// An invalid JSON record is recoverable. Pipe/read errors and oversized records remain fatal.
enum HelperRecord {
    Json(Value),
    Malformed,
}

pub struct Apple {
    child: super::process::OwnedChild,
    control: Arc<Control>,
    lines: Receiver<io::Result<HelperRecord>>,
    normal: AppleNormalizer,
    queued: VecDeque<Event>,
    stopping: Option<Instant>,
    cancel: Option<Arc<AtomicBool>>,
    exited: bool,
    exit_code: Option<i32>,
}

fn err(message: impl ToString) -> io::Error {
    io::Error::other(message.to_string())
}

impl Apple {
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        let mut child = super::process::spawn_runtime(command, Stdio::piped(), Stdio::piped())?;
        let stderr = super::records::KeptStderr::of(&mut child);
        let control = Arc::new(Control::default());
        control.watch(&child);
        let output = child.stdout.take().expect("spawn configured this pipe and it has not been taken");
        let (tx, lines) = mpsc::sync_channel(MAX_QUEUED_RECORDS);
        let reader_control = control.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                match super::process::read_line(&mut reader, &mut line) {
                    Ok(0) => break,
                    Ok(_) if line.len() as u64 > MAX_LINE => {
                        eprintln!("Apple's helper sent a line longer than {MAX_LINE} bytes.");
                        reader_control.fail(OVERFLOW_MESSAGE);
                        break;
                    }
                    Ok(_) => {
                        let trimmed = String::from_utf8_lossy(&line);
                        let trimmed = trimmed.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let record = match serde_json::from_str::<Value>(trimmed) {
                            Ok(value) => HelperRecord::Json(value),
                            // Keep the position, not the unreadable output or the parser's error.
                            Err(_) => HelperRecord::Malformed,
                        };
                        match tx.try_send(Ok(record)) {
                            Ok(()) => {}
                            Err(mpsc::TrySendError::Full(_)) => {
                                reader_control.fail(OVERFLOW_MESSAGE);
                                break;
                            }
                            Err(mpsc::TrySendError::Disconnected(_)) => break,
                        }
                    }
                    Err(e) => {
                        reader_control.fail(format!("Locust could not read what Apple's on-device model sent: {e}"));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            child,
            control,
            lines,
            normal: AppleNormalizer { stderr: Some(stderr), ..Default::default() },
            queued: VecDeque::new(),
            stopping: None,
            cancel: None,
            exited: false,
            exit_code: None,
        })
    }

    pub fn with_cancel(mut self, flag: Arc<AtomicBool>) -> Self {
        self.cancel = Some(flag);
        self
    }

    fn cancelled(&self) -> bool {
        crate::run_cli::interrupted() || self.cancel.as_ref().is_some_and(|f| f.load(Ordering::Relaxed))
    }

    fn poll_exit(&mut self) {
        if !self.exited
            && let Ok(Some(status)) = self.control.try_wait(&mut self.child)
        {
            self.exited = true;
            self.exit_code = status.code();
        }
    }

    fn await_exit(&mut self, budget: Duration) {
        let deadline = Instant::now() + budget;
        while !self.exited && Instant::now() < deadline {
            self.poll_exit();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.poll_exit();
    }

    fn accept_record(&mut self, record: HelperRecord) {
        match record {
            HelperRecord::Json(value) => self.queued.extend(self.normal.accept(&value)),
            HelperRecord::Malformed => {
                self.normal.records += 1;
                self.queued.push_back(AppleNormalizer::event("adapter.diagnostic", json!({
                    "level": "warning",
                    "code": "apple.malformed_record",
                    "message": "A line from Apple's on-device model could not be read.",
                    "terminal": false,
                    "evidence": evidence_of("malformed", None),
                })));
            }
        }
    }

    fn finish(&mut self) {
        let cancelled = self.stopping.is_some() || self.cancelled();
        let control_failure = self.control.failure();
        self.queued
            .extend(self.normal.finish_with_control(cancelled, self.exit_code, control_failure.as_deref()));
    }
}

impl Runtime for Apple {
    fn start(&mut self, turn: &Turn) -> io::Result<()> {
        if let Some(words) = refuse_mode(turn.mode) {
            return Err(err(words));
        }
        if turn.prompt.trim().is_empty() {
            return Err(err("Prompt must be nonempty"));
        }
        if let Some(stderr) = &mut self.normal.stderr {
            stderr.hide(&turn.prompt);
        }
        // The request goes in whole, then stdin closes: the helper reads to its end.
        let mut stdin = self.child.stdin.take().ok_or_else(|| err("Apple's on-device model helper has no input"))?;
        match stdin.write_all(request_line(&turn.prompt).as_bytes()) {
            // It went before reading it all (it could not start, or gave up): how it ended says why, not a broken pipe.
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => self.normal.undelivered = true,
            written => written?,
        }
        drop(stdin);
        Ok(())
    }

    fn next_event(&mut self) -> io::Result<Option<Event>> {
        if self.normal.ended {
            return Ok(self.queued.pop_front());
        }
        if let Some(e) = self.queued.pop_front() {
            return Ok(Some(e));
        }
        if self.stopping.is_some_and(|t| t.elapsed() >= Duration::from_secs(5)) {
            self.control.force(&self.child);
            self.finish();
            return Ok(self.queued.pop_front());
        }
        if self.control.failure().is_some() {
            self.await_exit(Duration::from_millis(500));
            self.finish();
            return Ok(self.queued.pop_front());
        }
        match self.lines.recv_timeout(super::line_wait()) {
            Ok(Ok(record)) => {
                self.accept_record(record);
                Ok(self.queued.pop_front())
            }
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => {
                while let Ok(Ok(record)) = self.lines.try_recv() {
                    self.accept_record(record);
                }
                self.await_exit(Duration::from_millis(500));
                self.finish();
                Ok(self.queued.pop_front())
            }
        }
    }

    fn stop(&mut self) -> io::Result<()> {
        if self.stopping.is_none() {
            let now = Instant::now();
            self.stopping = Some(now);
            self.control.cancel_at(now + Duration::from_secs(5));
            self.control.interrupt(&self.child);
        }
        Ok(())
    }
}

impl Drop for Apple {
    fn drop(&mut self) {
        self.control.close_and_reap(&mut self.child);
    }
}
