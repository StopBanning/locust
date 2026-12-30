//! YOUR PHONE, FROM ANYWHERE (Electron `main/phone-anywhere.ts`, 0.826).
//!
//! Connects out to Locust's relay and keeps one quiet connection open so paired phones and browsers
//! reach Locust from anywhere. Every request and answer is sealed end-to-end (`relay_crypto.rs`);
//! the relay passes along what it cannot read and keeps only hashes of tokens.

use crate::chat_sleep::{PHONE_GRACE, SAMPLE_EVERY, SleepCheck};
use crate::desk::{DeskJoiner, DeskPart, READ_CHANNELS, desk_fits, desk_parts};
use crate::phone_alerts::{AlertKind, PhoneAlert};
use crate::phone_host::{MAX_BODY, PhoneCalls, answer_phone};
use crate::remote_mcp::{AskKind, McpOpening, RemoteMcpAsk, RemoteMcpReply};
use crate::relay_crypto::{
    Direction, LinkKeys, LinkSide, aad_of, device_id_of, from_base64url, link_keys, new_pc_keys,
    open_json, pairing_proof, pairing_token, random_text, same_text, seal_json, sha256_b64url,
    to_base64url,
};
use crate::web_push::{PushSubscriptionKeys, encrypt_push};
use chrono::{DateTime, Utc};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[path="phone_github.rs"]
mod github;
pub use github::github_user;

pub const PHONE_ANYWHERE_FILE: &str = "phone-relay.json";
pub const DEFAULT_RELAY: &str = "https://app.locust.lol";
pub const CODE_MS: i64 = 10 * 60_000;
const MAX_SKEW_MS: i64 = 10 * 60_000;
const COMMAND_MS: u64 = 10_000;
// Electron phone-anywhere.ts:33–34. One beat per current socket.
const PING_MS: u64 = 30_000;
const STALE_MS: i64 = 75_000;
const MAX_NAME: usize = 40;
pub const NOTE_SENDS_WITHIN_MS: i64 = 12 * 60 * 60_000;
pub const NOTE_CHARS: usize = 8_000;
const NOTE_RETRY_MS: u64 = 60_000;
const NOTES_TAKEN_KEPT: usize = 200;
const MAX_FRAME_BYTES: usize = 720 * 1024;

pub const AWAY_FOUND_ALERT_TITLE: &str = "Scout";
pub const AWAY_FOUND_ALERT_BODY: &str = "Scout found something on GitHub while your computer is off.";
pub const AWAY_FOUND_ALERT_TAG: &str = "scout-away";

pub const AWAY_BRIEF_ALERT_TITLE: &str = "Scout";
pub const AWAY_BRIEF_ALERT_BODY: &str = "Your morning brief is ready.";
pub const AWAY_BRIEF_ALERT_TAG: &str = "scout-brief";

pub fn away_found_alert_json() -> Value {
    json!({
        "title": AWAY_FOUND_ALERT_TITLE,
        "body": AWAY_FOUND_ALERT_BODY,
        "tag": AWAY_FOUND_ALERT_TAG,
    })
}

pub fn away_brief_alert_json() -> Value {
    json!({
        "title": AWAY_BRIEF_ALERT_TITLE,
        "body": AWAY_BRIEF_ALERT_BODY,
        "tag": AWAY_BRIEF_ALERT_TAG,
    })
}

// The saved link may contain private material. Only an opaque digest of a
// successfully read but invalid record crosses to the window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DamagedPhone([u8; 32]);

pub enum SavedPhoneReceipt {
    Absent,
    Present,
    Damaged(DamagedPhone),
    Unknown,
}

fn damaged_phone(bytes: &[u8]) -> Option<DamagedPhone> {
    use sha2::{Digest, Sha256};
    if serde_json::from_slice::<Value>(bytes).ok().and_then(|v| Saved::from_json(&v)).is_some() {
        return None;
    }
    Some(DamagedPhone(Sha256::digest(bytes).into()))
}

fn read_phone_bytes(file: &mut fs::File) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    // An incomplete read is unknown, not evidence of damage.
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT { return Err(std::io::Error::other("Saved phone link is too large to read")); }
    Ok(bytes)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn open_saved_phone_unix(store: &crate::store::Store) -> std::io::Result<(fs::File, fs::File)> {
    use std::os::{fd::{AsRawFd, FromRawFd}, unix::fs::OpenOptionsExt};
    let root = fs::OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(store.root())?;
    let name = std::ffi::CString::new(PHONE_ANYWHERE_FILE).expect("fixed filename");
    // Hold the profile directory and never follow a link at the receipt's name.
    let fd = unsafe { libc::openat(root.as_raw_fd(), name.as_ptr(), libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC) };
    if fd < 0 { return Err(std::io::Error::last_os_error()); }
    let file = unsafe { fs::File::from_raw_fd(fd) };
    store.check_open_file(&file)?;
    Ok((root, file))
}

fn checked_saved_phone(store: &crate::store::Store) -> Result<Saved, SavedPhoneReceipt> {
    let path = store.root().join(PHONE_ANYWHERE_FILE);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(SavedPhoneReceipt::Absent),
        Ok(meta) if meta.is_file() => {},
        _ => return Err(SavedPhoneReceipt::Unknown),
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let (_root, mut held) = open_saved_phone_unix(store).map_err(|_| SavedPhoneReceipt::Unknown)?;
    #[cfg(windows)]
    let mut held = crate::store_windows::open_import_source(store, store.root(), PHONE_ANYWHERE_FILE, false).map_err(|_| SavedPhoneReceipt::Unknown)?;
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    let mut held = return Err(SavedPhoneReceipt::Unknown);
    let bytes = read_phone_bytes(&mut held).map_err(|_| SavedPhoneReceipt::Unknown)?;
    let parsed = serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| Saved::from_json(&v));
    use sha2::{Digest, Sha256};
    parsed.ok_or_else(|| SavedPhoneReceipt::Damaged(DamagedPhone(Sha256::digest(&bytes).into())))
}

pub fn probe_saved_phone(store: &crate::store::Store) -> SavedPhoneReceipt {
    match checked_saved_phone(store) {
        Ok(_) => SavedPhoneReceipt::Present,
        Err(receipt) => receipt,
    }
}

/// Only called by the deliberate recovery press. Re-read the exact damaged
/// record before an exclusive, same-directory move; never replace an aside.
/// No room or link is started by this function.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PhoneArchiveError { Unchanged, Unknown }

pub fn set_aside_damaged_phone(store: &crate::store::Store, reviewed: DamagedPhone) -> Result<(), PhoneArchiveError> {
    let name = format!("{PHONE_ANYWHERE_FILE}.damaged-{}", crate::native::uuid_v4().map_err(|_| PhoneArchiveError::Unchanged)?);
    set_aside_damaged_phone_named(store, reviewed, &name)
}

#[cfg(test)]
pub(crate) fn set_aside_damaged_phone_named_for_test(store: &crate::store::Store, reviewed: DamagedPhone, name: &str) -> Result<(), PhoneArchiveError> {
    set_aside_damaged_phone_named(store, reviewed, name)
}

fn set_aside_damaged_phone_named(store: &crate::store::Store, reviewed: DamagedPhone, name: &str) -> Result<(), PhoneArchiveError> {
    let _lock = crate::shared_write::lock(store, PHONE_ANYWHERE_FILE).map_err(|_| PhoneArchiveError::Unchanged)?;
    #[cfg(windows)]
    {
        let mut held = crate::store_windows::open_import_source(store, store.root(), PHONE_ANYWHERE_FILE, true).map_err(|_| PhoneArchiveError::Unchanged)?;
        let bytes = read_phone_bytes(&mut held).map_err(|_| PhoneArchiveError::Unchanged)?;
        if damaged_phone(&bytes) != Some(reviewed) { return Err(PhoneArchiveError::Unchanged); }
        // The Windows held-handle rename refuses an existing destination.
        // Do not clean up this source handle on refusal; it is the old link.
        if crate::store_windows::publish(&held, std::ffi::OsStr::new(&name), false).is_err() {
            return Err(if held.publication_succeeded() { PhoneArchiveError::Unknown } else { PhoneArchiveError::Unchanged });
        }
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        use std::os::{fd::AsRawFd, unix::fs::MetadataExt};
        let (root, mut held) = open_saved_phone_unix(store).map_err(|_| PhoneArchiveError::Unchanged)?;
        let before = held.metadata().map_err(|_| PhoneArchiveError::Unchanged)?;
        if damaged_phone(&read_phone_bytes(&mut held).map_err(|_| PhoneArchiveError::Unchanged)?) != Some(reviewed) { return Err(PhoneArchiveError::Unchanged); }
        let source = held.metadata().map_err(|_| PhoneArchiveError::Unchanged)?;
        if (before.len(), before.ctime(), before.ctime_nsec()) != (source.len(), source.ctime(), source.ctime_nsec()) {
            return Err(PhoneArchiveError::Unchanged);
        }
        let old = std::ffi::CString::new(PHONE_ANYWHERE_FILE).map_err(|_| PhoneArchiveError::Unchanged)?;
        let new = std::ffi::CString::new(name).map_err(|_| PhoneArchiveError::Unchanged)?;
        let fd = root.as_raw_fd();
        // Compare the opened file to the directory entry about to be moved.
        // The destination is no-replace even on a collision.
        let mut entry = std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::fstatat(fd, old.as_ptr(), entry.as_mut_ptr(), libc::AT_SYMLINK_NOFOLLOW) } != 0 { return Err(PhoneArchiveError::Unchanged); }
        let entry = unsafe { entry.assume_init() };
        if source.dev() != entry.st_dev as u64 || source.ino() != entry.st_ino as u64
            || (entry.st_mode & libc::S_IFMT) != libc::S_IFREG { return Err(PhoneArchiveError::Unchanged); }
        #[cfg(target_os = "linux")]
        let moved = unsafe { libc::renameat2(fd, old.as_ptr(), fd, new.as_ptr(), libc::RENAME_NOREPLACE) };
        #[cfg(target_os = "macos")]
        let moved = unsafe { libc::renameatx_np(fd, old.as_ptr(), fd, new.as_ptr(), libc::RENAME_EXCL) };
        if moved != 0 { return Err(PhoneArchiveError::Unchanged); }
        // Do not start the new room until the rename has reached the directory.
        if unsafe { libc::fsync(fd) } != 0 { return Err(PhoneArchiveError::Unknown); }
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    { let _ = (name, reviewed); return Err(PhoneArchiveError::Unchanged); }
    Ok(())
}

// ---- Public types ---------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingCode {
    pub url: String,
    pub until: String,
    pub desk: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedDeviceView {
    pub id: String,
    pub name: String,
    pub added: String,
    pub seen: Option<String>,
    pub online: bool,
    pub alerts: bool,
    pub desk: Option<bool>,
    pub github: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneAnywhereSettings {
    pub enabled: bool,
    pub connected: bool,
    pub code: Option<PairingCode>,
    pub devices: Vec<PairedDeviceView>,
    pub github_login: Option<String>,
    pub message: Option<String>,
    pub night_approvals: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayLetter {
    pub id: String,
    pub at: i64,
    pub from: String,
    pub n: String,
    pub c: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookLetter {
    pub id: String,
    pub at: i64,
    pub hook: String,
    pub body: String,
    pub content_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookLettersPage {
    pub items: Vec<HookLetter>,
    pub lost: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LettersPage {
    pub items: Vec<RelayLetter>,
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteBox {
    pub id: String,
    pub at: i64,
    pub device: String,
    pub n: String,
    pub c: String,
    pub held: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteDelivery {
    Sent,
    Busy,
    Old,
    Gone,
    Failed,
    /// Its start was never answered, so it may be running. The note stays taken: it is never sent again by itself.
    Unknown,
}

impl NoteDelivery {
    fn held_str(self) -> Option<&'static str> {
        match self {
            Self::Old => Some("old"),
            Self::Gone => Some("gone"),
            // The relay knows three words, and drops the whole answer for a fourth (protocol.ts `NOTE_HELD`).
            Self::Failed | Self::Unknown => Some("failed"),
            Self::Sent | Self::Busy => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwayForPhone {
    pub key: String,
    pub repo: String,
}

// ---- Transport & callback traits ------------------------------------------------------------------------------------

pub trait RelaySocketCallbacks: Send + Sync {
    fn on_open(&self);
    fn on_message(&self, text: String);
    fn on_close(&self);
}

pub trait RelaySocket: Send + Sync {
    fn send(&self, text: String) -> Result<(), String>;
    fn close(&self);
    fn set_callbacks(&self, callbacks: Arc<dyn RelaySocketCallbacks>);
}

pub type RelayConnector = Arc<dyn Fn(&str) -> Result<Arc<dyn RelaySocket>, String> + Send + Sync>;

pub trait AwayCallbacks: Send + Sync {
    fn for_phone(&self) -> Option<AwayForPhone>;
    fn refresh(&self);
    fn letter(&self, letter: RelayLetter);
}

pub trait HooksCallbacks: Send + Sync {
    fn refresh(&self);
}

pub trait DeskCallbacks: Send + Sync {
    fn frame(&self, device: &str, asks: Vec<Value>);
    fn forget(&self, device: &str);
}

pub trait NotesCallbacks: Send + Sync {
    fn deliver(&self, mission_id: &str, text: &str) -> NoteDelivery;
}

/// Other apps from anywhere (0.841, remote-mcp.ts): an app's request the relay passed on, answered here, and the relay
/// told again whether it may take apps each time this computer connects.
pub trait McpCallbacks: Send + Sync {
    fn answer(&self, asked: RemoteMcpAsk) -> RemoteMcpReply;
    fn answer_connection(&self, asked: RemoteMcpAsk, _accepting: &dyn Fn() -> bool) -> RemoteMcpReply {
        self.answer(asked)
    }
    fn answer_request(&self, asked: RemoteMcpAsk, accepting: &dyn Fn() -> bool) -> RemoteMcpReply {
        if !accepting() { return RemoteMcpReply { status: 503, body: json!({"error":"pc-offline"}).to_string() }; }
        self.answer(asked)
    }
    fn deny_connections(&self) {}
    fn sync(&self);
}

pub struct PhoneAnywhereOptions {
    pub directory: PathBuf,
    pub calls: Arc<dyn PhoneCalls>,
    pub relay: Arc<dyn Fn() -> String + Send + Sync>,
    pub refusal: Option<Arc<dyn Fn() -> Option<String> + Send + Sync>>,
    pub changed: Option<Arc<dyn Fn(PhoneAnywhereSettings) + Send + Sync>>,
    pub connect: RelayConnector,
    pub now: Option<Arc<dyn Fn() -> i64 + Send + Sync>>,
    pub protect_file: Option<Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>>,
    pub retry_ms: Option<Arc<dyn Fn(u32) -> u64 + Send + Sync>>,
    pub away: Option<Arc<dyn AwayCallbacks>>,
    pub hooks: Option<Arc<dyn HooksCallbacks>>,
    pub desk: Option<Arc<dyn DeskCallbacks>>,
    pub notes: Option<Arc<dyn NotesCallbacks>>,
    pub github_user: Option<Arc<dyn Fn(&str) -> Option<u64> + Send + Sync>>,
    pub computer_name: Option<Arc<dyn Fn() -> Option<String> + Send + Sync>>,
    pub mcp: Option<Arc<dyn McpCallbacks>>,
}

// ---- Persisted state ------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct SavedDevice {
    id: String,
    name: String,
    key: String,
    added: i64,
    seen: Option<i64>,
    seq: u64,
    push: Option<PushSubscriptionKeys>,
    desk: bool,
    desk_seen: HashMap<String, u64>,
    via: Option<String>,
}

#[derive(Clone, Debug)]
struct Saved {
    relay: String,
    room: String,
    token: String,
    private_key: Option<[u8; 32]>,
    public_key: String,
    devices: Vec<SavedDevice>,
    pending_removals: Vec<String>,
    night_approvals: bool,
    notes_taken: Vec<String>,
    closing: bool,
    github: Option<(u64, String)>,
}

#[derive(Clone, Debug)]
struct PairingState {
    secret: String,
    hash: String,
    until: i64,
    used: bool,
    desk: bool,
}

#[derive(Clone, Debug)]
enum CommandAnswer {
    Ok,
    Err(String),
    Failed,
}

struct PendingWaiters {
    commands: HashMap<String, std::sync::mpsc::Sender<CommandAnswer>>,
    letters: HashMap<String, std::sync::mpsc::Sender<Option<LettersPage>>>,
    hook_letters: HashMap<String, std::sync::mpsc::Sender<Option<HookLettersPage>>>,
    notes: HashMap<String, std::sync::mpsc::Sender<Option<Vec<NoteBox>>>>,
}

impl PendingWaiters {
    fn new() -> Self {
        Self {
            commands: HashMap::new(),
            letters: HashMap::new(),
            hook_letters: HashMap::new(),
            notes: HashMap::new(),
        }
    }

    fn fail_all(&mut self) {
        for (_, tx) in self.commands.drain() {
            let _ = tx.send(CommandAnswer::Failed);
        }
        for (_, tx) in self.letters.drain() {
            let _ = tx.send(None);
        }
        for (_, tx) in self.hook_letters.drain() {
            let _ = tx.send(None);
        }
        for (_, tx) in self.notes.drain() {
            let _ = tx.send(None);
        }
    }
}

struct InnerState {
    saved: Option<Saved>,
    keys: HashMap<String, LinkKeys>,
    socket: Option<(u64, Arc<dyn RelaySocket>)>,
    connected: bool,
    heard_ms: i64,
    refused_by_relay: bool,
    mcp_room_occupied: bool,
    online: HashSet<String>,
    // Alerts refused before any transport attempt, for this exact link
    // and the registrations that owned them at the time.
    deferred_alerts: VecDeque<DeferredPhoneAlert>,
    slept_connections: HashSet<u64>,
    deferred_replies: VecDeque<DeferredPhoneReply>,
    /// How many replies the line that was up has taken. One that failed meanwhile knows by it that its own line works
    /// again; what an earlier line still took says nothing of this one.
    replies_taken: u64,
    pairing: Option<PairingState>,
    message: Option<String>,
    attempt: u32,
    retry_scheduled: bool,
    retry_wake_only: bool,
    disposed: bool,
    desk_session: String,
    desk_sent: u64,
    desk_joins: HashMap<String, DeskJoiner>,
    collecting_notes: bool,
    collect_notes_again: bool,
    /// Notes taken whose delivery was never confirmed: asked about again, they are held, not called sent.
    notes_unsure: HashSet<String>,
    // A present line owns one worker, even while its queue is temporarily
    // empty because its head is being handled.
    device_lines: HashMap<String, VecDeque<DeviceMessage>>,
    github_epoch:u64,
    github_closing:bool,
}

impl InnerState {
    /// The line `on` took a reply.
    fn reply_taken(&mut self, on: Option<u64>) {
        if on.is_some() && self.socket.as_ref().map(|(id, _)| *id) == on {
            self.replies_taken += 1;
        }
    }
}

struct DeferredPhoneAlert {
    room: String,
    public_key: String,
    targets: Vec<(String, PushSubscriptionKeys)>,
    alert: PhoneAlert,
}

struct DeferredPhoneReply {
    device: String,
    room: String,
    link: LinkKeys,
    frame: Value,
    /// How many lines did not take it.
    refused: u8,
}

/// A reply this many lines did not take is let go, so the ones behind it are sent.
const REPLY_LINES: u8 = 3;

struct DeviceMessage {
    connection: u64,
    room: String,
    link: LinkKeys,
    n: String,
    c: String,
}

fn device_still_linked(st: &InnerState, device: &str, room: &str, link: &LinkKeys) -> bool {
    !st.disposed
        && !st.refused_by_relay
        && st.saved.as_ref().is_some_and(|held| !held.closing && held.room == room
            && held.devices.iter().any(|d| d.id == device))
        && st.keys.get(device) == Some(link)
}

impl DeviceMessage {
    fn current(&self, st: &InnerState, device: &str) -> bool {
        st.connected && st.socket.as_ref().is_some_and(|(id, _)| *id == self.connection)
            && device_still_linked(st, device, &self.room, &self.link)
    }

    fn can_finish(&self, st: &InnerState, device: &str) -> bool {
        self.current(st, device) || (st.slept_connections.contains(&self.connection)
            && device_still_linked(st, device, &self.room, &self.link))
    }
}

const GITHUB_SIGNED_OUT:&str="Locust on your computer is not signed in with GitHub any more. Pair this browser with a code instead.";
const GITHUB_NOT_CHECKED:&str="Locust on your computer could not check your account with GitHub. Sign in again in a moment.";

struct GithubCheck{active:Arc<Mutex<HashSet<String>>>,device:String}
impl Drop for GithubCheck{
    fn drop(&mut self){self.active.lock().unwrap_or_else(|e|e.into_inner()).remove(&self.device);}
}

#[derive(Clone)]
struct GithubArrival{
    connection:u64,room:String,from:String,device:String,key:String,link:LinkKeys,name:String,
}
impl GithubArrival{
    fn same_line(&self,st:&InnerState)->bool{
        st.connected&&st.socket.as_ref().is_some_and(|(id,_)|*id==self.connection)
            &&st.saved.as_ref().is_some_and(|held|held.room==self.room)
    }
    fn current_state(&self,st:&InnerState,account:&(u64,String),epoch:u64)->bool{
        self.same_line(st)&&!st.disposed&&!st.github_closing&&st.github_epoch==epoch
            &&st.saved.as_ref().is_some_and(|held|!held.closing&&held.github.as_ref()==Some(account))
    }
    fn current(&self,inner:&PhoneAnywhereInner,account:&(u64,String),epoch:u64)->bool{
        !inner.disposed_flag.load(Ordering::SeqCst)&&self.current_state(&inner.state.lock().unwrap(),account,epoch)
    }
    fn refuse(&self,inner:&PhoneAnywhereInner,words:&str){
        // Only the original room/socket can carry this sealed refusal.
        if !self.same_line(&inner.state.lock().unwrap()){return;}
        if let Ok(reply)=seal_json(&self.link.seal,&json!({"v":1,"kind":"refused","message":words}),
            &aad_of(&self.room,&self.device,Direction::PcToDevice)){
            inner.send_frame_on(json!({"t":"send","to":self.from,"n":reply.n,"c":reply.c}),Some(self.connection));
        }
    }
}

struct PhoneAnywhereInner {
    file: PathBuf,
    options: PhoneAnywhereOptions,
    state: Mutex<InnerState>,
    pending: Mutex<PendingWaiters>,
    write_lock: Mutex<()>,
    serial_lock: Mutex<()>,
    // Device grants and removals must never pass one another on this link.
    device_changes: Mutex<()>,
    // Last acknowledged app opening, scoped to a single authenticated socket.
    mcp_opened_on: Mutex<Option<u64>>,
    conn_seq: AtomicU64,
    cmd_seq: AtomicU64,
    in_flight: Mutex<Vec<std::thread::JoinHandle<()>>>,
    connect_in_flight: Mutex<Vec<std::thread::JoinHandle<()>>>,
    accepting_connects: AtomicBool,
    disposed_flag: AtomicBool,
    github_checks:Arc<Mutex<HashSet<String>>>,
    wake: Condvar,
    #[cfg(test)]
    wait_wakes: AtomicU64,
    #[cfg(test)]
    before_device_message: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    #[cfg(test)]
    heartbeat_register: Mutex<Option<Box<dyn FnOnce(Box<dyn Fn() -> bool + Send + Sync>) + Send>>>,
}

#[derive(Clone)]
pub struct PhoneAnywhere {
    inner: Arc<PhoneAnywhereInner>,
}

// ---- Validation helpers ---------------------------------------------------------------------------------------------

fn iso_ms(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .unwrap_or(DateTime::<Utc>::UNIX_EPOCH)
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn default_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn clean_name(value: Option<&Value>) -> String {
    let raw = value.and_then(Value::as_str).unwrap_or("");
    let filtered: String = raw
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '\'' | '.' | ',' | '(' | ')' | '-'))
        .collect();
    let collapsed = filtered.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped: String = collapsed.chars().take(MAX_NAME).collect();
    if clipped.is_empty() {
        "Phone".to_owned()
    } else {
        clipped
    }
}

fn is_b64url_len(s: &str, min: usize, max: usize) -> bool {
    let len = s.len();
    len >= min
        && len <= max
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn push_of(value: &Value) -> Option<PushSubscriptionKeys> {
    let obj = value.as_object()?;
    let endpoint = obj.get("endpoint").and_then(Value::as_str)?;
    if !endpoint.starts_with("https://")
        || endpoint.len() > 1024
        || endpoint.chars().any(char::is_whitespace)
    {
        return None;
    }
    let p256dh = obj.get("p256dh").and_then(Value::as_str)?;
    let auth = obj.get("auth").and_then(Value::as_str)?;
    if !is_b64url_len(p256dh, 87, 87) || !is_b64url_len(auth, 22, 22) {
        return None;
    }
    Some(PushSubscriptionKeys {
        endpoint: endpoint.to_owned(),
        p256dh: p256dh.to_owned(),
        auth: auth.to_owned(),
    })
}

fn letter_id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\d{13}-[A-Za-z0-9_-]{8}$").unwrap())
}

fn mcp_ask_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9_-]{16}$").unwrap())
}

fn hook_id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9_-]{1,80}$").unwrap())
}

fn parse_letter(value: &Value) -> Option<RelayLetter> {
    let obj = value.as_object()?;
    let id = obj.get("id").and_then(Value::as_str)?;
    if !letter_id_re().is_match(id) {
        return None;
    }
    let at = obj.get("at").and_then(Value::as_i64)?;
    let from = obj.get("from").and_then(Value::as_str)?;
    if from != "away" && from != "pc" {
        return None;
    }
    let n = obj.get("n").and_then(Value::as_str)?;
    let c = obj.get("c").and_then(Value::as_str)?;
    Some(RelayLetter {
        id: id.to_owned(),
        at,
        from: from.to_owned(),
        n: n.to_owned(),
        c: c.to_owned(),
    })
}

fn parse_hook_letter(value: &Value) -> Option<HookLetter> {
    let obj = value.as_object()?;
    let id = obj.get("id").and_then(Value::as_str)?;
    let hook = obj.get("hook").and_then(Value::as_str)?;
    let at = obj.get("at").and_then(Value::as_i64)?;
    let body = obj.get("body").and_then(Value::as_str)?;
    let content_type = obj.get("contentType").and_then(Value::as_str)?;
    if !letter_id_re().is_match(id)
        || !hook_id_re().is_match(hook)
        || body.len() > MAX_FRAME_BYTES
        || content_type.len() > 200
    {
        return None;
    }
    Some(HookLetter {
        id: id.to_owned(),
        at,
        hook: hook.to_owned(),
        body: body.to_owned(),
        content_type: content_type.to_owned(),
    })
}

fn parse_note_box(value: &Value) -> Option<NoteBox> {
    let obj = value.as_object()?;
    let id = obj.get("id").and_then(Value::as_str)?;
    let at = obj.get("at").and_then(Value::as_i64)?;
    let device = obj.get("device").and_then(Value::as_str)?;
    let n = obj.get("n").and_then(Value::as_str)?;
    let c = obj.get("c").and_then(Value::as_str)?;
    let held = match obj.get("held") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if matches!(s.as_str(), "old" | "gone" | "failed") => {
            Some(s.clone())
        }
        _ => return None,
    };
    if !letter_id_re().is_match(id) || !is_b64url_len(device, 22, 22) {
        return None;
    }
    Some(NoteBox {
        id: id.to_owned(),
        at,
        device: device.to_owned(),
        n: n.to_owned(),
        c: c.to_owned(),
        held,
    })
}

fn is_desk_ask(value: &Value) -> Option<String> {
    let obj = value.as_object()?;
    let kind = obj.get("kind").and_then(Value::as_str)?;
    let id = obj.get("id").and_then(Value::as_str)?;
    if id.is_empty() || id.len() > 64 {
        return None;
    }
    match kind {
        "hello" | "take" => Some(id.to_owned()),
        "replay" if obj.get("what").and_then(Value::as_str) == Some("approvals") => {
            Some(id.to_owned())
        }
        "call"
            if obj.get("channel").and_then(Value::as_str).is_some()
                && obj.get("args").and_then(Value::as_str).is_some() =>
        {
            Some(id.to_owned())
        }
        _ => None,
    }
}

/// A call that is not one of the plain reads: doing it twice would matter.
fn desk_ask_acts(ask: &Value) -> bool {
    ask["kind"] == "call" && ask["channel"].as_str().is_some_and(|channel| !READ_CHANNELS.contains(&channel))
}

fn parse_desk_part(value: &Value) -> Option<DeskPart> {
    let obj = value.as_object()?;
    if obj.get("v").and_then(Value::as_u64) != Some(1)
        || obj.get("kind").and_then(Value::as_str) != Some("desk-part")
    {
        return None;
    }
    let id = obj.get("id").and_then(Value::as_str)?;
    if id.len() > 64 {
        return None;
    }
    let n = obj.get("n").and_then(Value::as_u64)? as usize;
    let of = obj.get("of").and_then(Value::as_u64)? as usize;
    let text = obj.get("text").and_then(Value::as_str)?;
    Some(DeskPart {
        v: 1,
        kind: "desk-part",
        id: id.to_owned(),
        n,
        of,
        text: text.to_owned(),
    })
}

struct WrittenNote {
    nid: String,
    mission_id: String,
    text: String,
    t: i64,
}

fn parse_written_note(value: &Value) -> Option<WrittenNote> {
    let obj = value.as_object()?;
    if obj.get("v").and_then(Value::as_u64) != Some(1)
        || obj.get("kind").and_then(Value::as_str) != Some("note")
    {
        return None;
    }
    let nid = obj.get("nid").and_then(Value::as_str)?;
    if !is_b64url_len(nid, 16, 32) {
        return None;
    }
    let mission_id = obj.get("missionId").and_then(Value::as_str)?;
    if mission_id.is_empty() || mission_id.len() > 200 {
        return None;
    }
    let text = obj.get("text").and_then(Value::as_str)?;
    if text.trim().is_empty() || text.chars().count() > NOTE_CHARS {
        return None;
    }
    let t = obj.get("t").and_then(Value::as_i64)?;
    Some(WrittenNote {
        nid: nid.to_owned(),
        mission_id: mission_id.to_owned(),
        text: text.to_owned(),
        t,
    })
}

// ---- JSON serialization of Saved ------------------------------------------------------------------------------------

impl Saved {
    fn to_json(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("v".into(), json!(1));
        obj.insert("relay".into(), json!(self.relay));
        obj.insert("room".into(), json!(self.room));
        obj.insert("token".into(), json!(self.token));
        if let Some(pk) = self.private_key {
            obj.insert("key".into(), json!({ "kty": "OKP", "crv": "X25519", "d": to_base64url(&pk) }));
        } else {
            obj.insert("key".into(), json!({}));
        }
        obj.insert("publicKey".into(), json!(self.public_key));
        let devices: Vec<Value> = self
            .devices
            .iter()
            .map(|d| {
                let mut m = Map::new();
                m.insert("id".into(), json!(d.id));
                m.insert("name".into(), json!(d.name));
                m.insert("key".into(), json!(d.key));
                m.insert("added".into(), json!(d.added));
                if let Some(seen) = d.seen {
                    m.insert("seen".into(), json!(seen));
                }
                m.insert("seq".into(), json!(d.seq));
                if let Some(push) = &d.push {
                    m.insert(
                        "push".into(),
                        json!({
                            "endpoint": push.endpoint,
                            "p256dh": push.p256dh,
                            "auth": push.auth,
                        }),
                    );
                }
                if d.desk {
                    m.insert("desk".into(), json!(true));
                }
                if !d.desk_seen.is_empty() {
                    m.insert("deskSeen".into(), json!(d.desk_seen));
                }
                if let Some(via) = &d.via {
                    m.insert("via".into(), json!(via));
                }
                Value::Object(m)
            })
            .collect();
        obj.insert("devices".into(), Value::Array(devices));
        if !self.pending_removals.is_empty() {
            obj.insert("pendingRemovals".into(), json!(self.pending_removals));
        }
        if self.night_approvals {
            obj.insert("nightApprovals".into(), json!(true));
        }
        if !self.notes_taken.is_empty() {
            obj.insert("notesTaken".into(), json!(self.notes_taken));
        }
        if self.closing {
            obj.insert("closing".into(), json!(true));
        }
        if let Some((user, login)) = &self.github {
            obj.insert("github".into(), json!({ "user": user, "login": login }));
        }
        Value::Object(obj)
    }

    fn from_json(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        if obj.get("v").and_then(Value::as_u64) != Some(1) {
            return None;
        }
        let relay = obj.get("relay").and_then(Value::as_str)?;
        if !(relay.starts_with("https://") || relay.starts_with("http://")) {
            return None;
        }
        let room = obj.get("room").and_then(Value::as_str)?;
        let token = obj.get("token").and_then(Value::as_str)?;
        let public_key = obj.get("publicKey").and_then(Value::as_str)?;
        if !is_b64url_len(room, 22, 22)
            || !is_b64url_len(token, 43, 43)
            || !is_b64url_len(public_key, 43, 43)
        {
            return None;
        }
        let key_obj = obj.get("key")?.as_object()?;
        let private_key = key_obj
            .get("d")
            .and_then(Value::as_str)
            .and_then(|d| from_base64url(d).ok())
            .and_then(|bytes| <[u8; 32]>::try_from(bytes.as_slice()).ok());
        let devices_arr = obj.get("devices").and_then(Value::as_array)?;
        let mut devices = Vec::new();
        for item in devices_arr {
            let d = match item.as_object() {
                Some(o) => o,
                None => continue,
            };
            let Some(id) = d.get("id").and_then(Value::as_str) else {
                continue;
            };
            let Some(name) = d.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(key) = d.get("key").and_then(Value::as_str) else {
                continue;
            };
            let added = d.get("added").and_then(Value::as_i64).unwrap_or(0);
            let seen = d.get("seen").and_then(Value::as_i64);
            let seq = d.get("seq").and_then(Value::as_u64).unwrap_or(0);
            let push = d.get("push").and_then(push_of);
            let desk = d.get("desk").and_then(Value::as_bool) == Some(true);
            let mut desk_seen = HashMap::new();
            if let Some(ds) = d.get("deskSeen").and_then(Value::as_object) {
                for (k, v) in ds {
                    if let Some(q) = v.as_u64() {
                        desk_seen.insert(k.clone(), q);
                    }
                }
            }
            let via = d.get("via").and_then(Value::as_str).map(str::to_owned);
            devices.push(SavedDevice {
                id: id.to_owned(),
                name: name.to_owned(),
                key: key.to_owned(),
                added,
                seen,
                seq,
                push,
                desk,
                desk_seen,
                via,
            });
        }
        let mut pending_removals = Vec::new();
        if let Some(field) = obj.get("pendingRemovals") {
            for id in field.as_array()? {
                let id = id.as_str().filter(|id| is_b64url_len(id, 22, 22))?;
                if pending_removals.iter().any(|one| one == id) { return None; }
                pending_removals.push(id.to_owned());
            }
        }
        devices.retain(|device| !pending_removals.contains(&device.id));
        let night_approvals = obj.get("nightApprovals").and_then(Value::as_bool) == Some(true);
        let notes_taken = obj
            .get("notesTaken")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let closing = obj.get("closing").and_then(Value::as_bool) == Some(true);
        let github = obj.get("github").and_then(Value::as_object).and_then(|g| {
            let user = g.get("user").and_then(Value::as_u64)?;
            let login = g.get("login").and_then(Value::as_str)?;
            Some((user, login.to_owned()))
        });
        Some(Self {
            relay: relay.to_owned(),
            room: room.to_owned(),
            token: token.to_owned(),
            private_key,
            public_key: public_key.to_owned(),
            devices,
            pending_removals,
            night_approvals,
            notes_taken,
            closing,
            github,
        })
    }
}

// ---- Socket callback bridge -----------------------------------------------------------------------------------------

struct SocketBridge {
    inner: Arc<PhoneAnywhereInner>,
    conn_id: u64,
    token: String,
}

impl RelaySocketCallbacks for SocketBridge {
    fn on_open(&self) {
        let sock = {
            let st = self.inner.state.lock().unwrap();
            match &st.socket {
                Some((id, s)) if *id == self.conn_id => Some(Arc::clone(s)),
                _ => None,
            }
        };
        if let Some(s) = sock {
            let _ = s.send(json!({ "t": "auth", "as": "pc", "token": self.token }).to_string());
        }
    }

    fn on_message(&self, text: String) {
        self.inner.heard_frame(self.conn_id, &text);
    }

    fn on_close(&self) {
        let should_reconnect = {
            let mut st = self.inner.state.lock().unwrap();
            match &st.socket {
                Some((id, _)) if *id == self.conn_id => {
                    st.socket = None;
                    st.connected = false;
                    st.online.clear();
                    self.inner.wake.notify_all();
                    true
                }
                _ => false,
            }
        };
        if should_reconnect {
            self.inner.pending.lock().unwrap().fail_all();
            self.inner.tell();
            self.inner.reconnect_later();
        }
    }
}

// ---- Implementation -------------------------------------------------------------------------------------------------

impl PhoneAnywhere {
    pub fn new(options: PhoneAnywhereOptions) -> Self {
        let file = options.directory.join(PHONE_ANYWHERE_FILE);
        Self {
            inner: Arc::new(PhoneAnywhereInner {
                file,
                options,
                state: Mutex::new(InnerState {
                    saved: None,
                    keys: HashMap::new(),
                    socket: None,
                    connected: false,
                    heard_ms: 0,
                    refused_by_relay: false,
                    mcp_room_occupied: false,
                    online: HashSet::new(),
                    deferred_alerts: VecDeque::new(),
                    slept_connections: HashSet::new(),
                    deferred_replies: VecDeque::new(),
                    replies_taken: 0,
                    pairing: None,
                    message: None,
                    attempt: 0,
                    retry_scheduled: false,
                    retry_wake_only: false,
                    disposed: false,
                    desk_session: random_text(9),
                    desk_sent: 0,
                    desk_joins: HashMap::new(),
                    collecting_notes: false,
                    collect_notes_again: false,
                    notes_unsure: HashSet::new(),
                    device_lines: HashMap::new(),
                    github_epoch:0,
                    github_closing:false,
                }),
                pending: Mutex::new(PendingWaiters::new()),
                write_lock: Mutex::new(()),
                serial_lock: Mutex::new(()),
                device_changes: Mutex::new(()),
                mcp_opened_on: Mutex::new(None),
                conn_seq: AtomicU64::new(1),
                cmd_seq: AtomicU64::new(1),
                in_flight: Mutex::new(Vec::new()),
                connect_in_flight: Mutex::new(Vec::new()),
                accepting_connects: AtomicBool::new(true),
                disposed_flag: AtomicBool::new(false),
                github_checks:Arc::new(Mutex::new(HashSet::new())),
                wake: Condvar::new(),
                #[cfg(test)]
                wait_wakes: AtomicU64::new(0),
                #[cfg(test)]
                before_device_message: Mutex::new(None),
                #[cfg(test)]
                heartbeat_register: Mutex::new(None),
            }),
        }
    }

    #[cfg(any(test,feature="test-hooks"))]
    pub fn github_checks_for_test(&self)->usize{
        self.inner.github_checks.lock().unwrap().len()
    }

    pub fn settings(&self) -> PhoneAnywhereSettings {
        let _guard = crate::invariants::gate(&self.inner.serial_lock);
        self.inner.settings_snapshot()
    }

    /// Electron phone-anywhere.ts:825–831. The account is the authenticated
    /// GitHub identity of this non-closing relay room, not the gh CLI's user.
    /// The caller is a worker: like settings(), wait for the phone's queue.
    pub fn account_link(&self) -> Option<crate::your_account::AccountLink> {
        let _guard = crate::invariants::gate(&self.inner.serial_lock);
        let st = self.inner.state.lock().unwrap();
        let held = st.saved.as_ref()?;
        if st.disposed || held.closing { return None; }
        let (user, login) = held.github.as_ref()?;
        Some(crate::your_account::AccountLink {
            relay: held.relay.clone(), room: held.room.clone(),
            token: held.token.clone(), user: *user, login: login.clone(),
        })
    }

    /// An inexpensive stamp for window receipt ownership. No authentication
    /// material leaves the phone owner; an action still reads account_link
    /// afresh through its serial queue on its worker.
    pub fn belongs_to_profile(&self, profile: &Path) -> bool {
        self.inner.options.directory == profile
    }

    pub fn account_identity(&self) -> Option<(String, u64)> {
        let st = self.inner.state.lock().unwrap();
        let held = st.saved.as_ref()?;
        if st.disposed || held.closing { return None; }
        Some((held.room.clone(), held.github.as_ref()?.0))
    }

    pub fn connected(&self) -> bool {
        self.inner.state.lock().unwrap().connected
    }

    /// Off was asked for and the relay has not confirmed it: the room's token is kept to reset it once the line is back.
    pub fn closing(&self) -> bool {
        self.inner.state.lock().unwrap().saved.as_ref().is_some_and(|held| held.closing)
    }

    pub fn room(&self) -> Option<(String, String)> {
        let st = self.inner.state.lock().unwrap();
        let held = st.saved.as_ref()?;
        if held.closing {
            None
        } else {
            Some((held.relay.clone(), held.room.clone()))
        }
    }

    pub fn load(&self) -> PhoneAnywhereSettings {
        let _guard = crate::invariants::gate(&self.inner.serial_lock);
        // Preserve the legacy standalone settings read. The window decides
        // whether a saved room was actually recovered through the checked
        // variant below, never from this empty snapshot.
        let _ = self.load_saved_inner();
        self.inner.settings_snapshot()
    }

    /// A previously observed marker must actually load before the window
    /// can publish a phone setting. Return whether the parsed receipt was
    /// Closing, even if its relay reset has already removed the room by
    /// the time the window reads the settings.
    pub fn load_saved_checked(&self, store: &crate::store::Store) -> Result<(PhoneAnywhereSettings, bool), SavedPhoneReceipt> {
        let _guard = crate::invariants::gate(&self.inner.serial_lock);
        if store.root() != self.inner.options.directory { return Err(SavedPhoneReceipt::Unknown); }
        {
            let st = self.inner.state.lock().unwrap();
            if st.disposed { return Err(SavedPhoneReceipt::Unknown); }
            if let Some(saved) = st.saved.as_ref() {
                let closing = saved.closing;
                drop(st);
                return Ok((self.inner.settings_snapshot(), closing));
            }
        }
        let closing = self.install_saved(checked_saved_phone(store)?);
        Ok((self.inner.settings_snapshot(), closing))
    }

    // Called under serial_lock by both load roads.
    fn load_saved_inner(&self) -> Option<bool> {
        {
            let st = self.inner.state.lock().unwrap();
            if st.disposed { return None; }
            if let Some(saved) = st.saved.as_ref() { return Some(saved.closing); }
        }
        let text = fs::read_to_string(&self.inner.file).ok()?;
        let val = serde_json::from_str::<Value>(&text).ok()?;
        let held = Saved::from_json(&val)?;
        Some(self.install_saved(held))
    }

    fn install_saved(&self, held: Saved) -> bool {
        let closing = held.closing;
        if closing {
            {
                let mut st = self.inner.state.lock().unwrap();
                st.saved = Some(held);
                st.refused_by_relay = false;
            }
            self.inner.connect();
        } else {
            self.inner.start(held);
        }
        closing
    }

    pub fn set_enabled(&self, enabled: bool) -> PhoneAnywhereSettings {
        let _guard = crate::invariants::gate(&self.inner.serial_lock);
        if self.inner.disposed_flag.load(Ordering::SeqCst) {
            return self.inner.settings_snapshot();
        }
        if enabled {
            if self.inner.refusal().is_some() {
                return self.inner.settings_snapshot();
            }
            let (is_closing, has_saved) = {
                let st = self.inner.state.lock().unwrap();
                (
                    st.saved.as_ref().is_some_and(|s| s.closing),
                    st.saved.is_some(),
                )
            };
            if is_closing {
                return self.inner.settings_snapshot();
            }
            self.inner.accepting_connects.store(true, Ordering::SeqCst);
            if !has_saved {
                let pc = new_pc_keys();
                let relay_url = (self.inner.options.relay)()
                    .trim_end_matches('/')
                    .to_owned();
                let held = Saved {
                    relay: if relay_url.is_empty() {
                        DEFAULT_RELAY.to_owned()
                    } else {
                        relay_url
                    },
                    room: random_text(16),
                    token: random_text(32),
                    private_key: Some(pc.private_key),
                    public_key: pc.public_key,
                    devices: Vec::new(),
                    pending_removals: Vec::new(),
                    night_approvals: false,
                    notes_taken: Vec::new(),
                    closing: false,
                    github: None,
                };
                {
                    let mut st = self.inner.state.lock().unwrap();
                    st.saved = Some(held.clone());
                }
                if self.inner.persist().is_err() {
                    let mut st = self.inner.state.lock().unwrap();
                    st.saved = None;
                    st.message =
                        Some("Locust could not save what pairs your phone. It is still off.".into());
                    return self.inner.settings_from(&st);
                }
                self.inner.start(held);
            } else {
                self.inner.connect();
            }
            self.inner.new_code_inner(false);
            {
                let mut st = self.inner.state.lock().unwrap();
                st.message = None;
            }
            return self.inner.settings_snapshot();
        }

        self.inner.deny_and_join_connections();
        // Turning off: forget every desk device first.
        let device_ids: Vec<String> = {
            let st = self.inner.state.lock().unwrap();
            st.saved
                .as_ref()
                .map(|s| s.devices.iter().map(|d| d.id.clone()).collect())
                .unwrap_or_default()
        };
        if let Some(desk) = &self.inner.options.desk {
            for id in &device_ids {
                desk.forget(id);
            }
        }
        let has_saved = {
            let mut st = self.inner.state.lock().unwrap();
            if let Some(held) = st.saved.as_mut()
                && !held.closing
            {
                held.private_key = None;
                held.devices.clear();
                held.closing = true;
                st.keys.clear();
                st.slept_connections.clear();
                st.deferred_replies.clear();
                st.pairing = None;
                st.message = None;
            }
            st.saved.is_some()
        };
        if has_saved {
            let _ = self.inner.persist();
            self.inner.let_go();
        } else {
            self.inner.forget_room();
        }
        self.inner.settings_snapshot()
    }

    pub fn new_code(&self) -> PhoneAnywhereSettings {
        let _guard = crate::invariants::gate(&self.inner.serial_lock);
        let ok = {
            let st = self.inner.state.lock().unwrap();
            !st.disposed && st.saved.as_ref().is_some_and(|s| !s.closing)
        };
        if ok {
            self.inner.new_code_inner(false);
        }
        self.inner.settings_snapshot()
    }

    /// Open in your browser (0.838): makes a one-time code for the full window (`desk: true`), opened at the relay.
    pub fn desk_code(&self) -> Option<String> {
        let made = {
            let _guard = crate::invariants::gate(&self.inner.serial_lock);
            let ok = {
                let st = self.inner.state.lock().unwrap();
                !st.disposed && st.saved.as_ref().is_some_and(|s| !s.closing)
            };
            if ok {
                self.inner.new_code_inner(true);
            }
            self.inner.settings_snapshot()
        };
        let code = made.code?;
        if !code.desk {
            return None;
        }
        let (hash, until, connected) = {
            let st = self.inner.state.lock().unwrap();
            let p = st.pairing.as_ref()?;
            (p.hash.clone(), p.until, st.connected)
        };
        if !connected {
            return None;
        }
        if self.inner.command(json!({ "t": "pair-open", "hash": hash, "until": until })) {
            Some(code.url)
        } else {
            None
        }
    }

    /// Where to send the person to tie this computer to their GitHub account, or None with why in Settings' note.
    pub fn github_link(&self) -> Option<String> {
        let (relay, room, public_key) = {
            let mut st = self.inner.state.lock().unwrap();
            if !st.connected || st.saved.as_ref().is_none_or(|s| s.closing) {
                st.message = Some("Locust is not connected to its relay yet. Try again in a moment.".into());
                drop(st);
                self.inner.tell();
                return None;
            }
            let held = st.saved.as_ref()?;
            (held.relay.clone(), held.room.clone(), held.public_key.clone())
        };
        let link = random_text(32);
        let name = computer_name_of(
            self.inner
                .options
                .computer_name
                .as_ref()
                .and_then(|f| f())
                .as_deref(),
        );
        let answer = self.inner.answer_of(json!({
            "t": "github-open",
            "hash": sha256_b64url(&link),
            "key": public_key,
            "name": name,
        }));
        match answer {
            CommandAnswer::Ok => {
                self.inner.state.lock().unwrap().message = None;
                self.inner.tell();
                Some(format!("{relay}/v1/github/start?room={room}&link={link}"))
            }
            CommandAnswer::Err(c) if c == "github-off" => {
                self.inner.state.lock().unwrap().message =
                    Some("Locust\u{2019}s relay does not offer signing in with GitHub yet.".into());
                self.inner.tell();
                None
            }
            _ => {
                self.inner.state.lock().unwrap().message = Some(
                    "Locust\u{2019}s relay did not answer, or does not offer signing in with GitHub yet. Try again in a moment."
                        .into(),
                );
                self.inner.tell();
                None
            }
        }
    }

    /// No browser signs in with GitHub any more. Browsers already let in stay paired until removed.
    pub fn github_sign_out(&self) -> PhoneAnywhereSettings {
        let _guard = crate::invariants::gate(&self.inner.serial_lock);
        let has_github = {
            let mut st = self.inner.state.lock().unwrap();
            let had=!st.disposed && st.saved.as_ref().is_some_and(|s| s.github.is_some());
            if had{st.github_epoch=st.github_epoch.wrapping_add(1);st.github_closing=true;}
            had
        };
        if !has_github {
            return self.inner.settings_snapshot();
        }
        if !self.inner.command(json!({ "t": "github-close" })) {
            let mut st=self.inner.state.lock().unwrap();
            st.github_closing=false;
            st.message = Some(
                "Locust\u{2019}s relay did not answer. Signing in with GitHub is still on; try again in a moment."
                    .into(),
            );
            drop(st);
            return self.inner.settings_snapshot();
        }
        {
            let mut st = self.inner.state.lock().unwrap();
            st.github_closing=false;
            if let Some(held) = st.saved.as_mut() {
                held.github = None;
            }
            st.message = None;
        }
        let _ = self.inner.persist();
        self.inner.tell();
        self.inner.settings_snapshot()
    }

    pub fn set_desk(&self, device: &str, on: bool) -> PhoneAnywhereSettings {
        let _guard = crate::invariants::gate(&self.inner.serial_lock);
        let found = {
            let mut st = self.inner.state.lock().unwrap();
            if st.disposed {
                return self.inner.settings_from(&st);
            }
            let Some(held) = st.saved.as_mut() else {
                return self.inner.settings_from(&st);
            };
            if let Some(d) = held.devices.iter_mut().find(|d| d.id == device) {
                d.desk = on;
                d.desk_seen.clear();
                true
            } else {
                false
            }
        };
        if !found {
            return self.inner.settings_snapshot();
        }
        if self.inner.persist().is_err() {
            self.inner.state.lock().unwrap().message =
                Some("That setting could not be saved. It lasts until Locust closes.".into());
        }
        if !on && let Some(desk) = &self.inner.options.desk {
            desk.forget(device);
        }
        self.inner.tell();
        self.inner.settings_snapshot()
    }

    /// phone-anywhere.ts:1032–1037. The choice lives on the saved phone link.
    pub fn set_night_approvals(&self, on: bool) -> PhoneAnywhereSettings {
        let _guard = crate::invariants::gate(&self.inner.serial_lock);
        {
            let mut st = self.inner.state.lock().unwrap();
            if st.disposed {
                return self.inner.settings_from(&st);
            }
            let Some(held) = st.saved.as_mut().filter(|saved| !saved.closing) else {
                return self.inner.settings_from(&st);
            };
            held.night_approvals = on;
        }
        if self.inner.persist().is_err() {
            self.inner.state.lock().unwrap().message =
                Some("That setting could not be saved. It lasts until Locust closes.".into());
        }
        self.inner.tell();
        self.inner.settings_snapshot()
    }

    pub fn remove(&self, device: &str) -> PhoneAnywhereSettings {
        let _guard = crate::invariants::gate(&self.inner.serial_lock);
        let _devices = crate::invariants::gate(&self.inner.device_changes);
        let found = {
            let mut st = self.inner.state.lock().unwrap();
            if st.disposed { return self.inner.settings_from(&st); }
            let Some(held) = st.saved.as_mut().filter(|held| !held.closing) else {
                return self.inner.settings_from(&st);
            };
            let before = held.devices.len();
            held.devices.retain(|d| d.id != device);
            let found = before != held.devices.len() || held.pending_removals.iter().any(|id| id == device);
            if found {
                if !held.pending_removals.iter().any(|id| id == device) {
                    held.pending_removals.push(device.to_owned());
                }
                st.keys.remove(device);
                st.deferred_replies.retain(|reply| reply.device != device);
                st.online.remove(device);
            }
            found
        };
        if !found { return self.inner.settings_snapshot(); }
        if let Some(desk) = &self.inner.options.desk { desk.forget(device); }
        self.inner.retry_removals(None);
        drop(_devices);
        drop(_guard);
        if self.away_ready() && let Some(away) = &self.inner.options.away { away.refresh(); }
        self.inner.tell();
        self.inner.settings_snapshot()
    }

    /// Away refreshes must not publish more alerts while a removal is waiting for its receipt.
    /// This is local knowledge: an offline relay cannot be changed until the line returns.
    pub fn away_ready(&self) -> bool {
        let st = self.inner.state.lock().unwrap();
        st.connected && !st.disposed && st.saved.as_ref().is_some_and(|held|
            !held.closing && held.pending_removals.is_empty())
    }

    pub fn alert(&self, alert: &PhoneAlert) -> usize {
        if self.inner.refusal().is_some() { return 0; }
        let (job, connection) = {
            let mut st = self.inner.state.lock().unwrap();
            let Some(held) = st.saved.as_ref().filter(|held| !held.closing) else { return 0; };
            if st.disposed { return 0; }
            let job=DeferredPhoneAlert {
                room:held.room.clone(), public_key:held.public_key.clone(), alert:alert.clone(),
                targets:held.devices.iter().filter(|d|!st.connected || !st.online.contains(&d.id))
                    .filter_map(|d|d.push.clone().map(|push|(d.id.clone(),push))).collect(),
            };
            if job.targets.is_empty(){return 0;}
            if !st.connected {
                // No transport attempt has taken place. Only these alerts
                // can be offered later; an unknown push receipt never retries.
                if st.deferred_alerts.len()>=32{st.deferred_alerts.pop_front();}
                st.deferred_alerts.push_back(job);
                return 0;
            }
            let Some((connection,_))=st.socket.as_ref() else{return 0;};
            (job,*connection)
        };
        self.inner.deliver_alert(job,connection)
    }

    /// Where other apps reach this computer from anywhere (0.841): its room's MCP address, while From anywhere is on.
    pub fn mcp_address(&self) -> Option<String> {
        let st = self.inner.state.lock().unwrap();
        let held = st.saved.as_ref().filter(|held| !held.closing)?;
        Some(format!("{}/v1/room/{}/mcp", held.relay, held.room))
    }

    /// The relay takes apps for this room, or no longer: off forgets every app it registered. With no room there is
    /// nothing to turn off, and nothing can be turned on.
    pub fn mcp_open(&self, on: bool) -> bool {
        self.mcp_opening(on) == McpOpening::Accepted
    }

    pub fn mcp_room_occupied(&self) -> bool {
        self.inner.state.lock().unwrap().mcp_room_occupied
    }

    pub fn mcp_opening(&self, on: bool) -> McpOpening {
        // The settings switch and a late auth sync can both ask to open. Hold our own lock
        // through the acknowledgement, without taking the socket reader's state lock.
        let mut opened_on = self.inner.mcp_opened_on.lock().unwrap();
        if !on {
            *opened_on = None;
        }
        let connection = {
            let st = self.inner.state.lock().unwrap();
            if !st.saved.as_ref().is_some_and(|held| !held.closing) {
                return if on { McpOpening::Unreachable } else { McpOpening::Accepted };
            }
            if st.mcp_room_occupied {
                return McpOpening::Occupied;
            }
            let Some((connection, _)) = st.socket.as_ref().filter(|_| st.connected) else {
                return McpOpening::Unreachable;
            };
            *connection
        };
        if on && *opened_on == Some(connection) {
            return McpOpening::Accepted;
        }
        let frame = json!({ "t": if on { "mcp-open" } else { "mcp-close" } });
        match self.inner.answer_of_on(frame, Some(connection)) {
            CommandAnswer::Ok => {
                if on {
                    *opened_on = Some(connection);
                }
                McpOpening::Accepted
            }
            CommandAnswer::Err(code) if code == "mcp-already-open" => McpOpening::Occupied,
            _ => McpOpening::Unreachable,
        }
    }

    /// The apps' live keys, by hash (remote_mcp's `share`): the relay answers their hello while this computer is off.
    /// `false` with no room or no line; the next connect tells it again.
    pub fn mcp_keys(&self, keys: Value) -> bool {
        let connection = {
            let st = self.inner.state.lock().unwrap();
            if !st.saved.as_ref().is_some_and(|held| !held.closing) || !st.connected {
                return false;
            }
            let Some((connection, _)) = st.socket.as_ref() else {
                return false;
            };
            *connection
        };
        matches!(self.inner.answer_of_on(json!({ "t": "mcp-keys", "keys": keys }), Some(connection)), CommandAnswer::Ok)
    }

    pub fn hook_open(&self, hook: &str, hash: &str) -> bool {
        if self
            .inner
            .state
            .lock()
            .unwrap()
            .saved
            .as_ref()
            .is_some_and(|s| s.closing)
        {
            return false;
        }
        self.inner
            .command(json!({ "t": "hook-open", "hook": hook, "hash": hash }))
    }

    pub fn hook_close(&self, hook: &str) -> bool {
        self.inner.command(json!({ "t": "hook-close", "hook": hook }))
    }

    pub fn hook_collected(&self, hook: &str, letters: &[String]) -> bool {
        self.inner.command(json!({
            "t": "hook-collected",
            "hook": hook,
            "letters": letters,
        }))
    }

    pub fn hook_letters(&self, hook: &str) -> Option<HookLettersPage> {
        let id = self.inner.next_cmd_id();
        let (tx, rx) = std::sync::mpsc::channel();
        self.inner
            .pending
            .lock()
            .unwrap()
            .hook_letters
            .insert(id.clone(), tx);
        if !self
            .inner
            .send_frame(json!({ "t": "hook-letters", "hook": hook, "id": id }))
        {
            self.inner.pending.lock().unwrap().hook_letters.remove(&id);
            return None;
        }
        let res = rx.recv_timeout(Duration::from_millis(COMMAND_MS)).ok().flatten();
        self.inner.pending.lock().unwrap().hook_letters.remove(&id);
        res
    }

    pub fn away_open(&self, hash: &str) -> bool {
        if !self.away_ready() { return false; }
        let _devices = crate::invariants::gate(&self.inner.device_changes);
        if self
            .inner
            .state
            .lock()
            .unwrap()
            .saved
            .as_ref()
            .is_some_and(|s| s.closing || !s.pending_removals.is_empty())
        {
            return false;
        }
        self.inner.command(json!({ "t": "away-open", "hash": hash }))
    }

    pub fn away_close(&self) -> bool {
        self.inner.command(json!({ "t": "away-close" }))
    }

    pub fn keep_away_alerts(&self) -> bool {
        if !self.away_ready() { return false; }
        let _devices = crate::invariants::gate(&self.inner.device_changes);
        let devices: Vec<(String, PushSubscriptionKeys)> = {
            let st = self.inner.state.lock().unwrap();
            let Some(held) = st.saved.as_ref() else {
                return false;
            };
            if !st.connected || !held.pending_removals.is_empty() {
                return false;
            }
            held.devices
                .iter()
                .filter_map(|d| d.push.clone().map(|p| (d.id.clone(), p)))
                .collect()
        };
        let found_str = away_found_alert_json().to_string();
        let brief_str = away_brief_alert_json().to_string();
        let mut alerts = Vec::new();
        for (id, push) in devices {
            let Ok(found_enc) = encrypt_push(&push.p256dh, &push.auth, &found_str, None) else {
                continue;
            };
            let Ok(brief_enc) = encrypt_push(&push.p256dh, &push.auth, &brief_str, None) else {
                continue;
            };
            alerts.push(json!({
                "device": id,
                "endpoint": push.endpoint,
                "found": to_base64url(&found_enc),
                "brief": to_base64url(&brief_enc),
            }));
        }
        self.inner.command(json!({ "t": "away-alerts", "alerts": alerts }))
    }

    pub fn post(&self, n: &str, c: &str) -> bool {
        self.inner.command(json!({ "t": "post", "n": n, "c": c }))
    }

    pub fn letters(&self, after: Option<&str>) -> Option<LettersPage> {
        let id = self.inner.next_cmd_id();
        let (tx, rx) = std::sync::mpsc::channel();
        self.inner
            .pending
            .lock()
            .unwrap()
            .letters
            .insert(id.clone(), tx);
        let mut frame = json!({ "t": "letters", "id": id });
        if let Some(a) = after {
            frame["after"] = json!(a);
        }
        if !self.inner.send_frame(frame) {
            self.inner.pending.lock().unwrap().letters.remove(&id);
            return None;
        }
        let res = rx.recv_timeout(Duration::from_millis(COMMAND_MS)).ok().flatten();
        self.inner.pending.lock().unwrap().letters.remove(&id);
        res
    }

    pub fn tell_desk(&self, device: &str, items: &[Value]) -> bool {
        self.inner.tell_desk(device, items)
    }

    pub fn dispose(&self) {
        self.inner.disposed_flag.store(true, Ordering::SeqCst);
        // Synchronize with wait_retry so a waiter cannot miss disposed_flag before serial_lock is taken.
        {
            let _st = self.inner.state.lock().unwrap();
            self.inner.wake.notify_all();
        }
        // Whoever holds serial_lock may be waiting on a relay that says nothing: their wait ends now, not in ten seconds.
        self.inner.pending.lock().unwrap().fail_all();
        {
            let _guard = crate::invariants::gate(&self.inner.serial_lock);
            let mut st = self.inner.state.lock().unwrap();
            st.disposed = true;
            self.inner.wake.notify_all();
        }
        // A closing worker may be waiting for this same serial gate. The
        // disposed flag is already authoritative; don't join under it.
        self.inner.deny_and_join_connections();
        self.inner.stop_socket();
        let handles: Vec<_> = {
            let mut fl = self.inner.in_flight.lock().unwrap();
            std::mem::take(&mut *fl)
        };
        for h in handles {
            let _ = h.join();
        }
        let has_saved = self.inner.state.lock().unwrap().saved.is_some();
        if has_saved {
            let _ = self.inner.persist();
        }
    }
}

impl PhoneAnywhereInner {
    fn now(&self) -> i64 {
        self.options
            .now
            .as_ref()
            .map(|f| f())
            .unwrap_or_else(default_now)
    }

    fn refusal(&self) -> Option<String> {
        self.options.refusal.as_ref().and_then(|f| f())
    }

    fn next_cmd_id(&self) -> String {
        let n = self.cmd_seq.fetch_add(1, Ordering::Relaxed);
        format!("c{n}")
    }

    fn deny_and_join_connections(&self) {
        let connects = {
            let mut workers = self.connect_in_flight.lock().unwrap();
            self.accepting_connects.store(false, Ordering::SeqCst);
            std::mem::take(&mut *workers)
        };
        if let Some(mcp) = &self.options.mcp {
            mcp.deny_connections();
        }
        // Only Connect workers join while the socket is open so their denial can still reach the caller.
        for worker in connects {
            let _ = worker.join();
        }
    }

    fn spawn_tracked(self: &Arc<Self>, f: impl FnOnce(Arc<Self>) + Send + 'static) {
        let mut fl = self.in_flight.lock().unwrap();
        if self.disposed_flag.load(Ordering::SeqCst) { return; }
        let this = Arc::clone(self);
        let handle = std::thread::spawn(move || f(this));
        fl.retain(|h| !h.is_finished());
        fl.push(handle);
    }

    fn code_url(held: &Saved, secret: &str, desk: bool) -> String {
        if desk {
            format!("{}/#p={}.{}.{}.d", held.relay, held.room, held.public_key, secret)
        } else {
            format!("{}/#p={}.{}.{}", held.relay, held.room, held.public_key, secret)
        }
    }

    fn settings_from(&self, st: &InnerState) -> PhoneAnywhereSettings {
        let now = self.now();
        let open = st.saved.as_ref().and_then(|_| {
            st.pairing
                .as_ref()
                .filter(|p| !p.used && p.until > now)
        });
        let refusal = self.refusal();
        let closing = st.saved.as_ref().is_some_and(|s| s.closing);
        let note = if closing {
            Some("Turning off...".to_owned())
        } else {
            refusal.or_else(|| st.message.clone()).or_else(|| st.saved.as_ref()
                .filter(|held| !held.pending_removals.is_empty())
                .map(|_| "This phone has been removed here. Waiting for Locust’s relay to confirm.".to_owned()))
        };
        let enabled = st.saved.is_some() && !closing;
        let code = if enabled {
            open.zip(st.saved.as_ref()).map(|(p, held)| PairingCode {
                url: Self::code_url(held, &p.secret, p.desk),
                until: iso_ms(p.until),
                desk: p.desk,
            })
        } else {
            None
        };
        let devices = st
            .saved
            .as_ref()
            .map(|held| {
                held.devices
                    .iter()
                    .map(|d| PairedDeviceView {
                        id: d.id.clone(),
                        name: d.name.clone(),
                        added: iso_ms(d.added),
                        seen: d.seen.map(iso_ms),
                        online: st.online.contains(&d.id),
                        alerts: d.push.is_some(),
                        desk: if d.desk { Some(true) } else { None },
                        github: d.via.as_deref() == Some("github"),
                    })
                    .collect()
            })
            .unwrap_or_default();
        PhoneAnywhereSettings {
            enabled,
            connected: st.connected,
            code,
            devices,
            github_login: if enabled {
                st.saved
                    .as_ref()
                    .and_then(|s| s.github.as_ref().map(|(_, l)| l.clone()))
            } else {
                None
            },
            message: note,
            night_approvals: st.saved.as_ref().is_some_and(|s| s.night_approvals),
        }
    }

    fn settings_snapshot(&self) -> PhoneAnywhereSettings {
        let st = self.state.lock().unwrap();
        self.settings_from(&st)
    }

    fn tell(&self) {
        if self.disposed_flag.load(Ordering::SeqCst) {
            return;
        }
        if let Some(cb) = &self.options.changed {
            cb(self.settings_snapshot());
        }
    }

    fn persist(&self) -> Result<(), String> { self.persist_saved(false, None) }

    fn persist_saved(&self, durable: bool, completed: Option<&str>) -> Result<(), String> {
        let _w = crate::invariants::gate(&self.write_lock);
        let held = {
            let st = self.state.lock().unwrap();
            st.saved.clone()
        };
        let Some(mut held) = held else {
            return Ok(());
        };
        if let Some(id) = completed { held.pending_removals.retain(|pending| pending != id); }
        fs::create_dir_all(&self.options.directory).map_err(|e| e.to_string())?;
        let temp = self.file.with_extension("json.tmp");
        let _ = fs::remove_file(&temp);
        {
            let mut opts = fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            opts.open(&temp).map_err(|e| e.to_string())?;
        }
        if let Some(protect) = &self.options.protect_file {
            protect(&temp)?;
        }
        let body = serde_json::to_string(&held.to_json()).map_err(|e| e.to_string())?;
        fs::write(&temp, body).map_err(|e| e.to_string())?;
        if durable { fs::OpenOptions::new().write(true).open(&temp).and_then(|file| file.sync_all()).map_err(|e| e.to_string())?; }
        fs::rename(&temp, &self.file).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if durable { fs::File::open(&self.options.directory).and_then(|dir| dir.sync_all()).map_err(|e| e.to_string())?; }
        // Only now is another device grant allowed to see an empty removal list.
        // Do this under the write gate: a different persistence cannot reintroduce this mark.
        if let Some(id) = completed {
            if let Some(saved) = self.state.lock().unwrap().saved.as_mut() {
                saved.pending_removals.retain(|pending| pending != id);
            }
        }
        Ok(())
    }

    fn device_removal_pending(&self, id: &str) -> bool {
        self.state.lock().unwrap().saved.as_ref().is_some_and(|held|
            held.pending_removals.iter().any(|pending| pending == id))
    }

    // The caller holds device_changes (and, for a remove/reconnect, serial_lock).
    // The same idempotent relay removal is retried only while its exact durable mark is kept.
    fn retry_removals(&self, connection: Option<u64>) {
        const SAVE_FAILED: &str = "This phone is blocked for now, but its removal could not be saved. It may return if Locust closes.";
        let pending = {
            let st = self.state.lock().unwrap();
            let Some(held) = st.saved.as_ref().filter(|held| !held.closing && !st.disposed) else { return; };
            held.pending_removals.clone()
        };
        if pending.is_empty() { return; }
        if self.persist_saved(true, None).is_err() {
            self.state.lock().unwrap().message = Some(SAVE_FAILED.into());
            return;
        }
        for device in pending {
            if !matches!(self.answer_of_on(json!({"t":"remove", "device":device}), connection), CommandAnswer::Ok) { break; }
            if self.persist_saved(true, Some(&device)).is_err() {
                self.state.lock().unwrap().message = Some(SAVE_FAILED.into());
                return;
            }
        }
        let mut st = self.state.lock().unwrap();
        if st.message.as_deref() == Some(SAVE_FAILED) { st.message = None; }
    }

    fn send_frame(&self, frame: Value) -> bool {
        self.send_frame_on(frame, None)
    }

    fn send_frame_on(&self, frame: Value, connection: Option<u64>) -> bool {
        let sock = {
            let st = self.state.lock().unwrap();
            if !st.connected {
                return false;
            }
            st.socket.as_ref().filter(|(id, _)| connection.is_none_or(|expected| expected == *id))
                .map(|(_, s)| Arc::clone(s))
        };
        let Some(s) = sock else {
            return false;
        };
        s.send(frame.to_string()).is_ok()
    }

    fn answer_of(&self, frame: Value) -> CommandAnswer {
        self.answer_of_on(frame, None)
    }

    fn answer_of_on(&self, mut frame: Value, connection: Option<u64>) -> CommandAnswer {
        let id = self.next_cmd_id();
        frame["id"] = json!(id);
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending.lock().unwrap().commands.insert(id.clone(), tx);
        // Asked after it is listed: one listed too late for `dispose` to end sees the flag here.
        if self.disposed_flag.load(Ordering::SeqCst) || !self.send_frame_on(frame, connection) {
            self.pending.lock().unwrap().commands.remove(&id);
            return CommandAnswer::Failed;
        }
        let res = rx
            .recv_timeout(Duration::from_millis(COMMAND_MS))
            .unwrap_or(CommandAnswer::Failed);
        self.pending.lock().unwrap().commands.remove(&id);
        res
    }

    fn command(&self, frame: Value) -> bool {
        matches!(self.answer_of(frame), CommandAnswer::Ok)
    }

    fn open_code(&self) {
        let frame = {
            let st = self.state.lock().unwrap();
            let now = self.now();
            st.pairing
                .as_ref()
                .filter(|p| !p.used && p.until > now)
                .map(|p| json!({ "t": "pair-open", "hash": p.hash, "until": p.until }))
        };
        if let Some(f) = frame {
            self.send_frame(f);
        }
    }

    fn new_code_inner(&self, desk: bool) {
        let secret = random_text(16);
        let hash = sha256_b64url(&pairing_token(&secret));
        let until = self.now() + CODE_MS;
        {
            let mut st = self.state.lock().unwrap();
            st.pairing = Some(PairingState {
                secret,
                hash,
                until,
                used: false,
                desk,
            });
        }
        self.open_code();
    }

    fn stop_socket(&self) {
        let old = {
            let mut st = self.state.lock().unwrap();
            st.connected = false;
            st.online.clear();
            let old = st.socket.take().map(|(_, s)| s);
            self.wake.notify_all();
            old
        };
        self.pending.lock().unwrap().fail_all();
        if let Some(s) = old {
            s.close();
        }
    }

    /// Sleep until `delay` elapses, or return `false` immediately when disposed or `stop_now(&st)` becomes true.
    fn wait_retry(&self, delay: Duration, mut stop_now: impl FnMut(&InnerState) -> bool) -> bool {
        let deadline = std::time::Instant::now() + delay;
        let mut st = self.state.lock().unwrap();
        loop {
            #[cfg(test)]
            self.wait_wakes.fetch_add(1, Ordering::Relaxed);
            if self.disposed_flag.load(Ordering::SeqCst) || stop_now(&st) {
                return false;
            }
            let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) else {
                return true;
            };
            if left.is_zero() {
                return true;
            }
            st = self
                .wake
                .wait_timeout(st, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    fn reconnect_later(self: &Arc<Self>) {
        self.schedule_reconnect(false, false);
    }

    fn schedule_reconnect(self: &Arc<Self>, wake_only: bool, first_after_wake: bool) {
        struct RetryGuard {
            inner: Arc<PhoneAnywhereInner>,
            active: bool,
        }

        impl Drop for RetryGuard {
            fn drop(&mut self) {
                // Only clear when state is not poisoned; never blindly recover poisoned InnerState
                // or double-panic while unwinding.
                if self.active
                    && let Ok(mut st) = self.inner.state.lock()
                {
                    st.retry_scheduled = false;
                }
            }
        }

        let attempt = {
            let mut st = self.state.lock().unwrap();
            if st.disposed || st.saved.is_none() || st.refused_by_relay
                || (wake_only && st.saved.as_ref().is_some_and(|held| held.closing))
            {
                return;
            }
            if st.retry_scheduled {
                // An explicit removal can take over an already scheduled retry to reset its room.
                st.retry_wake_only &= wake_only;
                return;
            }
            st.attempt += 1;
            st.retry_scheduled = true;
            st.retry_wake_only = wake_only;
            st.attempt
        };
        let guard = RetryGuard {
            inner: Arc::clone(self),
            active: true,
        };
        let default_delay = (1_000u64 << attempt.saturating_sub(1).min(6)).min(60_000);
        let delay = self
            .options
            .retry_ms
            .as_ref()
            .map(|f| f(attempt))
            .unwrap_or(default_delay);
        let mut sleep = SleepCheck::start();
        self.spawn_tracked(move |this| {
            // Whole, not its flag alone: a closure takes only the fields it names, and the guard would end here.
            let mut guard = guard;
            let mut next = Instant::now() + if first_after_wake { PHONE_GRACE } else { Duration::from_millis(delay) };
            let mut woke = wake_only;
            loop {
                let wait = next.saturating_duration_since(Instant::now()).min(SAMPLE_EVERY);
                if !this.wait_retry(wait, |st| st.disposed || st.saved.is_none() || st.refused_by_relay) {
                    return;
                }
                let now = Instant::now();
                if sleep.slept().is_some() {
                    let closing = this.state.lock().unwrap().saved.as_ref().is_some_and(|held| held.closing);
                    if !closing {
                        next = now + PHONE_GRACE;
                        woke = true;
                    }
                }
                if now >= next { break; }
            }
            let wake_only = {
                let mut st = this.state.lock().unwrap();
                st.retry_scheduled = false;
                guard.active = false;
                if st.disposed || st.saved.is_none() || st.refused_by_relay {
                    return;
                }
                st.retry_wake_only || (woke && !st.saved.as_ref().is_some_and(|held| held.closing))
            };
            this.connect_for(wake_only);
        });
    }

    fn deliver_alert(&self, job:DeferredPhoneAlert, connection:u64)->usize {
        let urgency=match job.alert.kind {AlertKind::Approval|AlertKind::Question=>"high",_=>"normal"};
        let payload=json!({"title":job.alert.title,"body":job.alert.body,"tag":job.alert.tag}).to_string();
        let mut sent=0;
        for (device_id,push) in job.targets {
            if self.refusal().is_some(){break;}
            let current={
                let st=self.state.lock().unwrap();
                !st.disposed&&st.connected&&st.socket.as_ref().is_some_and(|(id,_)|*id==connection)
                    &&!st.online.contains(&device_id)
                    &&st.saved.as_ref().is_some_and(|held|!held.closing&&held.room==job.room
                        &&held.public_key==job.public_key&&held.devices.iter().any(|d|d.id==device_id&&d.push.as_ref()==Some(&push)))
            };
            if !current{continue;}
            let Ok(encrypted)=encrypt_push(&push.p256dh,&push.auth,&payload,None) else{continue;};
            let answer=self.answer_of_on(json!({"t":"push","endpoint":push.endpoint,"body":to_base64url(&encrypted),"urgency":urgency}),Some(connection));
            match answer {
                CommandAnswer::Ok=>sent+=1,
                CommandAnswer::Err(code) if code=="push-gone"=>{
                    let cleared={
                        let mut st=self.state.lock().unwrap();
                        if let Some(held)=st.saved.as_mut().filter(|h|h.room==job.room&&h.public_key==job.public_key)
                            && let Some(d)=held.devices.iter_mut().find(|d|d.id==device_id&&d.push.as_ref()==Some(&push)){
                            d.push=None;
                            true
                        }else{false}
                    };
                    if cleared{let _=self.persist();self.tell();}
                }
                // A failed or lost receipt may already have buzzed; consume it.
                _=>{}
            }
        }
        sent
    }

    fn flush_deferred_alerts(&self,connection:u64){
        loop {
            let job={
                let mut st=self.state.lock().unwrap();
                if st.disposed||!st.connected||!st.socket.as_ref().is_some_and(|(id,_)|*id==connection){return;}
                st.deferred_alerts.pop_front()
            };
            let Some(job)=job else{return;};
            self.deliver_alert(job,connection);
        }
    }

    fn forget_room(&self) {
        self.stop_socket();
        {
            let mut st = self.state.lock().unwrap();
            st.saved = None;
            st.deferred_alerts.clear();
            st.deferred_replies.clear();
            st.slept_connections.clear();
            st.keys.clear();
            st.pairing = None;
            st.message = None;
            st.refused_by_relay = false;
            st.mcp_room_occupied = false;
            self.wake.notify_all();
        }
        let _w = crate::invariants::gate(&self.write_lock);
        let _ = fs::remove_file(&self.file);
    }

    fn let_go(self: &Arc<Self>) {
        if self.disposed_flag.load(Ordering::SeqCst) { return; }
        let (is_closing, refused, connected) = {
            let st = self.state.lock().unwrap();
            (
                st.saved.as_ref().is_some_and(|s| s.closing),
                st.refused_by_relay,
                st.connected,
            )
        };
        if !is_closing {
            return;
        }
        if refused {
            self.forget_room();
            return;
        }
        if connected && self.command(json!({ "t": "reset" })) {
            self.forget_room();
            return;
        }
        if connected {
            self.stop_socket();
        }
        self.reconnect_later();
    }

    fn connect(self: &Arc<Self>) {
        self.connect_for(false);
    }

    fn connect_for(self: &Arc<Self>, wake_only: bool) {
        if self.refusal().is_some() {
            return;
        }
        let (url, token) = {
            let st = self.state.lock().unwrap();
            if st.disposed
                || st.saved.is_none()
                || st.socket.is_some()
                || st.refused_by_relay
            {
                return;
            }
            let held = st.saved.as_ref().unwrap();
            if wake_only && held.closing { return; }
            let ws_base = if let Some(rest) = held.relay.strip_prefix("https://") {
                format!("wss://{rest}")
            } else if let Some(rest) = held.relay.strip_prefix("http://") {
                format!("ws://{rest}")
            } else {
                held.relay.clone()
            };
            (format!("{ws_base}/v1/room/{}", held.room), held.token.clone())
        };
        let made = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            (self.options.connect)(&url)
        })) {
            Ok(Ok(s)) => s,
            Ok(Err(_)) | Err(_) => {
                self.schedule_reconnect(wake_only, false);
                return;
            }
        };
        let conn_id = self.conn_seq.fetch_add(1, Ordering::Relaxed);
        let heard_ms = self.now();
        {
            let mut st = self.state.lock().unwrap();
            if st.disposed || st.socket.is_some() || st.refused_by_relay
                || st.saved.as_ref().is_none_or(|held| held.token != token || (wake_only && held.closing))
            {
                drop(st);
                made.close();
                return;
            }
            st.heard_ms = heard_ms;
            st.socket = Some((conn_id, Arc::clone(&made)));
        }
        let bridge = Arc::new(SocketBridge {
            inner: Arc::clone(self),
            conn_id,
            token,
        });
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            made.set_callbacks(bridge);
        }))
        .is_err()
        {
            let cleared = {
                let mut st = self.state.lock().unwrap();
                if st.socket.as_ref().is_some_and(|(id, _)| *id == conn_id) {
                    st.socket = None;
                    st.connected = false;
                    st.online.clear();
                    self.wake.notify_all();
                    true
                } else {
                    false
                }
            };
            if cleared {
                made.close();
                self.schedule_reconnect(wake_only, false);
            }
            return;
        }
        self.start_heartbeat(conn_id);
    }

    fn start_heartbeat(self: &Arc<Self>, conn_id: u64) {
        if self.disposed_flag.load(Ordering::SeqCst) { return; }
        #[cfg(test)]
        {
            let register = self.heartbeat_register.lock().unwrap().take();
            if let Some(register) = register {
                let this = Arc::clone(self);
                register(Box::new(move || this.heartbeat_tick(conn_id)));
                return;
            }
        }
        let mut sleep = SleepCheck::start();
        self.spawn_tracked(move |this| {
            let mut next = Instant::now() + Duration::from_millis(PING_MS);
            loop {
                let delay = next.saturating_duration_since(Instant::now()).min(SAMPLE_EVERY);
                if !this.wait_retry(delay, |st| st.disposed || st.socket.as_ref().is_none_or(|(id, _)| *id != conn_id)) {
                    return;
                }
                if sleep.slept().is_some() && this.after_sleep(conn_id) {
                    return;
                }
                let now = Instant::now();
                if now >= next {
                    next = now + Duration::from_millis(PING_MS);
                    if !this.heartbeat_tick(conn_id) { return; }
                }
            }
        });
    }

    fn after_sleep(self: &Arc<Self>, conn_id: u64) -> bool {
        if self.refusal().is_some() {
            return false;
        }
        let socket = {
            let mut st = self.state.lock().unwrap();
            if st.disposed || self.disposed_flag.load(Ordering::SeqCst) || st.refused_by_relay
                || st.saved.as_ref().is_none_or(|held| held.closing)
                || st.socket.as_ref().is_none_or(|(id, _)| *id != conn_id)
            {
                return false;
            }
            st.slept_connections.insert(conn_id);
            st.connected = false;
            st.online.clear();
            self.pending.lock().unwrap().fail_all();
            self.wake.notify_all();
            st.socket.take().map(|(_, socket)| socket)
        };
        if let Some(socket) = socket {
            self.schedule_reconnect(true, true);
            socket.close();
            self.tell();
        }
        true
    }

    fn heartbeat_tick(self: &Arc<Self>, conn_id: u64) -> bool {
        let now = self.now();
        let (socket, stale) = {
            let mut st = self.state.lock().unwrap();
            if st.disposed || self.disposed_flag.load(Ordering::SeqCst) { return false; }
            let Some((id, socket)) = st.socket.as_ref() else { return false; };
            if *id != conn_id { return false; }
            let socket = Arc::clone(socket);
            let stale = now.saturating_sub(st.heard_ms) > STALE_MS;
            if stale {
                // Decide and retire the exact old line under one lock; a
                // pong or a replacement cannot race the stale comparison.
                st.socket = None;
                st.connected = false;
                st.online.clear();
                self.wake.notify_all();
                self.pending.lock().unwrap().fail_all();
            }
            (socket, stale)
        };
        if stale {
            socket.close();
            self.tell();
            self.reconnect_later();
            return false;
        }
        // A ping is raw WebSocket text, also while auth is on its way.
        // No state lock is held while the transport confirms the write.
        let _ = socket.send("ping".into());
        true
    }

    fn start(self: &Arc<Self>, held: Saved) {
        let mut keys = HashMap::new();
        if let Some(pk) = held.private_key {
            for d in &held.devices {
                if let Ok(lk) = link_keys(&pk, &d.key, &held.room, LinkSide::Pc) {
                    keys.insert(d.id.clone(), lk);
                }
            }
        }
        {
            let mut st = self.state.lock().unwrap();
            st.keys = keys;
            st.saved = Some(held);
            st.refused_by_relay = false;
        }
        self.connect();
    }

    fn heard_frame(self: &Arc<Self>, conn_id: u64, text: &str) {
        let now = self.now();
        {
            let mut st = self.state.lock().unwrap();
            if !st.socket.as_ref().is_some_and(|(id, _)| *id == conn_id) { return; }
            st.heard_ms = now;
        }
        if text == "pong" { return; }
        let Ok(frame) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let Some(t) = frame.get("t").and_then(Value::as_str) else {
            return;
        };
        match t {
            "ok" if frame.get("as").and_then(Value::as_str) == Some("pc") => {
                let closing = {
                    let mut st = self.state.lock().unwrap();
                    st.connected = true;
                    st.mcp_room_occupied = false;
                    st.attempt = 0;
                    st.message = None;
                    st.online.clear();
                    if st.saved.as_ref().is_some_and(|s| s.closing) {
                        true
                    } else {
                        if let Some(arr) = frame.get("devices").and_then(Value::as_array) {
                            for dev in arr {
                                if let Some(s) = dev.as_str() {
                                    st.online.insert(s.to_owned());
                                }
                            }
                        }
                        false
                    }
                };
                if closing {
                    self.spawn_tracked(|this| {
                        let _g = crate::invariants::gate(&this.serial_lock);
                        this.let_go();
                        this.tell();
                    });
                    return;
                }
                // A relay that offers GitHub says which account the room is tied to, so a sign-in finished while this line
                // was down is known now; one that does not says nothing (phone-anywhere.ts:683).
                if let Some(account) = frame.get("github") {
                    self.sync_github(account);
                }
                self.open_code();
                self.tell();
                let removals_waiting = self.state.lock().unwrap().saved.as_ref()
                    .is_some_and(|held| !held.pending_removals.is_empty());
                if removals_waiting {
                    self.spawn_tracked(move |this| {
                        let _serial = crate::invariants::gate(&this.serial_lock);
                        let _devices = crate::invariants::gate(&this.device_changes);
                        this.retry_removals(Some(conn_id));
                        drop(_devices);
                        drop(_serial);
                        this.tell();
                        let ready = {
                            let st = this.state.lock().unwrap();
                            st.connected && st.socket.as_ref().is_some_and(|(id,_)| *id == conn_id)
                                && st.saved.as_ref().is_some_and(|held| !held.closing && held.pending_removals.is_empty())
                        };
                        if ready && let Some(away) = &this.options.away { away.refresh(); }
                    });
                } else if let Some(away) = &self.options.away {
                    away.refresh();
                }
                if let Some(hooks) = &self.options.hooks {
                    hooks.refresh();
                }
                if let Some(mcp) = self.options.mcp.clone() {
                    // Never on the line's own thread: the relay's answer comes back on it.
                    self.spawn_tracked(move |_| mcp.sync());
                }
                self.trigger_collect_notes();
                if !self.state.lock().unwrap().deferred_replies.is_empty() {
                    self.spawn_tracked(move |this| this.flush_device_replies(conn_id));
                }
                if !self.state.lock().unwrap().deferred_alerts.is_empty() {
                    self.spawn_tracked(move |this|this.flush_deferred_alerts(conn_id));
                }
            }
            "mcp-ask" => {
                // An app's request (0.841): answered, however long the person takes over a card; the relay holds the rest.
                let Some(mcp) = self.options.mcp.clone() else { return };
                let ask = frame.get("ask").and_then(Value::as_str).filter(|ask| mcp_ask_re().is_match(ask));
                let kind = match frame.get("kind").and_then(Value::as_str) {
                    Some("connect") => Some(AskKind::Connect),
                    Some("token") => Some(AskKind::Token),
                    Some("call") => Some(AskKind::Call),
                    _ => None,
                };
                let body = frame.get("body").and_then(Value::as_str);
                let auth = frame.get("auth");
                let (Some(ask), Some(kind), Some(body)) = (ask, kind, body) else { return };
                if auth.is_some_and(|auth| !auth.is_string()) {
                    return;
                }
                let asked = RemoteMcpAsk {
                    ask: ask.to_owned(),
                    kind,
                    body: body.to_owned(),
                    auth: auth.and_then(Value::as_str).map(str::to_owned),
                };
                let connects = asked.kind == AskKind::Connect;
                let answer = move |this: Arc<Self>| {
                    let ask = asked.ask.clone();
                    let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        // The same caller lifetime is used for a waiting
                        // read, not only for a connect card. Never hold the
                        // state mutex across the remote call.
                        let accepting = || {
                            !this.disposed_flag.load(Ordering::SeqCst)
                                && (!connects || this.accepting_connects.load(Ordering::SeqCst))
                                && this.state.lock().unwrap().socket.as_ref().is_some_and(|(id, _)| *id == conn_id)
                        };
                        if connects {
                            mcp.answer_connection(asked, &accepting)
                        } else {
                            mcp.answer_request(asked, &accepting)
                        }
                    })).unwrap_or_else(|_| RemoteMcpReply { status: 500, body: json!({ "error": "locust-failed" }).to_string() });
                    this.send_frame_on(json!({ "t": "mcp-answer", "ask": ask, "status": answer.status, "body": answer.body }), Some(conn_id));
                };
                if connects {
                    let mut workers = self.connect_in_flight.lock().unwrap();
                    if self.accepting_connects.load(Ordering::SeqCst) {
                        let this = self.clone();
                        workers.retain(|worker| !worker.is_finished());
                        workers.push(std::thread::spawn(move || answer(this)));
                    }
                } else {
                    self.spawn_tracked(answer);
                }
            }
            "notes-changed" => {
                self.trigger_collect_notes();
            }
            "github" => {
                if let Some(account) = frame.get("account") {
                    self.sync_github(account);
                }
            }
            "notes" => {
                if let (Some(id), Some(items)) = (
                    frame.get("id").and_then(Value::as_str),
                    frame.get("items").and_then(Value::as_array),
                ) {
                    let parsed: Vec<NoteBox> = items.iter().filter_map(parse_note_box).collect();
                    if let Some(tx) = self.pending.lock().unwrap().notes.remove(id) {
                        let _ = tx.send(Some(parsed));
                    }
                }
            }
            "done" => {
                if let Some(id) = frame.get("id").and_then(Value::as_str)
                    && let Some(tx) = self.pending.lock().unwrap().commands.remove(id)
                {
                    let _ = tx.send(CommandAnswer::Ok);
                }
            }
            "hook-letter" => {
                if let Some(hooks) = &self.options.hooks {
                    hooks.refresh();
                }
            }
            "hook-letters" => {
                if let (Some(id), Some(items), Some(lost)) = (
                    frame.get("id").and_then(Value::as_str),
                    frame.get("items").and_then(Value::as_array),
                    frame.get("lost").and_then(Value::as_u64),
                ) {
                    let parsed: Vec<HookLetter> =
                        items.iter().filter_map(parse_hook_letter).collect();
                    if let Some(tx) = self.pending.lock().unwrap().hook_letters.remove(id) {
                        let _ = tx.send(Some(HookLettersPage {
                            items: parsed,
                            lost,
                        }));
                    }
                }
            }
            "letters" => {
                if let (Some(id), Some(items)) = (
                    frame.get("id").and_then(Value::as_str),
                    frame.get("items").and_then(Value::as_array),
                ) {
                    let parsed: Vec<RelayLetter> = items.iter().filter_map(parse_letter).collect();
                    let more = frame.get("more").and_then(Value::as_bool) == Some(true);
                    if let Some(tx) = self.pending.lock().unwrap().letters.remove(id) {
                        let _ = tx.send(Some(LettersPage {
                            items: parsed,
                            more,
                        }));
                    }
                }
            }
            "letter" => {
                if let Some(item) = frame.get("item").and_then(parse_letter)
                    && let Some(away) = &self.options.away
                {
                    away.letter(item);
                }
            }
            "err" => {
                if let Some(id) = frame.get("id").and_then(Value::as_str)
                    && let Some(tx) = self.pending.lock().unwrap().commands.remove(id)
                {
                    let ans = match frame.get("code").and_then(Value::as_str) {
                        Some(c) => CommandAnswer::Err(c.to_owned()),
                        None => CommandAnswer::Failed,
                    };
                    let _ = tx.send(ans);
                    return;
                }
                let code = frame.get("code").and_then(Value::as_str);
                if code == Some("mcp-already-open") && frame.get("id").is_none() {
                    let refused = {
                        let mut st = self.state.lock().unwrap();
                        if !st.connected && st.socket.as_ref().is_some_and(|(id, _)| *id == conn_id) {
                            // The room closes this denied connection. Keep the pairing; the
                            // existing reconnect path can return once its incumbent is gone.
                            st.mcp_room_occupied = true;
                            true
                        } else {
                            false
                        }
                    };
                    if refused && let Some(mcp) = self.options.mcp.clone() {
                        self.spawn_tracked(move |_| mcp.sync());
                    }
                    return;
                }
                let (was_connected, closing) = {
                    let mut st = self.state.lock().unwrap();
                    let wc = st.connected;
                    if !wc && code == Some("auth") {
                        st.refused_by_relay = true;
                        st.message = Some("Locust’s relay no longer knows this computer. Turn this off and on again, then scan the new code.".into());
                    }
                    (wc, st.saved.as_ref().is_some_and(|s| s.closing))
                };
                if !was_connected && code == Some("auth") {
                    self.stop_socket();
                    if closing {
                        self.spawn_tracked(|this| {
                            let _g = crate::invariants::gate(&this.serial_lock);
                            this.let_go();
                            this.tell();
                        });
                    }
                    self.tell();
                }
            }
            "presence" => {
                if let (Some(device), Some(on)) = (
                    frame.get("device").and_then(Value::as_str),
                    frame.get("on").and_then(Value::as_bool),
                ) {
                    let now = self.now();
                    {
                        let mut st = self.state.lock().unwrap();
                        if on {
                            st.online.insert(device.to_owned());
                        } else {
                            st.online.remove(device);
                        }
                        if let Some(held) = st.saved.as_mut()
                            && let Some(d) = held.devices.iter_mut().find(|d| d.id == device)
                        {
                            d.seen = Some(now);
                        }
                    }
                    self.tell();
                }
            }
            "msg" => {
                let (Some(from), Some(n), Some(c)) = (
                    frame.get("from").and_then(Value::as_str),
                    frame.get("n").and_then(Value::as_str),
                    frame.get("c").and_then(Value::as_str),
                ) else {
                    return;
                };
                if from.starts_with("pairing:") {
                    if let Some(k) = frame.get("k").and_then(Value::as_str) {
                        let from = from.to_owned();
                        let k = k.to_owned();
                        let n = n.to_owned();
                        let c = c.to_owned();
                        self.spawn_tracked(move |this| {
                            this.pairing_hello(conn_id, &from, &k, &n, &c);
                        });
                    }
                    return;
                }
                self.queue_device_message(conn_id, from, n, c);
            }
            _ => {}
        }
    }

    fn pairing_hello(self:&Arc<Self>, connection:u64, from: &str, key: &str, n: &str, c: &str) {
        let (room, pk) = {
            let st = self.state.lock().unwrap();
            if !st.socket.as_ref().is_some_and(|(id,_)|*id==connection){return;}
            let Some(held) = st.saved.as_ref() else {
                return;
            };
            let Some(pk) = held.private_key else {
                return;
            };
            (held.room.clone(), pk)
        };
        let device = device_id_of(key);
        let Ok(link) = link_keys(&pk, key, &room, LinkSide::Pc) else {
            return;
        };
        let Ok(said) = open_json(&link.open, n, c, &aad_of(&room, &device, Direction::DeviceToPc))
        else {
            return;
        };
        let Some(hello) = said.as_object() else {
            return;
        };
        if hello.get("v").and_then(Value::as_u64) != Some(1) {
            return;
        }
        let kind = hello.get("kind").and_then(Value::as_str);
        if kind == Some("signin") {
            self.signed_in(connection,room,from, &device, key, link, hello);
            return;
        }
        if kind != Some("pair") {
            return;
        }
        let Some(proof) = hello.get("proof").and_then(Value::as_str) else {
            return;
        };
        if self.device_removal_pending(&device) { return; }
        let _devices = crate::invariants::gate(&self.device_changes);
        if self.device_removal_pending(&device) { return; }
        let now = self.now();
        let desk_flag = {
            let mut st = self.state.lock().unwrap();
            let Some(code) = st.pairing.as_mut() else {
                return;
            };
            if code.used || code.until <= now {
                return;
            }
            if !same_text(proof, &pairing_proof(&code.secret)) {
                return;
            }
            code.used = true;
            code.desk
        };
        let name = clean_name(hello.get("name"));
        let token = random_text(32);
        let allowed = self.command(json!({
            "t": "allow",
            "device": device,
            "hash": sha256_b64url(&token),
        }));
        if !allowed {
            let mut st = self.state.lock().unwrap();
            if let Some(code) = st.pairing.as_mut() {
                code.used = false;
            }
            st.message = Some("Locust’s relay did not take the new phone. Make a new code and scan it again.".into());
            drop(st);
            self.tell();
            return;
        }
        let Ok(reply) = seal_json(
            &link.seal,
            &json!({ "v": 1, "kind": "paired", "device": device, "token": token }),
            &aad_of(&room, &device, Direction::PcToDevice),
        ) else {
            return;
        };
        {
            let mut st = self.state.lock().unwrap();
            st.pairing = None;
            let Some(held) = st.saved.as_mut() else {
                return;
            };
            held.devices.retain(|d| d.id != device);
            let now = self.now();
            held.devices.push(SavedDevice {
                id: device.clone(),
                name,
                key: key.to_owned(),
                added: now,
                seen: Some(now),
                seq: 0,
                push: None,
                desk: desk_flag,
                desk_seen: HashMap::new(),
                via: None,
            });
            st.keys.insert(device, link);
            st.message = None;
        }
        if self.persist().is_err() {
            self.state.lock().unwrap().message =
                Some("The new phone could not be saved. It works until Locust closes.".into());
        }
        // Once the phone gets its token it can send right away. Its local key must
        // already be installed; closing the pairing offer can wait for its own ack.
        self.send_frame(json!({ "t": "send", "to": from, "n": reply.n, "c": reply.c }));
        let _ = self.command(json!({ "t": "pair-close" }));
        self.tell();
    }

    fn signed_in(self:&Arc<Self>, connection:u64, room:String,
        from:&str, device:&str, key:&str, link:LinkKeys, hello:&Map<String,Value>) {
        let attempt=GithubArrival{connection,room,from:from.into(),device:device.into(),key:key.into(),
            link,name:clean_name(hello.get("name"))};
        if self.device_removal_pending(&attempt.device) { attempt.refuse(self,"This phone is being removed."); return; }
        let account={
            let st=self.state.lock().unwrap();
            if !attempt.same_line(&st){return;}
            st.saved.as_ref().filter(|s|!s.closing&&!st.disposed&&!st.github_closing).and_then(|s|s.github.clone()).map(|a|(a,st.github_epoch))
        };
        let Some((account,epoch))=account else{attempt.refuse(self,GITHUB_SIGNED_OUT);return;};
        let Some(token)=hello.get("github").and_then(Value::as_str).filter(|t|is_github_token(t)) else{return;};
        let Some(check)=self.options.github_user.clone() else{attempt.refuse(self,GITHUB_NOT_CHECKED);return;};
        // A slow HTTPS question never holds the phone's state, serial gate
        // or tracked relay workers that dispose() joins. Limit outstanding
        // questions per link and keep no owning link reference across HTTP.
        let permit={
            let mut active=self.github_checks.lock().unwrap();
            if active.len()>=4||!active.insert(device.to_owned()){None}
            else{Some(GithubCheck{active:self.github_checks.clone(),device:device.into()})}
        };
        let Some(permit)=permit else{attempt.refuse(self,GITHUB_NOT_CHECKED);return;};
        let weak=Arc::downgrade(self);
        let token=token.to_owned();
        // The sealed hello is not a persisted request. The sole token copy
        // here is consumed by the one question and dropped before admission.
        let fallback=attempt.clone();
        let run=move||{
            let _permit=permit;
            let user=check(&token);drop(token);
            if let Some(this)=weak.upgrade(){this.finish_github_signin(attempt,account,epoch,user);}
        };
        if std::thread::Builder::new().name("locust-github-user".into()).spawn(run).is_err(){fallback.refuse(self,GITHUB_NOT_CHECKED);}
    }

    fn finish_github_signin(&self,attempt:GithubArrival,account:(u64,String),epoch:u64,user:Option<u64>){
        if self.device_removal_pending(&attempt.device) { attempt.refuse(self,"This phone is being removed."); return; }
        let _devices = crate::invariants::gate(&self.device_changes);
        if self.device_removal_pending(&attempt.device) { attempt.refuse(self,"This phone is being removed."); return; }
        // The saved identity may have changed (even out and back to the same
        // account) while the question waited. Never carry that old proof.
        if !attempt.current(self,&account,epoch){attempt.refuse(self,GITHUB_SIGNED_OUT);return;}
        let Some(user)=user else{attempt.refuse(self,GITHUB_NOT_CHECKED);return;};
        if user!=account.0{
            attempt.refuse(self,&format!("Locust on your computer is signed in with a different GitHub account ({}). Sign in as that account.",account.1));
            return;
        }
        let token=random_text(32);
        if !matches!(self.answer_of_on(json!({"t":"allow","device":attempt.device,"hash":sha256_b64url(&token)}),Some(attempt.connection)),CommandAnswer::Ok){
            attempt.refuse(self,"Locust’s relay did not take this browser. Sign in with GitHub again.");
            return;
        }
        let Ok(reply)=seal_json(&attempt.link.seal,&json!({"v":1,"kind":"paired","device":attempt.device,"token":token}),
            &aad_of(&attempt.room,&attempt.device,Direction::PcToDevice))else{return;};
        let admitted={
            let mut st=self.state.lock().unwrap();
            if !attempt.current_state(&st,&account,epoch)||self.disposed_flag.load(Ordering::SeqCst){false}
            else{
                let now=self.now();
                let held=st.saved.as_mut().expect("current room");
                held.devices.retain(|d|d.id!=attempt.device);
                held.devices.push(SavedDevice{id:attempt.device.clone(),name:attempt.name.clone(),key:attempt.key.clone(),
                    added:now,seen:Some(now),seq:0,push:None,desk:true,desk_seen:HashMap::new(),via:Some("github".into())});
                st.keys.insert(attempt.device.clone(),attempt.link.clone());
                st.message=None;
                true
            }
        };
        if !admitted{
            // The relay may have accepted a hash, but no browser ever gets
            // its token or a key in this room. Do not delete a potentially
            // newer pairing for the same device on ambiguous acknowledgement.
            attempt.refuse(self,GITHUB_SIGNED_OUT);return;
        }
        // Install the key before replying: a browser can use it immediately.
        if self.persist().is_err(){
            self.state.lock().unwrap().message=Some("The new phone could not be saved. It works until Locust closes.".into());
        }
        self.send_frame_on(json!({"t":"send","to":attempt.from,"n":reply.n,"c":reply.c}),Some(attempt.connection));
        self.tell();
    }

    fn sync_github(&self, value: &Value) {
        let next = if value.as_bool() == Some(false) {
            None
        } else {
            let Some(parsed) = parse_github_account(value) else {
                return;
            };
            Some(parsed)
        };
        let changed = {
            let mut st = self.state.lock().unwrap();
            let Some(held) = st.saved.as_mut() else {
                return;
            };
            if held.closing || held.github == next {
                false
            } else {
                held.github = next;
                st.github_epoch=st.github_epoch.wrapping_add(1);
                true
            }
        };
        if changed {
            let _ = self.persist();
            self.tell();
        }
    }

    /// The socket reader appends before starting a worker, so arrival order
    /// cannot be overtaken by the scheduler's mutex acquisition order.
    /// Different devices still have independent lines.
    fn queue_device_message(self: &Arc<Self>, connection: u64, device: &str, n: &str, c: &str) {
        // Register a new line worker before dispose can drain tracked
        // workers. Never start one after disposal was announced.
        let mut flights = self.in_flight.lock().unwrap();
        if self.disposed_flag.load(Ordering::SeqCst) { return; }
        let first = {
            let mut st = self.state.lock().unwrap();
            let Some(held) = st.saved.as_ref() else { return; };
            let Some(&link) = st.keys.get(device) else { return; };
            let message = DeviceMessage { connection, room: held.room.clone(), link, n: n.to_owned(), c: c.to_owned() };
            if !message.current(&st, device) { return; }
            use std::collections::hash_map::Entry;
            match st.device_lines.entry(device.to_owned()) {
                Entry::Occupied(mut line) => { line.get_mut().push_back(message); false }
                Entry::Vacant(line) => { line.insert(VecDeque::from([message])); true }
            }
        };
        if first {
            let lane = device.to_owned();
            let this = Arc::clone(self);
            match std::thread::Builder::new().name("locust-device-line".into()).spawn(move || this.drain_device_line(&lane)) {
                Ok(worker) => {
                    flights.retain(|h| !h.is_finished());
                    flights.push(worker);
                }
                Err(_) => {
                    // No worker started, and the flights lock still excludes
                    // another enqueue. Leave no permanently owned empty line.
                    self.state.lock().unwrap().device_lines.remove(device);
                }
            }
        }
    }

    fn drain_device_line(&self, device: &str) {
        loop {
            let message = {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                let Some(line) = st.device_lines.get_mut(device) else { return; };
                match line.pop_front() {
                    Some(message) => message,
                    None => {
                        // Removal and enqueue are ordered by this same lock.
                        st.device_lines.remove(device);
                        return;
                    }
                }
            };
            // A failing call may already have acted. It is never requeued;
            // a panic in one call must not strand the next queued request.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.handle_device_message(device, &message);
            }));
        }
    }

    fn handle_device_message(&self, device: &str, message: &DeviceMessage) {
        #[cfg(test)]
        {
            let before = self.before_device_message.lock().unwrap().take();
            if let Some(before) = before { before(); }
        }
        if self.disposed_flag.load(Ordering::SeqCst) || !message.can_finish(&self.state.lock().unwrap(), device) { return; }
        let (room, link, n, c) = (&message.room, message.link, &message.n, &message.c);
        let Ok(mut said) = open_json(&link.open, n, c, &aad_of(room, device, Direction::DeviceToPc))
        else {
            return;
        };
        if let Some(part) = parse_desk_part(&said) {
            let whole = {
                let mut st = self.state.lock().unwrap();
                if !message.current(&st, device) { return; }
                let joiner = st
                    .desk_joins
                    .entry(device.to_owned())
                    .or_default();
                joiner.push(&part)
            };
            let Some(text) = whole else {
                return;
            };
            let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
                return;
            };
            said = parsed;
        }
        if said.get("v").and_then(Value::as_u64) == Some(1)
            && said.get("kind").and_then(Value::as_str) == Some("desk")
        {
            self.handle_desk_frame(device, message, &said);
            return;
        }
        // Parse phone request
        let Some(obj) = said.as_object() else {
            return;
        };
        if obj.get("v").and_then(Value::as_u64) != Some(1)
            || obj.get("kind").and_then(Value::as_str) != Some("req")
        {
            return;
        }
        let Some(req_id) = obj.get("id").and_then(Value::as_str) else {
            return;
        };
        if req_id.is_empty() || req_id.len() > 64 {
            return;
        }
        let Some(seq) = obj.get("seq").and_then(Value::as_u64) else {
            return;
        };
        if seq == 0 {
            return;
        }
        let Some(t) = obj.get("t").and_then(Value::as_i64) else {
            return;
        };
        let Some(path) = obj.get("path").and_then(Value::as_str) else {
            return;
        };
        if !path.starts_with("/api/") || path.len() > 300 {
            return;
        }
        let body = obj.get("body");
        if let Some(b) = body
            && !b.is_object()
        {
            return;
        }

        // Check and advance seq atomically
        let now = self.now();
        {
            let mut st = self.state.lock().unwrap();
            if !message.can_finish(&st, device) { return; }
            let Some(held) = st.saved.as_mut() else {
                return;
            };
            let Some(entry) = held.devices.iter_mut().find(|d| d.id == device) else {
                return;
            };
            if seq <= entry.seq {
                return;
            }
            entry.seq = seq;
            entry.seen = Some(now);
        }
        let _ = self.persist();

        let (status, data) = if let Some(refused) = self.refusal() {
            (403u16, json!({ "message": refused }))
        } else if (t - now).abs() > MAX_SKEW_MS {
            (
                400u16,
                json!({ "message": "This phone’s clock is too far from this computer’s. Check the time on both." }),
            )
        } else if body.is_some_and(|b| b.to_string().len() > MAX_BODY) {
            (400u16, json!({ "message": "That message could not be read." }))
        } else if path == "/api/alerts"
            && let Some(b) = body
        {
            let off = b.get("off").and_then(Value::as_bool) == Some(true);
            let push = if off { None } else { push_of(b) };
            if !off && push.is_none() {
                (400u16, json!({ "message": "That alert sign-up could not be read." }))
            } else {
                {
                    let mut st = self.state.lock().unwrap();
                    if let Some(held) = st.saved.as_mut()
                        && let Some(d) = held.devices.iter_mut().find(|d| d.id == device)
                    {
                        d.push = push;
                    }
                }
                let _ = self.persist();
                self.tell();
                if let Some(away) = &self.options.away {
                    away.refresh();
                }
                (200u16, json!({ "ok": true }))
            }
        } else if path == "/api/away" {
            let pending = self.state.lock().unwrap().saved.as_ref()
                .is_some_and(|held| !held.pending_removals.is_empty());
            if pending {
                (503u16, json!({"message":"Waiting for Locust’s relay to confirm a phone’s removal."}))
            } else {
                let away = self.options.away.as_ref().and_then(|a| a.for_phone());
                match away {
                    None => (200u16, json!({ "off": true })),
                    Some(info) => (200u16, json!({ "key": info.key, "repo": info.repo })),
                }
            }
        } else {
            let method = if body.is_none() { "GET" } else { "POST" };
            match answer_phone(&*self.options.calls, method, path, body) {
                Some(ans) => (ans.status, ans.data),
                None => (404u16, json!({ "message": "Locust does not know that request." })),
            }
        };

        if let Ok(boxed) = seal_json(
            &link.seal,
            &json!({ "v": 1, "kind": "res", "id": req_id, "status": status, "data": data }),
            &aad_of(room, device, Direction::PcToDevice),
        ) {
            self.send_device_reply(device, message, json!({ "t": "send", "to": device, "n": boxed.n, "c": boxed.c }));
        }
    }

    fn send_device_reply(&self, device: &str, message: &DeviceMessage, frame: Value) {
        let (socket, taken) = {
            let st = self.state.lock().unwrap();
            if !message.can_finish(&st, device) {
                return;
            }
            (if st.connected { st.socket.clone() } else { None }, st.replies_taken)
        };
        let tried = socket.as_ref().map(|(id, _)| *id);
        // A reply the line did not take waits for the next line. The phone asked by number, so one that did arrive after
        // all is only answered twice.
        if socket.is_some_and(|(_, socket)| socket.send(frame.to_string()).is_ok()) {
            // This line takes replies again: what an earlier refusal left behind goes too.
            let waiting = {
                let mut st = self.state.lock().unwrap();
                st.reply_taken(tried);
                !st.deferred_replies.is_empty()
            };
            if let Some(line) = tried.filter(|_| waiting) {
                self.flush_device_replies(line);
            }
            return;
        }
        let mut st = self.state.lock().unwrap();
        if device_still_linked(&st, device, &message.room, &message.link) {
            st.deferred_replies.push_back(DeferredPhoneReply {
                device: device.to_owned(),
                room: message.room.clone(),
                link: message.link,
                frame,
                refused: u8::from(tried.is_some()),
            });
        }
        // The next line can be up already, its own look at the waiting replies behind it. So can this one again: a reply
        // it took meanwhile found nothing waiting.
        let line = st.socket.as_ref().filter(|_| st.connected).map(|(id, _)| *id);
        let again = st.replies_taken != taken;
        drop(st);
        if let Some(line) = line.filter(|line| again || Some(*line) != tried) {
            self.flush_device_replies(line);
        }
    }

    fn flush_device_replies(&self, mut connection: u64) {
        loop {
            let (socket, mut reply, taken) = {
                let mut st = self.state.lock().unwrap();
                if !st.connected || st.disposed { return; }
                let Some((id, socket)) = &st.socket else { return };
                if *id != connection { return; }
                let socket = socket.clone();
                let Some(reply) = st.deferred_replies.pop_front() else { return };
                if !device_still_linked(&st, &reply.device, &reply.room, &reply.link) {
                    continue;
                }
                (socket, reply, st.replies_taken)
            };
            if socket.send(reply.frame.to_string()).is_ok() {
                self.state.lock().unwrap().reply_taken(Some(connection));
            } else {
                reply.refused += 1;
                let mut st = self.state.lock().unwrap();
                if reply.refused < REPLY_LINES && device_still_linked(&st, &reply.device, &reply.room, &reply.link) {
                    st.deferred_replies.push_front(reply);
                    // A line that came while this one was failing found nothing waiting: it is this worker's to use.
                    // So it is when this same line took another reply meanwhile, which found nothing waiting either.
                    let again = st.replies_taken != taken;
                    match st.socket.as_ref().filter(|(id, _)| st.connected && (again || *id != connection)) {
                        Some((id, _)) => connection = *id,
                        None => return,
                    }
                }
                // One that was given up lets the next have its turn.
            }
        }
    }

    fn handle_desk_frame(&self, device: &str, message: &DeviceMessage, frame: &Value) {
        let Some(desk) = &self.options.desk else {
            return;
        };
        let Some(obj) = frame.as_object() else {
            return;
        };
        let Some(s) = obj.get("s").and_then(Value::as_str) else {
            return;
        };
        if !is_b64url_len(s, 8, 32) {
            return;
        }
        let Some(q) = obj.get("q").and_then(Value::as_u64) else {
            return;
        };
        if q == 0 {
            return;
        }
        let Some(t) = obj.get("t").and_then(Value::as_i64) else {
            return;
        };
        let Some(items) = obj.get("items").and_then(Value::as_array) else {
            return;
        };
        if items.len() > 200 {
            return;
        }

        let now = self.now();
        let refusal = self.refusal();
        let allowed_desk = {
            let st = self.state.lock().unwrap();
            if !message.current(&st, device) { return; }
            let Some(held) = st.saved.as_ref() else {
                return;
            };
            let Some(entry) = held.devices.iter().find(|d| d.id == device) else {
                return;
            };
            entry.desk && refusal.is_none()
        };
        if !allowed_desk {
            let msg = refusal.unwrap_or_else(|| {
                "This browser may not open Locust’s window. On your computer, turn on Full window for it in Settings › General › Your phone.".to_owned()
            });
            let replies: Vec<Value> = items
                .iter()
                .filter_map(is_desk_ask)
                .map(|id| json!({ "kind": "res", "id": id, "ok": false, "refused": true, "message": msg }))
                .collect();
            self.tell_desk(device, &replies);
            return;
        }
        if (t - now).abs() > MAX_SKEW_MS {
            return;
        }
        {
            let mut st = self.state.lock().unwrap();
            if !message.current(&st, device) { return; }
            let Some(held) = st.saved.as_mut() else {
                return;
            };
            let Some(entry) = held.devices.iter_mut().find(|d| d.id == device) else {
                return;
            };
            if let Some(&last) = entry.desk_seen.get(s)
                && q <= last
            {
                return;
            }
            entry.desk_seen.insert(s.to_owned(), q);
            if entry.desk_seen.len() > 16 {
                // Never the session speaking now: a page just opened has the lowest number of all.
                let mut pairs: Vec<(String, u64)> = entry.desk_seen.drain().filter(|(known, _)| known != s).collect();
                pairs.sort_by(|a, b| b.1.cmp(&a.1));
                pairs.truncate(15);
                pairs.push((s.to_owned(), q));
                entry.desk_seen = pairs.into_iter().collect();
            }
            entry.seen = Some(now);
        }
        let asks: Vec<Value> = items
            .iter()
            .filter(|v| is_desk_ask(v).is_some())
            .cloned()
            .collect();
        // On disk before anything is done, as a phone's request is: the same frame sent again after a crash is a copy.
        // Taking the window and reading change nothing that a second time would do twice.
        if asks.iter().any(desk_ask_acts) {
            let _ = self.persist();
        }
        desk.frame(device, asks);
    }

    fn tell_desk(&self, device: &str, items: &[Value]) -> bool {
        if items.is_empty() {
            return false;
        }
        let (room, link, session, q) = {
            let mut st = self.state.lock().unwrap();
            if !st.connected {
                return false;
            }
            let Some(room) = st.saved.as_ref().map(|s| s.room.clone()) else {
                return false;
            };
            let Some(&lk) = st.keys.get(device) else {
                return false;
            };
            st.desk_sent += 1;
            (room, lk, st.desk_session.clone(), st.desk_sent)
        };
        let frame_val = json!({
            "v": 1,
            "kind": "desk",
            "s": session,
            "q": q,
            "t": self.now(),
            "items": items,
        });
        let text = frame_val.to_string();
        let boxes: Vec<Value> = if desk_fits(&text) {
            vec![frame_val]
        } else {
            desk_parts(&format!("{session}-{q}"), &text)
                .into_iter()
                .map(|p| {
                    json!({
                        "v": p.v,
                        "kind": p.kind,
                        "id": p.id,
                        "n": p.n,
                        "of": p.of,
                        "text": p.text,
                    })
                })
                .collect()
        };
        let aad = aad_of(&room, device, Direction::PcToDevice);
        for b in boxes {
            let Ok(sealed) = seal_json(&link.seal, &b, &aad) else {
                return false;
            };
            if !self.send_frame(json!({ "t": "send", "to": device, "n": sealed.n, "c": sealed.c }))
            {
                return false;
            }
        }
        true
    }

    fn waiting_notes(&self) -> Option<Vec<NoteBox>> {
        let id = self.next_cmd_id();
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending.lock().unwrap().notes.insert(id.clone(), tx);
        if !self.send_frame(json!({ "t": "notes", "id": id })) {
            self.pending.lock().unwrap().notes.remove(&id);
            return None;
        }
        let res = rx.recv_timeout(Duration::from_millis(COMMAND_MS)).ok().flatten();
        self.pending.lock().unwrap().notes.remove(&id);
        res
    }

    fn trigger_collect_notes(self: &Arc<Self>) {
        if self.options.notes.is_none() {
            return;
        }
        struct CollectGuard {
            inner: Arc<PhoneAnywhereInner>,
            active: bool,
        }
        impl Drop for CollectGuard {
            fn drop(&mut self) {
                // Only clear when state is not poisoned; never blindly recover poisoned InnerState
                // or double-panic while unwinding.
                if self.active
                    && let Ok(mut st) = self.inner.state.lock()
                {
                    st.collecting_notes = false;
                }
            }
        }
        {
            let mut st = self.state.lock().unwrap();
            if st.collecting_notes {
                st.collect_notes_again = true;
                return;
            }
            st.collecting_notes = true;
            st.collect_notes_again = false;
        }
        let guard = CollectGuard {
            inner: Arc::clone(self),
            active: true,
        };
        self.spawn_tracked(move |this| {
            let mut guard = guard;
            loop {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    this.collect_notes_once();
                }));
                let again = {
                    let mut st = this.state.lock().unwrap();
                    if st.collect_notes_again && st.connected && !st.disposed {
                        st.collect_notes_again = false;
                        true
                    } else {
                        st.collecting_notes = false;
                        guard.active = false;
                        false
                    }
                };
                if !again {
                    break;
                }
            }
        });
    }

    fn collect_notes_once(self: &Arc<Self>) {
        let Some(notes_cb) = &self.options.notes else {
            return;
        };
        if self.refusal().is_some() {
            return;
        }
        {
            let st = self.state.lock().unwrap();
            if !st.connected
                || st.saved.is_none()
                || st.saved.as_ref().is_some_and(|s| s.closing)
            {
                return;
            }
        }
        let Some(items) = self.waiting_notes() else {
            return;
        };
        let mut collected: Vec<String> = Vec::new();
        let mut held_out: Vec<Value> = Vec::new();
        let mut any_busy = false;
        for item in items {
            if item.held.is_some() {
                continue;
            }
            let (room, link) = {
                let st = self.state.lock().unwrap();
                let Some(room) = st.saved.as_ref().map(|s| s.room.clone()) else {
                    return;
                };
                let Some(&lk) = st.keys.get(&item.device) else {
                    continue;
                };
                (room, lk)
            };
            let opened = open_json(
                &link.open,
                &item.n,
                &item.c,
                &aad_of(&room, &item.device, Direction::DeviceToPc),
            )
            .ok();
            let Some(written) = opened.as_ref().and_then(parse_written_note) else {
                held_out.push(json!({ "note": item.id, "why": "failed" }));
                continue;
            };
            let (already_taken, unsure) = {
                let st = self.state.lock().unwrap();
                let taken = st
                    .saved
                    .as_ref()
                    .is_some_and(|s| s.notes_taken.iter().any(|nid| nid == &written.nid));
                (taken, st.notes_unsure.contains(&written.nid))
            };
            if already_taken && unsure {
                held_out.push(json!({ "note": item.id, "why": "failed" }));
                continue;
            }
            if already_taken {
                collected.push(item.id);
                continue;
            }
            let oldest_at = item.at.min(written.t);
            if self.now() - oldest_at > NOTE_SENDS_WITHIN_MS {
                held_out.push(json!({ "note": item.id, "why": "old" }));
                continue;
            }
            // Record as taken before delivery so a crash between the two never sends twice.
            {
                let mut st = self.state.lock().unwrap();
                let Some(saved) = st.saved.as_mut() else {
                    return;
                };
                saved.notes_taken.push(written.nid.clone());
                if saved.notes_taken.len() > NOTES_TAKEN_KEPT {
                    let drop_n = saved.notes_taken.len() - NOTES_TAKEN_KEPT;
                    saved.notes_taken.drain(..drop_n);
                }
            }
            if self.persist().is_err() {
                let mut st = self.state.lock().unwrap();
                if let Some(saved) = st.saved.as_mut() {
                    saved.notes_taken.retain(|nid| nid != &written.nid);
                }
                continue;
            }
            let outcome = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                notes_cb.deliver(&written.mission_id, written.text.trim())
            })) {
                Ok(outcome) => outcome,
                Err(_) => {
                    // A panic is an uncertain delivery result: keep `written.nid` recorded in
                    // `notes_taken` so this note is never delivered twice.
                    NoteDelivery::Unknown
                }
            };
            if outcome == NoteDelivery::Sent {
                collected.push(item.id);
                continue;
            }
            if outcome == NoteDelivery::Unknown {
                self.state.lock().unwrap().notes_unsure.insert(written.nid.clone());
            } else {
                {
                    let mut st = self.state.lock().unwrap();
                    if let Some(saved) = st.saved.as_mut() {
                        saved.notes_taken.retain(|nid| nid != &written.nid);
                    }
                }
                let _ = self.persist();
            }
            if outcome == NoteDelivery::Busy {
                any_busy = true;
            } else if let Some(why) = outcome.held_str() {
                held_out.push(json!({ "note": item.id, "why": why }));
            }
        }
        if !collected.is_empty() || !held_out.is_empty() {
            let _ = self.command(json!({
                "t": "notes-collected",
                "notes": collected,
                "held": held_out,
            }));
        }
        if any_busy && !self.disposed_flag.load(Ordering::SeqCst) {
            self.spawn_tracked(|this| {
                if !this.wait_retry(Duration::from_millis(NOTE_RETRY_MS), |st| {
                    st.disposed || !st.connected
                }) {
                    return;
                }
                this.trigger_collect_notes();
            });
        }
    }
}

// ---- The routine links' relay (index.ts: `hookRelay = phoneAnywhere`) ---------------------------------------------

/// The phone link is the routine links' relay: one line to Locust's relay carries both. Nothing here fails outright; a
/// link the relay did not confirm is `false`, as Electron's promises resolve.
impl crate::routine_hooks::HookRelay for PhoneAnywhere {
    fn room(&self) -> Option<crate::routine_hooks::HookRoom> {
        PhoneAnywhere::room(self).map(|(relay, room)| crate::routine_hooks::HookRoom { relay, room })
    }
    fn connected(&self) -> bool {
        PhoneAnywhere::connected(self)
    }
    fn hook_open(&self, hook: &str, hash: &str) -> Result<bool, String> {
        Ok(PhoneAnywhere::hook_open(self, hook, hash))
    }
    fn hook_close(&self, hook: &str) -> Result<bool, String> {
        Ok(PhoneAnywhere::hook_close(self, hook))
    }
    fn hook_letters(&self, hook: &str) -> Result<Option<crate::routine_hooks::HookLettersPage>, String> {
        Ok(PhoneAnywhere::hook_letters(self, hook).map(|page| crate::routine_hooks::HookLettersPage {
            items: page
                .items
                .into_iter()
                .map(|letter| crate::routine_hooks::HookLetter {
                    id: letter.id,
                    at: letter.at,
                    hook: letter.hook,
                    body: letter.body,
                    content_type: letter.content_type,
                })
                .collect(),
            lost: page.lost,
        }))
    }
    fn hook_collected(&self, hook: &str, ids: &[String]) -> Result<bool, String> {
        Ok(PhoneAnywhere::hook_collected(self, hook, ids))
    }
}

fn computer_name_of(value: Option<&str>) -> String {
    let raw = value.unwrap_or("");
    let filtered: String = raw
        .chars()
        .filter(|c| {
            c.is_alphanumeric()
                || matches!(c, ' ' | '\'' | '.' | ',' | '(' | ')' | '_' | '-')
        })
        .collect();
    let collapsed: String = filtered.split_whitespace().collect::<Vec<_>>().join(" ");
    let clipped: String = collapsed.chars().take(60).collect();
    if clipped.is_empty() {
        "Computer".to_owned()
    } else {
        clipped
    }
}

fn is_github_token(text: &str) -> bool {
    (20..=255).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn parse_github_account(value: &Value) -> Option<(u64, String)> {
    let obj = value.as_object()?;
    let user = obj.get("user")?.as_u64()?;
    if user == 0 {
        return None;
    }
    let login = obj.get("login")?.as_str()?;
    let bytes = login.as_bytes();
    if bytes.is_empty()
        || bytes.len() > 39
        || !bytes[0].is_ascii_alphanumeric()
        || !bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-')
    {
        return None;
    }
    Some((user, login.to_owned()))
}

#[cfg(test)]
mod desk_code_guard_tests {
    use super::*;
    use crate::phone_host::{PhoneCalls, PhoneSent, PhoneState, PhoneTurn};

    struct NoopCalls;
    impl PhoneCalls for NoopCalls {
        fn state(&self) -> PhoneState {
            PhoneState { waiting: Vec::new(), conversations: Vec::new(), scout: None }
        }
        fn turns(&self, _mission_id: &str) -> Option<Vec<PhoneTurn>> {
            None
        }
        fn answer_card(&self, _approval_id: &str, _approve: bool) -> bool {
            false
        }
        fn send(&self, _mission_id: &str, _text: &str) -> PhoneSent {
            PhoneSent::Ok
        }
    }

    struct AckSocket {
        callbacks: Mutex<Option<Arc<dyn RelaySocketCallbacks>>>,
    }

    impl RelaySocket for AckSocket {
        fn send(&self, text: String) -> Result<(), String> {
            let val: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let kind = val.get("t").and_then(Value::as_str).unwrap_or("");
            let id = val.get("id").and_then(Value::as_str).map(str::to_owned);
            let reply = match kind {
                "auth" => Some(json!({ "t": "ok", "as": "pc", "devices": [] })),
                "pair-open" | "reset" => id.map(|id| json!({ "t": "done", "id": id })),
                _ => None,
            };
            if let Some(reply) = reply
                && let Some(cb) = self.callbacks.lock().unwrap().clone()
            {
                std::thread::spawn(move || cb.on_message(reply.to_string()));
            }
            Ok(())
        }

        fn close(&self) {}

        fn set_callbacks(&self, callbacks: Arc<dyn RelaySocketCallbacks>) {
            *self.callbacks.lock().unwrap() = Some(callbacks.clone());
            std::thread::spawn(move || callbacks.on_open());
        }
    }

    #[test]
    fn desk_code_returns_none_when_the_code_on_show_is_not_a_desk_code() {
        let dir = std::env::temp_dir().join(format!("locust-desk-guard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
            directory: dir.clone(),
            calls: Arc::new(NoopCalls),
            relay: Arc::new(|| "https://relay.test".to_owned()),
            refusal: None,
            changed: None,
            connect: Arc::new(|_| {
                Ok(Arc::new(AckSocket { callbacks: Mutex::new(None) }) as Arc<dyn RelaySocket>)
            }),
            now: None,
            protect_file: Some(Arc::new(|_| Ok(()))),
            retry_ms: Some(Arc::new(|_| 20)),
            away: None,
            hooks: None,
            desk: None,
            notes: None,
            github_user: None,
            computer_name: None,
            mcp: None,
        });
        pc.set_enabled(true);
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while !pc.connected() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(pc.connected());
        // An ordinary (non-desk) code is currently on show.
        assert!(pc.settings().code.as_ref().is_some_and(|c| !c.desk));
        // Mark disposed while still connected so desk_code does not replace the ordinary code.
        pc.inner.state.lock().unwrap().disposed = true;
        assert!(pc.desk_code().is_none());
        pc.dispose();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconnect_later_clears_retry_flag_and_keeps_reconnecting_after_panics() {
        use std::sync::atomic::AtomicUsize;

        let dir = std::env::temp_dir().join(format!("locust-reconnect-guard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let connect_calls = Arc::new(AtomicUsize::new(0));
        let connect_calls_in = Arc::clone(&connect_calls);
        let retry_calls = Arc::new(AtomicUsize::new(0));
        let retry_calls_in = Arc::clone(&retry_calls);

        let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
            directory: dir.clone(),
            calls: Arc::new(NoopCalls),
            relay: Arc::new(|| "https://relay.test".to_owned()),
            refusal: None,
            changed: None,
            connect: Arc::new(move |_| match connect_calls_in.fetch_add(1, Ordering::SeqCst) {
                0 => Err("offline".into()),
                1 => panic!("boom in relay connect"),
                _ => Ok(Arc::new(AckSocket { callbacks: Mutex::new(None) }) as Arc<dyn RelaySocket>),
            }),
            now: None,
            protect_file: Some(Arc::new(|_| Ok(()))),
            retry_ms: Some(Arc::new(move |_| {
                if retry_calls_in.fetch_add(1, Ordering::SeqCst) == 0 {
                    panic!("boom in retry_ms");
                }
                400
            })),
            away: None,
            hooks: None,
            desk: None,
            notes: None,
            github_user: None,
            computer_name: None,
            mcp: None,
        });

        let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pc.set_enabled(true)));
        assert!(first.is_err(), "first retry_ms call should have panicked");
        assert!(
            !pc.inner.state.lock().unwrap().retry_scheduled,
            "retry_scheduled must be cleared when reconnect_later unwinds"
        );

        // Second connect panics, is caught, schedules a retry after 400 ms, and the third connect succeeds.
        pc.set_enabled(true);
        std::thread::sleep(Duration::from_millis(60));
        assert!(pc.inner.state.lock().unwrap().retry_scheduled, "a retry that waits is still scheduled, so no second one starts");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !pc.connected() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(pc.connected(), "phone should reconnect after panicking retry_ms and connect");
        assert!(connect_calls.load(Ordering::SeqCst) >= 3);
        pc.dispose();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn note_retry_wait_sleeps_until_disposed_or_disconnected_without_polling() {
        let dir = std::env::temp_dir().join(format!("locust-note-retry-wait-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let make_pc = |subdir: &str| {
            let sub = dir.join(subdir);
            fs::create_dir_all(&sub).unwrap();
            PhoneAnywhere::new(PhoneAnywhereOptions {
                directory: sub,
                calls: Arc::new(NoopCalls),
                relay: Arc::new(|| "https://relay.test".to_owned()),
                refusal: None,
                changed: None,
                connect: Arc::new(|_| Err("unused".into())),
                now: None,
                protect_file: Some(Arc::new(|_| Ok(()))),
                retry_ms: None,
                away: None,
                hooks: None,
                desk: None,
                notes: None,
                github_user: None,
                computer_name: None,
                mcp: None,
            })
        };

        // Case 1: disposed ends the 60 s busy-note wait at once, with bounded wake-ups.
        let pc = make_pc("dispose");
        pc.inner.state.lock().unwrap().connected = true;
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let inner = Arc::clone(&pc.inner);
        let worker = std::thread::spawn(move || {
            let ran = inner.wait_retry(Duration::from_millis(NOTE_RETRY_MS), |st| st.disposed || !st.connected);
            let _ = done_tx.send(ran);
        });
        assert!(done_rx.recv_timeout(Duration::from_millis(250)).is_err(), "wait must not finish early");
        let wakes_while_waiting = pc.inner.wait_wakes.load(Ordering::Relaxed);
        assert!(
            wakes_while_waiting <= 2,
            "note retry wait woke {wakes_while_waiting} times in 250 ms instead of sleeping"
        );
        pc.dispose();
        assert_eq!(
            done_rx.recv_timeout(Duration::from_secs(2)),
            Ok(false),
            "dispose must end the 60 s busy-note wait immediately"
        );
        worker.join().unwrap();

        // Case 2: losing the connection ends the 60 s busy-note wait at once.
        let pc2 = make_pc("disconnect");
        pc2.inner.state.lock().unwrap().connected = true;
        let (done_tx2, done_rx2) = std::sync::mpsc::channel();
        let inner2 = Arc::clone(&pc2.inner);
        let worker2 = std::thread::spawn(move || {
            let ran = inner2.wait_retry(Duration::from_millis(NOTE_RETRY_MS), |st| st.disposed || !st.connected);
            let _ = done_tx2.send(ran);
        });
        assert!(done_rx2.recv_timeout(Duration::from_millis(250)).is_err(), "wait must not finish early");
        let wakes2 = pc2.inner.wait_wakes.load(Ordering::Relaxed);
        assert!(wakes2 <= 2, "note retry wait woke {wakes2} times in 250 ms instead of sleeping");
        pc2.inner.stop_socket();
        assert_eq!(
            done_rx2.recv_timeout(Duration::from_secs(2)),
            Ok(false),
            "disconnect must end the 60 s busy-note wait immediately"
        );
        worker2.join().unwrap();
        pc2.dispose();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconnect_retry_wait_does_not_poll_and_stops_immediately_on_dispose() {
        let dir = std::env::temp_dir().join(format!("locust-reconnect-wait-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let (scheduled_tx, scheduled_rx) = std::sync::mpsc::channel();
        let pc = PhoneAnywhere::new(PhoneAnywhereOptions {
            directory: dir.clone(),
            calls: Arc::new(NoopCalls),
            relay: Arc::new(|| "https://relay.test".to_owned()),
            refusal: None,
            changed: None,
            connect: Arc::new(|_| Err("offline".into())),
            now: None,
            protect_file: Some(Arc::new(|_| Ok(()))),
            retry_ms: Some(Arc::new(move |_| {
                let _ = scheduled_tx.send(());
                60_000
            })),
            away: None,
            hooks: None,
            desk: None,
            notes: None,
            github_user: None,
            computer_name: None,
            mcp: None,
        });

        pc.set_enabled(true);
        scheduled_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("failed connect should schedule a 60 s retry");
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        // Confirm the wait stays asleep across 200 ms without waking repeatedly.
        assert!(done_rx.recv_timeout(Duration::from_millis(200)).is_err());
        let wakes = pc.inner.wait_wakes.load(Ordering::Relaxed);
        assert!(
            wakes <= 2,
            "reconnect retry wait woke {wakes} times in 200 ms instead of sleeping"
        );
        let pc_dispose = pc.clone();
        std::thread::spawn(move || {
            pc_dispose.dispose();
            let _ = done_tx.send(());
        });
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("dispose must end the 60 s reconnect wait immediately");
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[path = "phone_mcp_generation_tests.rs"]
mod phone_mcp_generation_tests;

#[cfg(test)]
#[path = "phone_mcp_refused_open_tests.rs"]
mod phone_mcp_refused_open_tests;

#[cfg(test)]
#[path = "phone_anywhere_guard_tests.rs"]
mod phone_anywhere_guard_tests;

#[cfg(test)]
#[path = "phone_order_tests.rs"]
mod phone_order_tests;

#[cfg(test)]
#[path = "phone_heartbeat_tests.rs"]
mod phone_heartbeat_tests;
