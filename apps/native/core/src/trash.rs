//! Mission trash: reversible deletion, listing, restoring, and emptying for good
//! (Electron `packages/mission-store/src/index.ts` `removeMissionFile`, `listTrashedMissions`,
//! `restoreMission`, `emptyTrash` + `apps/desktop/src/main/index.ts` lines 9912-10003).

use crate::store::Store;
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const TRASH_DIR: &str = ".trash";

pub const ERR_READ: &str = "The trash could not be read. Nothing in it has been deleted for good.";
pub const ERR_RESTORE: &str = "That conversation could not be put back. It is still in the trash.";
pub const ERR_RESTORE_REFUSED: &str =
    "That conversation is not in the trash, or one with the same id is live again.";
pub const ERR_EMPTY: &str = "The trash was not emptied. Everything in it is still there.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashedMission {
    pub mission_id: String,
    pub deleted_at: String,
    pub bytes: u64,
    pub prompt: Option<String>,
    pub created_at: Option<String>,
    /// Non-display identity of the reviewed file. None is not permission to delete.
    pub receipt: Option<TrashReceipt>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashReceipt {
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
    #[cfg(windows)]
    identity: (crate::store_windows_rules::Identity, i64),
}

fn receipt_of(file: &File) -> Option<TrashReceipt> {
    let meta = file.metadata().ok()?;
    if !meta.is_file() { return None; }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(TrashReceipt { modified: meta.modified().ok()?,
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()) })
    }
    #[cfg(windows)]
    {
        Some(TrashReceipt { modified: meta.modified().ok()?,
            identity: crate::store_windows::file_cache_identity(file).ok()? })
    }
    #[cfg(not(any(unix, windows)))]
    { None }
}

/// Matches Electron `SAFE_ID = /^[A-Za-z0-9_-]{1,128}$/`.
pub fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn mission_path(ledger_dir: &Path, mission_id: &str) -> Result<PathBuf, String> {
    if !is_safe_id(mission_id) {
        return Err("missionId is invalid".into());
    }
    Ok(ledger_dir.join(format!("{mission_id}.jsonl")))
}

fn trash_path(ledger_dir: &Path, mission_id: &str) -> Result<PathBuf, String> {
    if !is_safe_id(mission_id) {
        return Err("missionId is invalid".into());
    }
    Ok(ledger_dir.join(TRASH_DIR).join(format!("{mission_id}.jsonl")))
}

fn header_of(mut file: &File) -> (Option<String>, Option<String>) {
    let mut buf = [0u8; 16_384];
    let Ok(n) = file.read(&mut buf) else {
        return (None, None);
    };
    let text = String::from_utf8_lossy(&buf[..n]);
    let line = text.lines().next().unwrap_or("");
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return (None, None);
    };
    let prompt = val
        .get("metadata")
        .and_then(|m| m.get("prompt"))
        .and_then(Value::as_str)
        .map(|s| s.chars().take(200).collect::<String>());
    let created_at = val
        .get("metadata")
        .and_then(|m| m.get("createdAt"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    (prompt, created_at)
}

/// Move a native mission record into `mission-ledger/.trash/`.
/// Returns `Ok(false)` when no live file exists for `mission_id`.
/// Owner (`teammates.json`) and references (`references.json`) are intentionally kept
/// until `empty_trash` so a restore brings the conversation back whole.
/// Electron's refusal for a live one (mission-history.ts `deleteMissionRecord`).
pub const STILL_RUNNING: &str = "That mission is still running. Stop it first, then delete it.";
/// A conversation only in Electron's record: this app reads that folder and never changes it.
pub const ELECTRON_ONLY: &str = "This conversation is in the Electron app's record, which this window only reads. Delete it in the Electron app.";

pub fn delete_mission(
    ledger_dir: &Path,
    mission_id: &str,
    running_ids: &[String],
) -> Result<bool, String> {
    let from = mission_path(ledger_dir, mission_id)?;
    if running_ids.iter().any(|id| id == mission_id) {
        return Err(STILL_RUNNING.into());
    }
    let to = trash_path(ledger_dir, mission_id)?;
    let trash_dir = ledger_dir.join(TRASH_DIR);
    fs::create_dir_all(&trash_dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&trash_dir, fs::Permissions::from_mode(0o700));
    }
    // rename is the one mutation. Removing a prior receipt before it
    // answers would lose that receipt when a duplicate delete finds no
    // live source (for example after an uncertain browser response).
    // The Electron ledger serializes removeMissionFile with appendEvents.
    // A run has released its active slot before the final relay/approval
    // notes land; on Windows their open file can still deny a rename.
    crate::ledger_write::ledger_turn(&from, || {
        match fs::rename(&from, &to) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.to_string()),
        }
        if let Ok(file) = fs::OpenOptions::new().write(true).open(&to) {
            let _ = file.set_modified(SystemTime::now());
        }
        Ok(true)
    })
}

/// List every mission in `mission-ledger/.trash/`, newest deletion first.
pub fn list_trashed_missions(ledger_dir: &Path) -> Result<Vec<TrashedMission>, String> {
    let dir = ledger_dir.join(TRASH_DIR);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(ERR_READ.into()),
    };
    let mut found = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else { continue };
        let Ok(ft) = entry.file_type() else { continue };
        if !ft.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else { continue };
        let Some(mission_id) = name_str.strip_suffix(".jsonl") else {
            continue;
        };
        if let Some(receipt) = read_trashed_entry(&entry.path(), mission_id) {
            found.push(receipt);
        }
    }
    found.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
    Ok(found)
}

// The same disk reading is used by the list and by the final deletion.
// An unreadable or no-longer-regular entry supplies no confirmation.
fn read_trashed_entry(path: &Path, mission_id: &str) -> Option<TrashedMission> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() { return None; }
    let mtime = meta.modified().ok()?;
    let deleted_at = DateTime::<Utc>::from(mtime).to_rfc3339_opts(SecondsFormat::Millis, true);
    let opened = File::open(path).ok();
    let receipt = opened.as_ref().and_then(receipt_of);
    let (prompt, created_at) = opened.as_ref().map(header_of).unwrap_or_default();
    Some(TrashedMission {
        mission_id: mission_id.to_owned(),
        deleted_at,
        bytes: meta.len(),
        prompt,
        created_at,
        receipt,
    })
}

/// Put a trashed mission back into `mission-ledger/`.
/// Returns `Ok(false)` when it is not in the trash or a live record with the same id exists.
pub fn restore_mission(ledger_dir: &Path, mission_id: &str) -> Result<bool, String> {
    if !is_safe_id(mission_id) {
        return Err(ERR_RESTORE.into());
    }
    let from = trash_path(ledger_dir, mission_id).map_err(|_| ERR_RESTORE.to_string())?;
    let to = mission_path(ledger_dir, mission_id).map_err(|_| ERR_RESTORE.to_string())?;
    crate::ledger_write::ledger_turn(&to, || {
        if fs::symlink_metadata(&to).is_ok() {
            return Ok(false);
        }
        match fs::rename(&from, &to) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(ERR_RESTORE.into()),
        }
    })
}

/// Put a trashed mission back, returning Electron's exact refusal message on `false`.
pub fn restore_mission_or_err(ledger_dir: &Path, mission_id: &str) -> Result<(), String> {
    match restore_mission(ledger_dir, mission_id)? {
        true => Ok(()),
        false => Err(ERR_RESTORE_REFUSED.into()),
    }
}

/// Delete all trashed `.jsonl` files in `ledger_dir` without touching `teammates.json` / `references.json`.
pub fn empty_trash_dir(ledger_dir: &Path) -> Result<(usize, Vec<String>), String> {
    let held = list_trashed_missions(ledger_dir).map_err(|_| ERR_EMPTY.to_string())?;
    empty_reviewed_dir(ledger_dir, &held)
}

// The confirmation carries exactly the rows the person was shown. A
// second window can move another conversation into Trash while that
// confirmation is open; it is not part of this decision.
fn empty_reviewed_dir(ledger_dir: &Path, held: &[TrashedMission]) -> Result<(usize, Vec<String>), String> {
    let mut ids = Vec::with_capacity(held.len());
    for entry in held {
        if let Ok(path) = trash_path(ledger_dir, &entry.mission_id)
            && let Ok(live) = mission_path(ledger_dir, &entry.mission_id)
            && crate::ledger_write::ledger_turn(&live, || -> io::Result<bool> {
                // Delete and restore use this same turn gate. Recheck the
                // exact reviewed receipt here, rather than trusting the list.
                if entry.receipt.is_none() || read_trashed_entry(&path, &entry.mission_id).as_ref() != Some(entry) {
                    return Ok(false);
                }
                fs::remove_file(path)?;
                Ok(true)
            }).unwrap_or(false)
        {
            // Only actual deleted IDs may lose owners or linked records.
            ids.push(entry.mission_id.clone());
        }
    }
    Ok((ids.len(), ids))
}

/// Empty the native Trash for good, then drop owners from `teammates.json`, forget references,
/// and remove any comparisons whose every answer is gone along with their copies (`comparesGoneWith`).
pub fn empty_trash(store: &Store) -> Result<usize, String> {
    let ledger_dir = store.ledger_dir().map_err(|_| ERR_EMPTY.to_string())?;
    let reviewed = list_trashed_missions(&ledger_dir).map_err(|_| ERR_EMPTY.to_string())?;
    empty_reviewed(store, &reviewed)
}

/// Empty only the reviewed records, and leave any new or replaced row alone.
pub fn empty_reviewed(store: &Store, reviewed: &[TrashedMission]) -> Result<usize, String> {
    let ledger_dir = store.ledger_dir().map_err(|_| ERR_EMPTY.to_string())?;
    let sessions = crate::session_import::sessions_in_trash(store);
    let (gone, ids) = empty_reviewed_dir(&ledger_dir, reviewed)?;
    if ids.is_empty() { return Ok(0); }
    let _ = crate::session_import::forget_deleted_for_good(store, &sessions);
    let _ = crate::references::forget(store, &ids);
    let _ = crate::conversation_names::forget(store, &ids);
    let _ = crate::people::unassign_missions(store, &ids);
    let trashed: std::collections::HashSet<String> = ids.into_iter().collect();
    if let Ok(cmp_store) = crate::compare::CompareStore::from_store(store)
        && let Ok(compares) = cmp_store.list()
    {
        let copy_root = crate::compare_copies::compare_root(store);
        for compare in crate::compare::compares_gone_with(&compares, &trashed) {
            let _ = cmp_store.remove(&compare.compare_id);
            // index.ts:10079 `discardCompareTrees`, before the copies: a folder only deleted leaves its worktree record
            // in the person's repository, and the `locust/` branch a column's work went on.
            if compare.changes && compare.changes_in.is_none() {
                let slots: Vec<_> = compare.slots.iter().map(|column| column.slot).collect();
                crate::compare_copies::discard_compare_worktrees_of(&compare.compare_id, &slots, &copy_root);
            }
            let _ = crate::compare_copies::remove_compare_copies(&compare.compare_id, &copy_root);
        }
    }
    Ok(gone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::retention;
    use serde_json::json;

    fn temp_store() -> (PathBuf, Store) {
        let dir = std::env::temp_dir().join(format!(
            "locust-trash-{}-{}",
            std::process::id(),
            crate::invariants::unique_nanos()
        ));
        let native = dir.join("native");
        let electron = dir.join("electron");
        fs::create_dir_all(&native).unwrap();
        fs::create_dir_all(&electron).unwrap();
        let store = Store::new(native, electron).unwrap();
        (dir, store)
    }

    fn write_mission(ledger_dir: &Path, mission_id: &str, created_at: &str, prompt: &str) {
        fs::create_dir_all(ledger_dir).unwrap();
        let line = json!({
            "schemaVersion": 1,
            "recordType": "mission.created",
            "occurredAt": created_at,
            "metadata": {
                "missionId": mission_id,
                "runId": format!("run_{mission_id}"),
                "prompt": prompt,
                "runtime": "codex",
                "model": "gpt-6-astra",
                "requestedRouteId": "codex:account-default",
                "resolvedRouteId": "codex:gpt-6-astra",
                "workspaceId": "ws_test",
                "sandbox": "read-only",
                "executionPolicyVersion": 1,
                "createdAt": created_at,
            }
        });
        fs::write(
            ledger_dir.join(format!("{mission_id}.jsonl")),
            format!("{line}\n"),
        )
        .unwrap();
    }

    // packages/mission-store/src/deleting-is-reversible.test.ts:44
    // case: takes it out of every listing, and keeps the bytes
    #[test]
    fn deleting_takes_it_out_of_storage_report_and_keeps_bytes() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        // Electron uses createMission here. Write real current headers so the
        // strict history reader can open both fixtures before either is deleted.
        for (id, prompt) in [("mission_a", "the stocks one"), ("mission_b", "do the thing")] {
            crate::ledger_write::LedgerWriter::create(&store, id, prompt, "gpt-6-astra", "fake-codex").unwrap();
        }
        let deleted = ledger.join("mission_a.jsonl");
        let before = fs::read_to_string(&deleted).unwrap();
        let recent = crate::history_cache::HistoryCache::new();
        assert_eq!(recent.list_recent_summaries(&ledger, 20).unwrap().len(), 2);
        assert!(crate::ledger::read_metadata(&deleted).is_some());

        assert!(delete_mission(&ledger, "mission_a", &[]).unwrap());
        let visible = recent.list_recent_summaries(&ledger, 20).unwrap();
        assert_eq!(visible.iter().map(|m| m.mission_id.as_str()).collect::<Vec<_>>(),
            ["mission_b"], "the warmed history listing no longer shows the deleted turn");
        assert_eq!(recent.mission_ids(&ledger).unwrap(),
            std::collections::HashSet::from(["mission_b".to_string()]));
        assert!(crate::ledger::read_metadata(&deleted).is_none(), "there is no live turn to open");
        assert!(!ledger.join("mission_a.jsonl").exists());
        assert_eq!(retention::read_storage_report(&ledger).unwrap().mission_count, 1);

        let trashed = list_trashed_missions(&ledger).unwrap();
        assert_eq!(trashed.len(), 1);
        assert_eq!(trashed[0].mission_id, "mission_a");
        assert_eq!(trashed[0].prompt.as_deref(), Some("the stocks one"));
        assert_eq!(
            fs::read_to_string(ledger.join(TRASH_DIR).join("mission_a.jsonl")).unwrap(),
            before
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn can_be_put_back_exactly_as_it_was() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        write_mission(&ledger, "mission_a", "2026-09-17T10:00:00.000Z", "the stocks one");
        let before = fs::read_to_string(ledger.join("mission_a.jsonl")).unwrap();

        delete_mission(&ledger, "mission_a", &[]).unwrap();
        assert!(restore_mission(&ledger, "mission_a").unwrap());

        assert_eq!(
            fs::read_to_string(ledger.join("mission_a.jsonl")).unwrap(),
            before
        );
        assert!(list_trashed_missions(&ledger).unwrap().is_empty());
        assert_eq!(retention::read_storage_report(&ledger).unwrap().mission_count, 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn says_no_rather_than_writing_over_a_live_record() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        write_mission(&ledger, "mission_a", "2026-09-17T10:00:00.000Z", "the old one");
        delete_mission(&ledger, "mission_a", &[]).unwrap();
        write_mission(&ledger, "mission_a", "2026-09-17T12:00:00.000Z", "the new one");

        assert!(!restore_mission(&ledger, "mission_a").unwrap());
        assert_eq!(
            restore_mission_or_err(&ledger, "mission_a").unwrap_err(),
            ERR_RESTORE_REFUSED
        );

        let live = fs::read_to_string(ledger.join("mission_a.jsonl")).unwrap();
        assert!(live.contains("the new one"));
        let trashed = list_trashed_missions(&ledger).unwrap();
        assert_eq!(trashed.len(), 1);
        assert_eq!(trashed[0].mission_id, "mission_a");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reports_nothing_to_restore_for_missing_mission() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        fs::create_dir_all(&ledger).unwrap();
        assert!(!delete_mission(&ledger, "mission_missing", &[]).unwrap());
        assert!(!restore_mission(&ledger, "mission_missing").unwrap());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn empties_for_good_and_drops_owners_and_references_only_then() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        write_mission(&ledger, "mission_a", "2026-09-17T10:00:00.000Z", "a");
        write_mission(&ledger, "mission_b", "2026-09-17T11:00:00.000Z", "b");

        crate::people::record_owner(&store, "mission_a", "tm_wren").unwrap();
        crate::people::record_owner(&store, "mission_b", "tm_wren").unwrap();
        let folder = root.join("ref_folder");
        fs::create_dir_all(&folder).unwrap();
        let item = crate::references::add_folder(&store, &folder).unwrap();
        crate::references::bind(&store, "mission_a", None, std::slice::from_ref(&item.id), None).unwrap();

        delete_mission(&ledger, "mission_a", &[]).unwrap();
        delete_mission(&ledger, "mission_b", &[]).unwrap();

        // Owner is still kept while in trash.
        assert_eq!(crate::people::owner_of(&store, "mission_a").as_deref(), Some("tm_wren"));

        assert_eq!(empty_trash(&store).unwrap(), 2);
        assert!(list_trashed_missions(&ledger).unwrap().is_empty());
        assert!(!restore_mission(&ledger, "mission_a").unwrap());
        assert_eq!(crate::people::owner_of(&store, "mission_a"), None);
        assert_eq!(crate::people::owner_of(&store, "mission_b"), None);
        assert!(crate::references::select(&store, None, Some(std::slice::from_ref(&item.id))).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn survives_deleted_restored_and_deleted_again() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        write_mission(&ledger, "mission_a", "2026-09-17T10:00:00.000Z", "a");
        delete_mission(&ledger, "mission_a", &[]).unwrap();
        assert!(restore_mission(&ledger, "mission_a").unwrap());
        assert!(delete_mission(&ledger, "mission_a", &[]).unwrap());
        assert_eq!(list_trashed_missions(&ledger).unwrap().len(), 1);
        assert!(restore_mission(&ledger, "mission_a").unwrap());
        assert!(ledger.join("mission_a.jsonl").exists());
        let _ = fs::remove_dir_all(root);
    }

    // A lost delete receipt is not permission to destroy the restorable
    // record on a second press.
    #[test]
    fn a_second_delete_of_the_same_mission_keeps_the_trash_receipt() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        write_mission(&ledger, "mission_a", "2026-09-17T10:00:00.000Z", "a");
        assert!(delete_mission(&ledger, "mission_a", &[]).unwrap());
        let path = ledger.join(TRASH_DIR).join("mission_a.jsonl");
        let original = fs::read(&path).unwrap();
        assert!(!delete_mission(&ledger, "mission_a", &[]).unwrap());
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(restore_mission(&ledger, "mission_a").unwrap());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn unreadable_trashed_file_is_still_listed_by_id_and_unsafe_ids_refuse() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        fs::create_dir_all(ledger.join(TRASH_DIR)).unwrap();
        fs::write(ledger.join(TRASH_DIR).join("mission_bad.jsonl"), "not-json\n").unwrap();

        let trashed = list_trashed_missions(&ledger).unwrap();
        assert_eq!(trashed.len(), 1);
        assert_eq!(trashed[0].mission_id, "mission_bad");
        assert_eq!(trashed[0].prompt, None);

        assert_eq!(restore_mission(&ledger, "../escape").unwrap_err(), ERR_RESTORE);
        assert_eq!(restore_mission(&ledger, "").unwrap_err(), ERR_RESTORE);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn emptying_the_trash_takes_a_conversations_short_name_with_it() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        for id in ["m_gone", "m_kept"] {
            write_mission(&ledger, id, "2026-09-17T10:00:00.000Z", "a");
            crate::conversation_names::keep(&store, id, &crate::conversation_names::Named { name: Some("Receipt tax rounding".into()), tried: 1 }).unwrap();
        }
        fs::create_dir_all(ledger.join(".trash")).unwrap();
        fs::rename(ledger.join("m_gone.jsonl"), ledger.join(".trash/m_gone.jsonl")).unwrap();
        empty_trash(&store).unwrap();
        let left = crate::conversation_names::names(&store);
        assert!(left.contains_key("m_kept") && !left.contains_key("m_gone"), "{left:?}");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn empty_trash_removes_compares_whose_answers_are_gone() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        write_mission(&ledger, "m_gone_a", "2026-09-17T10:00:00.000Z", "a");
        write_mission(&ledger, "m_gone_b", "2026-09-17T10:00:00.000Z", "b");
        write_mission(&ledger, "m_kept_a", "2026-09-17T10:00:00.000Z", "c");
        write_mission(&ledger, "m_kept_b", "2026-09-17T10:00:00.000Z", "d");

        let cmp_store = crate::compare::CompareStore::from_store(&store).unwrap();
        let r1 = crate::compare::CompareRoute::new("codex", "gpt-6");
        let r2 = crate::compare::CompareRoute::new("claude", "sonnet");
        let gone_cmp = cmp_store
            .create(crate::compare::CreateCompareInput {
                teammate_id: None,
                prompt: "Gone".into(),
                routes: vec![r1.clone(), r2.clone()],
                changes: false,
                changes_in: None,
                blind: false,
                base: None,
                rerun_of: None,
            })
            .unwrap();
        cmp_store.add_turn(&gone_cmp.compare_id, crate::compare::CompareSlotId::A, "m_gone_a").unwrap();
        cmp_store.add_turn(&gone_cmp.compare_id, crate::compare::CompareSlotId::B, "m_gone_b").unwrap();

        let kept_cmp = cmp_store
            .create(crate::compare::CreateCompareInput {
                teammate_id: None,
                prompt: "Kept".into(),
                routes: vec![r1, r2],
                changes: false,
                changes_in: None,
                blind: false,
                base: None,
                rerun_of: None,
            })
            .unwrap();
        cmp_store.add_turn(&kept_cmp.compare_id, crate::compare::CompareSlotId::A, "m_kept_a").unwrap();
        cmp_store.add_turn(&kept_cmp.compare_id, crate::compare::CompareSlotId::B, "m_kept_b").unwrap();

        // Create a dummy copy folder for `gone_cmp` in the store's compare root
        let copy_dir = crate::compare_copies::compare_root(&store).join(format!("{}-a", gone_cmp.compare_id));
        fs::create_dir_all(&copy_dir).unwrap();

        delete_mission(&ledger, "m_gone_a", &[]).unwrap();
        delete_mission(&ledger, "m_gone_b", &[]).unwrap();
        delete_mission(&ledger, "m_kept_a", &[]).unwrap();

        assert_eq!(empty_trash(&store).unwrap(), 3);
        assert!(cmp_store.get(&gone_cmp.compare_id).unwrap().is_none());
        assert!(!copy_dir.exists());
        assert!(cmp_store.get(&kept_cmp.compare_id).unwrap().is_some());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_terminal_conversation_deleted_for_good_may_be_brought_in_again() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        let brought_in = |mission: &str, session: &str| {
            write_mission(&ledger, mission, "2026-09-17T10:00:00.000Z", "a");
            let path = ledger.join(format!("{mission}.jsonl"));
            let started = json!({"recordType": "mission.event", "event": {"type": "mission.started", "payload": {"runtimeThreadId": session}}});
            let words = fs::read_to_string(&path).unwrap();
            fs::write(&path, format!("{words}{started}\n")).unwrap();
        };
        for (mission, session) in [("m_gone", "ses_gone"), ("m_half", "ses_half"), ("m_half_live", "ses_half"), ("m_pending", "ses_pending")] {
            brought_in(mission, session);
        }
        store.save_json("terminal-imports.json", &json!({
            "ses_gone": {"through": "2026-09-17T10:00:00.000Z"}, "ses_half": {"through": "2026-09-17T10:00:00.000Z"},
            "ses_pending": {"pending": {}}, "ses_other": {"through": "2026-09-17T10:00:00.000Z"},
        })).unwrap();
        for mission in ["m_gone", "m_half", "m_pending"] {
            delete_mission(&ledger, mission, &[]).unwrap();
        }
        let named = || {
            let imports = store.seeded_json("terminal-imports.json", json!({})).unwrap();
            let mut ids: Vec<String> = imports.as_object().unwrap().keys().cloned().collect();
            ids.sort();
            ids
        };
        assert_eq!(named().len(), 4, "in the Trash it still counts as brought in");
        assert_eq!(empty_trash(&store).unwrap(), 3);
        assert_eq!(named(), ["ses_half", "ses_other", "ses_pending"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn emptying_the_trash_spares_a_conversation_deleted_again_since_it_was_shown() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        for id in ["mission_again", "mission_as_shown"] {
            write_mission(&ledger, id, "2026-09-17T10:00:00.000Z", "a");
            assert!(delete_mission(&ledger, id, &[]).unwrap());
        }
        let shown = list_trashed_missions(&ledger).unwrap();
        assert_eq!(shown.len(), 2);
        // Put back, continued and deleted again while the question was open.
        assert!(restore_mission(&ledger, "mission_again").unwrap());
        write_mission(&ledger, "mission_again", "2026-09-17T10:00:00.000Z", "a, with more said since");
        assert!(delete_mission(&ledger, "mission_again", &[]).unwrap());
        assert_eq!(empty_reviewed_dir(&ledger, &shown).unwrap(), (1, vec!["mission_as_shown".to_owned()]));
        assert!(restore_mission(&ledger, "mission_again").unwrap());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn job252_a_delete_waits_for_the_ledgers_own_late_writer() {
        use std::sync::mpsc;
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        let id = "mission_late";
        write_mission(&ledger, id, "2026-09-17T10:00:00.000Z", "a");
        let path = ledger.join(format!("{id}.jsonl"));
        let (entered, holding) = mpsc::channel();
        let (release, held) = mpsc::channel::<()>();
        let (answer, finished) = mpsc::channel();
        let writer_path = path.clone();
        let writer = std::thread::spawn(move || crate::ledger_write::ledger_turn(&writer_path, || {
            #[cfg(windows)]
            let _file = {
                use std::os::windows::fs::OpenOptionsExt;
                fs::OpenOptions::new().read(true).share_mode(1 | 2).open(&writer_path).unwrap()
            };
            entered.send(()).unwrap();
            let _ = held.recv_timeout(crate::load_waits::UNDER_LOAD);
        }));
        holding.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
        let dir = ledger.clone();
        let deleting = std::thread::spawn(move || answer.send(delete_mission(&dir, id, &[])).unwrap());
        let deadline = std::time::Instant::now() + crate::load_waits::UNDER_LOAD;
        let (queued, early) = loop {
            if crate::ledger_write::ledger_waiting_for_test(&path) >= 2 { break (true, None); }
            if let Ok(result) = finished.try_recv() { break (false, Some(result)); }
            if std::time::Instant::now() >= deadline { break (false, None); }
            std::thread::yield_now();
        };
        let still_here = path.is_file();
        let _ = release.send(());
        writer.join().unwrap();
        let result = early.unwrap_or_else(|| finished.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap());
        deleting.join().unwrap();
        assert!(queued && still_here, "the delete answered before the held writer let its exact ledger go");
        assert_eq!(result, Ok(true));
        assert!(!path.exists());
        assert!(restore_mission(&ledger, id).unwrap());
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn job252_an_unremoved_trash_record_keeps_its_owner_and_reference() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        let id = "mission_held";
        write_mission(&ledger, id, "2026-09-17T10:00:00.000Z", "a");
        crate::people::record_owner(&store, id, "tm_wren").unwrap();
        let folder = root.join("fixture_ref");
        fs::create_dir_all(&folder).unwrap();
        let item = crate::references::add_folder(&store, &folder).unwrap();
        crate::references::bind(&store, id, None, std::slice::from_ref(&item.id), None).unwrap();
        assert!(delete_mission(&ledger, id, &[]).unwrap());
        let path = trash_path(&ledger, id).unwrap();
        let original = fs::read(&path).unwrap();
        #[cfg(windows)]
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new().read(true).share_mode(1 | 2).open(&path).unwrap()
        };
        #[cfg(unix)]
        let held = {
            use std::os::unix::fs::PermissionsExt;
            let dir = path.parent().unwrap().to_owned();
            let permissions = fs::metadata(&dir).unwrap().permissions();
            // This is an ordinary-user delete refusal, not an artificial
            // error or a privileged test. Always restore fixture access.
            struct Restore(PathBuf, fs::Permissions);
            impl Drop for Restore { fn drop(&mut self) { let _ = fs::set_permissions(&self.0, self.1.clone()); } }
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).unwrap();
            Restore(dir, permissions)
        };
        let count = empty_trash(&store).unwrap();
        let still = fs::read(&path).ok();
        let owner = crate::people::owner_of(&store, id);
        let refs = crate::references::select(&store, None, Some(std::slice::from_ref(&item.id)));
        drop(held);
        assert_eq!(count, 0, "ordinary user could not delete this held record");
        assert_eq!(still.as_deref(), Some(original.as_slice()));
        assert_eq!(owner.as_deref(), Some("tm_wren"));
        assert!(refs.is_ok());
        assert_eq!(empty_trash(&store).unwrap(), 1);
        assert_eq!(crate::people::owner_of(&store, id), None);
        assert!(crate::references::select(&store, None, Some(std::slice::from_ref(&item.id))).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn emptying_the_trash_as_reviewed_keeps_a_conversation_put_in_it_again_since() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        let id = "mission_again";
        write_mission(&ledger, id, "2026-09-17T10:00:00.000Z", "first words");
        assert!(delete_mission(&ledger, id, &[]).unwrap());
        let reviewed = list_trashed_missions(&ledger).unwrap();
        // While the Trash list was open, the conversation came back, was written to, and was put in the Trash again.
        assert!(restore_mission(&ledger, id).unwrap());
        write_mission(&ledger, id, "2026-09-17T10:00:00.000Z", "newer words");
        assert!(delete_mission(&ledger, id, &[]).unwrap());
        let newer = fs::read(trash_path(&ledger, id).unwrap()).unwrap();
        assert_eq!(empty_reviewed(&store, &reviewed).unwrap(), 0, "the list that was looked at did not show this one");
        assert_eq!(fs::read(trash_path(&ledger, id).unwrap()).unwrap(), newer);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_conversation_that_is_still_running_is_not_put_in_the_trash() {
        let (root, store) = temp_store();
        let ledger = store.ledger_dir().unwrap();
        let id = "mission_running";
        write_mission(&ledger, id, "2026-09-17T10:00:00.000Z", "still working");
        let before = fs::read(ledger.join(format!("{id}.jsonl"))).unwrap();
        assert_eq!(delete_mission(&ledger, id, &["mission_other".into(), id.into()]), Err(STILL_RUNNING.into()));
        assert_eq!(fs::read(ledger.join(format!("{id}.jsonl"))).unwrap(), before, "the running conversation stays where it is");
        assert!(list_trashed_missions(&ledger).unwrap().is_empty());
        assert!(delete_mission(&ledger, id, &["mission_other".into()]).unwrap(), "once it has stopped it can go");
        let _ = fs::remove_dir_all(root);
    }
}
