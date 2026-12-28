use super::*;
use serde_json::json;
use std::path::PathBuf;

struct Dirs(PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn compare_drafted_points_do_not_overwrite_typed_criteria() {
    let dir = Dirs(std::env::temp_dir().join(format!(
        "locust-compare-draft-keep-{}",
        locust_core::invariants::unique_nanos()
    )));
    std::fs::create_dir_all(dir.0.join("electron/mission-ledger")).unwrap();
    let store = crate::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let ledger_dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger_dir).unwrap();

    let cmp_id = "cmp_keep_typed".to_owned();
    let draft_id = "draft_mission_keep".to_owned();
    let rows = [
        json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":draft_id,"runtime":"opencode","model":"opencode/judge-free","prompt":"Draft","createdAt":"2026-10-21T12:00:00Z"}}),
        json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":1,"occurredAt":"2026-10-21T12:00:01Z","type":"message.delta",
            "payload":{"itemId":"draft","text":"POINT 1: AI drafted point.","operation":"replace","final":true}}}),
        json!({"schemaVersion":27,"recordType":"mission.event","event":{"sequence":2,"occurredAt":"2026-10-21T12:00:02Z","type":"run.completed","payload":{}}}),
    ];
    std::fs::write(
        ledger_dir.join(format!("{draft_id}.jsonl")),
        rows.iter().map(|r| format!("{r}\n")).collect::<String>(),
    )
    .unwrap();

    let mut s = State::default();
    s.data = Some(store);
    s.compare.loaded = true;
    s.compare.drafting = true;
    s.compare.draft_mission_id = Some(draft_id);
    s.compare.draft_compare_id = Some(cmp_id.clone());
    s.compare
        .criteria
        .entry(cmp_id.clone())
        .or_default()
        .replace_text("My own hand-typed criteria");

    // The draft's record is read on a worker; its answer lands on a later poll.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !(poll(&mut s) && !s.compare.drafting) {
        assert!(std::time::Instant::now() < until, "the drafted points never landed");
        std::thread::yield_now();
    }
    assert_eq!(s.compare.draft_mission_id, None);
    assert_eq!(
        s.compare.criteria.get(&cmp_id).map(|e| e.text.as_str()),
        Some("My own hand-typed criteria"),
        "arriving drafted points must not overwrite criteria the person already typed"
    );
}

#[test]
fn job155_compare_swaps_the_draft_action_for_a_model_named_status_and_spark() {
    // Electron CompareView.tsx:735–737,782–797 (already mounted on the 155 base).
    use crate::working_spark::working_spark_tests::{benchmark, sparks};
    use rune::{Env, Runtime};
    let mut state = benchmark(false, false);
    state.compare.compares[0].judge = None;
    state.teammates.push(Teammate {
        id: "judge-fixture".into(), name: "Judge fixture".into(), role: "Judge".into(),
        runtime: Some("codex".into()), model: Some("account-default".into()), account: None,
        busy: false, runs_in: "ask".into(), folder: None,
    });
    for mission in ["cmp_origin_a", "cmp_origin_b"] {
        state.compare.snapshots.get_mut(mission).unwrap().items.push(ledger::Item::Assistant {
            item_id: mission.into(), text: "A finished answer.".into(), r#final: true,
        });
    }
    let id = state.compare.active_id.clone().unwrap();
    let (choices, judges) = visible_judges(&state);
    let choice = choices.iter().find(|choice| judges.first() == Some(&choice.key)).expect("a comparison judge");
    let name = if choice.model == "account-default" { crate::compare_view::runtime_display_name(&choice.runtime) } else { &choice.label };
    let wait = format!("{name} is drafting the points from your question…");
    let draw = |s: State| {
        let mut rt = Runtime::new(s, |s, _| crate::compare_view::view(s, &Palette::new(true)),
            (1280.0, 2000.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    };
    state.compare.drafting = true;
    state.compare.draft_compare_id = Some(id);
    let mut rt = draw(state);
    assert_eq!(sparks(&rt), ["compare-draft-spark"]);
    assert!(rt.elements().iter().any(|e| e.role == "status" && e.key.as_deref() == Some("compare-draft-line")));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(wait.as_str())));
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("compare-draft-points")));
    rt.update(|s, _| { s.compare.drafting = false; });
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.25);
    assert!(sparks(&rt).is_empty());
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("compare-draft-points")));
    assert_eq!(rt.wake_deadline(), None);
}
