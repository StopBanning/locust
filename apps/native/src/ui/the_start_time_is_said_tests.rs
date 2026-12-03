//! Row 55 of Colin's 28 Nov look: a conversation another app started said "Started from another app · Ask mode (read
//! only)" with no start time, where Electron says "Started 2:31 AM" first. Electron's Thread.tsx:1700-1710 draws both
//! lines, the time first (`Started {startedLabel(createdAt)}`, missionView.ts:905, twelve-hour as
//! a-time-of-day-is-twelve-hour.test.ts says), then the other app's line (`otherAppMarker`). No Electron test draws the
//! pair, so these read a turn shaped as Colin's (2026-11-28, mission_883c545a: `startedBy.kind` "mcp", mode "ask") through
//! the ledger the window reads and draw its column, as messages.rs `message_column` does.
use super::*;

/// A folder of this test's own, removed when it goes.
struct Folder(std::path::PathBuf);
impl Folder {
    fn new(tag: &str) -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("locust-start-time-{tag}-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        Folder(dir)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Today at 2:31 AM on this computer's clock, as the ledger records a moment (UTC, RFC 3339).
fn today_at_2_31() -> String {
    use chrono::TimeZone;
    let local = chrono::Local::now().date_naive().and_hms_opt(2, 31, 7).unwrap();
    chrono::Local.from_local_datetime(&local).earliest().expect("2:31 AM is a time today").with_timezone(&chrono::Utc).to_rfc3339()
}

/// Colin's turn: started by another app, in Ask mode, created at `created_at`; read back as the window reads it.
fn colins_turn(folder: &Folder, created_at: &str) -> ledger::Snapshot {
    let id = "mission_quick";
    let record = serde_json::json!({
        "schemaVersion": 27,
        "recordType": "mission.created",
        "metadata": {
            "missionId": id, "prompt": "A quick check for Colin.", "runtime": "claude", "model": "account-default",
            "mode": "ask", "createdAt": created_at, "startedBy": {"kind": "mcp"}
        }
    });
    std::fs::write(folder.0.join(format!("{id}.jsonl")), format!("{record}\n")).unwrap();
    ledger::Session::new(folder.0.clone(), id.into()).poll().unwrap()
}

fn column(snapshot: ledger::Snapshot) -> rune::Runtime<State> {
    let mut s = State::default();
    let header = Teammate { id: "claude".into(), name: "Claude Code".into(), role: String::new(), model: None, runtime: Some("claude".into()), folder: None, runs_in: "ask".into(), account: None, busy: false };
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header,
        conversation: Conversation { conversation_id: Some("mission_quick".into()), turns: Vec::new() },
        items: snapshot.items.clone(),
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot,
        due: f64::INFINITY,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    let mut rt = rune::Runtime::new(s, |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Claude Code", &Palette::new(true), s), (800.0, 1200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn info(rt: &rune::Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

// Measured against Thread.tsx:1700-1710: the start time's line, then the other app's, one under the other, each in
// sentence case (shell.css:25913–25953); the time as Electron writes it ("2:31 AM", twelve-hour, no date for today).
#[test]
fn an_app_started_conversation_says_when_it_started_above_where_it_came_from() {
    let folder = Folder::new("today");
    let rt = column(colins_turn(&folder, &today_at_2_31()));
    let time = info(&rt, "mission-started").expect("the start time's line");
    let from = info(&rt, "started-from-another-app").expect("the other app's line");
    assert_eq!(time.label.as_deref(), Some("Started 2:31 AM"));
    assert_eq!(info(&rt, "mission-started-words").unwrap().text.as_deref(), Some("Started 2:31 AM"));
    assert_eq!(from.label.as_deref(), Some("Started from another app · Ask mode (read only)"));
    assert!(time.rect[1] + time.rect[3] <= from.rect[1], "the time first, then where it came from: {:?} {:?}", time.rect, from.rect);
}

// Measured against Thread.tsx:1700 (`startedAt !== undefined`) and missionView.ts:907: a start the ledger cannot read
// draws no time line, and the other app's line still stands.
#[test]
fn a_start_that_cannot_be_read_draws_no_time_and_keeps_where_it_came_from() {
    let folder = Folder::new("unread");
    let rt = column(colins_turn(&folder, "not a date"));
    assert!(info(&rt, "mission-started").is_none());
    assert_eq!(info(&rt, "started-from-another-app").and_then(|e| e.label).as_deref(), Some("Started from another app · Ask mode (read only)"));
}
