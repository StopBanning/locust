//! `a-wordless-thought-does-not-start-a-line.test.ts` (both cases).
use crate::ledger::{Item, Status, ToolDetail};
use crate::steps_fold::{fold_steps, group_headline};

fn thought(id: &str, words: &str) -> Item {
    Item::Thought { id: id.into(), text: words.into(), duration_ms: Some(3800) }
}
fn call(command: &str) -> Item {
    Item::Tool { name: "run_command".into(), status: Status::Done, summary: command.into(), detail: Box::new(ToolDetail::default()) }
}

// case: is one line when the thoughts say nothing
#[test]
fn is_one_line_when_the_thoughts_say_nothing() {
    let items = [thought("t1", ""), call("Get-ChildItem"), thought("t2", ""), call("Get-Content a.md"), thought("t3", ""), call("git status")];
    let lines = fold_steps(&items, false);
    assert_eq!(lines.len(), 1);
    // The thinking is still shown, in the line it folded into.
    let thoughts = lines[0].items.iter().filter(|&&i| matches!(items[i], Item::Thought { .. })).count();
    assert_eq!(thoughts, 3);
}

// case: still starts a line at a thought that says something
#[test]
fn still_starts_a_line_at_a_thought_that_says_something() {
    let items = [thought("t1", "Listing the folder"), call("Get-ChildItem"), thought("t2", "Reading the plan"), call("Get-Content a.md")];
    assert_eq!(fold_steps(&items, false).len(), 2);
}

// A message breaks the turn; a call still going is the live line's.
#[test]
fn a_message_breaks_the_line_and_a_running_call_is_left_out() {
    let mut running = call("sleep 60");
    if let Item::Tool { status, .. } = &mut running {
        *status = Status::Running;
    }
    let items = [call("a"), Item::Assistant { item_id: "m".into(), text: "ok".into(), r#final: false }, call("b"), running];
    let lines = fold_steps(&items, true);
    assert_eq!(lines.iter().map(|l| l.items.clone()).collect::<Vec<_>>(), vec![vec![0], vec![2]]);
}

// `a-long-silent-stretch-reads-as-its-moves.test.ts`, first two cases (the third is in thread_words_tests)
#[test]
fn a_new_line_each_time_the_model_thinks_led_by_what_it_thought_about() {
    let items = [
        thought("r1", "**Inspecting the config**\n\nLooking for where the port is set."),
        call("cat config.json"),
        call("rg port src"),
        thought("r2", "**Running the tests**"),
        call("npm test"),
        thought("r3", ""),
        call("npm run build"),
        Item::Assistant { item_id: "m1".into(), text: "Done.".into(), r#final: true },
    ];
    let lines: Vec<_> = fold_steps(&items, false).iter().filter_map(|g| group_headline(&items, g)).collect();
    // r3 says nothing and folds into the line it sits in: it adds no line.
    assert_eq!(lines, vec!["Inspecting the config", "Running the tests"]);
}

#[test]
fn a_turn_with_no_thinking_is_one_line() {
    assert_eq!(fold_steps(&[call("ls"), call("pwd")], false).len(), 1);
}

// `a-plan-shows-what-happened-to-it.test.ts` (4 cases; Cursor's own TODO_STATUS_ spelling)
fn cursor_plan(states: &[&str]) -> Vec<crate::ledger::PlanStep> {
    let rows: Vec<_> = states.iter().enumerate().map(|(i, s)| serde_json::json!({"content": format!("step {}", i + 1), "status": s})).collect();
    crate::ledger::read_plan(&serde_json::json!({ "plan": rows }))
}
fn plan_item(states: &[&str]) -> Item {
    Item::Plan { id: "p".into(), steps: cursor_plan(states), finished: true, stopped: false, proposed: false }
}

// case: a turn that only planned is marked as having touched nothing
// case: is marked as having touched nothing, so it draws as an answer
// Electron: apps/desktop/src/renderer/src/a-plan-shows-what-happened-to-it.test.ts:48
#[test]
fn a_turn_that_only_planned_touched_nothing() {
    assert!(crate::steps_fold::touched_nothing(&[plan_item(&["TODO_STATUS_PENDING", "TODO_STATUS_PENDING"])]));
}

// case: a turn that carried its plan out is not marked as having touched nothing
// case: is NOT marked as having touched nothing, so its outcomes are drawn
// Electron: apps/desktop/src/renderer/src/a-plan-shows-what-happened-to-it.test.ts:55
#[test]
fn a_turn_that_carried_its_plan_out_touched_something() {
    assert!(!crate::steps_fold::touched_nothing(&[plan_item(&["TODO_STATUS_COMPLETED", "TODO_STATUS_COMPLETED"]), call("read")]));
}

// case: counts the steps that finished
#[test]
fn counts_the_steps_that_finished() {
    let steps = cursor_plan(&["TODO_STATUS_COMPLETED", "TODO_STATUS_COMPLETED", "TODO_STATUS_PENDING"]);
    assert_eq!(crate::steps_fold::plan_done_count(&steps), 2);
    assert_eq!(steps.len(), 3);
}

// case: reads Cursor's own status spelling
#[test]
fn reads_cursors_own_status_spelling() {
    let states: Vec<_> = cursor_plan(&["TODO_STATUS_COMPLETED", "TODO_STATUS_IN_PROGRESS", "TODO_STATUS_PENDING"]).into_iter().map(|s| s.state).collect();
    assert_eq!(states, vec!["done", "running", "pending"]);
}

// missionView.test.ts "a plan does not claim nothing changed when something did": from the turn's own events.
fn planned_turn(between: Vec<serde_json::Value>) -> Vec<Item> {
    let at = "2026-09-14T12:00:00.000Z";
    let mut events = vec![serde_json::json!({"type": "plan.updated", "payload": {"plan": [{"step": "Read it", "status": "pending"}]}})];
    events.extend(between);
    events.push(serde_json::json!({"type": "run.completed", "payload": {}}));
    let records = events.into_iter().enumerate().map(|(i, mut e)| {
        e["sequence"] = serde_json::json!(i + 1);
        e["occurredAt"] = serde_json::json!(at);
        serde_json::json!({"recordType": "mission.event", "event": e})
    }).collect();
    let mut t = crate::ledger::Transcript::default();
    t.apply(records);
    t.items
}

// case: says so when the turn really did only plan
#[test]
fn a_plan_says_it_touched_nothing_when_the_turn_really_did_only_plan() {
    let items = planned_turn(vec![]);
    assert!(items.iter().any(|i| matches!(i, Item::Plan { .. })), "{items:?}");
    assert!(crate::steps_fold::touched_nothing(&items));
}

// case: does not say so when the turn ran tools
#[test]
fn a_plan_does_not_say_it_touched_nothing_when_the_turn_ran_tools() {
    let items = planned_turn(vec![
        serde_json::json!({"type": "tool.started", "payload": {"itemId": "i1", "name": "edit", "command": "src/a.ts"}}),
        serde_json::json!({"type": "tool.completed", "payload": {"itemId": "i1", "name": "edit", "command": "src/a.ts", "status": "ok"}}),
    ]);
    assert!(items.iter().any(|i| matches!(i, Item::Plan { .. })), "the plan is still shown: {items:?}");
    assert!(!crate::steps_fold::touched_nothing(&items));
}

// missionView.test.ts "where a turn's steps are drawn (0.491)": a read, as a group with the turn's foot after it.
fn read_turn(running: bool) -> Vec<String> {
    let at = "2026-09-08T12:00:00.000Z";
    let mut events = vec![
        serde_json::json!({"type": "run.started", "payload": {}}),
        serde_json::json!({"type": "tool.started", "payload": {"itemId": "t1", "toolKind": "read", "name": "read", "command": "notes.md", "phase": "started"}}),
        serde_json::json!({"type": "tool.completed", "payload": {"itemId": "t1", "toolKind": "read", "name": "read", "command": "notes.md", "phase": "completed"}}),
    ];
    if !running {
        events.push(serde_json::json!({"type": "run.completed", "payload": {}}));
    }
    let mut records = vec![serde_json::json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": {"missionId": "m", "prompt": "Read the notes", "createdAt": at}})];
    records.extend(events.into_iter().enumerate().map(|(i, mut e)| {
        e["sequence"] = serde_json::json!(i + 1);
        e["occurredAt"] = serde_json::json!(at);
        serde_json::json!({"recordType": "mission.event", "event": e})
    }));
    let mut t = crate::ledger::Transcript::default();
    t.apply(records);
    // Electron's `kinds`: a group's `finished` is its tools' (the turn's end, `qualify`), and the foot's is the turn's;
    // the window draws the foot only once it is (messages.rs `if !finished { continue }`).
    crate::steps_fold::thread_pieces(&t.items, running).into_iter().filter_map(|piece| match piece {
        crate::steps_fold::Piece::Steps { group, .. } => Some(format!("steps:{}", group.items.iter().all(|&i| matches!(&t.items[i], Item::Tool { detail, .. } if detail.finished)))),
        crate::steps_fold::Piece::Item(i) if matches!(t.items[i], Item::Trace(_)) => Some(format!("foot:{}", !running)),
        _ => None,
    }).collect()
}

// case: draws the step as a group, finished or not, earlier turn or latest
#[test]
fn draws_the_step_as_a_group_finished_or_not_earlier_turn_or_latest() {
    // An earlier turn is folded from its own record the same way as the latest: there is no flag to tell them apart.
    assert_eq!(read_turn(false), ["steps:true", "foot:true"]);
    assert_eq!(read_turn(true), ["steps:false", "foot:false"]);
}

fn positions(items: &[Item], running: bool) -> Vec<crate::steps_fold::GroupPosition> {
    use crate::steps_fold::{Piece, thread_pieces};
    thread_pieces(items, running).into_iter().filter_map(|piece| match piece {
        Piece::Steps { group, .. } => Some(group.position),
        Piece::Item(_) => None,
    }).collect()
}

fn found_it() -> Item {
    Item::Assistant { item_id: "m1".into(), text: "Found it.".into(), r#final: true }
}

// case: is live
// missionView.test.ts:3221–3226
#[test]
fn the_group_still_growing_at_the_end_of_a_running_turn_is_live() {
    use crate::steps_fold::GroupPosition::Live;
    assert_eq!(positions(&[call("a.txt"), call("b.txt")], true), [Live]);
}

// case: is not live once the model is talking after it, nor when the turn is over (controls)
// missionView.test.ts:3227–3234
#[test]
fn a_reply_or_finished_turn_removes_the_live_flag() {
    use crate::steps_fold::GroupPosition::Ordinary;
    assert_eq!(positions(&[call("a.txt"), found_it()], true), [Ordinary]);
    assert_eq!(positions(&[call("a.txt")], false), [Ordinary]);
}

// case: is superseded once a later group is live, and the live one is not
// missionView.test.ts:3241–3252
#[test]
fn an_older_group_in_the_same_turn_is_superseded_by_a_new_live_group() {
    use crate::steps_fold::GroupPosition::{Live, Ordinary, Superseded};
    assert_eq!(positions(&[call("a.txt"), found_it(), call("b.txt")], true), [Superseded, Live]);
    assert_eq!(positions(&[call("old.txt"), Item::User("again".into()), call("a.txt"), found_it(), call("b.txt")], true), [Ordinary, Superseded, Live]);
}

// case: is not superseded by the model talking after it (the reply is not a step), nor once the turn is over (controls)
// missionView.test.ts:3253–3265
#[test]
fn talking_or_finishing_does_not_supersede_the_last_group() {
    use crate::steps_fold::GroupPosition::{Ordinary, Superseded};
    assert_eq!(positions(&[call("a.txt"), found_it()], true), [Ordinary]);
    assert_eq!(positions(&[call("a.txt"), found_it(), call("b.txt"), found_it()], true), [Superseded, Ordinary]);
    assert_eq!(positions(&[call("a.txt"), found_it(), call("b.txt")], false), [Ordinary, Ordinary]);
}

// case (O161): folding an unchanged turn again works out no reply's shown text again (the thread folds its turns on
// every rebuild; each shown text is six passes over the whole reply)
#[test]
fn folding_an_unchanged_turn_again_works_out_no_shown_text_again() {
    let said = |id: &str, words: &str, done: bool| Item::Assistant { item_id: id.into(), text: words.into(), r#final: done };
    let items = [
        call("ls o161"),
        said("o161-a", "The folder holds three files (o161).", true),
        call("git status o161"),
        said("o161-b", "Still reading them (o161).", false),
    ];
    let first = crate::steps_fold::thread_pieces(&items, true);
    let made = crate::protocol_tags::shown_texts_made();
    let again = crate::steps_fold::thread_pieces(&items, true);
    assert_eq!(crate::protocol_tags::shown_texts_made(), made, "the same replies are not worked out again");
    assert_eq!(first, again);
}
