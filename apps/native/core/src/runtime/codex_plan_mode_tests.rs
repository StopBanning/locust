//! Codex's Plan is its own collaboration mode (round 32 piece 3, Colin's ask 50, 7 Dec 2026). Measured on Codex 0.174.0:
//! app-server's `turn/start` takes `collaborationMode` (ModeKind `plan` | `default`), marked EXPERIMENTAL, with its
//! settings' model. The read-only sandbox stays. A server that refuses the field gets today's turn again: the same
//! request without it, carrying the brief that still tells it to plan.
use super::codex_stand_in::*;
use super::*;

fn plan_turn(model: Option<&str>) -> Turn {
    let mut turn = turn_in(Mode::Plan);
    turn.model = model.map(str::to_owned);
    turn
}

#[test]
fn a_plan_turn_starts_in_codexs_plan_collaboration_mode_in_its_read_only_sandbox() {
    let (codex, told) = stand_in(json!({}));
    let mut codex = codex.with_plan_fallback(Some("count the files, told to plan".into()));
    codex.start(&plan_turn(Some("gpt-5.5"))).unwrap();
    assert_eq!(told.params_of("thread/start").unwrap()["sandbox"], "read-only");
    let turn = told.params_of("turn/start").unwrap();
    assert_eq!(turn["collaborationMode"]["mode"], "plan", "{turn}");
    assert_eq!(turn["collaborationMode"]["settings"]["model"], "gpt-5.5", "{turn}");
    assert_eq!(turn["input"][0]["text"], "count the files", "the plan mode brief, not the fallback: {turn}");
    assert_eq!(told.asked().iter().filter(|m| *m == "turn/start").count(), 1);
}

#[test]
fn with_no_model_chosen_the_plan_mode_names_the_model_codex_started_the_thread_on() {
    let (codex, told) = stand_in(json!({"thread/start": [{"result": {"thread": {"id": "thread_9"}, "model": "gpt-5.4-codex"}}]}));
    let mut codex = codex.with_plan_fallback(Some("fallback".into()));
    codex.start(&plan_turn(None)).unwrap();
    let turn = told.params_of("turn/start").unwrap();
    assert_eq!(turn["collaborationMode"]["mode"], "plan", "{turn}");
    assert_eq!(turn["collaborationMode"]["settings"]["model"], "gpt-5.4-codex", "{turn}");
}

#[test]
fn no_other_mode_sends_a_collaboration_mode() {
    for mode in [Mode::Ask, Mode::AcceptEdits, Mode::ApproveEach, Mode::Auto] {
        let (codex, told) = stand_in(json!({}));
        let mut codex = codex.with_plan_fallback(Some("fallback".into()));
        let mut turn = turn_in(mode);
        turn.model = Some("gpt-5.5".into());
        codex.start(&turn).unwrap();
        let params = told.params_of("turn/start").unwrap();
        assert!(params.get("collaborationMode").is_none(), "{mode:?}: {params}");
        assert_eq!(params["input"][0]["text"], "count the files", "{mode:?}");
    }
}

#[test]
fn a_server_that_refuses_the_field_gets_todays_turn_with_the_plan_brief() {
    let (codex, told) = stand_in(json!({"turn/start#1": [{"error": "unknown field `collaborationMode`", "code": -32602}]}));
    let mut codex = codex.with_plan_fallback(Some("count the files\n\nPLAN FIRST.".into()));
    codex.start(&plan_turn(Some("gpt-5.5"))).unwrap();
    let turns: Vec<Value> = told.written().into_iter().filter(|m| m["method"] == "turn/start").map(|m| m["params"].clone()).collect();
    assert_eq!(turns.len(), 2, "{turns:?}");
    assert_eq!(turns[0]["collaborationMode"]["mode"], "plan");
    assert!(turns[1].get("collaborationMode").is_none(), "{:?}", turns[1]);
    assert_eq!(turns[1]["input"][0]["text"], "count the files\n\nPLAN FIRST.");
    assert_eq!(turns[1]["threadId"], turns[0]["threadId"]);
    let events = to_the_end_or_started(&mut codex);
    assert!(!events.iter().any(|e| e.kind == "run.failed"), "{:?}", kinds(&events));
}

/// The turn started: nothing failed before it (the stand-in's turn never ends on its own).
fn to_the_end_or_started(codex: &mut Codex) -> Vec<Event> {
    events_until_end(codex, std::time::Duration::from_millis(300))
}
