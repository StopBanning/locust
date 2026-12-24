use super::*;
use serde_json::json;

struct ReceiptFixture(std::path::PathBuf);
impl Drop for ReceiptFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn painted_memory_thread(running: bool, mode: rune::FontSmoothing) -> (ReceiptFixture, rune::Runtime<State>) {
    // The store contains what the completed reply wrote. Put the same disk shape
    // into a disposable store without involving a live runtime or a clock.
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = ReceiptFixture(std::env::temp_dir().join(format!(
        "locust-memory-receipt-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    let store = store::Store::with_codex(dir.0.join("native"), dir.0.join("electron"), vec![]).unwrap();
    store.save_json("memories.json", &json!({"schemaVersion":1,"memories":[
        {"memoryId":"mem_first","missionId":"first","by":{"name":"Wren"},"text":"learned first","status":"kept","scope":"global"},
        {"memoryId":"mem_fix","missionId":"fix","by":{"name":"Wren"},"text":"learned from the check","status":"kept","scope":"global"},
        {"memoryId":"mem_last","missionId":"last","by":{"name":"Wren"},"text":"learned last","status":"kept","scope":"global"},
        {"memoryId":"mem_other","missionId":"other","by":{"name":"Another teammate"},"text":"another conversation","status":"kept","scope":"global"},
    ]})).unwrap();
    let mut s = State::default();
    s.demo = true;
    s.data = Some(store.clone());
    people_panel::refresh_memories(&mut s);
    people_panel::wait_for_profile_test(&mut s);
    let said = |id: &str, words: &str| ledger::Item::Assistant { item_id: id.into(), text: words.into(), r#final: true };
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Code".into(), runtime: None,
            model: None, account: None, busy: false, runs_in: "ask".into(), folder: None },
        conversation: Conversation { conversation_id: Some("first".into()), turns: vec![] },
        items: vec![
            ledger::Item::User("First prompt".into()),
            said("first-answer", "The first answer."),
            ledger::Item::CheckFix { command: "npm test".into(), fix: 1, of: 2, prompt: "Fix the check.".into() },
            said("fix-answer", "I fixed the check."),
            ledger::Item::User("Final prompt".into()),
            said("last-answer", "The final answer."),
        ],
        dir: Default::default(), worker: None,
        snapshot: ledger::Snapshot {
            turn_metas: vec![
                ledger::Metadata { mission_id: "first".into(), ..Default::default() },
                ledger::Metadata { mission_id: "fix".into(), started_by_kind: Some("check-fix".into()),
                    check_fix: Some(locust_core::edit_check::CheckFixStarter { command: "npm test".into(), fix: 1, of: 2 }),
                    ..Default::default() },
                ledger::Metadata { mission_id: "last".into(), ..Default::default() },
            ],
            tip: "last".into(), running, ..Default::default()
        },
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    let mut rt = rune::Runtime::new(s, |s, _| {
        message_column(&s.ledger.as_ref().unwrap().items, "Wren", &Palette::new(true), s)
    }, (800.0, 1600.0), rune::Env::new(true, 1.0));
    rt.set_font_smoothing(mode);
    rt.frame(0.0);
    (dir, rt)
}

#[test]
fn the_fix_turn_keeps_its_own_receipt_between_its_reply_and_the_next_turn() {
    // Thread.tsx:1755 and memory-card-survives-a-reply.test.ts:89–96:
    // this is the mounted fix-turn regression for the already-carried ownership case.
    for mode in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
        let (_dir, rt) = painted_memory_thread(false, mode);
        let y = |key| rt.find(key).unwrap_or_else(|| panic!("not drawn: {key}")).1;
        assert!(y("first/ledger-item-1") < y("turn-memory-first"));
        assert!(y("turn-memory-first") < y("first/ledger-item-2"));
        assert!(y("first/ledger-item-3") < y("turn-memory-fix"));
        assert!(y("turn-memory-fix") < y("first/ledger-item-4"));
        assert!(y("first/ledger-item-5") < y("turn-memory-last"));
        assert!(rt.find("turn-memory-other").is_none());
        for mission in ["first", "fix", "last"] {
            let key = format!("memory-card-summary-{mission}");
            assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some(&key)
                && e.text.as_deref() == Some("Wren remembered 1 thing")));
        }
    }
}

#[test]
fn the_latest_receipt_waits_for_its_turn_to_finish() {
    // Thread.tsx:1904–1912: the new receipt goes under the turn that wrote it.
    for mode in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
        let (_dir, mut rt) = painted_memory_thread(true, mode);
        assert!(rt.find("turn-memory-first").is_some());
        assert!(rt.find("turn-memory-fix").is_some());
        assert!(rt.find("turn-memory-last").is_none());
        rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.running = false);
        rt.frame(0.016);
        assert!(rt.find("turn-memory-last").is_some());
    }
}
