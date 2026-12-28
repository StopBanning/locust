//! Electron's `a-growing-group-shows-its-rows.test.tsx`: a steps group drawn open shows its rows under its line and
//! says it is open; a group nobody opened starts folded, its line alone, and says it is folded (`aria-expanded`, here
//! the line's `expanded`).
use super::*;

fn shell(id: &str, command: &str) -> ledger::Item {
    ledger::Item::Tool {
        name: "exec_command".into(),
        summary: command.into(),
        detail: Box::new(ledger::ToolDetail {
            recorded_step: None,
            id: id.into(),
            observed_edit: false,
            patch: None,
            reported_by: String::new(),
            parent: String::new(),
            arguments: String::new(),
            display_target: String::new(),
            output: String::new(),
            output_reported: false,
            runtime_status: String::new(),
            duration_ms: None,
            exit_code: Some(0),
            helper: false,
            helper_type: String::new(),
            background: false,
            finished: true,
            progress: String::new(),
            background_ended: String::new(),
            children: Vec::new(),
            after_end: false,
        }),
        status: ledger::Status::Done,
    }
}

/// The group's words, and whether its line says it is open, drawn the way the thread draws a steps group.
fn drawn(open: Option<bool>) -> (String, Option<bool>) {
    let items = vec![shell("c1", "pnpm install"), shell("c2", "pnpm test")];
    let mut s = State::default();
    if let Some(open) = open {
        s.activity_open.insert("conv/group/c1".into(), open);
    }
    let mut rt = rune::Runtime::new((s, items), |(s, items), _| activity_group(items, &Palette::new(true), s, "conv"), (600.0, 400.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let all = rt.elements();
    let words = all.iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>().join("\n");
    let expanded = all.iter().find(|e| e.role == "button" && e.expanded.is_some()).and_then(|e| e.expanded);
    (words, expanded)
}

#[test]
fn shows_its_rows_under_its_line() {
    // case: shows its rows under its line
    let (words, expanded) = drawn(Some(true));
    assert_eq!(expanded, Some(true), "{words}");
    assert!(words.to_lowercase().contains("ran 2 commands"), "{words}");
    assert!(words.contains("pnpm install"), "{words}");
    assert!(words.contains("pnpm test"), "{words}");
}

#[test]
fn a_group_that_is_not_growing_starts_folded_as_before_control() {
    // case: a group that is not growing starts folded, as before (control)
    let (words, expanded) = drawn(None);
    assert_eq!(expanded, Some(false), "{words}");
    assert!(!words.contains("pnpm install"), "{words}");
    assert!(!words.contains("pnpm test"), "{words}");
    assert!(words.to_lowercase().contains("ran 2 commands"), "{words}");
}

fn running_thread() -> rune::Runtime<State> {
    let mut s = State::default();
    s.ledger = Some(crate::LedgerPane {
        header: Teammate {
            id: LEDGER_TARGET.into(), name: "Codex".into(), role: "Conversation".into(), runtime: Some("codex".into()),
            model: None, account: None, busy: false, runs_in: String::new(), folder: None,
        },
        conversation: Conversation { conversation_id: Some("m".into()), turns: Vec::new() },
        items: vec![shell("c1", "pnpm install")], dir: std::path::PathBuf::new(), worker: None,
        snapshot: ledger::Snapshot { running: true, ..Default::default() },
        cold_tip: None, due: f64::INFINITY, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    rune::Runtime::new(s, |s, _| {
        let items = &s.ledger.as_ref().unwrap().items;
        crate::messages::message_column(items, "Codex", &Palette::new(true), s)
    }, (800.0, 800.0), rune::Env::new(true, 1.0))
}

fn expanded(rt: &rune::Runtime<State>, key: &str) -> Option<bool> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.expanded)
}

fn start_later_group(rt: &mut rune::Runtime<State>) {
    rt.update(|s, _| s.ledger.as_mut().unwrap().items.extend([
        ledger::Item::Assistant { item_id: "m1".into(), text: "Found it.".into(), r#final: true },
        shell("c2", "pnpm test"),
    ]));
    rt.frame(0.016);
}

// case: Thread.tsx:499–505; ActivityCard.tsx:360–369 — even the live group starts folded;
// an old group a person opened stays open as the run grows, until they close it.
#[test]
fn the_thread_keeps_manual_group_choices_when_a_later_group_arrives() {
    let mut rt = running_thread();
    let first = "fold/m/group/c1";
    let second = "fold/m/group/c2";
    let click_first = |rt: &mut rune::Runtime<State>| {
        let (x, y) = rt.find(first).expect("the first group's disclosure");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..25 { rt.frame(0.016); }
    };
    rt.frame(0.0);
    assert_eq!(expanded(&rt, first), Some(false), "a live group is folded before the person opens it");
    click_first(&mut rt);
    assert_eq!(expanded(&rt, first), Some(true));
    start_later_group(&mut rt);
    assert_eq!(expanded(&rt, first), Some(true), "superseded does not erase the person's choice");
    assert_eq!(expanded(&rt, second), Some(false), "the newest is folded too");
    click_first(&mut rt);
    assert_eq!(expanded(&rt, first), Some(false));
    rt.update(|s, _| s.ledger.as_mut().unwrap().snapshot.running = false);
    rt.frame(0.016);
    assert_eq!(expanded(&rt, first), Some(false), "a manual close also survives");
    assert_eq!(expanded(&rt, second), Some(false));
}


// case: Thread.tsx:499–506; ActivityCard.tsx:349–363 — a superseded group nobody opened stays folded.
#[test]
fn the_thread_keeps_a_superseded_group_closed_without_a_manual_choice() {
    let mut rt = running_thread();
    let first = "fold/m/group/c1";
    rt.frame(0.0);
    assert_eq!(expanded(&rt, first), Some(false), "the live group starts folded");
    assert!(rt.state.activity_open.is_empty());
    start_later_group(&mut rt);
    assert!(rt.state.activity_open.is_empty(), "the person never made a manual choice");
    assert_eq!(expanded(&rt, "fold/m/group/c2"), Some(false), "the later live group is drawn");
    assert_eq!(expanded(&rt, first), Some(false), "the superseded group must remain folded");
}

// apps/desktop/src/renderer/src/the-newest-group-stays-folded.test.tsx:26–58;
// components/Thread.tsx live group and shell.css .lc-steps__line.
// case: is a line, folded until pressed, as Claude Code draws it
#[test]
fn the_latest_live_group_shows_one_folded_line_until_its_button_is_pressed() {
    let mut rt = running_thread();
    rt.frame(0.0);
    start_later_group(&mut rt);
    let key = "fold/m/group/c2";
    assert_eq!(expanded(&rt, key), Some(false), "the newest live group exposes a folded line");
    let expanded_list = "step-list/m/group/c2";
    assert!(rt.find(expanded_list).is_none(), "no steps list is drawn before disclosure");
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..25 { rt.frame(0.016); }
    assert_eq!(expanded(&rt, key), Some(true));
    assert!(rt.find(expanded_list).is_some(), "the actual disclosure press draws the list for the newest group");
}
