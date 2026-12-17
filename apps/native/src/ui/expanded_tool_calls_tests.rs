use super::*;

// ActivityCard.tsx:487,565 and :976–1014: the open list gives each ordinary call
// its own target and result; the steps summary is outside that list (:493–518).
#[test]
fn opening_a_fold_shows_each_calls_target_without_repeating_the_summary() {
    let targets = ["one.md", "two.rs", "three.toml", "four.txt", "needle.*pattern"];
    let items: Vec<_> = targets.iter().enumerate().map(|(i, target)| ledger::Item::Tool {
        name: if i < 4 { "read_file" } else { "grep" }.into(),
        summary: (*target).into(),
        status: ledger::Status::Done,
        detail: Box::new(ledger::ToolDetail { id: format!("call{i}"), finished: true, ..Default::default() }),
    }).collect();
    let mut state = State::default();
    state.ledger = Some(crate::LedgerPane {
        cold_tip: None,
        header: crate::Teammate {
            id: "tm_wren".into(), name: "Wren".into(), role: String::new(),
            runtime: Some("antigravity".into()), model: None, account: None,
            busy: false, runs_in: "ask".into(), folder: None,
        },
        conversation: crate::Conversation { conversation_id: Some("conv".into()), turns: vec![] },
        items,
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot::default(),
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    let mut rt = rune::Runtime::new(
        state,
        |s, _| activity_group(&s.ledger.as_ref().unwrap().items, &Palette::new(true), s, "conv"),
        (960.0, 600.0), rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let key = "fold/conv/group/call0";
    let expanded = |rt: &rune::Runtime<State>| {
        rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.expanded)
    };
    assert_eq!(expanded(&rt), Some(false));
    assert!(rt.find("step-list/conv/group/call0").is_none());
    let (x, y) = rt.find(key).expect("the group's actual disclosure");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..25 { rt.frame(0.016); }

    assert_eq!(expanded(&rt), Some(true));
    let elements = rt.elements();
    let list = elements.iter().find(|e| e.key.as_deref() == Some("step-list/conv/group/call0")).expect("the opened list");
    let list_prefix = format!("{}/", list.path);
    let labels: Vec<_> = elements.iter().filter(|e| !e.exiting && e.path.starts_with(&list_prefix))
        .filter_map(|e| e.text.as_deref()).collect();
    assert_eq!(labels.len(), targets.len(), "one target row per call: {labels:?}");
    for (label, target) in labels.iter().zip(targets) {
        assert_eq!(label.split_once(" · ").map(|(first, _)| first), Some(target), "keep order and each target: {labels:?}");
    }
    assert!(labels.iter().all(|line| !line.to_lowercase().contains("read 4 files") && !line.contains("read_file")), "{labels:?}");
}
