//! Electron apps/desktop/src/main/retention.test.ts, through Native's Settings host.
use super::*;
use chrono::{DateTime, Duration};
use serde_json::json;
use std::fs;

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-09-02T12:00:00.000Z").unwrap().with_timezone(&Utc)
}
fn at(days: i64) -> String {
    (now() - Duration::days(days)).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

struct Profile {
    root: PathBuf,
    store: Store,
    history: PathBuf,
}
impl Profile {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-retention-{}", locust_core::native::uuid_v4().unwrap()));
        let store = Store::new(root.join("native"), root.join("electron")).unwrap();
        let history = store.ledger_dir().unwrap();
        fs::create_dir_all(&history).unwrap();
        Self { root, store, history }
    }
    fn turn(&self, id: &str, when: &str) -> PathBuf {
        let path = self.history.join(format!("{id}.jsonl"));
        let header = json!({
            "schemaVersion": 27, "recordType": "mission.created", "ledgerSequence": 1,
            "occurredAt": when, "metadata": {
                "missionId": id, "runId": format!("run_{id}"), "prompt": "Inspect",
                "runtime": "codex", "model": "account-default", "createdAt": when
            }
        });
        fs::write(&path, format!("{header}\n")).unwrap();
        path
    }
    fn state(&self) -> State {
        let mut s = State::default();
        s.data = Some(self.store.clone());
        s
    }
    fn request(&self, days: Option<f64>, dry_run: Option<bool>, only: Option<&[String]>, running: impl FnOnce() -> Vec<String>) -> Result<PruneResult, String> {
        request_retention(Some(&self.store), days, dry_run, only, now(), running)
    }
}
impl Drop for Profile {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); }
}

// apps/desktop/src/main/retention.test.ts:41–43
// case: is computed from the host clock, not from anything the window sent
#[test]
fn the_native_host_subtracts_days_from_its_own_now() {
    assert_eq!(retention::retention_cutoff(Some(30.0), now()).unwrap().to_rfc3339_opts(chrono::SecondsFormat::Millis, true), "2026-08-03T12:00:00.000Z");
    let p = Profile::new();
    p.turn("before", "2026-08-03T11:59:59.999Z");
    p.turn("boundary", "2026-08-03T12:00:00.000Z");
    p.turn("after", "2026-08-03T12:00:00.001Z");
    let result = p.request(Some(30.0), None, None, Vec::new).unwrap();
    assert_eq!(result.deleted, ["before"]);
}

// apps/desktop/src/main/retention.test.ts:45–49
// case: refuses an age that is not a finite number of days
#[test]
fn the_native_host_needs_a_finite_age() {
    let p = Profile::new();
    let path = p.turn("old", &at(40));
    // String/object/null IPC values have no Native ingress: Option<f64> carries absence and numeric non-finites.
    for value in [None, Some(f64::NAN), Some(f64::INFINITY), Some(f64::NEG_INFINITY)] {
        assert_eq!(p.request(value, Some(false), None, Vec::new).unwrap_err(), "Choose an age between 1 and 3650 days.");
    }
    assert!(path.is_file());
}

// apps/desktop/src/main/retention.test.ts:51–57
// case: refuses an age outside its bounds, in either direction
#[test]
fn the_native_host_accepts_both_age_bounds_and_rejects_beyond_them() {
    let p = Profile::new();
    for age in [0, -1, retention::MAX_RETENTION_DAYS + 1] {
        assert!(p.request(Some(age as f64), None, None, Vec::new).is_err());
    }
    for age in [retention::MIN_RETENTION_DAYS, retention::MAX_RETENTION_DAYS] {
        assert!(p.request(Some(age as f64), None, None, Vec::new).unwrap().previewed);
    }
}

// apps/desktop/src/main/retention.test.ts:61–93
// case: previews by default, and only an explicit false actually deletes
#[test]
fn default_and_explicit_preview_leave_the_ledger_in_place() {
    let p = Profile::new();
    let path = p.turn("mission_1", &at(40));
    for flag in [None, Some(true)] {
        let result = p.request(Some(30.0), flag, None, Vec::new).unwrap();
        assert!(result.previewed, "only explicit false may move the record");
        assert_eq!(result.deleted, ["mission_1"]);
        assert!(path.is_file());
    }
    let result = p.request(Some(30.0), Some(false), None, Vec::new).unwrap();
    assert!(!result.previewed);
    assert_eq!(result.deleted, ["mission_1"]);
    assert!(!path.exists());
    assert!(p.history.join(".trash/mission_1.jsonl").is_file());
}

// apps/desktop/src/main/retention.test.ts:98–109
// case: deletes only what the preview showed, and leaves the owners for the trash
#[test]
fn confirm_from_settings_keeps_every_unshown_turn_and_the_trashed_turns_owner() {
    let p = Profile::new();
    let shown = p.turn("mission_1", &at(3651));
    p.store.save_json("teammates.json", &json!({
        "schemaVersion": 1, "teammates": [{"teammateId": "teammate_1", "name": "Wren"}],
        "missionOwners": {"mission_1": "teammate_1"}, "settings": {}
    })).unwrap();
    let mut s = p.state();
    crate::backup_section::preview_retention(&mut s);
    crate::backup_section::finish_privacy_test_work(&mut s);
    match &s.settings_panel.privacy.retention {
        RetentionUiState::Preview { ids, .. } => assert_eq!(ids, &["mission_1"]),
        other => panic!("Review must create a plan, not {other:?}"),
    }
    assert!(shown.is_file());
    let unshown = p.turn("mission_later", &at(3651));
    let unbounded_preview = p.request(Some(30.0), Some(true), Some(&["mission_1".into()]), Vec::new).unwrap();
    assert_eq!(unbounded_preview.deleted, ["mission_1", "mission_later"]);
    crate::backup_section::confirm_retention(&mut s);
    crate::backup_section::finish_privacy_test_work(&mut s);
    assert!(matches!(&s.settings_panel.privacy.retention, RetentionUiState::Done(words) if words == "Moved 1 turn to the Trash."));
    assert!(unshown.is_file(), "Confirm has to pass the preview's exact ids");
    assert!(!shown.exists());
    assert!(p.history.join(".trash/mission_1.jsonl").is_file());
    assert_eq!(locust_core::people::mission_owners(&p.store).unwrap()["mission_1"], "teammate_1");
}

// apps/desktop/src/main/retention.test.ts:111–126
// case: tells the ledger which missions are running, from the transports
#[test]
fn the_native_host_passes_transport_running_ids_to_the_ledger() {
    let p = Profile::new();
    let live = p.turn("mission_live", &at(40));
    let old = p.turn("mission_old", &at(40));
    let result = p.request(Some(30.0), Some(false), None, || vec!["mission_live".into()]).unwrap();
    assert_eq!(result.kept_as_running, ["mission_live"], "transport running IDs must reach the ledger");
    assert_eq!(result.deleted, ["mission_old"]);
    assert!(live.is_file());
    assert!(!old.exists());
}

// apps/desktop/src/main/retention.test.ts:128–138
// case: refuses an age it will not honour, without touching the ledger
#[test]
fn an_invalid_age_is_refused_before_the_host_lists_history() {
    let p = Profile::new();
    fs::remove_dir(&p.history).unwrap();
    fs::write(&p.history, b"not a directory").unwrap();
    assert_eq!(p.request(Some(0.0), Some(false), None, Vec::new).unwrap_err(), "Choose an age between 1 and 3650 days.");
    assert!(!p.history.join(".trash").exists());
}

// apps/desktop/src/main/retention.test.ts:140–152
// case: reports a failed prune as one, rather than as an empty success
#[test]
fn an_unlistable_history_returns_a_prune_error_not_an_empty_result() {
    let p = Profile::new();
    fs::remove_dir(&p.history).unwrap();
    fs::write(&p.history, b"not a directory").unwrap();
    assert_eq!(p.request(Some(30.0), Some(false), None, Vec::new).unwrap_err(), "The missions could not be pruned.");
}

// apps/desktop/src/main/retention.test.ts:156–164
// case: passes the ledger report through
#[test]
fn settings_keeps_the_native_storage_report_and_its_date() {
    let p = Profile::new();
    let files: Vec<_> = (1..=4).map(|n| p.turn(&format!("mission_{n}"), &at(n))).collect();
    let expected = StorageReport {
        mission_count: 4, unreadable_count: 0, oldest_updated_at: Some(at(4)),
        byte_total: files.iter().map(|f| fs::metadata(f).unwrap().len()).sum(),
    };
    let mut s = p.state();
    reload(&mut s);
    crate::backup_section::finish_privacy_test_work(&mut s);
    assert_eq!(s.settings_panel.privacy.storage, Some(Ok(expected)));
}

// apps/desktop/src/main/retention.test.ts:166–175
// case: says it could not be measured rather than reporting an empty history
#[test]
fn settings_keeps_a_storage_error_not_an_empty_report() {
    let p = Profile::new();
    fs::remove_dir(&p.history).unwrap();
    fs::write(&p.history, b"not a directory").unwrap();
    let mut s = p.state();
    reload(&mut s);
    crate::backup_section::finish_privacy_test_work(&mut s);
    assert_eq!(s.settings_panel.privacy.storage, Some(Err("The local mission history could not be measured.".into())));
}

// main/index.ts reads its own transports at the press. Here the engine is another process, and the list the window draws
// from can miss a turn the phone or another window just started: both presses ask it again, and an engine that cannot
// answer deletes and restores nothing.
#[test]
fn deleting_old_turns_and_restoring_ask_what_is_running_at_the_press() {
    for (fresh, restore_says) in [
        (Ok(vec!["mission_1".to_owned()]), "A run is going. Restore once it has finished or been stopped."),
        (Err("gone".to_owned()), "Locust could not check for running turns, so nothing was restored. Try again."),
    ] {
        let p = Profile::new();
        let path = p.turn("mission_1", &at(3651));
        let mut s = p.state();
        s.settings_panel.own_copies = Some(crate::own_copies::with_live_missions(Vec::new()));
        crate::backup_section::preview_retention(&mut s);
        crate::backup_section::finish_privacy_test_work(&mut s);
        assert!(matches!(&s.settings_panel.privacy.retention, RetentionUiState::Preview { ids, .. } if ids == &["mission_1"]));
        s.settings_panel.own_copies = Some(crate::own_copies::with_fresh_answer(fresh.clone()));
        crate::backup_section::confirm_retention(&mut s);
        crate::backup_section::finish_privacy_test_work(&mut s);
        assert!(path.is_file(), "{fresh:?}: the turn is still being written");
        match (&fresh, &s.settings_panel.privacy.retention) {
            (Ok(_), RetentionUiState::Done(words)) => assert_eq!(words, "Moved 0 turns to the Trash."),
            (Err(_), RetentionUiState::Error(why)) => assert_eq!(why, "The missions could not be pruned."),
            (_, other) => panic!("{fresh:?}: {other:?}"),
        }

        let backup = p.root.join("backup");
        s.settings_panel.privacy.backup = BackupUiState::Preview {
            reading: BackupReading {
                folder: backup,
                manifest: locust_core::profile_backup::BackupManifest {
                    schema: 1, app: "Locust".into(), app_version: "0.0.0".into(), created_at: at(1),
                    counts: Default::default(), files: Vec::new(), left_out: Vec::new(),
                },
                bytes: 0,
            },
            current: Default::default(),
        };
        crate::backup_section::confirm_restore(&mut s);
        crate::backup_section::finish_privacy_test_work(&mut s);
        assert!(matches!(&s.settings_panel.privacy.backup, BackupUiState::Error(why) if why == restore_says), "{fresh:?}: {:?}", s.settings_panel.privacy.backup);
        assert!(!p.store.root().join(locust_core::profile_backup::PENDING_RESTORE_FILE).exists());
    }
}

#[test]
fn job225_retention_review_refuses_an_unknown_engine_instead_of_measuring_as_idle(){
    let p=Profile::new();let path=p.turn("mission_1",&at(3651));
    let mut s=p.state();
    s.settings_panel.own_copies=Some(crate::own_copies::with_fresh_answer(Err("engine not known".into())));
    crate::backup_section::preview_retention(&mut s);
    crate::backup_section::finish_privacy_test_work(&mut s);
    assert!(matches!(&s.settings_panel.privacy.retention,RetentionUiState::Error(why) if why=="The local mission history could not be measured."));
    assert!(path.is_file());
}
