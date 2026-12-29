//! Durable queue file — port of `main/queued-message-store.ts`.
//! Lives only under the native data folder (`Store`).

use crate::composer::queue::{Origin, QueuedRow};
use crate::store::Store;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const SCHEMA_VERSION: u64 = 1;

// The managed window writer, the browser append and a synchronous
// restoration can change one profile's queue from separate processes.
// Store::hold_queue_writes uses the same OS lock as other durable indexes.

static ID_TICK: AtomicU64 = AtomicU64::new(1);

pub fn new_queue_id() -> String {
    let n = ID_TICK.fetch_add(1, Ordering::Relaxed);
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("q-{ms}-{}-{n}", std::process::id())
}

/// The nonce keeps concurrent starts apart; the non-authoritative origin is only
/// for offering saved words back held after the window loses its live run table.
pub(crate) fn starting_key(origin: &str) -> String {
    format!("pending-start:{}:{origin}", new_queue_id())
}

/// Home's box belongs to nobody, whose key carries an `@`. The file's keys never do: Electron, and a Locust from
/// before this, refuse the whole file for one. So it is written without, in words no teammate's id can be.
const NOBODY: (&str, &str) = ("pending:@ledger", "pending::ledger");

fn key_in_file(key: &str) -> String { key.replace(NOBODY.0, NOBODY.1) }
fn key_from_file(key: &str) -> String { key.replace(NOBODY.1, NOBODY.0) }

pub(crate) fn recover_starting_keys(rows: &mut [QueuedRow]) {
    for row in rows {
        let Some((nonce, origin)) = row.key.strip_prefix("pending-start:")
            .and_then(|rest| rest.split_once(':')) else { continue; };
        if !nonce.starts_with("q-") || !(origin.starts_with("pending:")
            || (row.cloud_runtime.is_some() && locust_core::ledger::safe_id(origin))) { continue; }
        row.key = origin.to_owned();
        // A crash can happen before or after the host starts it: never dispatch on a guess.
        row.restored = true;
        if row.cloud_runtime.is_some() {
            row.held = Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE.into());
        }
    }
}

pub fn queue_path(store: &Store) -> io::Result<PathBuf> {
    store.queued_messages_path()
}

/// Strict parse of Electron's `{ schemaVersion: 1, rows }` file.
pub fn parse_queued_file(text: &str) -> Result<Vec<QueuedRow>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|_| "Invalid queue file".to_string())?;
    let obj = value
        .as_object()
        .ok_or_else(|| "Invalid queue file".to_string())?;
    if obj.get("schemaVersion").and_then(|v| v.as_u64()) != Some(SCHEMA_VERSION) {
        return Err("Invalid queue version".into());
    }
    let rows = obj
        .get("rows")
        .ok_or_else(|| "Invalid queue file".to_string())?;
    saved_queued_messages(rows)
}

fn saved_issue(value: Option<&serde_json::Value>) -> Option<serde_json::Value> {
    locust_core::github_issues::StartedIssue::from_json(value?).map(|issue| issue.to_json())
}

pub fn saved_queued_messages(value: &serde_json::Value) -> Result<Vec<QueuedRow>, String> {
    let arr = value
        .as_array()
        .ok_or_else(|| "Invalid queue".to_string())?;
    if arr.len() > 256 {
        return Err("Invalid queue".into());
    }
    arr.iter()
        .map(|entry| {
            let row = entry
                .as_object()
                .ok_or_else(|| "Invalid queue row".to_string())?;
            let id = row
                .get("id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 256)
                .ok_or_else(|| "Invalid queue row".to_string())?
                .to_owned();
            let key = row
                .get("key")
                .and_then(|v| v.as_str())
                .filter(|s| {
                    !s.is_empty()
                        && s.len() <= 128
                        && s.chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':' || c == '-')
                })
                .map(key_from_file)
                .ok_or_else(|| "Invalid queue row".to_string())?;
            let text = row
                .get("text")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty() && s.encode_utf16().count() <= 8_000)
                .ok_or_else(|| "Invalid queue row".to_string())?
                .to_owned();
            let attachments = match row.get("attachments") {
                None => Vec::new(),
                Some(v) => {
                    let list = v
                        .as_array()
                        .ok_or_else(|| "Invalid queue attachments".to_string())?;
                    if list.len() > 32 {
                        return Err("Invalid queue attachments".into());
                    }
                    list.iter()
                        .map(|p| {
                            p.as_str()
                                .filter(|s| !s.is_empty() && s.encode_utf16().count() <= 4096)
                                .map(str::to_owned)
                                .ok_or_else(|| "Invalid queue attachments".to_string())
                        })
                        .collect::<Result<Vec<_>, _>>()?
                }
            };
            Ok(QueuedRow {
                id,
                key,
                text,
                origin: Origin::Person,
                attachments,
                issue: saved_issue(row.get("issue")),
                restored: true,
                held: if row.get("uncertainStart")==Some(&serde_json::Value::Bool(true)){Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE.to_owned())}
                    else if row.get("unfinishedEdit")==Some(&serde_json::Value::Bool(true)){Some(crate::composer::queue::QUEUE_EDIT_RECOVERY_NOTE.to_owned())}else{None},
                retry_at: None,
                wait_for: row.get("waitFor").and_then(|v| v.as_str()).filter(|s| {
                    !s.is_empty() && s.len() <= 128 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '-'))
                }).map(key_from_file),
                tries: None,
                cloud_runtime: match row.get("cloudRuntime") {
                    None => None,
                    Some(v) => Some(v.as_str().filter(|r| matches!(*r, "codex" | "claude" | "opencode")).ok_or("Invalid queued cloud runtime")?.to_owned()),
                },
                cloud_after: match row.get("cloudAfter") {
                    None => None,
                    Some(v) if row.contains_key("cloudRuntime") => Some(v.as_str().filter(|id| locust_core::ledger::safe_id(id)).ok_or("Invalid queued cloud mission")?.to_owned()),
                    _ => return Err("Invalid queued cloud mission".into()),
                },
            })
        })
        .collect()
}

pub fn serialize_queued(rows: &[QueuedRow]) -> Result<String, String> {
    let person: Vec<_> = rows
        .iter()
        .filter(|r| r.origin == Origin::Person)
        .map(|r| {
            let mut obj = serde_json::json!({
                "id": r.id,
                "key": key_in_file(&r.key),
                "text": r.text,
            });
            if r.held.as_deref() == Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE) {
                obj["uncertainStart"] = serde_json::json!(true);
            }
            if r.held.as_deref()==Some(crate::composer::queue::QUEUE_EDIT_RECOVERY_NOTE){obj["unfinishedEdit"]=serde_json::json!(true);}
            if let Some(runtime) = &r.cloud_runtime { obj["cloudRuntime"] = serde_json::json!(runtime); }
            if let Some(after) = &r.cloud_after { obj["cloudAfter"] = serde_json::json!(after); }
            if let Some(wait_for) = &r.wait_for {
                obj["waitFor"] = serde_json::json!(key_in_file(wait_for));
            }
            if let Some(issue) = &r.issue {
                obj["issue"] = issue.clone();
            }
            if !r.attachments.is_empty() {
                obj["attachments"] = serde_json::json!(r.attachments);
            }
            obj
        })
        .collect();
    saved_queued_messages(&serde_json::Value::Array(person.clone()))?;
    let text = serde_json::to_string(&serde_json::json!({
        "schemaVersion": SCHEMA_VERSION,
        "rows": person,
    }))
    .map_err(|e| e.to_string())?;
    if text.len() > MAX_BYTES {
        return Err("Queue too large".into());
    }
    Ok(text)
}

/// Read the ordinary visible queue. Dispatch receipts share the same atomic
/// file, but only opening a window recovers them into held visible rows.
fn read_file(store: &Store) -> Result<(Vec<QueuedRow>, Vec<QueuedRow>), String> {
    let path = queue_path(store).map_err(|e| e.to_string())?;
    match std::fs::read_to_string(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((Vec::new(), Vec::new())),
        Err(e) => Err(e.to_string()),
        Ok(text) => {
            if text.len() > MAX_BYTES { return Err("Queue too large".into()); }
            let rows = parse_queued_file(&text)?;
            let value: serde_json::Value = serde_json::from_str(&text).map_err(|_| "Invalid queue file")?;
            let dispatches = value.get("dispatching").map(saved_queued_messages).transpose()?.unwrap_or_default();
            Ok((rows, dispatches))
        }
    }
}

#[cfg(test)]
pub fn read_queue(store: &Store) -> Result<Vec<QueuedRow>, String> {
    Ok(read_file(store)?.0)
}

/// A browser cannot turn a reserved, possibly-already-sent packet into an
/// ordinary local queued message. Reading the file does not recover or write it.
pub(crate) fn read_for_desk(store: &Store) -> Result<Vec<QueuedRow>, String> {
    let (rows, dispatches)=read_file(store)?;
    if !dispatches.is_empty(){return Err(if dispatches.iter().all(|r|r.held.as_deref()==Some(crate::composer::queue::QUEUE_EDIT_RECOVERY_NOTE)){"The queue has an unfinished edit. Open Locust on your computer to review it."}else{"The queue has a message whose send was not confirmed. Open Locust on your computer to review it."}.into());}
    Ok(rows)
}

/// Opening after a lost answer preserves the exact removed rows, always held.
/// Deduplicate the original IDs if removal had not committed yet (or a refusal
/// had already copied them back). Clear the journal in the same atomic write.
pub(crate) fn recover_queue(store: &Store) -> Result<Vec<QueuedRow>, String> {
    let _write = store.hold_queue_writes(true)?;
    let (mut rows, mut dispatches) = read_file(store)?;
    if dispatches.is_empty() { return Ok(rows); }
    let mut leases = std::collections::HashMap::new();
    for entry in &dispatches {
        if leases.contains_key(&entry.key) { continue; }
        let lease = match store.hold_queue_dispatch(&entry.key) {
            Ok(lease) => Some(lease),
            Err(why) if why.starts_with("Another Locust is saving this data.") => None,
            Err(why) => return Err(why),
        };
        leases.insert(entry.key.clone(), lease);
    }
    let (mut recovered, pending): (Vec<_>, Vec<_>) = dispatches.drain(..)
        .partition(|entry|leases.get(&entry.key).is_some_and(Option::is_some));
    if recovered.is_empty() { return Ok(rows); }
    rows.retain(|row| !recovered.iter().any(|entry| entry.id == row.id));
    for row in &mut recovered {
        if row.held.as_deref()!=Some(crate::composer::queue::QUEUE_EDIT_RECOVERY_NOTE){row.held = Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE.into());}
    }
    recovered.append(&mut rows);
    write_file(store, &recovered, &pending)?;
    Ok(recovered)
}

/// Write the rows which remain and their removed originals together, before
/// dispatch. No intermediate durable file can lose the original words.
#[cfg(test)]
pub(crate) fn write_dispatch(store: &Store, rows: &[QueuedRow], originals: &[QueuedRow]) -> Result<(), String> {
    let _write = store.hold_queue_writes(true)?;
    let (_, mut pending) = read_file(store)?;
    for original in originals {
        if !pending.iter().any(|row| row.id == original.id) { pending.push(original.clone()); }
    }
    write_file(store, rows, &pending).map(|_| ())
}

/// A verified admission clears only its own original IDs, not unrelated sends.
pub(crate) fn finish_dispatch(store: &Store, ids: &[String]) -> Result<(), String> {
    let _write = store.hold_queue_writes(true)?;
    let (rows, mut pending) = read_file(store)?;
    pending.retain(|row| !ids.contains(&row.id));
    write_file(store, &rows, &pending).map(|_| ())
}

/// A normal edit preserves pending receipts. If a receipt has already put
/// its words back in the ordinary queue, keep the uncertainty in that row and
/// settle the journal in the same write (subsequent Edit/Send acts on that row).
pub fn write_queue(store: &Store, rows: &[QueuedRow]) -> Result<Vec<QueuedRow>, String> {
    let _write = store.hold_queue_writes(false)?;
    let (_, mut pending) = read_file(store)?;
    let mut saved = rows.to_vec();
    for row in &mut saved {
        if pending.iter().any(|entry| entry.id == row.id) {
            // A restored explicit refusal or busy retry is known not to have
            // started; its hold/retry stays as today. A row restored without
            // either proof is uncertain until a person presses Send.
            if row.held.is_none() && row.retry_at.is_none() {
                row.held = Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE.into());
            }
            pending.retain(|entry| entry.id != row.id);
        }
    }
    write_file(store, &saved, &pending)?;
    Ok(saved.into_iter().filter(|r| r.origin == Origin::Person).collect())
}

/// Compare the persisted fields, not transient retry/held state. A local
/// caller's observed list is an edit baseline, never authority to replace
/// rows that another window saved after that observation.
fn durable_row(row: &QueuedRow) -> Result<String, String> {
    serialize_queued(std::slice::from_ref(row))
}

pub(crate) const QUEUE_CHANGED: &str = "Saved messages changed in another Locust window. Review them before trying again.";

fn validate_unique(rows: &[QueuedRow]) -> Result<(), String> {
    let mut ids = std::collections::HashSet::new();
    if rows.iter().filter(|r| r.origin == Origin::Person).any(|r| !ids.insert(&r.id)) {
        return Err(QUEUE_CHANGED.into());
    }
    Ok(())
}

/// Apply only the current window's changes to the list it has seen. Unseen
/// disk rows keep their words; rows which disappeared in the meantime stay
/// gone. A conflicting mutation refuses the whole transaction.
fn merge_observed(
    disk: &[QueuedRow], pending: &[QueuedRow], before: &[QueuedRow],
    after: &[QueuedRow], returning: &[String],
) -> Result<Vec<QueuedRow>, String> {
    for rows in [disk, pending, before, after] { validate_unique(rows)?; }
    let mut result = Vec::new();
    for row in after {
        if row.origin != Origin::Person {
            result.push(row.clone());
            continue;
        }
        let old = before.iter().find(|r| r.id == row.id);
        let now = disk.iter().find(|r| r.id == row.id);
        let reserved = pending.iter().any(|r| r.id == row.id);
        if let Some(old) = old {
            if durable_row(old)? == durable_row(row)? {
                // No edit. Keep the current disk version (or its absence),
                // preserving local transient state when the bytes still match.
                if let Some(now) = now {
                    result.push(if durable_row(now)? == durable_row(row)? { row.clone() } else { now.clone() });
                }
                continue;
            }
            if reserved || now.map(durable_row).transpose()?.as_ref() != Some(&durable_row(old)?) {
                return Err(QUEUE_CHANGED.into());
            }
        } else if now.is_some() || (reserved && !returning.contains(&row.id)) {
            return Err(QUEUE_CHANGED.into());
        }
        result.push(row.clone());
    }
    for old in before.iter().filter(|r| r.origin == Origin::Person && !after.iter().any(|a| a.id == r.id)) {
        // A stale remove is not authority to dispatch the old words again.
        if pending.iter().any(|r| r.id == old.id)
            || disk.iter().find(|r| r.id == old.id).map(durable_row).transpose()?.as_ref() != Some(&durable_row(old)?)
        {
            return Err(QUEUE_CHANGED.into());
        }
    }
    // Keep the disk's relative order, including recovered uncertain rows that
    // did not exist in before. In the no-concurrency case the requested order
    // itself is authoritative (a refused send can return to the front).
    if serialize_queued(disk)? == serialize_queued(before)? { return Ok(result); }
    let mut ordered = Vec::new();
    for current in disk {
        if let Some(at) = result.iter().position(|r| r.id == current.id) {
            let preceding = result[..at].iter().filter(|r| !disk.iter().any(|d| d.id == r.id)).cloned().collect::<Vec<_>>();
            // Do not insert a new row ahead of an unseen earlier disk row.
            for row in preceding {
                if !ordered.iter().any(|r: &QueuedRow| r.id == row.id) { ordered.push(row); }
            }
            ordered.push(result[at].clone());
        } else if !before.iter().any(|r| r.id == current.id) {
            ordered.push(current.clone());
        }
    }
    for row in result {
        if !ordered.iter().any(|r| r.id == row.id) { ordered.push(row); }
    }
    Ok(ordered)
}

/// The observed edit and its durable dispatch reserve share the transaction
/// gate. Only the caller's own acknowledged reservation may be returned.
pub(crate) fn write_observed(
    store: &Store, before: &[QueuedRow], after: &[QueuedRow],
    originals: Option<&[QueuedRow]>, returning: &[String], wait: bool,
) -> Result<Vec<QueuedRow>, String> {
    write_observed_with_refusal(store,before,after,originals,returning,&[],wait)
}

/// A proved refusal of a mid-turn handover returns the original rows in
/// exactly their prior state. An unknown handover never uses this exception.
pub(crate) fn write_observed_with_refusal(
    store: &Store, before: &[QueuedRow], after: &[QueuedRow],
    originals: Option<&[QueuedRow]>, returning: &[String], refused: &[String], wait: bool,
) -> Result<Vec<QueuedRow>, String> {
    write_observed_kind(store,before,after,originals,returning,refused,wait,false)
}

/// A queue Edit reserves the untouched source rows too, but its receipt says
/// edit, not send: no provider was ever called for this handback.
pub(crate) fn write_observed_kind(
    store:&Store,before:&[QueuedRow],after:&[QueuedRow],originals:Option<&[QueuedRow]>,
    returning:&[String],refused:&[String],wait:bool,editing:bool,
)->Result<Vec<QueuedRow>,String>{
    let _write = store.hold_queue_writes(wait)?;
    let (disk, mut pending) = read_file(store)?;
    let mut merged = merge_observed(&disk, &pending, before, after, returning)?;
    if let Some(originals) = originals {
        validate_unique(originals)?;
        if let Some(first) = originals.first() {
            let front = disk.iter().filter(|r| r.key == first.key).take(originals.len());
            if !front.map(|r| &r.id).eq(originals.iter().map(|r| &r.id))
                || pending.iter().any(|r| r.key == first.key)
            {
                return Err(QUEUE_CHANGED.into());
            }
        }
        for original in originals {
            if pending.iter().any(|r| r.id == original.id)
                || merged.iter().any(|r| r.id == original.id)
                || disk.iter().find(|r| r.id == original.id).map(durable_row).transpose()?.as_ref() != Some(&durable_row(original)?)
            {
                return Err(QUEUE_CHANGED.into());
            }
            let mut reserved=original.clone();
            if editing&&reserved.held.as_deref()!=Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE){reserved.held=Some(crate::composer::queue::QUEUE_EDIT_RECOVERY_NOTE.into());}
            if !editing&&reserved.held.as_deref()==Some(crate::composer::queue::QUEUE_EDIT_RECOVERY_NOTE){reserved.held=Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE.into());}
            pending.push(reserved);
        }
    } else {
        for row in &mut merged {
            if returning.contains(&row.id) && pending.iter().any(|r| r.id == row.id) {
                if row.held.is_none() && row.retry_at.is_none() && !refused.contains(&row.id) {
                    row.held = Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE.into());
                }
                pending.retain(|r| r.id != row.id);
            }
        }
    }
    write_file(store, &merged, &pending)?;
    Ok(merged)
}

/// Browser replacement has no operation or message ID that distinguishes
/// Edit/Discard from the first half of a Send. Accept only an exact
/// append to the window owner's idle list, preserving every old row. A
/// new row is held for a deliberate desktop Send, not scheduled twice.
pub(crate) fn append_for_desk(
    store:&Store, workspace:&std::path::Path, before:&[QueuedRow], after:&[QueuedRow],
)->Result<Vec<QueuedRow>,String>{
    let _write=store.hold_queue_writes(true)?;
    let (disk,pending)=read_file(store)?;
    if !pending.is_empty() || disk.iter().any(|r|r.held.is_some()||r.cloud_runtime.is_some()||r.wait_for.is_some()) {
        return Err("The queue has a message that is held or whose send was not confirmed. Open Locust on your computer to review it.".into());
    }
    if serialize_queued(&disk)?!=serialize_queued(before)? {
        return Err("Saved messages changed. Open Locust on your computer to review them.".into());
    }
    let existing:Vec<_>=before.iter().filter(|r|r.origin==Origin::Person).collect();
    let proposed:Vec<_>=after.iter().filter(|r|r.origin==Origin::Person).collect();
    let same=|a:&&QueuedRow,b:&&QueuedRow| -> Result<bool,String> {
        Ok(serialize_queued(std::slice::from_ref(*a))?==serialize_queued(std::slice::from_ref(*b))?)
    };
    if proposed.len()<existing.len() || !existing.iter().zip(proposed.iter())
        .map(|(a,b)|same(a,b)).collect::<Result<Vec<_>,_>>()?.into_iter().all(|yes|yes) {
        return Err("Send, edit or remove saved messages in Locust on your computer.".into());
    }
    let mut ids:std::collections::HashSet<_>=existing.iter().map(|r|r.id.as_str()).collect();
    for row in proposed.iter().skip(existing.len()){
        if !ids.insert(row.id.as_str()) || row.held.is_some() || row.cloud_runtime.is_some()
            || row.wait_for.is_some() || row.issue.is_some() || !row.attachments.is_empty(){
            return Err("This queued message must be saved in Locust on your computer.".into());
        }
        locust_core::desk_actions::desk_queue_destination(store,workspace,&row.key)?;
    }
    let mut result=before.to_vec();
    result.extend(proposed.into_iter().skip(existing.len()).map(|r| {
        let mut row=(*r).clone();
        row.restored=true;
        row
    }));
    // No caller-controlled mutation bypasses the same writer that keeps the
    // local queue's receipts; the compare, validation and replacement are
    // one write transaction.
    write_file(store,&result,&[])?;
    Ok(result)
}

fn write_file(store: &Store, rows: &[QueuedRow], pending: &[QueuedRow]) -> Result<Vec<QueuedRow>, String> {
    let path = queue_path(store).map_err(|e| e.to_string())?;
    let mut text = serialize_queued(rows)?;
    if !pending.is_empty() {
        // Bound the recovered form as well as the live form: adding the
        // explicit uncertainty marker must never make the next open unreadable.
        let mut recovered = pending.to_vec();
        for row in &mut recovered {
            row.held = Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE.into());
        }
        recovered.extend(rows.iter().filter(|r| !pending.iter().any(|q| q.id == r.id)).cloned());
        let _ = serialize_queued(&recovered)?;
        let mut value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let journal: serde_json::Value = serde_json::from_str(&serialize_queued(pending)?).map_err(|e| e.to_string())?;
        value["dispatching"] = journal["rows"].clone();
        text = serde_json::to_string(&value).map_err(|e| e.to_string())?;
        if text.len() > MAX_BYTES { return Err("Queue too large".into()); }
    }
    let parent = path
        .parent()
        .ok_or_else(|| "Invalid queue path".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temporary = path.with_extension(format!("{}.tmp", new_queue_id()));
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| -> io::Result<()> {
        let mut file = options.open(&temporary)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temporary);
        return Err(error.to_string());
    }
    std::fs::rename(&temporary, &path).map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        e.to_string()
    })?;
    Ok(rows
        .iter()
        .filter(|r| r.origin == Origin::Person)
        .cloned()
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composer::queue::QueuedRow;

    // Child tests run through the actual queue transaction, not a fake
    // lock. Parent owns the OS gate, and waits for the child's bounded
    // refusal while the marker remains on the same descriptor.
    #[test]
    fn job221_queue_gate_child() {
        let Some(root)=std::env::var_os("LOCUST_JOB221_QUEUE_GATE_ROOT").map(PathBuf::from) else{return;};
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        let rows=read_queue(&store).unwrap();
        let workspace=root.join("work");
        let operation=std::env::var("LOCUST_JOB221_QUEUE_GATE_OPERATION").unwrap();
        let result=match operation.as_str(){
            "append"=>append_for_desk(&store,&workspace,&rows,&rows).map(|_|()),
            "dispatch"=>write_dispatch(&store,&[],&rows),
            "recover"=>recover_queue(&store).map(|_|()),
            "finish"=>finish_dispatch(&store,&["q_held".into()]),
            "replace"=>write_queue(&store,&rows).map(|_|()),
            _=>panic!("unknown fixture operation"),
        };
        let held=std::env::var("LOCUST_JOB221_QUEUE_GATE_HELD").as_deref()==Ok("1");
        if held{
            assert!(result.unwrap_err().contains("Another Locust is saving this data"));
        }else{result.unwrap();}
    }

    // The window's own thread is told at once that a write is under way; the queue's worker waits for it to end.
    #[test]
    fn the_queues_worker_waits_its_turn_and_the_windows_thread_does_not() {
        let root=std::env::temp_dir().join(format!("queue-turn-{}-{}",std::process::id(),new_queue_id()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        let rows=saved_queued_messages(&serde_json::json!([{"id":"one","key":"run_one","text":"First words."}])).unwrap();
        let guard=store.hold_queue_writes(true).unwrap();
        assert!(write_observed(&store,&[],&rows,None,&[],false).unwrap_err().contains("is saving this data"));
        let (asking,asked)=std::sync::mpsc::channel();
        let worker=std::thread::spawn({let (store,rows)=(store.clone(),rows.clone());move||{asking.send(()).unwrap();write_observed(&store,&[],&rows,None,&[],true)}});
        asked.recv().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        drop(guard);
        assert_eq!(worker.join().unwrap().unwrap(),rows);
        assert_eq!(read_queue(&store).unwrap()[0].text,"First words.");
        let _=std::fs::remove_dir_all(root);
    }

    #[test]
    fn job221_two_processes_cannot_cross_the_queue_transaction_gate() {
        use std::process::{Child,Command,Stdio};
        use std::time::{Instant,Duration};
        struct Fixture(PathBuf);
        impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
        struct Worker(Child);
        impl Drop for Worker{fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
        let root=Fixture(std::env::temp_dir().join(format!("queue-gate-{}-{}",std::process::id(),new_queue_id())));
        std::fs::create_dir_all(root.0.join("electron")).unwrap();
        std::fs::create_dir_all(root.0.join("work")).unwrap();
        let store=Store::with_codex(root.0.join("native"),root.0.join("electron"),vec![]).unwrap();
        let rows=saved_queued_messages(&serde_json::json!([{"id":"q_held","key":"m_held","text":"Do not lose these words"}])).unwrap();
        write_queue(&store,&rows).unwrap();
        let child=|operation:&str,held:bool|{
            let mut process=Worker(Command::new(std::env::current_exe().unwrap())
                .args(["--exact","composer::queue_store::tests::job221_queue_gate_child","--nocapture"])
                .env("LOCUST_JOB221_QUEUE_GATE_ROOT",&root.0).env("LOCUST_JOB221_QUEUE_GATE_OPERATION",operation)
                .env("LOCUST_JOB221_QUEUE_GATE_HELD",if held{"1"}else{"0"})
                .stdin(Stdio::null()).spawn().unwrap());
            let deadline=Instant::now()+Duration::from_secs(30);
            loop{
                if let Some(status)=process.0.try_wait().unwrap(){assert!(status.success(),"{operation} crossed the queue gate");break;}
                assert!(Instant::now()<deadline,"{operation} did not answer under the queue gate");
                std::thread::yield_now();
            }
        };
        let bytes=std::fs::read(queue_path(&store).unwrap()).unwrap();
        let guard=store.hold_queue_writes(true).unwrap();
        // No scheduler race: the parent keeps the gate until each child
        // finishes. Every operation must actually refuse in another process.
        for operation in ["append","dispatch","recover","finish","replace"] {
            child(operation,true);
            assert_eq!(std::fs::read(queue_path(&store).unwrap()).unwrap(),bytes,"{operation}");
        }
        drop(guard);
        child("dispatch",false);
        // A browser still holding the original list cannot replace the
        // now-durable, possibly already sent packet after the gate reopens.
        assert!(append_for_desk(&store,&root.0.join("work"),&rows,&rows).is_err());
        let recovered=recover_queue(&store).unwrap();
        assert_eq!(recovered.len(),1);
        assert_eq!(recovered[0].text,"Do not lose these words");
        assert_eq!(recovered[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
    }

    #[test]
    fn job226_busy_receipt_returns_the_reserved_words_waiting_not_uncertain() {
        let root=std::env::temp_dir().join(format!("queue-busy-receipt-{}",new_queue_id()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        let rows=saved_queued_messages(&serde_json::json!([
            {"id":"busy","key":"m_one","text":"Wait for my turn"},
            {"id":"later","key":"m_one","text":"Later words"}
        ])).unwrap();
        write_queue(&store,&rows).unwrap();
        let owner=store.hold_queue_dispatch("m_one").unwrap();
        let remaining=write_observed(&store,&rows,&rows[1..],Some(&rows[..1]),&[],true).unwrap();
        assert!(read_for_desk(&store).is_err());
        // The real Busy receipt's backoff and observed transaction are the
        // same as composer_wiring::requeue_detached and persist_observed.
        let retry=crate::composer::queue::retried_after_busy(&rows[0],"m_one",1_000);
        let mut returning=vec![retry];returning.extend(remaining.clone());
        let saved=write_observed(&store,&remaining,&returning,None,&["busy".into()],true).unwrap();
        assert_eq!(saved[0].retry_at,Some(1_500));
        assert_eq!(saved[0].tries,Some(1));
        assert!(saved[0].held.is_none(),"an explicit Busy receipt is not an unconfirmed send");
        drop(owner);
        let disk=read_for_desk(&store).unwrap();
        assert_eq!(disk.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["busy","later"]);
        assert_eq!(disk[0].text,"Wait for my turn");
        assert!(disk[0].held.is_none(),"no false uncertainty survives reopening");
        let _=std::fs::remove_dir_all(root);
    }

    #[test]
    fn job226_a_reserved_visible_queue_row_cannot_be_edited_by_a_stale_window() {
        let root=std::env::temp_dir().join(format!("queue-reserved-visible-{}",new_queue_id()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        let rows=saved_queued_messages(&serde_json::json!([
            {"id":"one","key":"m_one","text":"Original words"}
        ])).unwrap();
        write_queue(&store,&rows).unwrap();
        // Supported overlapping journal: removal had not committed yet.
        // A live owner still holds the dispatch lease so recovery may not
        // change this packet to a held row before the other window opens.
        let owner=store.hold_queue_dispatch("m_one").unwrap();
        write_dispatch(&store,&rows,&rows).unwrap();
        let visible=recover_queue(&store).unwrap();
        assert_eq!(visible,rows);
        assert!(read_for_desk(&store).is_err());
        let path=queue_path(&store).unwrap();
        let bytes=std::fs::read(&path).unwrap();
        let mut edited=visible.clone();
        edited[0].text="Different words".into();
        assert_eq!(write_observed(&store,&visible,&edited,None,&[],false),Err(QUEUE_CHANGED.into()));
        assert_eq!(std::fs::read(path).unwrap(),bytes);
        drop(owner);
        let recovered=recover_queue(&store).unwrap();
        assert_eq!(recovered.len(),1);
        assert_eq!(recovered[0].text,"Original words");
        assert_eq!(recovered[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
        let _=std::fs::remove_dir_all(root);
    }

    #[test]
    fn job222_b_stale_edits_and_unreadable_queue_are_not_authority() {
        let root=std::env::temp_dir().join(format!("queue-conflict-{}",new_queue_id()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        let original=saved_queued_messages(&serde_json::json!([
            {"id":"one","key":"m_one","text":"First words"},
            {"id":"two","key":"m_one","text":"Second words"}
        ])).unwrap();
        write_queue(&store,&original).unwrap();
        let mut changed=original.clone();
        changed[0].text="Revised by another window".into();
        write_observed(&store,&original,&changed,None,&[],false).unwrap();
        let mut stale_edit=original.clone();
        stale_edit[0].text="An older edit".into();
        assert!(write_observed(&store,&original,&stale_edit,None,&[],false).is_err());
        assert!(write_observed(&store,&original,&original[1..],None,&[],false).is_err());
        // Appending to a stale but unchanged row uses the current bytes.
        let mut append=original.clone();
        let mut added=original[1].clone();added.id="new".into();added.text="New words".into();append.push(added);
        let merged=write_observed(&store,&original,&append,None,&[],false).unwrap();
        assert_eq!(merged[0].text,"Revised by another window");
        assert_eq!(merged.len(),3);
        let mut collision=merged.clone();collision.push(merged[0].clone());
        assert!(write_observed(&store,&merged,&collision,None,&[],false).is_err());
        // An independently owned first row must not be overwritten by a new
        // row reusing its ID, even though the old window never saw the ID.
        let mut reused=original.clone();reused.push(merged[2].clone());
        assert!(write_observed(&store,&original,&reused,None,&[],false).is_err());
        // New writes must not repair an unreadable queue as though it were empty.
        let path=queue_path(&store).unwrap();
        std::fs::write(&path,b"{not a list").unwrap();
        assert!(write_observed(&store,&[],&original,None,&[],false).is_err());
        assert_eq!(std::fs::read(&path).unwrap(),b"{not a list");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn job222_b_a_later_send_cannot_pass_an_unseen_earlier_row_or_claim_a_foreign_reservation() {
        let root=std::env::temp_dir().join(format!("queue-front-{}",new_queue_id()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        let rows=saved_queued_messages(&serde_json::json!([
            {"id":"first","key":"m_one","text":"Earlier words"},
            {"id":"next","key":"m_one","text":"Later words"}
        ])).unwrap();
        write_queue(&store,&rows).unwrap();
        // Another window only saw next, but the disk now has first before it.
        assert!(write_observed(&store,&rows[1..],&[],Some(&rows[1..]),&[],true).is_err());
        // A row can't be handed to a send and stay in the list too: it would go twice.
        assert_eq!(write_observed(&store,&rows,&rows,Some(&rows[..1]),&[],true).unwrap_err(),QUEUE_CHANGED);
        let saved=write_observed(&store,&rows,&rows[1..],Some(&rows[..1]),&[],true).unwrap();
        // A new row with a reserved ID is not a restoration by this owner.
        assert!(write_observed(&store,&saved,&rows,None,&[],false).is_err());
        // A still-unknown first receipt is not permission to send later words.
        assert!(write_observed(&store,&saved,&[],Some(&saved),&[],true).is_err());
        // Only the owner can return its original, and it is held even if
        // the local failure carried no explicit retry/hold note.
        let restored=write_observed(&store,&saved,&rows,None,&["first".into()],false).unwrap();
        assert_eq!(restored[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
        assert_eq!(restored.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["first","next"]);
        assert!(read_for_desk(&store).is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn job222_b_live_dispatch_protects_only_its_own_address() {
        let root=std::env::temp_dir().join(format!("queue-address-{}",new_queue_id()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        let rows=saved_queued_messages(&serde_json::json!([
            {"id":"one","key":"m_one","text":"First words"},
            {"id":"two","key":"m_two","text":"Second words"}
        ])).unwrap();
        write_queue(&store,&rows).unwrap();
        let live=store.hold_queue_dispatch("m_one").unwrap();
        let other=store.hold_queue_dispatch("m_two").unwrap();
        let remaining=write_observed(&store,&rows,&rows[1..],Some(&rows[..1]),&[],true).unwrap();
        write_observed(&store,&remaining,&[],Some(&rows[1..]),&[],true).unwrap();
        assert!(recover_queue(&store).unwrap().is_empty(),"neither live receipt may be recovered");
        drop(other);
        let recovered=recover_queue(&store).unwrap();
        assert_eq!(recovered.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["two"]);
        assert_eq!(recovered[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
        assert!(read_for_desk(&store).is_err(),"the first receipt is still live");
        drop(live);
        let recovered=recover_queue(&store).unwrap();
        assert_eq!(recovered.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["one","two"]);
        assert!(recovered.iter().all(|r|r.held.as_deref()==Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn job222_b_observed_edits_never_reorder_or_replace_unseen_receipts() {
        let root = std::env::temp_dir().join(format!("queue-observed-{}",new_queue_id()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        let original=saved_queued_messages(&serde_json::json!([
            {"id":"old","key":"m_run","text":"Old words"},
            {"id":"next","key":"m_run","text":"Later words"}
        ])).unwrap();
        write_queue(&store,&original).unwrap();
        let stale=original.clone();
        let reserved=write_observed(&store,&original,&original[1..],Some(&original[..1]),&[],true).unwrap();
        assert_eq!(reserved,original[1..]);
        // The existing desktop edit must keep the dispatch journal, even
        // though its own unchanged list still contains that removed row.
        let added=saved_queued_messages(&serde_json::json!([{"id":"new","key":"m_run","text":"New words"}])).unwrap();
        let mut proposed=stale.clone();proposed.extend(added);
        let saved=write_observed(&store,&stale,&proposed,None,&[],false).unwrap();
        assert_eq!(saved.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["next","new"]);
        assert!(read_for_desk(&store).is_err());
        // Neither a stale send of the original nor of the next message may
        // pass the first still-unconfirmed original.
        assert!(write_observed(&store,&stale,&stale[1..],Some(&stale[..1]),&[],true).is_err());
        assert!(write_observed(&store,&saved,&saved[1..],Some(&saved[..1]),&[],true).is_err());
        let recovered=recover_queue(&store).unwrap();
        assert_eq!(recovered.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["old","next","new"]);
        assert_eq!(recovered[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
        // A stale unchanged full array must never move the newly restored
        // held message after a newer addition.
        let mut later=saved.clone();later.push(saved_queued_messages(&serde_json::json!([{"id":"last","key":"m_run","text":"Last words"}])).unwrap().remove(0));
        let saved=write_observed(&store,&saved,&later,None,&[],false).unwrap();
        assert_eq!(saved.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["old","next","new","last"]);
        assert_eq!(saved[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn persistence_matches_electron_utf16_bounds_issue_and_private_file() {
        let value = serde_json::json!([{"id":"id", "key":"conv", "text":"😀".repeat(4000),
            "issue":{"number":17,"title":" Issue title ","url":"https://github.com/a/b/issues/17"}}]);
        let rows = saved_queued_messages(&value).unwrap();
        let again = parse_queued_file(&serialize_queued(&rows).unwrap()).unwrap();
        assert_eq!(again[0].issue.as_ref().unwrap()["title"], "Issue title");
        let mut bad = rows;
        bad[0].text.push('a');
        assert!(serialize_queued(&bad).is_err());
    }

    #[test]
    fn round_trip_and_reject_bad() {
        let rows = vec![QueuedRow {
            id: "1".into(),
            key: "conv-1".into(),
            text: "hello".into(),
            origin: Origin::Person,
            attachments: vec!["a.md".into()],
            issue: None,
            restored: false,
            held: None,
            retry_at: None,
            wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
        }];
        let text = serialize_queued(&rows).unwrap();
        let parsed = parse_queued_file(&text).unwrap();
        assert_eq!(parsed[0].text, "hello");
        assert!(parsed[0].restored);
        assert!(parse_queued_file("{}").is_err());
        assert!(parse_queued_file(r#"{"schemaVersion":2,"rows":[]}"#).is_err());
    }

    #[test]
    fn job201_dispatch_receipt_and_remaining_queue_survive_one_atomic_replacement() {
        // conversationQueue.ts:44–63 removes first and dispatches later; the unconfirmed
        // interval now has its own durable originals, and reopening never starts them.
        let root = std::env::temp_dir().join(format!("locust-job201-queue-{}-{}", std::process::id(), new_queue_id()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store = Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        let rows = saved_queued_messages(&serde_json::json!([
            {"id":"one","key":"run_one","text":"First","attachments":["note.txt"]},
            {"id":"two","key":"run_one","text":"Second"},
            {"id":"other","key":"run_other","text":"Other"}
        ])).unwrap();
        write_queue(&store,&rows).unwrap();
        write_dispatch(&store,&rows[2..],&rows[..2]).unwrap();
        assert_eq!(read_queue(&store).unwrap(),rows[2..]);
        // A distinct receipt can be acknowledged; never clear the other receipt.
        finish_dispatch(&store,&["two".into()]).unwrap();
        let reopened = recover_queue(&store).unwrap();
        assert_eq!(reopened.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["one","other"]);
        assert_eq!(reopened[0].text,"First");
        assert_eq!(reopened[0].attachments,["note.txt"]);
        assert_eq!(reopened[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
        assert!(reopened[0].restored);
        assert_eq!(recover_queue(&store).unwrap(),reopened);
        // Explicitly removing it after reopening must not resurrect the receipt.
        write_queue(&store,&reopened[1..]).unwrap();
        assert_eq!(recover_queue(&store).unwrap(),reopened[1..]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn job201_dispatch_receipt_before_removal_is_not_duplicated_on_recovery() {
        let root = std::env::temp_dir().join(format!("locust-job201-queue-{}-{}",std::process::id(),new_queue_id()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store = Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        let rows = saved_queued_messages(&serde_json::json!([
            {"id":"one","key":"run_one","text":"First"}
        ])).unwrap();
        write_queue(&store,&rows).unwrap();
        write_dispatch(&store,&rows,&rows).unwrap();
        let recovered = recover_queue(&store).unwrap();
        assert_eq!(recovered.len(),1);
        assert_eq!(recovered[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn write_read_under_store() {
        let temp = std::env::temp_dir().join(format!("locust-q-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let electron = temp.join("electron");
        let native = temp.join("native");
        std::fs::create_dir_all(&electron).unwrap();
        let store = Store::with_codex(native, electron, vec![]).unwrap();
        let rows = vec![QueuedRow {
            id: "abc".into(),
            key: "k1".into(),
            text: "queued line".into(),
            origin: Origin::Person,
            attachments: Vec::new(),
            issue: None,
            restored: false,
            held: None,
            retry_at: None,
            wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
        }];
        write_queue(&store, &rows).unwrap();
        let back = read_queue(&store).unwrap();
        assert_eq!(back[0].text, "queued line");
        assert!(back[0].restored);
        let _ = std::fs::remove_dir_all(temp);
    }
}

#[cfg(test)]
#[path = "queue_survives_tests.rs"]
mod queue_survives_tests;

#[test]
fn job214_d4_cloud_queue_fields_round_trip_without_changing_local_rows() {
    let local = serde_json::json!({"id":"q","key":"mission","text":"words"});
    let mut row = saved_queued_messages(&serde_json::json!([local.clone()])).unwrap().remove(0);
    let encoded: serde_json::Value = serde_json::from_str(&serialize_queued(&[row.clone()]).unwrap()).unwrap();
    assert_eq!(encoded["rows"][0], local);
    row.cloud_runtime = Some("codex".into());
    row.cloud_after = Some("mission".into());
    let encoded = serialize_queued(&[row.clone()]).unwrap();
    assert_eq!(parse_queued_file(&encoded).unwrap(),vec![row.clone()]);
    row.cloud_runtime = None;
    assert!(serialize_queued(&[row]).is_err());
}

#[test]
fn job214_d4_named_first_cloud_receipt_binds_its_queued_words() {
    let mut rows = saved_queued_messages(&serde_json::json!([{"id":"q","key":"pending-start:q-fixture:pending:new","text":"words","cloudRuntime":"codex"}])).unwrap();
    crate::composer::queue::rekey_start_rows(&mut rows,"pending-start:q-fixture:pending:new","conversation",false,Some("mission"));
    assert_eq!(rows[0].key,"conversation");
    assert_eq!(rows[0].cloud_after.as_deref(),Some("mission"));
}

#[test]
fn job214_d4_refused_or_local_start_never_binds_a_cloud_queue_to_its_new_key() {
    let mut rows = saved_queued_messages(&serde_json::json!([{"id":"q","key":"pending-start:q-fixture:pending:new","text":"words","cloudRuntime":"codex"}])).unwrap();
    crate::composer::queue::rekey_start_rows(&mut rows,"pending-start:q-fixture:pending:new","local-mission",false,None);
    assert!(rows[0].cloud_after.is_none());
}

#[test]
fn job214_d4_queue_never_combines_different_cloud_missions_or_local_words() {
    let rows = saved_queued_messages(&serde_json::json!([
        {"id":"q1","key":"conversation","text":"first","cloudRuntime":"codex","cloudAfter":"mission1"},
        {"id":"q2","key":"conversation","text":"second","cloudRuntime":"codex","cloudAfter":"mission2"},
        {"id":"q3","key":"conversation","text":"local"}
    ])).unwrap();
    let (first, rest) = crate::composer::queue::take_next(&rows,"conversation");
    assert_eq!(first.unwrap(), rows[0]);
    assert_eq!(rest, rows[1..]);
    let borrowed: Vec<_> = rows.iter().collect();
    assert_eq!(crate::composer::queue::displayed_queue(&borrowed), vec![&rows[0]]);
}

#[test]
fn job214_d4_reopened_existing_cloud_pending_address_is_held_at_its_origin() {
    let mut rows = saved_queued_messages(&serde_json::json!([
        {"id":"q1","key":"pending-start:q-fixture:existing","text":"words","cloudRuntime":"codex"},
        {"id":"q2","key":"existing","text":"unrelated"},
        {"id":"q3","key":"pending-start:q-local:existing","text":"not a cloud address"}
    ])).unwrap();
    recover_starting_keys(&mut rows);
    assert_eq!(rows[0].key, "existing");
    assert!(rows[0].restored);
    assert_eq!(rows[0].held.as_deref(), Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
    assert!(rows[0].cloud_after.is_none());
    assert_eq!(rows[1].key,"existing");
    assert!(rows[1].held.is_none());
    assert_eq!(rows[2].key,"pending-start:q-local:existing");
}

#[test]
fn job214_d4_pending_conversion_binds_only_its_own_new_words() {
    let mut rows = saved_queued_messages(&serde_json::json!([
        {"id":"q1","key":"pending-start:q-fixture:existing","text":"words","cloudRuntime":"codex"},
        {"id":"q2","key":"existing","text":"old local"}
    ])).unwrap();
    crate::composer::queue::rekey_start_rows(&mut rows,"pending-start:q-fixture:existing","existing",false,Some("first_cloud"));
    assert_eq!(rows[0].key,"existing");
    assert_eq!(rows[0].cloud_after.as_deref(),Some("first_cloud"));
    assert_eq!(rows[1].key,"existing");
    assert!(rows[1].cloud_after.is_none());
}

#[cfg(test)]
#[test]
fn job224_edit_recovery_never_converts_an_actual_send_to_an_unsent_edit(){
    let root=std::env::temp_dir().join(format!("queue-edit-{}",new_queue_id()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
    let original=saved_queued_messages(&serde_json::json!([{"id":"one","key":"m_one","text":"Saved words"}])).unwrap();
    write_queue(&store,&original).unwrap();
    write_observed_kind(&store,&original,&[],Some(&original),&[],&[],true,true).unwrap();
    let edited=recover_queue(&store).unwrap();
    assert_eq!(edited[0].held.as_deref(),Some(crate::composer::queue::QUEUE_EDIT_RECOVERY_NOTE));
    write_observed_kind(&store,&edited,&[],Some(&edited),&[],&[],true,false).unwrap();
    let sent=recover_queue(&store).unwrap();
    assert_eq!(sent[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
    write_observed_kind(&store,&sent,&[],Some(&sent),&[],&[],true,true).unwrap();
    let prior_unknown=recover_queue(&store).unwrap();
    assert_eq!(prior_unknown[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
    std::fs::remove_dir_all(root).unwrap();
}

/// A message queued behind a first one sent from Home was refused for the `@` in its key, and nothing said so.
#[test]
fn a_message_waiting_for_a_start_from_home_is_kept_in_a_file_every_reader_takes() {
    let rows: Vec<_> = ["pending:@ledger", "pending-start:q-1-2-3:pending:@ledger"].into_iter().enumerate().map(|(n, key)| {
        let mut row = saved_queued_messages(&serde_json::json!([{ "id": format!("q{n}"), "key": "mission", "text": "words" }])).unwrap().remove(0);
        row.key = key.into();
        row.wait_for = Some(key.into());
        row
    }).collect();
    let written = serialize_queued(&rows).unwrap();
    assert!(!written.contains('@'), "{written}");
    let mut read = parse_queued_file(&written).unwrap();
    assert_eq!(read, rows);
    recover_starting_keys(&mut read);
    assert_eq!(read[1].key, "pending:@ledger", "and after a restart it is offered back in Home's box");
}
