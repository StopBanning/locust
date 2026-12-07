//! A Codex Plan turn through the engine (round 32 piece 3, Colin's ask 50, 7 Dec 2026): its `turn/start` carries
//! Codex's own plan collaboration mode (`collaborationMode`, ModeKind `plan`, measured on Codex 0.174.0) in the
//! read-only sandbox, and its brief no longer tells it to plan or teaches it the ask block (Codex asks through its own
//! `item/tool/requestUserInput` in plan mode). A server that refuses the field gets today's turn: the brief told to
//! plan, last, with the ask block before the prompt.
use super::*;

fn plan_turns(t: &Temp, reply: Value) -> Vec<Value> {
    wren_and_atlas(t);
    fs::create_dir_all(t.0.join("work")).unwrap();
    fs::write(t.0.join("work/commands-reply.json"), reply.to_string()).unwrap();
    let _hook = hooks::install(t.store(), codex_commands_hook(t));
    wren_ran(t, "plan", "Add retries to the fetch helper.");
    codex_requests(t).into_iter().filter(|r| r["method"] == "turn/start").collect()
}

#[test]
fn a_codex_plan_turn_runs_in_codexs_plan_mode_untold_to_plan_and_untaught_the_ask_block() {
    let t = Temp::new();
    let turns = plan_turns(&t, json!({}));
    assert_eq!(turns.len(), 1, "{turns:?}");
    let params = &turns[0]["params"];
    assert_eq!(params["collaborationMode"]["mode"], "plan", "{params}");
    assert_eq!(params["collaborationMode"]["settings"]["model"], "synthetic-model", "{params}");
    assert_eq!(thread_request(&t)["params"]["sandbox"], "read-only");
    let told = params["input"][0]["text"].as_str().unwrap();
    assert!(told.contains("Add retries to the fetch helper."), "{told}");
    assert!(!told.contains("PLAN FIRST"), "{told}");
    assert!(!told.contains("<locust-ask>"), "{told}");
    assert!(told.contains("<locust-file>"), "the other formats still go: {told}");
}

#[test]
fn a_server_that_refuses_the_plan_mode_is_sent_todays_turn_told_to_plan_with_the_ask_block() {
    let t = Temp::new();
    let turns = plan_turns(&t, json!({"refuse_field": "collaborationMode"}));
    assert_eq!(turns.len(), 2, "{turns:?}");
    assert_eq!(turns[0]["params"]["collaborationMode"]["mode"], "plan");
    let again = &turns[1]["params"];
    assert!(again.get("collaborationMode").is_none(), "{again}");
    let told = again["input"][0]["text"].as_str().unwrap();
    assert!(told.ends_with(&crate::briefing::plan_section()), "{told}");
    assert!(told.find("Add retries to the fetch helper.").unwrap() > told.find("<locust-ask>").unwrap(), "{told}");
    assert!(told.find("<locust-ask>").unwrap() < told.find("<locust-file>").unwrap(), "the ask block in its place: {told}");
}

#[test]
fn ask_and_accept_edits_codex_turns_send_no_collaboration_mode() {
    let t = Temp::new();
    wren_and_atlas(&t);
    let _hook = hooks::install(t.store(), codex_commands_hook(&t));
    for mode in ["ask", "accept-edits"] {
        wren_ran(&t, mode, "Add retries to the fetch helper.");
        let turn = codex_requests(&t).into_iter().rev().find(|r| r["method"] == "turn/start").unwrap();
        assert!(turn["params"].get("collaborationMode").is_none(), "{mode}: {turn}");
        // Codex asks for itself only in plan mode; elsewhere it is still taught the ask block.
        assert!(turn["params"]["input"][0]["text"].as_str().unwrap().contains("<locust-ask>"), "{mode}");
    }
}
