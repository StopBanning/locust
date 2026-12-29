//! `(size, mtime)`-cached mission history reader (Electron `main/mission-history.ts`).
//!
//! Avoids re-reading unchanged `.jsonl` ledger files on every history poll while keeping
//! field-for-field parity with `ledger::try_list_recent`. Each file is kept as what the list needs from it (its
//! `Summary`, its event count, its damage), never as its parsed records or events: those are read, summed up and
//! dropped (speed-4 row 1: keeping them held ~1 GB at launch).

use crate::invariants::lock;
use crate::ledger::{self, PeerLink, Summary};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Electron's `MAX_MISSION_FILES` (`packages/mission-store/src/index.ts:217`).
const MAX_MISSION_FILES: usize = 2_000;

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryRow {
    pub summary: Summary,
    pub event_count: usize,
    pub waiting_question: Option<String>,
}

/// One file as the list needs it, keyed by its path and `(length, mtime)`. Never its records or events.
#[derive(Debug)]
struct CachedFile {
    stamp: (u64, u128),
    /// The run's own lifecycle says it is running; whether it still counts as running is decided at each read,
    /// from the file's time, as `ledger::try_list_recent` decides it.
    running: bool,
    modified: SystemTime,
    summary: Option<Summary>,
    event_count: usize,
    /// The strict reader found something wrong with the file (`ledger::recover`) ...
    incomplete: bool,
    /// ... and that one thing is a last line with no end (`ledger::Issue::TruncatedTail`).
    cut_tail_only: bool,
    /// No conversation could be read from it at all (mission-store's `unreadableCount` counts these).
    unreadable: bool,
}

impl CachedFile {
    /// Counts this file's damage into `damage`, and when it is `listing`, its row as of `now`: only the summary is
    /// copied out, nothing else the cache holds.
    fn row(&self, damage: &mut Damage, listing: bool, now: SystemTime) -> Option<HistoryRow> {
        if self.unreadable {
            damage.unreadable += 1;
        } else if let Some(summary) = &self.summary
            && self.incomplete
        {
            damage.incomplete.insert(summary.mission_id.clone());
            if self.cut_tail_only {
                damage.cut_tail_only.insert(summary.mission_id.clone());
            }
        }
        if !listing {
            return None;
        }
        let mut summary = self.summary.clone()?;
        summary.running = self.running && fresh(self.modified, now);
        Some(HistoryRow { waiting_question: summary.waiting_question.clone(), summary, event_count: self.event_count })
    }
}

/// What a folder's records say about their own damage, counted over every file in it, not only the listed ones.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Damage {
    /// Files no conversation could be read from (a bad header, too large to read, a file that could not be opened).
    pub unreadable: usize,
    /// Conversations kept up to a bad record: listed, with a gap at their end (mission-store counts each one).
    pub incomplete: HashSet<String>,
    /// Those of them whose one fault is a last line with no end, which is also how a turn being written looks for
    /// the moment of a write: `native::list_recent` leaves out the ones this window is writing right now.
    pub cut_tail_only: HashSet<String>,
}

/// Process-wide cache shared by `native::list_recent`.
pub fn global() -> &'static HistoryCache {
    static CACHE: OnceLock<HistoryCache> = OnceLock::new();
    CACHE.get_or_init(HistoryCache::new)
}

#[derive(Default)]
pub struct HistoryCache {
    entries: Mutex<HashMap<PathBuf, CachedFile>>,
}

impl HistoryCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Lists up to `limit` recent `Summary` entries from `dir`, re-reading only files whose
    /// `(size, modified)` changed since the last call.
    /// Every conversation id the folder keeps, from file names alone (nothing is read): what a capped list counts
    /// its total from.
    pub fn mission_ids(&self, dir: &Path) -> io::Result<HashSet<String>> {
        let mut ids = HashSet::new();
        for entry in fs::read_dir(dir)? {
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            if !entry.file_type().is_ok_and(|t| t.is_file()) || path.extension().is_none_or(|e| e != "jsonl") {
                continue;
            }
            if let Some(id) = path.file_stem().and_then(|v| v.to_str()).filter(|id| safe_id(id)) {
                ids.insert(id.to_owned());
            }
        }
        Ok(ids)
    }

    pub fn list_recent_summaries(&self, dir: &Path, limit: usize) -> io::Result<Vec<Summary>> {
        self.list_recent_with_damage(dir, limit).map(|(summaries, _)| summaries)
    }

    /// `list_recent_summaries`, and the folder's `Damage` over every file in it.
    pub fn list_recent_with_damage(&self, dir: &Path, limit: usize) -> io::Result<(Vec<Summary>, Damage)> {
        let (rows, _, damage) = self.read_history_at(dir, limit, SystemTime::now())?;
        Ok((rows.into_iter().map(|r| r.summary).collect(), damage))
    }

    /// Reads mission history from `dir` with `(size, mtime)` caching: each row is a summary with its `event_count`
    /// and `waiting_question`, never its events. Returns `(rows, mission_ids_read_from_disk)`.
    pub fn read_history_tracked(&self, dir: &Path, limit: usize) -> io::Result<(Vec<HistoryRow>, Vec<String>)> {
        self.read_history_at(dir, limit, SystemTime::now()).map(|(rows, read, _)| (rows, read))
    }

    /// The window's first list (round 34, Colin's asks 19 and 30): the newest `limit` ledgers of all of `dirs`
    /// together, by file time, and no other, so a big history shows its newest conversations before the rest is read.
    /// Each folder's rows come back as `read_history_tracked` orders them, a folder that could not be listed as its
    /// error; the ids are the ledgers read from disk. What it reads stays cached, so the whole read that follows reads
    /// only the rest. Damage is not counted here: it is said once over every file, when the whole list is read.
    pub fn read_first_tracked(&self, dirs: &[&Path], limit: usize) -> (Vec<io::Result<Vec<HistoryRow>>>, Vec<String>) {
        let now = SystemTime::now();
        let mut lists = Vec::new();
        let mut files = Vec::new();
        for (at, dir) in dirs.iter().enumerate() {
            match listed_files(dir) {
                Ok(found) => {
                    files.extend(found.into_iter().map(|file| (at, file)));
                    lists.push(Ok(Vec::new()));
                }
                Err(error) => lists.push(Err(error)),
            }
        }
        files.sort_by(|a, b| newest_file_first(&a.1, &b.1));
        let mut read_ids = Vec::new();
        let mut damage = Damage::default();
        for (at, file) in files.into_iter().take(limit.min(MAX_MISSION_FILES)) {
            if let Some(row) = self.row_of(file, &mut damage, true, now, &mut read_ids)
                && let Some(Ok(rows)) = lists.get_mut(at)
            {
                rows.push(row);
            }
        }
        for rows in lists.iter_mut().flatten() {
            newest_updated_first(rows);
        }
        (lists, read_ids)
    }

    /// `read_history_tracked` as of `now`, which decides whether a running mission still counts as running.
    fn read_history_at(&self, dir: &Path, limit: usize, now: SystemTime) -> io::Result<(Vec<HistoryRow>, Vec<String>, Damage)> {
        let mut files = listed_files(dir)?;
        // Chosen as `ledger::try_list_recent` chooses: newest file first, capped to Electron's
        // `MAX_MISSION_FILES` (`packages/mission-store/src/index.ts:2524-2526`).
        files.sort_by(newest_file_first);
        files.truncate(MAX_MISSION_FILES);
        let present: HashSet<&Path> = files.iter().map(|file| file.path.as_path()).collect();

        // Forget deleted files and files past the newest `MAX_MISSION_FILES` (`mission-history.ts:628-629`).
        {
            let mut cache = lock(&self.entries);
            cache.retain(|p, _| !p.starts_with(dir) || present.contains(p.as_path()));
        }

        let mut read_ids = Vec::new();
        let mut rows: Vec<HistoryRow> = Vec::new();
        let mut damage = Damage::default();
        // Every inspected file is counted, past the list's end too: an older file that recovered is never "could not be read",
        // and one that did not is said however old it is. Each is read once, then only when its size or time moves.
        for file in files {
            let listing = rows.len() < limit;
            rows.extend(self.row_of(file, &mut damage, listing, now, &mut read_ids));
        }

        newest_updated_first(&mut rows);
        Ok((rows, read_ids, damage))
    }

    /// One file's row (when `listing`) and its damage: from the cache while its stamp holds, otherwise read, with its
    /// id put in `read_ids`.
    fn row_of(&self, file: ListedFile, damage: &mut Damage, listing: bool, now: SystemTime, read_ids: &mut Vec<String>) -> Option<HistoryRow> {
        let ListedFile { modified, path, id, stamp } = file;
        let hit = {
            let cache = lock(&self.entries);
            cache.get(&path).filter(|c| c.stamp == stamp).map(|c| c.row(damage, listing, now))
        };
        match hit {
            Some(row) => row,
            None => {
                // Read with the lock let go: a big file never holds up another folder's list.
                read_ids.push(id);
                let parsed = parse_file(&path, modified, stamp);
                let row = parsed.row(damage, listing, now);
                lock(&self.entries).insert(path, parsed);
                row
            }
        }
    }
}

/// A conversation's file as the folder lists it, before anything in it is read.
struct ListedFile {
    modified: SystemTime,
    path: PathBuf,
    id: String,
    stamp: (u64, u128),
}

/// The `.jsonl` files of `dir` whose names are conversation ids, with their times and `(length, mtime)` stamps.
fn listed_files(dir: &Path) -> io::Result<Vec<ListedFile>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_ok_and(|t| t.is_file())
            || entry.path().extension().is_none_or(|e| e != "jsonl")
        {
            continue;
        }
        let path = entry.path();
        let Some(id) = path.file_stem().and_then(|v| v.to_str()).map(str::to_owned) else {
            continue;
        };
        if !safe_id(&id) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        let stamp = (
            meta.len(),
            modified.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos(),
        );
        files.push(ListedFile { modified, path, id, stamp });
    }
    Ok(files)
}

/// `ledger::try_list_recent`'s order of files: the newest first, ties by path.
fn newest_file_first(a: &ListedFile, b: &ListedFile) -> std::cmp::Ordering {
    b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path))
}

/// Newest updated first, tie-breaking by mission_id (matching Electron & native::list_recent).
fn newest_updated_first(rows: &mut [HistoryRow]) {
    rows.sort_by(|a, b| {
        b.summary
            .updated
            .cmp(&a.summary.updated)
            .then_with(|| a.summary.mission_id.cmp(&b.summary.mission_id))
    });
}

/// `ledger::fresh`: a running mission whose file has not moved for `ACTIVE_WINDOW` is not running any more.
fn fresh(modified: SystemTime, now: SystemTime) -> bool {
    modified != UNIX_EPOCH && now.duration_since(modified).unwrap_or_default() < ledger::ACTIVE_WINDOW
}

fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// `ledger::parse_peer_link`: a `mission.peer` record's `link`, its time falling back to the record's.
fn peer_link(record: &Value) -> Option<PeerLink> {
    if record["recordType"] != "mission.peer" {
        return None;
    }
    let link = record.get("link")?;
    Some(PeerLink {
        direction: link.get("direction")?.as_str()?.to_owned(),
        message_id: link.get("messageId")?.as_str()?.to_owned(),
        peer_teammate_id: link.get("peerTeammateId")?.as_str()?.to_owned(),
        occurred_at: link
            .get("occurredAt")
            .and_then(Value::as_str)
            .or_else(|| record.get("occurredAt").and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned(),
    })
}

fn parse_file(path: &Path, modified: SystemTime, stamp: (u64, u128)) -> CachedFile {
    let nothing = |issues: Vec<ledger::Issue>, unreadable: bool| CachedFile {
        stamp,
        running: false,
        modified,
        summary: None,
        event_count: 0,
        incomplete: !issues.is_empty(),
        cut_tail_only: issues == [ledger::Issue::TruncatedTail],
        unreadable,
    };
    // A file gone between listing and reading is simply not there; one that could not be opened is unreadable.
    let read = match ledger::read_ledger(path) {
        Ok(read) => read,
        Err(error) => return nothing(Vec::new(), error.kind() != io::ErrorKind::NotFound),
    };
    if read.unreadable {
        return nothing(read.issues, true);
    }
    let issues = read.issues;
    let records = read.records;
    let Some((header, m)) = records.first().and_then(|r| ledger::metadata(r).map(|m| (r, m))) else {
        return nothing(issues, true);
    };
    let window_send_id = ledger::window_send_id(header);
    if m.side || m.started_by_kind.as_deref() == Some("scout") {
        return nothing(Vec::new(), false);
    }

    let host = records.iter().rev().find_map(ledger::host_failure).map(|(message, when)| (message.to_owned(), when.to_owned()));
    let checkpoints = ledger::checkpoints_in(&records);
    let mut events_map: BTreeMap<u64, Value> = BTreeMap::new();
    let mut peer_links: Vec<PeerLink> = Vec::new();
    // The records are taken apart as they are read: each event is moved out, not copied, and all of it is dropped
    // once the summary is made.
    for record in records {
        if let Some(link) = peer_link(&record)
            && !peer_links
                .iter()
                .any(|l: &PeerLink| l.direction == link.direction && l.message_id == link.message_id)
        {
            peer_links.push(link);
        }
        if let Value::Object(mut record) = record
            && let Some(event) = record.remove("event")
            && let Some(seq) = event.get("sequence").and_then(Value::as_u64)
        {
            events_map.insert(seq, event);
        }
    }

    let ordered_events: Vec<Value> = events_map.into_values().collect();
    let event_count = ordered_events.len();
    let cost = crate::relay::mission_cost_from_events(&ordered_events);
    let mut running = true;
    let mut failed = false;
    let mut completed = false;
    let mut cancelled = false;
    for event in &ordered_events {
        match event.get("type").and_then(Value::as_str) {
            Some("run.started") => {
                running = true;
                failed = false;
                completed = false;
                cancelled = false;
            }
            Some("route.limit_detected") if !ledger::codex_account_quota_meter(event) => {
                running = false;
            }
            Some("run.failed") => {
                running = false;
                failed = true;
                completed = false;
                cancelled = false;
            }
            Some("run.completed") => {
                running = false;
                failed = false;
                completed = true;
                cancelled = false;
            }
            Some("run.cancelled") => {
                running = false;
                failed = false;
                completed = false;
                cancelled = true;
            }
            _ => {}
        }
    }
    let waiting_question = if completed { crate::needs_you::open_question(&ordered_events) } else { None };

    let updated = ledger::last_activity_at(&m.created_at, ordered_events.iter());
    let run_end = ledger::RunEnd::with_host_failure(
        ledger::RunEnd::latest(ordered_events.iter()), host.as_ref().map(|(message, _)| message.as_str()),
    );
    let updated = if let Some((_, when)) = &host {
        if matches!(run_end, Some(ledger::RunEnd::Failed { .. })) {
            running = false;
            failed = true;
            cancelled = false;
        }
        updated.max(when.clone())
    } else {
        updated
    };
    // The same time, compared as an instant and written one way, so every list ordered by it orders by when it
    // happened (Electron's `Date.parse`), whatever offset or precision the record spelled it with.
    let last_event = ordered_events.iter().rev().find_map(|e| e.get("occurredAt").and_then(Value::as_str));
    let updated = [Some(m.created_at.as_str()), last_event, host.as_ref().map(|(_, when)| when.as_str())]
        .into_iter()
        .flatten()
        .filter_map(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .max()
        .map_or(updated, |at| at.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
    let title = ledger::stored_mission_title(&m.prompt);
    let summary = Summary {
        reported_model: crate::model_alias::reported_model(&ordered_events, &m.model),
        parent: m.parent,
        words: m.prompt,
        mission_id: m.mission_id,
        window_send_id,
        title,
        runtime: m.runtime,
        model: m.model,
        workspace_id: m.workspace_id,
        mode: m.mode,
        effort: m.effort,
        created_at: m.created_at,
        running,
        failed,
        run_end,
        waiting_question,
        checkpoints,
        integrity_issues: !issues.is_empty(),
        cancelled,
        updated,
        started_by_kind: m.started_by_kind,
        started_by_hop: m.started_by_hop,
        started_by_routine: m.started_by_routine,
        started_by_step: m.started_by_step,
        relay: m.relay,
        cost,
        peer_links,
        continues_reason: m.continues_reason,
        edited: m.edited,
    };

    CachedFile {
        stamp,
        running,
        modified,
        summary: Some(summary),
        event_count,
        incomplete: !issues.is_empty(),
        cut_tail_only: issues == [ledger::Issue::TruncatedTail],
        unreadable: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp(prefix: &str) -> Temp {
        let p = std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&p).unwrap();
        Temp(p)
    }

    fn at(minute: usize) -> String {
        format!("2026-09-22T12:{minute:02}:00.000Z")
    }

    fn write_mission(dir: &Path, index: usize) {
        let id = format!("mission_{index:03}");
        let mut f = fs::File::create(dir.join(format!("{id}.jsonl"))).unwrap();
        let meta = json!({
            "schemaVersion": 27,
            "recordType": "mission.created",
            "metadata": {
                "missionId": id,
                "runId": format!("run_{index}"),
                "prompt": format!("Question {index}"),
                "runtime": "opencode",
                "model": "opencode/muse-spark-1.3-contributor-free",
                "requestedRouteId": "opencode",
                "resolvedRouteId": "opencode-account:default",
                "cliVersion": "test",
                "workspaceId": "ws_test",
                "sandbox": "read-only",
                "executionPolicyVersion": 1,
                "createdAt": at(index),
            }
        });
        writeln!(f, "{meta}").unwrap();
        for seq in 1..=2 {
            let ev = json!({
                "schemaVersion": 27,
                "recordType": "mission.event",
                "event": {
                    "id": format!("event_{index}_{seq}"),
                    "runId": format!("run_{index}"),
                    "missionId": id,
                    "sequence": seq,
                    "occurredAt": at(index),
                    "sourceAdapter": "opencode",
                    "type": "message.delta",
                    "payload": {
                        "itemId": format!("answer_{index}"),
                        "operation": "append",
                        "text": format!("part {seq} "),
                        "final": false,
                    }
                }
            });
            writeln!(f, "{ev}").unwrap();
        }
    }

    fn ledger_with_missions() -> Temp {
        let dir = temp("locust-history-cache");
        for index in 1..=25 {
            write_mission(&dir.0, index);
        }
        // A conversation that messaged a teammate carries the link, as the relay writes it.
        let mut f = fs::OpenOptions::new().append(true).open(dir.0.join("mission_002.jsonl")).unwrap();
        let link = json!({
            "schemaVersion": 27,
            "recordType": "mission.peer",
            "occurredAt": at(2),
            "link": { "direction": "posted", "messageId": "wm_1", "peerTeammateId": "tm_pip" }
        });
        writeln!(f, "{link}").unwrap();
        dir
    }

    fn append_event(dir: &Path, index: usize, seq: u64, minute: usize, kind: &str, payload: Value) {
        let id = format!("mission_{index:03}");
        let mut f = fs::OpenOptions::new()
            .append(true)
            .open(dir.join(format!("{id}.jsonl")))
            .unwrap();
        let ev = json!({
            "schemaVersion": 27,
            "recordType": "mission.event",
            "event": {
                "id": format!("event_{index}_{seq}"),
                "runId": format!("run_{index}"),
                "missionId": id,
                "sequence": seq,
                "occurredAt": at(minute),
                "sourceAdapter": "opencode",
                "type": kind,
                "payload": payload,
            }
        });
        writeln!(f, "{ev}").unwrap();
    }

    /// A stopped run is told from a finished one, by the cache and by the whole listing alike: only a run that finished
    /// counts as one a free model answered (a-free-model-that-answered-comes-first).
    #[test]
    fn a_stopped_run_is_marked_cancelled_and_a_finished_one_is_not() {
        let dir = ledger_with_missions();
        append_event(&dir.0, 3, 900, 59, "run.cancelled", json!({}));
        append_event(&dir.0, 4, 900, 59, "run.completed", json!({}));
        let cache = HistoryCache::new();
        let (kept, _) = cache.read_history_tracked(&dir.0, 100).unwrap();
        let whole = ledger::try_list_recent(&dir.0, 100).unwrap();
        for (said, list) in [("cache", kept.iter().map(|r| r.summary.clone()).collect::<Vec<_>>()), ("listing", whole)] {
            let of = |id: &str| list.iter().find(|s| s.mission_id == id).unwrap_or_else(|| panic!("{said}: {id}"));
            assert!(of("mission_003").cancelled && !of("mission_003").failed && !of("mission_003").running, "{said}");
            assert!(!of("mission_004").cancelled, "{said}");
        }
    }

    // ---- Electron main/the-history-reads-only-what-changed.test.ts -------------------------------------------------

    // case: answers exactly what the whole listing answered
    #[test]
    fn answers_exactly_what_the_whole_listing_answered() {
        let dir = ledger_with_missions();
        let cache = HistoryCache::new();
        let (kept, _) = cache.read_history_tracked(&dir.0, 100).unwrap();
        let mut whole = ledger::try_list_recent(&dir.0, 100).unwrap();
        whole.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.mission_id.cmp(&b.mission_id)));
        let kept_summaries: Vec<Summary> = kept.iter().map(|r| r.summary.clone()).collect();
        // Every field, peer links and running included, on the first read and on the cached one.
        assert_eq!(kept_summaries, whole);
        let (again, _) = cache.read_history_tracked(&dir.0, 100).unwrap();
        assert_eq!(again.iter().map(|r| r.summary.clone()).collect::<Vec<_>>(), whole);
        assert_eq!(
            kept_summaries.iter().find(|s| s.mission_id == "mission_002").map(|s| s.peer_links.len()),
            Some(1)
        );
        // A smaller limit picks the same conversations the whole listing picks.
        let mut few: Vec<String> = cache.list_recent_summaries(&dir.0, 7).unwrap().into_iter().map(|s| s.mission_id).collect();
        let mut few_whole: Vec<String> = ledger::try_list_recent(&dir.0, 7).unwrap().into_iter().map(|s| s.mission_id).collect();
        few.sort();
        few_whole.sort();
        assert_eq!(few, few_whole);
        // No row carries its events, and every one still counts them.
        assert_eq!(kept.len(), 25);
        assert!(kept.iter().all(|r| r.event_count > 0));
    }

    /// speed-4 row 1: the cache once kept every history parsed (~1 GB at launch). A history of many long lines is
    /// listed whole while what the cache keeps of it is its summary: a few hundred bytes, not the file.
    #[test]
    fn a_long_history_is_listed_while_the_cache_keeps_only_its_summary() {
        let dir = temp("locust-history-long");
        write_mission(&dir.0, 1);
        let long = "x".repeat(4096);
        for seq in 3..1003 {
            append_event(&dir.0, 1, seq, 1, "message.delta", json!({"itemId": "answer_1", "operation": "append", "text": long, "final": false}));
        }
        // The same post said again and again (a relay retrying) is one link, however often it is written.
        let mut f = fs::OpenOptions::new().append(true).open(dir.0.join("mission_001.jsonl")).unwrap();
        for _ in 0..500 {
            let link = json!({
                "schemaVersion": 27,
                "recordType": "mission.peer",
                "occurredAt": at(1),
                "link": { "direction": "posted", "messageId": "wm_1", "peerTeammateId": "tm_pip" }
            });
            writeln!(f, "{link}").unwrap();
        }
        drop(f);
        let path = dir.0.join("mission_001.jsonl");
        let file_len = fs::metadata(&path).unwrap().len();
        assert!(file_len > 4_000_000, "premise: a long history ({file_len} bytes)");

        let cache = HistoryCache::new();
        let (listed, damage) = cache.list_recent_with_damage(&dir.0, 10).unwrap();
        assert_eq!(listed, ledger::try_list_recent(&dir.0, 10).unwrap(), "listed as the whole listing lists it");
        assert_eq!(damage, Damage::default());
        assert_eq!(listed[0].peer_links.len(), 1);
        let (rows, _) = cache.read_history_tracked(&dir.0, 10).unwrap();
        assert_eq!(rows[0].event_count, 1002);

        let held = format!("{:?}", lock(&cache.entries).get(&path).expect("the file is cached"));
        assert!(held.len() < 16 * 1024, "the cache keeps {} bytes of a {file_len}-byte history: {}", held.len(), &held[..held.len().min(400)]);
    }

    /// A file deleted from the folder leaves the cache at the next list: the cache never outgrows the folder.
    #[test]
    fn a_deleted_history_leaves_the_cache() {
        let dir = ledger_with_missions();
        let cache = HistoryCache::new();
        cache.list_recent_summaries(&dir.0, 100).unwrap();
        assert_eq!(lock(&cache.entries).len(), 25);
        fs::remove_file(dir.0.join("mission_007.jsonl")).unwrap();
        let listed = cache.list_recent_summaries(&dir.0, 100).unwrap();
        assert_eq!(listed.len(), 24);
        let cache = lock(&cache.entries);
        assert_eq!(cache.len(), 24);
        assert!(!cache.keys().any(|p| p.ends_with("mission_007.jsonl")));
    }

    #[test]
    fn a_cached_run_stops_counting_as_running_once_its_file_has_been_quiet_for_the_window() {
        let dir = ledger_with_missions();
        append_event(&dir.0, 4, 3, 4, "run.started", json!({}));
        let cache = HistoryCache::new();
        let now = SystemTime::now();
        let running_of = |rows: &[HistoryRow]| rows.iter().find(|r| r.summary.mission_id == "mission_004").map(|r| r.summary.running);
        let (first, _, _) = cache.read_history_at(&dir.0, 100, now).unwrap();
        assert_eq!(running_of(&first), Some(true));
        let (later, reads, _) = cache.read_history_at(&dir.0, 100, now + ledger::ACTIVE_WINDOW + std::time::Duration::from_secs(60)).unwrap();
        assert!(reads.is_empty(), "nothing changed on disk: {reads:?}");
        assert_eq!(running_of(&later), Some(false));
    }

    // case: reads no file twice when nothing changed
    #[test]
    fn reads_no_file_twice_when_nothing_changed() {
        let dir = ledger_with_missions();
        let cache = HistoryCache::new();
        let (_, first_reads) = cache.read_history_tracked(&dir.0, 100).unwrap();
        assert_eq!(first_reads.len(), 25);
        let (_, second_reads) = cache.read_history_tracked(&dir.0, 100).unwrap();
        assert!(second_reads.is_empty(), "unchanged files must not be re-read: {second_reads:?}");
    }

    // case: reads the one file that changed, and the answer carries the change
    #[test]
    fn reads_the_one_file_that_changed_and_the_answer_carries_the_change() {
        let dir = ledger_with_missions();
        let cache = HistoryCache::new();
        cache.read_history_tracked(&dir.0, 100).unwrap();
        append_event(
            &dir.0,
            3,
            3,
            59,
            "message.delta",
            json!({"itemId": "answer_3", "operation": "append", "text": "part 3 ", "final": false}),
        );
        let (after, read_ids) = cache.read_history_tracked(&dir.0, 100).unwrap();
        assert_eq!(read_ids, vec!["mission_003"]);
        assert_eq!(after[0].summary.mission_id, "mission_003");
        assert_eq!(after[0].event_count, 3);
    }

    // case: keeps its question on light history rows on the first and cached reads
    #[test]
    fn keeps_its_question_on_light_history_rows_on_the_first_and_cached_reads() {
        let dir = ledger_with_missions();
        append_event(
            &dir.0,
            1,
            3,
            1,
            "message.delta",
            json!({
                "itemId": "ask",
                "operation": "append",
                "final": true,
                "text": "<locust-ask>\nWhich database?\n- SQLite :: local\n- Postgres :: server\n</locust-ask>"
            }),
        );
        append_event(&dir.0, 1, 4, 1, "run.completed", json!({}));
        let cache = HistoryCache::new();
        for pass in 0..2 {
            let (rows, _) = cache.read_history_tracked(&dir.0, 100).unwrap();
            let old = rows
                .iter()
                .find(|r| r.summary.mission_id == "mission_001")
                .expect("mission_001 present");
            assert_eq!(
                old.waiting_question.as_deref(),
                Some("Which database?"),
                "pass {pass}: waiting_question must survive"
            );
            // The native window consumes this summary, with no events on the older row.
            assert_eq!(old.summary.waiting_question.as_deref(), Some("Which database?"));
        }
    }

    /// Job 160: a conversation opens on its saved mode and folder before its transcript is read, from whichever list
    /// read it (the cache or the whole listing), so both carry mission.created's `mode` and `workspaceId`.
    #[test]
    fn both_listings_carry_the_saved_mode_and_folder_for_the_first_frame() {
        let dir = temp("locust-history-mode");
        write_mission(&dir.0, 1);
        let path = dir.0.join("mission_001.jsonl");
        let text = fs::read_to_string(&path).unwrap();
        let (first, rest) = text.split_once('\n').unwrap();
        let mut created: serde_json::Value = serde_json::from_str(first).unwrap();
        created["metadata"]["mode"] = json!("plan");
        fs::write(&path, format!("{created}\n{rest}")).unwrap();

        let whole = ledger::try_list_recent(&dir.0, 10).unwrap();
        assert_eq!(whole[0].mode.as_deref(), Some("plan"));
        assert_eq!(whole[0].workspace_id.as_deref(), Some("ws_test"));
        let cached = HistoryCache::new().list_recent_summaries(&dir.0, 10).unwrap();
        assert_eq!(cached[0].mode.as_deref(), Some("plan"));
        assert_eq!(cached[0].workspace_id.as_deref(), Some("ws_test"));
    }

    fn write_numbered_mission(dir: &Path, index: usize, running: bool, base: SystemTime) -> PathBuf {
        let id = format!("m_{index:05}");
        let secs = 1_788_220_800i64 + index as i64 * 60;
        let created = chrono::DateTime::<chrono::Utc>::from_timestamp(secs, 0)
            .unwrap()
            .format("%Y-%m-%dT%H:%M:%S.000Z")
            .to_string();
        let path = dir.join(format!("{id}.jsonl"));
        let mut f = fs::File::create(&path).unwrap();
        let meta = json!({
            "schemaVersion": 27,
            "recordType": "mission.created",
            "metadata": {
                "missionId": id,
                "runId": format!("run_{index}"),
                "prompt": format!("Task {index}"),
                "runtime": "opencode",
                "model": "opencode/muse-spark-1.3-contributor-free",
                "requestedRouteId": "opencode",
                "resolvedRouteId": "opencode-account:default",
                "cliVersion": "test",
                "workspaceId": "ws_test",
                "sandbox": "read-only",
                "executionPolicyVersion": 1,
                "createdAt": created,
            }
        });
        let kind = if running { "run.started" } else { "run.completed" };
        let ev = json!({
            "schemaVersion": 27,
            "recordType": "mission.event",
            "event": {
                "id": format!("ev_{index}"),
                "runId": format!("run_{index}"),
                "missionId": id,
                "sequence": 1,
                "occurredAt": created,
                "sourceAdapter": "opencode",
                "type": kind,
                "payload": {}
            }
        });
        writeln!(f, "{meta}\n{ev}").unwrap();
        let modified = base + std::time::Duration::from_secs(index as u64);
        f.set_modified(modified).unwrap();
        path
    }

    #[test]
    fn cache_stops_growing_past_electron_file_limit_and_keeps_newest_and_running() {
        let dir = temp("locust-history-cap");
        let now = SystemTime::now();
        let base = now - std::time::Duration::from_secs(2_500);
        for index in 0..2_020 {
            let is_running = index == 2_015;
            write_numbered_mission(&dir.0, index, is_running, base);
        }
        let cache = HistoryCache::new();
        let (rows, _, _) = cache.read_history_at(&dir.0, 50, now).unwrap();
        assert_eq!(lock(&cache.entries).len(), 2_000, "cache must stop at Electron's MAX_MISSION_FILES");
        assert!(lock(&cache.entries).contains_key(&dir.0.join("m_02019.jsonl")));
        assert!(lock(&cache.entries).contains_key(&dir.0.join("m_02015.jsonl")));
        assert!(!lock(&cache.entries).contains_key(&dir.0.join("m_00000.jsonl")));
        assert!(!lock(&cache.entries).contains_key(&dir.0.join("m_00019.jsonl")));
        let running = rows.iter().find(|r| r.summary.mission_id == "m_02015").expect("running turn listed");
        assert!(running.summary.running);

        // Adding more finished runs keeps the cache at 2,000 and drops the newly oldest ones.
        for index in 2_020..2_030 {
            write_numbered_mission(&dir.0, index, false, base);
        }
        let (rows, _, _) = cache.read_history_at(&dir.0, 50, now).unwrap();
        assert_eq!(lock(&cache.entries).len(), 2_000);
        assert!(lock(&cache.entries).contains_key(&dir.0.join("m_02029.jsonl")));
        assert!(!lock(&cache.entries).contains_key(&dir.0.join("m_00025.jsonl")));
        assert!(rows.iter().any(|r| r.summary.mission_id == "m_02015" && r.summary.running));
    }

    #[test]
    fn a_running_conversation_that_writes_again_is_kept_when_history_is_full() {
        let dir = temp("locust-history-live");
        let now = SystemTime::now();
        let base = now - std::time::Duration::from_secs(5_000);
        for index in 0..2_005 {
            write_numbered_mission(&dir.0, index, false, base);
        }
        let cache = HistoryCache::new();
        cache.read_history_at(&dir.0, 50, now).unwrap();

        // An older conversation gets a new running event and waiting question: its file time moves to now.
        let path = dir.0.join("m_00000.jsonl");
        let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
        let ev = json!({
            "schemaVersion": 27,
            "recordType": "mission.event",
            "event": {
                "id": "ev_live",
                "runId": "run_0",
                "missionId": "m_00000",
                "sequence": 2,
                "occurredAt": "2026-09-25T12:00:00.000Z",
                "sourceAdapter": "opencode",
                "type": "run.started",
                "payload": {}
            }
        });
        writeln!(f, "{ev}").unwrap();
        f.set_modified(now).unwrap();

        let (rows, read_ids, _) = cache.read_history_at(&dir.0, 50, now).unwrap();
        assert_eq!(read_ids, vec!["m_00000"], "only the newly updated conversation is re-read");
        assert!(rows.iter().any(|r| r.summary.mission_id == "m_00000" && r.summary.running));
    }
}

#[cfg(test)]
#[path = "torn_listing_tests.rs"]
mod torn_listing_tests;

#[cfg(test)]
#[path = "unreadable_count_tests.rs"]
mod unreadable_count_tests;

#[cfg(test)]
#[path = "first_list_tests.rs"]
mod first_list_tests;

#[cfg(test)]
#[path = "shelf_reader_tests.rs"]
mod shelf_reader_tests;

#[cfg(test)]
#[path = "attachment_title_history_tests.rs"]
mod attachment_title_history_tests;

#[cfg(test)]
#[path = "read_back_tests.rs"]
mod read_back_tests;
