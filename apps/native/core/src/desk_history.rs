//! Browser history answers, projected as the window's IPC (mission-history.ts:267–375,
//! 844–863, 897–1005). The caller runs this on its desk worker. No files are
//! written; the only roots are the already selected profile's two ledgers.
//! In particular a browser is not handed a raw mission header, checkpoint,
//! provider evidence, or a path to read. A reply of unknown live state is
//! refused: the renderer treats absent liveMissionIds as an empty list.

use crate::{desk_host::DeskValue, engine_api::PresentationReads, ledger, store::Store};
use serde_json::{Map, Value, json};
use std::{collections::{HashMap, HashSet, VecDeque}, fs, io, path::{Path, PathBuf}, time::SystemTime};

const FULL_MISSIONS: usize = 20;
const LISTED_MISSIONS: usize = 2_000;
const RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const CHECKPOINTS: usize = 25;
const ANCESTORS: usize = 200;

fn unavailable(list: bool) -> DeskValue {
    DeskValue::Json(if list {
        json!({"ok":false,"error":{"code":"HISTORY_UNAVAILABLE","message":"Local mission history could not be read."}})
    } else {
        json!({"ok":false,"error":{"code":"MISSION_UNAVAILABLE","message":"That conversation could not be read from the local ledger."}})
    })
}

fn invalid() -> io::Error { io::Error::other("Unreadable mission ledger") }

/// Native's copy wins over Electron's read-only copy (native::find_ledger).
/// Symlinks are not mission files; no string sent by the browser is a path.
pub(crate) fn paths(store: &Store) -> io::Result<(HashMap<String, PathBuf>, HashSet<String>)> {
    let mut found = HashMap::new();
    let native = store.root().join("mission-ledger");
    store.ledger_dir()?;
    for dir in [store.electron().join("mission-ledger"), native] {
        match fs::symlink_metadata(&dir) {
            Ok(meta) if meta.is_dir() => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
            _ => return Err(invalid()),
        }
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_file() && path.extension().is_some_and(|ext| ext == "jsonl") {
                if let Some(id) = path.file_stem().and_then(|id| id.to_str()).filter(|id| ledger::safe_id(id)) {
                    found.insert(id.to_owned(), path);
                }
            }
        }
    }
    // These runs' answers belong to their panels; the browser has the
    // same hidden receipt as the native sidebar before a ledger is visible.
    let native_hidden: HashSet<_> = crate::panel_runs::PanelRuns::of_electron(store.root()).list_checked()?.into_iter().collect();
    for id in &native_hidden { found.remove(id); }
    Ok((found,native_hidden))
}

fn field_map(source: &Value, keys: &[&str]) -> Map<String, Value> {
    keys.iter().filter_map(|&key| source.get(key).map(|value| (key.to_owned(), value.clone()))).collect()
}
fn fields(source: &Value, keys: &[&str]) -> Value {
    Value::Object(field_map(source, keys))
}

fn starter(source: &Value) -> Option<Value> {
    let keys: &[&str] = match source["kind"].as_str()? {
        "mcp" => &["kind", "folder"],
        "relay" => &["kind", "hop"],
        "routine" => &["kind", "routineId", "step"],
        "terminal" => &["kind", "exchange"],
        "side" => &["kind", "of", "question"],
        "carry-on" => &["kind", "from", "folder"],
        "check-fix" => &["kind", "fix", "of", "command"],
        "resume" => &["kind", "epoch"],
        // Native-only origins are not a Resume (which would require an epoch).
        _ => return None,
    };
    let mut out = field_map(source, keys);
    if source["kind"] == "mcp" && source["via"] == "voice" {
        // This is the one via Electron projects, before the optional folder.
        out.shift_remove("folder");
        out.insert("via".into(), json!("voice"));
        if let Some(folder) = source.get("folder") { out.insert("folder".into(), folder.clone()); }
    }
    Some(Value::Object(out))
}

fn continuation(source: &Value) -> Option<Value> {
    if !source.is_object() { return None; }
    let mut out = field_map(source, &["missionId", "checkpointEpoch", "reason"]);
    if source["edited"] == true { out.insert("edited".into(), json!(true)); }
    for key in ["leftOut", "leftOutByYou"] {
        if source[key].as_array().is_some_and(|arr| !arr.is_empty()) {
            out.insert(key.into(), source[key].clone());
        }
    }
    Some(Value::Object(out))
}

/// The normalized event is public, not the unreviewed envelope of a record.
/// Its provider-specific raw evidence is not needed to draw a thread.
fn event_envelope(event: &Value, metadata: &Value, sequence: u64) -> bool {
    event["missionId"] == metadata["missionId"] && event["runId"] == metadata["runId"]
        && event["sourceAdapter"] == metadata["runtime"] && event["sequence"].as_u64() == Some(sequence)
        && event["id"].as_str().is_some_and(|s| !s.is_empty())
        && event["occurredAt"].as_str().is_some_and(valid_time)
        && event["payload"].is_object()
}
pub(crate) fn public_event(event: &Value, metadata: &Value, sequence: u64) -> Option<Value> {
    if !event_envelope(event, metadata, sequence) { return None; }
    let kind = event["type"].as_str()?;
    let keys: &[&str] = match kind {
        "run.started" => &["runtimeThreadId"],
        "plan.updated" => &["itemId", "plan", "final"],
        "message.delta" => &["itemId", "operation", "text", "final"],
        "step.started" | "step.completed" | "step.failed" =>
            &["stepKind", "itemId", "itemType", "status", "message", "durationMs"],
        "tool.started" | "tool.completed" | "tool.failed" =>
            &["itemId", "toolKind", "name", "command", "title", "background", "question", "output",
                "exitCode", "status", "patch", "durationMs", "parentItemId", "phase"],
        "route.limit_detected" => &["kind", "message"],
        // said, from and app: words given to a running turn, which the page draws as said (missionView.ts:3879).
        "adapter.diagnostic" => &["level", "code", "message", "terminal", "said", "from", "app"],
        "run.completed" => &["runtimeThreadId", "usage", "resolvedModel", "process"],
        "run.cancelled" => &["runtimeThreadId", "process"],
        "run.failed" => &["kind", "message", "runtimeThreadId", "sessionEnded", "runtimeTerminal", "process"],
        _ => return None,
    };
    let source = &event["payload"];
    if kind == "message.delta" && (!source["itemId"].is_string()
        || !matches!(source["operation"].as_str(), Some("append" | "replace"))
        || !source["text"].is_string() || !source["final"].is_boolean()) { return None; }
    let mut payload = field_map(source, keys);
    for (key, allowed) in [
        ("patch", &["text", "added", "removed", "truncated"][..]),
        ("question", &["question", "options", "multiSelect", "askedAtStep"][..]),
        ("process", &["exitCode", "signal", "stderr", "stderrTruncated", "recordCount", "inputDeliveryFailed",
            "outputLimitExceeded", "oversizedRecordsDropped", "forcedTerminationAttempted", "terminationUnconfirmed",
            "startedAt", "finishedAt"][..]),
    ] {
        if let Some(v) = payload.get_mut(key) { *v = fields(v, allowed); }
    }
    for key in ["plan", "output", "usage", "text", "message", "said", "command", "title", "patch", "question", "process"] {
        if let Some(v) = payload.get_mut(key) { redact_tree(v); }
    }
    if let Some(evidence) = source.get("evidence").filter(|v| v.is_object()) {
        let mut public = fields(evidence, &["transportSequence", "runtimeEventType", "redacted"]);
        // missionView.ts:5112–5117,5144–5146 read only this reported model
        // from a start. No other provider fields are public history data.
        if kind == "run.started" && let Some(model) = source["reportedModel"].as_str()
            .or_else(|| evidence["raw"]["model"].as_str()).filter(|s| !s.is_empty() && s.encode_utf16().count() <= 256) {
            public["raw"] = json!({"model":crate::secrets::redact_secrets(model)});
        }
        payload.insert("evidence".into(), public);
    } else if kind == "run.started" {
        let mut evidence = json!({"redacted":true});
        if let Some(model) = source["reportedModel"].as_str().filter(|s| !s.is_empty() && s.encode_utf16().count() <= 256) {
            evidence["raw"] = json!({"model":crate::secrets::redact_secrets(model)});
        }
        payload.insert("evidence".into(), evidence);
    }
    let mut out = field_map(event, &["id", "runId", "missionId", "sequence", "occurredAt", "sourceAdapter",
        "cliVersion", "requestedRouteId", "resolvedRouteId", "runtimeThreadId", "type"]);
    out.insert("payload".into(), Value::Object(payload));
    Some(Value::Object(out))
}

fn redact_tree(value: &mut Value) {
    match value {
        Value::String(text) => *text = crate::secrets::redact_secrets(text),
        Value::Array(items) => items.iter_mut().for_each(redact_tree),
        Value::Object(map) => for (key, value) in map {
            if crate::secrets::sensitive_key(key) { *value = json!("[redacted]"); }
            else { redact_tree(value); }
        },
        _ => {}
    }
}

fn valid_time(s: &str) -> bool { chrono::DateTime::parse_from_rfc3339(s).is_ok() }

/// shared/messageFragments.ts: join before the 3,000-event window. Preserve
/// the first fragment's envelope, the last fragment's final/replace state,
/// and the old Cursor multi-fragment exact-restatement repair.
fn join(events: Vec<Value>) -> Vec<Value> {
    struct Built { index: usize, key: String, text: String, final_: Value, pieces: usize }
    let mut open = HashMap::<String, usize>::new();
    let mut built = Vec::<Built>::new();
    let mut changed = false;
    for (index, event) in events.iter().enumerate() {
        if event["type"] != "message.delta" { continue; }
        let p = &event["payload"];
        let key = p["itemId"].as_str().unwrap_or_default();
        let text = p["text"].as_str().unwrap_or_default();
        if let Some(&i) = open.get(key) {
            let before = &mut built[i];
            changed = true;
            if p["operation"] == "replace" {
                before.text = text.to_owned();
                before.final_ = p["final"].clone();
                before.pieces += 1;
            } else if text.encode_utf16().count() > 1 && before.pieces > 1 && text == before.text {
                before.final_ = json!(true);
                open.remove(key);
            } else {
                before.text.push_str(text);
                before.final_ = p["final"].clone();
                before.pieces += 1;
            }
        } else {
            open.insert(key.to_owned(), built.len());
            built.push(Built { index, key: key.to_owned(), text: text.to_owned(), final_: p["final"].clone(), pieces: 1 });
        }
    }
    if !changed { return events; }
    let mut seen = HashMap::<String, usize>::new();
    let mut messages = HashMap::new();
    for message in built {
        let count = seen.entry(message.key.clone()).or_default();
        *count += 1;
        let item = if *count == 1 { message.key.clone() } else { format!("{}#{}", message.key, count) };
        messages.insert(message.index, (message, item));
    }
    events.into_iter().enumerate().filter_map(|(index, mut event)| {
        if event["type"] != "message.delta" { return Some(event); }
        let (message, id) = messages.remove(&index)?;
        if message.pieces > 1 || id != message.key {
            event["payload"]["itemId"] = json!(id);
            event["payload"]["operation"] = json!("replace");
            event["payload"]["text"] = json!(message.text);
            event["payload"]["final"] = message.final_;
        }
        Some(event)
    }).collect()
}

fn window(mut whole: Vec<Value>) -> (Vec<Value>, bool) {
    if whole.len() <= ledger::EVENT_WINDOW { return (whole, false); }
    let newest = whole.split_off(whole.len() - (ledger::EVENT_WINDOW - ledger::OPENING_EVENTS));
    whole.truncate(ledger::OPENING_EVENTS);
    whole.extend(newest);
    (whole, true)
}

fn messages(store: &Store) -> HashMap<String, crate::workroom::Message> {
    let mut out = HashMap::new();
    for room in [crate::workroom::Workroom::new(&store.electron().join(crate::workroom::FOLDER)),
        crate::workroom::Workroom::for_store(store)] {
        // mission-history.ts:851–856: a gone/unreadable peer remains a peer
        // link with text:null. Do not invent an answer for an unreadable one.
        for message in room.read().messages { out.insert(message.message_id.clone(), message); }
    }
    out
}

fn peer(link: &Value, messages: &HashMap<String, crate::workroom::Message>) -> Option<Value> {
    let id = link["messageId"].as_str()?;
    let direction = link["direction"].as_str()?;
    if !matches!(direction, "received" | "posted") { return None; }
    match messages.get(id) {
        None => {
            let unknown = json!({"teammateId":link["peerTeammateId"],"name":"a teammate"});
            let blank = json!({"teammateId":"","name":""});
            let (from, to) = if direction == "received" { (unknown, blank) } else { (blank, unknown) };
            Some(json!({"messageId":id,"direction":direction,"from":from,"to":to,"text":null,"at":link["occurredAt"]}))
        }
        Some(message) => Some(json!({"messageId":message.message_id,"direction":direction,
            "from":{"teammateId":message.from.teammate_id,"name":message.from.name,"missionId":message.from_mission},
            "to":{"teammateId":message.to.teammate_id,"name":message.to.name},"text":message.text,"at":message.posted_at})),
    }
}

struct Projected {
    mission: Value,
    /// Just the records the limit reader needs; raw transcript is not kept.
    readings: Vec<Value>,
    issues: usize,
}

enum Loaded { Row(Projected), Unreadable(usize), Hidden }
impl Loaded {
    fn row(self) -> io::Result<Projected> { match self { Self::Row(row) => Ok(row), Self::Unreadable(_) | Self::Hidden => Err(invalid()) } }
}

fn projected(path: &Path, id: &str, messages: &HashMap<String, crate::workroom::Message>, full: bool) -> io::Result<Loaded> {
    if !fs::symlink_metadata(path)?.is_file() { return Err(invalid()); }
    let recovered = ledger::read_ledger(path)?;
    if recovered.unreadable { return Ok(Loaded::Unreadable(recovered.issues.len().max(1))); }
    let mut issues = recovered.issues.len();
    let mut records = recovered.records.into_iter();
    let header = records.next().ok_or_else(invalid)?;
    let m = &header["metadata"];
    // The atomic first record is a second durable proof. If the small
    // panel index is lost, never offer the internal diff prompt as chat.
    if crate::panel_runs::is_hidden(m["startedBy"]["kind"].as_str()) { return Ok(Loaded::Hidden); }
    // The local file name and this record's own identity must agree.
    if m["missionId"].as_str() != Some(id)
        || !m["runId"].as_str().is_some_and(ledger::safe_id)
        || !["workspaceId", "prompt", "runtime", "model", "requestedRouteId", "resolvedRouteId", "sandbox", "createdAt"]
            .iter().all(|key| m[*key].is_string())
        || !m["cliVersion"].is_null() && !m["cliVersion"].is_string()
        || !m["createdAt"].as_str().is_some_and(valid_time) { return Ok(Loaded::Unreadable(issues + 1)); }
    let mut readings = vec![fields(&header, &["recordType", "metadata"])];
    let mut events = Vec::new();
    let mut event_count = 0u64;
    let mut checkpoints = VecDeque::new();
    let mut peers = Vec::new();
    let mut check = None;
    let mut failure = None;
    let mut updated = m["createdAt"].clone();
    for record in records {
        match record["recordType"].as_str() {
            Some("mission.event") => {
                let source = &record["event"];
                // A Native-only setting was recorded in this event stream.
                // The Electron browser does not draw it, but it cannot
                // swallow the turns/receipts that come afterwards.
                if source["type"] == "context.auto_compact_changed" && event_envelope(source, m, event_count + 1) {
                    event_count += 1;
                    updated = source["occurredAt"].clone();
                    continue;
                }
                let Some(event) = public_event(source, m, event_count + 1) else {
                    issues += 1;
                    break;
                };
                event_count += 1;
                // Native append_events stamps its envelope on append,
                // and late approval notes can carry their earlier time.
                // The browser uses the event's own clock, as Electron does.
                updated = event["occurredAt"].clone();
                if matches!(event["type"].as_str(), Some("route.limit_detected" | "run.completed" | "adapter.diagnostic")) {
                    readings.push(json!({"event":fields(&event,&["type","occurredAt","sourceAdapter","payload"])}));
                }
                events.push(event);
                continue;
            }
            Some("mission.checkpoint") => {
                let cp = &record["checkpoint"];
                let mut checkpoint = fields(cp, &["epoch", "reason", "resumeSafety", "safetyReason", "createdAt"]);
                checkpoint["unsettledActions"] = json!(cp["unsettledActions"].as_array().into_iter().flatten()
                    .map(|action| fields(action, &["itemId", "name"])).collect::<Vec<_>>());
                if checkpoints.len() >= CHECKPOINTS { checkpoints.pop_front(); }
                checkpoints.push_back(checkpoint);
            }
            Some("mission.peer") => if let Some(p) = peer(&record["link"], messages) { peers.push(p); },
            Some("mission.edit_check") => check = Some(fields(&record["check"], &["command", "outcome", "newLines", "unchanged", "first"])),
            Some("mission.host_failure") => if let Some((message, _)) = ledger::host_failure(&record) { failure = Some(message.to_owned()); },
            _ => {}
        }
        if record["occurredAt"].as_str().is_some_and(valid_time) { updated = record["occurredAt"].clone(); }
    }
    let phase = events.iter().rev().find_map(|event| match event["type"].as_str() {
        Some("run.completed") => Some("completed"),
        Some("run.cancelled") => Some("cancelled"),
        Some("run.failed") => Some("failed"),
        _ => None,
    }).unwrap_or(if failure.is_some() { "failed" } else { "interrupted" });

    let count = event_count;
    let money = events.iter().find(|e| e["type"] == "run.completed")
        .map(|e| crate::spend::money_of_usage(&e["payload"]["usage"]).0);
    let whole = join(events);
    let waiting = if phase == "completed" { crate::needs_you::open_question(&whole) } else { None };
    let (events, truncated) = window(whole);
    // Preserve the field order of the IPC projection for the digest.
    let mut out = Map::new();
    if let Some(waiting) = waiting { out.insert("waitingQuestion".into(), json!(waiting)); }
    out.extend(field_map(m, &["missionId", "runId", "workspaceId", "prompt", "runtime", "model",
        "requestedRouteId", "resolvedRouteId", "cliVersion", "sandbox", "mode", "createdAt"]));
    out.entry("cliVersion").or_insert(Value::Null);
    out.insert("lastUpdatedAt".into(), updated);
    out.insert("phase".into(), json!(phase));
    out.insert("events".into(), if full { json!(events) } else { json!([]) });
    out.insert("eventCount".into(), json!(count));
    if let Some(money) = money {
        let mut said = Map::new();
        if let Some(n) = money.usd { said.insert("usd".into(), crate::runtime::events::num(n)); }
        if let Some(n) = money.premium_requests { said.insert("premiumRequests".into(), crate::runtime::events::num(n)); }
        if !said.is_empty() { out.insert("money".into(), Value::Object(said)); }
    }
    out.insert("eventsTruncated".into(), json!(truncated));
    if let Some(failure) = failure { out.insert("hostFailureMessage".into(), json!(failure)); }
    out.insert("integrityIssueCount".into(), json!(issues));
    out.insert("checkpoints".into(), json!(checkpoints));
    out.insert("peerMessages".into(), json!(peers));
    if let Some(check) = check { out.insert("editCheck".into(), check); }
    if let Some(c) = continuation(&m["continuesFrom"]) { out.insert("continuesFrom".into(), c); }
    if let Some(s) = starter(&m["startedBy"]) { out.insert("startedBy".into(), s); }
    Ok(Loaded::Row(Projected { mission: Value::Object(out), readings, issues }))
}

/// A cache hint, not a credential (mission-history.ts:447–469).
fn digest(json: &str) -> String {
    ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, json.as_bytes()).as_ref().iter().take(12)
        .map(|b| format!("{b:02x}")).collect()
}
fn known(args: &[DeskValue]) -> Option<&Map<String, Value>> {
    let Some(DeskValue::Json(Value::Object(map))) = args.first() else { return None; };
    if map.is_empty() || map.len() > 1_000 || map.iter().any(|(id, digest)|
        id.encode_utf16().count() > 200 || !digest.as_str().is_some_and(|s| (1..=64).contains(&s.encode_utf16().count()))) {
        return None;
    }
    Some(map)
}

fn list(store: &Store, workspace: &Path, presentation: &PresentationReads, args: &[DeskValue]) -> io::Result<DeskValue> {
    let live = presentation.live_mission_ids.as_ref().ok_or_else(invalid)?;
    let (paths,mut hidden) = paths(store)?;
    let peers = messages(store);
    let mut files = Vec::with_capacity(paths.len());
    let (mut issues, mut unreadable) = (0usize, 0usize);
    // One file that went or cannot be opened costs its own row, never the whole history.
    for (id, path) in &paths {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() => files.push((metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH), id, path)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {} // deleted since the folder was listed
            _ => { unreadable += 1; issues += 1; }
        }
    }
    // The ledger's listing cap applies to files before reading.
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let mut total = files.len();
    let mut rows = Vec::new();
    for (_, id, path) in files.into_iter().take(LISTED_MISSIONS) {
        match projected(path, id, &peers, false) {
            Ok(Loaded::Row(row)) => { issues += row.issues; rows.push(row.mission); }
            Ok(Loaded::Unreadable(count)) => { unreadable += 1; issues += count; }
            Ok(Loaded::Hidden) => { hidden.insert(id.clone()); total=total.saturating_sub(1); }
            Err(e) if e.kind() == io::ErrorKind::NotFound => total=total.saturating_sub(1),
            Err(_) => { unreadable += 1; issues += 1; }
        }
    }
    // An unreadable profile is not the same answer as an empty one.
    if rows.is_empty() && unreadable != 0 { return Err(invalid()); }
    rows.sort_by(|a, b| b["lastUpdatedAt"].as_str().cmp(&a["lastUpdatedAt"].as_str())
        .then_with(|| a["missionId"].as_str().cmp(&b["missionId"].as_str())));
    let listed = rows.len();
    let mut readings = std::collections::BTreeMap::new();
    let mut used = 0;
    let mut budget_full = true;
    let known = known(args);
    // A running conversation is always whole, and goes first: the page is told its next words live, and never asks for
    // it while it runs. A row without its events would hold those words back until the feed gave up on every reply.
    let running: HashSet<&str> = live.iter().map(String::as_str).collect();
    let mut order: Vec<(bool, usize)> = rows.iter().enumerate()
        .map(|(at, row)| (row["missionId"].as_str().is_some_and(|id| running.contains(id)), at))
        .filter(|&(runs, at)| runs || at < FULL_MISSIONS)
        .collect();
    order.sort_by_key(|&(runs, at)| (!runs, at));
    for (runs, at) in order {
        let id = rows[at]["missionId"].as_str().ok_or_else(invalid)?.to_owned();
        // Gone since the loop above: its short row stays.
        let Ok(whole) = projected(&paths[&id], &id, &peers, true).and_then(Loaded::row) else { continue; };
        readings.insert(at, whole.readings);
        // Always include the first whole record, even if it alone is big.
        // Rows beyond the byte budget stay present, only their events empty.
        let serialized = whole.mission.to_string();
        if !runs && used > 0 && used + serialized.len() > RESPONSE_BYTES { budget_full = false; }
        if !runs && !budget_full { continue; }
        used += serialized.len();
        let digest = digest(&serialized);
        let kept = known.and_then(|map| map.get(&id)).and_then(Value::as_str) == Some(digest.as_str());
        let row = &mut rows[at];
        *row = whole.mission;
        row["digest"] = json!(digest);
        if kept { row["events"] = json!([]); row["eventsKept"] = json!(true); }
    }
    let recent_readings: Vec<_> = readings.into_values().collect(); // newest first

    // Identity-only ancestors survive the listing cap (mission-history.ts:513–543).
    let mut seen: HashSet<String> = rows.iter().filter_map(|m| m["missionId"].as_str().map(str::to_owned)).collect();
    let mut wanted: VecDeque<String> = rows.iter().filter_map(|m| m["continuesFrom"]["missionId"].as_str().map(str::to_owned)).collect();
    let mut reads = 0;
    while let Some(id) = wanted.pop_front() {
        if reads >= ANCESTORS { break; }
        if !seen.insert(id.clone()) { continue; }
        reads += 1;
        if let Some(path) = paths.get(&id) && let Ok(Loaded::Row(ancestor)) = projected(path, &id, &peers, false) {
            if let Some(parent) = ancestor.mission["continuesFrom"]["missionId"].as_str() { wanted.push_back(parent.to_owned()); }
            rows.push(ancestor.mission);
        }
    }
    let mut seen_live = HashSet::new();
    let live: Vec<_> = live.iter().filter(|id| !hidden.contains(*id) && seen_live.insert(*id)).collect();
    let mut data = json!({"missions":rows,
        "currentWorkspaceId":crate::people::workspace_id(workspace),"issueCount":issues,"unreadableCount":unreadable,
        "limitedRuntimes":crate::limits::limited_runtimes_from(&recent_readings),
        "usageWindows":crate::usage_ledger::usage_windows_read_only(store),
        "liveMissionIds":live});
    if total > listed { data["totalMissions"] = json!(total); data["listedMissions"] = json!(listed); }
    Ok(DeskValue::Json(json!({"ok":true,"data":data})))
}

fn one(store: &Store, args: &[DeskValue]) -> io::Result<DeskValue> {
    let Some(DeskValue::Json(Value::String(id))) = args.first() else { return Err(invalid()); };
    if !ledger::safe_id(id) { return Err(invalid()); }
    let (paths,_) = paths(store)?;
    let path = paths.get(id).ok_or_else(invalid)?;
    let mut mission = projected(path, id, &messages(store), true)?.row()?.mission;
    mission["digest"] = json!(digest(&mission.to_string()));
    Ok(DeskValue::Json(json!({"ok":true,"data":{"mission":mission}})))
}

/// Registered only behind DeskHost's access checks. These are the exact IPC
/// refusal envelopes, not an empty history on an unknown owner or disk read.
pub fn read(store: &Store, workspace: &Path, presentation: Option<&PresentationReads>, channel: &str, args: &[DeskValue]) -> Result<DeskValue, String> {
    match channel {
        "mission-history:list" => Ok(presentation.and_then(|p| list(store, workspace, p, args).ok()).unwrap_or_else(|| unavailable(true))),
        "mission-history:read" => Ok(one(store, args).unwrap_or_else(|_| unavailable(false))),
        _ => Err("That is not a mission history read.".into()),
    }
}

#[cfg(test)]
#[path = "desk_history_tests.rs"]
mod tests;
