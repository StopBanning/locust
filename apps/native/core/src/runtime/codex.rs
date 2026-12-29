type ApprovalLifecycle = Arc<Mutex<Option<(Arc<Channel>, String, Option<String>, Option<String>)>>>;
use super::process::Control;
use super::{Event, Runtime, Steer, Turn, events::Normalizer};
use crate::approval::{Channel, Mode};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{self, BufReader, Write},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant},
};
const MAX_LINE: u64 = 8 * 1024 * 1024;
/// Electron's `codex-app-server-run.ts` `DEFAULT_MAX_QUEUED_RECORDS` (4,096): a server that floods faster than the
/// ledger can write ends the run rather than grow without limit or silently drop records.
pub const MAX_QUEUED_RECORDS: usize = 4_096;
/// How long the reader waits with the queue full while the run loop takes nothing from it, before the run is stopped
/// for its pace. Electron reads the server's lines on the run loop's own thread, so a loop at work never falls behind
/// its reader (the queue grows only while the loop waits for its disk, and codex-mission.ts:1233 bounds that wait);
/// here the reader is a thread of its own, so it waits for room while the loop drains, and the server waits on its pipe.
const STALLED_WITHIN: Duration = Duration::from_secs(2);
/// Electron's `codex-app-server-run.ts` overflow words.
pub const OVERFLOW_MESSAGE: &str = "Codex sent output faster than Locust could record it, so the run was stopped rather than leave a gap in its record. Sending it again usually works.";
/// The words for a line past the size limit: Locust saw that cause itself, so the server's stderr is not added to it.
const LINE_TOO_LONG: &str = "Codex JSON-RPC line exceeds 8 MiB";
/// app-server.ts `unknown-response`: an answer to no request Locust made is said, not dropped, since a stream that has
/// lost its place would otherwise go unnoticed.
pub const UNKNOWN_RESPONSE: &str = "A response arrived for an unknown request.";
/// How long a request may go unanswered (app-server.ts `requestTimeoutMs`).
const ANSWER_WITHIN: Duration = Duration::from_secs(60);
/// How long a goal request waits: a reopened thread asks before its turn starts, so a server that never answers holds
/// the turn this long at most.
const GOAL_ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// How long a steer waits for the server to say whether it took it (a2.10 `steer`).
const STEER_ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// One line off the server's stdout: a message, or a line that is not JSON (app-server.ts `unparsable-line`), which is
/// said and skipped rather than ending the run.
enum Wire {
    Message(Value),
    Malformed(String),
}
/// Only a raw, identified app-server terminal notification is evidence that
/// the remote child ended. A local pipe closing or a watchdog firing is not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloudEnd { Unknown, Confirmed }

struct CloudWire {
    folder: std::path::PathBuf,
    turn: Option<String>,
    early: Vec<Value>,
    early_bytes: usize,
    awaiting: bool,
    end: CloudEnd,
    closing: Option<&'static AtomicBool>,
}

pub struct Codex {
    cloud: Option<CloudWire>,
    child: super::process::OwnedChild,
    /// The end of the server's stderr (app-server-process.ts, N10): always drained, its last 4,096 characters kept.
    stderr: Arc<Mutex<String>>,
    stderr_reader: Option<std::thread::JoinHandle<()>>,
    input: SyncSender<Vec<u8>>,
    control: Arc<Control>,
    lines: Receiver<io::Result<Wire>>,
    /// The run loop is waiting for the person to answer a card, and takes no lines meanwhile.
    at_a_card: Arc<AtomicBool>,
    normal: Normalizer,
    compact_limit_override: bool,
    queued: VecDeque<Event>,
    request_id: u64,
    stopping: Option<Instant>,
    /// Set by a host (the window) that wants the handshake abandoned; the CLI uses `run_cli::interrupted`.
    cancel: Option<Arc<AtomicBool>>,
    /// A stop was asked before the turn id was known; the interrupt goes out as soon as it is.
    interrupt_owed: bool,
    approvals: Option<Arc<Channel>>,
    mission_id: String,
    run_id: String,
    mode: Mode,
    approval_lifecycle: ApprovalLifecycle,
    changes_by_item: Arc<Mutex<HashMap<String, Vec<crate::approval_patch::FileChangeRecord>>>>,
    /// Where the run works: a fileChange row's paths are said relative to it (codex-mission.ts `runCwd`).
    folder: String,
    /// Config for this thread only, laid over the person's own (codex-app-server-run.ts `threadConfig`): Locust's
    /// command guard. Nothing is written to their config.toml.
    thread_config: Option<Value>,
    /// Fork the resumed thread (`thread/fork`) instead of resuming it (`thread/resume`), for a side question.
    fork: bool,
    /// The run opened a conversation of its own (`thread/start`), which Codex saves only once its first turn begins.
    opened_new: bool,
    slash: Option<String>,
    /// Sealed run (`SlotOrigin.sealed`, e.g. Scout's look): no tools, no shell, no web search, no connectors.
    sealed: bool,
    /// The items the person declined in this run, copied from the channel as each answer comes back: the reader thread
    /// releases the channel on `turn/completed` before the item's own `item/completed` is read here.
    declined: HashSet<String>,
    /// Reasons the person gave for a denial, owed to the run as its next input once the reply has gone (index.ts
    /// `onDeniedSaying`): Codex's reject has no room for them.
    owed_reasons: Vec<String>,
    /// Our `turn/steer` requests still unanswered: a refusal of one is said, so the reason does not vanish.
    steer_ids: HashSet<u64>,
    /// A request from the server read and not yet answered: handed back once as no event, so the run loop writes what
    /// the agent said before it (`asks_next`), then answered on the next call.
    asking: Option<Value>,
    /// Requests whose answers are no longer waited for (`turn/interrupt`, sent without waiting; a steer not answered in
    /// time): their answers are expected, not unknown.
    fired: HashSet<u64>,
    name: Option<crate::conversation_names::AgentName>,
    /// How long a request may go unanswered before the run gives up on it.
    answer_within: Duration,
    /// A Plan turn's brief as it was before Codex's own plan mode (round 32, Colin's ask 50): told to plan and taught
    /// the ask block, for an app server that refuses `collaborationMode`.
    plan_fallback: Option<String>,
}

/// A typed sign-in refusal from the app server; the body of the RPC error never enters the ledger.
#[derive(Debug)]
struct SignInRefusal(String);

impl std::fmt::Display for SignInRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
}

impl std::error::Error for SignInRefusal {}

fn err(message: impl ToString) -> io::Error {
    io::Error::other(message.to_string())
}

/// What became of a line handed to the run loop.
enum Queued {
    Taken,
    /// The queue stayed full, the loop taking nothing from it, for `STALLED_WITHIN`.
    Stalled,
    /// The run loop is gone.
    Gone,
}

/// Hand a line to the run loop. With the queue full the reader waits for room, and the server's pipe fills behind it,
/// so the server waits: as long as the loop takes lines, since each one taken makes room. A line that finds none in
/// `STALLED_WITHIN` means the loop took nothing all that while: it is not draining, and the run is stopped rather than
/// leave a gap in its record. While the person decides on a card nothing is taken, and that is no stall: the server
/// waits on its pipe until the card is answered.
fn queue(tx: &SyncSender<io::Result<Wire>>, mut value: io::Result<Wire>, at_a_card: &AtomicBool) -> Queued {
    let mut since = Instant::now();
    loop {
        match tx.try_send(value) {
            Ok(()) => return Queued::Taken,
            Err(mpsc::TrySendError::Disconnected(_)) => return Queued::Gone,
            Err(mpsc::TrySendError::Full(back)) => value = back,
        }
        if at_a_card.load(Ordering::Acquire) {
            since = Instant::now();
        }
        if since.elapsed() >= STALLED_WITHIN {
            return Queued::Stalled;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
impl Codex {
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        Self::spawn_inner(command, None)
    }
    #[allow(dead_code)] // Guarded transport is not mounted yet.
    pub(crate) fn spawn_cloud(command: &mut Command, folder: std::path::PathBuf) -> io::Result<Self> {
        Self::spawn_inner(command, Some(CloudWire {
            folder, turn: None, early: Vec::new(), early_bytes: 0, awaiting: false,
            end: CloudEnd::Unknown, closing: None,
        }))
    }
    fn spawn_inner(command: &mut Command, cloud: Option<CloudWire>) -> io::Result<Self> {
        let remote = cloud.is_some();
        let compact_limit_override = command.get_args().any(|arg|
            arg.to_str().is_some_and(|arg| arg.starts_with("model_auto_compact_token_limit=")));
        let mut child = if remote {
            super::process::spawn(command,Stdio::piped(),Stdio::null())?
        } else {
            super::process::spawn_runtime(command,Stdio::piped(),Stdio::piped())?
        };
        let (stderr, stderr_reader) = if remote {
            // gh/ssh may print credentials or sign-in addresses to stderr. Do not retain them.
            (Arc::new(Mutex::new(String::new())), None)
        } else {
            let (tail, reader) = super::process::stderr_end(
            child
                .stderr
                .take()
                // Invariant: spawn configured this pipe and it has not been taken.
                .expect("spawn configured this pipe and it has not been taken"),
            );
            (tail, Some(reader))
        };
        // spawn configured a piped stdin; no prior take occurs.
        let mut stdin = child
            .stdin
            .take()
            // Invariant: spawn configured this pipe and it has not been taken.
            .expect("spawn configured this pipe and it has not been taken");
        let control = Arc::new(Control::default());
        control.watch(&child);
        let (input, writes) = mpsc::sync_channel::<Vec<u8>>(256);
        let writer_control = control.clone();
        std::thread::spawn(move || {
            for bytes in writes {
                if let Err(e) = stdin.write_all(&bytes).and_then(|_| stdin.flush()) {
                    writer_control.fail(format!("Codex stdin write failed: {e}"));
                    break;
                }
            }
        });
        let approval_lifecycle: ApprovalLifecycle = Arc::new(Mutex::new(None));
        let lifecycle = approval_lifecycle.clone();
        let changes_by_item: Arc<Mutex<HashMap<String, Vec<crate::approval_patch::FileChangeRecord>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let changes_reader = changes_by_item.clone();
        // spawn configured a piped stdout; no prior take occurs.
        let output = child
            .stdout
            .take()
            // Invariant: spawn configured this pipe and it has not been taken.
            .expect("spawn configured this pipe and it has not been taken");
        let (tx, lines) = mpsc::sync_channel(MAX_QUEUED_RECORDS);
        let reader_control = control.clone();
        let at_a_card = Arc::new(AtomicBool::new(false));
        let person_decides = at_a_card.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                let result = super::process::read_line(&mut reader, &mut line);
                let value = match result {
                    Ok(0) => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Codex stdout closed before the turn completed")),
                    Ok(_) if line.len() as u64 > MAX_LINE => {
                        Err(err(LINE_TOO_LONG))
                    }
                    // app-server.ts: a blank line is nothing, and a line that is not JSON is said and skipped.
                    Ok(_) if line.iter().all(u8::is_ascii_whitespace) => continue,
                    Ok(_) => Ok(match serde_json::from_slice::<Value>(&line) {
                        Ok(v) if v.is_object() => Wire::Message(v),
                        _ => Wire::Malformed(String::from_utf8_lossy(&line).trim_end().to_owned()),
                    }),
                    Err(e) => Err(e),
                };
                let terminal = value.is_err();
                if let Ok(Wire::Message(v)) = &value
                    && (!remote || crate::invariants::lock(&lifecycle).as_ref().is_some_and(|(_, _, thread, turn)| {
                        thread.is_some() && super::events::thread_id(&v["params"]) == *thread
                            && turn.as_deref().is_some() && turn.as_deref() == v["params"]["turnId"].as_str()
                    }))
                    && let Some((id, item)) = crate::approval_patch::item_of(&v["params"])
                    && let Some(changes) = crate::approval_patch::file_changes_of(&item)
                {
                    crate::invariants::lock(&changes_reader).insert(id, changes);
                }
                if let Some((channel, mission, thread, turn)) =
                    crate::invariants::lock(&lifecycle).as_ref()
                {
                    let own_end = matches!(&value, Ok(Wire::Message(v)) if v["method"] == "turn/completed"
                            && thread.as_ref().is_some_and(|id| {
                                super::events::thread_id(&v["params"]).as_ref() == Some(id)
                            }) && (!remote || (turn.as_deref().is_some() && turn.as_deref() == v["params"]["turn"]["id"].as_str()
                                && matches!(v["params"]["turn"]["status"].as_str(), Some("completed" | "failed" | "interrupted")))));
                    if terminal || own_end {
                        channel.release(mission);
                    }
                }
                match queue(&tx, value, &person_decides) {
                    Queued::Taken => {}
                    Queued::Stalled => {
                        reader_control.fail(OVERFLOW_MESSAGE);
                        break;
                    }
                    Queued::Gone => break,
                }
                if terminal {
                    break;
                }
            }
        });
        Ok(Self {
            cloud,
            child,
            stderr,
            stderr_reader,
            input,
            control,
            lines,
            at_a_card,
            normal: Normalizer::default(),
            compact_limit_override,
            queued: VecDeque::new(),
            request_id: 0,
            stopping: None,
            cancel: None,
            interrupt_owed: false,
            approvals: None,
            mission_id: String::new(),
            run_id: String::new(),
            mode: Mode::Ask,
            approval_lifecycle,
            changes_by_item,
            folder: String::new(),
            thread_config: None,
            fork: false,
            opened_new: false,
            slash: None,
            sealed: false,
            declined: HashSet::new(),
            owed_reasons: Vec::new(),
            steer_ids: HashSet::new(),
            asking: None,
            fired: HashSet::new(),
            answer_within: ANSWER_WITHIN,
            plan_fallback: None,
            name: None,
        })
    }
    /// What the conversation is called in Locust, for Codex's own list of conversations (`thread/name/set`).
    pub fn with_name(mut self, name: Option<crate::conversation_names::AgentName>) -> Self {
        self.name = name;
        self
    }
    /// What a Plan turn is told instead when the app server refuses its collaboration mode.
    pub fn with_plan_fallback(mut self, told: Option<String>) -> Self {
        self.plan_fallback = told;
        self
    }
    pub fn with_thread_config(mut self, config: Option<Value>) -> Self {
        self.thread_config = config;
        self
    }
    pub fn with_fork(mut self, fork: bool) -> Self {
        self.fork = fork;
        self
    }
    pub fn with_sealed(mut self, sealed: bool) -> Self {
        self.sealed = sealed;
        self
    }
    /// One of Codex's own commands the person typed (0.428): `review` and `compact` go as the requests its own terminal
    /// sends instead of a turn.
    pub fn with_command(mut self, name: Option<String>) -> Self {
        self.slash = name.filter(|n| matches!(n.as_str(), "review" | "compact"));
        self
    }
    pub fn with_cancel(mut self, flag: Arc<AtomicBool>) -> Self {
        self.cancel = Some(flag);
        self
    }
    pub(crate) fn with_cloud_closing(mut self, flag: &'static AtomicBool) -> Self {
        if let Some(cloud) = &mut self.cloud { cloud.closing = Some(flag); }
        self
    }
    fn cancelled(&self) -> bool {
        self.cloud.as_ref().and_then(|c| c.closing).is_some_and(|f| f.load(Ordering::Acquire))
            || crate::run_cli::interrupted()
            || self
                .cancel
                .as_ref()
                .is_some_and(|f| f.load(Ordering::Relaxed))
    }
    pub(super) fn send(&mut self, v: Value) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(&v)?;
        bytes.push(b'\n');
        match self.input.try_send(bytes) {
            Ok(()) => Ok(()),
            Err(e) => {
                let message = format!("Codex stdin queue unavailable; terminating run: {e}");
                self.control.fail(&message);
                Err(err(message))
            }
        }
    }
    pub(super) fn receive(&mut self) -> io::Result<Option<Value>> {
        if let Some(message) = self.control.failure() {
            return Err(err(message));
        }
        match self.lines.recv_timeout(super::line_wait()) {
            Ok(Ok(Wire::Message(v))) => Ok(Some(v)),
            Ok(Ok(Wire::Malformed(line))) => {
                let event = self.normal.malformed(if self.cloud.is_some() { "Unrecognised cloud protocol line." } else { &line });
                self.queued.push_back(event);
                Ok(None)
            }
            Ok(Err(e)) => Err(e),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(_) => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Codex transport disconnected")),
        }
    }
    pub(super) fn try_receive(&mut self) -> io::Result<Option<Value>> {
        if let Some(message) = self.control.failure() {
            return Err(err(message));
        }
        loop {
            match self.lines.try_recv() {
                Ok(Ok(Wire::Message(v))) => return Ok(Some(v)),
                // A line that is not JSON is said and skipped, as `receive` does, so draining goes on past it.
                Ok(Ok(Wire::Malformed(line))) => {
                    let event = self.normal.malformed(if self.cloud.is_some() { "Unrecognised cloud protocol line." } else { &line });
                    self.queued.push_back(event);
                }
                Ok(Err(e)) => return Err(e),
                Err(mpsc::TryRecvError::Empty) => return Ok(None),
                Err(mpsc::TryRecvError::Disconnected) => return Err(err("Codex transport disconnected")),
            }
        }
    }
    /// A cancelled local turn would drop its same owned server immediately.
    /// Move that stop before the receipt and wait only a bounded moment for
    /// the actual tree, without changing successful protocol completion.
    #[cfg(test)]
    pub(super) fn terminal_road_for_test(&mut self,road:&str) {
        self.normal.thread=Some("fixture-thread".into());
        self.normal.turn=Some("fixture-turn".into());
        self.queued.extend(self.normal.accept("turn/started",&json!({"threadId":"fixture-thread","turn":{"id":"fixture-turn"}})));
        self.stop().unwrap();
        if road=="force" {self.stopping=Some(Instant::now()-Duration::from_secs(5));}
        if road=="transport" {self.control.fail("fixture transport failed");}
    }
    fn confirm_cancelled_tree(&mut self,event:&mut Event) {
        if self.cloud.is_none()&&event.kind=="run.cancelled" {
            self.control.force(&self.child);
            let result=self.control.await_tree(&mut self.child,super::process::TERMINAL_CONFIRM_BUDGET);
            event.payload["process"]["terminationUnconfirmed"]=json!(!result.confirmed);
        }
    }
    fn transport_failure(&mut self, message: &str) -> Event {
        let message = if self.cloud.is_some() {
            if self.stopping.is_some() { "Your cloud computer did not confirm Stop." }
            else { "The connection to your cloud computer ended." }
        } else { message };
        self.queued.clear();
        let diagnostic = self.normal.diagnostic("native.transport", message);
        let cancelled = self.stopping.is_some() && self.cloud.is_none();
        let mut terminal = self.normal.finish(cancelled, message);
        self.confirm_cancelled_tree(&mut terminal);
        if !cancelled {
            // codex-app-server-run.ts `lose`: the server's own last words after ours, so the card's "last word" is its
            // (N10). A cause Locust saw itself is said alone.
            let said = if message == LINE_TOO_LONG { message.to_owned() } else { self.last_words(message) };
            terminal.payload["process"]["stderr"] = json!(super::events::text(&said, 16384));
            // Locust stopped it for the output's size or pace, and says so (codex-app-server-run.ts `lose(.., true)`).
            if message == LINE_TOO_LONG || message == OVERFLOW_MESSAGE {
                terminal.payload["process"]["outputLimitExceeded"] = json!(true);
            }
        }
        self.queued.push_back(terminal);
        diagnostic
    }
    /// The standing goal the server last said this thread holds (`thread/goal/updated`), none once it said it cleared.
    pub fn standing_goal(&self) -> Option<&super::goal::ThreadGoal> {
        self.normal.goal.as_ref()
    }
    /// The end of the server's stderr as it stands now (`stderrTail`): empty, not missing, for a server that said nothing.
    pub fn stderr_tail(&self) -> String {
        crate::invariants::lock(&self.stderr).clone()
    }
    /// `why`, then on the next line what the server last wrote to stderr, its terminal colour codes taken out; `why`
    /// alone when it wrote nothing. A server that has just died may still be draining, so its pipe is given a moment.
    fn last_words(&mut self, why: &str) -> String {
        if let Some(reader) = &self.stderr_reader {
            let until = Instant::now() + Duration::from_millis(500);
            while !reader.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let tail = self.stderr_tail();
        let said = crate::invariants::regex("\x1b\\[[0-9;?]*[ -/]*[@-~]").replace_all(&tail, "");
        let said = said.trim();
        if said.is_empty() { why.to_owned() } else { format!("{why}\n{said}") }
    }
    fn notification(&mut self, mut v: Value) -> io::Result<()> {
        if let Some(cloud) = &mut self.cloud {
            // The reply to turn/start identifies this turn. Notifications may
            // arrive before that reply, including the terminal one. Keep them
            // bounded and use that authoritative id, not a stale turn/started.
            if cloud.awaiting && v["id"].is_null() && v["method"].is_string() {
                cloud.early_bytes = cloud.early_bytes.saturating_add(serde_json::to_vec(&v)?.len());
                if cloud.early.len() >= MAX_QUEUED_RECORDS || cloud.early_bytes > 16 * 1024 * 1024 {
                    return Err(err("Too many cloud turn notifications before admission."));
                }
                cloud.early.push(v);
                return Ok(());
            }
            if !v["id"].is_null() && matches!(v["method"].as_str(), Some("item/commandExecution/requestApproval" | "item/fileChange/requestApproval" | "item/tool/requestUserInput")) {
                let p = &v["params"];
                let own = super::events::thread_id(p).is_some_and(|id| self.normal.thread.as_ref() == Some(&id))
                    && cloud.turn.as_deref().is_some() && p["turnId"].as_str() == cloud.turn.as_deref();
                let cwd_ok = p["cwd"].is_null() || p["cwd"].as_str().is_some_and(|cwd| {
                    let at = std::path::Path::new(cwd);
                    at.starts_with(&cloud.folder) && !at.components().any(|c| matches!(c, std::path::Component::ParentDir))
                });
                if !own || !cwd_ok {
                    // A remote card never borrows this computer's folder or
                    // another turn's authority. Refuse before raising it.
                    let result = if v["method"] == "item/tool/requestUserInput" {
                        crate::approval::codex_unanswered_questions(&crate::approval::questions_of(p))
                    } else { crate::approval::codex_refusal() };
                    return self.send(json!({"jsonrpc":"2.0","id":v["id"],"result":result}));
                }
                if v["params"]["cwd"].is_null() { v["params"]["cwd"] = json!(cloud.folder); }
            }
            if v["id"].is_null() {
                let p = &v["params"];
                let from = super::events::thread_id(p);
                let turn_id = p["turn"]["id"].as_str().or_else(|| p["turnId"].as_str());
                let own_thread = from.is_some() && from == self.normal.thread;
                let own_turn = cloud.turn.as_deref().is_some() && cloud.turn.as_deref() == turn_id;
                // The ordinary normalizer trusts same-thread completion and
                // infers plan completion from idle status; neither establishes
                // the remote child ended. No synthetic terminal may settle it.
                match v["method"].as_str() {
                    Some("turn/completed") => {
                        if !own_thread || !own_turn || !matches!(p["turn"]["status"].as_str(), Some("completed" | "interrupted" | "failed")) {
                            return Ok(());
                        }
                        cloud.end = CloudEnd::Confirmed;
                    }
                    Some("turn/started") if !own_thread || !own_turn => return Ok(()),
                    Some("thread/status/changed") => return Ok(()),
                    Some(method) if method.starts_with("item/") && (!own_thread || !own_turn) => return Ok(()),
                    _ if from.is_some() && !own_thread => return Ok(()),
                    _ if turn_id.is_some() && !own_turn => return Ok(()),
                    _ => {}
                }
                // Early acknowledged notifications were not authoritative at
                // the reader. Keep their patches now, when both ids match.
                if own_thread && own_turn
                    && let Some((id, item)) = crate::approval_patch::item_of(p)
                    && let Some(changes) = crate::approval_patch::file_changes_of(&item)
                { crate::invariants::lock(&self.changes_by_item).insert(id, changes); }
            }
        }
        let Some(method) = v["method"].as_str() else {
            // The answer to a reason we steered in: refused, the person is told it was not passed on.
            match v["id"].as_u64() {
                Some(id) if self.steer_ids.remove(&id) => {
                    if !v["error"].is_null() {
                        self.reason_not_passed_on();
                    }
                }
                Some(id) if self.fired.remove(&id) => {}
                _ => {
                    let said = self.normal.diagnostic("jsonrpc.response", UNKNOWN_RESPONSE);
                    self.queued.push_back(said);
                }
            }
            return Ok(());
        };
        if !v["id"].is_null() {
            let method_owned = method.to_owned();
            let wire_id = v["id"].clone();
            let params = v["params"].clone();
            let result = match method_owned.as_str() {
                "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                    self.at_a_card.store(true, Ordering::Release);
                    let answer = self.answer_approval(&method_owned, &params, wire_id.clone());
                    self.at_a_card.store(false, Ordering::Release);
                    answer?
                }
                // A question is answered, in any mode: it authorizes nothing (question-answers.test.ts).
                "item/tool/requestUserInput" => {
                    self.at_a_card.store(true, Ordering::Release);
                    let answer = self.answer_question(&method_owned, &params, wire_id.clone());
                    self.at_a_card.store(false, Ordering::Release);
                    answer?
                }
                // The legacy requests are never put on a card; their refusal is their own shape (0.172 schema).
                "execCommandApproval" | "applyPatchApproval" => crate::approval::codex_legacy_refusal(),
                // Anything else is refused in its own shape (codexRefusalFor): an elicitation declined, a permissions
                // request granted nothing, a tool call failed. A run with a card host says it denied a request it could
                // not describe (approval-channel.ts `refuse`); a request with no shape at all gets -32601, and the
                // answer that failed is said (app-server.ts `request-handler-failed`).
                _ => {
                    if self.approvals.is_some() {
                        let said = crate::approval::unrecognised_request(&method_owned);
                        self.queued.push_back(self.normal.diagnostic(&method_owned, &said));
                    }
                    match crate::approval::codex_refusal_for(&method_owned) {
                        Ok(result) => result,
                        Err(said) => {
                            self.send(json!({"jsonrpc":"2.0","id":wire_id,"error":{"code":-32601,"message":said}}))?;
                            let failed = format!("Answering {method_owned} failed: {said}");
                            self.queued.push_back(self.normal.diagnostic(&method_owned, &failed));
                            return Ok(());
                        }
                    }
                }
            };
            self.send(json!({"jsonrpc":"2.0","id":wire_id,"result":result}))?;
            for reason in std::mem::take(&mut self.owed_reasons) {
                self.steer_reason(&reason)?;
            }
        } else {
            // A fileChange row carries its change (withFileChanges), and a call the person declined reads as
            // declined, however Codex put it (0.374).
            let mut events = self.normal.accept(method, &v["params"]);
            for event in &mut events {self.confirm_cancelled_tree(event);}
            let events = crate::approval::with_file_changes(events, &crate::invariants::lock(&self.changes_by_item), &self.folder);
            self.queued.extend(crate::approval::with_declines(events, &self.declined));
        }
        Ok(())
    }
    fn answer_question(&mut self, method: &str, params: &Value, wire_id: Value) -> io::Result<Value> {
        // Another thread's question, or no card to put it on: answered with nothing, said in the thread.
        let questions = crate::approval::questions_of(params);
        if super::events::thread_id(params).is_some_and(|id| self.normal.thread.as_ref() != Some(&id)) {
            return Ok(crate::approval::codex_unanswered_questions(&questions));
        }
        let Some(channel) = self.approvals.clone() else {
            self.queued.push_back(self.normal.diagnostic(method, "Codex asked a question, and there was nowhere to show it."));
            return Ok(crate::approval::codex_unanswered_questions(&questions));
        };
        let (mission, run, cancel) = (self.mission_id.clone(), self.run_id.clone(), self.cancel.clone());
        let closing = self.cloud.as_ref().and_then(|c| c.closing);
        let is_cancelled = move || closing.is_some_and(|f| f.load(Ordering::Acquire)) || crate::run_cli::interrupted() || cancel.as_ref().is_some_and(|f| f.load(Ordering::Relaxed));
        match channel.ask_codex_with_changes(
            &run,
            &mission,
            "codex",
            method,
            params,
            wire_id,
            Some(&self.changes_by_item),
            &is_cancelled,
        ) {
            Ok(result) => Ok(result),
            Err(message) => {
                self.queued.push_back(self.normal.diagnostic(method, &message));
                Ok(crate::approval::codex_unanswered_questions(&questions))
            }
        }
    }

    fn answer_approval(
        &mut self,
        method: &str,
        params: &Value,
        wire_id: Value,
    ) -> io::Result<Value> {
        if super::events::thread_id(params)
            .is_some_and(|id| self.normal.thread.as_ref() != Some(&id))
        {
            return Ok(crate::approval::codex_refusal());
        }
        // Only Approve-each stops for a card (`codexAppServerPolicy` → untrusted).
        // Ask / other modes auto-decline the way M1 did, even when a channel exists.
        if self.mode != Mode::ApproveEach || self.approvals.is_none() {
            self.queued.push_back(self.normal.diagnostic(
                method,
                "Codex requested approval; native declines approvals outside Approve each.",
            ));
            return Ok(crate::approval::codex_refusal());
        }
        // Codex names no folder with a file change. Without the turn's own, a rule about a folder ("never change
        // package.json here") reads as about somewhere else and is passed over.
        let mut placed = params.clone();
        if placed.is_object() && placed["cwd"].is_null() && !self.folder.is_empty() {
            placed["cwd"] = json!(self.folder);
        }
        let params = &placed;
        let channel = self
            .approvals
            .clone()
            .ok_or_else(|| err("Approval host is unavailable"))?;
        let mission = self.mission_id.clone();
        let run = self.run_id.clone();
        let cancel = self.cancel.clone();
        let closing = self.cloud.as_ref().and_then(|c| c.closing);
        let is_cancelled = move || {
            closing.is_some_and(|f| f.load(Ordering::Acquire)) || crate::run_cli::interrupted()
                || cancel.as_ref().is_some_and(|f| f.load(Ordering::Relaxed))
        };
        match channel.ask_codex_with_changes(
            &run,
            &mission,
            "codex",
            method,
            params,
            wire_id,
            Some(&self.changes_by_item),
            &is_cancelled,
        ) {
            Ok(result) => {
                self.declined = channel.declined(&run);
                self.owed_reasons.extend(channel.take_denied_saying(&run).into_iter().map(|d| d.reason));
                Ok(result)
            }
            Err(message) => {
                self.queued
                    .push_back(self.normal.diagnostic(method, &message));
                Ok(crate::approval::codex_refusal())
            }
        }
    }
    /// A denial the person explained, shown to the running turn as its next input (`turn/steer`, which Codex's
    /// app-server takes at the turn's next step). A run that can no longer take one is said so.
    fn steer_reason(&mut self, reason: &str) -> io::Result<()> {
        let (Some(thread), Some(turn)) = (self.normal.thread.clone(), self.normal.turn.clone()) else {
            self.reason_not_passed_on();
            return Ok(());
        };
        if self.normal.ended || reason.trim().is_empty() {
            self.reason_not_passed_on();
            return Ok(());
        }
        self.request_id += 1;
        let id = self.request_id;
        self.steer_ids.insert(id);
        self.send(json!({"jsonrpc":"2.0","id":id,"method":"turn/steer","params":{"threadId":thread,"expectedTurnId":turn,"input":[{"type":"text","text":format!("I declined that. {reason}")}]}}))
    }
    fn reason_not_passed_on(&mut self) {
        self.queued.push_back(self.normal.diagnostic(
            "turn/steer",
            "Your reason was not passed on: the run could not take a message just then. Say it in your next message.",
        ));
    }
    pub(super) fn begin_request(&mut self, method: &str, params: Value) -> io::Result<u64> {
        self.request_id += 1;
        let id = self.request_id;
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        Ok(id)
    }
    fn request(&mut self, method: &str, params: Value) -> io::Result<Value> {
        let within = self.answer_within;
        self.request_within(method, params, within)
    }
    fn request_within(&mut self, method: &str, params: Value, within: Duration) -> io::Result<Value> {
        self.answer_within_or_refusal(method, params, within)?.map_err(|refused| {
            let said = if self.cloud.is_some() { "Codex refused a cloud request." } else { refused["message"].as_str().unwrap_or("Codex refused request") };
            let info = refused.get("codexErrorInfo").or_else(|| refused.pointer("/data/codexErrorInfo"));
            let unauthorized = info.is_some_and(|kind| kind == "unauthorized" || kind.get("unauthorized").is_some());
            if unauthorized {
                io::Error::other(SignInRefusal(super::events::text(said, 16384)))
            } else {
                err(said)
            }
        })
    }

    /// Finishes a rejected handshake through the same normalizer as the rest of the run.
    /// Electron's codex-app-server-run.ts:284–296 keeps the CLI's own last words on loss.
    pub(crate) fn start_failure(&mut self, cancelled: bool, error: &io::Error) -> Event {
        let why = if self.cloud.is_some() {
            if cancelled { "Your cloud computer did not confirm Stop.".into() }
            else { "The connection to your cloud computer could not start the turn.".into() }
        } else { error.to_string() };
        // Codex saves a new conversation once its first turn begins. Before that its id opens nothing, so it is not
        // kept: the next message starts a fresh one and brings what was said (measured on 0.180.0, whose first start of
        // the day once left `turn/start` unanswered; every later message then failed on that id).
        if self.cloud.is_none() && self.opened_new && self.normal.turn.is_none() {
            self.normal.thread = None;
        }
        let gone = self.cloud.is_none() && why.contains("no rollout found");
        let why = if gone {
            format!("Codex no longer has this conversation. Send your message again: it starts a fresh one and brings along what was said here. ({why})")
        } else { why };
        let cancelled = cancelled && self.cloud.is_none();
        let said = if !cancelled && error.kind() == io::ErrorKind::UnexpectedEof {
            self.last_words(&why)
        } else {
            why
        };
        let mut event = self.normal.finish(cancelled, &said);
        if gone && !cancelled {
            event.payload["sessionEnded"] = json!(true);
        }
        if !cancelled && error.get_ref().is_some_and(|e| e.is::<SignInRefusal>()) {
            event.payload["kind"] = json!("authentication-failed");
        }
        event
    }

    /// The server's answer to a request: its result, or its refusal (`error`, code and words) as it sent it.
    fn answer_within_or_refusal(&mut self, method: &str, params: Value, within: Duration) -> io::Result<Result<Value, Value>> {
        // Stop before a remote turn is asked for must not launch it. Once the request is written, its answered id is
        // needed to interrupt it (`answer_to`).
        if self.cloud.is_some() && method == "turn/start" && self.cancelled() {
            return Err(err("Interrupted before the turn started"));
        }
        let id = self.begin_request(method, params)?;
        self.answer_to(id, method, within)
    }
    /// The answer to request `id`, read off the stream until it comes or `within` has passed; what else arrives
    /// meanwhile is handled as usual.
    fn answer_to(&mut self, id: u64, method: &str, within: Duration) -> io::Result<Result<Value, Value>> {
        let deadline = Instant::now() + within;
        loop {
            if Instant::now() >= deadline {
                return Err(err(format!("The app server did not answer {method} in time.")));
            }
            // Stop while a remote `turn/start` is already written waits, within this deadline, for the turn's id: the
            // drive loop then interrupts that turn. Closing Locust is not a Stop and never waits for the remote.
            let need_remote_id = method == "turn/start"
                && self.cloud.as_ref().is_some_and(|c| !c.closing.is_some_and(|f| f.load(Ordering::Acquire)))
                && !crate::run_cli::interrupted();
            if self.cancelled() && !need_remote_id {
                return Err(err("Interrupted before the turn started"));
            }
            let Some(v) = self.receive()? else { continue };
            if v["id"] == id && v["method"].is_null() {
                if !v["error"].is_null() {
                    return Ok(Err(v["error"].clone()));
                }
                return Ok(Ok(v["result"].clone()));
            }
            self.notification(v)?;
        }
    }
    /// A standing goal on this thread (`thread/goal/set|get|clear`), once the thread exists. A set goes as the person's
    /// (`origin: "user"`). A Codex that does not know the request keeps no standing goals; any other refusal is said
    /// in its words. Neither ends the turn.
    fn ask_goal(&mut self, ask: super::goal::GoalAsk) -> super::goal::GoalAnswer {
        use super::goal::{GoalAnswer, GoalAsk, GoalEvent, ThreadGoal};
        let Some(thread) = self.normal.thread.clone() else {
            return GoalAnswer::NoThreadYet;
        };
        let (method, params) = match &ask {
            GoalAsk::Set(set) => ("thread/goal/set", super::goal::set_params(&thread, set)),
            GoalAsk::Get => ("thread/goal/get", json!({"threadId": thread})),
            GoalAsk::Clear => ("thread/goal/clear", json!({"threadId": thread, "origin": "user"})),
        };
        let within = self.answer_within.min(GOAL_ANSWER_WITHIN);
        let result = match self.answer_within_or_refusal(method, params, within) {
            Ok(Ok(result)) => result,
            Ok(Err(refused)) if super::goal::not_known(&refused) => return GoalAnswer::NoStandingGoals,
            Ok(Err(refused)) => {
                return GoalAnswer::Refused(if self.cloud.is_some() { "Codex refused the cloud goal.".into() } else { refused["message"].as_str().unwrap_or("Codex refused the goal.").to_owned() });
            }
            Err(e) => return GoalAnswer::Refused(e.to_string()),
        };
        let malformed = || GoalAnswer::Refused(match &ask {
            GoalAsk::Set(_) => "Codex did not send a valid standing goal after trying to set it.",
            GoalAsk::Get => "Codex did not send a valid answer about the standing goal.",
            GoalAsk::Clear => "Codex did not say whether it cleared the standing goal.",
        }.into());
        let Some(result) = result.as_object() else {
            return malformed();
        };
        let learning = matches!(ask, GoalAsk::Get);
        let said = match &ask {
            GoalAsk::Clear => match result.get("cleared").and_then(Value::as_bool) {
                Some(true) => GoalEvent::Cleared { thread_id: thread },
                Some(false) => return GoalAnswer::NotCleared,
                None => return malformed(),
            },
            GoalAsk::Get if result.get("goal").is_none_or(Value::is_null) => GoalEvent::Cleared { thread_id: thread },
            _ => {
                let Some(goal) = result.get("goal").and_then(|goal| ThreadGoal::parse_reply(goal, &thread)) else {
                    return malformed();
                };
                GoalEvent::Updated(goal)
            }
        };
        let written = self.normal.goal_said(said, method, learning);
        self.queued.extend(written);
        if method == "thread/goal/clear" {
            return GoalAnswer::Cleared;
        }
        GoalAnswer::Held(self.normal.goal.clone())
    }
}
pub fn read_only_config(settings: &Value) -> io::Result<Value> {
    thread_config(settings, None, false)
}

/// Sealed run's thread config (`codexSealedThreadConfig`, Scout's look): no shell, no web search, no ChatGPT apps, and all MCP servers (connectors included) disabled.
pub fn sealed_config(settings: &Value) -> io::Result<Value> {
    thread_config(settings, None, true)
}

/// codex-read-only.ts `UNREAD`: the settings did not read as settings, so the turn is not started.
pub const SETTINGS_UNREAD: &str = "Locust could not read your Codex settings, so it did not start this turn. In Ask and Plan it switches off the MCP servers your Codex runs as programs on this computer, and it could not tell which those are. Send it again.";
/// codex-read-only.ts `UPDATE` (0.825): a Codex too old to have `config/read`, where sending again changes nothing.
pub const CODEX_TOO_OLD: &str = "Your Codex is too old to tell Locust its settings, so Locust did not start this turn. In Ask and Plan it switches off the MCP servers your Codex runs as programs on this computer, and it could not tell which those are. Update Codex, then send it again.";

/// `threadConfig`: `read_failure` is Codex's own words when it refused the read, which say whether updating it helps
/// (`unknown variant \`config/read\``, MEASURED on Codex 0.163.0 for a request it does not know).
pub fn thread_config(settings: &Value, read_failure: Option<&str>, sealed: bool) -> io::Result<Value> {
    if !settings.is_object() {
        let too_old = read_failure.is_some_and(|f| f.contains("unknown variant `config/read`"));
        return Err(err(if too_old { CODEX_TOO_OLD } else { SETTINGS_UNREAD }));
    }
    let mut config = json!({"features.plugins":false,"features.browser_use":false,"features.browser_use_external":false,"features.in_app_browser":false,"features.computer_use":false});
    if sealed {
        config["features.apps"] = json!(false);
        config["features.shell_tool"] = json!(false);
        config["web_search"] = json!("disabled");
    }
    if !settings["mcp_servers"].is_null() {
        let servers = settings["mcp_servers"].as_object().ok_or_else(|| err(SETTINGS_UNREAD))?;
        for (name, fields) in servers {
            // A sealed thread keeps no connector either.
            if !sealed && fields["url"].is_string() && fields.get("command").is_none() {
                continue;
            }
            if name.is_empty() || name.len() > 128 || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"@_-".contains(&b)) {
                let shown = String::from_utf16_lossy(&name.encode_utf16().take(60).collect::<Vec<u16>>());
                return Err(err(format!(
                    "Locust could not switch off your Codex MCP server \"{shown}\" for this turn, so it did not start it. In Ask and Plan it starts none of the servers your Codex runs as programs on this computer."
                )));
            }
            config[format!("mcp_servers.{name}.enabled")] = json!(false);
        }
    }
    Ok(config)
}
impl Runtime for Codex {
    fn start(&mut self, turn: &Turn) -> io::Result<()> {
        if let Some(cloud) = &self.cloud {
            // Local approval/file callbacks and command guards do not have
            // authority over paths in the copy. Do not send their config.
            if cloud.folder != turn.folder || self.thread_config.is_some() || self.fork || self.slash.is_some()
                || self.sealed {
                return Err(err("That turn cannot use this cloud connection."));
            }
        }
        *crate::invariants::lock(&self.approval_lifecycle) = turn
            .approvals
            .as_ref()
            .map(|ch| (ch.clone(), turn.mission_id.clone(), None, None));
        self.approvals = turn.approvals.clone();
        self.mission_id = turn.mission_id.clone();
        self.run_id = turn.run_id.clone();
        // Keep the original in the approval/file authority. The protocol cwd
        // is the checked ordinary child spelling, not a new filesystem root.
        let child_cwd = if self.cloud.is_some() { turn.folder.to_string_lossy().into_owned() }
            else { crate::child_paths::text(&turn.folder)? };
        self.folder = turn.folder.to_string_lossy().into_owned();
        self.mode = turn.mode;
        self.request(
            "initialize",
            json!({"clientInfo":{"name":"locust","version":"0.1.0"}}),
        )?;
        self.send(json!({"jsonrpc":"2.0","method":"initialized"}))?;
        // The run's skills, before the thread starts so its first turn lists them (codex-app-server-run.ts). Refused,
        // the turn runs without them.
        if !self.sealed && self.cloud.is_none() {
            let roots = crate::skills::roots(&turn.mission_id).iter()
                .map(|root| crate::child_paths::text(std::path::Path::new(root)))
                .collect::<io::Result<Vec<_>>>()?;
            if !roots.is_empty() {
                let _ = self.request("skills/extraRoots/set", json!({"extraRoots": roots}));
            }
        }
        let policy = crate::approval::codex_app_server_policy(turn.mode, None);
        // Ask and Plan start none of the MCP servers the person's Codex runs as programs (codex-read-only.ts, 0.824):
        // read-only is Codex's sandbox, and a program outside it may write. The other modes keep their Codex as it is.
        let mut config = if policy.sandbox == "read-only" {
            // A refused read is said in Codex's own words, which tell whether updating it would help; a stop is a stop.
            let (settings, failure) = match self.request("config/read", json!({"cwd":child_cwd})) {
                Ok(read) => (read["config"].clone(), None),
                Err(_) if self.cancelled() => return Err(err("Interrupted before the turn started")),
                Err(refused) => (Value::Null, Some(refused.to_string())),
            };
            if !self.compact_limit_override {
                self.normal.reported_auto_compact =
                    settings["model_auto_compact_token_limit"].as_u64().filter(|&n| n >= 100_000);
            }
            thread_config(&settings, failure.as_deref(), self.sealed)?
        } else {
            json!({})
        };
        if let Some(Value::Object(extra)) = &self.thread_config {
            for (key, value) in extra {
                config[key] = value.clone();
            }
        }
        if !self.sealed && self.cloud.is_none()
            && let Some(browser) = crate::browser_tools::config(&turn.mission_id)
        {
            config["mcp_servers.locust_browser"] = browser;
            config["mcp_servers.locust_browser.enabled"] = json!(true);
        }
        // Ports codex-app-server-run.ts handshake: `thread/start`, or `thread/resume` with the prior thread id and
        // `excludeTurns` (without it the answer carries the whole history as one line, past the 8 MiB limit).
        // The route on the THREAD for a command whose request takes none (0.428): neither `review/start` nor
        // `thread/compact/start` takes a model, so the thread is started or reopened with it.
        let model_on_thread = turn.model.as_deref().filter(|m| !m.trim().is_empty());
        if self.slash.is_some()
            && let Some(effort) = turn.effort.as_deref().filter(|e| (1..=16).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_lowercase()))
        {
            config["model_reasoning_effort"] = json!(effort);
        }
        // No config at all when there is nothing to lay over the person's (codex-app-server-run.ts).
        let config = if config.as_object().is_some_and(|c| c.is_empty()) { None } else { Some(config) };
        let result = match &turn.resume {
            None => {
                let mut params = json!({"cwd":child_cwd,"sandbox":policy.sandbox,"approvalPolicy":policy.approval_policy});
                if let Some(config) = &config {
                    params["config"] = config.clone();
                }
                if let Some(model) = model_on_thread.filter(|_| self.slash.is_some()) {
                    params["model"] = json!(model);
                }
                self.opened_new = true;
                self.request("thread/start", params)?
            }
            Some(prior) => {
                let mut params = json!({"threadId":prior,"excludeTurns":true,"cwd":child_cwd,"sandbox":policy.sandbox,"approvalPolicy":policy.approval_policy});
                if let Some(config) = &config {
                    params["config"] = config.clone();
                }
                // The model on the THREAD too (0.864): reopening on the turn's own model leaves nothing to warn about.
                if let Some(model) = model_on_thread {
                    params["model"] = json!(model);
                }
                let method = if self.fork { "thread/fork" } else { "thread/resume" };
                self.request(method, params)?
            }
        };
        let thread = result["thread"]["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| err("Codex did not return a thread ID"))?
            .to_owned();
        // The model Codex started or reopened the thread on, for a plan mode's settings when the turn names none.
        let thread_model = result["model"].as_str().filter(|m| !m.trim().is_empty()).map(str::to_owned);
        let called = result["thread"]["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned);
        self.normal.thread = Some(thread.clone());
        if let Some((_, _, id, _)) = crate::invariants::lock(&self.approval_lifecycle).as_mut() {
            *id = Some(thread.clone());
        }
        // A new thread holds no standing goal; a reopened one asks after the goal it holds, before its turn, so what
        // the turn says of it reads as a change or not. A Codex without goals, or one that says no, leaves the turn be.
        self.normal.begin_goal_tracking(turn.resume.is_some());
        if turn.resume.is_some() && !self.fork {
            let _ = self.ask_goal(super::goal::GoalAsk::Get);
        }
        match self.slash.as_deref() {
            Some("review") => {
                let instructions = turn.prompt.trim();
                let target = if instructions.is_empty() { json!({"type":"uncommittedChanges"}) } else { json!({"type":"custom","instructions":instructions}) };
                let reviewing = self.request("review/start", json!({"threadId":thread,"target":target,"delivery":"inline"}))?;
                self.normal.turn = reviewing["turn"]["id"].as_str().map(str::to_owned).or(self.normal.turn.clone());
                return Ok(());
            }
            Some("compact") => {
                // Answered with nothing; the turn's id arrives on `turn/started`.
                self.request("thread/compact/start", json!({"threadId":thread}))?;
                return Ok(());
            }
            _ => {}
        }
        let mut params = json!({"threadId":thread,"approvalPolicy":policy.approval_policy,"input":[{"type":"text","text":turn.prompt}],"summary":"detailed"});
        if let Some(model) = &turn.model {
            params["model"] = json!(model);
        }
        // Only a plain word is passed as effort: a malformed one is refused by the server and takes the turn with it.
        if let Some(effort) = turn
            .effort
            .as_deref()
            .filter(|e| (1..=16).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_lowercase()))
        {
            params["effort"] = json!(effort);
        }
        // Plan is Codex's own collaboration mode (round 32, Colin's ask 50): measured on 0.174.0, `turn/start` takes
        // `collaborationMode` (ModeKind `plan` | `default`, EXPERIMENTAL) with its settings' model. The sandbox stays
        // read-only. A server that refuses it, or a turn with no model to name, is sent today's turn: the same request
        // without it, carrying the brief that tells it to plan.
        let fallback = self.plan_fallback.clone().unwrap_or_else(|| turn.prompt.clone());
        if let Some(cloud) = &mut self.cloud { cloud.awaiting = true; }
        let result = if turn.mode == Mode::Plan && self.slash.is_none() {
            match turn.model.clone().filter(|m| !m.trim().is_empty()).or(thread_model) {
                Some(model) => {
                    let mut planned = params.clone();
                    planned["collaborationMode"] = json!({"mode": "plan", "settings": {"model": model, "reasoning_effort": params.get("effort").cloned().unwrap_or(Value::Null), "developer_instructions": null}});
                    match self.answer_within_or_refusal("turn/start", planned, self.answer_within)? {
                        Ok(result) => result,
                        Err(_refused) => {
                            params["input"] = json!([{"type": "text", "text": fallback}]);
                            self.request("turn/start", params)?
                        }
                    }
                }
                None => {
                    params["input"] = json!([{"type": "text", "text": fallback}]);
                    self.request("turn/start", params)?
                }
            }
        } else {
            self.request("turn/start", params)?
        };
        self.normal.turn = result["turn"]["id"]
            .as_str()
            .map(str::to_owned)
            .or(self.normal.turn.clone());
        // Named once its turn is under way, when Codex has the conversation on disk; the turn never waits for the
        // answer. A name that is neither empty nor one of Locust's own is the person's.
        if !self.fork && self.cloud.is_none() && let Some(name) = self.name.take()
            && called.as_ref().is_none_or(|c| *c != name.now && name.ours.contains(c))
        {
            self.request_id += 1;
            self.fired.insert(self.request_id);
            let _ = self.send(json!({"jsonrpc":"2.0","id":self.request_id,"method":"thread/name/set","params":{"threadId":thread,"name":name.now}}));
        }
        if let Some(cloud) = &mut self.cloud {
            cloud.awaiting = false;
            // An absent id cannot establish that a later event belongs to us.
            cloud.turn = result["turn"]["id"].as_str().filter(|id| !id.is_empty()).map(str::to_owned);
            if cloud.turn.is_none() { return Err(err("Codex did not return the cloud turn's ID.")); }
            if let Some((_, _, _, id)) = crate::invariants::lock(&self.approval_lifecycle).as_mut() { *id = cloud.turn.clone(); }
            let early = std::mem::take(&mut cloud.early);
            cloud.early_bytes = 0;
            for event in early { self.notification(event)?; }
        }
        Ok(())
    }
    fn next_event(&mut self) -> io::Result<Option<Event>> {
        if self.normal.ended {
            return Ok(self.queued.pop_front());
        }
        // Failure and cancellation preempt queued deltas, even during a flood.
        if let Some(message) = self.control.failure() {
            return Ok(Some(self.transport_failure(&message)));
        }
        if self.stopping.is_some() {
            // A server may exit before the interrupt receipt arrives. Retire its watchdog on reap;
            // receive still drains the queued protocol records before deciding how the turn ended.
            let _ = self.control.try_wait(&mut self.child);
        }
        if self
            .stopping
            .is_some_and(|t| t.elapsed() >= Duration::from_secs(5))
        {
            self.queued.clear();
            return Ok(Some(if self.cloud.is_some() {
                self.normal.finish(false, "Your cloud computer did not confirm Stop.")
            } else {
                let mut terminal=self.normal.finish(true, "Codex cancellation timed out; process killed");
                self.confirm_cancelled_tree(&mut terminal);
                terminal
            }));
        }
        if self.stopping.is_some() {
            self.send_interrupt();
        }
        if let Some(e) = self.queued.pop_front() {
            return Ok(Some(e));
        }
        let read = match self.asking.take() {
            Some(v) => Ok(Some(v)),
            None => match self.receive() {
                // codex-mission.ts:3273-3276: the events before a request are written before it is answered.
                Ok(Some(v)) if v["method"].is_string() && !v["id"].is_null() => {
                    self.asking = Some(v);
                    return Ok(None);
                }
                read => read,
            },
        };
        match read {
            Ok(Some(v)) => {
                if let Err(e) = self.notification(v) {
                    return Ok(Some(self.transport_failure(&e.to_string())));
                }
                Ok(self.queued.pop_front())
            }
            Ok(None) => Ok(self.queued.pop_front()),
            Err(e) => Ok(Some(self.transport_failure(&e.to_string()))),
        }
    }
    fn stop(&mut self) -> io::Result<()> {
        if self.stopping.is_some() {
            return Ok(());
        }
        let now = Instant::now();
        self.stopping = Some(now);
        self.control.cancel_at(now + Duration::from_secs(5));
        self.interrupt_owed = true;
        self.send_interrupt();
        Ok(())
    }
    fn asks_next(&self) -> bool {
        self.asking.is_some()
    }
    /// a-running-codex-turn-can-be-steered.test.ts (A2.10): a message that must not wait for the run's end is added to
    /// the running turn (`turn/steer`, its id as the precondition) instead of stopping it.
    fn can_steer(&self) -> bool {
        true
    }
    fn steers_mid_turn(&self) -> bool {
        true
    }
    fn goal(&mut self, ask: super::goal::GoalAsk) -> super::goal::GoalAnswer {
        self.ask_goal(ask)
    }
    fn steer(&mut self, text: &str) -> bool {
        self.steer_outcome(text) == Steer::Taken
    }
    /// Taken only when the server says so; before a turn has started, once it is over, or while stopping, no is said
    /// without asking, as when the request could not be written. One asked and not answered within its wait may still
    /// be taken at the turn's next step, so it is said as unanswered, never as no (a no queues the message as well, and
    /// one taken late would then be sent twice); its late answer is expected, not unknown (review 13 Dec, E1).
    fn steer_outcome(&mut self, text: &str) -> Steer {
        let (Some(thread), Some(turn)) = (self.normal.thread.clone(), self.normal.turn.clone()) else {
            return Steer::Refused;
        };
        if self.normal.ended || self.stopping.is_some() || text.trim().is_empty() {
            return Steer::Refused;
        }
        let params = json!({"threadId":thread,"expectedTurnId":turn,"input":[{"type":"text","text":text}]});
        let Ok(id) = self.begin_request("turn/steer", params) else {
            return Steer::Refused;
        };
        let within = self.answer_within.min(STEER_ANSWER_WITHIN);
        match self.answer_to(id, "turn/steer", within) {
            Ok(Ok(_)) => Steer::Taken,
            Ok(Err(_)) => Steer::Refused,
            Err(_) => {
                self.fired.insert(id);
                Steer::Unanswered
            }
        }
    }
}
impl Codex {
    /// Do not infer remote completion from a normalized cancellation/failure,
    /// since these also represent a lost ssh connection or watchdog timeout.
    pub fn cloud_end(&self) -> Option<CloudEnd> {
        self.cloud.as_ref().map(|cloud| cloud.end)
    }

    /// Closing Locust must not send turn/interrupt. Close only the local
    /// connection; if remote completion was never confirmed, the receipt
    /// remains Working. Whether ssh closure leaves a live remote child is
    /// still a provider integration question, not a promise of this seam.
    #[allow(dead_code)] // Engine shutdown will own this seam.
    pub(crate) fn close_cloud_connection(mut self) -> CloudEnd {
        let end = self.cloud_end().unwrap_or(CloudEnd::Unknown);
        self.control.close_and_reap(&mut self.child);
        end
    }

    fn send_interrupt(&mut self) {
        if !self.interrupt_owed {
            return;
        }
        if let (Some(thread), Some(turn)) = (self.normal.thread.clone(), self.normal.turn.clone()) {
            self.interrupt_owed = false;
            self.request_id += 1;
            self.fired.insert(self.request_id);
            // A queue failure is recorded by next_event; it must not bypass the terminal ledger event.
            let _ = self.send(json!({"jsonrpc":"2.0","id":self.request_id,"method":"turn/interrupt","params":{"threadId":thread,"turnId":turn}}));
        }
    }
}
impl Drop for Codex {
    fn drop(&mut self) {
        self.control.close_and_reap(&mut self.child);
    }
}
/// commands.ts CODEX_PLAN_TOOL_FROM: from this release, Codex offers its `update_plan` tool only when its config
/// switches it on, and without it the model types its todo list into the reply and the plan panel stays empty.
pub const PLAN_TOOL_FROM: &str = "0.153.0";

/// commands.ts codexPlanToolArguments. `version` is what `codex --version` printed, read by `version::parse`;
/// unknown or older builds get nothing, since an older one might read the setting as something else.
pub fn plan_tool_args(version: Option<&str>) -> Vec<String> {
    match version {
        Some(v) if super::version::at_least(v, PLAN_TOOL_FROM) => {
            vec!["-c".into(), "tools.update_plan.enabled=true".into()]
        }
        _ => Vec::new(),
    }
}

/// commands.ts createCodexAppServerCommand: the folder, sandbox, model, effort and prompt all travel over the protocol.
pub fn app_server_args(version: Option<&str>) -> Vec<String> {
    let mut args = vec!["app-server".to_string()];
    args.extend(plan_tool_args(version));
    args
}

/// The installed Codex's version, or None when it does not say; a failed probe never stops the turn, as Electron's
/// discovery leaves `cliVersion` out then.
pub fn installed_version(path: &std::path::Path) -> Option<String> {
    let printed = super::version::probe(path, "Codex").ok()?;
    super::version::parse(&printed).map(|v| v.version)
}

pub fn command() -> io::Result<Command> {
    let path = super::discovery::find()?;
    let version = installed_version(&path);
    let mut c = Command::new(path);
    c.args(app_server_args(version.as_deref()));
    Ok(c)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn stop_and_watchdog_survive_blocked_stdin_without_event_polling() {
        let mut command = Command::new("python3");
        command.args(["-c", "import time; time.sleep(60)"]);
        let mut runtime = Codex::spawn(&mut command).unwrap();
        runtime.normal.thread = Some("thread".into());
        runtime.normal.turn = Some("turn".into());
        // Much larger than the pipe; writer is stuck because the server never reads.
        runtime
            .send(json!({"payload":"x".repeat(1024 * 1024)}))
            .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        runtime.stop().unwrap();
        assert!(start.elapsed() < Duration::from_millis(250));
        // No next_event calls: cancellation must kill independently of both queues.
        loop {
            if runtime.child.try_wait().unwrap().is_some() {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(6),
                "watchdog failed to kill child"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut event = runtime.next_event().unwrap().unwrap();
        if event.kind == "adapter.diagnostic" {
            event = runtime.next_event().unwrap().unwrap();
        }
        assert_eq!(event.kind, "run.cancelled");
    }
    /// stopping-app-server-holds-nothing.test.ts: Electron stopped its app server twice (a turn's end, then the
    /// transport's close), each a synchronous tree walk that held the main process. Rust's stop holds nothing (it
    /// marks the deadline and asks to interrupt; the watchdog kills) and a second stop is nothing at all.
    // case: walks the tree once however many times it is stopped
    #[test]
    fn stopping_twice_holds_nothing_and_happens_once() {
        let mut command = Command::new("python3");
        command.args(["-c", "import time; time.sleep(60)"]);
        let mut runtime = Codex::spawn(&mut command).unwrap();
        let start = Instant::now();
        runtime.stop().unwrap();
        let first = runtime.stopping;
        runtime.stop().unwrap();
        assert!(start.elapsed() < Duration::from_millis(250), "{:?}", start.elapsed());
        assert_eq!(runtime.stopping, first, "the second stop changes nothing");
        drop(runtime);
    }
    // apps/desktop/src/main/stopping-app-server-holds-nothing.test.ts:59
    // case: returns before the walk finishes -- the walk never has to finish for kill() to return
    #[test]
    fn codex_stop_returns_with_the_child_alive_and_watchdog_armed() {
        let mut command = Command::new("python3");
        command.args(["-c", "import time; time.sleep(30)"]);
        let mut runtime = Codex::spawn(&mut command).unwrap();
        runtime.stop().unwrap();
        let stopped = runtime.stopping.unwrap();
        assert_eq!(
            runtime.control.state.lock().unwrap().deadline,
            Some(stopped + Duration::from_secs(5)),
            "stop must arm the real watchdog instead of waiting for tree release"
        );
        assert!(runtime.child.try_wait().unwrap().is_none(), "stop already returned while the owned server was live");
        assert!(!runtime.control.forced());
    }

    // apps/desktop/src/main/stopping-app-server-holds-nothing.test.ts:90
    // case: off Windows, ends the process group, and kills the process only when that could not be done
    #[test]
    fn codex_watchdog_ends_its_process_group_and_can_end_a_pid_without_a_group() {
        use std::os::unix::process::ExitStatusExt;

        // This owned server and its child inherit the same stdout. Seeing the terminal EOF
        // after SIGKILL proves that ending the server did not leave the child holding the pipe.
        let mut command = Command::new("python3");
        command.args(["-c", concat!(
            "import subprocess, sys, time
",
            "subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(12)'])
",
            "print('{\"ready\":true}', flush=True)
",
            "time.sleep(12)",
        )]);
        let mut runtime = Codex::spawn(&mut command).unwrap();
        let ready = runtime.lines.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert!(matches!(ready, Wire::Message(value) if value["ready"] == true));
        runtime.stop().unwrap();
        // Bring the already-armed deadline forward. No event consumer asks the server to close.
        runtime.control.cancel_at(runtime.stopping.unwrap());
        assert!(super::super::process::confirm_exit(&mut runtime.child, Duration::from_secs(3)));
        let end = runtime.lines.recv_timeout(Duration::from_secs(3)).expect("the entire group closes stdout");
        assert!(matches!(end, Err(e) if e.to_string().contains("Codex stdout closed")));
        assert_eq!(runtime.child.wait().unwrap().signal(), Some(libc::SIGKILL));
        assert!(runtime.control.forced());

        // A Child outside its own group has no group at -id. Use precisely this child
        // as the authority for the real watchdog's direct-process fallback.
        let mut child = Command::new("python3").args(["-c", "import time; time.sleep(12)"])
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let pid = child.id();
        assert_ne!(unsafe { libc::getpgid(pid as i32) }, pid as i32);
        let control = Arc::new(Control::default());
        control.watch_with(pid,super::super::process::kill_process);
        control.cancel_at(Instant::now());
        let exited = super::super::process::confirm_exit(&mut child, Duration::from_secs(3));
        if !exited {
            super::super::process::kill_reap(&mut child);
        }
        assert!(exited, "a missing group must not leave the owned child live");
        assert_eq!(child.wait().unwrap().signal(), Some(libc::SIGKILL));
    }

    #[test]
    fn stdout_overflow_terminates_without_consumer_draining() {
        let mut command = Command::new("python3");
        command.args(["-c", "import json; exec(\"while True: print(json.dumps({'method':'delta','params':{}}), flush=True)\")"]);
        let mut runtime = Codex::spawn(&mut command).unwrap();
        let start = Instant::now();
        while runtime.child.try_wait().unwrap().is_none() {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "overflow did not kill producer"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let event = runtime.next_event().unwrap().unwrap();
        assert_eq!(event.kind, "adapter.diagnostic");
        assert!(
            event
                .payload
                .to_string()
                .contains("Codex sent output faster than Locust could record it")
        );
        assert_eq!(runtime.next_event().unwrap().unwrap().kind, "run.failed");
    }
    #[test]
    fn burst_one_under_cap_is_all_kept() {
        assert_eq!(MAX_QUEUED_RECORDS, 4_096);
        let mut command = Command::new("python3");
        command.args([
            "-c",
            "import json, sys\nline = json.dumps({'method':'item/agentMessage/delta','params':{'itemId':'m1','delta':'x'}})\nsys.stdout.write((line + '\\n') * 4095)\nsys.stdout.flush()\nsys.stdin.readline()",
        ]);
        let mut runtime = Codex::spawn(&mut command).unwrap();
        // Let the producer fill the channel completely before the consumer drains a single record.
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(runtime.control.failure(), None);
        let mut kept = 0usize;
        let deadline = Instant::now() + Duration::from_secs(10);
        while kept < 4_095 {
            assert!(Instant::now() < deadline, "timed out after {kept} deltas");
            if let Some(ev) = runtime.next_event().unwrap() {
                assert_ne!(ev.kind, "run.failed", "unexpected failure after {kept}: {:?}", ev.payload);
                if ev.kind == "message.delta" {
                    kept += 1;
                }
            }
        }
        assert_eq!(kept, 4_095);
        assert_eq!(runtime.control.failure(), None);
    }
    /// The queue kept full past `STALLED_WITHIN` by a loop that still takes lines, slowly: the reader waits for room
    /// all that while and the server waits on its pipe, and every line is had, in order (round 38, Colin's ask: a long
    /// run that gets ahead of the disk is never failed for it).
    #[test]
    fn a_queue_a_slow_loop_keeps_full_waits_for_it_rather_than_stopping_the_run() {
        let over = 300;
        let mut command = Command::new("python3");
        command.args([
            "-c",
            &format!("import json, sys\nfor i in range({}):\n    sys.stdout.write(json.dumps({{'method':'item/agentMessage/delta','params':{{'itemId':'m1','delta':str(i) + ' '}}}}) + '\\n')\nsys.stdout.flush()\nsys.stdin.readline()", MAX_QUEUED_RECORDS + over),
        ]);
        let mut runtime = Codex::spawn(&mut command).unwrap();
        let mut said = Vec::new();
        let slow_until = Instant::now() + STALLED_WITHIN + Duration::from_millis(800);
        while Instant::now() < slow_until {
            std::thread::sleep(Duration::from_millis(10));
            if let Some(ev) = runtime.next_event().unwrap() {
                assert_ne!(ev.kind, "run.failed", "stopped after {} lines: {:?}", said.len(), ev.payload);
                if ev.kind == "message.delta" {
                    said.push(ev.payload["text"].as_str().unwrap_or_default().trim().to_owned());
                }
            }
            assert_eq!(runtime.control.failure(), None, "after {} lines", said.len());
        }
        assert!(said.len() < over, "the queue stayed full while the loop was slow: {} taken", said.len());
        let deadline = Instant::now() + Duration::from_secs(20);
        while said.len() < MAX_QUEUED_RECORDS + over {
            assert!(Instant::now() < deadline, "timed out after {} lines", said.len());
            if let Some(ev) = runtime.next_event().unwrap()
                && ev.kind == "message.delta"
            {
                said.push(ev.payload["text"].as_str().unwrap_or_default().trim().to_owned());
            }
        }
        assert_eq!(runtime.control.failure(), None);
        assert!(said.iter().enumerate().all(|(i, n)| *n == i.to_string()), "every line, in order");
    }
    #[test]
    fn a_person_who_takes_a_while_over_a_card_does_not_stop_the_run() {
        let lines = MAX_QUEUED_RECORDS + 300;
        let mut command = Command::new("python3");
        command.args([
            "-c",
            &format!("import json, sys\nprint(json.dumps({{'id':9,'method':'item/fileChange/requestApproval','params':{{'threadId':'t1','itemId':'i1'}}}}))\nfor i in range({lines}):\n    sys.stdout.write(json.dumps({{'method':'item/agentMessage/delta','params':{{'itemId':'m1','delta':str(i) + ' '}}}}) + '\\n')\nsys.stdout.flush()\nsys.stdin.readline()\nsys.stdin.readline()"),
        ]);
        let mut runtime = Codex::spawn(&mut command).unwrap();
        let channel = Channel::new();
        runtime.normal.thread = Some("t1".into());
        runtime.mode = Mode::ApproveEach;
        runtime.approvals = Some(channel.clone());
        let decider = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(20);
            while Instant::now() < deadline {
                if let Some(card) = channel.waiting().first() {
                    std::thread::sleep(STALLED_WITHIN + Duration::from_secs(1));
                    channel
                        .decide(crate::approval::Answer::Decision {
                            approval_id: card.approval_id.clone(),
                            decision: crate::approval::Decision::ApproveOnce,
                            reason: None,
                        })
                        .unwrap();
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        });
        let mut said = 0;
        let deadline = Instant::now() + Duration::from_secs(40);
        while said < lines {
            assert!(Instant::now() < deadline, "timed out after {said} lines");
            if let Some(ev) = runtime.next_event().unwrap() {
                assert_ne!(ev.kind, "run.failed", "stopped after {said} lines: {:?}", ev.payload);
                said += usize::from(ev.kind == "message.delta");
            }
        }
        assert!(decider.join().unwrap(), "the card was asked");
        assert_eq!(runtime.control.failure(), None);
    }
    #[test]
    fn burst_one_over_cap_ends_the_run_with_electrons_words() {
        let mut command = Command::new("python3");
        command.args([
            "-c",
            "import json, sys\nline = json.dumps({'method':'item/agentMessage/delta','params':{'itemId':'m1','delta':'x'}})\nsys.stdout.write((line + '\\n') * 4097)\nsys.stdout.flush()\nsys.stdin.readline()",
        ]);
        let mut runtime = Codex::spawn(&mut command).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while runtime.control.failure().is_none() {
            assert!(Instant::now() < deadline, "4097-record burst did not overflow");
            std::thread::sleep(Duration::from_millis(10));
        }
        let diag = runtime.next_event().unwrap().unwrap();
        assert_eq!(diag.kind, "adapter.diagnostic");
        let expected = "Codex sent output faster than Locust could record it, so the run was stopped rather than leave a gap in its record. Sending it again usually works.";
        assert!(diag.payload.to_string().contains(expected), "{:?}", diag.payload);
        let failed = runtime.next_event().unwrap().unwrap();
        assert_eq!(failed.kind, "run.failed");
        assert_eq!(failed.payload["message"], expected);
    }
    #[test]
    fn file_change_approval_attaches_patch_from_item_started() {
        let mut command = Command::new("python3");
        command.args([
            "-c",
            "import json, sys\nprint(json.dumps({'method':'item/started','params':{'threadId':'t1','item':{'id':'i1','type':'fileChange','changes':[{'path':'approved.txt','kind':{'type':'add'},'diff':'hello\\n'}]}}}), flush=True)\nprint(json.dumps({'id':9,'method':'item/fileChange/requestApproval','params':{'threadId':'t1','itemId':'i1'}}), flush=True)\nsys.stdin.readline()",
        ]);
        let mut runtime = Codex::spawn(&mut command).unwrap();
        let channel = Channel::new();
        runtime.normal.thread = Some("t1".into());
        runtime.mode = Mode::ApproveEach;
        runtime.approvals = Some(channel.clone());
        let ch = channel.clone();
        let decider = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                let waiting = ch.waiting();
                if let Some(card) = waiting.first() {
                    let has_patch = card.patch.as_ref().is_some_and(|p| p.text.contains("+hello"));
                    ch.decide(crate::approval::Answer::Decision {
                        approval_id: card.approval_id.clone(),
                        decision: crate::approval::Decision::ApproveOnce,
                        reason: None,
                    })
                    .unwrap();
                    return has_patch;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        });
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Some(ev) = runtime.next_event().unwrap()
                && matches!(ev.kind.as_str(), "run.completed" | "run.failed" | "run.cancelled")
            {
                break;
            }
            if decider.is_finished() {
                break;
            }
        }
        assert!(decider.join().unwrap(), "Codex fileChange approval should carry patch from item/started");
    }
}

#[cfg(test)]
#[path = "codex_declined_tests.rs"]
mod codex_declined_tests;

#[cfg(test)]
#[path = "codex_denial_reason_tests.rs"]
mod codex_denial_reason_tests;

#[cfg(test)]
#[path = "a_dying_server_says_why_tests.rs"]
mod a_dying_server_says_why_tests;

#[cfg(test)]
#[path = "codex_read_only_tests.rs"]
mod codex_read_only_tests;

#[cfg(all(test, unix))]
#[path = "codex_stand_in.rs"]
mod codex_stand_in;

// Uses codex_stand_in, which is Unix-only.
#[cfg(all(test, unix))]
#[path = "codex_plan_mode_tests.rs"]
mod codex_plan_mode_tests;

#[cfg(all(test, unix))]
#[path = "codex_plan_item_tests.rs"]
mod codex_plan_item_tests;

#[cfg(all(test, unix))]
#[path = "codex_app_server_run_case_tests.rs"]
mod codex_app_server_run_case_tests;

#[cfg(all(test, unix))]
#[path = "codex_steer_case_tests.rs"]
mod codex_steer_case_tests;
#[cfg(all(test, unix))]
#[path = "codex_steer_unanswered_tests.rs"]
mod codex_steer_unanswered_tests;

#[cfg(all(test, unix))]
#[path = "codex_app_server_case_tests.rs"]
mod codex_app_server_case_tests;

#[cfg(all(test, unix))]
#[path = "codex_events_case_tests.rs"]
mod codex_events_case_tests;

#[cfg(all(test, unix))]
#[path = "codex_replay_case_tests.rs"]
mod codex_replay_case_tests;

#[cfg(test)]
#[path = "codex_file_change_rows_tests.rs"]
mod codex_file_change_rows_tests;

#[cfg(all(test, unix))]
#[path = "codex_goal_tests.rs"]
mod codex_goal_tests;

#[cfg(all(test, unix))]
#[path = "codex_decision_schema_tests.rs"]
mod codex_decision_schema_tests;

#[cfg(all(test, unix))]
#[path = "codex_question_refusal_tests.rs"]
mod codex_question_refusal_tests;
#[cfg(all(test, unix))]
#[path = "codex_app_server_refusals_tests.rs"]
mod codex_app_server_refusals_tests;

// Uses codex_stand_in, which is Unix-only.
#[cfg(all(test, unix))]
#[path = "codex_deny_parity_tests.rs"]
mod codex_deny_parity_tests;

// Uses codex_stand_in, which is Unix-only.
#[cfg(all(test, unix))]
#[path = "codex_context_compaction_tests.rs"]
mod context_compaction_tests;
