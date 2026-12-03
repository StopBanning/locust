//! The private engine wire selects the same conversation and appends in the process owning it.
use super::*;
use crate::{auto_compact, engine_api::InProcess, ledger_write::LedgerWriter, native::hooks};

#[test]
fn the_engine_wire_keeps_the_level_for_the_exact_settled_turn() {
    let _locked = hooks::no_saved_rules();
    let store = crate::native::store().unwrap();
    let mut writer = LedgerWriter::create(&store, "compact_wire", "First", "sample", "codex").unwrap();
    writer.append("run.completed", json!({}), Some("session_123")).unwrap();
    drop(writer);
    let mut req = json!({"op":"choose-auto-compact","conversation":"compact_wire","tip":"not_the_tip",
        "runtime":"codex","window":400000,"setting":{"tokens":300000}});
    assert!(answer(&InProcess, &req).get("error").is_some());
    assert_eq!(auto_compact::saved(&store, "compact_wire"), None);
    req["tip"] = json!("compact_wire");
    assert!(answer(&InProcess, &req).get("error").is_none());
    assert_eq!(
        auto_compact::saved(&store, "compact_wire"),
        Some(auto_compact::Level::Tokens(300_000))
    );
}
