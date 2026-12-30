//! a-long-fold-keeps-the-answer-near.test.tsx (3 cases). The fold it draws (ActivityCard's default card, 10 rows) is
//! one Electron's app never shows: Thread draws only the steps and files variants. The same rule caps the files
//! variant, the turn's changed files, at five (FILE_ROWS_SHOWN, 0.835), so the cases are carried there: a finished
//! turn shows its first five and "Show N more", a live turn has no foot to fold, and a fold only a row or two over is
//! left alone.
use super::*;
use serde_json::{Value, json};

fn turn(count: usize, finished: bool) -> Vec<ledger::Item> {
    let mut rows: Vec<(String, Value)> = vec![("run.started".into(), json!({}))];
    for i in 1..=count {
        let path = format!("step-{i}.md");
        let patch = json!({"text": format!("diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1 @@\n+x\n"), "truncated": false, "added": 1, "removed": 0});
        let started = json!({"itemId": format!("w{i}"), "toolKind": "file_change", "name": "Write", "command": path, "phase": "started"});
        let mut done = started.clone();
        done["phase"] = json!("completed");
        done["patch"] = patch;
        rows.push(("tool.started".into(), started));
        rows.push(("tool.completed".into(), done));
    }
    if finished {
        rows.push(("message.delta".into(), json!({"itemId": "m1", "operation": "append", "text": "Done.", "final": true})));
        rows.push(("run.completed".into(), json!({"process": {"exitCode": 0}})));
    }
    let mut t = locust_core::ledger::Transcript::default();
    t.apply(rows.iter().enumerate().map(|(i, (kind, payload))| json!({"recordType": "mission.event", "event": {"type": kind, "sequence": i + 1, "occurredAt": "2026-09-30T05:00:00.000Z", "payload": payload}})).collect());
    t.items
}

fn mount(items: Vec<ledger::Item>, running: bool) -> rune::Runtime<State> {
    let mut s = State::default();
    let mate = crate::Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(), model: None, runtime: Some("claude".into()), folder: Some("C:/work".into()), runs_in: "ask".into(), account: None, busy: running };
    s.teammates.push(mate.clone());
    s.conversations.insert("tm".into(), Conversation { conversation_id: Some("conv".into()), turns: vec![] });
    if running {
        s.opening_teammate = Some("tm".into());
    }
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: mate,
        conversation: Conversation { conversation_id: Some("conv".into()), turns: vec![] },
        items,
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot { running, ..Default::default() },
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    let mut rt = rune::Runtime::new(s, |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s), (800.0, 3000.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

/// The thread's words; with `press_more`, after actually clicking "Show N more".
fn drawn(items: Vec<ledger::Item>, running: bool, press_more: bool) -> Vec<String> {
    let mut rt = mount(items, running);
    if press_more {
        let more = rt.elements().into_iter()
            .find(|e| e.key.as_deref().is_some_and(|k| k.ends_with("/files/more")))
            .expect("Show N more");
        let [x, y, w, h] = more.rect;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(0.05);
    }
    // What was pressed away may still be fading out: it is not on offer any more.
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

fn names(words: &[String], file: &str) -> bool {
    words.iter().any(|w| w.contains(file))
}

// case: shows its first rows once finished, and says how many more
#[test]
fn a_finished_turns_files_show_the_first_five_and_say_how_many_more() {
    let words = drawn(turn(25, true), false, false);
    assert!(names(&words, "step-5.md"), "{words:?}");
    assert!(!names(&words, "step-6.md"), "{words:?}");
    assert!(words.iter().any(|w| w == "Show 20 more"), "{words:?}");
    // And the press shows the rest.
    let all = drawn(turn(25, true), false, true);
    assert!(names(&all, "step-25.md") && !all.iter().any(|w| w == "Show 20 more"), "{all:?}");
}

// case: shows every row while the run is going
#[test]
fn a_turn_still_going_has_no_files_to_fold() {
    let rt = mount(turn(25, false), true);
    let els = rt.elements();
    let words: Vec<String> = els.iter().filter_map(|e| e.text.clone()).collect();
    assert!(els.iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("fold/") && k.contains("/group/"))), "the running turn draws its steps group: {words:?}");
    assert!(!els.iter().any(|e| e.key.as_deref().is_some_and(|k| k.ends_with("/turn-foot"))), "no finished files card while running: {words:?}");
    assert!(!words.iter().any(|w| w.starts_with("Show ") && w.ends_with(" more")), "{words:?}");
}

// case: leaves a fold that is only a row or two over alone
#[test]
fn a_list_only_a_row_or_two_over_is_left_alone() {
    let words = drawn(turn(super::activity_drawers::FILE_ROWS_SHOWN + 2, true), false, false);
    assert!(names(&words, "step-7.md"), "{words:?}");
    assert!(!words.iter().any(|w| w.starts_with("Show ") && w.ends_with(" more")), "{words:?}");
}
