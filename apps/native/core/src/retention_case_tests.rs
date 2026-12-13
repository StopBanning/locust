//! Independent, real-files fixtures ported from packages/mission-store/test/retention.test.ts.
use super::*;
use super::tests::{at, now, remaining, seed, temp_root};

struct History(PathBuf);
impl History {
    fn new(specs: &[(&str, i64, Option<&str>)]) -> Self {
        let root = temp_root();
        seed(&root, specs);
        Self(root)
    }

    fn prune(&self, dry_run: bool, only: Option<&[String]>, running: &[String]) -> PruneResult {
        prune_missions(&self.0, Some(30.0), dry_run, only, running, now()).unwrap()
    }
}
impl Drop for History {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// packages/mission-store/test/retention.test.ts:66–75
// case: deletes what is older than the cutoff and keeps what is not
#[test]
fn only_records_older_than_the_cutoff_move_to_trash() {
    let h = History::new(&[("mission_old", 40, None), ("mission_recent", 2, None), ("mission_boundary", 30, None)]);
    assert_eq!(h.prune(false, None, &[]).deleted, ["mission_old"]);
    assert_eq!(remaining(&h.0), ["mission_boundary", "mission_recent"]);
    assert!(h.0.join(".trash/mission_old.jsonl").is_file());
}

// packages/mission-store/test/retention.test.ts:77–88
// case: keeps an old mission that a kept conversation continues from
#[test]
fn an_old_parent_stays_when_its_child_is_recent() {
    let h = History::new(&[("mission_first", 40, None), ("mission_reply", 1, Some("mission_first"))]);
    let r = h.prune(false, None, &[]);
    assert!(r.deleted.is_empty());
    assert_eq!(r.kept_for_continuity, ["mission_first"]);
    assert_eq!(remaining(&h.0), ["mission_first", "mission_reply"]);
}

// packages/mission-store/test/retention.test.ts:90–105
// case: keeps the whole chain behind a kept mission, not just its parent
#[test]
fn all_ancestors_stay_when_the_chain_has_a_recent_tip() {
    let h = History::new(&[("mission_one", 60, None), ("mission_two", 50, Some("mission_one")),
        ("mission_three", 45, Some("mission_two")), ("mission_four", 1, Some("mission_three"))]);
    let r = h.prune(false, None, &[]);
    assert!(r.deleted.is_empty());
    assert_eq!(r.kept_for_continuity, ["mission_one", "mission_three", "mission_two"]);
    assert_eq!(remaining(&h.0), ["mission_four", "mission_one", "mission_three", "mission_two"]);
}

// packages/mission-store/test/retention.test.ts:119–133
// case: previews exactly what it would delete, and deletes nothing
#[test]
fn preview_is_the_same_plan_without_any_move() {
    let h = History::new(&[("mission_old", 40, None), ("mission_first", 40, None), ("mission_reply", 1, Some("mission_first"))]);
    let preview = h.prune(true, None, &[]);
    assert_eq!(preview.deleted, ["mission_old"]);
    assert_eq!(preview.kept_for_continuity, ["mission_first"]);
    assert_eq!(remaining(&h.0).len(), 3);
    assert!(!h.0.join(".trash").exists());
    assert_eq!(h.prune(false, None, &[]).deleted, preview.deleted);
    assert_eq!(remaining(&h.0), ["mission_first", "mission_reply"]);
}

// packages/mission-store/test/retention.test.ts:135–145
// case: never deletes a mission the caller says is running
#[test]
fn a_running_id_is_kept_even_when_it_is_old() {
    let h = History::new(&[("mission_old", 40, None), ("mission_running", 40, None)]);
    let r = h.prune(false, None, &["mission_running".into()]);
    assert_eq!(r.deleted, ["mission_old"]);
    assert_eq!(r.kept_as_running, ["mission_running"]);
    assert_eq!(remaining(&h.0), ["mission_running"]);
}

// packages/mission-store/test/retention.test.ts:147–156
// case: protects the conversation behind a running mission too
#[test]
fn a_running_id_keeps_its_old_parent() {
    let h = History::new(&[("mission_first", 40, None), ("mission_running", 40, Some("mission_first"))]);
    let r = h.prune(false, None, &["mission_running".into()]);
    assert!(r.deleted.is_empty());
    assert_eq!(r.kept_for_continuity, ["mission_first"]);
    assert_eq!(remaining(&h.0), ["mission_first", "mission_running"]);
}

// packages/mission-store/test/retention.test.ts:158–168
// case: leaves a file it cannot read alone rather than guessing its age
#[test]
fn malformed_json_is_never_aged() {
    let h = History::new(&[("mission_old", 40, None)]);
    fs::write(h.0.join("mission_broken.jsonl"), "not json at all\n").unwrap();
    assert_eq!(h.prune(false, None, &[]).deleted, ["mission_old"]);
    assert_eq!(remaining(&h.0), ["mission_broken"]);
}

// packages/mission-store/test/retention.test.ts:170–203
// case: protects an old parent named by a file the full reader refuses
#[test]
fn a_future_schema_header_keeps_its_parent_without_dating_the_file() {
    let h = History::new(&[("mission_first", 40, None), ("mission_reply", 1, Some("mission_first"))]);
    let path = h.0.join("mission_reply.jsonl");
    let mut row: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    row["schemaVersion"] = Value::from(MAX_KNOWN_SCHEMA_VERSION + 1);
    let bytes = format!("{row}\n");
    assert!(ledger::recover(bytes.as_bytes()).unreadable);
    fs::write(path, bytes).unwrap();
    let r = h.prune(false, None, &[]);
    assert!(r.deleted.is_empty());
    assert_eq!(r.kept_for_continuity, ["mission_first"]);
    assert_eq!(remaining(&h.0), ["mission_first", "mission_reply"]);
}

// packages/mission-store/test/retention.test.ts:205–220
// case: deletes nothing at all while any ledger cannot be read
#[test]
fn an_unopenable_ledger_stops_the_complete_prune() {
    let h = History::new(&[("mission_old", 40, None)]);
    fs::create_dir(h.0.join("mission_locked.jsonl")).unwrap();
    let r = h.prune(false, None, &[]);
    assert!(r.deleted.is_empty());
    assert_eq!(r.unreadable, ["mission_locked"]);
    assert_eq!(remaining(&h.0), ["mission_old"]);
    assert!(!h.0.join(".trash").exists());
}

// packages/mission-store/test/retention.test.ts:222–234
// case: deletes only the missions the confirmation named, whatever else has aged
#[test]
fn only_the_confirmed_ledger_moves() {
    let h = History::new(&[("mission_shown", 40, None), ("mission_aged_since", 40, None)]);
    assert_eq!(h.prune(false, Some(&["mission_shown".into()]), &[]).deleted, ["mission_shown"]);
    assert_eq!(remaining(&h.0), ["mission_aged_since"]);
    let excessive = vec!["mission_aged_since".into(); 10_001];
    assert!(prune_missions(&h.0, Some(30.0), false, Some(&excessive), &[], now()).is_err());
    assert_eq!(remaining(&h.0), ["mission_aged_since"], "an excessive selection cannot become unbounded");
}

// packages/mission-store/test/retention.test.ts:236–259
// case: reports a file it could not delete instead of losing the ones it did
#[test]
fn a_move_failure_never_erases_the_successful_moves() {
    let h = History::new(&[("mission_one", 40, None), ("mission_two", 40, None), ("mission_three", 40, None)]);
    let r = prune_missions_with_move(&h.0, Some(30.0), false, None, &[], now(), |dir, id| {
        if id == "mission_two" { Err(io::Error::other("EBUSY")) } else { move_to_trash(dir, id) }
    }).unwrap();
    assert_eq!(r.deleted, ["mission_one", "mission_three"]);
    assert_eq!(r.failed, ["mission_two"]);
    assert_eq!(remaining(&h.0), ["mission_two"]);
}

// packages/mission-store/test/retention.test.ts:272–284
// case: counts the missions and their bytes, and dates the oldest by the record a prune would judge
#[test]
fn report_uses_newest_written_record_and_real_bytes() {
    let h = History::new(&[("mission_one", 40, None), ("mission_two", 1, None)]);
    let first = h.0.join("mission_one.jsonl");
    let mut header: Value = serde_json::from_str(&fs::read_to_string(&first).unwrap()).unwrap();
    header["schemaVersion"] = Value::from(28);
    let occurrence = serde_json::json!({"schemaVersion":28, "recordType":"mission.event", "ledgerSequence":2, "occurredAt":at(39)});
    fs::write(&first, format!("{header}\n{occurrence}\n")).unwrap();
    let byte_total = fs::metadata(&first).unwrap().len() + fs::metadata(h.0.join("mission_two.jsonl")).unwrap().len();
    assert_eq!(read_storage_report(&h.0).unwrap(), StorageReport {
        mission_count: 2, byte_total, unreadable_count: 0, oldest_updated_at: Some(at(39)),
    });
}

// packages/mission-store/test/retention.test.ts:286–289
// case: reports an empty history as empty rather than failing
#[test]
fn an_empty_history_has_no_date_or_bytes() {
    let h = History::new(&[]);
    assert_eq!(read_storage_report(&h.0).unwrap(), StorageReport::default());
}

// packages/mission-store/test/retention.test.ts:291–304
// case: counts a file it cannot read separately, instead of leaving it out of a date it is inside
#[test]
fn unreadable_history_bytes_are_counted_separately_from_dates() {
    let h = History::new(&[("mission_one", 40, None)]);
    let bad = b"not json at all\n";
    fs::write(h.0.join("mission_broken.jsonl"), bad).unwrap();
    let byte_total = fs::metadata(h.0.join("mission_one.jsonl")).unwrap().len() + bad.len() as u64;
    assert_eq!(read_storage_report(&h.0).unwrap(), StorageReport {
        mission_count: 2, byte_total, unreadable_count: 1, oldest_updated_at: Some(at(40)),
    });
}

// Electron packages/mission-store/src/index.ts:2304–2488 (af9822642): a ledger is dated only once the full reader takes
// it, and that reader takes schema versions 1 to the newest it knows. A version 0 header is not a dated mission.
#[test]
fn a_schema_zero_header_is_never_aged() {
    let h = History::new(&[("mission_old", 40, None), ("mission_zero", 40, None)]);
    let path = h.0.join("mission_zero.jsonl");
    let mut row: Value = serde_json::from_str(fs::read_to_string(&path).unwrap().lines().next().unwrap()).unwrap();
    row["schemaVersion"] = Value::from(0);
    fs::write(&path, format!("{row}\n")).unwrap();
    assert!(ledger::recover(fs::read(&path).unwrap().as_slice()).unreadable);
    assert_eq!(h.prune(false, None, &[]).deleted, ["mission_old"]);
    assert_eq!(remaining(&h.0), ["mission_zero"]);
}
