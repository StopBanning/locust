use super::*;
use crate::ledger_write::{Continuation, LedgerWriter};

struct Temp(std::path::PathBuf);
impl Temp {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "locust-auto-compact-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        Self(root)
    }
    fn store(&self) -> Store {
        Store::new(self.0.join("native"), self.0.join("electron")).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn writer(store: &Store, tip: &str, runtime: &str, parent: Option<&str>) -> LedgerWriter {
    let link = parent.map(|id| Continuation {
        mission_id: id.into(),
        thread: Some("session_123".into()),
    });
    LedgerWriter::create_runtime(
        store,
        tip,
        "The prompt",
        "a-model",
        runtime,
        runtime,
        &[],
        link.as_ref(),
    )
    .unwrap()
}

fn finished(store: &Store, tip: &str, runtime: &str, parent: Option<&str>) {
    let mut w = writer(store, tip, runtime, parent);
    w.append(
        "run.completed",
        json!({"usage": {"contextTokens":118000,"contextWindow":400000}}),
        Some("session_123"),
    )
    .unwrap();
}

#[test]
fn the_choice_is_one_durable_row_and_stays_with_its_own_conversation() {
    let temp = Temp::new();
    let store = temp.store();
    finished(&store, "one", "codex", None);
    finished(&store, "other", "codex", None);
    let path = store.write_path("one").unwrap();
    let before = std::fs::read(&path).unwrap();
    for _ in 0..2 {
        choose(&store, "one", "codex", Some(400_000), Level::Tokens(300_000)).unwrap();
    }
    let after = std::fs::read(&path).unwrap();
    assert!(after.starts_with(&before), "a setting appends, never rewrites");
    let written: Vec<_> = std::str::from_utf8(&after[before.len()..]).unwrap().lines().collect();
    assert_eq!(written.len(), 1);
    let row: Value = serde_json::from_str(written[0]).unwrap();
    assert_eq!(row["event"]["type"], "context.auto_compact_changed");
    assert_eq!(row["event"]["payload"], json!({"tokens":300000}));
    assert_eq!(row["event"]["missionId"], "one");
    finished(&store, "two", "codex", Some("one"));
    let reopened = temp.store();
    assert_eq!(saved(&reopened, "two"), Some(Level::Tokens(300_000)));
    assert_eq!(saved(&reopened, "other"), None);
    choose(&reopened, "two", "codex", Some(400_000), Level::Auto).unwrap();
    finished(&store, "three", "codex", Some("two"));
    assert_eq!(saved(&temp.store(), "three"), Some(Level::Auto));
}

#[test]
fn an_outgrown_window_or_unfinished_turn_cannot_get_a_choice_row() {
    let temp = Temp::new();
    let store = temp.store();
    let mut w = writer(&store, "one", "claude", None);
    w.append("run.started", json!({}), Some("session_123")).unwrap();
    let before = std::fs::read(store.write_path("one").unwrap()).unwrap();
    assert!(choose(&store, "one", "claude", Some(400_000), Level::Tokens(300_000)).is_err());
    assert_eq!(std::fs::read(store.write_path("one").unwrap()).unwrap(), before);
    w.append("run.completed", json!({}), Some("session_123")).unwrap();
    drop(w);
    assert!(choose(&store, "one", "claude", Some(200_000), Level::Tokens(300_000)).is_err());
    assert!(choose(&store, "one", "claude", None, Level::Tokens(100_000)).is_err());
    assert!(choose(&store, "one", "claude", Some(400_000), Level::Tokens(99_999)).is_err());
    assert_eq!(saved(&store, "one"), None);
}

#[test]
fn the_runtime_compaction_has_its_own_row_and_does_not_erase_the_level() {
    let temp = Temp::new();
    let store = temp.store();
    finished(&store, "one", "codex", None);
    choose(&store, "one", "codex", Some(400_000), Level::Tokens(300_000)).unwrap();
    let mut normal = crate::runtime::events::Normalizer::default();
    let mut next = writer(&store, "two", "codex", Some("one"));
    let both = [
        (
            "item/completed",
            json!({"item":{"type":"contextCompaction","id":"compaction"}}),
        ),
        ("thread/compacted", json!({"threadId":"session_123"})),
    ];
    for (method, params) in both {
        next.append_all(&normal.accept(method, &params)).unwrap();
    }
    let read = records(&store, "two").unwrap();
    let events: Vec<_> = read.records.iter().filter_map(|r| r.get("event")).collect();
    assert_eq!(events.len(), 1, "both runtime notices describe the same compaction");
    assert_eq!(events[0]["payload"]["code"], "codex.context_compacted");
    assert_eq!(events[0]["type"], "adapter.diagnostic");
    assert_eq!(saved(&store, "two"), Some(Level::Tokens(300_000)));
}

// case: reads what the conversation held after the last call, not the run added up
#[test]
fn codex_reads_the_current_calls_context_not_the_sessions_total_or_another_turn() {
    let mut normal = crate::runtime::events::Normalizer::default();
    normal.accept(
        "turn/started",
        &json!({"threadId":"thread_123","turn":{"id":"turn_123"}}),
    );
    let usage = |thread, turn, used| {
        json!({"threadId":thread,"turnId":turn,
        "tokenUsage":{"total":{"totalTokens":811000},"last":{"totalTokens":used},"modelContextWindow":400000}})
    };
    normal.accept("thread/tokenUsage/updated", &usage("thread_123", "turn_123", 118000));
    normal.accept("thread/tokenUsage/updated", &usage("thread_other", "turn_123", 200000));
    normal.accept("thread/tokenUsage/updated", &usage("thread_123", "turn_other", 300000));
    let end = normal.accept(
        "turn/completed",
        &json!({"threadId":"thread_123","turn":{"status":"completed"}}),
    );
    assert_eq!(end[0].payload["usage"]["contextTokens"], 118000);
    assert_eq!(end[0].payload["usage"]["contextWindow"], 400000);
    assert!(end[0].payload["usage"].get("autoCompactThreshold").is_none());
}

// case: the ring no longer reads the conversation as it was before
#[test]
fn codex_does_not_restore_a_pre_compaction_reading_at_the_end_of_the_turn() {
    let mut normal = crate::runtime::events::Normalizer::default();
    normal.accept(
        "turn/started",
        &json!({"threadId":"thread_123","turn":{"id":"turn_123"}}),
    );
    normal.accept(
        "thread/tokenUsage/updated",
        &json!({
            "threadId":"thread_123","turnId":"turn_123",
            "tokenUsage":{"total":{"totalTokens":300000},"last":{"totalTokens":300000},"modelContextWindow":400000}
        }),
    );
    let event = normal.accept("thread/compacted", &json!({"threadId":"thread_123"}));
    assert_eq!(event[0].payload["code"], "codex.context_compacted");
    let end = normal.accept(
        "turn/completed",
        &json!({"threadId":"thread_123","turn":{"status":"completed"}}),
    );
    assert!(end[0].payload["usage"].get("contextTokens").is_none());
}

#[test]
fn codex_terminal_resume_has_the_setting_but_auto_has_no_override() {
    let temp = Temp::new();
    let store = temp.store();
    finished(&store, "one", "codex", None);
    let args = || {
        crate::runtime_terminal::conversation_resume_args(
            "codex",
            "session_123",
            std::path::Path::new("codex"),
            &store,
            "one",
        )
        .unwrap()
    };
    choose(&store, "one", "codex", Some(400_000), Level::Tokens(300_000)).unwrap();
    assert_eq!(
        args(),
        ["-c", "model_auto_compact_token_limit=300000", "resume", "session_123"]
    );
    choose(&store, "one", "codex", Some(400_000), Level::Auto).unwrap();
    assert_eq!(args(), ["resume", "session_123"]);
}

#[test]
fn claude_uses_the_runtime_compact_boundary_as_its_own_event_row() {
    let temp = Temp::new();
    let store = temp.store();
    finished(&store, "first", "claude", None);
    choose(&store, "first", "claude", Some(400_000), Level::Tokens(300_000)).unwrap();
    let mut normal = crate::runtime::claude_events::ClaudeNormalizer::default();
    let mut next = writer(&store, "second", "claude", Some("first"));
    next.append_all(&normal.accept(&json!({
        "type":"system","subtype":"compact_boundary","session_id":"session_123",
        "compact_metadata":{"trigger":"auto","pre_tokens":300000}
    })))
    .unwrap();
    let read = records(&store, "second").unwrap();
    let events: Vec<_> = read.records.iter().filter_map(|r| r.get("event")).collect();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["payload"]["code"], "claude.context_compacted");
    assert_eq!(saved(&store, "second"), Some(Level::Tokens(300_000)));
}

#[test]
fn a_stored_level_that_is_not_one_of_the_choices_is_never_passed_on() {
    // Claude refuses an --autocompact under 100k ("auto, or at least 100k tokens"), so a hand-edited or damaged row
    // must read as no choice rather than reach the CLI and stop the conversation from launching.
    let temp = Temp::new();
    let store = temp.store();
    finished(&store, "one", "claude", None);
    for tokens in [json!(50_000), json!(250_000), json!("300000")] {
        let path = store.write_path("one").unwrap();
        crate::ledger_write::append_events(&path, |run, mission, adapter, sequence, at| {
            vec![json!({
                "id": format!("{run}:auto-compact:{sequence}"), "runId": run, "missionId": mission,
                "sequence": sequence, "occurredAt": at, "sourceAdapter": adapter, "type": CHANGED,
                "payload": {"tokens": tokens.clone()}
            })]
        })
        .unwrap();
        assert_eq!(saved(&temp.store(), "one"), None, "{tokens}");
    }
}
