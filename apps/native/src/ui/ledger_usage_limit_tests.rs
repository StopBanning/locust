use super::*;
use locust_core::ledger::{Item, RunEnd, Session, Snapshot};
use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const ID: &str = "usage_reading";
const CARD_KEY: &str = "usage_reading/ledger-item-1";
const READING: &str = "5-hour window 100% used · resets 2026-12-10T21:00:00Z";
const KIND: &str = "quota-exhausted";

struct RecordedTurn {
    dir: PathBuf,
    sequence: u64,
}

impl RecordedTurn {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "locust-usage-reading-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&dir).unwrap();
        let mut turn = Self { dir, sequence: 0 };
        turn.record(json!({
            "schemaVersion": 27, "recordType": "mission.created",
            "metadata": { "missionId": ID, "runtime": "codex", "model": "test",
                "prompt": "Check the build", "createdAt": "2026-12-10T20:00:00Z" },
        }));
        turn.event("run.started", json!({}));
        turn.event("route.limit_detected", json!({"kind": KIND, "message": READING}));
        turn
    }

    fn record(&self, value: Value) {
        let mut file = OpenOptions::new().create(true).append(true)
            .open(self.dir.join(format!("{ID}.jsonl"))).unwrap();
        writeln!(file, "{value}").unwrap();
    }

    fn event(&mut self, kind: &str, payload: Value) {
        self.sequence += 1;
        self.record(json!({
            "schemaVersion": 27, "recordType": "mission.event",
            "event": { "type": kind, "sequence": self.sequence, "sourceAdapter": "codex",
                "occurredAt": format!("2026-12-10T20:00:{:02}Z", self.sequence), "payload": payload },
        }));
    }

    fn session(&self) -> Session {
        Session::new(self.dir.clone(), ID.into()).with_headless_replay(None, true)
    }
}

impl Drop for RecordedTurn {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn draw(snapshot: Snapshot) -> rune::Runtime<State> {
    let mut s = crate::messages::tests_live_state();
    // All these recorded usage assertions are on the still-current
    // window before its explicit 21:00 reset (App.tsx:3171–3172).
    s.scene_live_now_ms = Some(chrono::DateTime::parse_from_rfc3339("2026-12-10T20:00:10Z").unwrap().timestamp_millis());
    let pane = s.ledger.as_mut().unwrap();
    pane.conversation.conversation_id = Some(ID.into());
    pane.items = snapshot.items.clone();
    pane.snapshot = snapshot;
    s.carry_offer = Some(("claude".into(), None, None));
    let mut rt = rune::Runtime::new(s, |s, _| {
        crate::messages::message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s)
    }, (800.0, 1200.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

// case: App.tsx:3288-3303 and Thread.tsx:526-544, work after a usage reading still draws the live line
#[test]
fn a_reading_then_another_tool_keeps_the_recorded_turn_live() {
    let mut turn = RecordedTurn::new();
    let mut session = turn.session();
    assert!(session.poll().unwrap().running);
    turn.event("tool.started", json!({"itemId": "cmd", "name": "shell", "toolKind": "command", "command": "cargo check"}));
    let snapshot = session.poll().unwrap();
    assert!(snapshot.running && snapshot.run_end.is_none());
    assert!(snapshot.items.iter().any(|item| matches!(item, Item::Tool { detail, .. } if detail.id == "usage_reading:cmd")));
    let line = draw(snapshot).elements().into_iter()
        .find(|e| e.key.as_deref() == Some("live-step-label")).expect("the live line is drawn");
    assert!(line.help.unwrap().contains("cargo check"));
}

// case: Thread.tsx:547-562 and shell.css:1888-1942, the live quota card shows the tag and localized reading
#[test]
fn a_live_quota_card_draws_electrons_red_card_and_no_carry_on() {
    let turn = RecordedTurn::new();
    let rt = draw(turn.session().poll().unwrap());
    let elements = rt.elements();
    let card = elements.iter().find(|e| e.key.as_deref() == Some(CARD_KEY)).expect("the quota card");
    let look = crate::look::controls::Look::new(true);
    assert_eq!(card.fill, look.c("red-tint"));
    assert_eq!(card.border, look.c("red-border"));
    assert!(elements.iter().any(|e| e.text.as_deref() == Some("Usage limit reached")));
    assert!(elements.iter().any(|e| e.text.as_deref() == Some("QUOTA-EXHAUSTED") && e.text_color == Some(look.c("red-text"))));
    let reset = locust_core::usage_words::usage_window_label(READING, "2026-12-10T20:00:10Z".parse().unwrap());
    assert!(elements.iter().any(|e| e.text.as_deref() == Some(reset.as_str())));
    assert!(rt.find("carry-on-button").is_none());
}

// case: Thread.tsx:547-562, the live quota card belongs to the newest turn: a reading from before the person spoke again is not live
#[test]
fn a_reading_from_before_the_next_message_is_not_drawn_as_the_live_card() {
    let turn = RecordedTurn::new();
    let mut snapshot = turn.session().poll().unwrap();
    assert!(snapshot.running, "the conversation still has a turn under way");
    snapshot.items.push(Item::User("Carry on with the tests".into()));
    let elements = draw(snapshot).elements();
    let card = elements.iter().find(|e| e.key.as_deref() == Some(CARD_KEY)).expect("the earlier reading is still drawn");
    let look = crate::look::controls::Look::new(true);
    assert_ne!(card.fill, look.c("red-tint"), "an earlier turn's reading is not the live red card");
    assert!(!elements.iter().any(|e| e.text.as_deref() == Some("Usage limit reached")));
}

// case: App.tsx:3303 and missionView.ts:4192-4198, quota failure ends the turn and enables the carry-on card
#[test]
fn the_recorded_quota_failure_ends_work_and_restores_carry_on_inside_the_amber_card() {
    let mut turn = RecordedTurn::new();
    let mut session = turn.session();
    assert!(session.poll().unwrap().running);
    turn.event("run.failed", json!({"kind": KIND, "message": READING}));
    let snapshot = session.poll().unwrap();
    assert!(!snapshot.running && snapshot.failed && snapshot.live.is_none());
    assert!(matches!(snapshot.run_end, Some(RunEnd::Failed { at_limit: true, .. })));
    let elements = draw(snapshot).elements();
    let card = elements.iter().position(|e| e.key.as_deref() == Some(CARD_KEY)).expect("the stopped card");
    let carry = elements.iter().find(|e| e.key.as_deref() == Some("carry-on-button")).expect("the carry-on button");
    assert_eq!(elements[card].fill, crate::look::controls::Look::new(true).c("amber-tint"));
    let mut parents = std::iter::successors(carry.parent, |i| elements[*i].parent);
    assert!(parents.any(|i| i == card));
    assert!(!elements.iter().any(|e| e.key.as_deref() == Some("live-step-label")));
}

// case: App.tsx:3292-3303, a run that completes after a usage reading clears its live state and carry-on offer
#[test]
fn a_reading_followed_by_completion_leaves_no_live_line_or_carry_on() {
    let mut turn = RecordedTurn::new();
    turn.event("run.completed", json!({}));
    let snapshot = turn.session().poll().unwrap();
    assert!(!snapshot.running && !snapshot.failed && snapshot.live.is_none());
    assert_eq!(snapshot.run_end, Some(RunEnd::Completed));
    assert!(!snapshot.items.iter().any(|item| matches!(item, Item::CarryOn { .. })));
}

// case: App.tsx:3288-3303 and packages/mission-store/src/index.ts:1407-1417, the recent row changes phase at a run end
#[test]
fn a_reading_leaves_the_recent_conversation_running_until_its_end_event() {
    let mut turn = RecordedTurn::new();
    let summary = || ledger::list_recent(&turn.dir, 1).pop().unwrap();
    assert!(summary().running);
    turn.event("run.failed", json!({"kind": KIND, "message": READING}));
    let ended = ledger::list_recent(&turn.dir, 1).pop().unwrap();
    assert!(!ended.running && ended.failed);
}
