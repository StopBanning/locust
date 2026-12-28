//! A free model's usage running out is said on the run's failure, and nothing more (opencode-events.ts `finish`
//! emits only `run.failed`; no OpenCode path in Electron emits `route.limit_detected`). Recorded as a limit, it put
//! every OpenCode model AT LIMIT and told the relay "their OpenCode plan is used up", until a run finished.
use super::*;
use crate::{ledger_write::LedgerWriter, store::Store};

/// What OpenCode emitted on 2026-09-07 on its free model (opencode-error.test.ts `MEASURED`).
fn free_model_ran_out() -> Value {
    json!({
        "type": "error",
        "timestamp": 1788821984477u64,
        "sessionID": "ses_f81e7dca6ffeAO77Dba1KsKE0g",
        "error": {
            "name": "APIError",
            "data": {
                "message": "Error from provider (Console): Rate limit exceeded. Please try again later.",
                "statusCode": 429,
                "isRetryable": true,
                "responseBody": json!({"type": "error", "error": {"type": "FreeUsageLimitError", "message": "Error from provider (Console): Rate limit exceeded."}}).to_string(),
            }
        }
    })
}

#[test]
fn a_free_model_that_ran_out_leaves_opencode_off_the_limited_list() {
    let root = std::env::temp_dir().join(format!(
        ".opencode-free-limit-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let mut writer =
        LedgerWriter::create_runtime(&store, "oc_free", "Tidy the readme", "opencode/beam-free", "opencode", "opencode", &[], None)
            .unwrap();
    let mut n = Normalizer::new(Some("opencode/beam-free"));
    let mut events = n.accept(&free_model_ran_out());
    events.extend(n.finish(false, Some(1), "", false));
    for e in &events {
        writer.append(&e.kind, e.payload.clone(), e.thread.as_deref()).unwrap();
    }
    let failed = events.last().unwrap();
    assert_eq!(failed.kind, "run.failed");
    assert!(failed.payload["message"].as_str().unwrap().contains("free model has no usage left"));
    let limited = crate::limits::recorded_limits_at(&store, chrono::Utc::now().timestamp_millis());
    let _ = std::fs::remove_dir_all(&root);
    assert!(limited.is_empty(), "{limited:?}");
    assert!(!events.iter().any(|e| e.kind == "route.limit_detected"), "{:?}", events.iter().map(|e| &e.kind).collect::<Vec<_>>());
}
