//! Opening a non-shell tool drawer (such as an MCP connector call) still shows its single-line arguments even when the
//! tool row has no summary, because only shell rows already print their single-line command on the heading line.
use super::*;

fn draw_item(item: ledger::Item, open: &[&str]) -> Vec<String> {
    let mut s = State::default();
    for key in open {
        s.activity_open.insert((*key).into(), true);
    }
    let mut rt = rune::Runtime::new(
        (s, item),
        |(s, item), _| activity_item(item, &Palette::new(true), s, "conv"),
        (900.0, 400.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

#[test]
fn opened_non_shell_tool_drawer_shows_single_line_arguments() {
    let args = r#"{"query":"locust"}"#;
    let item = ledger::Item::Tool {
        name: "mcp__github__search_code".into(),
        status: ledger::Status::Done,
        summary: String::new(),
        detail: Box::new(ledger::ToolDetail {
            id: "mcp_call_1".into(),
            arguments: args.into(),
            output: "2 matches".into(),
            ..Default::default()
        }),
    };

    // Folded: the MCP heading names the tool and server, not its arguments.
    let folded = draw_item(item.clone(), &[]);
    assert!(
        folded.iter().any(|t| t == "search_code · github · done"),
        "expected MCP heading in {folded:?}"
    );
    assert!(
        !folded.iter().any(|t| t == args),
        "arguments should stay folded until the drawer is opened: {folded:?}"
    );

    // Opened: the single-line arguments must appear inside the drawer alongside the output.
    let opened = draw_item(item, &["conv/mcp_call_1"]);
    assert!(
        opened.iter().any(|t| t == args),
        "opened non-shell tool drawer must display its single-line arguments: {opened:?}"
    );
    assert!(
        opened.iter().any(|t| t == "2 matches"),
        "opened non-shell tool drawer must display its output: {opened:?}"
    );
}

// case: keeps unfamiliar Antigravity arguments only as a display target
// Electron: packages/runtime-adapters/test/agy-events.test.ts:65–72;
// missionView.ts:192–195,211–214,550–552 selects it; ActivityCard.tsx:933–941 draws it.
#[test]
fn opened_antigravity_drawer_titles_the_row_with_its_only_recorded_target() {
    use serde_json::json;

    // Replay the adapter case above as normalized ledger events: no
    // command, title, or copy of the unfamiliar parameters. A result gives
    // the row a real disclosure without repeating the target in its body.
    const TARGET: &str = "/example/src.txt";
    const OUTPUT: &str = "1 line, 6 bytes";
    let mut turn = ledger::Transcript::default();
    turn.apply(vec![
        json!({"recordType": "mission.event", "event": {
            "type": "tool.started", "sequence": 1, "sourceAdapter": "antigravity",
            "payload": {"itemId": "agy-read", "toolKind": "read_file", "name": "read_file", "displayTarget": TARGET}
        }}),
        json!({"recordType": "mission.event", "event": {
            "type": "tool.completed", "sequence": 2, "sourceAdapter": "antigravity",
            "payload": {"itemId": "agy-read", "toolKind": "read_file", "name": "read_file", "displayTarget": TARGET, "output": OUTPUT}
        }}),
    ]);
    let mut calls = turn.items.iter().filter(|item| matches!(item, ledger::Item::Tool { .. }));
    let Some(item @ ledger::Item::Tool { summary, detail, .. }) = calls.next() else {
        panic!("the record should produce a tool row");
    };
    assert!(calls.next().is_none(), "the record contains only one call");
    assert!(summary.is_empty() && detail.arguments.is_empty());
    assert_eq!(detail.display_target, TARGET);

    let mut state = State::default();
    state.ledger = Some(crate::LedgerPane {
        cold_tip: None,
        header: crate::Teammate {
            id: "tm_wren".into(), name: "Wren".into(), role: String::new(),
            runtime: Some("antigravity".into()), model: None, account: None,
            busy: false, runs_in: "ask".into(), folder: None,
        },
        conversation: crate::Conversation { conversation_id: Some("conv".into()), turns: vec![] },
        items: vec![item.clone()],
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
        |s, _| activity_item(&s.ledger.as_ref().unwrap().items[0], &Palette::new(true), s, "conv"),
        (900.0, 400.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let key = "fold/conv/agy-read";
    assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some(OUTPUT)));
    let (x, y) = rt.find(key).expect("the recorded read's disclosure");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);

    let drawn = rt.elements();
    let heading = drawn.iter().find(|e| e.key.as_deref() == Some(key)).expect("opened read heading");
    assert_eq!(heading.expanded, Some(true));
    assert!(drawn.iter().any(|e| e.text.as_deref() == Some(OUTPUT)), "the press opened the result");
    let prefix = format!("{}/", heading.path);
    let title: Vec<_> = drawn.iter().filter(|e| e.path.starts_with(&prefix))
        .filter_map(|e| e.text.as_deref()).collect();
    assert_eq!(title, ["/example/src.txt · Read · done"], "the drawer title must name the recorded target");
}
