//! Electron's `main/usage-carried-from-another-computer.test.ts` (4 cases). Fixed 20 Nov: Rust never read the
//! numbers-only `usage-carried.jsonl`, so Usage left out every turn carried from another computer.
use super::*;
use crate::usage::{UsageRange, usage_summary};
use serde_json::json;

fn turn() -> Value {
    json!({"at": "2026-10-01T10:00:00.000Z", "runtime": "claude", "model": "claude-opus-5-5", "conversation": "mission_a",
        "inputTokens": 1200, "outputTokens": 300, "cacheReadTokens": 900, "plan": true})
}

fn with(key: &str, value: Value) -> Value {
    let mut row = turn();
    row[key] = value;
    row
}

fn expected() -> UsageTurn {
    UsageTurn {
        at: "2026-10-01T10:00:00.000Z".into(),
        runtime: "claude".into(),
        model: "claude-opus-5-5".into(),
        conversation: "mission_a".into(),
        input_tokens: Some(1200),
        output_tokens: Some(300),
        cache_read_tokens: Some(900),
        cache_write_tokens: None,
        usd: None,
        premium_requests: None,
        plan: true,
    }
}

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch(tag: &str) -> Scratch {
    let dir = std::env::temp_dir().join(format!("locust-usage-carried-{tag}-{}", crate::invariants::unique_nanos()));
    fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

// case: keeps a turn of numbers, and nothing it does not name
#[test]
fn keeps_a_turn_of_numbers_and_nothing_it_does_not_name() {
    let mut row = turn();
    row["prompt"] = json!("secret words");
    row["teammate"] = json!("Wren");
    assert_eq!(carried_turn(&row), Some(expected()));
    // The numbers it does name all come through; money and premium requests too.
    let mut all = turn();
    all["cacheWriteTokens"] = json!(40);
    all["usd"] = json!(0.25);
    all["premiumRequests"] = json!(2);
    let kept = carried_turn(&all).unwrap();
    assert_eq!((kept.cache_write_tokens, kept.usd, kept.premium_requests), (Some(40), Some(0.25), Some(2.0)));
    // A turn with no plan says so.
    let mut unplanned = turn();
    unplanned.as_object_mut().unwrap().remove("plan");
    assert!(!carried_turn(&unplanned).unwrap().plan);
}

// case: leaves out a line that is not a turn
#[test]
fn leaves_out_a_line_that_is_not_a_turn() {
    assert_eq!(carried_turn(&with("at", json!("yesterday"))), None);
    assert_eq!(carried_turn(&with("runtime", json!("Claude Code"))), None);
    assert_eq!(carried_turn(&with("inputTokens", json!(-1))), None);
    assert_eq!(carried_turn(&with("usd", json!("free"))), None);
    assert_eq!(carried_turn(&with("plan", json!("yes"))), None);
    assert_eq!(carried_turn(&Value::Null), None);
    // And the lengths usage-carried.ts allows: a time past 40 characters, a model or conversation past 200, or none.
    assert_eq!(carried_turn(&with("at", json!(format!("2026-10-01T10:00:00.000Z{}", " ".repeat(20))))), None);
    assert_eq!(carried_turn(&with("model", json!("m".repeat(201)))), None);
    assert!(carried_turn(&with("model", json!("m".repeat(200)))).is_some());
    assert_eq!(carried_turn(&with("conversation", json!(""))), None);
    assert_eq!(carried_turn(&with("runtime", json!("r".repeat(41)))), None);
    assert_eq!(carried_turn(&with("plan", json!(false))), None);
    assert_eq!(carried_turn(&json!([turn()])), None);
}

// case: reads every good line of the file, and no file as none
#[test]
fn reads_every_good_line_of_the_file_and_no_file_as_none() {
    let dir = scratch("file");
    let path = dir.0.join(USAGE_CARRIED_FILE);
    assert_eq!(carried_usage(&path), Vec::new());
    let lines = [turn().to_string(), "not json".into(), with("at", json!("x")).to_string(), String::new(),
        with("conversation", json!("mission_b")).to_string()];
    fs::write(&path, lines.join("\n")).unwrap();
    let carried = carried_usage(&path);
    assert_eq!(carried.len(), 2);
    let now = chrono::TimeZone::from_utc_datetime(&chrono::Local, &chrono::NaiveDate::from_ymd_opt(2026, 10, 2).unwrap().and_hms_opt(0, 0, 0).unwrap());
    assert_eq!(usage_summary(&carried, UsageRange::All, now).turns, 2);
}

// case: is added to the ledger where Usage is read
#[test]
fn is_added_to_the_ledger_where_usage_is_read() {
    let dir = scratch("store");
    for folder in ["native", "electron"] {
        fs::create_dir_all(dir.0.join(folder)).unwrap();
    }
    let store = Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    fs::write(store.electron().join(USAGE_CARRIED_FILE), format!("{}\n", turn())).unwrap();
    fs::write(store.root().join(USAGE_CARRIED_FILE), format!("{}\n", with("conversation", json!("mission_here")))).unwrap();
    let ledger_only = usage_turns(&store).unwrap();
    let with_carried = usage_turns_with_carried(&store).unwrap();
    assert_eq!(with_carried.len(), ledger_only.len() + 2);
    let conversations: Vec<&str> = with_carried.iter().map(|t| t.conversation.as_str()).collect();
    assert!(conversations.contains(&"mission_a") && conversations.contains(&"mission_here"), "{conversations:?}");
    // Wherever Usage is read: the Usage panel and Home's usage line, never the ledger-only turns.
    for (name, source) in [("usage_panel", include_str!("../../src/ui/usage_panel.rs")), ("usage_line", include_str!("../../src/ui/usage_line.rs"))] {
        assert!(source.contains("usage_ledger::usage_turns_with_carried("), "{name} leaves out carried usage");
        assert!(!source.contains("usage_ledger::usage_turns("), "{name} still reads the ledger alone");
    }
}

/// The spending limits read a ledger folder a person has linked elsewhere, as they did before the browser's window
/// existed: refusing it would stop every paid run. What is sent to a browser refuses the link.
#[cfg(unix)]
#[test]
fn a_linked_ledger_folder_counts_for_this_computers_limits_and_is_refused_to_a_browser() {
    let root = scratch("linked");
    let store = Store::with_codex(root.0.join("native"), root.0.join("electron"), vec![]).unwrap();
    fs::create_dir_all(store.root()).unwrap();
    let elsewhere = root.0.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let ledger = store.root().join("mission-ledger");
    std::os::unix::fs::symlink(&elsewhere, &ledger).unwrap();
    assert!(usage_turns_readable(&store).is_ok());
    assert_eq!(usage_turns_with_carried_readable(&store).unwrap_err(), USAGE_READ_FAIL);
    assert_eq!(usage_turns_by_mission_readable(&store).unwrap_err(), USAGE_READ_FAIL);

    // A record that is a link: the same two answers.
    fs::remove_file(&ledger).unwrap();
    fs::create_dir_all(&ledger).unwrap();
    let record = elsewhere.join("m_linked.jsonl");
    fs::write(&record, "{}\n").unwrap();
    std::os::unix::fs::symlink(&record, ledger.join("m_linked.jsonl")).unwrap();
    assert!(usage_turns_readable(&store).is_ok());
    assert_eq!(usage_turns_with_carried_readable(&store).unwrap_err(), USAGE_READ_FAIL);
    assert_eq!(usage_turns_by_mission_readable(&store).unwrap_err(), USAGE_READ_FAIL);

    // A damaged one still stops both: a cap is checked on every receipt or not at all.
    fs::write(&record, "not json\n").unwrap();
    assert_eq!(usage_turns_readable(&store).unwrap_err(), USAGE_READ_FAIL);
    assert_eq!(usage_turns_with_carried_readable(&store).unwrap_err(), USAGE_READ_FAIL);
}

#[cfg(any(target_os="linux",target_os="macos"))]
#[test]
fn job223_browser_usage_checks_the_open_record_not_just_its_old_path() {
    use std::os::unix::fs::symlink;
    let root=scratch("record-swapped");
    let store=Store::with_codex(root.0.join("native"),root.0.join("electron"),vec![]).unwrap();
    let ledger=store.root().join("mission-ledger");
    fs::create_dir_all(&ledger).unwrap();
    let record=ledger.join("m_fixture.jsonl");
    fs::write(&record,"{}\n").unwrap();
    let replacement=root.0.join("outside");
    fs::create_dir(&replacement).unwrap();
    fs::write(replacement.join("m_fixture.jsonl"),"{}\n").unwrap();
    let old=root.0.join("old");
    let (before,after)=(ledger.clone(),replacement.clone());
    BEFORE_USAGE_OPEN.with(|slot|*slot.borrow_mut()=Some(Box::new(move ||{
        fs::rename(&before,old).unwrap();
        symlink(after,before).unwrap();
    })));
    assert_eq!(usage_turns_with_carried_readable(&store).unwrap_err(),USAGE_READ_FAIL);
}

// A broken link means a known ledger cannot be read, not "no spending".
#[cfg(unix)]
#[test]
fn job223_dangling_ledger_refuses_local_spend_instead_of_returning_empty() {
    let root=scratch("dangling");
    let store=Store::with_codex(root.0.join("native"),root.0.join("electron"),vec![]).unwrap();
    fs::create_dir_all(store.root()).unwrap();
    std::os::unix::fs::symlink(root.0.join("not-here"),store.root().join("mission-ledger")).unwrap();
    assert_eq!(usage_turns_readable(&store).unwrap_err(),USAGE_READ_FAIL);
    assert_eq!(usage_turns_with_carried_readable(&store).unwrap_err(),USAGE_READ_FAIL);
}

#[cfg(unix)]
#[test]
fn job223_linked_ledger_money_is_still_counted_for_local_caps() {
    let root=scratch("linked-money");
    let store=Store::with_codex(root.0.join("native"),root.0.join("electron"),vec![]).unwrap();
    fs::create_dir_all(store.root()).unwrap();
    let actual=root.0.join("actual");
    fs::create_dir_all(&actual).unwrap();
    let ledger=store.root().join("mission-ledger");
    let receipt=[
        json!({"recordType":"mission.created","metadata":{"missionId":"m_linked","runtime":"claude","model":"fixture","createdAt":"2026-11-02T00:00:00Z"}}),
        json!({"recordType":"mission.event","event":{"type":"run.completed","occurredAt":"2026-11-02T00:01:00Z","payload":{"usage":{"usd":0.5,"inputTokens":5}}}}),
    ];
    fs::write(actual.join("m_linked.jsonl"),format!("{}\n{}\n",receipt[0],receipt[1])).unwrap();
    std::os::unix::fs::symlink(&actual,&ledger).unwrap();
    let turns=usage_turns_readable(&store).unwrap();
    assert_eq!(turns.len(),1);
    assert_eq!(turns[0].usd,Some(0.5));
    assert_eq!(usage_turns_by_mission_readable(&store).unwrap_err(),USAGE_READ_FAIL);
}

#[test]
fn job251_browser_usage_refuses_a_record_replaced_by_a_directory_before_the_open() {
    let root = scratch("record-became-directory");
    let store = Store::with_codex(root.0.join("native"), root.0.join("electron"), vec![]).unwrap();
    let ledger = store.root().join("mission-ledger");
    fs::create_dir_all(&ledger).unwrap();
    let record = ledger.join("m_fixture.jsonl");
    fs::write(&record, "{}\n").unwrap();
    assert!(usage_turns_with_carried_readable(&store).is_ok());
    let replaced = record.clone();
    BEFORE_USAGE_OPEN.with(|slot| *slot.borrow_mut() = Some(Box::new(move || {
        fs::remove_file(&replaced).unwrap();
        fs::create_dir(&replaced).unwrap();
    })));
    assert_eq!(usage_turns_with_carried_readable(&store).unwrap_err(), USAGE_READ_FAIL);
    assert!(record.is_dir());
}
