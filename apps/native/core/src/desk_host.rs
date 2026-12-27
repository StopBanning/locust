//! LOCUST IN A BROWSER, ON THIS COMPUTER (Electron `main/desk-host.ts` + `shared/desk.ts` encode/decode, 0.830).
//!
//! Answers a paired browser's calls with the window's own handlers as if from the window, enforces
//! `desk::desk_access` and `desk::is_desk_event`, keeps only one active window at a time, covers
//! the local window while a browser has it, and replays waiting approval cards on request.

use crate::desk::{
    DeskAccess, desk_access, is_desk_event, on_the_computer, render_settings_page,
};
use crate::desk_snapshot::{
    DeskSnapshot, SealedSnapshot, open_snapshot, seal_snapshot, snapshot_key, snapshot_when,
    snapshot_with,
};
use crate::voice_desk::{self, DeskVoice};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc, atomic::{AtomicBool, Ordering}};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MISSION_APPROVAL_CHANNEL: &str = "mission-approval:request";

// ---- Structured-clone JSON codec (shared/desk.ts deskEncode / deskDecode) -------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum DeskValue {
    Undefined,
    Bytes(Vec<u8>),
    Json(Value),
}

impl DeskValue {
    pub fn to_json_lossy(&self) -> Value {
        match self {
            Self::Undefined => Value::Null,
            Self::Bytes(b) => json!({ "$bytes": to_base64(b) }),
            Self::Json(v) => v.clone(),
        }
    }
}

pub(crate) fn to_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 0x3f) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 0x3f) as usize] as char } else { '=' });
    }
    out
}

pub(crate) fn from_base64(text: &str) -> Result<Vec<u8>, String> {
    let trimmed = text.trim_end_matches('=');
    let decode = |b: u8| -> Result<u32, String> {
        match b {
            b'A'..=b'Z' => Ok((b - b'A') as u32),
            b'a'..=b'z' => Ok((b - b'a' + 26) as u32),
            b'0'..=b'9' => Ok((b - b'0' + 52) as u32),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("Invalid base64 byte.".into()),
        }
    };
    let mut out = Vec::with_capacity((trimmed.len() * 3) / 4);
    for chunk in trimmed.as_bytes().chunks(4) {
        if chunk.len() < 2 {
            return Err("Invalid base64 length.".into());
        }
        let v0 = decode(chunk[0])?;
        let v1 = decode(chunk[1])?;
        out.push(((v0 << 2) | (v1 >> 4)) as u8);
        if chunk.len() >= 3 {
            let v2 = decode(chunk[2])?;
            out.push((((v1 & 0x0f) << 4) | (v2 >> 2)) as u8);
            if chunk.len() == 4 {
                let v3 = decode(chunk[3])?;
                out.push((((v2 & 0x03) << 6) | v3) as u8);
            }
        }
    }
    Ok(out)
}

pub fn desk_encode(value: &DeskValue) -> String {
    match value {
        DeskValue::Undefined => json!({ "$undefined": true }).to_string(),
        DeskValue::Bytes(b) => json!({ "$bytes": to_base64(b) }).to_string(),
        DeskValue::Json(v) => v.to_string(),
    }
}

pub fn desk_encode_args(args: &[DeskValue]) -> String {
    let items: Vec<Value> = args
        .iter()
        .map(|a| match a {
            DeskValue::Undefined => json!({ "$undefined": true }),
            DeskValue::Bytes(b) => json!({ "$bytes": to_base64(b) }),
            DeskValue::Json(v) => v.clone(),
        })
        .collect();
    Value::Array(items).to_string()
}

pub fn desk_decode(text: &str) -> Result<DeskValue, String> {
    let val: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    Ok(decode_value(val))
}

fn decode_value(val: Value) -> DeskValue {
    if let Value::Object(ref map) = val
        && map.len() == 1
    {
        if map.get("$undefined").and_then(Value::as_bool) == Some(true) {
            return DeskValue::Undefined;
        }
        if let Some(b64) = map.get("$bytes").and_then(Value::as_str)
            && let Ok(bytes) = from_base64(b64)
        {
            return DeskValue::Bytes(bytes);
        }
    }
    DeskValue::Json(val)
}

// ---- Protocol types -------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeskAsk {
    Hello { id: String },
    Take { id: String },
    Call { id: String, channel: String, args: String },
    Replay { id: String, what: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeskTell {
    ResOk { id: String, value: String },
    ResErr { id: String, message: String, refused: bool },
    Ev { channel: String, args: String },
    Taken { by: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskHelloInfo {
    pub version: String,
    pub computer: String,
    pub theme: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskSender {
    pub id: u64,
    pub main_frame_id: u64,
    pub process_id: u32,
    pub destroyed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskWindow {
    pub destroyed: bool,
    pub web_contents: DeskSender,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskEvent {
    pub sender_id: u64,
    pub sender_frame_id: u64,
    pub process_id: u32,
}

pub type DeskHandler = Arc<dyn Fn(&DeskEvent, &[DeskValue]) -> Result<DeskValue, String> + Send + Sync>;

/// `keepHandlers(ipc)` — wraps an IPC registry so handlers registered or removed are tracked in one map.
pub struct HandlerRegistry {
    registered: Mutex<HashMap<String, DeskHandler>>,
    kept: Arc<Mutex<HashMap<String, DeskHandler>>>,
}

impl HandlerRegistry {
    pub fn new() -> Self {
        Self {
            registered: Mutex::new(HashMap::new()),
            kept: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn handle(&self, channel: &str, handler: DeskHandler) {
        self.registered
            .lock()
            .unwrap()
            .insert(channel.to_owned(), Arc::clone(&handler));
        self.kept
            .lock()
            .unwrap()
            .insert(channel.to_owned(), handler);
    }

    pub fn remove_handler(&self, channel: &str) {
        self.registered.lock().unwrap().remove(channel);
        self.kept.lock().unwrap().remove(channel);
    }

    pub fn registered_has(&self, channel: &str) -> bool {
        self.registered.lock().unwrap().contains_key(channel)
    }

    pub fn kept(&self) -> Arc<Mutex<HashMap<String, DeskHandler>>> {
        Arc::clone(&self.kept)
    }
}

impl Default for HandlerRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// ---- DeskHost -------------------------------------------------------------------------------------------------------

pub struct DeskHostDeps {
    pub handlers: Arc<Mutex<HashMap<String, DeskHandler>>>,
    pub window: Arc<dyn Fn() -> Option<DeskWindow> + Send + Sync>,
    pub tell: Arc<dyn Fn(&str, &[DeskTell]) -> bool + Send + Sync>,
    pub cover: Arc<dyn Fn(bool) + Send + Sync>,
    pub hello: Arc<dyn Fn() -> Result<DeskHelloInfo, String> + Send + Sync>,
    pub waiting: Arc<dyn Fn() -> Vec<Value> + Send + Sync>,
    pub changed: Option<Arc<dyn Fn(Option<&str>) + Send + Sync>>,
}

// Every admitted browser action retains its request ID for the
// lifetime of a pairing. Never evict the oldest then allow it to be replayed
// in a new, otherwise-valid sealed frame after the first reply was lost.
const MOST_ADMITTED_ACTIONS: usize = 16_384;
struct DeskHostState {
    active: Option<String>,
    // A fresh browser page takes even when it has the same pairing id.
    // That is a new stream cut, separate from action admission identity.
    live_epoch: u64,
    live: crate::desk_live::Delivery,
    // A forgotten or displaced browser cannot receive an answer from a
    // job accepted under its former authority, even if it opens again.
    epochs: HashMap<String, Arc<()>>,
    admitted_actions: HashSet<(String, String)>,
    queues: HashMap<String, Vec<QueuedTell>>,
    queue_order: Vec<String>,
    flushing: bool,
    snapshot: Option<DeskSnapshot>,
    voice_job: Option<BrowserVoiceJob>,
}

enum QueuedTell {
    Ordinary(DeskTell),
    LiveEvent { epoch: u64, args: String },
    VoiceTranscript { id: String, value: String, generation: u64 },
}

struct BrowserVoiceJob {
    device: String,
    epoch: Arc<()>,
    cancel: Arc<AtomicBool>,
    cancel_replies: Vec<String>,
}

#[derive(Clone)]
struct VoiceDesk {
    host: Arc<dyn DeskVoice>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

// Desk-host.ts:152–153: calls in a frame run side by side. The phone
// has a frame worker already, so one pool per host is enough. Read jobs
// never hold up the independent, ordered action lane. Bounded queues
// refuse a flood rather than creating one worker per browser call.
const READ_WORKERS: usize = 4;
const CALL_QUEUE: usize = 200;
/// Asked of a run that is already going, so they never wait behind other actions.
const URGENT: &[&str] = &["codex-mission:cancel", "mission-approval:decide", "background:stop", "own-commands:stop", "compare:rerun-stop"];
/// Explicit comparison IDs own a checked comparison operation. A PR
/// watch owns its explicit checked URL and the window rechecks the scope.
/// These can wait for copies, starts, stops, checks or model output; the same
/// comparison keeps its accepted order, while another comparison need
/// not wait for that model's draft. A fresh compare:start has no recorded
/// id/project binding yet, and stays on the ordinary ordered lane.
const COMPARE_WORK: &[&str] = &[
    "compare:draft-points", "compare:judge", "compare:ask", "compare:keep",
    "compare:retry", "compare:add-model", "compare:rerun", "compare:rerun-checked",
    "folder:pull-request-watch",
];
const COMPARE_WORKERS: usize = 2;

/// Real readers with a network/child, repository or potentially large
/// filesystem read. A blocked GitHub, PDF or import does not use up the
/// four slots needed for the window's ordinary presentation receipts.
const IO_READ: &[&str] = &[
    "github-issues:list", "github-issues:open", "github:pull-link", "github:issue-link",
    "folder:pull-request", "folder:repository", "folder:changes", "folder:diff",
    "worktrees:review", "worktrees:turn-diff", "worktrees:land-preview",
    "compare:changes", "compare:in-place",
    "skill-library:preview", "session-import:list", "pets:thumbnail",
    "workspace:files", "workspace:text", "workspace:image", "pdf:pages", "reply:diagram",
    "teammate:setup", "teammates:spend", "usage:read", "connectors:list",
    "voice:ready", "calls:list", "voice-preview:saved", "locust-mcp:get", "locust-mcp:claude-app", "agent-accounts:call", "turn-undo:state",
    "scout:log", "scout:away-status",
    "cloud-computer:folder", "cloud-computer:list", "cloud-turn:list", "cloud-turn:patch",
    "cloud:where", "cloud:folders", "cloud:list", "cloud:refresh", "cloud:diff",
    "claude-cloud:check", "claude-cloud:environment", "claude-cloud:list",
];
const IO_READ_WORKERS: usize = 2;

/// A slow callback in a Take/Hello frame must not retain the frame
/// reader. These mutations stay in the ordinary FIFO: e.g. a Send and
/// newly chosen project, or two operations on the person's checkout, are
/// not interchangeable. Urgent exact-run actions still pass that FIFO.
const ORDERED_WAIT: &[&str] = &[
    "codex-mission:start", "mission:hand-off", "mission:resume", "mission:carry-on",
    "compare:start", "folder:commit", "worktrees:land", "worktrees:resolve",
    "routines:create", "routines:update", "routines:remove", "routines:run",
    "routines:settle", "routine:recovery", "rooms:post", "teammates:tag", "side:ask",
    "scout:set", "scout:look", "scout:tune", "scout:post", "scout:fix-apply",
    "scout:fix-again", "scout:fix-skip", "scout:dismiss",
    "teammates:remove", "mission:delete", "mission:restore", "turn-undo:undo",
    "queued-messages:write", "calls:save", "workspace:paste", "workspace:download", "folder:switch",
];

fn takes_time(channel: &str) -> bool {
    channel == "folder:commit-draft" || COMPARE_WORK.contains(&channel)
        || IO_READ.contains(&channel) || ORDERED_WAIT.contains(&channel)
        || URGENT.contains(&channel)
}

fn comparison_key(channel: &str, args: &[DeskValue]) -> String {
    // This one window owns one PR watch list; preserve watch/unwatch order
    // across its explicit checked URLs and never alias a comparison key.
    if channel=="folder:pull-request-watch" {return "pr-watch".to_owned();}
    let id = match (channel, args.first()) {
        ("compare:ask" | "compare:keep" | "compare:retry" | "compare:rerun" | "compare:rerun-checked", Some(DeskValue::Json(Value::String(id)))) => Some(id.as_str()),
        (_, Some(DeskValue::Json(value))) => value["compareId"].as_str(),
        _ => None,
    };
    // Only the exact checked id can select a mutation in the adapter.
    // Malformed calls still go through it, with no arbitrary lane key.
    id.filter(|id| id.strip_prefix("cmp_").is_some_and(|s|(1..=40).contains(&s.len()) && s.bytes().all(|b|b.is_ascii_alphanumeric())))
        .unwrap_or("").to_owned()
}
type Job = Box<dyn FnOnce() + Send>;
struct Work {
    run: Job,
    done: mpsc::Sender<()>,
}
/// One bounded FIFO with at most two in-flight comparisons. The scheduler
/// may skip a job whose own key is active, never an earlier job of the
/// same key. No lock survives the callback; no thread per comparison.
#[derive(Default)]
struct CompareQueue {
    jobs: VecDeque<(String, Work)>,
    active: HashSet<String>,
    closed: bool,
}
struct CompareWorkers {
    state: Arc<(Mutex<CompareQueue>, Condvar)>,
    workers: usize,
}
impl CompareWorkers {
    fn new() -> Self {
        let state = Arc::new((Mutex::new(CompareQueue::default()), Condvar::new()));
        let mut workers = 0;
        for _ in 0..COMPARE_WORKERS {
            let shared = state.clone();
            if std::thread::Builder::new().name("locust-desk-compare".into()).spawn(move || loop {
                let (lock, wake) = &*shared;
                let (key, Work { run, done }) = {
                    let mut st = crate::invariants::lock(lock);
                    loop {
                        if let Some(at) = st.jobs.iter().position(|(key,_)|!st.active.contains(key)) {
                            let (key,work) = st.jobs.remove(at).expect("queued comparison");
                            st.active.insert(key.clone());
                            break (key,work);
                        }
                        if st.closed && st.jobs.is_empty() { return; }
                        st = wake.wait(st).unwrap_or_else(|e|e.into_inner());
                    }
                };
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
                {
                    let mut st = crate::invariants::lock(lock);
                    st.active.remove(&key);
                }
                wake.notify_all();
                let _ = done.send(());
            }).is_ok() { workers += 1; }
        }
        Self { state, workers }
    }
    fn submit(&self, key: String, work: Work) -> bool {
        let (lock,wake)=&*self.state;
        let mut st=crate::invariants::lock(lock);
        if self.workers==0 || st.closed || st.jobs.len()>=CALL_QUEUE {return false;}
        st.jobs.push_back((key,work));
        wake.notify_all();
        true
    }
}
impl Drop for CompareWorkers {
    fn drop(&mut self) {
        let (lock,wake)=&*self.state;
        crate::invariants::lock(lock).closed=true;
        wake.notify_all();
    }
}

struct CallWorkers {
    read: mpsc::SyncSender<Work>,
    io_read: mpsc::SyncSender<Work>,
    act: mpsc::SyncSender<Work>,
    urgent: mpsc::SyncSender<Work>,
    compare: CompareWorkers,
    draft: mpsc::SyncSender<Work>,
}
impl CallWorkers {
    fn lane(name: &str, count: usize) -> mpsc::SyncSender<Work> {
        let (send, receive) = mpsc::sync_channel::<Work>(CALL_QUEUE);
        let receive = Arc::new(Mutex::new(receive));
        for _ in 0..count {
            let jobs = receive.clone();
            let _ = std::thread::Builder::new().name(name.into()).spawn(move || loop {
                let next = crate::invariants::lock(&jobs).recv();
                let Ok(Work { run, done }) = next else { break; };
                // A panicking injected worker must not consume a pool slot
                // forever or strand the frame's completion.
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
                let _ = done.send(());
            });
        }
        send
    }
    fn new() -> Self {
        Self { read: Self::lane("locust-desk-read", READ_WORKERS), io_read: Self::lane("locust-desk-io-read", IO_READ_WORKERS),
            act: Self::lane("locust-desk-act", 1), urgent: Self::lane("locust-desk-stop", 1),
            compare: CompareWorkers::new(), draft: Self::lane("locust-desk-draft", 1) }
    }
    fn submit(&self, access: DeskAccess, channel: &str, key: String, work: Work) -> bool {
        let lane = match access {
            DeskAccess::Read if IO_READ.contains(&channel) => &self.io_read,
            DeskAccess::Read => &self.read,
            DeskAccess::Act if URGENT.contains(&channel) => &self.urgent,
            DeskAccess::Act if COMPARE_WORK.contains(&channel) => return self.compare.submit(key,work),
            DeskAccess::Act if channel=="folder:commit-draft" => &self.draft,
            DeskAccess::Act => &self.act,
        };
        lane.try_send(work).is_ok()
    }
}

type TellFn = Arc<dyn Fn(&str, &[DeskTell]) -> bool + Send + Sync>;
struct CallContext {
    state: Arc<Mutex<DeskHostState>>,
    tell: TellFn,
    voice: Option<Arc<dyn DeskVoice>>,
    window: Arc<dyn Fn() -> Option<DeskWindow> + Send + Sync>,
}
struct PreparedCall {
    device: String,
    id: String,
    channel: String,
    access: DeskAccess,
    epoch: Arc<()>,
    live_epoch: u64,
    window: DeskWindow,
    event: DeskEvent,
    args: Vec<DeskValue>,
    handler: DeskHandler,
}

pub struct DeskHost {
    deps: DeskHostDeps,
    state: Arc<Mutex<DeskHostState>>,
    voice: Option<VoiceDesk>,
    workers: OnceLock<CallWorkers>,
}

fn error_words(err: &str) -> String {
    let trimmed = err.trim();
    if trimmed.is_empty() {
        "Locust on your computer could not do that.".to_owned()
    } else {
        trimmed.chars().take(2_000).collect()
    }
}

impl DeskHost {
    pub fn new(deps: DeskHostDeps) -> Self {
        Self {
            deps,
            state: Arc::new(Mutex::new(DeskHostState {
                active: None,
                live_epoch: 0,
                live: crate::desk_live::Delivery::default(),
                epochs: HashMap::new(),
                admitted_actions: HashSet::new(),
                queues: HashMap::new(),
                queue_order: Vec::new(),
                flushing: false,
                snapshot: None,
                voice_job: None,
            })),
            voice: None,
            workers: OnceLock::new(),
        }
    }

    /// The owner supplies its on-computer voice service and what sends the queued replies: called on the typing
    /// worker once a recording is done, so `flush` may be called from it.
    pub fn with_voice(
        self,
        host: Arc<crate::voice_host::VoiceHost>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        self.with_voice_port(host, wake)
    }

    fn with_voice_port(
        mut self,
        host: Arc<dyn DeskVoice>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        self.voice = Some(VoiceDesk { host, wake });
        self
    }

    fn enqueue(st: &mut DeskHostState, device: &str, item: DeskTell) {
        Self::enqueue_item(st, device, QueuedTell::Ordinary(item));
    }

    fn enqueue_item(st: &mut DeskHostState, device: &str, item: QueuedTell) {
        st.epochs.entry(device.to_owned()).or_insert_with(|| Arc::new(()));
        if !st.queues.contains_key(device) {
            st.queue_order.push(device.to_owned());
        }
        st.queues.entry(device.to_owned()).or_default().push(item);
    }

    fn queue(&self, device: &str, item: DeskTell) {
        Self::enqueue(&mut self.state.lock().unwrap(), device, item);
    }

    fn refuse(&self, device: &str, id: &str, message: &str, refused: bool) {
        self.queue(
            device,
            DeskTell::ResErr {
                id: id.to_owned(),
                message: message.to_owned(),
                refused,
            },
        );
    }

    fn answer_for(&self, device: &str, epoch: &Arc<()>, id: &str, value: &DeskValue) {
        let item = DeskTell::ResOk { id: id.to_owned(), value: desk_encode(value) };
        let mut st = self.state.lock().unwrap();
        if Self::current(&st, device, epoch) { Self::enqueue(&mut st, device, item); }
    }
    fn refuse_for(&self, device: &str, epoch: &Arc<()>, id: &str, message: &str, refused: bool) {
        let mut st = self.state.lock().unwrap();
        if Self::current(&st, device, epoch) {
            Self::enqueue(&mut st, device, DeskTell::ResErr { id: id.to_owned(), message: message.to_owned(), refused });
        }
    }

    fn epoch(&self, device: &str) -> Arc<()> {
        self.state.lock().unwrap().epochs.entry(device.to_owned()).or_insert_with(|| Arc::new(())).clone()
    }

    fn current(st: &DeskHostState, device: &str, epoch: &Arc<()>) -> bool {
        st.epochs.get(device).is_some_and(|known| Arc::ptr_eq(known, epoch))
    }

    fn invalidate(st: &mut DeskHostState, device: &str) {
        st.epochs.remove(device);
        st.queues.remove(device);
        st.queue_order.retain(|d| d != device);
    }

    fn set_active(&self, next: &str, epoch: &Arc<()>) -> bool {
        let was = {
            let mut st = self.state.lock().unwrap();
            if !Self::current(&st, next, epoch) { return false; }
            let was = st.active.replace(next.to_owned());
            st.live_epoch=st.live_epoch.wrapping_add(1);
            st.live.take(Some(next));
            // A retake by the same pairing must not inherit an old page's
            // queued fragments. Other answers keep A2's own admission rules.
            Self::discard_live(&mut st,next);
            if let Some(previous) = &was
                && previous != next
            {
                Self::invalidate(&mut st, previous);
                Self::enqueue(&mut st, previous, DeskTell::Taken { by: "browser".into() });
            }
            if let Some(job) = &st.voice_job && job.device != next {
                job.cancel.store(true, Ordering::Release);
            }
            was
        };
        if let Some(cb) = &self.deps.changed { cb(Some(next)); }
        if was.is_none() { (self.deps.cover)(true); }
        true
    }

    pub fn active(&self) -> Option<String> {
        self.state.lock().unwrap().active.clone()
    }

    /// Render a Settings page for a browser (`for_browser = true`) or for this computer (`false`).
    pub fn settings_page(&self, page_id: &str, for_browser: bool) -> Option<String> {
        render_settings_page(page_id, for_browser)
    }

    /// Seal the cached read snapshot with the caller's 256-bit key.
    pub fn sealed_snapshot(&self, key: &[u8; 32]) -> Option<SealedSnapshot> {
        let st = self.state.lock().unwrap();
        let snap = st.snapshot.as_ref()?;
        seal_snapshot(key, snap).ok()
    }

    /// Open a sealed snapshot with the caller's 256-bit key.
    pub fn open_cached_snapshot(
        &self,
        key: &[u8; 32],
        sealed: &SealedSnapshot,
    ) -> Option<DeskSnapshot> {
        open_snapshot(key, sealed)
    }

    /// Format when the cached read snapshot was last written, relative to `now_ms`.
    pub fn snapshot_label(&self, now_ms: i64) -> Option<String> {
        let st = self.state.lock().unwrap();
        let snap = st.snapshot.as_ref()?;
        Some(snapshot_when(snap.at as i64, now_ms))
    }

    fn call_context(&self) -> CallContext {
        CallContext {
            state: self.state.clone(), tell: self.deps.tell.clone(),
            voice: self.voice.as_ref().map(|v| v.host.clone()), window: self.deps.window.clone(),
        }
    }

    pub fn flush(&self) {
        self.call_context().flush();
    }

    fn handle_call(&self, device: &str, id: &str, channel: &str, args_raw: &str,
        epoch: &Arc<()>, done: &mpsc::Sender<()>, flush_on_answer: bool, actual_frame: bool) -> bool {
        let refuse = |message: &str, refused: bool| {
            if actual_frame { self.refuse_for(device, epoch, id, message, refused); }
            else { self.refuse(device, id, message, refused); }
        };
        let voice_wire_limit = if channel == voice_desk::TRANSCRIBE { voice_desk::MAX_WIRE_ARGS } else { 128 };
        if voice_desk::handles(channel) && args_raw.len() > voice_wire_limit {
            refuse("That call could not be read.", false);
            return false;
        }
        let parsed: Value = match serde_json::from_str(args_raw) {
            Ok(v) => v,
            Err(_) => { refuse("That call could not be read.", false); return false; }
        };
        let Some(arr) = parsed.as_array() else {
            refuse("That call could not be read.", false);
            return false;
        };
        if let Some(refusal) = on_the_computer(true, channel, arr) {
            refuse(refusal, true);
            return false;
        }
        let access = desk_access(channel, arr).unwrap_or(DeskAccess::Read);
        if access == DeskAccess::Act && self.active().as_deref() != Some(device) {
            refuse("Locust is open somewhere else now. Open it here again to do that.", true);
            return false;
        }
        let voice = self.voice.as_ref().filter(|_| voice_desk::handles(channel));
        let handler = self.deps.handlers.lock().unwrap().get(channel).cloned();
        if voice.is_none() && handler.is_none() {
            refuse("Locust on your computer does not know that call.", false);
            return false;
        }
        let Some(win) = (self.deps.window)() else {
            refuse("Locust’s window on your computer is closed. Open Locust there again.", false);
            return false;
        };
        if win.destroyed || win.web_contents.destroyed {
            refuse("Locust’s window on your computer is closed. Open Locust there again.", false);
            return false;
        }
        let event = DeskEvent { sender_id: win.web_contents.id,
            sender_frame_id: win.web_contents.main_frame_id, process_id: win.web_contents.process_id };
        let decoded_args: Vec<DeskValue> = arr.iter().cloned().map(decode_value).collect();
        let mut st = self.state.lock().unwrap();
        let why = if access == DeskAccess::Act && st.active.as_deref() != Some(device) {
            Some("Locust is open somewhere else now. Open it here again to do that.")
        } else if !Self::current(&st, device, epoch) {
            // A displaced or forgotten browser cannot admit this request.
            return false;
        } else if access == DeskAccess::Act && st.admitted_actions.contains(&(device.to_owned(), id.to_owned())) {
            Some("That request was already received. Check what happened before asking again.")
        } else if access == DeskAccess::Act && st.admitted_actions.len() >= MOST_ADMITTED_ACTIONS {
            Some("Locust cannot safely take another action from this browser. Use Locust on your computer.")
        } else {
            if access == DeskAccess::Act { st.admitted_actions.insert((device.to_owned(), id.to_owned())); }
            None
        };
        if let Some(why) = why { drop(st); refuse(why, true); return false; }
        let workers = self.workers.get_or_init(CallWorkers::new);
        if let Some(voice) = voice {
            // Not on the phone link's own thread: "ready" may open the keychain, which can ask the person, and an
            // action waits its turn behind the ones before it. The controller below still owns the recording and its
            // cancel, and answers a cancel when that recording has drained.
            let context = self.call_context();
            let voice = voice.clone();
            let (device, id, channel, epoch) = (device.to_owned(), id.to_owned(), channel.to_owned(), epoch.clone());
            let lane = channel.clone();
            let queued = workers.submit(access, &lane, String::new(), Work { done: done.clone(), run: Box::new(move || {
                let here = {
                    let st = context.state.lock().unwrap();
                    Self::current(&st, &device, &epoch) && (access != DeskAccess::Act || st.active.as_deref() == Some(device.as_str()))
                };
                if here && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    context.handle_voice(&voice, &device, &id, &channel, win, decoded_args, &epoch);
                })).is_err() {
                    context.refuse_for(&device, &epoch, &id, "Locust on your computer could not do that.", false);
                }
                if flush_on_answer { context.flush(); }
            }) });
            drop(st);
            if !queued { refuse("Locust on your computer could not do that.", false); }
            return queued;
        }
        let Some(handler) = handler else { return false; };
        let key = if COMPARE_WORK.contains(&channel) {comparison_key(channel,&decoded_args)} else {String::new()};
        let call = PreparedCall { device: device.into(), id: id.into(), channel: channel.into(),
            access, epoch: epoch.clone(), live_epoch:st.live_epoch, window: win, event, args: decoded_args, handler };
        let context = self.call_context();
        // The nonblocking enqueue and admission share the lock: concurrent
        // frames cannot reverse two accepted mutations before the FIFO.
        let queued = workers.submit(access, channel, key, Work { done: done.clone(), run: Box::new(move || {
            context.run(call);
            if flush_on_answer { context.flush(); }
        }) });
        drop(st);
        if !queued { refuse("Locust on your computer could not do that.", false); }
        queued
    }

    /// Only local setup can emit progress; the existing Desk allowlist and
    /// active-device gate decide where it goes (shared/desk-calls.ts:354–358).
    pub fn voice_progress(&self, percent: u8) {
        if self.voice.is_some() && percent <= 100 {
            self.mirror(voice_desk::PROGRESS, &[DeskValue::Json(json!(percent))]);
        }
    }

    pub fn handle(&self, device: &str, asks: &[DeskAsk]) {
        self.handle_frame(device, asks, false);
    }

    fn handle_frame(&self, device: &str, asks: &[DeskAsk], send_ready: bool) {
        let epoch = self.epoch(device);
        // A frame with just one actual callback keeps the established
        // hello/take/reply/refusal batch. A batch of calls, such as boot,
        // or a standalone callback on the link hands calls to their lane
        // without keeping the relay reader waiting for the first answer.
        let calls = {
            let registry = self.deps.handlers.lock().unwrap();
            asks.iter().filter(|ask| matches!(ask, DeskAsk::Call{channel,..}
                if registry.contains_key(channel) || (self.voice.is_some() && voice_desk::handles(channel)))).count()
        };
        let slow = asks.iter().any(|ask| matches!(ask, DeskAsk::Call { channel, .. } if takes_time(channel)));
        let parallel = calls > 1 || (send_ready && calls == 1 && (asks.len() == 1 || slow));
        let (done, finished) = mpsc::channel();
        let mut pending = 0;
        for ask in asks {
            if !Self::current(&self.state.lock().unwrap(), device, &epoch) { break; }
            match ask {
                DeskAsk::Hello { id } => match (self.deps.hello)() {
                    Err(_) => {
                        self.refuse_for(
                            device,
                            &epoch,
                            id,
                            "Locust on your computer could not say what it is.",
                            false,
                        );
                    }
                    Ok(info) => {
                        let cur = self.active();
                        let active_str = match cur.as_deref() {
                            Some(d) if d == device => "here",
                            None => "computer",
                            Some(_) => "other",
                        };
                        let mut obj = Map::new();
                        obj.insert("version".into(), json!(info.version));
                        obj.insert("computer".into(), json!(info.computer));
                        obj.insert("theme".into(), json!(info.theme));
                        obj.insert("active".into(), json!(active_str));
                        self.answer_for(device, &epoch, id, &DeskValue::Json(Value::Object(obj)));
                    }
                },
                DeskAsk::Take { id } => {
                    if self.set_active(device, &epoch) {
                        self.answer_for(device, &epoch, id, &DeskValue::Json(json!(true)));
                    }
                },
                DeskAsk::Replay { id, what } => {
                    if what == "approvals" && self.active().as_deref() == Some(device) {
                        let waiting = (self.deps.waiting)();
                        let mut st = self.state.lock().unwrap();
                        if Self::current(&st, device, &epoch) && st.active.as_deref() == Some(device) {
                            for req in waiting {
                                Self::enqueue(&mut st, device, DeskTell::Ev {
                                    channel: MISSION_APPROVAL_CHANNEL.into(),
                                    args: desk_encode_args(&[DeskValue::Json(req)]),
                                });
                            }
                        }
                    }
                    self.answer_for(device, &epoch, id, &DeskValue::Json(json!(true)));
                }
                DeskAsk::Call { id, channel, args } => {
                    if self.handle_call(device, id, channel, args, &epoch, &done, send_ready && parallel, send_ready) {
                        if parallel { pending += 1; } else { let _ = finished.recv(); }
                    }
                }
            }
        }
        if !send_ready {
            // Direct callers need a completed response/snapshot. The phone
            // callback does not wait for parallel reads: those workers tell
            // ready answers and the next sealed frame can be admitted.
            for _ in 0..pending { let _ = finished.recv(); }
        }
    }

    pub fn live_epoch(&self) -> (Option<String>,u64) {
        let st=self.state.lock().unwrap();
        (st.active.clone(),st.live_epoch)
    }

    fn discard_live(st:&mut DeskHostState,device:&str) {
        if let Some(items)=st.queues.get_mut(device) {
            items.retain(|item|!matches!(item,QueuedTell::LiveEvent{..}));
        }
    }

    fn enqueue_live(st:&mut DeskHostState,device:&str,update:Value) {
        let args=desk_encode_args(&[DeskValue::Json(update)]);
        let (count,bytes)=st.queues.get(device).into_iter().flatten().fold((0usize,0usize),|(count,bytes),item|{
            match item{QueuedTell::LiveEvent{args,..}=>(count+1,bytes.saturating_add(args.len())),_=>(count,bytes)}
        });
        if count>=512||bytes.saturating_add(args.len())>5*1024*1024 {
            st.live.lose();
            Self::discard_live(st,device);
            return;
        }
        let epoch=st.live_epoch;
        Self::enqueue_item(st,device,QueuedTell::LiveEvent{epoch,args});
    }

    /// Only the exact holding page's private post-write stream can queue a
    /// normalized event. An old watcher owns neither a retake nor a new
    /// browser. None is a dropped feed, never a run's terminal receipt.
    pub fn mirror_persisted_event(&self,device:&str,epoch:u64,update:Option<Value>) {
        let mut st=self.state.lock().unwrap();
        if st.active.as_deref()!=Some(device)||st.live_epoch!=epoch{return;}
        match update {
            Some(update)=>if let Some(update)=st.live.event(update){Self::enqueue_live(&mut st,device,update);},
            None=>{st.live.lose();Self::discard_live(&mut st,device);}
        }
    }

    /// Asks for what is queued to be sent, on a thread of its own, and never waits for the send. The live feed's reader
    /// holds only a few events before it calls itself lost, so it must not stand behind a slow line. What builds up
    /// meanwhile stays in the host's own bounded queue. The thread ends with the last holder of this.
    pub fn sender(host: &Arc<Self>) -> Result<Arc<dyn Fn() + Send + Sync>, String> {
        let (wake, woken) = mpsc::sync_channel::<()>(1);
        let weak = Arc::downgrade(host);
        std::thread::Builder::new().name("locust-desk-send".into()).spawn(move || {
            while woken.recv().is_ok() {
                let Some(host) = weak.upgrade() else { return };
                host.flush();
            }
        }).map_err(|_| "The live browser feed could not start.".to_owned())?;
        // A full slot already promises a send that starts after this event was queued.
        Ok(Arc::new(move || { let _ = wake.try_send(()); }))
    }

    pub fn mirror(&self, channel: &str, args: &[DeskValue]) {
        if !is_desk_event(channel) { return; }
        let mut st = self.state.lock().unwrap();
        if let Some(dev) = st.active.clone() {
            Self::enqueue(&mut st, &dev, DeskTell::Ev {
                channel: channel.to_owned(), args: desk_encode_args(args),
            });
        }
    }

    pub fn take_back(&self) {
        {
            let mut st = self.state.lock().unwrap();
            let Some(was) = st.active.take() else { return; };
            st.live_epoch=st.live_epoch.wrapping_add(1);
            st.live.take(None);
            if let Some(job) = &st.voice_job { job.cancel.store(true, Ordering::Release); }
            Self::invalidate(&mut st, &was);
            Self::enqueue(&mut st, &was, DeskTell::Taken { by: "computer".into() });
        }
        if let Some(cb) = &self.deps.changed { cb(None); }
        (self.deps.cover)(false);
    }

    pub fn forget(&self, device: &str) {
        let was_active = {
            let mut st = self.state.lock().unwrap();
            if let Some(job) = &st.voice_job && job.device == device {
                job.cancel.store(true, Ordering::Release);
            }
            Self::invalidate(&mut st, device);
            st.admitted_actions.retain(|(owner, _)| owner != device);
            if st.active.as_deref() == Some(device) {
                st.active = None;
                st.live_epoch=st.live_epoch.wrapping_add(1);
                st.live.take(None);
                Self::enqueue(&mut st, device, DeskTell::Taken { by: "computer".into() });
                true
            } else { false }
        };
        if was_active {
            if let Some(cb) = &self.deps.changed { cb(None); }
            (self.deps.cover)(false);
        }
    }
}

impl Drop for DeskHost {
    fn drop(&mut self) {
        let mut st = self.state.lock().unwrap();
        if let Some(job) = st.voice_job.take() { job.cancel.store(true, Ordering::Release); }
        // Queued callbacks are not entitled to a result from a closed host.
        st.active = None;
        st.live_epoch=st.live_epoch.wrapping_add(1);
        st.live.take(None);
        st.epochs.clear();
        st.queues.clear();
        st.queue_order.clear();
    }
}

impl CallContext {
    fn answer_for(&self, device: &str, epoch: &Arc<()>, id: &str, value: &DeskValue) {
        let item = DeskTell::ResOk { id: id.to_owned(), value: desk_encode(value) };
        let mut st = crate::invariants::lock(&self.state);
        if DeskHost::current(&st, device, epoch) { DeskHost::enqueue(&mut st, device, item); }
    }
    fn refuse_for(&self, device: &str, epoch: &Arc<()>, id: &str, message: &str, refused: bool) {
        let mut st = crate::invariants::lock(&self.state);
        if DeskHost::current(&st, device, epoch) {
            DeskHost::enqueue(&mut st, device, DeskTell::ResErr { id: id.to_owned(), message: message.to_owned(), refused });
        }
    }

    fn handle_voice(
        &self,
        voice: &VoiceDesk,
        device: &str,
        id: &str,
        channel: &str,
        window: DeskWindow,
        args: Vec<DeskValue>,
        epoch: &Arc<()>,
    ) {
        use voice_desk::{CANCEL, READY, SETTINGS, TRANSCRIBE, public_settings, transcription_result};
        match channel {
            // These are live conditions, not authority to record while the
            // computer is offline. Do not cache key presence or consent here.
            SETTINGS if !args.is_empty() => {
                self.refuse_for(device, epoch, id, "That call could not be read.", false);
            }
            SETTINGS => match voice.host.settings() {
                Ok(settings) => self.answer_for(device, epoch, id, &public_settings(settings)),
                Err(why) => self.refuse_for(device, epoch, id, &error_words(&why), false),
            },
            READY => self.answer_for(device, epoch, id, &voice_desk::ready(voice.host.as_ref(), &args)),
            CANCEL => {
                let mut st = self.state.lock().unwrap();
                let active_here = st.active.as_deref() == Some(device);
                if let Some(job) = &mut st.voice_job
                    && active_here && job.device == device && Arc::ptr_eq(&job.epoch, epoch)
                {
                    // This latch is shared with the exact recording, even if
                    // its worker has not reached the computer's voice host.
                    job.cancel.store(true, Ordering::Release);
                    // Same as Electron: reply after the outstanding job drains.
                    if job.cancel_replies.len() < 16 {
                        job.cancel_replies.push(id.into());
                        return;
                    }
                    drop(st);
                    self.refuse_for(device, epoch, id, "Voice typing is already stopping.", false);
                    return;
                }
                drop(st);
                self.answer_for(device, epoch, id, &DeskValue::Undefined);
            }
            TRANSCRIBE => {
                let (wav, mode) = match voice_desk::capture(args) {
                    Ok(capture) => capture,
                    Err(answer) => { self.answer_for(device, epoch, id, &answer); return; }
                };
                let generation = voice.host.capture_generation();
                let cancel = Arc::new(AtomicBool::new(false));
                {
                    let mut st = self.state.lock().unwrap();
                    if st.active.as_deref() != Some(device) || !DeskHost::current(&st, device, epoch) {
                        drop(st);
                        self.refuse_for(device, epoch, id, "Locust is open somewhere else now. Open it here again to do that.", true);
                        return;
                    }
                    if st.voice_job.is_some() {
                        drop(st);
                        self.answer_for(device, epoch, id, &transcription_result(Err(
                            "Voice typing is already working. Your message is unchanged.".into()
                        )));
                        return;
                    }
                    st.voice_job = Some(BrowserVoiceJob { device: device.into(), epoch: epoch.clone(), cancel: cancel.clone(), cancel_replies: Vec::new() });
                }
                let state = self.state.clone();
                let host = voice.host.clone();
                let wake = voice.wake.clone();
                let current_window = self.window.clone();
                let owner = device.to_owned();
                let answer_id = id.to_owned();
                let worker_cancel = cancel.clone();
                let worker_epoch = epoch.clone();
                let spawned = std::thread::Builder::new().name("locust-desk-voice".into()).spawn(move || {
                    // Recheck the originating window before forwarding the recording.
                    if current_window().as_ref() != Some(&window) {
                        worker_cancel.store(true, Ordering::Release);
                    }
                    let result = if worker_cancel.load(Ordering::Acquire) {
                        Err(voice_desk::CANCELLED.into())
                    } else {
                        // A panicking injected port cannot strand the single work slot.
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            host.transcribe(&wav, mode, worker_cancel.clone(), generation)
                        })).unwrap_or_else(|_| Err(
                            "Voice typing could not finish. Your message is unchanged.".into()
                        ))
                    };
                    let window_still_here = current_window().as_ref() == Some(&window);
                    let capture_still_current = host.capture_generation() == generation;
                    let mut st = state.lock().unwrap();
                    if st.voice_job.as_ref().is_some_and(|job| Arc::ptr_eq(&job.cancel, &worker_cancel)) {
                        let job = st.voice_job.take().expect("matched job");
                        if st.active.as_deref() == Some(owner.as_str()) && DeskHost::current(&st, &owner, &worker_epoch) {
                            let result = if window_still_here && capture_still_current && !worker_cancel.load(Ordering::Acquire) {
                                result
                            } else {
                                Err(voice_desk::CANCELLED.into())
                            };
                            let success = result.is_ok();
                            let value = desk_encode(&transcription_result(result));
                            if success {
                                DeskHost::enqueue_item(&mut st, &owner, QueuedTell::VoiceTranscript {
                                    id: answer_id, value, generation,
                                });
                            } else {
                                DeskHost::enqueue(&mut st, &owner, DeskTell::ResOk { id: answer_id, value });
                            }
                            for id in job.cancel_replies {
                                DeskHost::enqueue(&mut st, &owner, DeskTell::ResOk {
                                    id,
                                    value: desk_encode(&DeskValue::Undefined),
                                });
                            }
                        }
                    }
                    drop(st);
                    wake();
                });
                if spawned.is_err() {
                    let job = self.state.lock().unwrap().voice_job.take();
                    if let Some(job) = job {
                        for id in job.cancel_replies {
                            self.answer_for(device, epoch, &id, &DeskValue::Undefined);
                        }
                    }
                    self.answer_for(device, epoch, id, &transcription_result(Err(
                        "Voice typing could not start here. Your message is unchanged.".into()
                    )));
                }
            }
            _ => unreachable!("filtered voice channel"),
        }
    }

    fn run(&self, call: PreparedCall) {
        let device=call.device.clone();
        let id=call.id.clone();
        let epoch=call.epoch.clone();
        let access=call.access;
        let answered=std::cell::Cell::new(false);
        // A worker can unwind outside the handler itself (e.g. resolving
        // its sender). Do not leave a still-current admitted press waiting
        // forever. A mutating callback may already have done its work:
        // retain admission and say unknown, never invite a replay.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(||self.run_checked(call,&answered))).is_err()
        {
            let mut st=crate::invariants::lock(&self.state);
            // Currently the only work after marking the answer is to queue
            // already projected live Values (no callback, bounded queue).
            // Keep this defensive check if a later projection adds an
            // unwind-capable step: a queued answer must never be replaced
            // by a second, contradictory terminal response.
            if !answered.get() && DeskHost::current(&st,&device,&epoch)
                && (access!=DeskAccess::Act || st.active.as_deref()==Some(device.as_str()))
            {
                let message=if access==DeskAccess::Act {
                    "The request could not be confirmed. Check Locust on your computer before trying again."
                } else { "Locust on your computer could not do that." };
                DeskHost::enqueue(&mut st,&device,DeskTell::ResErr{id,message:message.into(),refused:false});
            }
            // No user/provider callbacks run under this lock. Recover the
            // worker queue even if a result projection itself unwound.
            self.state.clear_poison();
        }
    }

    fn run_checked(&self, call: PreparedCall, answered:&std::cell::Cell<bool>) {
        {
            let st = self.state.lock().unwrap();
            if !DeskHost::current(&st, &call.device, &call.epoch)
                || (call.access == DeskAccess::Act && st.active.as_deref() != Some(&call.device))
            { return; }
        }
        // Acceptance of a call belongs to the sender it resolved. A
        // callback that was queued while the window closed does not run
        // against a newly opened one.
        let same_window = (self.window)().as_ref() == Some(&call.window);
        {
            let st = self.state.lock().unwrap();
            if !DeskHost::current(&st, &call.device, &call.epoch)
                || (call.access == DeskAccess::Act && st.active.as_deref() != Some(&call.device))
            { return; }
        }
        let result = if same_window {
            (call.handler)(&call.event,&call.args)
        } else { Err("Locust’s window on your computer is closed. Open Locust there again.".into()) };
        let mut st = self.state.lock().unwrap();
        if !DeskHost::current(&st, &call.device, &call.epoch) { return; }
        let mut after=Vec::new();
        let result=result.and_then(|val|{
            if st.active.as_deref()==Some(call.device.as_str())&&st.live_epoch==call.live_epoch
                && matches!(call.channel.as_str(),"mission-history:list"|"mission-history:read") {
                after=st.live.history(&call.device,&call.channel,&val)?;
            }
            Ok(val)
        });
        let item = match result {
            Ok(val) => {
                if call.access == DeskAccess::Read {
                    let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
                    let key = snapshot_key(&call.channel, &call.args);
                    st.snapshot = Some(snapshot_with(st.snapshot.as_ref(), &key, val.to_json_lossy(), at));
                }
                DeskTell::ResOk { id: call.id, value: desk_encode(&val) }
            }
            Err(err) => DeskTell::ResErr { id: call.id, message: error_words(&err), refused: false },
        };
        DeskHost::enqueue(&mut st, &call.device, item);
        answered.set(true);
        // The renderer recovers its run in this response. Events covered by
        // it were retired at the cut, and only the later ones come after it.
        for update in after {DeskHost::enqueue_live(&mut st,&call.device,update);}
    }

    fn flush(&self) {
        // Electron serializes batches (desk-host.ts:90–91). A caller never
        // waits behind a flusher on the line: it will also drain what was
        // queued during its tell, then give up ownership under that same
        // lock. No timer, no lost wake at the empty-to-idle boundary.
        {
            let mut st = self.state.lock().unwrap();
            if st.flushing { return; }
            st.flushing = true;
        }
        loop {
            let batches: Vec<(String, Arc<()>, Vec<QueuedTell>)> = {
                let mut st = self.state.lock().unwrap();
                if st.queue_order.is_empty() {
                    st.flushing = false;
                    return;
                }
                let order = std::mem::take(&mut st.queue_order);
                order.into_iter().filter_map(|dev| {
                    let epoch = st.epochs.get(&dev)?.clone();
                    st.queues.remove(&dev).map(|items| (dev, epoch, items))
                }).collect()
            };
            for (device, epoch, items) in batches {
                let mut live_in_batch=None;
                let items: Vec<_> = items.into_iter().filter_map(|item| match item {
                    QueuedTell::Ordinary(tell) => Some(tell),
                    QueuedTell::LiveEvent {epoch,args} => {
                        let st=self.state.lock().unwrap();
                        if st.active.as_deref()!=Some(device.as_str())||st.live_epoch!=epoch{return None;}
                        live_in_batch=Some(epoch);
                        Some(DeskTell::Ev{channel:"codex-mission:update".into(),args})
                    },
                    QueuedTell::VoiceTranscript { id, mut value, generation } => {
                        if self.voice.as_ref().is_none_or(|voice| voice.capture_generation() != generation)
                            || self.state.lock().unwrap().active.as_deref() != Some(&device)
                        { value = desk_encode(&voice_desk::transcription_result(Err(voice_desk::CANCELLED.into()))); }
                        Some(DeskTell::ResOk { id, value })
                    }
                }).collect();
                // This is delivery admission. A batch that is already on
                // the wire cannot be recalled, but revoked queued work is
                // never admitted again. No state lock across the tell.
                if !items.is_empty()&&DeskHost::current(&self.state.lock().unwrap(), &device, &epoch) {
                    let sent=std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.tell)(&device, &items))).unwrap_or(false);
                    if !sent&&let Some(live)=live_in_batch{
                        let mut st=self.state.lock().unwrap();
                        if st.active.as_deref()==Some(device.as_str())&&st.live_epoch==live{
                            st.live.lose();DeskHost::discard_live(&mut st,&device);
                        }
                    }
                }
            }
        }
    }

}

// ---- On the phone link (index.ts `desk: { frame, forget }`) -----------------------------------------------------------

/// A browser's ask, as the phone link hands it on (`isDeskAsk`); anything else is `None`.
pub fn desk_ask_of(value: &Value) -> Option<DeskAsk> {
    let obj = value.as_object()?;
    let id = obj.get("id")?.as_str()?;
    if id.is_empty() || id.encode_utf16().count() > 64 {
        return None;
    }
    let id = id.to_owned();
    match obj.get("kind")?.as_str()? {
        "hello" => Some(DeskAsk::Hello { id }),
        "take" => Some(DeskAsk::Take { id }),
        "replay" => (obj.get("what")?.as_str()? == "approvals").then(|| DeskAsk::Replay { id, what: "approvals".into() }),
        "call" => {
            let channel = obj.get("channel")?.as_str()?;
            let args = obj.get("args")?.as_str()?;
            let length = channel.encode_utf16().count();
            (length > 0 && length <= 120)
                .then(|| DeskAsk::Call { id, channel: channel.to_owned(), args: args.to_owned() })
        }
        _ => None,
    }
}

/// What the computer tells a browser, as the phone link seals it (`DeskTell`).
pub fn desk_tell_json(tell: &DeskTell) -> Value {
    match tell {
        DeskTell::ResOk { id, value } => json!({ "kind": "res", "id": id, "ok": true, "value": value }),
        DeskTell::ResErr { id, message, refused } => {
            let mut said = json!({ "kind": "res", "id": id, "ok": false, "message": message });
            if *refused {
                said["refused"] = json!(true);
            }
            said
        }
        DeskTell::Ev { channel, args } => json!({ "kind": "ev", "channel": channel, "args": args }),
        DeskTell::Taken { by } => json!({ "kind": "taken", "by": by }),
    }
}

/// The phone link's `desk` (index.ts: `frame: (device, asks) => deskLink.handle(device, asks)`, `forget: (device) =>
/// deskLink.forget(device)`): a paired browser's frame is answered, and a device that may no longer have the window lets
/// it go. What each queues is told at once.
impl crate::phone_anywhere::DeskCallbacks for DeskHost {
    fn frame(&self, device: &str, asks: Vec<Value>) {
        let asks: Vec<DeskAsk> = asks.iter().filter_map(desk_ask_of).collect();
        self.handle_frame(device, &asks, true);
        self.flush();
    }

    fn forget(&self, device: &str) {
        DeskHost::forget(self, device);
        self.flush();
    }
}

#[cfg(test)]
#[path = "desk_voice_tests.rs"]
mod voice_tests;

#[cfg(test)]
mod compare_workers_tests {
    use super::*;

    /// Presses on one comparison wait in order behind the one that runs, and only so many of them.
    #[test]
    fn a_comparisons_waiting_presses_are_bounded_and_all_run_once_it_is_free() {
        let workers = CompareWorkers::new();
        let (done, finished) = mpsc::channel();
        let (started, running) = mpsc::channel();
        let (free, held) = mpsc::channel::<()>();
        let first = Work { run: Box::new(move || { started.send(()).unwrap(); let _ = held.recv(); }), done: done.clone() };
        assert!(workers.submit("cmp_one".into(), first));
        running.recv_timeout(std::time::Duration::from_secs(10)).expect("the first press runs");
        let waiting = |key: &str| workers.submit(key.into(), Work { run: Box::new(|| {}), done: done.clone() });
        for at in 0..CALL_QUEUE { assert!(waiting("cmp_one"), "press {at} waits"); }
        assert!(!waiting("cmp_one"), "one more is refused, not kept");
        assert!(!waiting("cmp_two"), "the bound is for them all");
        free.send(()).unwrap();
        for _ in 0..=CALL_QUEUE { finished.recv_timeout(std::time::Duration::from_secs(10)).expect("every kept press ran"); }
        assert!(waiting("cmp_one"), "and there is room again");
    }
}
