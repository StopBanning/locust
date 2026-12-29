//! Collect usage turns from native AND Electron mission ledgers (Electron read-only).

use crate::spend::money_of_usage;
use crate::store::Store;
use crate::usage::{USAGE_READ_FAIL, UsageTurn};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

/// As long as a ledger may grow (`MAX_LEDGER_BYTES`): one that is read everywhere else must not lose its cost here.
const MAX_FILE: u64 = crate::ledger::MAX_LEDGER_BYTES;
const MAX_HOPS: usize = 10_000;

fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 200
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
}

/// A spend turn needs its first metadata and completion, plus the last clock in file order.
/// Even an unfinished turn takes its date from ordinary message/tool records.
fn usage_turn_lines(path: &Path) -> Option<Vec<Value>> {
    usage_records(fs::File::open(path).ok()?, false)
}

fn usage_records(file: fs::File, strict: bool) -> Option<Vec<Value>> {
    let mut reader = BufReader::new(file.take(MAX_FILE + 1));
    let mut line = String::new();
    let mut total = 0;
    let mut metadata = None;
    let mut completed = None;
    let mut last = None;
    loop {
        line.clear();
        let size = reader.read_line(&mut line).ok()?;
        if size == 0 { break; }
        total += size as u64;
        if total > MAX_FILE { return None; }
        if line.trim().is_empty() { continue; }
        let Ok(record) = serde_json::from_str::<Value>(&line) else {
            if strict { return None; }
            continue;
        };
        if let Some(at) = turn_clock(&record) {
            last = Some(json!({"event":{"occurredAt":at}}));
        }
        if metadata.is_none() && record["recordType"] == "mission.created" && record.get("metadata").is_some() {
            metadata = Some(record.clone());
        }
        if completed.is_none() && record["event"]["type"] == "run.completed" {
            completed = Some(record);
        }
    }
    Some(metadata.into_iter().chain(completed).chain(last).collect())
}

/// The words that mark the lines `usage_windows_from` reads: the mission's `mission.created` record and the two event
/// kinds that carry a usage reading.
pub(crate) const USAGE_WINDOW_WORDS: &[&str] = &["mission.created", ".usage_window", "temporary-rate-limit"];

/// The lines of one ledger that hold one of `words`, parsed. Every other line (messages, tools, outputs: nearly all of
/// a ledger) is passed over before it is parsed, so a reader that needs a few kinds of record holds a few records per
/// mission, never whole ledgers (speed-4: whole ledgers held 2.4 GB at launch on about 600 MB of them).
pub(crate) fn ledger_lines_with(path: &Path, words: &[&str]) -> Option<Vec<Value>> {
    let file = fs::File::open(path).ok()?;
    let mut reader = BufReader::new(file.take(MAX_FILE + 1));
    let (mut line, mut total, mut kept) = (String::new(), 0, Vec::new());
    loop {
        line.clear();
        let size = reader.read_line(&mut line).ok()?;
        if size == 0 {
            return Some(kept);
        }
        total += size as u64;
        if total > MAX_FILE {
            return None;
        }
        if words.iter().any(|word| line.contains(word)) {
            kept.extend(serde_json::from_str::<Value>(line.trim()).ok());
        }
    }
}

#[cfg(test)]
/// `ledger_lines_with` the usage-window words.
pub(crate) fn usage_window_lines(path: &Path) -> Option<Vec<Value>> {
    ledger_lines_with(path, USAGE_WINDOW_WORDS)
}

/// `ledger_lines_with` for each mission in one ledger folder, keyed by mission id.
pub(crate) fn dir_lines_with(dir: &Path, words: &[&str]) -> Vec<(String, Vec<Value>)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|e| e.to_str()) == Some("jsonl"))
        .filter_map(|path| {
            let id = path.file_stem().and_then(|s| s.to_str()).filter(|id| safe_id(id))?.to_owned();
            Some((id, ledger_lines_with(&path, words)?))
        })
        .collect()
}

/// `dir_lines_with` over both ledgers, this app's copy of a mission winning over Electron's.
pub(crate) fn missions_with(store: &Store, words: &[&str]) -> Vec<Vec<Value>> {
    let mut missions: HashMap<String, Vec<Value>> = dir_lines_with(&electron_ledger(store), words).into_iter().collect();
    missions.extend(dir_lines_with(&store.root().join("mission-ledger"), words));
    missions.into_values().collect()
}

/// `missions_with` for these missions alone.
pub(crate) fn these_missions_with(store: &Store, ids: &[String], words: &[&str]) -> Vec<Vec<Value>> {
    ids.iter().filter(|id| safe_id(id)).filter_map(|id| {
        let name = format!("{id}.jsonl");
        ledger_lines_with(&store.root().join("mission-ledger").join(&name), words)
            .or_else(|| ledger_lines_with(&electron_ledger(store).join(&name), words))
    }).collect()
}

fn token_count(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        value
            .as_f64()
            .filter(|n| n.is_finite() && *n >= 0.0)
            .map(|n| n as u64)
    })
}

/// The same precedence and file order as the full-ledger reader.
fn turn_clock(record: &Value) -> Option<&str> {
    record
        .get("event")
        .and_then(|e| e.get("occurredAt"))
        .or_else(|| record.get("failure").and_then(|e| e.get("occurredAt")))
        .or_else(|| record.get("checkpoint").and_then(|e| e.get("createdAt")))
        .or_else(|| record.get("link").and_then(|e| e.get("occurredAt")))
        .or_else(|| record.get("check").and_then(|e| e.get("occurredAt")))
        .or_else(|| record.get("approval").and_then(|e| e.get("occurredAt")))
        .and_then(Value::as_str)
}

#[derive(Clone)]
struct TurnRead {
    turn: UsageTurn,
    continues: Option<String>,
    mission_id: String,
}

#[cfg(test)]
thread_local! { static TURN_RECORD_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

fn usage_turn_of(mission_id: &str, records: &[Value]) -> Option<TurnRead> {
    #[cfg(test)]
    TURN_RECORD_COUNT.set(records.len());
    let metadata = records.iter().find_map(|r| {
        if r.get("recordType").and_then(Value::as_str) == Some("mission.created") {
            r.get("metadata").cloned()
        } else {
            None
        }
    })?;
    let runtime = metadata.get("runtime")?.as_str()?.to_owned();
    let model_meta = metadata
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let continues = metadata
        .get("continuesFrom")
        .and_then(|c| c.get("missionId"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut last_updated = metadata
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    let mut completed: Option<&Value> = None;
    for record in records {
        if let Some(at) = turn_clock(record) {
            last_updated = at.to_owned();
        }
        if let Some(event) = record.get("event")
            && event.get("type").and_then(Value::as_str) == Some("run.completed")
            && completed.is_none()
        {
            completed = Some(event);
        }
    }
    let (at, payload) = match completed {
        Some(event) => (
            event
                .get("occurredAt")
                .and_then(Value::as_str)
                .unwrap_or(last_updated.as_str())
                .to_owned(),
            event.get("payload").cloned().unwrap_or(Value::Null),
        ),
        None => (last_updated, Value::Null),
    };
    if at.is_empty() {
        return None;
    }
    let usage = payload
        .get("usage")
        .cloned()
        .unwrap_or(Value::Object(Default::default()));
    let reported = payload
        .get("resolvedModel")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let (money, plan) = if usage.is_object() {
        money_of_usage(&usage)
    } else {
        (crate::spend::Spend::default(), false)
    };
    Some(TurnRead {
        mission_id: mission_id.to_owned(),
        continues,
        turn: UsageTurn {
            at,
            runtime,
            model: reported.unwrap_or(model_meta),
            conversation: String::new(),
            input_tokens: usage.get("inputTokens").and_then(token_count),
            output_tokens: usage.get("outputTokens").and_then(token_count),
            cache_read_tokens: usage.get("cacheReadTokens").and_then(token_count),
            cache_write_tokens: usage.get("cacheWriteTokens").and_then(token_count),
            usd: money.usd,
            premium_requests: money.premium_requests,
            plan,
        },
    })
}

fn resolve_conversations(reads: Vec<TurnRead>) -> Vec<UsageTurn> {
    let continues: HashMap<String, Option<String>> = reads
        .iter()
        .map(|r| (r.mission_id.clone(), r.continues.clone()))
        .collect();
    let root_of = |mission_id: &str| -> String {
        let mut at = mission_id.to_owned();
        for _ in 0..MAX_HOPS {
            let Some(before) = continues.get(&at).and_then(|c| c.clone()) else {
                return at;
            };
            if !continues.contains_key(&before) {
                return at;
            }
            at = before;
        }
        at
    };
    reads
        .into_iter()
        .map(|mut r| {
            r.turn.conversation = root_of(&r.mission_id);
            r.turn
        })
        .collect()
}

fn electron_ledger(store: &Store) -> PathBuf {
    store.electron().join("mission-ledger")
}

/// Turns from native ledger + Electron ledger. Missing dirs are empty; unreadable → error words.
pub fn usage_turns(store: &Store) -> Result<Vec<UsageTurn>, String> {
    Ok(resolve_conversations(collect_usage_turns(store)?))
}

/// mission-history.ts `usageTurns(ledger, requireReadable)`: the turns, or an error when even one saved record cannot be
/// read whole (a file that will not open, is too large, or holds a line that is not JSON). An organization's cap is
/// checked on every receipt or not at all: a damaged file must not drop its spending from the month.
pub fn usage_turns_readable(store: &Store) -> Result<Vec<UsageTurn>, String> {
    Ok(resolve_conversations(readable_usage(store, Links::Followed)?.into_iter().filter_map(|(id,records)| usage_turn_of(&id,&records)).collect()))
}

/// Whether a linked ledger folder, or a record that is not a plain file, may be read. The computer's own spending limits
/// follow a person's links as they always have; an answer that leaves for a browser refuses them.
#[derive(Clone, Copy, PartialEq)]
enum Links {
    Followed,
    Refused,
}

// Check and read the *same* descriptor. A separate validation pass could
// validate a plain file, then follow a replacement link or silently skip a
// malformed record when the usage projection reopened its pathname.
fn readable_usage(store: &Store, links: Links) -> Result<Vec<(String, Vec<Value>)>, String> {
    let mut unique = HashMap::new();
    for dir in [electron_ledger(store), store.root().join("mission-ledger")] {
        let meta = match fs::symlink_metadata(&dir) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            _ => return Err(USAGE_READ_FAIL.into()),
        };
        if links == Links::Refused && !meta.is_dir() { return Err(USAGE_READ_FAIL.into()); }
        // A dangling linked ledger is not a missing directory.
        let real = dir.canonicalize().map_err(|_| USAGE_READ_FAIL.to_owned())?;
        if links == Links::Refused {
            let parent = dir.parent().ok_or(USAGE_READ_FAIL)?.canonicalize().map_err(|_| USAGE_READ_FAIL.to_owned())?;
            if real != parent.join("mission-ledger") { return Err(USAGE_READ_FAIL.into()); }
        }
        let entries = fs::read_dir(&dir).map_err(|_| USAGE_READ_FAIL.to_owned())?;
        for entry in entries {
            let entry = entry.map_err(|_| USAGE_READ_FAIL.to_owned())?;
            let path = entry.path();
            if !is_record(&path) { continue; }
            let id = path.file_stem().and_then(|s| s.to_str()).ok_or(USAGE_READ_FAIL)?;
            let file = readable_file(&path, &real, links)?;
            let records = usage_records(file, true).ok_or(USAGE_READ_FAIL)?;
            unique.insert(id.to_owned(), records);
        }
    }
    Ok(unique.into_iter().collect())
}

fn readable_file(path: &Path, root: &Path, links: Links) -> Result<fs::File,String> {
    let fail = |_| USAGE_READ_FAIL.to_owned();
    // Local caps can follow a person's links, but never consume a FIFO,
    // device or unreadable record. The browser follows no ledger link.
    let meta = if links == Links::Refused { fs::symlink_metadata(path) } else { fs::metadata(path) }.map_err(fail)?;
    if !meta.is_file() { return Err(USAGE_READ_FAIL.into()); }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | if links == Links::Refused {libc::O_NOFOLLOW} else {0});
    }
    #[cfg(test)]
    BEFORE_USAGE_OPEN.with(|slot| if let Some(hook) = slot.borrow_mut().take() { hook(); });
    // Windows already has checked NTFS traversal for a selected local
    // file. Use the returned held descriptor directly, rather than
    // opening a path then asking the Unix-only opened_here about it.
    #[cfg(windows)]
    if links == Links::Refused {
        let expected = root.join(path.file_name().ok_or(USAGE_READ_FAIL)?);
        let checked = crate::file_authority::rooted_file(&expected, &[root.to_owned()])
            .map_err(|_| USAGE_READ_FAIL.to_owned())?;
        if !checked.file.metadata().map_err(fail)?.is_file() {
            return Err(USAGE_READ_FAIL.into());
        }
        return Ok(checked.file);
    }
    let file = options.open(path).map_err(fail)?;
    if !file.metadata().map_err(fail)?.is_file() { return Err(USAGE_READ_FAIL.into()); }
    if links == Links::Refused {
        let expected = root.join(path.file_name().ok_or(USAGE_READ_FAIL)?);
        if !crate::file_authority::opened_here(&file,&expected,&[root.to_owned()]).map_err(fail)? {
            return Err(USAGE_READ_FAIL.into());
        }
    }
    Ok(file)
}

#[cfg(test)]
thread_local! {
    static BEFORE_USAGE_OPEN: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = std::cell::RefCell::new(None);
}

/// The turns a teammate's month is added up from, each named as `owners` (`missionOwners`) knows it: by itself, whoever
/// its conversation began with (Electron's `spendByTeammate`), else, for one that was never given to anybody, by its
/// conversation's first turn. `readable`: an error when even one record cannot be read whole (`usage_turns_readable`).
pub fn usage_turns_owned(store: &Store, owners: &Value, readable: bool) -> Result<Vec<UsageTurn>, String> {
    let reads: Vec<TurnRead> = if readable {
        readable_usage(store, Links::Followed)?.iter().filter_map(|(id, records)| usage_turn_of(id, records)).collect()
    } else {
        collect_usage_turns(store)?
    };
    let own: Vec<Option<String>> = reads.iter().map(|r| owners[&r.mission_id].is_string().then(|| r.mission_id.clone())).collect();
    let mut turns = resolve_conversations(reads);
    for (turn, own) in turns.iter_mut().zip(own) {
        if let Some(own) = own {
            turn.conversation = own;
        }
    }
    Ok(turns)
}

/// Paired Team spend, like Electron mission-history.ts spendByTeammate:
/// each receipt belongs to the owner of that exact mission, not to the
/// first mission of a conversation which may have since been reassigned.
pub(crate) fn usage_turns_by_mission_readable(store: &Store) -> Result<Vec<UsageTurn>, String> {
    Ok(readable_usage(store, Links::Refused)?.into_iter().filter_map(|(id, records)| {
        let mut turn = usage_turn_of(&id, &records)?.turn;
        turn.conversation = id;
        Some(turn)
    }).collect())
}

fn is_record(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some("jsonl") && path.file_stem().and_then(|s| s.to_str()).is_some_and(safe_id)
}

/// USAGE CARRIED FROM ANOTHER COMPUTER (usage-carried.ts, 0.849): a numbers-only file in Locust's data folder, one turn
/// per line, added to the turns the ledger holds wherever Usage is read. Nothing in it is words, a teammate or a path.
pub const USAGE_CARRIED_FILE: &str = "usage-carried.jsonl";

/// `short`: a string of 1 to `most` characters, counted as JavaScript counts them.
fn short(value: &Value, most: usize) -> Option<&str> {
    value.as_str().filter(|s| !s.is_empty() && s.encode_utf16().count() <= most)
}

/// `Date.parse` of a carried turn's time: an ISO date or date-time.
fn a_time(at: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(at).is_ok()
        || chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%dT%H:%M:%S%.f").is_ok()
        || chrono::NaiveDate::parse_from_str(at, "%Y-%m-%d").is_ok()
}

/// `carriedTurn`: one carried turn, checked field by field, or None; what it does not name is not kept.
pub fn carried_turn(value: &Value) -> Option<UsageTurn> {
    let row = value.as_object()?;
    let field = |key: &str| row.get(key).unwrap_or(&Value::Null);
    let at = short(field("at"), 40).filter(|at| a_time(at))?;
    let runtime = short(field("runtime"), 40)
        .filter(|r| r.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))?;
    let model = short(field("model"), 200)?;
    let conversation = short(field("conversation"), 200)?;
    // A number the line names must be a count: finite and not below zero. One it does not name is left out.
    let mut counts = [None::<f64>; 6];
    for (i, key) in ["inputTokens", "outputTokens", "cacheReadTokens", "cacheWriteTokens", "usd", "premiumRequests"].iter().enumerate() {
        match row.get(*key) {
            None => {}
            Some(v) => counts[i] = Some(v.as_f64().filter(|n| n.is_finite() && *n >= 0.0)?),
        }
    }
    let plan = match row.get("plan") {
        None => false,
        Some(Value::Bool(true)) => true,
        Some(_) => return None,
    };
    let tokens = |n: Option<f64>| n.map(|n| n as u64);
    Some(UsageTurn {
        at: at.to_owned(),
        runtime: runtime.to_owned(),
        model: model.to_owned(),
        conversation: conversation.to_owned(),
        input_tokens: tokens(counts[0]),
        output_tokens: tokens(counts[1]),
        cache_read_tokens: tokens(counts[2]),
        cache_write_tokens: tokens(counts[3]),
        usd: counts[4],
        premium_requests: counts[5],
        plan,
    })
}

/// `carriedUsage`: every carried turn in the file at `path`; none when there is no file, and a line that is not a turn
/// is left out.
pub fn carried_usage(path: &Path) -> Vec<UsageTurn> {
    let Ok(text) = fs::read_to_string(path) else { return Vec::new() };
    carried_usage_from_text(&text)
}

fn carried_usage_from_text(text: &str) -> Vec<UsageTurn> {
    text.split('\n')
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|row| carried_turn(&row))
        .collect()
}

/// The turns Usage adds up (index.ts USAGE_READ_CHANNEL): the ledgers' turns and what another computer carried here,
/// from Locust's data folder (Electron's, which the PC's numbers were carried into, and this app's own when it has one).
pub fn usage_turns_with_carried(store: &Store) -> Result<Vec<UsageTurn>, String> {
    let mut turns = usage_turns(store)?;
    let mut folders = vec![store.electron().to_path_buf()];
    if store.root() != store.electron() {
        folders.push(store.root().to_path_buf());
    }
    for folder in folders {
        turns.extend(carried_usage(&folder.join(USAGE_CARRIED_FILE)));
    }
    Ok(turns)
}

/// A desk read must distinguish an unreadable record from a genuinely
/// empty one. Use the same strict ledger read as policy spending, and the
/// ordinary carried-turn parser (malformed *rows* are ignored by Electron).
pub fn usage_turns_with_carried_readable(store: &Store) -> Result<Vec<UsageTurn>, String> {
    let mut turns = resolve_conversations(readable_usage(store, Links::Refused)?.into_iter().filter_map(|(id,records)| usage_turn_of(&id,&records)).collect());
    let mut folders = vec![store.electron().to_path_buf()];
    if store.root() != store.electron() {
        folders.push(store.root().to_path_buf());
    }
    for folder in folders {
        let path = folder.join(USAGE_CARRIED_FILE);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => {},
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            _ => return Err(USAGE_READ_FAIL.into()),
        }
        let real = folder.canonicalize().map_err(|_| USAGE_READ_FAIL.to_owned())?;
        let mut text = String::new();
        readable_file(&path,&real,Links::Refused)?.take(MAX_FILE + 1).read_to_string(&mut text).map_err(|_| USAGE_READ_FAIL.to_owned())?;
        if text.len() as u64 > MAX_FILE { return Err(USAGE_READ_FAIL.into()); }
        turns.extend(carried_usage_from_text(&text));
    }
    Ok(turns)
}

/// A ledger as it was when its turn was read. An append changes the length; on Unix the change time also tells a rewrite
/// of the same length whose old modification time was put back.
#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl Stamp {
    fn of(meta: &fs::Metadata) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Some(Self {
            len: meta.len(),
            modified: meta.modified().ok()?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
        })
    }
}

type TurnsOfAFolder = HashMap<String, (Stamp, Option<TurnRead>)>;

/// What each ledger gave when it was last read, by folder and mission. Hundreds of MB of history are read whole for a few
/// numbers a turn, and Team asks again every half minute: only a ledger that changed is read again.
static TURNS_READ: std::sync::LazyLock<std::sync::Mutex<HashMap<PathBuf, TurnsOfAFolder>>> = std::sync::LazyLock::new(Default::default);

#[cfg(test)]
thread_local! { static LEDGERS_OPENED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// Each mission's turn in one ledger folder; None for a ledger that holds none.
fn collect_folder_turns(dir: &Path) -> Result<Vec<(String, Option<TurnRead>)>, String> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let entries = fs::read_dir(dir).map_err(|_| USAGE_READ_FAIL.to_owned())?;
    // Taken out rather than held: nobody waits for this read, and one that runs beside it reads for itself.
    let mut before = crate::invariants::lock(&TURNS_READ).remove(dir).unwrap_or_default();
    let mut now = TurnsOfAFolder::new();
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|_| USAGE_READ_FAIL.to_owned())?;
        let path = entry.path();
        if !is_record(&path) {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        // Looked at before it is read: what is written meanwhile makes the next look a new one.
        let stamp = fs::metadata(&path).ok().and_then(|meta| Stamp::of(&meta));
        let turn = match before.remove(id).filter(|(was, _)| Some(*was) == stamp) {
            Some((_, turn)) => turn,
            None => {
                #[cfg(test)]
                LEDGERS_OPENED.set(LEDGERS_OPENED.get() + 1);
                let Some(records) = usage_turn_lines(&path) else {
                    continue;
                };
                usage_turn_of(id, &records)
            }
        };
        if let Some(stamp) = stamp {
            now.insert(id.to_owned(), (stamp, turn.clone()));
        }
        out.push((id.to_owned(), turn));
    }
    crate::invariants::lock(&TURNS_READ).insert(dir.to_owned(), now);
    Ok(out)
}

/// Every mission's turn over both ledgers, this app's copy of a mission winning over Electron's.
fn collect_usage_turns(store: &Store) -> Result<Vec<TurnRead>, String> {
    let native = collect_folder_turns(&store.root().join("mission-ledger"))?;
    let mut unique: HashMap<String, Option<TurnRead>> = collect_folder_turns(&electron_ledger(store))?.into_iter().collect();
    unique.extend(native);
    Ok(unique.into_values().flatten().collect())
}

fn event_usage_key(metadata: &Value, event: &Value) -> Option<String> {
    let adapter = event
        .get("sourceAdapter")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| metadata.get("runtime").and_then(Value::as_str).filter(|s| !s.is_empty()))?;
    let account = metadata
        .get("resolvedRouteId")
        .and_then(Value::as_str)
        .and_then(crate::agent_accounts::account_from_route);
    Some(crate::agent_accounts::usage_key(adapter, account))
}

/// Port of mission-history.ts `readingOfWarning`.
pub fn reading_of_warning(message: &str) -> Option<String> {
    let rest = message.strip_prefix("You've used ")?;
    let (pct, rest) = rest.split_once("% of your ")?;
    if pct.is_empty() || pct.len() > 3 || !pct.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (window, reset) = match rest.split_once(" window · resets ") {
        Some((w, r)) if !r.is_empty() && !r.bytes().any(|b| b.is_ascii_whitespace()) => (w, Some(r)),
        _ => (rest.strip_suffix(" window")?, None),
    };
    if window.is_empty() {
        return None;
    }
    Some(match reset {
        Some(r) => format!("{window} window {pct}% used · resets {r}"),
        None => format!("{window} window {pct}% used"),
    })
}

/// Port of mission-history.ts `limitedRuntimesFrom`, keyed by `agent_accounts::usage_key`.
pub fn limited_runtimes_from(missions: &[Vec<Value>]) -> HashMap<String, String> {
    crate::limits::limited_runtimes_from(missions)
}

pub fn limited_runtimes(store: &Store) -> HashMap<String, String> {
    crate::limits::limited_runtimes(store)
}

/// Port of mission-history.ts `usageWindowsFrom`, keyed by `agent_accounts::usage_key`.
pub fn usage_windows_from(missions: &[Vec<Value>]) -> HashMap<String, String> {
    let mut latest: HashMap<String, (String, String)> = HashMap::new();
    for records in missions {
        let Some(metadata) = records.iter().find_map(|r| {
            (r.get("recordType").and_then(Value::as_str) == Some("mission.created"))
                .then(|| r.get("metadata"))
                .flatten()
        }) else {
            continue;
        };
        for event in records.iter().filter_map(|r| r.get("event")) {
            let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
            let payload = &event["payload"];
            let said = if kind == "adapter.diagnostic"
                && payload.get("code").and_then(Value::as_str).is_some_and(|c| c.ends_with(".usage_window"))
            {
                payload.get("message").and_then(Value::as_str).map(str::to_owned)
            } else if kind == "route.limit_detected"
                && payload.get("kind").and_then(Value::as_str) == Some("temporary-rate-limit")
            {
                payload.get("message").and_then(Value::as_str).and_then(reading_of_warning)
            } else {
                None
            };
            let Some(said) = said else {
                continue;
            };
            let Some(at) = event.get("occurredAt").and_then(Value::as_str) else {
                continue;
            };
            let Some(key) = event_usage_key(metadata, event) else {
                continue;
            };
            let replace = latest.get(&key).is_none_or(|(prev, _)| at > prev.as_str());
            if replace {
                latest.insert(key, (at.to_owned(), said));
            }
        }
    }
    latest
        .into_iter()
        .map(|(k, (at, said))| (k, format!("{said} · from a run at {at}")))
        .collect()
}

fn reading_at(said: &str) -> &str {
    said.rsplit_once(" · from a run at ")
        .map(|(_, at)| at)
        .unwrap_or("")
}

/// A kept readings file as a map: Electron's flat `{runtime: reading}`, or an older `{windows: {...}}`.
fn kept_readings(path: &Path) -> Option<HashMap<String, String>> {
    let value = serde_json::from_str::<Value>(&fs::read_to_string(path).ok()?).ok()?;
    let map = value.get("windows").and_then(Value::as_object).or(value.as_object())?;
    Some(map.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned()))).collect())
}

/// Each agent's newest usage reading (Electron `rememberedUsageWindows`, 0.571): the readings kept in
/// `usage-readings.json` (this app's, and Electron's beside it), with a newer one from the mission ledgers taking each
/// agent's place. What comes out is kept in this app's file, so a reading outlives the conversation that said it.
/// Every ledger is read, so the first fill needs no backfill past the newest twenty.
pub fn usage_windows(store: &Store) -> HashMap<String, String> {
    let own = kept_readings(&store.root().join("usage-readings.json"));
    let merged = merge_usage_windows(store, own.as_ref());
    if own.as_ref() != Some(&merged) && !(own.is_none() && merged.is_empty()) {
        // Not kept this time: the reading shown is still right, and the next read tries again.
        let _ = store.save_json("usage-readings.json", &json!(merged));
    }
    merged
}

/// The door's read_usage uses the window's readings, without filling the window's on-disk cache.
pub(crate) fn usage_windows_read_only(store: &Store) -> HashMap<String, String> {
    let own = kept_readings(&store.root().join("usage-readings.json"));
    merge_usage_windows(store, own.as_ref())
}

fn merge_usage_windows(store: &Store, own: Option<&HashMap<String, String>>) -> HashMap<String, String> {
    let mut merged = own.cloned().unwrap_or_default();
    if let Some(kept) = kept_readings(&store.electron().join("usage-readings.json")) {
        for (key, text) in kept {
            if merged.get(&key).is_none_or(|before| reading_at(&text) >= reading_at(before)) {
                merged.insert(key, text);
            }
        }
    }
    let records = missions_with(store, USAGE_WINDOW_WORDS);
    for (key, said) in usage_windows_from(&records) {
        if merged.get(&key).is_none_or(|before| reading_at(&said) >= reading_at(before)) {
            merged.insert(key, said);
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    fn write_mission(dir: &Path, id: &str, lines: &[Value]) {
        fs::create_dir_all(dir).unwrap();
        let mut file = fs::File::create(dir.join(format!("{id}.jsonl"))).unwrap();
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
    }

    #[test]
    fn usage_turns_keep_only_the_lines_and_clocks_they_need() {
        let root = std::env::temp_dir().join(format!("usage-turn-bound-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let dir = store.root().join("mission-ledger");
        let mut lines = vec![json!({"recordType":"mission.created","metadata":{"runtime":"codex","model":"old","createdAt":"created"}})];
        for _ in 0..500 {
            lines.push(json!({"event":{"type":"message.delta","occurredAt":"message","payload":{"text":"large reply ".repeat(40)}}}));
        }
        for key in ["event", "failure", "checkpoint", "link", "check", "approval"] {
            let clock = if key == "checkpoint" { "createdAt" } else { "occurredAt" };
            let mut records = lines.clone();
            records.push(json!({key:{clock:key}}));
            write_mission(&dir, "m", &records);
            let kept = usage_turn_lines(&dir.join("m.jsonl")).unwrap();
            assert_eq!(kept.len(), 2);
            assert!(serde_json::to_string(&kept).unwrap().len() < 500);
            assert_eq!(usage_turns(&store).unwrap()[0].at, key);
        }
        lines.push(json!({"event":{"type":"run.completed","payload":{"resolvedModel":"resolved","usage":{"inputTokens":12,"usd":0.4}}}}));
        lines.push(json!({"event":{"type":"run.completed","occurredAt":"second","payload":{"usage":{"inputTokens":99}}}}));
        lines.push(json!({"approval":{"occurredAt":"last"}}));
        write_mission(&dir, "m", &lines);
        assert_eq!(usage_turn_lines(&dir.join("m.jsonl")).unwrap().len(), 3);
        let turn = usage_turns(&store).unwrap().remove(0);
        assert_eq!(TURN_RECORD_COUNT.get(), 3, "production usage_turns must use the bounded reader");
        assert_eq!(turn.at, "last");
        assert_eq!(turn.model, "resolved");
        assert_eq!(turn.input_tokens, Some(12));
        assert_eq!(turn.usd, Some(0.4));
        fs::remove_dir_all(root).unwrap();
    }

    fn created(runtime: &str, model: &str) -> Value {
        json!({"recordType":"mission.created","metadata":{"runtime":runtime,"model":model,"createdAt":"2026-11-01T00:00:00Z"}})
    }

    fn completed(tokens: u64) -> Value {
        json!({"event":{"type":"run.completed","occurredAt":"2026-11-02T00:00:00Z","payload":{"usage":{"inputTokens":tokens}}}})
    }

    /// Team asks for the month every half minute: a history nothing was added to is not read again (O115).
    #[test]
    fn only_a_ledger_that_changed_is_read_again() {
        let root = std::env::temp_dir().join(format!("usage-read-once-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let (dir, older) = (store.root().join("mission-ledger"), electron_ledger(&store));
        for (id, tokens) in [("m_a", 1), ("m_b", 2)] {
            write_mission(&dir, id, &[created("codex", "gpt"), completed(tokens)]);
        }
        write_mission(&older, "m_a", &[created("codex", "gpt"), completed(90)]);
        write_mission(&older, "m_old", &[created("claude", "m"), completed(4)]);
        let read = || {
            let opened = LEDGERS_OPENED.get();
            let mut tokens: Vec<_> = usage_turns(&store).unwrap().into_iter().filter_map(|t| t.input_tokens).collect();
            tokens.sort();
            (tokens, LEDGERS_OPENED.get() - opened)
        };
        assert_eq!(read(), (vec![1, 2, 4], 4), "every ledger once, and this app's copy of m_a wins");
        assert_eq!(read(), (vec![1, 2, 4], 0), "nothing changed, nothing is opened");
        let owned = LEDGERS_OPENED.get();
        assert_eq!(usage_turns_owned(&store, &json!({"m_a": "tm"}), false).unwrap().len(), 3);
        assert_eq!(LEDGERS_OPENED.get(), owned, "a teammate's month is added up from the same reads");

        // A turn that runs has no numbers yet; they come with the lines added to its ledger.
        write_mission(&dir, "m_c", &[created("codex", "gpt")]);
        assert_eq!(read(), (vec![1, 2, 4], 1));
        writeln!(fs::OpenOptions::new().append(true).open(dir.join("m_c.jsonl")).unwrap(), "{}", completed(8)).unwrap();
        assert_eq!(read(), (vec![1, 2, 4, 8], 1), "only the one that grew");

        // Written anew at the same length, with its old time put back.
        #[cfg(unix)]
        {
            let path = dir.join("m_b.jsonl");
            let was = fs::metadata(&path).unwrap();
            write_mission(&dir, "m_b", &[created("codex", "gpt"), completed(7)]);
            fs::File::options().write(true).open(&path).unwrap().set_modified(was.modified().unwrap()).unwrap();
            assert_eq!(fs::metadata(&path).unwrap().len(), was.len());
            assert_eq!(read(), (vec![1, 4, 7, 8], 1));
            write_mission(&dir, "m_b", &[created("codex", "gpt"), completed(2)]);
            assert_eq!(read(), (vec![1, 2, 4, 8], 1));
        }

        // One deleted here is gone from the numbers, and Electron's copy of another counts again.
        fs::remove_file(dir.join("m_b.jsonl")).unwrap();
        fs::remove_file(dir.join("m_a.jsonl")).unwrap();
        assert_eq!(read(), (vec![4, 8, 90], 0));
        assert!(!crate::invariants::lock(&TURNS_READ)[&dir].contains_key("m_b"), "and not kept");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_ledger_with_two_metadata_lines_reports_the_first() {
        let root = std::env::temp_dir().join(format!("usage-first-metadata-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let dir = store.root().join("mission-ledger");
        write_mission(&dir, "m", &[created("codex", "first-model"), created("claude", "second-model"), completed(7)]);
        let turns = usage_turns(&store).unwrap();
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].runtime, "codex");
        assert_eq!(turns[0].model, "first-model");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_ledger_over_the_file_cap_is_skipped() {
        let root = std::env::temp_dir().join(format!("usage-over-cap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let dir = store.root().join("mission-ledger");
        write_mission(&dir, "m", &[created("codex", "gpt"), completed(5)]);
        let path = dir.join("m.jsonl");
        assert_eq!(usage_turns(&store).unwrap().len(), 1, "under the cap the turn is read");
        // A sparse tail of zero bytes takes the file just past the cap without writing it out.
        fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(MAX_FILE + 1).unwrap();
        assert!(usage_turn_lines(&path).is_none());
        assert!(usage_turns(&store).unwrap().is_empty(), "a file over MAX_FILE must be skipped");
        fs::remove_dir_all(root).unwrap();
    }

    // A conversation handed to another teammate: what each of its turns cost is on whoever ran it.
    #[test]
    fn a_turn_costs_whoever_ran_it_not_whoever_the_conversation_began_with() {
        let root = std::env::temp_dir().join(format!("usage-owned-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let dir = store.root().join("mission-ledger");
        let follows = |before: &str| json!({"recordType":"mission.created","metadata":{"runtime":"claude","model":"m","continuesFrom":{"missionId":before}}});
        write_mission(&dir, "m_first", &[created("codex", "gpt"), completed(1)]);
        write_mission(&dir, "m_handed", &[follows("m_first"), completed(2)]);
        write_mission(&dir, "m_unowned", &[follows("m_handed"), completed(3)]);
        let owners = json!({"m_first": "tm_atlas", "m_handed": "tm_wren"});
        for readable in [false, true] {
            let mut turns: Vec<_> = usage_turns_owned(&store, &owners, readable).unwrap().into_iter().map(|t| (t.input_tokens, t.conversation)).collect();
            turns.sort();
            assert_eq!(turns, [(Some(1), "m_first".to_owned()), (Some(2), "m_handed".to_owned()), (Some(3), "m_first".to_owned())]);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn this_apps_ledger_wins_over_electrons_for_the_same_mission() {
        let root = std::env::temp_dir().join(format!("usage-native-wins-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        write_mission(&store.root().join("mission-ledger"), "same", &[created("claude", "native-model"), completed(11)]);
        write_mission(&root.join("electron/mission-ledger"), "same", &[created("codex", "electron-model"), completed(99)]);
        let turns = usage_turns(&store).unwrap();
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].runtime, "claude");
        assert_eq!(turns[0].model, "native-model");
        assert_eq!(turns[0].input_tokens, Some(11));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn remembered_limits_use_electron_filename_and_newest_reading() {
        let root = std::env::temp_dir().join(format!("usage-windows-{}", std::process::id()));
        fs::create_dir_all(root.join("native")).unwrap();
        fs::create_dir_all(root.join("electron")).unwrap();
        let newer = "5-hour window 20% used · from a run at 2026-11-10T12:00:00Z";
        fs::write(
            root.join("native/usage-readings.json"),
            json!({"codex":newer}).to_string(),
        )
        .unwrap();
        fs::write(root.join("electron/usage-readings.json"), json!({"codex":"5-hour window 80% used · from a run at 2026-11-09T12:00:00Z","claude":"week window 15% left"}).to_string()).unwrap();
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        assert_eq!(usage_windows(&store)["codex"], newer);
        assert_eq!(usage_windows(&store)["claude"], "week window 15% left");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn zero_cache_and_failed_turn_date_match_electron() {
        let created = json!({"recordType":"mission.created","metadata":{"runtime":"claude","model":"opus","createdAt":"2026-10-01T00:00:00Z"}});
        let failed = json!({"event":{"type":"run.failed","occurredAt":"2026-11-10T12:00:00Z"}});
        let read = usage_turn_of("m", &[created.clone(), failed]).unwrap();
        assert_eq!(read.turn.at, "2026-11-10T12:00:00Z");
        let done = json!({"event":{"type":"run.completed","occurredAt":"2026-11-10T12:00:00Z","payload":{"usage":{"inputTokens":100,"cacheReadTokens":0}}}});
        let read = usage_turn_of("m", &[created, done]).unwrap();
        assert_eq!(read.turn.cache_read_tokens, Some(0));
        assert_eq!(crate::usage::turn_tokens(&read.turn).cache_counted, 100);
    }

    #[test]
    fn reads_native_and_electron_and_chains_conversation() {
        let root = std::env::temp_dir().join(format!("locust-usage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let electron = root.join("electron");
        let native = root.join("native");
        fs::create_dir_all(electron.join("mission-ledger")).unwrap();
        fs::create_dir_all(native.join("mission-ledger")).unwrap();
        write_mission(
            &native.join("mission-ledger"),
            "root",
            &[
                json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":"root","runtime":"codex","model":"gpt","createdAt":"2026-11-01T00:00:00.000Z"}}),
                json!({"schemaVersion":27,"recordType":"mission.event","event":{"type":"run.completed","occurredAt":"2026-11-01T00:01:00.000Z","sequence":1,"payload":{"usage":{"billing":"subscription","inputTokens":10,"outputTokens":2},"resolvedModel":"gpt-6"}}}),
            ],
        );
        write_mission(
            &electron.join("mission-ledger"),
            "child",
            &[
                json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":"child","runtime":"claude","model":"opus","createdAt":"2026-11-02T00:00:00.000Z","continuesFrom":{"missionId":"root"}}}),
                json!({"schemaVersion":27,"recordType":"mission.event","event":{"type":"run.completed","occurredAt":"2026-11-02T00:01:00.000Z","sequence":1,"payload":{"usage":{"usd":0.5,"inputTokens":5,"outputTokens":1}}}}),
            ],
        );
        let store = Store::new(native, electron).unwrap();
        // Native wins if the same mission is present in both folders.
        fs::copy(
            store.root().join("mission-ledger/root.jsonl"),
            store.electron().join("mission-ledger/root.jsonl"),
        )
        .unwrap();
        let turns = usage_turns(&store).unwrap();
        assert_eq!(turns.len(), 2);
        let child = turns.iter().find(|t| t.runtime == "claude").unwrap();
        assert_eq!(child.conversation, "root");
        assert_eq!(child.usd, Some(0.5));
        let root_turn = turns.iter().find(|t| t.runtime == "codex").unwrap();
        assert!(root_turn.plan);
        assert_eq!(root_turn.model, "gpt-6");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn keeps_usage_and_exhausted_limits_separate_for_each_account() {
        let acc = "account_11111111111111111111111111111111";
        let missions = vec![
            vec![
                json!({
                    "recordType": "mission.created",
                    "metadata": {"missionId": "m_work", "runtime": "codex", "resolvedRouteId": format!("codex:gpt-5-account:{acc}")}
                }),
                json!({
                    "recordType": "mission.event",
                    "event": {"type": "route.limit_detected", "occurredAt": "2026-11-10T10:00:00Z", "sourceAdapter": "codex", "payload": {"kind": "quota-exhausted", "message": "Quota reached"}}
                }),
                json!({
                    "recordType": "mission.event",
                    "event": {"type": "adapter.diagnostic", "occurredAt": "2026-11-10T09:00:00Z", "sourceAdapter": "codex", "payload": {"code": "codex.usage_window", "message": "5-hour window 90% used"}}
                }),
            ],
            vec![
                json!({
                    "recordType": "mission.created",
                    "metadata": {"missionId": "m_default", "runtime": "codex", "resolvedRouteId": "codex:gpt-5-account:default"}
                }),
                json!({
                    "recordType": "mission.event",
                    "event": {"type": "run.completed", "occurredAt": "2026-11-10T11:00:00Z", "sourceAdapter": "codex", "payload": {}}
                }),
                json!({
                    "recordType": "mission.event",
                    "event": {"type": "route.limit_detected", "occurredAt": "2026-11-10T10:30:00Z", "sourceAdapter": "codex", "payload": {"kind": "temporary-rate-limit", "message": "You've used 15% of your 5-hour window"}}
                }),
            ],
        ];
        let work_key = crate::agent_accounts::usage_key("codex", Some(acc));
        let limited = limited_runtimes_from(&missions);
        assert_eq!(limited.get(&work_key).map(String::as_str), Some("Quota reached"));
        assert!(!limited.contains_key("codex"));

        let windows = usage_windows_from(&missions);
        assert_eq!(windows.get(&work_key).map(String::as_str), Some("5-hour window 90% used · from a run at 2026-11-10T09:00:00Z"));
        assert_eq!(windows.get("codex").map(String::as_str), Some("5-hour window 15% used · from a run at 2026-11-10T10:30:00Z"));
    }
}

#[cfg(test)]
#[path = "usage_carried_tests.rs"]
mod usage_carried_tests;

#[cfg(test)]
#[path = "usage_is_counted_tests.rs"]
mod usage_is_counted_tests;
