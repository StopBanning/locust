//! Colin's 22:33 note 5, "Working…" floating alone in small green at the box's left: Electron draws nothing between
//! the thread and the box while a turn runs (Composer.tsx has no status row; missionView.ts's `live-step` in the
//! thread is what says Working). Checked in each state a running turn passes through: writing, a tool running, and a
//! message queued behind it. Electron has no test of this, so each measures what the window draws.
use super::*;
use rune::{Env, Runtime};

/// A turn running in the window (ledger_scene live: the window's status reads "Working…"), its live line from
/// `events`, with `queued` waiting behind it when given.
fn running(events: &[serde_json::Value], queued: Option<&str>) -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, true, false);
    assert_eq!(s.status, "Working…", "the window's own status says Working while the turn runs");
    let began = chrono::Utc::now().to_rfc3339();
    let pane = s.ledger.as_mut().expect("a conversation");
    pane.snapshot.live = locust_core::thread_view::live_line(events, true, &began, false);
    if let Some(text) = queued {
        let key = crate::composer_wiring::queue_key_now(&s).expect("a conversation to queue for");
        s.queue_rows.push(crate::composer::queue::QueuedRow {
            id: "q1".into(),
            key,
            text: text.into(),
            origin: crate::composer::queue::Origin::Person,
            attachments: Vec::new(),
            issue: None,
            restored: false,
            held: None,
            retry_at: None,
            wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
        });
    }
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn assert_no_working_row(els: &[rune::ElementInfo], state: &str) {
    let keyed = |key: &str| els.iter().any(|e| e.key.as_deref() == Some(key));
    assert!(!keyed("composer-status") && !keyed("activity-dot"), "{state}: no status row or dot over the box");
    let workings: Vec<&rune::ElementInfo> = els.iter().filter(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Working"))).collect();
    let label = els.iter().find(|e| e.key.as_deref() == Some("live-step-label"));
    for w in &workings {
        assert!(label.is_some_and(|l| l.rect == w.rect), "{state}: \"{}\" drawn outside the live line at {:?}", w.text.as_deref().unwrap_or(""), w.rect);
    }
}

#[test]
fn writing_draws_no_working_row_over_the_box() {
    let events = [
        serde_json::json!({"type": "run.started", "payload": {}}),
        serde_json::json!({"type": "message.delta", "payload": {"itemId": "m1", "text": "Reading the", "final": false}}),
    ];
    assert_no_working_row(&running(&events, None), "writing");
}

#[test]
fn a_running_tool_draws_no_working_row_over_the_box() {
    let events = [
        serde_json::json!({"type": "run.started", "payload": {}}),
        serde_json::json!({"type": "tool.started", "payload": {"itemId": "t1", "name": "Bash", "toolKind": "command_execution", "command": "cargo test"}}),
    ];
    assert_no_working_row(&running(&events, None), "a tool running");
}

#[test]
fn a_queued_message_draws_no_working_row_over_the_box() {
    let events = [serde_json::json!({"type": "run.started", "payload": {}})];
    assert_no_working_row(&running(&events, Some("And then the docs.")), "a message queued");
}
