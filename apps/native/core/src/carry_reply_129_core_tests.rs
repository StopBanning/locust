use super::*;

// case: apps/desktop/src/main/codex-mission.ts:2144–2175; handoff.ts:298–360.
#[test]
fn a_long_task_file_does_not_crowd_out_the_stopped_runtimes_three_sentence_reply() {
    let root = std::env::temp_dir().join(format!("locust-handoff129-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    struct Clean(std::path::PathBuf);
    impl Drop for Clean { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let _clean = Clean(root.clone());
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let store = Store::new(root.join("native"), root.join("electron")).unwrap();
    let original = format!("{}AND THIS IS THE WHOLE PASTE.", "x".repeat(4_100));
    let first = "I isolated a reproducible test. ";
    let rest = "The changed path passes on its own. The remaining run still needs checking.";
    let asked = format!("{} CHECK THE REMAINING RUN.", "y".repeat(6_055));
    let prior = TurnRecords {
        path: root.join("m_paste.jsonl"), incomplete: false, checkpoints: 0,
        metadata: json!({"missionId":"m_paste", "runId":"r_prior", "runtime":"codex", "prompt": original}),
        events: vec![
            json!({"sequence":1,"type":"run.started"}),
            json!({"sequence":2,"type":"tool.started","payload":{"itemId":"read","toolKind":"read","name":"notes.md"}}),
            json!({"sequence":3,"type":"tool.completed","payload":{"itemId":"read"}}),
            json!({"sequence":4,"type":"message.delta","payload":{"itemId":"answer","operation":"replace","text":first,"final":false}}),
            json!({"sequence":5,"type":"message.delta","payload":{"itemId":"answer","operation":"append","text":rest,"final":true}}),
            json!({"sequence":6,"type":"run.failed","payload":{"kind":"quota-exhausted"}}),
        ],
    };
    let sw = route_switch_from(&store, "m_paste", prior, Some(&asked), &[], Some(&project), true)
        .expect("real route-switch preparation after the recorded Codex stop");
    assert!(sw.task_by_file, "the original long paste has a real file");
    assert_eq!(std::fs::read_to_string(project.join(".locust/attachments/conversation-m_paste.md")).unwrap(), format!("{original}\n"));
    assert!(sw.prompt.contains(&format!("What the previous agent said it had done:\n\n{first}{rest}")),
        "the whole three-sentence reply must reach the new runtime");
    assert!(sw.prompt.contains("These actions reported finishing before the stop:"));
    assert!(sw.prompt.contains("The whole of it, as written, is in the file"));
    assert!(sw.prompt.contains(&format!("The person now asks:\n\n{asked}")), "the new request is never clipped");
    assert!(!sw.omitted.iter().any(|name| name == "summary"));
    assert!(!sw.task_clipped, "reducing a file's quotation is not clipping the task");
    assert!(sw.prompt.encode_utf16().count() <= crate::carry_on::MAX_HANDOFF_PROMPT_LENGTH);
}
