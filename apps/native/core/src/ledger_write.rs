//! Schema 27: mission-store createMission / appendEvents. One owned writer per new mission.
use crate::store::Store;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Write},
    path::PathBuf,
};
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// one-at-a-time.ts `oneAtATime`: calls of `run` go one after another, never overlapping, in the order they were made.
/// A failed call does not stop the ones behind it -- an `Err` or a panic in one still lets the next one in.
///
/// For writers that read the tail of a record and append after it: two of them at once read the same tail and write
/// the same `ledgerSequence`, which the reader takes for a torn file (the relay's notes were one, the code review's B4).
pub struct OneAtATime {
    turns: std::sync::Mutex<(u64, u64)>,
    next: std::sync::Condvar,
}

impl Default for OneAtATime {
    fn default() -> Self {
        Self::new()
    }
}

impl OneAtATime {
    pub const fn new() -> Self {
        Self { turns: std::sync::Mutex::new((0, 0)), next: std::sync::Condvar::new() }
    }

    fn turns(&self) -> std::sync::MutexGuard<'_, (u64, u64)> {
        self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Calls taken and not yet finished, the running one included.
    pub fn waiting(&self) -> u64 {
        let turns = self.turns();
        turns.0 - turns.1
    }

    pub fn run<T>(&self, work: impl FnOnce() -> T) -> T {
        struct Done<'a>(&'a OneAtATime);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.turns().1 += 1;
                self.0.next.notify_all();
            }
        }
        let mut turns = self.turns();
        let ticket = turns.0;
        turns.0 += 1;
        while turns.1 != ticket {
            turns = self.next.wait(turns).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        drop(turns);
        let _done = Done(self);
        work()
    }
}

/// The gates every writer below passes that reads a ledger's tail and appends after it: ONE queue per ledger, so two
/// writers on one file never read the same tail, and a writer on one conversation's ledger never waits for another's
/// (the 13 Dec sweep's O88: one queue for every ledger made a note wait out another turn's end on a 4 MB file). A
/// writer that does not say which ledger it writes (`tail_writer_turn`) takes them all, so it still goes one at a time
/// with every writer of the file it writes.
struct Gates {
    all: std::sync::RwLock<()>,
    by_ledger: std::sync::Mutex<std::collections::HashMap<PathBuf, (std::sync::Arc<OneAtATime>, usize)>>,
}

static GATES: std::sync::LazyLock<Gates> = std::sync::LazyLock::new(|| Gates {
    all: std::sync::RwLock::new(()),
    by_ledger: std::sync::Mutex::new(std::collections::HashMap::new()),
});

/// The name a ledger is queued and known by: its real path, so two spellings of one file share one queue.
fn ledger_key(path: &std::path::Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// This ledger's turn: after every writer of it that came first, beside writers of other ledgers.
pub(crate) fn ledger_turn<T>(path: &std::path::Path, work: impl FnOnce() -> T) -> T {
    let _all = GATES.all.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let key = ledger_key(path);
    let gate = {
        let mut queues = crate::invariants::lock(&GATES.by_ledger);
        let entry = queues.entry(key.clone()).or_insert_with(|| (std::sync::Arc::new(OneAtATime::new()), 0));
        entry.1 += 1;
        entry.0.clone()
    };
    // The queue goes when its last writer does, so the map holds only ledgers being written.
    struct Leave(PathBuf);
    impl Drop for Leave {
        fn drop(&mut self) {
            let mut queues = crate::invariants::lock(&GATES.by_ledger);
            if let Some(entry) = queues.get_mut(&self.0) {
                entry.1 -= 1;
                if entry.1 == 0 {
                    queues.remove(&self.0);
                }
            }
        }
    }
    let _leave = Leave(key);
    gate.run(|| {
        let _holding = counts::Holding::begin();
        work()
    })
}

#[cfg(test)]
pub(crate) fn ledger_waiting_for_test(path: &std::path::Path) -> u64 {
    let key = ledger_key(path);
    crate::invariants::lock(&GATES.by_ledger).get(&key).map_or(0, |(gate, _)| gate.waiting())
}

/// The turn of a writer outside this file that reads a ledger's tail and appends after it without naming the ledger
/// (`approval_record_note::append_approval_record`; the 13 Dec review's D5 found it was the one that did not): it
/// waits for every ledger's writers and they wait for it, so it is one at a time with whichever file it writes.
pub(crate) fn tail_writer_turn<T>(work: impl FnOnce() -> T) -> T {
    let _all = GATES.all.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _holding = counts::Holding::begin();
    work()
}

/// How the run this ledger records ended, as `worktrees::turn_outcome_of` reads its event types (the last of
/// run.completed, run.cancelled and run.failed; `None` inside when there is none), from the ledger's known tail.
/// `None` when the reader stops short of the ledger's end: the caller then reads the file as it always did.
pub(crate) fn run_end_of(path: &std::path::Path) -> io::Result<Option<Option<&'static str>>> {
    ledger_turn(path, || Ok(known_tail(path)?.map(|tail| tail.state.run_end)))
}

#[cfg(test)]
thread_local! {
    /// Every sync this thread makes fails (a test's drive that has gone away).
    static SYNC_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// One sync of a ledger, counted.
fn sync_ledger(file: &File, path: &std::path::Path) -> io::Result<()> {
    counts::note_sync(path);
    #[cfg(test)]
    if SYNC_FAILS.with(std::cell::Cell::get) {
        return Err(io::Error::other("The drive did not answer."));
    }
    file.sync_all()
}

// ---- A ledger's tail, known from the last time it was read (O88, O74) ---------------------------------------------
//
// mission-store's reader keeps a ledger's records up to the first it stops at, and a writer that refuses a broken
// ledger must find that out before it appends: before, it read the whole file to do so, every time. Now what the
// reader would know at the end of the file is remembered with the file's size, and the next writer reads only what
// came after (and the bytes just before, to know it is the same file): each new record is checked as the reader checks
// it, with the reader's own count of sequences, checkpoints and events. Anything unexpected -- another file under the
// name, a file that shrank or changed in place, a record past there the check does not keep -- reads the whole file
// again with the reader itself, which alone says a ledger is broken.

/// Every record a ledger may hold after its header (the reader's `BODY_RECORDS`).
const BODY_RECORDS: [&str; 6] =
    ["mission.event", "mission.host_failure", "mission.checkpoint", "mission.peer", "mission.edit_check", "mission.approval"];
/// The event types that end a run, the last of which is how the run ended (`worktrees::turn_outcome_of`).
const RUN_ENDS: [&str; 3] = ["run.completed", "run.cancelled", "run.failed"];
/// How many bytes before the known end are kept, to see it is still the same file there.
const KNOWN_END: usize = 4096;
/// How many ledgers' tails are remembered at once; only the least recently used goes on a miss.
const KNOWN_LEDGERS: usize = 256;

/// The last record that carries an event, as the writers below read it.
#[derive(Clone, Debug, Default)]
struct LastEvent {
    sequence: Option<u64>,
    adapter: Option<String>,
    requested: Option<Value>,
    resolved: Option<Value>,
}

/// What the reader knows at a ledger's end, and what the writers below need of it.
#[derive(Clone, Debug)]
pub(crate) struct TailState {
    header: Value,
    numbered: bool,
    /// The reader's next `ledgerSequence`, its checkpoints and its last event sequence (`recover`).
    expected: u64,
    checkpoints: u64,
    last_event_max: u64,
    /// The highest `ledgerSequence` held, the last event, and the last of a run's endings.
    max_ledger: u64,
    last_event: Option<LastEvent>,
    run_end: Option<&'static str>,
}

fn line_of(record: &Value) -> Option<Vec<u8>> {
    let mut bytes = serde_json::to_vec(record).ok()?;
    bytes.push(b'\n');
    Some(bytes)
}

impl TailState {
    fn new(header: Value) -> Self {
        let numbered = header.get("ledgerSequence").is_some();
        let max_ledger = header["ledgerSequence"].as_u64().unwrap_or(0);
        Self { header, numbered, expected: 2, checkpoints: 0, last_event_max: 0, max_ledger, last_event: None, run_end: None }
    }

    /// A ledger of this header alone, if the reader keeps the header.
    pub(crate) fn of_header(header: &Value) -> Option<Self> {
        let read = crate::ledger::recover(&line_of(header)?);
        (!read.unreadable && read.issues.is_empty()).then(|| Self::new(header.clone()))
    }

    /// The tail of records the reader kept whole (`recover`'s records, header first).
    fn of_records(records: &[Value]) -> Option<Self> {
        let (header, body) = records.split_first()?;
        let mut state = Self::new(header.clone());
        for record in body {
            state.take(record);
        }
        Some(state)
    }

    /// Whether the reader keeps this record next (`recover`'s check of one record, `size` its bytes without the line
    /// end). A peer link is put to the reader itself, alone after the header, since only the reader decodes one.
    pub(crate) fn reads(&self, record: &Value, size: usize) -> bool {
        let kind = &record["recordType"];
        size <= crate::ledger::MAX_RECORD_BYTES
            && record.is_object()
            && record["schemaVersion"] == self.header["schemaVersion"]
            && (!self.numbered || record["ledgerSequence"].as_u64() == Some(self.expected))
            && kind.as_str().is_some_and(|t| BODY_RECORDS.contains(&t))
            && (kind != "mission.peer" || (self.header["schemaVersion"].as_u64().unwrap_or(0) >= 5 && self.peer_reads(record)))
            && (kind != "mission.host_failure" || crate::ledger::host_failure(record).is_some())
            && (kind != "mission.checkpoint"
                || crate::checkpoint_reader::checkpoint_record_fits(record, &self.header["metadata"], self.checkpoints, self.last_event_max))
    }

    fn peer_reads(&self, record: &Value) -> bool {
        let mut alone = record.clone();
        if self.numbered {
            alone["ledgerSequence"] = json!(2);
        }
        let (Some(mut bytes), Some(line)) = (line_of(&self.header), line_of(&alone)) else { return false };
        bytes.extend(line);
        let read = crate::ledger::recover(&bytes);
        !read.unreadable && read.issues.is_empty()
    }

    /// Take a record the reader keeps.
    pub(crate) fn take(&mut self, record: &Value) {
        if record["recordType"] == "mission.checkpoint" {
            self.checkpoints += 1;
        } else if let Some(sequence) = record["event"]["sequence"].as_u64() {
            self.last_event_max = self.last_event_max.max(sequence);
        }
        self.expected += 1;
        if let Some(number) = record["ledgerSequence"].as_u64() {
            self.max_ledger = self.max_ledger.max(number);
        }
        if let Some(event) = record.get("event") {
            self.last_event = Some(LastEvent {
                sequence: event["sequence"].as_u64(),
                adapter: event["sourceAdapter"].as_str().map(str::to_owned),
                requested: event.get("requestedRouteId").cloned(),
                resolved: event.get("resolvedRouteId").cloned(),
            });
            if let Some(kind) = event.get("type").and_then(Value::as_str)
                && let Some(end) = RUN_ENDS.iter().find(|end| **end == kind)
            {
                self.run_end = Some(end);
            }
        }
    }

    fn view(&self) -> TailView {
        TailView { first: self.header.clone(), next_ledger: self.max_ledger + 1, last_event: self.last_event.clone() }
    }
}

/// What a writer below appends after: the header, the next `ledgerSequence`, the last event.
struct TailView {
    first: Value,
    next_ledger: u64,
    last_event: Option<LastEvent>,
}

impl TailView {
    /// From a whole set of records already read and checked by its caller.
    fn of_lines(records: &[Value]) -> io::Result<Self> {
        let first = records.first().ok_or_else(|| io::Error::other("Ledger has no first record"))?.clone();
        let next_ledger = records.iter().filter_map(|r| r["ledgerSequence"].as_u64()).max().unwrap_or(0) + 1;
        let mut state = TailState::new(Value::Null);
        if let Some(event) = records.iter().rev().find(|r| r.get("event").is_some()) {
            state.take(event);
        }
        Ok(Self { first, next_ledger, last_event: state.last_event })
    }
    fn meta(&self) -> &Value {
        &self.first["metadata"]
    }
    fn next_sequence(&self) -> u64 {
        self.last_event.as_ref().and_then(|e| e.sequence).unwrap_or(0) + 1
    }
    fn adapter<'a>(&'a self) -> &'a str {
        self.last_event.as_ref().and_then(|e| e.adapter.as_deref()).or(self.meta()["runtime"].as_str()).unwrap_or_default()
    }
}

#[derive(Clone)]
struct Known {
    id: (u64, u64),
    len: u64,
    modified: Option<std::time::SystemTime>,
    end: Vec<u8>,
    state: TailState,
}

static KNOWN: std::sync::LazyLock<std::sync::Mutex<crate::recent_cache::RecentCache<PathBuf, Known>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(crate::recent_cache::RecentCache::new(KNOWN_LEDGERS)));

fn file_id(meta: &std::fs::Metadata) -> (u64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        (0, 0)
    }
}

fn last_bytes(bytes: &[u8]) -> Vec<u8> {
    bytes[bytes.len().saturating_sub(KNOWN_END)..].to_vec()
}

fn remember(key: PathBuf, known: Known) {
    crate::invariants::lock(&KNOWN).insert(key, known);
}

fn forget(key: &std::path::Path) {
    crate::invariants::lock(&KNOWN).remove(key);
}

/// A ledger's tail as the reader would find the whole file, and where it ends; `None` when the reader stops short of
/// the end (a broken ledger: each writer then reads it whole as it always did, and refuses it or not in its own words).
struct Tail {
    key: PathBuf,
    state: TailState,
    len: u64,
    end: Vec<u8>,
}

fn known_tail(path: &std::path::Path) -> io::Result<Option<Tail>> {
    use std::io::{Read, Seek, SeekFrom};
    let key = ledger_key(path);
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    let (id, len, modified) = (file_id(&meta), meta.len(), meta.modified().ok());
    let known = crate::invariants::lock(&KNOWN).get(&key).cloned();
    if let Some(known) = known
        && known.id == id
        && len <= crate::ledger::MAX_LEDGER_BYTES
    {
        if known.len == len && known.modified == modified {
            return Ok(Some(Tail { key, state: known.state, len, end: known.end }));
        }
        if len > known.len {
            let from = known.len - known.end.len() as u64;
            let mut bytes = vec![0; (len - from) as usize];
            let read = file.seek(SeekFrom::Start(from)).and_then(|_| file.read_exact(&mut bytes));
            if read.is_ok()
                && let Some(state) = read_past(&known, &bytes)
            {
                let end = last_bytes(&bytes);
                remember(key.clone(), Known { id, len, modified, end: end.clone(), state: state.clone() });
                return Ok(Some(Tail { key, state, len, end }));
            }
        }
    }
    counts::note_whole_read(path);
    file.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    (&mut file).take(crate::ledger::MAX_LEDGER_BYTES + 1).read_to_end(&mut bytes)?;
    let read = crate::ledger::recover(&bytes);
    let whole = bytes.len() as u64 <= crate::ledger::MAX_LEDGER_BYTES && !read.unreadable && read.issues.is_empty();
    let Some(state) = whole.then(|| TailState::of_records(&read.records)).flatten() else {
        forget(&key);
        return Ok(None);
    };
    let end = last_bytes(&bytes);
    // Remembered only when nothing was written between the size taken and the bytes read.
    if bytes.len() as u64 == len {
        remember(key.clone(), Known { id, len, modified, end: end.clone(), state: state.clone() });
    } else {
        forget(&key);
    }
    Ok(Some(Tail { key, state, len: bytes.len() as u64, end }))
}

/// The tail past a known end: the same bytes where it ended, then whole records the reader keeps, in order.
fn read_past(known: &Known, bytes: &[u8]) -> Option<TailState> {
    let past = bytes.strip_prefix(known.end.as_slice())?;
    let body = past.strip_suffix(b"\n")?;
    let mut state = known.state.clone();
    for line in body.split(|b| *b == b'\n') {
        if line.len() > crate::ledger::MAX_RECORD_BYTES {
            return None;
        }
        let record: Value = serde_json::from_slice(line).ok()?;
        if !state.reads(&record, line.len()) {
            return None;
        }
        state.take(&record);
    }
    Some(state)
}

/// Append records after a known tail, synced, and know the new tail: from the records themselves, checked as the
/// reader checks them, when the file grew by exactly what was written (else it is read again next time).
fn write_after(path: &std::path::Path, tail: Tail, records: Vec<Value>) -> io::Result<()> {
    let mut bytes = Vec::new();
    let mut sizes = Vec::with_capacity(records.len());
    for record in &records {
        let start = bytes.len();
        serde_json::to_writer(&mut bytes, record)?;
        sizes.push(bytes.len() - start);
        bytes.push(b'\n');
    }
    // Asked before a byte is written: the reader stops at a record too long for it, and reads nothing at all of a
    // ledger past its limit, so writing either would cost the person the turn that is already there.
    if sizes.iter().any(|size| *size > crate::ledger::MAX_RECORD_BYTES)
        || tail.len + bytes.len() as u64 > crate::ledger::MAX_LEDGER_BYTES
    {
        return Err(io::Error::other("The mission ledger is at its size limit."));
    }
    let written = std::fs::OpenOptions::new().append(true).open(path).and_then(|mut file| {
        file.write_all(&bytes)?;
        sync_ledger(&file, path)?;
        file.metadata()
    });
    let meta = match written {
        Ok(meta) => meta,
        Err(error) => {
            forget(&tail.key);
            return Err(error);
        }
    };
    let mut state = tail.state;
    let grew = meta.len() == tail.len + bytes.len() as u64;
    let kept = grew
        && records.iter().zip(&sizes).all(|(record, size)| {
            let reads = state.reads(record, *size);
            if reads {
                state.take(record);
            }
            reads
        });
    if kept {
        crate::desk_live::written(path, &state.header["metadata"], &records);
        let mut end = tail.end;
        end.extend_from_slice(&bytes);
        let known = Known { id: file_id(&meta), len: meta.len(), modified: meta.modified().ok(), end: last_bytes(&end), state };
        remember(tail.key, known);
    } else {
        forget(&tail.key);
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// A test's pause between reading the tail and appending, so two writers that were not one at a time would collide.
    static PAUSE_AFTER_TAIL: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub(crate) fn after_tail() {
    #[cfg(test)]
    {
        let pause = PAUSE_AFTER_TAIL.with(std::cell::Cell::get);
        if pause > 0 {
            counts::TAIL_PAUSES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        std::thread::sleep(std::time::Duration::from_millis(pause));
    }
}

/// What a test counts of the disk work a ledger costs (the 13 Dec sweep's O88, O72, O74): each pass over a whole
/// ledger (a read of every byte, or a parse of every line) and each sync, by the ledger's path. Counting only: what a
/// writer does is the same with it or without it.
pub mod counts {
    #[cfg(any(test, feature = "test-hooks"))]
    use std::collections::HashMap;
    use std::path::Path;
    #[cfg(any(test, feature = "test-hooks"))]
    use std::path::PathBuf;
    #[cfg(any(test, feature = "test-hooks"))]
    use std::sync::Mutex;

    #[cfg(any(test, feature = "test-hooks"))]
    static WHOLE: Mutex<Option<HashMap<PathBuf, u64>>> = Mutex::new(None);
    #[cfg(any(test, feature = "test-hooks"))]
    static SYNCS: Mutex<Option<HashMap<PathBuf, u64>>> = Mutex::new(None);
    /// Writers that have paused between reading a tail and appending (a test's `PAUSE_AFTER_TAIL`).
    #[cfg(test)]
    pub(crate) static TAIL_PAUSES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    #[cfg(any(test, feature = "test-hooks"))]
    fn bump(map: &Mutex<Option<HashMap<PathBuf, u64>>>, path: &Path) {
        *crate::invariants::lock(map).get_or_insert_with(HashMap::new).entry(path.to_path_buf()).or_default() += 1;
    }
    #[cfg(any(test, feature = "test-hooks"))]
    fn read(map: &Mutex<Option<HashMap<PathBuf, u64>>>, path: &Path) -> u64 {
        crate::invariants::lock(map).as_ref().and_then(|m| m.get(path).copied()).unwrap_or(0)
    }

    #[cfg(any(test, feature = "test-hooks"))]
    thread_local! {
        static IN_TURN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    /// While this thread holds a ledger's turn (O240 counts the git run inside one).
    pub(crate) struct Holding(());
    impl Holding {
        #[inline]
        pub(crate) fn begin() -> Self {
            #[cfg(any(test, feature = "test-hooks"))]
            IN_TURN.with(|n| n.set(n.get() + 1));
            Holding(())
        }
    }
    impl Drop for Holding {
        #[inline]
        fn drop(&mut self) {
            #[cfg(any(test, feature = "test-hooks"))]
            IN_TURN.with(|n| n.set(n.get() - 1));
        }
    }
    /// Whether this thread holds a ledger's turn now.
    pub fn in_ledger_turn() -> bool {
        #[cfg(any(test, feature = "test-hooks"))]
        return IN_TURN.with(|n| n.get() > 0);
        #[cfg(not(any(test, feature = "test-hooks")))]
        false
    }

    /// One pass over this whole ledger.
    #[inline]
    pub fn note_whole_read(_path: &Path) {
        #[cfg(any(test, feature = "test-hooks"))]
        bump(&WHOLE, _path);
    }
    /// One sync of this ledger to the drive.
    #[inline]
    pub fn note_sync(_path: &Path) {
        #[cfg(any(test, feature = "test-hooks"))]
        bump(&SYNCS, _path);
    }
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn whole_reads(path: &Path) -> u64 {
        read(&WHOLE, path)
    }
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn syncs(path: &Path) -> u64 {
        read(&SYNCS, path)
    }
}
/// `continuesFrom` of a follow-up turn, as `codex-mission.ts` writes it: checkpointEpoch 1 (a follow-up reconciles
/// nothing, so epoch 1 is the only one a reader could mean), reason `follow-up`, the resumed thread when there is one.
/// A stopped turn's checkpoint, appended to its own (native) ledger as mission-store's `createCheckpoint` appends it:
/// the next ledger sequence, the ledger's schema version, fsynced. The turn is not running, so no writer holds the file.
pub fn append_checkpoint(path: &std::path::Path, checkpoint: &Value) -> io::Result<()> {
    ledger_turn(path, || append_checkpoint_after_tail(path, checkpoint))
}

fn append_checkpoint_after_tail(path: &std::path::Path, checkpoint: &Value) -> io::Result<()> {
    let Some(tail) = known_tail(path)? else { return append_checkpoint_whole(path, checkpoint) };
    if checkpoint["resumeSafety"] == "unsafe" {
        return Err(io::Error::other("The ledger has a record its reader stops at, so nothing is written past it"));
    }
    let view = tail.state.view();
    let schema = view.first["schemaVersion"].as_u64().ok_or_else(|| io::Error::other("Ledger has no first record"))?;
    after_tail();
    let record = json!({"schemaVersion": schema, "recordType": "mission.checkpoint", "ledgerSequence": view.next_ledger, "occurredAt": checkpoint["createdAt"], "checkpoint": checkpoint});
    write_after(path, tail, vec![record])
}

/// A checkpoint after a ledger the reader stops short of the end of: read whole, as it always was, and refused.
fn append_checkpoint_whole(path: &std::path::Path, checkpoint: &Value) -> io::Result<()> {
    use std::io::Write;
    counts::note_whole_read(path);
    let text = std::fs::read_to_string(path)?;
    // mission-store's createCheckpoint: an already-broken ledger cannot be checkpointed durably. Recovery stops at the
    // first record it cannot read, so anything appended past that break would be written, fsynced and unreachable.
    // An `unsafe` verdict (the history read short of its end) is the caller's answer, and it is not written either.
    counts::note_whole_read(path);
    let read = crate::ledger::read_ledger(path)?;
    let broken = checkpoint["resumeSafety"] == "unsafe" || read.unreadable || !read.issues.is_empty();
    if broken {
        return Err(io::Error::other("The ledger has a record its reader stops at, so nothing is written past it"));
    }
    counts::note_whole_read(path);
    let records: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let schema = records.first().and_then(|r| r["schemaVersion"].as_u64()).ok_or_else(|| io::Error::other("Ledger has no first record"))?;
    let next = records.iter().filter_map(|r| r["ledgerSequence"].as_u64()).max().unwrap_or(0) + 1;
    after_tail();
    let record = json!({"schemaVersion": schema, "recordType": "mission.checkpoint", "ledgerSequence": next, "occurredAt": checkpoint["createdAt"], "checkpoint": checkpoint});
    let mut line = serde_json::to_vec(&record)?;
    line.push(b'\n');
    if !text.is_empty() && !text.ends_with('\n') {
        return Err(io::Error::other("Ledger does not end on a whole record"));
    }
    let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
    file.write_all(&line)?;
    sync_ledger(&file, path)
}

/// A line Locust adds to a turn that has ended (`index.ts` noteCarryOn / noteCheckFix): an `adapter.diagnostic` with
/// the next event and ledger sequence, appended to the turn's own native ledger.
pub fn append_events<F>(path: &std::path::Path, make_events: F) -> io::Result<()>
where
    F: FnOnce(&str, &str, &str, u64, &str) -> Vec<Value>,
{
    ledger_turn(path, || append_events_after_tail(path, make_events))
}

fn append_events_after_tail<F>(path: &std::path::Path, make_events: F) -> io::Result<()>
where
    F: FnOnce(&str, &str, &str, u64, &str) -> Vec<Value>,
{
    let Some(tail) = known_tail(path)? else { return append_events_whole(path, make_events) };
    let view = tail.state.view();
    after_tail();
    let Some(records) = event_records(&view, make_events)? else { return Ok(()) };
    write_after(path, tail, records)
}

/// Restored-folder plans bind the old marker check and new append to the
/// same ledger writer. A missing/unreadable tail is not proof of absence.
pub(crate) fn append_folder_move_once(path: &std::path::Path, mission: &str, run: &str,
    workspace: &str, plan: &str, message: &str) -> io::Result<()> {
    ledger_turn(path, || {
        // What the next press would find again is `InvalidData`: another conversation in its place, or one that does not
        // read. The rest may pass.
        let changed = || io::Error::new(io::ErrorKind::InvalidData, "The conversation changed.");
        if !std::fs::symlink_metadata(path)?.is_file() { return Err(changed()); }
        let held = crate::ledger::read_ledger(path)?;
        if held.unreadable || !held.issues.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "The conversation could not be read."));
        }
        let first = held.records.first().ok_or_else(|| io::Error::other("The conversation is missing."))?;
        let meta = &first["metadata"];
        if meta["missionId"] != mission || meta["runId"] != run || meta["workspaceId"] != workspace {
            return Err(changed());
        }
        let mut markers = held.records.iter().filter_map(|row| row.get("event"))
            .filter(|event| event["payload"]["code"] == "host.folder_moved"
                && event["payload"]["restorePlanId"] == plan);
        if let Some(marker) = markers.next() {
            if markers.next().is_some() || marker["missionId"] != mission || marker["runId"] != run
                || marker["payload"]["message"] != message {
                return Err(io::Error::other("The folder move receipt could not be confirmed."));
            }
            // A prior append could have reached the file but lost its
            // fsync receipt. Make the positive marker durable before the
            // plan advances its own receipt.
            let file = std::fs::OpenOptions::new().append(true).open(path)?;
            return sync_ledger(&file, path);
        }
        append_events_after_tail(path, |run, mission, adapter, sequence, at| vec![json!({
            "id": format!("{run}:folder:{sequence}"), "runId": run, "missionId": mission, "sequence": sequence,
            "type": "adapter.diagnostic", "occurredAt": at, "sourceAdapter": adapter,
            "payload": {"level": "info", "code": "host.folder_moved", "message": message,
                "restorePlanId": plan, "terminal": false, "evidence": {"redacted": true}}
        })])
    })
}

/// The records of `append_events`, checked as mission-store's appendEvents checks them; `None` when there are none.
fn event_records<F>(view: &TailView, make_events: F) -> io::Result<Option<Vec<Value>>>
where
    F: FnOnce(&str, &str, &str, u64, &str) -> Vec<Value>,
{
    let meta = view.meta();
    let next_seq = view.next_sequence();
    let mut ledger_seq = view.next_ledger;
    let at = now();
    let run = meta["runId"].as_str().unwrap_or_default();
    let mission = meta["missionId"].as_str().unwrap_or_default();
    let events = make_events(run, mission, view.adapter(), next_seq, &at);
    if events.is_empty() {
        return Ok(None);
    }
    // One event that is not this ledger's run would not read back as part of it: refuse the whole batch before any of
    // it is written (mission-store's appendEvents, a-long-answer-is-not-too-much-to-record).
    if let Some(stranger) = events.iter().position(|e| e["runId"] != run || e["missionId"] != mission) {
        return Err(io::Error::other(format!("Event {} of {} is not this mission's run (correlation), so none were written", stranger + 1, events.len())));
    }
    let mut expected_seq = next_seq;
    for e in &events {
        if e["sequence"].as_u64() != Some(expected_seq) {
            return Err(io::Error::other("Mission event sequence is invalid"));
        }
        expected_seq += 1;
    }
    let mission_runtime = meta["runtime"].as_str();
    if events.iter().any(|e| {
        let wrong_runtime = match (mission_runtime, e["sourceAdapter"].as_str()) {
            (Some(rt), Some(ad)) if !rt.is_empty() && !ad.is_empty() => rt != ad,
            _ => false,
        };
        let bad_delta = e["type"] == "message.delta"
            && (e["payload"].get("operation").is_some_and(|op| !matches!(op.as_str(), Some("append" | "replace")))
                || e["payload"].get("itemId").is_some_and(|id| !id.as_str().is_some_and(|s| !s.trim().is_empty() && s.encode_utf16().count() <= 512)));
        wrong_runtime || bad_delta
    }) {
        return Err(io::Error::other("Mission event is not readable by the ledger reader"));
    }
    let mut records = Vec::with_capacity(events.len());
    for event in events {
        records.push(json!({
            "schemaVersion": view.first["schemaVersion"],
            "recordType": "mission.event",
            "ledgerSequence": ledger_seq,
            "occurredAt": at,
            "event": event
        }));
        ledger_seq += 1;
    }
    Ok(Some(records))
}

/// `append_events` after a ledger the reader stops short of the end of: read whole, as it always was, and refused.
fn append_events_whole<F>(path: &std::path::Path, make_events: F) -> io::Result<()>
where
    F: FnOnce(&str, &str, &str, u64, &str) -> Vec<Value>,
{
    use std::io::Write;
    counts::note_whole_read(path);
    let text = std::fs::read_to_string(path)?;
    if !text.is_empty() && !text.ends_with('\n') {
        return Err(io::Error::other("Mission ledger is unavailable"));
    }
    counts::note_whole_read(path);
    let read = crate::ledger::read_ledger(path)?;
    if read.unreadable || !read.issues.is_empty() {
        return Err(io::Error::other("Mission ledger is unavailable"));
    }
    counts::note_whole_read(path);
    let records: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let view = TailView::of_lines(&records)?;
    after_tail();
    let Some(records) = event_records(&view, make_events)? else { return Ok(()) };
    let mut buf = Vec::new();
    for record in &records {
        serde_json::to_writer(&mut buf, record)?;
        buf.push(b'\n');
    }
    let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
    file.write_all(&buf)?;
    sync_ledger(&file, path)?;
    crate::desk_live::written(path, view.meta(), &records);
    Ok(())
}

pub fn append_note(path: &std::path::Path, code: &str, message: &str) -> io::Result<()> {
    append_note_with_level(path, "warning", code, message)
}

pub fn append_note_with_level(path: &std::path::Path, level: &str, code: &str, message: &str) -> io::Result<()> {
    ledger_turn(path, || append_note_with_level_after_tail(path, level, code, message))
}

fn append_note_with_level_after_tail(path: &std::path::Path, level: &str, code: &str, message: &str) -> io::Result<()> {
    let Some(tail) = known_tail(path)? else { return append_note_whole(path, level, code, message) };
    let view = tail.state.view();
    after_tail();
    let record = note_record(&view, level, code, message);
    write_after(path, tail, vec![record])
}

/// A note's record (`index.ts` noteCarryOn / noteCheckFix): the next event, on the last event's route.
fn note_record(view: &TailView, level: &str, code: &str, message: &str) -> Value {
    let meta = view.meta();
    let sequence = view.next_sequence();
    let at = now();
    let run = meta["runId"].as_str().unwrap_or_default();
    let kind_tag = match code {
        "host.check_fix" => "check-fix",
        "host.relay_ended" => "relay",
        crate::worktrees::CHECKPOINT_CODE => "checkpoint",
        _ => "carry-on",
    };
    let mut event = json!({"id": format!("{run}:{kind_tag}:{sequence}"), "runId": run, "missionId": meta["missionId"], "sequence": sequence,
        "occurredAt": at, "sourceAdapter": view.adapter()});
    let last = view.last_event.as_ref();
    if let Some(route) = last.and_then(|e| e.requested.as_ref()) {
        event["requestedRouteId"] = route.clone();
    }
    if let Some(route) = last.and_then(|e| e.resolved.as_ref()) {
        event["resolvedRouteId"] = route.clone();
    }
    event["type"] = json!("adapter.diagnostic");
    event["payload"] = json!({"level": level, "code": code, "message": message, "terminal": false, "evidence": {"redacted": true}});
    json!({"schemaVersion": view.first["schemaVersion"], "recordType": "mission.event", "ledgerSequence": view.next_ledger, "occurredAt": at, "event": event})
}

/// A note without a known tail uses the same checked whole-file view as the
/// other appenders. Never write after a prefix the reader has stopped at.
fn append_note_whole(path: &std::path::Path, level: &str, code: &str, message: &str) -> io::Result<()> {
    use std::io::Write;
    let view = checked_whole_tail_view(path, "Ledger does not end on a whole record")?;
    after_tail();
    let record = note_record(&view, level, code, message);
    let mut line = serde_json::to_vec(&record)?;
    line.push(b'\n');
    let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
    file.write_all(&line)?;
    sync_ledger(&file, path)?;
    crate::desk_live::written(path, view.meta(), std::iter::once(&record));
    Ok(())
}

/// mission-store's `requireText`: nonblank, at most `maximum` UTF-16 units, no NUL.
fn require_text(value: &Value, label: &str, maximum: usize) -> io::Result<()> {
    match value.as_str() {
        Some(s) if !s.trim().is_empty() && s.encode_utf16().count() <= maximum && !s.contains('\0') => Ok(()),
        _ => Err(io::Error::other(format!("{label} is invalid"))),
    }
}
/// mission-store's `requireTimestamp`: text of at most 128 that reads as a time.
fn require_timestamp(value: &Value, label: &str) -> io::Result<()> {
    require_text(value, label, 128)?;
    match chrono::DateTime::parse_from_rfc3339(value.as_str().unwrap_or_default()) {
        Ok(_) => Ok(()),
        Err(_) => Err(io::Error::other(format!("{label} is invalid"))),
    }
}
/// The most lines, and the longest line, a check result's record holds (mission-store's `MAX_EDIT_CHECK_LINES`,
/// `MAX_EDIT_CHECK_LINE_LENGTH`). The checker's own bound (`edit_check::MAX_NEW_LINES`, 30 by 300) is tighter.
pub const EDIT_CHECK_LINES: usize = 60;
pub const EDIT_CHECK_LINE: usize = 500;
pub(crate) fn utf16_cut(text: &str, limit: usize) -> String {
    let mut units = 0;
    text.chars().take_while(|c| { units += c.len_utf16(); units <= limit }).collect()
}
/// mission-store's `validateEditCheck`: the writer refuses what the reader would.
pub fn validate_edit_check(check: &Value) -> io::Result<()> {
    if !matches!(check["outcome"].as_str(), Some("passed" | "failed" | "timed-out" | "could-not-run")) {
        return Err(io::Error::other("Edit check outcome is invalid"));
    }
    require_text(&check["command"], "Edit check command", 500)?;
    let Some(lines) = check["newLines"].as_array().filter(|l| l.len() <= EDIT_CHECK_LINES) else {
        return Err(io::Error::other("Edit check lines are invalid"));
    };
    if !lines.iter().all(|l| l.as_str().is_some_and(|l| l.encode_utf16().count() <= EDIT_CHECK_LINE)) {
        return Err(io::Error::other("Edit check line is invalid"));
    }
    if !check["unchanged"].is_boolean() || !check["first"].is_boolean() {
        return Err(io::Error::other("Edit check flags are invalid"));
    }
    require_timestamp(&check["occurredAt"], "Edit check timestamp")
}
/// mission-store's `boundedEditCheck`: a check result cut to what the record holds, the first lines each at most a
/// line's worth, so the host never writes one the reader would refuse.
pub fn bounded_edit_check(check: &Value) -> Value {
    let lines: Vec<String> = check["newLines"].as_array().into_iter().flatten().take(EDIT_CHECK_LINES)
        .map(|l| utf16_cut(l.as_str().unwrap_or_default(), EDIT_CHECK_LINE)).collect();
    json!({
        "command": utf16_cut(check["command"].as_str().unwrap_or_default(), 500),
        "outcome": check["outcome"],
        "newLines": lines,
        "unchanged": check["unchanged"],
        "first": check["first"],
        "occurredAt": check["occurredAt"],
    })
}
/// mission-store's `validateApproval`: a card's answer the reader would refuse is never written.
pub fn validate_approval(approval: &Value) -> io::Result<()> {
    require_text(&approval["approvalId"], "Approval id", 200)?;
    if !matches!(approval["kind"].as_str(), Some("command" | "file-change" | "question" | "connector")) {
        return Err(io::Error::other("Approval kind is invalid"));
    }
    require_text(&approval["asked"], "Approval question", 2_000)?;
    if !matches!(approval["answer"].as_str(), Some("allowed" | "allowed-always" | "denied" | "answered")) {
        return Err(io::Error::other("Approval answer is invalid"));
    }
    if !matches!(approval["by"].as_str(), Some("card" | "card-saving-a-rule" | "saved-rule" | "earlier-always")) {
        return Err(io::Error::other("Approval answerer is invalid"));
    }
    if let Some(words) = approval.get("words")
        && !words.as_str().is_some_and(|w| w.encode_utf16().count() <= 1_000)
    {
        return Err(io::Error::other("Approval words are invalid"));
    }
    require_timestamp(&approval["askedAt"], "Approval asked timestamp")?;
    require_timestamp(&approval["occurredAt"], "Approval timestamp")
}

/// A post-edit check result, appended to its turn's native ledger as `mission-store`'s `appendEditCheck` appends it.
pub fn append_edit_check(path: &std::path::Path, check: &Value) -> io::Result<()> {
    ledger_turn(path, || append_edit_check_after_tail(path, check))
}

fn append_edit_check_after_tail(path: &std::path::Path, check: &Value) -> io::Result<()> {
    validate_edit_check(check)?;
    let (tail, view) = tail_or_whole(path, "Ledger does not end on a whole record")?;
    let schema = view.first["schemaVersion"].as_u64().ok_or_else(|| io::Error::other("Ledger has no schemaVersion"))?;
    if schema < 17 {
        return Err(io::Error::other("Mission ledger version cannot hold check results"));
    }
    after_tail();
    let record = json!({
        "schemaVersion": schema,
        "recordType": "mission.edit_check",
        "ledgerSequence": view.next_ledger,
        "occurredAt": check["occurredAt"],
        "check": check,
    });
    write_tail(path, tail, vec![record])
}

/// Electron's append hydrator (mission-store/index.ts:1728–1737) requires
/// a complete, readable ledger. Use the reader's exact validated records,
/// not a second parse which can skip an incomplete physical line.
fn checked_whole_tail_view(path: &std::path::Path, unwhole: &str) -> io::Result<TailView> {
    counts::note_whole_read(path);
    let read = crate::ledger::read_ledger(path)?;
    if read.issues.contains(&crate::ledger::Issue::TruncatedTail) {
        return Err(io::Error::other(unwhole.to_owned()));
    }
    if read.unreadable || !read.issues.is_empty() {
        return Err(io::Error::other("Mission ledger is unavailable"));
    }
    TailView::of_lines(&read.records)
}

/// A writer's view of a ledger, from the known tail or a checked whole read.
fn tail_or_whole(path: &std::path::Path, unwhole: &str) -> io::Result<(Option<Tail>, TailView)> {
    if let Some(tail) = known_tail(path)? {
        let view = tail.state.view();
        return Ok((Some(tail), view));
    }
    Ok((None, checked_whole_tail_view(path, unwhole)?))
}

/// Append records after what `tail_or_whole` saw, synced.
fn write_tail(path: &std::path::Path, tail: Option<Tail>, records: Vec<Value>) -> io::Result<()> {
    if let Some(tail) = tail {
        return write_after(path, tail, records);
    }
    let mut bytes = Vec::new();
    for record in &records {
        serde_json::to_writer(&mut bytes, record)?;
        bytes.push(b'\n');
    }
    let mut file = std::fs::OpenOptions::new().append(true).open(path)?;
    file.write_all(&bytes)?;
    sync_ledger(&file, path)
}

/// The longest argument the record keeps whole, in UTF-16 units (command-record.ts `MAX_ARGUMENT_LENGTH`).
pub const MAX_ARGUMENT_LENGTH: usize = 512;
/// The most arguments the record keeps (`MAX_ARGUMENTS`); the rest are counted.
pub const MAX_ARGUMENTS: usize = 64;

/// The command's arguments as the record keeps them (command-record.ts `recordableCommand`): the flags, which are the
/// point; never the prompt, whatever flag introduced it (compared whole after trimming, so a flag that merely contains
/// it stays); an overlong argument shortened with an ellipsis rather than dropped; and at most 64, the rest counted.
pub fn recordable_args(args: &[String], prompt: &str) -> Vec<String> {
    let trimmed = prompt.trim();
    let mut kept: Vec<String> = args
        .iter()
        .take(MAX_ARGUMENTS)
        .map(|argument| {
            if !trimmed.is_empty() && argument.trim() == trimmed {
                return "<prompt>".to_owned();
            }
            let units: Vec<u16> = argument.encode_utf16().collect();
            if units.len() <= MAX_ARGUMENT_LENGTH {
                argument.clone()
            } else {
                format!("{}…", String::from_utf16_lossy(&units[..MAX_ARGUMENT_LENGTH - 1]))
            }
        })
        .collect();
    if args.len() > MAX_ARGUMENTS {
        kept.push(format!("… {} more", args.len() - MAX_ARGUMENTS));
    }
    kept
}

pub struct Continuation {
    pub mission_id: String,
    pub thread: Option<String>,
}
pub struct LedgerWriter {
    file: std::sync::Arc<File>,
    #[cfg(windows)]
    _checked_parent: (Option<crate::store_windows::Chain>,Vec<crate::store_windows::Chain>),
    /// What was written and not yet synced (O72): text and progress wait for the flusher, at most `SYNC_WITHIN`.
    unsynced: std::sync::Arc<Unsynced>,
    pub path: PathBuf,
    pub mission: String,
    pub run: String,
    pub route: String,
    pub resolved_route: String,
    runtime: String,
    /// Next `event.sequence` (1-based). Approvals do not consume this.
    sequence: u64,
    /// Next `ledgerSequence` (created is 1; next record is 2).
    ledger_seq: u64,
    poisoned: bool,
    /// What the reader would know at the end of what this writer wrote, and its last bytes: handed on as the
    /// ledger's known tail when the writer lets go, so the turn's end appends without reading it whole (O74).
    /// `None` once a record was written that the reader would stop at.
    tail: Option<TailState>,
    tail_end: Vec<u8>,
    bytes: u64,
    /// A teammate's keys given to this run: their values are taken out of every record before it is written.
    keys: Vec<crate::teammate_keys::RunKey>,
    /// Streamed words that end like the start of a key: held until what follows shows whether it is one.
    unsure: Vec<(crate::runtime::Event, String)>,
    /// Called once, the first time the runtime is seen to begin (`began`): what waits on the run being live.
    on_began: Vec<Box<dyn FnOnce() + Send>>,
}

/// An event that says the runtime really began, not one that only reports why it could not (codex-mission.ts marks a
/// relayed message delivered on the run's start, antigravity-mission.ts on its first step; a diagnostic is neither).
pub fn began(kind: &str) -> bool {
    kind == "run.started" || kind.starts_with("step.") || kind.starts_with("tool.")
}

/// Electron's `schemaVersionWritten(runtime)`.
/// The part of mission-store's `parsedEvent` a native writer can get wrong: a message's operation is one the reader
/// knows (`append` or `replace`, never a word nobody defined), its `itemId` is nonblank, and a tool call's helper
/// (`parentItemId`, v22) names a row -- absent, or text of 1 to 512 characters, never empty, so a reader never has to
/// guess at one.
pub fn readable_event(event: &Value) -> bool {
    let payload = &event["payload"];
    match event["type"].as_str().unwrap_or("") {
        "message.delta" => {
            matches!(payload["operation"].as_str(), Some("append" | "replace"))
                && payload
                    .get("itemId")
                    .is_none_or(|id| id.as_str().is_some_and(|s| !s.trim().is_empty() && s.encode_utf16().count() <= 512))
        }
        "tool.started" | "tool.completed" | "tool.failed" => match payload.get("parentItemId") {
            None => true,
            Some(parent) => parent.as_str().is_some_and(|p| !p.trim().is_empty() && p.encode_utf16().count() <= 512),
        },
        _ => true,
    }
}

/// Append a `mission.host_failure` record to a ledger (`mission-store` `appendHostFailure`).
pub fn append_host_failure(path: &std::path::Path, code: &str, message: &str, occurred_at: &str) -> io::Result<()> {
    if code != "runtime-start-failed" && code != "runtime-transport-failed" {
        return Err(io::Error::other("Host failure code is invalid"));
    }
    require_text(&json!(message), "Host failure message", 1_024)?;
    require_timestamp(&json!(occurred_at), "Host failure timestamp")?;
    ledger_turn(path, || append_host_failure_after_tail(path, code, message, occurred_at))
}

fn append_host_failure_after_tail(path: &std::path::Path, code: &str, message: &str, occurred_at: &str) -> io::Result<()> {
    let (tail, view) = tail_or_whole(path, "Mission ledger is unavailable")?;
    let schema = view.first["schemaVersion"].as_u64().ok_or_else(|| io::Error::other("Ledger has no schemaVersion"))?;
    after_tail();
    let record = json!({
        "schemaVersion": schema,
        "recordType": "mission.host_failure",
        "ledgerSequence": view.next_ledger,
        "occurredAt": occurred_at,
        "failure": {
            "code": code,
            "message": message,
            "occurredAt": occurred_at,
        }
    });
    write_tail(path, tail, vec![record])
}

pub fn schema_written(runtime: &str) -> u64 {
    if runtime == "apple" { 28 } else { 27 }
}

impl LedgerWriter {
    /// The record version this run writes, as Electron's `schemaVersionWritten`: 28 for an Apple Intelligence run,
    /// whose records a reader before 28 cannot know, and 27 for every other run, so older readers keep reading them.
    fn schema(&self) -> u64 {
        schema_written(&self.runtime)
    }

    /// Run `then` once, when this run's runtime first begins; never when it is refused before it does.
    pub fn when_began(&mut self, then: Box<dyn FnOnce() + Send>) {
        self.on_began.push(then);
    }
    /// Take these keys' values out of everything this writer writes from now on (teammate_keys, scrubKeyValues).
    pub fn take_out(&mut self, keys: Vec<crate::teammate_keys::RunKey>) {
        self.keys = keys;
    }
    pub fn create(
        store: &Store,
        id: &str,
        prompt: &str,
        model: &str,
        executable: &str,
    ) -> io::Result<Self> {
        Self::create_continuing(store, id, prompt, model, executable, None)
    }
    pub fn create_continuing(
        store: &Store,
        id: &str,
        prompt: &str,
        model: &str,
        executable: &str,
        continues: Option<&Continuation>,
    ) -> io::Result<Self> {
        Self::create_runtime(
            store,
            id,
            prompt,
            model,
            executable,
            "codex",
            &["app-server".into()],
            continues,
        )
    }
    /// New mission for any runtime (`codex`, `claude`, …). Args are the CLI argv after the executable.
    pub fn create_runtime(
        store: &Store,
        id: &str,
        prompt: &str,
        model: &str,
        executable: &str,
        runtime: &str,
        args: &[String],
        continues: Option<&Continuation>,
    ) -> io::Result<Self> {
        Self::create_runtime_with(store, id, prompt, model, executable, runtime, args, continues, &Value::Null)
    }

    /// Record the host's actual command, not the window's folder or a reconstructed argument list.
    /// Electron's command-record.ts:43–64 keeps cwd alongside the executable and bounded, redacted args.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_for_command(
        store: &Store,
        id: &str,
        prompt: &str,
        model: &str,
        runtime: &str,
        command: &std::process::Command,
        continues: Option<&Continuation>,
        extra: &Value,
    ) -> io::Result<Self> {
        Self::create_for_command_bounded(store,id,prompt,model,runtime,command,continues,extra,false)
    }

    /// Long generated panel prompts have their own private admission. The
    /// ordinary writer's limit remains the same even with forged metadata.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_for_panel_command(
        store: &Store, id: &str, prompt: &str, model: &str, runtime: &str,
        command: &std::process::Command, continues: Option<&Continuation>, extra: &Value,
    ) -> io::Result<Self> {
        if !crate::panel_runs::is_hidden(extra["startedBy"]["kind"].as_str()) || continues.is_some() {
            return Err(io::Error::other("Invalid hidden panel admission"));
        }
        Self::create_for_command_bounded(store,id,prompt,model,runtime,command,continues,extra,true)
    }

    #[allow(clippy::too_many_arguments)]
    fn create_for_command_bounded(
        store: &Store, id: &str, prompt: &str, model: &str, runtime: &str,
        command: &std::process::Command, continues: Option<&Continuation>, extra: &Value,
        panel: bool,
    ) -> io::Result<Self> {
        let cwd = match command.get_current_dir() {
            Some(folder) => folder.to_owned(),
            None => std::env::current_dir()?,
        };
        let mut metadata = extra.as_object().cloned().unwrap_or_default();
        metadata.insert("cwd".into(), json!(cwd.to_string_lossy()));
        let args: Vec<String> = command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect();
        Self::create_runtime_bounded(store, id, prompt, model, &command.get_program().to_string_lossy(), runtime, &args, continues, &Value::Object(metadata), panel)
    }

    /// `create_runtime`, with more of the turn recorded in its `mission.created` metadata: `extra`'s keys (the mode and
    /// sandbox it really runs in, who started it) laid over the defaults, and `cwd` put inside `command`, as Electron's
    /// host records where a turn stood.
    #[allow(clippy::too_many_arguments)]
    pub fn create_runtime_with(
        store: &Store,
        id: &str,
        prompt: &str,
        model: &str,
        executable: &str,
        runtime: &str,
        args: &[String],
        continues: Option<&Continuation>,
        extra: &Value,
    ) -> io::Result<Self> {
        Self::create_runtime_bounded(store,id,prompt,model,executable,runtime,args,continues,extra,false)
    }

    #[allow(clippy::too_many_arguments)]
    fn create_runtime_bounded(
        store: &Store, id: &str, prompt: &str, model: &str, executable: &str,
        runtime: &str, args: &[String], continues: Option<&Continuation>, extra: &Value,
        panel: bool,
    ) -> io::Result<Self> {
        let limit = if panel { crate::native::MAX_PANEL_PROMPT_LENGTH } else { crate::native::MAX_PROMPT_LENGTH };
        if prompt.trim().is_empty() || prompt.contains('\0') || prompt.encode_utf16().count() > limit
        {
            return Err(io::Error::other("Prompt must be nonempty text without NUL"));
        }
        if model.is_empty() || model.len() > 250 || model.contains('\0') {
            return Err(io::Error::other("Invalid model ID"));
        }
        if !matches!(
            runtime,
            "codex"
                | "claude"
                | "gemini"
                | "acp"
                | "opencode"
                | "kilo"
                | "cursor"
                | "copilot"
                | "antigravity"
                | "muse"
                | "apple"
        ) {
            return Err(io::Error::other("Unsupported runtime"));
        }
        // Validated before anything is created: a bad link leaves no empty ledger.
        if let Some(c) = continues {
            let safe = |v: &str| {
                !v.is_empty()
                    && v.len() <= 128
                    && v.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            };
            if !safe(&c.mission_id)
                || c.thread
                    .as_deref()
                    .is_some_and(|t| t.is_empty() || t.len() > 2048)
            {
                return Err(io::Error::other("Invalid continuation"));
            }
        }
        let route = format!("{runtime}:{model}");
        let resolved_route = extra
            .get("resolvedRouteId")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{route}-account:default"));
        let run = format!("run_{id}");
        let at = now();
        let continuation = continues.map(|c| {
            let mut link =
                json!({"missionId":c.mission_id,"checkpointEpoch":1,"reason":"follow-up"});
            if let Some(thread) = &c.thread {
                link["runtimeThreadId"] = json!(thread);
            }
            link
        });
        let mut record = json!({"schemaVersion":schema_written(runtime),"recordType":"mission.created","ledgerSequence":1,"occurredAt":at,"metadata":{
            "missionId":id,"runId":run,"prompt":prompt,"runtime":runtime,"model":model,
            "requestedRouteId":route,"resolvedRouteId":resolved_route,"cliVersion":null,"workspaceId":"native",
            "sandbox":"read-only","mode":"ask","executionPolicyVersion":1,"createdAt":at,
            "command":{"executablePath":executable,"args":recordable_args(args, prompt)}
        }});
        if let Some(link) = continuation {
            record["metadata"]["continuesFrom"] = link;
        }
        if let Some(fields) = extra.as_object() {
            for (key, value) in fields {
                if key == "cwd" {
                    record["metadata"]["command"]["cwd"] = value.clone();
                } else {
                    record["metadata"][key] = value.clone();
                }
            }
        }
        crate::ledger::validate_metadata_fields(&record["metadata"]).map_err(io::Error::other)?;
        let path = store.write_path(id)?;
        // The directory is created and walked without following any symlink (`Store::create_new_file_in`), so the
        // ancestor race closes: no file is ever created through a swapped component.
        let file = open_checked(store, &path)?;
        #[cfg(windows)]
        let (file,parent,protected)=file.into_parts();
        let mut writer = Self {
            file: std::sync::Arc::new(file),
            #[cfg(windows)]
            _checked_parent:(parent,protected),
            unsynced: std::sync::Arc::default(),
            path,
            mission: id.into(),
            run,
            route,
            resolved_route,
            runtime: runtime.into(),
            sequence: 0,
            ledger_seq: 2,
            poisoned: false,
            tail: None,
            tail_end: Vec::new(),
            bytes: 0,
            keys: Vec::new(),
            unsure: Vec::new(),
            on_began: Vec::new(),
        };
        writer.line(record)?;
        if let Ok(dir) = File::open(
            writer
                .path
                .parent()
                .ok_or_else(|| io::Error::other("Ledger path has no parent directory"))?,
        ) {
            let _ = dir.sync_all();
        }
        Ok(writer)
    }
    /// The writer of a turn that has not ended, from where its record stands: a turn that went on elsewhere while
    /// Locust was closed. Refused when it ended, or does not read whole.
    pub(crate) fn reopen(store: &Store, id: &str) -> io::Result<Self> {
        let path = store.write_path(id)?;
        let unavailable = || io::Error::other("Mission ledger is unavailable");
        if !std::fs::symlink_metadata(&path)?.is_file() { return Err(unavailable()); }
        ledger_turn(&path, || {
            let tail = known_tail(&path)?.ok_or_else(unavailable)?;
            if tail.state.run_end.is_some() { return Err(io::Error::other("That turn has ended.")); }
            let file = std::fs::OpenOptions::new().append(true).open(&path)?;
            store.check_open_file(&file)?;
            let meta = &tail.state.header["metadata"];
            let text = |key: &str| meta[key].as_str().map(str::to_owned).ok_or_else(unavailable);
            let view = tail.state.view();
            Ok(Self {
                #[cfg(windows)]
                _checked_parent: (None, Vec::new()),
                unsynced: std::sync::Arc::default(),
                mission: id.into(),
                run: text("runId")?,
                route: text("requestedRouteId")?,
                resolved_route: text("resolvedRouteId")?,
                runtime: text("runtime")?,
                sequence: view.next_sequence() - 1,
                ledger_seq: view.next_ledger,
                poisoned: false,
                bytes: tail.len,
                tail_end: tail.end,
                keys: Vec::new(),
                unsure: Vec::new(),
                on_began: Vec::new(),
                file: std::sync::Arc::new(file),
                tail: Some(tail.state),
                path: path.clone(),
            })
        })
    }
    fn line(&mut self, value: Value) -> io::Result<()> {
        self.lines(vec![value])
    }
    /// Records in one write (a streamed batch, long_answer_batch.rs); each keeps the one-record limit. Synced before
    /// it returns when any of them is one a turn cannot lose (`must_sync`); otherwise within `SYNC_WITHIN`.
    fn lines(&mut self, values: Vec<Value>) -> io::Result<()> {
        if self.poisoned {
            return Err(io::Error::other(
                // mission-store's words for a ledger it will not extend.
                "Mission ledger is unavailable",
            ));
        }
        let durable = values.iter().any(must_sync);
        let first = self.bytes == 0;
        let mut kept = Vec::new();
        let mut bytes = Vec::new();
        for value in values {
            let value = if self.keys.is_empty() { value } else { crate::teammate_keys::scrub_key_values(&value, &self.keys) };
            let mut one = serde_json::to_vec(&value)?;
            one.push(b'\n');
            if one.len() > 512 * 1024 || self.bytes + (bytes.len() + one.len()) as u64 > 64 * 1024 * 1024 {
                return Err(io::Error::other(
                    "Ledger exceeds Electron's record/file safety limit",
                ));
            }
            if first || self.tail.is_some() {
                kept.push((value, one.len() - 1));
            }
            bytes.extend(one);
        }
        if self.file.metadata()?.len() != self.bytes {
            self.poisoned = true;
            return Err(io::Error::other("Mission ledger changed outside the active writer"));
        }
        let result = (&*self.file).write_all(&bytes).and_then(|()| {
            if durable {
                self.sync_now()
            } else {
                self.unsynced.written.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                sync_later(&self.file, &self.path, &self.unsynced);
                Ok(())
            }
        });
        if result.is_err() {
            self.poisoned = true;
        }
        if result.is_ok() {
            self.bytes += bytes.len() as u64;
            self.follow_tail(first, kept, &bytes);
        }
        result
    }
    /// Carry the reader's view of the ledger past records just written: the header starts it, and every record after
    /// must be one the reader keeps next, or the tail is no longer known.
    fn follow_tail(&mut self, mut first: bool, kept: Vec<(Value, usize)>, bytes: &[u8]) {
        for (value, size) in kept {
            self.tail = match self.tail.take() {
                None if first => TailState::of_header(&value),
                Some(mut state) if state.reads(&value, size) => {
                    state.take(&value);
                    // Only normal post-write records, after scrub_key_values
                    // and the same reader check; never the provider's raw line.
                    crate::desk_live::written(&self.path, &state.header["metadata"], std::iter::once(&value));
                    Some(state)
                }
                _ => None,
            };
            first = false;
        }
        if self.tail.is_some() {
            self.tail_end.extend_from_slice(bytes);
            let over = self.tail_end.len().saturating_sub(KNOWN_END);
            self.tail_end.drain(..over);
        } else {
            self.tail_end = Vec::new();
        }
    }
    /// Sync what this writer has written: whatever waited goes to the drive with it.
    fn sync_now(&self) -> io::Result<()> {
        let written = self.unsynced.written.load(std::sync::atomic::Ordering::SeqCst);
        sync_ledger(&self.file, &self.path)?;
        self.unsynced.synced.fetch_max(written, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }
    /// The events with a key's value taken out of streamed words too: it arrives in pieces, and no piece holds it whole.
    /// Words that could be the start of one wait for the next piece; anything else that happens lets them go.
    fn with_whole_keys(&mut self, events: &[crate::runtime::Event]) -> Vec<crate::runtime::Event> {
        let mut out = Vec::new();
        for one in events {
            let words = (one.kind == "message.delta" && one.payload["operation"] == "append").then(|| one.payload["text"].as_str()).flatten();
            let Some(words) = words else {
                out.extend(self.let_go_of_unsure());
                out.push(one.clone());
                continue;
            };
            let same = |held: &crate::runtime::Event| held.payload["itemId"] == one.payload["itemId"];
            let before = self.unsure.iter().position(|(held, _)| same(held)).map(|at| self.unsure.remove(at).1).unwrap_or_default();
            let mut words = crate::teammate_keys::without_key_values(&format!("{before}{words}"), &self.keys);
            if one.payload["final"] != true {
                let held = words.split_off(words.len() - crate::teammate_keys::could_become_a_key(&words, &self.keys));
                if !held.is_empty() {
                    self.unsure.push((one.clone(), held));
                }
            }
            if !words.is_empty() || one.payload["final"] == true {
                let mut one = one.clone();
                one.payload["text"] = json!(words);
                out.push(one);
            }
        }
        out
    }
    fn let_go_of_unsure(&mut self) -> Vec<crate::runtime::Event> {
        std::mem::take(&mut self.unsure).into_iter().map(|(mut event, held)| {
            event.payload["text"] = json!(held);
            event
        }).collect()
    }
    pub fn append(
        &mut self,
        kind: &str,
        payload: Value,
        thread: Option<&str>,
    ) -> io::Result<Value> {
        if !self.unsure.is_empty() {
            let held = self.let_go_of_unsure();
            self.write_all(&held)?;
        }
        let seq = self.sequence + 1;
        let ledger = self.ledger_seq;
        let at = now();
        let mut event = json!({"id":format!("{}:app:{seq}",self.run),"runId":self.run,"missionId":self.mission,
            "sequence":seq,"occurredAt":at,"sourceAdapter":self.runtime,"requestedRouteId":self.route,"resolvedRouteId":self.resolved_route});
        if let Some(thread) = thread {
            event["runtimeThreadId"] = json!(thread);
        }
        event["type"] = json!(kind);
        event["payload"] = payload;
        // Kept shortened rather than a record too large to write (mission-store fitEventToLedger).
        let event = crate::ledger_fit::fit_event(event);
        // Writer strictness is defined by the reader (mission-store appendEvents): a record recovery would stop at is
        // never written, or every later record of the mission would be lost with it.
        if !readable_event(&event) {
            return Err(io::Error::other("Mission event is not readable by the ledger reader"));
        }
        self.line(json!({"schemaVersion":self.schema(),"recordType":"mission.event","ledgerSequence":ledger,"occurredAt":at,"event":event}))?;
        self.sequence = seq;
        self.ledger_seq = ledger + 1;
        if began(kind) {
            for then in std::mem::take(&mut self.on_began) {
                then();
            }
        }
        Ok(event)
    }
    /// A streamed batch (mission-store `appendEvents`): each event its own record, as `append` makes it, and all of
    /// them in one write and one sync, so the batch is on disk whole before anything shows it.
    pub fn append_all(&mut self, events: &[crate::runtime::Event]) -> io::Result<Vec<Value>> {
        if self.keys.is_empty() {
            return self.write_all(events);
        }
        let events = self.with_whole_keys(events);
        if events.is_empty() { Ok(Vec::new()) } else { self.write_all(&events) }
    }
    fn write_all(&mut self, events: &[crate::runtime::Event]) -> io::Result<Vec<Value>> {
        let (first_seq, first_ledger) = (self.sequence, self.ledger_seq);
        let mut written = Vec::new();
        let mut records = Vec::new();
        for (i, one) in events.iter().enumerate() {
            let (seq, ledger, at) = (first_seq + 1 + i as u64, first_ledger + i as u64, now());
            let mut event = json!({"id":format!("{}:app:{seq}",self.run),"runId":self.run,"missionId":self.mission,
                "sequence":seq,"occurredAt":at,"sourceAdapter":self.runtime,"requestedRouteId":self.route,"resolvedRouteId":self.resolved_route});
            if let Some(thread) = &one.thread {
                event["runtimeThreadId"] = json!(thread);
            }
            event["type"] = json!(one.kind);
            event["payload"] = one.payload.clone();
            let event = crate::ledger_fit::fit_event(event);
            if !readable_event(&event) {
                return Err(io::Error::other("Mission event is not readable by the ledger reader"));
            }
            records.push(json!({"schemaVersion":self.schema(),"recordType":"mission.event","ledgerSequence":ledger,"occurredAt":at,"event":event}));
            written.push(event);
        }
        self.lines(records)?;
        self.sequence = first_seq + events.len() as u64;
        self.ledger_seq = first_ledger + events.len() as u64;
        if events.iter().any(|e| began(&e.kind)) {
            for then in std::mem::take(&mut self.on_began) {
                then();
            }
        }
        Ok(written)
    }
    /// `mission-store` appendApproval: a card the person answered (schema ≥ 20).
    pub fn append_approval(&mut self, approval: &Value) -> io::Result<()> {
        validate_approval(approval)?;
        let ledger = self.ledger_seq;
        let at = approval["occurredAt"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(now);
        self.line(json!({
            "schemaVersion": self.schema(),
            "recordType": "mission.approval",
            "ledgerSequence": ledger,
            "occurredAt": at,
            "approval": approval,
        }))?;
        self.ledger_seq = ledger + 1;
        Ok(())
    }

    pub fn write_peer_link(
        &mut self,
        direction: &str,
        message_id: &str,
        peer_teammate_id: &str,
        occurred_at: &str,
    ) -> io::Result<()> {
        let ledger = self.ledger_seq;
        self.line(json!({
            "schemaVersion": self.schema(),
            "recordType": "mission.peer",
            "ledgerSequence": ledger,
            "occurredAt": occurred_at,
            "link": {
                "direction": direction,
                "messageId": message_id,
                "peerTeammateId": peer_teammate_id,
                "occurredAt": occurred_at,
            }
        }))?;
        self.ledger_seq = ledger + 1;
        Ok(())
    }
}

/// A writer letting go of its ledger syncs what waited, so nothing it wrote is left for the flusher alone.
impl Drop for LedgerWriter {
    fn drop(&mut self) {
        if self.unsynced.waits() && !self.poisoned {
            let _ = self.sync_now();
        }
        // The ledger's tail, for whoever appends next: known only when the file is exactly what this writer wrote.
        if !self.poisoned
            && let Some(state) = self.tail.take()
            && let Ok(meta) = self.file.metadata()
            && meta.len() == self.bytes
        {
            let end = std::mem::take(&mut self.tail_end);
            remember(ledger_key(&self.path), Known { id: file_id(&meta), len: meta.len(), modified: meta.modified().ok(), end, state });
        }
    }
}

/// How long a running turn's text and ordinary progress may stay unsynced (the 13 Dec sweep's O72).
pub const SYNC_WITHIN: std::time::Duration = std::time::Duration::from_secs(1);

/// The events a running turn writes many of, that may wait up to `SYNC_WITHIN` to reach the drive: streamed text and
/// thinking (`message.delta`), tool and step rows, and the plan as it changes. Everything else -- the header, an ending,
/// an answered card, a receipt or note, a peer link, a limit, the run's start -- is synced before its write returns.
const MAY_WAIT: [&str; 8] =
    ["message.delta", "tool.started", "tool.completed", "tool.failed", "step.started", "step.completed", "step.failed", "plan.updated"];

/// Whether a record is synced before the write that holds it returns.
pub fn must_sync(record: &Value) -> bool {
    record["recordType"] != "mission.event" || !record["event"]["type"].as_str().is_some_and(|kind| MAY_WAIT.contains(&kind))
}

/// A writer's writes not yet synced: `written` counts writes that waited, `synced` how many of them a sync covered.
#[derive(Default)]
struct Unsynced {
    written: std::sync::atomic::AtomicU64,
    synced: std::sync::atomic::AtomicU64,
    queued: std::sync::atomic::AtomicBool,
    /// Syncs that failed one after another.
    failed: std::sync::atomic::AtomicU32,
}

/// Failed syncs in a row after which a ledger is left until its next write asks again: about half a minute.
const SYNC_TRIES: u32 = 30;

impl Unsynced {
    /// Sync everything written before now, and say whether the ledger is to be looked at again in `SYNC_WITHIN`.
    fn sync(&self, file: &File, path: &std::path::Path) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        // Let a write after this point queue itself again, then sync everything written before it.
        self.queued.store(false, SeqCst);
        let written = self.written.load(SeqCst);
        if written > self.synced.load(SeqCst) {
            match sync_ledger(file, path) {
                Ok(()) => {
                    self.synced.fetch_max(written, SeqCst);
                    self.failed.store(0, SeqCst);
                }
                Err(error) => {
                    self.failed.fetch_add(1, SeqCst);
                    eprintln!("A turn's record was not synced to the drive: {error}");
                }
            }
        }
        // A write that landed while it synced, and found it still queued, waits for the next round.
        self.waits() && self.failed.load(SeqCst) < SYNC_TRIES
    }
    fn waits(&self) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.written.load(SeqCst) > self.synced.load(SeqCst)
    }
}

type Waiting = (std::time::Instant, std::sync::Arc<File>, PathBuf, std::sync::Arc<Unsynced>);

/// The one thread that syncs what waited, each ledger `SYNC_WITHIN` after it first waited.
struct Flusher {
    due: std::sync::Mutex<Vec<Waiting>>,
    wake: std::sync::Condvar,
}

static FLUSHER: std::sync::LazyLock<Option<&'static Flusher>> = std::sync::LazyLock::new(|| {
    let flusher: &'static Flusher = Box::leak(Box::new(Flusher { due: std::sync::Mutex::default(), wake: std::sync::Condvar::new() }));
    std::thread::Builder::new().name("ledger-sync".into()).spawn(move || flusher.run()).ok().map(|_| flusher)
});

/// Have the flusher sync this ledger within `SYNC_WITHIN`, unless it already will. With no flusher, sync now.
fn sync_later(file: &std::sync::Arc<File>, path: &std::path::Path, unsynced: &std::sync::Arc<Unsynced>) {
    use std::sync::atomic::Ordering::SeqCst;
    if unsynced.queued.compare_exchange(false, true, SeqCst, SeqCst).is_err() {
        return;
    }
    match *FLUSHER {
        Some(flusher) => {
            let at = std::time::Instant::now() + SYNC_WITHIN;
            crate::invariants::lock(&flusher.due).push((at, file.clone(), path.to_path_buf(), unsynced.clone()));
            flusher.wake.notify_all();
        }
        None => {
            unsynced.queued.store(false, SeqCst);
            let written = unsynced.written.load(SeqCst);
            if sync_ledger(file, path).is_ok() {
                unsynced.synced.fetch_max(written, SeqCst);
            }
        }
    }
}

impl Flusher {
    fn run(&'static self) {
        let mut due = crate::invariants::lock(&self.due);
        loop {
            let now = std::time::Instant::now();
            let (ready, later): (Vec<Waiting>, Vec<Waiting>) = std::mem::take(&mut *due).into_iter().partition(|w| w.0 <= now);
            *due = later;
            if ready.is_empty() {
                due = match due.iter().map(|w| w.0).min() {
                    Some(next) => self.wake.wait_timeout(due, next - now).unwrap_or_else(std::sync::PoisonError::into_inner).0,
                    None => self.wake.wait(due).unwrap_or_else(std::sync::PoisonError::into_inner),
                };
                continue;
            }
            drop(due);
            for (_, file, path, unsynced) in ready {
                if unsynced.sync(&file, &path) {
                    sync_later(&file, &path, &unsynced);
                }
            }
            due = crate::invariants::lock(&self.due);
        }
    }
}

/// Append `mission.peer` link records to a finished turn's ledger (`peer-exchange.ts` / `mission-store`).
pub fn append_peer_links(path: &std::path::Path, links: &[(&str, &str, &str, &str)]) -> io::Result<()> {
    ledger_turn(path, || append_peer_links_after_tail(path, links))
}

fn append_peer_links_after_tail(path: &std::path::Path, links: &[(&str, &str, &str, &str)]) -> io::Result<()> {
    if links.is_empty() {
        return Ok(());
    }
    // mission-store's validatePeerLink, before the file is read.
    for (direction, message_id, peer_teammate_id, occurred_at) in links {
        if *direction != "received" && *direction != "posted" {
            return Err(io::Error::other("Peer link direction is invalid"));
        }
        if !crate::trash::is_safe_id(message_id) {
            return Err(io::Error::other("messageId is invalid"));
        }
        if !crate::trash::is_safe_id(peer_teammate_id) {
            return Err(io::Error::other("peerTeammateId is invalid"));
        }
        require_timestamp(&json!(occurred_at), "Peer link timestamp")?;
    }
    let (tail, view) = tail_or_whole(path, "Ledger does not end on a whole record")?;
    let schema = view.first["schemaVersion"].as_u64().unwrap_or(27);
    if schema < 5 {
        // The file's version is fixed by its header: a pre-v5 mission cannot take a record its own readers stop at.
        return Err(io::Error::other("Mission ledger version cannot hold peer links"));
    }
    after_tail();
    let records = links
        .iter()
        .zip(view.next_ledger..)
        .map(|((direction, message_id, peer_teammate_id, occurred_at), ledger_seq)| {
            json!({
                "schemaVersion": schema,
                "recordType": "mission.peer",
                "ledgerSequence": ledger_seq,
                "occurredAt": occurred_at,
                "link": {
                    "direction": direction,
                    "messageId": message_id,
                    "peerTeammateId": peer_teammate_id,
                    "occurredAt": occurred_at,
                }
            })
        })
        .collect();
    write_tail(path, tail, records)
}

// Keep opening and descriptor validation together: no ledger byte precedes this check. The file is created by
// `openat` relative to a directory descriptor walked without following symlinks, so nothing is created through a
// swapped path component; `check_open_file` then confirms the descriptor's own location (defence in depth).
#[cfg(not(windows))]
fn open_checked(store: &Store, path: &std::path::Path) -> io::Result<File> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return Err(io::Error::other("Invalid ledger path"));
    };
    let file = store.create_new_file_in(dir, name)?;
    store.check_open_file(&file)?;
    Ok(file)
}
#[cfg(windows)]
fn open_checked(store:&Store,path:&std::path::Path)->io::Result<crate::store_windows::Held>{
    let dir=path.parent().ok_or_else(||io::Error::other("Invalid ledger path"))?;
    let name=path.file_name().and_then(|s|s.to_str()).ok_or_else(||io::Error::other("Invalid ledger name"))?;
    let file=crate::store_windows::create(store,dir,name,false)?;
    store.check_open_file(&file)?;
    Ok(file)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    fn temp(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("locust-open-{tag}-{}", std::process::id()))
    }
    // Electron's record and file limits: one record over 512 KB, or a ledger that would pass 64 MB, is refused in its words.
    #[test]
    fn a_record_or_a_ledger_past_electrons_limits_is_refused_in_their_words() {
        let temp = temp("limits");
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(temp.join("native")).unwrap();
        std::fs::create_dir_all(temp.join("electron")).unwrap();
        let store = Store::new(temp.join("native"), temp.join("electron")).unwrap();
        let mut w = LedgerWriter::create_runtime_with(&store, "mission_limits", "p", "account-default", "codex", "codex", &[], None, &Value::Null).unwrap();
        let big = json!({"note": "x".repeat(600 * 1024)});
        let err = w.lines(vec![big]).unwrap_err();
        assert!(err.to_string().contains("record/file safety limit"), "{err}");
        let full = w.bytes;
        w.bytes = 64 * 1024 * 1024 - 10;
        let err = w.lines(vec![json!({"note": "a little more"})]).unwrap_err();
        assert!(err.to_string().contains("record/file safety limit"), "{err}");
        w.bytes = full;
        let _ = std::fs::remove_dir_all(&temp);
    }
    #[test]
    fn swapped_ancestor_is_refused_and_nothing_is_created_in_electrons_folder() {
        let temp = temp("race");
        let _ = std::fs::remove_dir_all(&temp);
        let native = temp.join("native");
        let electron = temp.join("electron");
        std::fs::create_dir_all(native.join("mission-ledger")).unwrap();
        std::fs::create_dir_all(electron.join("mission-ledger")).unwrap();
        let store = Store::new(native.clone(), electron.clone()).unwrap();
        // The path was checked while it was good ...
        let checked = store.write_path("race").unwrap();
        // ... then an ancestor is swapped for a symlink into Electron's folder.
        std::fs::rename(&native, temp.join("old-native")).unwrap();
        std::os::unix::fs::symlink(&electron, &native).unwrap();
        let error = open_checked(&store, &checked).unwrap_err().to_string();
        assert!(
            error.contains("nothing was created") || error.contains("Refusing"),
            "{error}"
        );
        let leaked = electron.join("mission-ledger/race.jsonl");
        assert!(
            !leaked.exists(),
            "nothing may be created inside Electron's folder"
        );
        assert_eq!(
            std::fs::read_dir(electron.join("mission-ledger"))
                .unwrap()
                .count(),
            0
        );
        std::fs::remove_dir_all(temp).unwrap();
    }
    #[test]
    fn a_symlink_in_the_final_directory_or_the_file_name_is_refused_and_creates_nothing() {
        let temp = temp("final");
        let _ = std::fs::remove_dir_all(&temp);
        let native = temp.join("native");
        let electron = temp.join("electron");
        std::fs::create_dir_all(&native).unwrap();
        std::fs::create_dir_all(electron.join("mission-ledger")).unwrap();
        let store = Store::new(native.clone(), electron.clone()).unwrap();
        // mission-ledger itself is a symlink into Electron's folder.
        let checked = store.write_path("x").unwrap();
        std::os::unix::fs::symlink(
            electron.join("mission-ledger"),
            native.join("mission-ledger"),
        )
        .unwrap();
        assert!(open_checked(&store, &checked).is_err());
        assert_eq!(
            std::fs::read_dir(electron.join("mission-ledger"))
                .unwrap()
                .count(),
            0
        );
        // A final-component symlink (even a dangling one) is never followed or created through.
        std::fs::remove_file(native.join("mission-ledger")).unwrap();
        std::fs::create_dir_all(native.join("mission-ledger")).unwrap();
        let target = electron.join("mission-ledger/victim.jsonl");
        std::os::unix::fs::symlink(&target, native.join("mission-ledger/link.jsonl")).unwrap();
        assert!(open_checked(&store, &native.join("mission-ledger/link.jsonl")).is_err());
        assert!(!target.exists());
        // A good path still works, makes missing directories with mode 0700, and refuses a second create.
        let good = store.write_path("good").unwrap();
        std::fs::remove_dir_all(native.join("mission-ledger")).unwrap();
        let file = open_checked(&store, &good).unwrap();
        drop(file);
        assert!(open_checked(&store, &good).is_err(), "exclusive");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(native.join("mission-ledger"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&good).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let err = LedgerWriter::create_runtime_with(
            &store,
            "m_bad",
            "p",
            "account-default",
            "codex",
            "codex",
            &[],
            None,
            &json!({"mode": "whatever"}),
        );
        assert!(err.is_err());
        let w = LedgerWriter::create_runtime_with(
            &store,
            "m_ok",
            "p",
            "account-default",
            "codex",
            "codex",
            &[],
            None,
            &Value::Null,
        )
        .unwrap();
        let path = w.path.clone();
        drop(w);
        assert!(append_events(&path, |run, mission, _ad, seq, at| {
            vec![json!({"id":format!("{run}:c:{seq}"),"runId":run,"missionId":mission,"sequence":seq,"occurredAt":at,"sourceAdapter":"claude","type":"run.started","payload":{}})]
        })
        .is_err());
        assert!(append_events(&path, |run, mission, ad, seq, at| {
            vec![json!({"id":format!("{run}:c:{seq}"),"runId":run,"missionId":mission,"sequence":seq + 1,"occurredAt":at,"sourceAdapter":ad,"type":"run.started","payload":{}})]
        })
        .is_err());
        assert!(!readable_event(&json!({"type":"message.delta","payload":{"operation":"append","itemId":"   "}})));
        append_host_failure(&path, "runtime-start-failed", "Could not start", "2026-08-31T16:00:00.000Z").unwrap();
        assert!(append_host_failure(&path, "unknown", "Could not start", "2026-08-31T16:00:00.000Z").is_err());
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"half\":").unwrap();
        assert!(append_events(&path, |run, mission, ad, seq, at| {
            vec![json!({"id":format!("{run}:c:{seq}"),"runId":run,"missionId":mission,"sequence":seq,"occurredAt":at,"sourceAdapter":ad,"type":"run.started","payload":{}})]
        })
        .is_err());
        std::fs::remove_dir_all(temp).unwrap();
    }
}

#[cfg(test)]
#[path = "long_answer_tests.rs"]
mod long_answer_tests;

#[cfg(test)]
#[path = "command_record_tests.rs"]
mod command_record_tests;

#[cfg(test)]
#[path = "ledger_sync_tests.rs"]
mod ledger_sync_tests;

#[cfg(test)]
#[path = "ledger_tail_tests.rs"]
mod ledger_tail_tests;

#[cfg(test)]
#[path = "one_at_a_time_tests.rs"]
mod one_at_a_time_tests;

#[cfg(test)]
#[path = "ledger_readable_case_tests.rs"]
mod ledger_readable_case_tests;
