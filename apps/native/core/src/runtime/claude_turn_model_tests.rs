//! The model a Claude turn ran on, and its context window, come from the conversation's own last message, not from the
//! result's `modelUsage`: on a resumed session `modelUsage` adds up every model the session ever ran. Shapes trimmed
//! from real Claude Code 2.1.336 streams recorded 9 Dec 2026 (sonnet, then `--resume --model haiku`, then opus).
use super::*;

fn assistant(model: &str, text: &str) -> Value {
    json!({"type":"assistant","message":{"id":format!("msg_{model}"),"model":model,"role":"assistant",
        "content":[{"type":"text","text":text}],"usage":{"input_tokens":3,"output_tokens":5}},"session_id":"s1","parent_tool_use_id":null})
}

fn helper(model: &str) -> Value {
    json!({"type":"assistant","message":{"id":"msg_helper","model":model,"role":"assistant",
        "content":[{"type":"text","text":"helper words"}],"usage":{"input_tokens":3,"output_tokens":5}},"session_id":"s1","parent_tool_use_id":"toolu_task"})
}

fn result(model_usage: Value) -> Value {
    json!({"type":"result","subtype":"success","is_error":false,"result":"done","usage":{"input_tokens":10,"output_tokens":47},"modelUsage":model_usage})
}

fn completed(records: &[Value]) -> Event {
    let mut claude = ClaudeNormalizer::default();
    for r in records {
        claude.accept(&super::super::records::claude_record(&r.to_string()));
    }
    claude.evidence.exit_code = Some(0);
    claude.finish(false, "")
}

#[test]
fn a_resumed_turn_on_another_model_names_that_model_though_usage_adds_up_both() {
    let done = completed(&[assistant("claude-haiku-5-5", "Hi."), result(json!({
        "claude-sonnet-5-5":{"contextWindow":1000000},
        "claude-haiku-5-5":{"canonicalModel":"claude-haiku-5-5","contextWindow":1000000}}))]);
    assert_eq!(done.payload["resolvedModel"], "claude-haiku-5-5");
}

#[test]
fn a_third_model_in_the_same_session_is_named_too() {
    let done = completed(&[assistant("claude-opus-5-5", "Hi."), result(json!({
        "claude-sonnet-5-5":{"contextWindow":1000000},
        "claude-haiku-5-5":{"contextWindow":1000000},
        "claude-opus-5-5":{"canonicalModel":"claude-opus-5-5","contextWindow":1000000}}))]);
    assert_eq!(done.payload["resolvedModel"], "claude-opus-5-5");
}

#[test]
fn the_context_window_is_the_turns_models_not_the_widest_the_session_ever_had() {
    let done = completed(&[assistant("claude-haiku-5-5", "Hi."), result(json!({
        "claude-sonnet-5-5":{"contextWindow":1000000},
        "claude-haiku-5-5":{"canonicalModel":"claude-haiku-5-5","contextWindow":200000}}))]);
    assert_eq!(done.payload["usage"]["contextWindow"], 200000);
}

#[test]
fn a_helpers_message_on_another_model_never_names_the_turn() {
    let done = completed(&[assistant("claude-sonnet-5-5", "Asking a helper."), helper("claude-haiku-5-5"), result(json!({
        "claude-sonnet-5-5":{"canonicalModel":"claude-sonnet-5-5","contextWindow":1000000},
        "claude-haiku-5-5":{"canonicalModel":"claude-haiku-5-5","contextWindow":200000}}))]);
    assert_eq!(done.payload["resolvedModel"], "claude-sonnet-5-5");
    assert_eq!(done.payload["usage"]["contextWindow"], 1000000);
}

#[test]
fn the_messages_model_wins_over_the_one_init_announced() {
    // Plan mode asked with --model haiku: init says haiku, every message and modelUsage say sonnet.
    let init = json!({"type":"system","subtype":"init","model":"claude-haiku-5-5","permissionMode":"plan","tools":[],"session_id":"s1"});
    let done = completed(&[init, assistant("claude-sonnet-5-5", "Plan."), result(json!({
        "claude-sonnet-5-5":{"canonicalModel":"claude-sonnet-5-5","contextWindow":1000000}}))]);
    assert_eq!(done.payload["resolvedModel"], "claude-sonnet-5-5");
}

// Plan mode on Claude Code 2.1.336 (recorded 9 Dec 2026): the plan is written to `~/.claude/plans/<name>.md` with
// Write first, then ExitPlanMode is called with an empty input. The plan card's steps come from the file's words.

const PLAN_FILE: &str = "# Plan: add `--name` flag to hello.py\n\n## Context\n`hello.py` only prints `hello`.\n\n## Steps\n1. Add an argparse `--name` option\n2. Print `hello <name>` when it is given\n3. Run it with and without the flag\n";

fn call(n: &mut ClaudeNormalizer, msg: &str, id: &str, name: &str, input: Value) -> Vec<Event> {
    n.accept(&json!({"type":"assistant","message":{"id":msg,"model":"claude-sonnet-5-5","content":[{"type":"tool_use","id":id,"name":name,"input":input}]}}))
}

fn plan_of(events: &[Event]) -> Vec<String> {
    let plan = events.iter().find(|e| e.kind == "plan.updated").unwrap_or_else(|| panic!("no plan: {:?}", events.iter().map(|e| &e.kind).collect::<Vec<_>>()));
    plan.payload["plan"].as_array().unwrap().iter().map(|s| s["step"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn an_empty_exit_plan_mode_shows_the_plan_claude_wrote_to_its_plan_file() {
    let mut n = ClaudeNormalizer::default();
    call(&mut n, "msg_w", "toolu_w", "Write", json!({"file_path":"/Users/test/.claude/plans/add-a-name-flag-transient-lark.md","content":PLAN_FILE}));
    let shown = call(&mut n, "msg_x", "toolu_x", "ExitPlanMode", json!({}));
    assert_eq!(plan_of(&shown), vec!["Add an argparse `--name` option", "Print `hello <name>` when it is given", "Run it with and without the flag"]);
}

#[test]
fn the_plan_files_words_count_even_when_the_write_was_refused() {
    // Before Write was allowed in Plan, Claude Code refused it ("Write is disabled for this session"); the words were
    // still in the call.
    let mut n = ClaudeNormalizer::default();
    call(&mut n, "msg_w", "toolu_w", "Write", json!({"file_path":"/Users/test/.claude/plans/p.md","content":PLAN_FILE}));
    n.accept(&json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_w","is_error":true,
        "content":"<tool_use_error>Error: No such tool available: Write. Write is disabled for this session.</tool_use_error>"}]}}));
    let shown = call(&mut n, "msg_x", "toolu_x", "ExitPlanMode", json!({}));
    assert_eq!(plan_of(&shown).len(), 3);
}

#[test]
fn a_write_anywhere_else_is_never_taken_for_the_plan() {
    let mut n = ClaudeNormalizer::default();
    call(&mut n, "msg_w", "toolu_w", "Write", json!({"file_path":"/Users/test/project/docs/plans/notes.md","content":PLAN_FILE}));
    call(&mut n, "msg_v", "toolu_v", "Write", json!({"file_path":"/Users/test/.claude/plans/sub/deeper.md","content":PLAN_FILE}));
    call(&mut n, "msg_u", "toolu_u", "Write", json!({"file_path":"/Users/test/.claude/plans/p.txt","content":PLAN_FILE}));
    let shown = call(&mut n, "msg_x", "toolu_x", "ExitPlanMode", json!({}));
    assert!(!shown.iter().any(|e| e.kind == "plan.updated"), "an empty plan shows no plan card");
}

#[test]
fn a_plan_in_the_call_itself_still_wins_over_the_file() {
    let mut n = ClaudeNormalizer::default();
    call(&mut n, "msg_w", "toolu_w", "Write", json!({"file_path":"/Users/test/.claude/plans/p.md","content":PLAN_FILE}));
    let shown = call(&mut n, "msg_x", "toolu_x", "ExitPlanMode", json!({"plan":"1. Only this step"}));
    assert_eq!(plan_of(&shown), vec!["Only this step"]);
}

#[test]
fn a_helpers_plan_file_is_not_the_conversations_plan() {
    let mut n = ClaudeNormalizer::default();
    n.accept(&json!({"type":"assistant","parent_tool_use_id":"toolu_task","message":{"id":"msg_h","model":"claude-haiku-5-5",
        "content":[{"type":"tool_use","id":"toolu_hw","name":"Write","input":{"file_path":"/Users/test/.claude/plans/helper.md","content":PLAN_FILE}}]}}));
    let shown = call(&mut n, "msg_x", "toolu_x", "ExitPlanMode", json!({}));
    assert!(!shown.iter().any(|e| e.kind == "plan.updated"), "a helper's plan file is not the conversation's plan");
}

#[test]
fn a_dated_message_model_matches_its_alias_in_usage() {
    // Recorded (packages/runtime-adapters/test/fixtures/claude/helper-calls.jsonl): messages say
    // "claude-haiku-4-5-20251001", modelUsage keys the alias "claude-haiku-4-5".
    let done = completed(&[assistant("claude-haiku-4-5-20251001", "Hi."), result(json!({
        "claude-sonnet-5-5":{"contextWindow":1000000},
        "claude-haiku-4-5":{"canonicalModel":"claude-haiku-4-5","contextWindow":200000}}))]);
    assert_eq!(done.payload["resolvedModel"], "claude-haiku-4-5");
    assert_eq!(done.payload["usage"]["contextWindow"], 200000);
}

#[test]
fn one_model_in_usage_keeps_electrons_name_for_it() {
    let done = completed(&[assistant("claude-haiku-4-5-20251001", "Hi."), result(json!({
        "claude-haiku-4-5":{"canonicalModel":"claude-haiku-4-5","contextWindow":200000}}))]);
    assert_eq!(done.payload["resolvedModel"], "claude-haiku-4-5");
}

#[test]
fn an_accounts_own_plans_folder_is_its_plan_file_too() {
    // An account's run has CLAUDE_CONFIG_DIR=<account home>, so Claude Code writes its plan to <home>/plans.
    let home = "/Users/test/Library/Application Support/Locust/agent-accounts/account_0123456789abcdef0123456789abcdef";
    let mut n = ClaudeNormalizer { plans_dir: Some(format!("{home}/plans")), ..Default::default() };
    call(&mut n, "msg_w", "toolu_w", "Write", json!({"file_path":format!("{home}/plans/p.md"),"content":PLAN_FILE}));
    let shown = call(&mut n, "msg_x", "toolu_x", "ExitPlanMode", json!({}));
    assert_eq!(plan_of(&shown).len(), 3);
    // Another account's folder, or one without a plans folder named, is not this run's plan.
    let mut other = ClaudeNormalizer { plans_dir: Some(format!("{home}/plans")), ..Default::default() };
    call(&mut other, "msg_w", "toolu_w", "Write", json!({"file_path":"/Users/test/agent-accounts/account_other/plans/p.md","content":PLAN_FILE}));
    let shown = call(&mut other, "msg_x", "toolu_x", "ExitPlanMode", json!({}));
    assert!(!shown.iter().any(|e| e.kind == "plan.updated"));
}
