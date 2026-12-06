use super::codex_stand_in::{to_the_end, turn_with};
use super::*;

fn assert_compaction(method: &str, params: Value) {
    let (mut codex, _told) = turn_with(&[
        (method, params),
        ("turn/completed", json!({"threadId":"thread_9","turn":{"id":"turn_1","status":"completed"}})),
    ]);
    let events = to_the_end(&mut codex);
    assert_eq!(events.last().unwrap().kind, "run.completed");
    let rows: Vec<_> = events.iter().filter(|event| event.payload["code"] == "codex.context_compacted").collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, "adapter.diagnostic");
    assert_eq!(rows[0].payload["level"], "info");
    assert_eq!(rows[0].payload["terminal"], false);
}

// case: Claude Code rail: a Codex app-server thread compaction notification reaches the event stream
#[test]
fn a_thread_compaction_notification_reaches_the_event_stream() {
    assert_compaction("thread/compacted", json!({"threadId":"thread_9"}));
}

// case: Claude Code rail: a Codex app-server compaction item reaches the event stream
#[test]
fn a_compaction_item_reaches_the_event_stream() {
    assert_compaction("item/completed", json!({"threadId":"thread_9","turnId":"turn_1",
        "item":{"type":"contextCompaction","id":"compact_fixture"}}));
}
