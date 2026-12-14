//! The December 10 Codex report, with the meter and tool events kept in recorded order.
use super::*;
use locust_core::ledger::{RunEnd, Session, Snapshot};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

const ID: &str = "m_job129_codex_meter";
const FULL: &str = "weekly window 100% used · resets 2026-12-10T20:00:05Z";
const RESET: &str = "weekly window 1% used · resets 2026-12-17T20:00:05Z";
const METER: &str = "account/rateLimits/updated";

struct Turn {
    dir: PathBuf,
    records: Vec<Value>,
}

impl Turn {
    fn started() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("locust-job129-meter-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        let mut turn = Self { dir, records: vec![json!({
            "schemaVersion": 27, "recordType": "mission.created",
            "metadata": { "missionId": ID, "runtime": "codex", "model": "test", "createdAt": "2026-12-10T20:00:00Z",
                "prompt": "Prepare the row 1 tests." }
        })] };
        turn.event("run.started", json!({}));
        turn.event("tool.started", json!({"itemId":"inspect","name":"shell","toolKind":"command","command":"git status","title":"Preparing row1 tests."}));
        turn.event("tool.completed", json!({"itemId":"inspect","name":"shell","toolKind":"command","exitCode":0}));
        turn.event("adapter.diagnostic", json!({"code":"codex.usage_window","level":"info","terminal":false,"message":FULL,"evidence":{"runtimeEventType":METER,"redacted":true}}));
        turn.event("route.limit_detected", json!({"kind":"quota-exhausted","message":"weekly limit reached","evidence":{"runtimeEventType":METER,"redacted":true}}));
        turn
    }

    fn event(&mut self, name: &str, payload: Value) {
        let n = self.records.len();
        self.records.push(json!({
            "schemaVersion":27, "recordType":"mission.event", "event": {
                "sequence":n, "type":name, "sourceAdapter":"codex", "payload":payload,
                "occurredAt":format!("2026-12-10T20:00:{n:02}Z"),
            }
        }));
        let bytes = self.records.iter().map(|r| format!("{r}\n")).collect::<String>();
        fs::write(self.dir.join(format!("{ID}.jsonl")), bytes).unwrap();
    }

    fn reader(&self) -> Session {
        Session::new(self.dir.clone(), ID.to_owned()).with_headless_replay(None, true)
    }
}

impl Drop for Turn {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.dir); }
}

fn at(seconds: u32) -> i64 {
    chrono::DateTime::parse_from_rfc3339(&format!("2026-12-10T20:00:{seconds:02}Z")).unwrap().timestamp_millis()
}

fn states(snapshot: Snapshot, seconds: u32) -> rune::Runtime<State> {
    let mut s = crate::messages::tests_live_state();
    s.scene_live_now_ms = Some(at(seconds));
    s.frame_clock = 1.0;
    s.reduced_motion.set(false);
    let pane = s.ledger.as_mut().unwrap();
    pane.conversation.conversation_id = Some(ID.into());
    pane.items = snapshot.items.clone();
    pane.snapshot = snapshot;
    let mut rt = rune::Runtime::with_text(s, |s, _| crate::messages::message_column(
        &s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s
    ), (900.0, 1200.0), rune::Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES));
    rt.frame(0.0);
    rt
}

fn has_limit_card(rt: &rune::Runtime<State>) -> bool {
    rt.elements().into_iter().any(|e| {
        e.key.as_deref() == Some("limit-said")
            || e.text.as_deref() == Some("Usage limit reached")
    })
}

// case: packages/runtime-adapters/src/app-server-events.ts:614–645 and App.tsx:3309–3316:
// Codex's weekly meter fed the account reading, not proof of an ended run.
#[test]
fn a_full_codex_meter_does_not_draw_a_stop_while_tools_keep_landing() {
    let mut turn = Turn::started();
    let mut reader = turn.reader();
    assert!(reader.poll().unwrap().running);
    turn.event("tool.started", json!({"itemId":"check","name":"shell","toolKind":"command","command":"cargo check"}));
    let snapshot = reader.poll().unwrap();
    assert!(snapshot.running && snapshot.run_end.is_none(), "the record still has live work and no end");
    let rt = states(snapshot, 8);
    assert!(!has_limit_card(&rt), "the full account meter must not draw a stopped-turn quota card");
}

// case: App.tsx:3309–3315 (replaces the reading); Thread.tsx:548–563 (stop, not meter).
#[test]
fn when_the_weekly_window_returns_at_one_percent_the_old_stop_is_not_drawn() {
    let mut turn = Turn::started();
    let mut reader = turn.reader();
    assert!(reader.poll().unwrap().running);
    turn.event("adapter.diagnostic", json!({"code":"codex.usage_window","level":"info","terminal":false,
        "message":RESET,"evidence":{"runtimeEventType":METER,"redacted":true}}));
    turn.event("tool.started", json!({"itemId":"check","name":"shell","toolKind":"command","command":"cargo check"}));
    let windows = locust_core::usage_ledger::usage_windows_from(&[turn.records.clone()]);
    assert_eq!(windows.get("codex").unwrap().split(" · from a run at ").next(), Some(RESET));
    let snap = reader.poll().unwrap();
    assert!(snap.running, "the reset did not end the run");
    assert!(!has_limit_card(&states(snap, 8)), "no stale quota card after the one-percent reading");
}

// case: missionView.ts:4284–4327, Thread.tsx:526–545 and ThreadItems.tsx:1226,1261.
// shell.css:10157–10164 (--lc-text-muted) and 10273–10316 (--lc-text-name).
#[test]
fn recorded_codex_work_keeps_a_sweeping_footer_below_its_steps_with_the_turn_clock() {
    let mut turn = Turn::started();
    let mut reader = turn.reader();
    let first = reader.poll().unwrap();
    let rt = states(first, 8);
    let e = rt.elements();
    let label = e.iter().find(|e| e.key.as_deref() == Some("live-step-label")).expect("the live footer is below the last step");
    let step = e.iter().filter(|e| e.text.as_deref().is_some_and(|s| s.contains("Preparing row1 tests"))).last().expect("the recorded step");
    assert!(label.rect[1] >= step.rect[1] + step.rect[3], "the live footer follows the actual step line");
    let clock = e.iter().find(|e| e.key.as_deref() == Some("live-step-time")).expect("the live turn's clock");
    assert_eq!(clock.text.as_deref(), Some("· 8s"), "the live clock starts with the turn");
    let [x,y,w,h] = label.rect;
    assert!(rt.instances.iter().any(|g| {
        let [gx,gy,gw,gh] = g.rect;
        let cx = gx + gw * 0.5;
        let cy = gy + gh * 0.5;
        g.params[1] == rune::render::KIND_GLYPH && g.radii[1] > 0.0
            && (x..x+w).contains(&cx) && (y..y+h).contains(&cy)
    }), "the mounted live word has its paint sweep");
    turn.event("tool.started", json!({"itemId":"check","name":"shell","toolKind":"command","command":"cargo check"}));
    let rt = states(reader.poll().unwrap(), 12);
    let e = rt.elements();
    let clock = e.iter().find(|e| e.key.as_deref() == Some("live-step-time")).expect("the clock still runs during a tool");
    assert_eq!(clock.text.as_deref(), Some("· 12s"), "the live clock does not reset at a tool");
    let label = e.iter().find(|e| e.key.as_deref() == Some("live-step-label")).expect("the open tool keeps a live footer");
    assert!(label.help.as_deref().unwrap().contains("cargo check"), "the live footer names the open call");
}

// case: Thread.tsx:548–563: an actual quota failure, after the meter, still says why.
#[test]
fn a_terminal_quota_failure_after_the_meter_keeps_its_stopped_card() {
    let mut turn = Turn::started();
    turn.event("run.failed", json!({"kind":"quota-exhausted","message":"weekly limit reached"}));
    let ended = turn.reader().poll().unwrap();
    assert!(matches!(ended.run_end, Some(RunEnd::Failed { at_limit:true, .. })));
    assert!(has_limit_card(&states(ended, 8)), "a real quota stop keeps the stopped card");
}

// case: Thread.tsx:548–563: an actual failed run unrelated to quota is not a quota stop.
#[test]
fn an_unrelated_terminal_failure_does_not_turn_the_meter_into_a_quota_stop() {
    let mut turn = Turn::started();
    turn.event("run.failed", json!({"kind":"process-error","message":"The process stopped unexpectedly."}));
    let ended = turn.reader().poll().unwrap();
    assert!(matches!(ended.run_end, Some(RunEnd::Failed { at_limit:false, .. })));
    assert!(!has_limit_card(&states(ended, 8)), "the account meter cannot rewrite an unrelated failure");
}

// case: packages/mission-store/src/index.ts:1432–1443 and App.tsx:3309–3328:
// an account meter is not the terminal event of the mission.
#[test]
fn cached_history_stays_running_across_the_full_weekly_meter() {
    let mut turn = Turn::started();
    let history = locust_core::history_cache::HistoryCache::new();
    let live = history.list_recent_summaries(&turn.dir, 1).unwrap().pop().expect("the cached Codex row");
    assert_eq!(live.mission_id, ID);
    assert!(live.running && live.run_end.is_none(), "history stays running on a quota meter reading");
    turn.event("run.completed", json!({}));
    let ended = history.list_recent_summaries(&turn.dir, 1).unwrap().pop().expect("the same row after the end");
    assert!(!ended.running && ended.run_end == Some(RunEnd::Completed), "the real completion ends the cached row");
}

// case: shared/carry-on.ts:44–55 names a real exhausted plan; Thread.tsx:548–563
// says the stop rather than borrowing an unrelated reading from the account.
#[test]
fn the_codex_meter_does_not_change_a_process_failure_into_a_plan_handoff() {
    use locust_core::carry_on::{Reason, carry_on_reason};
    let mut turn = Turn::started();
    turn.event("run.failed", json!({"kind":"process-failed","message":"The process stopped unexpectedly."}));
    let decode = ledger::read_ledger(&turn.dir.join(format!("{ID}.jsonl"))).unwrap();
    for records in [&turn.records, &decode.records] {
        let events = records.iter().filter_map(|r| r.get("event").cloned()).collect::<Vec<_>>();
        assert_eq!(carry_on_reason(&events), Some(Reason::Process), "carry-on names the process, not the account meter");
    }
}
