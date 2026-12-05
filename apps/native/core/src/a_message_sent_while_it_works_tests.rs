//! A MESSAGE SENT WHILE A TEAMMATE WORKS, in the thread (a-message-sent-while-it-works-reaches-the-turn.test.tsx@3dd0bca).
//! The words given mid-turn are the person's own, where they were given; never a notice about the run.
use crate::ledger::{Item, Transcript};
use serde_json::{Value, json};

fn event(sequence: u64, kind: &str, payload: Value) -> Value {
    json!({"schemaVersion": 27, "recordType": "mission.event", "event": {
        "sequence": sequence, "occurredAt": "2026-12-01T00:00:00.000Z", "type": kind, "sourceAdapter": "claude", "payload": payload
    }})
}

fn thread(said: Value) -> Vec<Item> {
    let mut t = Transcript::default();
    t.apply(vec![
        event(1, "run.started", json!({"runtimeThreadId": "s1", "evidence": {"redacted": true}})),
        event(2, "adapter.diagnostic", said),
    ]);
    t.items
}

// case: shows the words given mid-turn in the thread as the person’s, where they were given
#[test]
fn shows_the_words_given_mid_turn_in_the_thread_as_the_persons_where_they_were_given() {
    // The test's own event (:44): mid_turn::steered_payload records the same shape.
    let items = thread(json!({"level": "info", "code": "host.steered",
        "message": "You sent this while it was working; it was given to the running turn without stopping it: \"Stop at 100.\"",
        "terminal": false, "evidence": {"redacted": true}, "said": "Stop at 100.", "from": "person", "messageId": "m1"}));
    assert_eq!(items, vec![Item::SaidMidTurn { text: "Stop at 100.".into(), from: "person".into(), app: None }]);
    // What the host itself records reads the same way, an app's words as the app's.
    let items = thread(crate::mid_turn::steered_payload("Then run the tests.", "app", "m2"));
    assert_eq!(items, vec![Item::SaidMidTurn { text: "Then run the tests.".into(), from: "app".into(), app: None }]);
    // With no words there is nothing to show as said (missionView.ts@3dd0bca:3847), and an info notice stays out.
    let items = thread(json!({"level": "info", "code": "host.steered", "message": "Given.", "said": "  "}));
    assert!(!items.iter().any(|item| matches!(item, Item::SaidMidTurn { .. })));
}
