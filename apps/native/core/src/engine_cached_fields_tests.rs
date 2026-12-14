use super::*;

fn response() -> Value {
    json!({
        "running": ["turn_a", "turn_b"], "mid_turn": ["turn_a"],
        "running_checks": [["turn_a", "check_a"], ["turn_b", "check_b"]],
        "waiting": [
            {"approvalId": "card_a", "missionId": "turn_a", "runtime": "claude", "kind": "file-change", "detail": "x".repeat(300_000)},
            {"approvalId": "card_b", "missionId": "turn_b", "runtime": "claude", "kind": "file-change", "detail": "short"},
        ],
    })
}

#[test]
fn reading_the_running_count_does_not_copy_large_waiting_cards() {
    let client = Client::new(PathBuf::new());
    let (reads, _) = reads_from(&response());
    assert_eq!(reads.waiting[0].detail.len(), 300_000);
    *crate::invariants::lock(&client.inner.reads) = Some(reads.into());
    WHOLE_READ_COPIES.with(|n| n.set(0));
    // This is the same EngineApi call made by the window's keep-awake poll.
    let api: &dyn EngineApi = &client;
    for _ in 0..10 {
        assert_eq!(api.running(), ["turn_a", "turn_b"], "running names come from the cached running field");
        assert_eq!(api.running_checks().len(), 2);
        assert_eq!(api.taking_mid_turn(), ["turn_a"]);
        assert!(api.owns("turn_b"));
    }
    assert_eq!(WHOLE_READ_COPIES.with(|n| n.get()), 0, "unrelated field reads must not clone any waiting cards");
    assert_eq!(api.waiting()[0].detail.len(), 300_000);
}

#[test]
fn the_read_change_key_keeps_content_duplicates_and_ignores_list_order() {
    let first = response();
    let key = |v| reads_from(v).0.fingerprint;
    let mut second = first.clone();
    for field in ["running", "running_checks", "waiting"] {
        second[field].as_array_mut().unwrap().reverse();
    }
    second["mid_turn"] = json!(["turn_b"]);
    second["room_notices"] = json!([{"roomId": "room_a", "roomName":"Room", "message":"A notice"}]);
    assert_eq!(key(&first), key(&second), "order, mid-turn and notices are not part of the ordinary change key");
    for (field, replacement) in [
        ("running", json!(["turn_a", "turn_b", "turn_b"])),
        ("running_checks", json!([["turn_a", "new_check"], ["turn_b", "check_b"]])),
        ("waiting", json!([{"approvalId": "card_a", "missionId": "turn_a", "runtime": "claude", "kind": "file-change", "detail": "edited"}])),
    ] {
        let mut second = first.clone();
        second[field] = replacement;
        assert_ne!(key(&first), key(&second), "notice a changed {field} list");
    }
}
