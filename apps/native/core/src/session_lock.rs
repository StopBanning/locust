//! ONE RUNTIME PROCESS PER RUNTIME SESSION, ACROSS LOCUST'S TWO APPS (Electron's main/session-lock.ts, 2 Dec 2026).
//!
//! On 2 Dec the Rust app and Electron each answered the same decision on one conversation, two minutes apart, and both
//! resumed the same Claude Code session at once. Every way a turn reaches a runtime ends in resuming a runtime session,
//! so the guard sits there (native.rs `send_from`, before the turn is recorded or its process spawned): a lock file per
//! (runtime, session id) in a folder both apps share, beside their own data folders. The file is Electron's, byte for
//! byte; `session_lock.fixture.json` is Electron's own test vector (apps/desktop/src/main/session-lock.fixture.json on
//! main), read by both test suites.
//!
//! - Taken before the process is spawned. Held by a live Locust: never a second process.
//! - Stale at once when the holder is gone or the process at its pid is not a Locust (a reused pid). A live Locust's
//!   lock goes stale only when it has not been beaten for STALE_AFTER_MS (ten minutes): the holder beats each lock its
//!   running turns hold every BEAT_MS, and at once after a sleep, so a lock its run left without a release stops
//!   beating and blocks for ten minutes at most, while a Mac that slept or stalled in swap keeps its lock.
//! - A lock folder that cannot be written never blocks a send: the turn runs unlocked, as before this guard, and says
//!   why in its record.
//! - Taken over only if the stale file is still the one that was read, then created again: two takers, one winner.
//! - Released by its holder at the run's end, however it ends.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, Weak};

/// session-lock.ts `LockApp`: which of Locust's two apps holds a lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Electron,
    Native,
}

impl App {
    pub fn as_str(self) -> &'static str {
        match self {
            App::Electron => "electron",
            App::Native => "native",
        }
    }
}

/// session-lock.ts `SessionLockBody`, as Electron writes it (its key order: runtime, sessionId, pid, app, missionId,
/// takenAt, beatAt).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Body {
    pub runtime: String,
    pub session_id: String,
    /// A JSON number in the file. One that is not a whole number reads as no process (session-lock.ts
    /// `processAlive`: `Number.isInteger(pid) && pid > 0`).
    pub pid: i64,
    pub app: App,
    pub mission_id: String,
    pub taken_at: String,
    /// When the holder last confirmed its run is still going (every BEAT_MS while it is).
    pub beat_at: Option<String>,
}

impl Body {
    /// The file's text, as Electron's `JSON.stringify(body)` gives it.
    pub fn to_text(&self) -> String {
        let mut v = json!({
            "runtime": self.runtime,
            "sessionId": self.session_id,
            "pid": self.pid,
            "app": self.app.as_str(),
            "missionId": self.mission_id,
            "takenAt": self.taken_at,
        });
        if let Some(beat) = &self.beat_at {
            v["beatAt"] = json!(beat);
        }
        v.to_string()
    }
}

/// session-lock.ts `SessionLockSeams`: where the locks live, who this app is, and how time and processes are read. The
/// root is injected; tests use temporary folders and their own clock.
#[derive(Clone)]
pub struct Seams {
    /// The folder the locks live in (session-locks beside both apps' data folders; a temp folder in tests).
    pub root: PathBuf,
    /// This app's own process id and name.
    pub pid: i64,
    pub app: App,
    /// Milliseconds since the epoch.
    pub now: Arc<dyn Fn() -> i64 + Send + Sync>,
    /// Whether a process with this id is running.
    pub alive: Arc<dyn Fn(i64) -> bool + Send + Sync>,
    /// Whether the process at this id is a Locust (either app), so a pid reused by something else is not trusted.
    pub is_locust: Arc<dyn Fn(i64) -> bool + Send + Sync>,
    /// Tests only: runs between a beat's look and its write, where another app's takeover could land.
    pub before_beat_write: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// How often a holder beats the locks of its running turns, and how long after the last beat a live holder's lock is
/// stale (long enough for a sleep or a swap stall; a dead holder's lock is stale at once). session-lock.ts:56-57.
pub const BEAT_MS: i64 = 20_000;
pub const STALE_AFTER_MS: i64 = 10 * 60_000;

/// Whose turn holds a conversation, in the words both apps show (session-lock.ts:87 `heldBy`, word for word).
pub fn held_by(app: App) -> &'static str {
    match app {
        App::Native => "the Rust app is running this conversation right now.",
        App::Electron => "Locust is running this conversation right now.",
    }
}

/// Whether a refused start is the other app holding the conversation (Electron's SESSION_HELD, codex-mission.ts:3072):
/// the refusal is `held_by`'s words exactly, as `native::send_from` returns them.
pub fn is_held_refusal(message: &str) -> bool {
    [App::Native, App::Electron].iter().any(|app| message == held_by(*app))
}

/// The lock file's name: a hash of the pair, so no raw id becomes a path (session-lock.ts:92 `lockName`).
pub fn lock_name(runtime: &str, session_id: &str) -> String {
    let digest = Sha256::digest(format!("{runtime}\0{session_id}").as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("{}.json", &hex[..32])
}

/// The default folder: beside the app's own data folder (`.../@teammate/desktop-native` ->
/// `.../@teammate/session-locks`; session-lock.ts:97 `defaultLockRoot`).
pub fn default_lock_root(user_data: &Path) -> PathBuf {
    user_data.parent().unwrap_or(Path::new("")).join("session-locks")
}

/// session-lock.ts:101 `parse`: a body only when pid is a number, missionId and takenAt are text, and app is one of the
/// two; anything else is no body.
pub fn parse(text: &str) -> Option<Body> {
    let v: Value = serde_json::from_str(text).ok()?;
    let pid = &v["pid"];
    if !pid.is_number() {
        return None;
    }
    let pid = pid.as_i64().unwrap_or(-1);
    let mission_id = v["missionId"].as_str()?.to_owned();
    let taken_at = v["takenAt"].as_str()?.to_owned();
    let app = match v["app"].as_str() {
        Some("electron") => App::Electron,
        Some("native") => App::Native,
        _ => return None,
    };
    Some(Body {
        runtime: v["runtime"].as_str().unwrap_or_default().to_owned(),
        session_id: v["sessionId"].as_str().unwrap_or_default().to_owned(),
        pid,
        app,
        mission_id,
        taken_at,
        beat_at: v["beatAt"].as_str().map(str::to_owned),
    })
}

/// A time as JavaScript's `toISOString` writes it.
pub fn iso(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn parse_time(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text).ok().map(|t| t.timestamp_millis())
}

/// Whether a lock no longer guards anything (session-lock.ts:114 `isStale`). A body that cannot be read is stale (a
/// crash mid-write cannot happen: a lock is written whole before it is linked into place, so this is a damaged file).
pub fn is_stale(body: Option<&Body>, seams: &Seams) -> bool {
    let Some(body) = body else { return true };
    if !(seams.alive)(body.pid) || !(seams.is_locust)(body.pid) {
        return true;
    }
    match parse_time(body.beat_at.as_deref().unwrap_or(&body.taken_at)) {
        Some(last) => (seams.now)() - last > STALE_AFTER_MS,
        None => true,
    }
}

fn read_text(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

/// Writes the body to a file of its own, then links it into place: the link fails if a lock is already there, and a
/// reader never sees a half-written lock (session-lock.ts:127 `createWhole`).
fn create_whole(path: &Path, body: &Body) -> io::Result<bool> {
    let scratch = PathBuf::from(format!("{}.{}.{}.tmp", path.display(), body.pid, body.mission_id));
    std::fs::write(&scratch, body.to_text())?;
    let linked = std::fs::hard_link(&scratch, path);
    let _ = std::fs::remove_file(&scratch);
    match linked {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

/// How many times a take reads the lock again before it settles on who holds it. A taker that finds another one
/// replacing a stale lock waits a few milliseconds each time, so this covers that replacement.
const TAKE_TRIES: usize = 200;

/// A takeover left by a taker that died mid-replacement is abandoned after this long.
const TAKEOVER_ABANDONED: std::time::Duration = std::time::Duration::from_secs(30);

#[cfg(test)]
thread_local! {
    /// A test's pause, on its own thread, between finding the stale lock unchanged and removing it: the window two
    /// takers once both got through.
    pub(crate) static PAUSE_AFTER_STALE_CHECK: std::cell::Cell<Option<std::time::Duration>> = const { std::cell::Cell::new(None) };
}

/// The right to replace one stale lock, held as `<lock>.takeover` while it is removed and created again.
struct Takeover(PathBuf);

impl Takeover {
    fn claim(lock: &Path) -> io::Result<Option<Self>> {
        let path = PathBuf::from(format!("{}.takeover", lock.display()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => Ok(Some(Self(path))),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let abandoned = std::fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|at| at.elapsed().ok())
                    .is_some_and(|age| age > TAKEOVER_ABANDONED);
                if abandoned { let _ = std::fs::remove_file(&path); }
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

impl Drop for Takeover {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// What asking for a lock came to (session-lock.ts `TakeResult`).
pub enum Take {
    Held(Held),
    /// Someone else holds it; `own` is this same app (its own queue applies), not the other one.
    Refused { holder: Body, own: bool },
    /// The lock folder could not be used: the turn runs unlocked, as before the guard, and records why.
    Unlocked { why: String },
}

/// session-lock.ts:141 `takeSessionLock`: only an existing lock means held; anything else the folder does fails open,
/// as the app behaved before the guard.
pub fn take(seams: &Seams, runtime: &str, session_id: &str, mission_id: &str) -> Take {
    match take_inner(seams, runtime, session_id, mission_id) {
        Ok(taken) => taken,
        Err(e) => {
            let why = e.to_string();
            Take::Unlocked {
                why: if why.is_empty() { "the lock folder could not be used".into() } else { why },
            }
        }
    }
}

fn take_inner(seams: &Seams, runtime: &str, session_id: &str, mission_id: &str) -> io::Result<Take> {
    std::fs::create_dir_all(&seams.root)?;
    let path = seams.root.join(lock_name(runtime, session_id));
    let mine = Body {
        runtime: runtime.to_owned(),
        session_id: session_id.to_owned(),
        pid: seams.pid,
        app: seams.app,
        mission_id: mission_id.to_owned(),
        taken_at: iso((seams.now)()),
        beat_at: None,
    };
    let own = |holder: &Body| holder.pid == seams.pid && holder.app == seams.app;
    let mut took_over: Option<Body> = None;
    for _ in 0..TAKE_TRIES {
        if create_whole(&path, &mine)? {
            return Ok(Take::Held(Held::new(path, mine, took_over, seams.clone())));
        }
        // Released between the two steps: try again.
        let Some(seen) = read_text(&path) else { continue };
        let holder = parse(&seen);
        if !is_stale(holder.as_ref(), seams) {
            let holder = holder.expect("a body that is not stale was read");
            let own = own(&holder);
            return Ok(Take::Refused { holder, own });
        }
        // Only one taker may replace a stale lock: reading it again and removing it are two steps, and a second
        // taker that read the same stale lock could otherwise remove the first taker's new lock (two winners).
        let Some(_turn) = Takeover::claim(&path)? else {
            std::thread::sleep(std::time::Duration::from_millis(5));
            continue;
        };
        // Removed only if it is still the stale lock that was read; another taker that got there first keeps its own.
        if read_text(&path).as_deref() != Some(seen.as_str()) {
            continue;
        }
        #[cfg(test)]
        PAUSE_AFTER_STALE_CHECK.with(|pause| if let Some(d) = pause.get() { std::thread::sleep(d) });
        let _ = std::fs::remove_file(&path);
        took_over = holder;
        if create_whole(&path, &mine)? {
            return Ok(Take::Held(Held::new(path, mine, took_over, seams.clone())));
        }
    }
    if let Some(last) = read_text(&path).as_deref().and_then(parse) {
        let own = own(&last);
        return Ok(Take::Refused { holder: last, own });
    }
    Err(io::Error::other("The session lock could not be taken."))
}

struct Inner {
    path: PathBuf,
    mine: Body,
    seams: Seams,
    lost: AtomicBool,
    released: AtomicBool,
    /// When this app last confirmed the run (ms), so the beater knows when the next beat is due.
    last_beat: AtomicI64,
}

impl Inner {
    fn still_mine(&self) -> bool {
        read_text(&self.path)
            .as_deref()
            .and_then(parse)
            .is_some_and(|b| b.pid == self.mine.pid && b.app == self.mine.app && b.mission_id == self.mine.mission_id)
    }

    /// session-lock.ts:194 `beat`.
    fn beat(&self) -> io::Result<()> {
        if self.lost.load(Ordering::SeqCst) || self.released.load(Ordering::SeqCst) {
            return Ok(());
        }
        if !self.still_mine() {
            self.lost.store(true, Ordering::SeqCst);
            return Ok(());
        }
        if let Some(before) = &self.seams.before_beat_write {
            before();
        }
        let now = (self.seams.now)();
        let text = Body { beat_at: Some(iso(now)), ..self.mine.clone() }.to_text();
        // A name of its own for each beat: two beats at once sharing one would let the second empty the file the first is
        // about to put in place, and a lock read blank is taken for an abandoned one.
        let scratch = PathBuf::from(format!("{}.{}.{}.{}.beat.tmp", self.path.display(), self.mine.pid, self.mine.mission_id, crate::invariants::unique_nanos()));
        std::fs::write(&scratch, text)?;
        // Looked at again with the new body ready, so the write follows the look at once: a takeover since the first
        // look (only possible once this lock went ten minutes unbeaten) is seen here, and this lock is lost, never
        // written over theirs. The window left is the rename itself.
        if !self.still_mine() {
            self.lost.store(true, Ordering::SeqCst);
            let _ = std::fs::remove_file(&scratch);
            return Ok(());
        }
        std::fs::rename(&scratch, &self.path)?;
        self.last_beat.store(now, Ordering::SeqCst);
        Ok(())
    }

    /// session-lock.ts:214 `release`: only ever removes a lock that is still this one.
    fn release(&self) {
        if self.released.swap(true, Ordering::SeqCst) || self.lost.load(Ordering::SeqCst) {
            return;
        }
        if self.still_mine() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// A lock this app holds (session-lock.ts `HeldLock`). A turn's lock is beaten while it runs (`at_start`); let go by `release` at the run's end,
/// or when it is dropped (a start that failed after taking it).
pub struct Held {
    inner: Arc<Inner>,
    took_over: Option<Body>,
}

impl Held {
    fn new(path: PathBuf, mine: Body, took_over: Option<Body>, seams: Seams) -> Self {
        let now = (seams.now)();
        let inner = Arc::new(Inner {
            path,
            mine,
            seams,
            lost: AtomicBool::new(false),
            released: AtomicBool::new(false),
            last_beat: AtomicI64::new(now),
        });
        Self { inner, took_over }
    }
    /// The lock a stale holder left, when this take replaced it (for the turn's record).
    pub fn took_over(&self) -> Option<&Body> {
        self.took_over.as_ref()
    }
    /// Confirms the run is still going.
    pub fn beat(&self) -> io::Result<()> {
        self.inner.beat()
    }
    /// True once another holder replaced this lock: it is never beaten or released again.
    pub fn lost(&self) -> bool {
        self.inner.lost.load(Ordering::SeqCst)
    }
    /// Lets it go; only ever removes a lock that is still this one.
    pub fn release(&self) {
        self.inner.release();
    }
    pub fn path(&self) -> &Path {
        &self.inner.path
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.inner.release();
    }
}

/// codex-mission.ts:1108 beats every running turn's lock each BEAT_MS, and index.ts:3090 again when the Mac wakes or its
/// screen unlocks. One thread here looks each second and beats a lock whose last beat is BEAT_MS old by its own clock,
/// so the first look after a sleep (the wall clock jumped) beats at once.
mod beater {
    use super::*;

    static HELD: Mutex<Vec<Weak<Inner>>> = Mutex::new(Vec::new());
    static WAKE: std::sync::Condvar = std::sync::Condvar::new();
    static STARTED: std::sync::Once = std::sync::Once::new();

    pub(super) fn watch(inner: &Arc<Inner>) {
        crate::invariants::lock(&HELD).push(Arc::downgrade(inner));
        WAKE.notify_all();
        STARTED.call_once(|| {
            let _ = std::thread::Builder::new()
                .name("locust-session-lock-beat".into())
                .spawn(|| beat_loop_on(&HELD, &WAKE, std::time::Duration::from_secs(1), || false, None));
        });
    }

    #[cfg(test)]
    pub(super) fn beat_loop(every: std::time::Duration, stop: impl Fn() -> bool) {
        beat_loop_on(&HELD, &WAKE, every, stop, None);
    }

    pub(super) fn beat_loop_on(
        held: &Mutex<Vec<Weak<Inner>>>,
        wake: &std::sync::Condvar,
        every: std::time::Duration,
        stop: impl Fn() -> bool,
        wakes: Option<&std::sync::atomic::AtomicUsize>,
    ) {
        let mut list = crate::invariants::lock(held);
        loop {
            if let Some(counter) = wakes {
                counter.fetch_add(1, Ordering::Relaxed);
            }
            if stop() {
                return;
            }
            if still_held(&mut list).is_empty() {
                // Sleep until `watch` adds a lock (or stop signals `wake`).
                list = wake.wait(list).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            list = wake.wait_timeout(list, every).unwrap_or_else(|e| e.into_inner()).0;
            if stop() {
                return;
            }
            let held_now = still_held(&mut list);
            drop(list);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| beat_list(&held_now)));
            drop(held_now);
            list = crate::invariants::lock(held);
        }
    }

    /// Drops the locks that were let go of or lost, and gives back the rest.
    fn still_held(list: &mut Vec<Weak<Inner>>) -> Vec<Arc<Inner>> {
        list.retain(|w| w.upgrade().is_some_and(|i| !i.released.load(Ordering::SeqCst) && !i.lost.load(Ordering::SeqCst)));
        list.iter().filter_map(Weak::upgrade).collect()
    }

    #[cfg(any(test, feature = "test-hooks"))]
    pub(super) fn beat_due() {
        let held = still_held(&mut crate::invariants::lock(&HELD));
        beat_list(&held);
    }

    /// One pass at a time. Two over the same lock could both find it due, and the slower one then puts its own body back
    /// over a takeover written after the faster one's beat: this lock would never learn that it was lost.
    pub(super) fn beat_list(held: &[Arc<Inner>]) {
        static PASS: Mutex<()> = Mutex::new(());
        let _pass = crate::invariants::lock(&PASS);
        for inner in held {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if (inner.seams.now)() - inner.last_beat.load(Ordering::SeqCst) >= BEAT_MS {
                    let _ = inner.beat();
                }
            }));
        }
    }
}

/// Whether a process with this id is running (a process owned by another user still counts; session-lock.ts:222).
pub fn process_alive(pid: i64) -> bool {
    if pid <= 0 || pid > i64::from(i32::MAX) {
        return false;
    }
    #[cfg(unix)]
    {
        // Signal 0 checks the process exists without touching it; EPERM means it exists under another user.
        let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
        result == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Whether the process at this id is one of Locust's apps, by its executable's name (a pid reused by anything else is
/// not; session-lock.ts:235 `processIsLocust`). Asked only when a lock is found held, never on a send that finds the
/// session free. Windows has no `ps`: there a live process at the pid is trusted.
pub fn process_is_locust(pid: i64, run: &dyn Fn(&str, &[&str]) -> String) -> bool {
    if cfg!(windows) {
        return true;
    }
    let pid = pid.to_string();
    let name = run("ps", &["-p", &pid, "-o", "comm="]);
    let name = name.trim();
    // No answer is not "somebody else's": the process is alive, and the ten-minute limit still ends its lock.
    if name.is_empty() {
        return true;
    }
    let base = name.rsplit('/').next().unwrap_or("");
    if base == "Locust" || base == "Locust Native" || base.starts_with("locust-native") {
        return true;
    }
    // The development build runs as Electron: trusted only when its arguments show this app.
    if base == "Electron" {
        let args = run("ps", &["-p", &pid, "-o", "args="]);
        return args.trim().is_empty() || args.contains("apps/desktop") || args.contains("apps\\desktop");
    }
    false
}

/// session-lock.ts:245 `runQuietly`: the command's output, or nothing when it fails or takes over two seconds.
pub fn run_quietly(file: &str, args: &[&str]) -> String {
    use std::process::{Command, Stdio};
    let Ok(mut child) = Command::new(file).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        return String::new();
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return String::new();
                }
                let mut out = String::new();
                if let Some(mut stdout) = child.stdout.take() {
                    let _ = io::Read::read_to_string(&mut stdout, &mut out);
                }
                return out;
            }
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
}

fn wall_clock_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The seams the app runs with: the shared folder beside its own data folder, its own pid, the real process checks
/// (session-lock.ts:254 `appSessionLockSeams`, for the Rust app).
pub fn app_seams(user_data: &Path) -> Seams {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(seams) = crate::invariants::lock(&hooks::SEAMS).clone() {
        return seams;
    }
    Seams {
        root: default_lock_root(user_data),
        pid: i64::from(std::process::id()),
        app: App::Native,
        now: Arc::new(wall_clock_ms),
        alive: Arc::new(process_alive),
        is_locust: Arc::new(|pid| process_is_locust(pid, &run_quietly)),
        before_beat_write: None,
    }
}

/// What a turn's start asks of the lock, and what it records (codex-mission.ts:3065-3083).
pub enum Start {
    /// Go on: the lock this turn holds (none when the folder could not be used), and the notes that go first in its
    /// record.
    Go { held: Option<Held>, notes: Vec<(&'static str, String)> },
    /// Not started: the refusal, in the words the person sees.
    Refused(String),
}

/// The busy words the Rust app already says, which its queues keep a message waiting on (native.rs `send_from`).
pub const OWN_BUSY: &str = "A turn is already running in this conversation.";

/// One runtime process per runtime session: a resumed session is locked before anything is recorded or spawned. Held
/// by the other app, the send is refused and never queued (its queue would continue from this app's older record);
/// held by this app, it waits in the queue as any busy reply does. A first turn (no session) and a side question (a
/// fork, a session of its own) take no lock.
pub fn at_start(seams: &Seams, runtime: &str, resume: Option<&str>, side: bool, mission_id: &str) -> Start {
    let Some(session) = resume.filter(|_| !side) else {
        return Start::Go { held: None, notes: Vec::new() };
    };
    match take(seams, runtime, session, mission_id) {
        Take::Refused { holder, own } => {
            // No mission exists yet, so the refusal goes to the app's log, never a ledger record.
            eprintln!("session-lock-refused: {runtime} session held by {} {}", holder.app.as_str(), holder.mission_id);
            Start::Refused(if own { OWN_BUSY.into() } else { held_by(holder.app).into() })
        }
        Take::Unlocked { why } => Start::Go {
            held: None,
            notes: vec![(
                "host.session_lock.unavailable",
                format!("The session lock could not be used ({why}), so this turn ran without it."),
            )],
        },
        Take::Held(held) => {
            // Beaten while the turn runs, as codex-mission.ts beats its active missions' locks.
            beater::watch(&held.inner);
            let notes = held
                .took_over()
                .map(|was| {
                    let who = if was.app == App::Native { "the Rust app" } else { "Locust" };
                    vec![(
                        "host.session_lock.taken_over",
                        format!("Took over the session lock left by {who} ({}), whose run had ended.", was.mission_id),
                    )]
                })
                .unwrap_or_default();
            Start::Go { held: Some(held), notes }
        }
    }
}

/// The notes as the turn's record carries them: an `adapter.diagnostic` at info, under a host code Runtime notices never
/// show (codex-mission.ts:1243).
pub fn note_payload(code: &str, message: &str) -> Value {
    json!({"level": "info", "code": code, "message": message, "terminal": false, "evidence": {"redacted": true}})
}

#[cfg(any(test, feature = "test-hooks"))]
pub mod hooks {
    /// The seams a test's turns take their locks with, in place of the app's own.
    pub static SEAMS: std::sync::Mutex<Option<super::Seams>> = std::sync::Mutex::new(None);
    /// Sets the seams until dropped.
    pub struct Using;
    pub fn using(seams: super::Seams) -> Using {
        *crate::invariants::lock(&SEAMS) = Some(seams);
        Using
    }
    impl Drop for Using {
        fn drop(&mut self) {
            *crate::invariants::lock(&SEAMS) = None;
        }
    }
    /// Beat every lock that is due now, as the beater's next look would.
    pub fn beat_due() {
        super::beater::beat_due();
    }
}

#[cfg(test)]
#[path = "session_lock_tests.rs"]
mod tests;
