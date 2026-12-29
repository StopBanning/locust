//! Carry-on against Electron's own code: `parity/handoff.json` is written by `scripts/handoff-goldens.mjs`, which runs
//! carry-on.ts, checkpoint.ts and handoff.ts over the same stopped turns.
use super::*;

fn goldens() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../parity/handoff.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn reason_word(r: Option<Reason>) -> Value {
    match r {
        Some(Reason::Plan) => json!("plan"),
        Some(Reason::Provider) => json!("provider"),
        Some(Reason::Process) => json!("process"),
        None => Value::Null,
    }
}

#[test]
fn rust_carries_each_stopped_turn_on_as_electron_does() {
    let g = goldens();
    for case in g["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let events = case["events"].as_array().unwrap().clone();
        let reason = carry_on_reason(&events);
        assert_eq!(reason_word(reason), case["reason"], "{name}: reason");
        assert_eq!(reason.map(|r| carry_on_prompt("codex", r)).map(Value::from).unwrap_or(Value::Null), case["instruction"], "{name}: instruction");
        assert_eq!(how_turn_ended(&events).map(Value::from).unwrap_or(Value::Null), case["ended"], "{name}: ended");

        let prompt = case["prompt"].as_str().unwrap();
        let meta = json!({"missionId": "mission_prior", "runId": "run_prior", "prompt": prompt, "runtime": "codex"});
        let checkpoint = reconcile(&meta, &events, false, "route-switch", 1, "2026-11-12T03:00:00.000Z");
        assert_eq!(checkpoint, case["checkpoint"], "{name}: checkpoint");

        let earlier: Vec<EarlierTurn> = case["earlier"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| EarlierTurn { asked: t["asked"].as_str().unwrap().into(), answered: t["answered"].as_str().map(str::to_owned) })
            .collect();
        let briefing = compose_handoff_prompt(prompt, &checkpoint, "Codex CLI", case["next"].as_str(), &earlier, how_turn_ended(&events));
        let want = &case["briefing"];
        match briefing {
            None => assert!(want.is_null(), "{name}: Rust composed no brief"),
            Some(b) => {
                assert_eq!(b.prompt, want["prompt"].as_str().unwrap(), "{name}: brief");
                assert_eq!(json!(b.omitted), want["omitted"], "{name}: omitted");
                assert_eq!(b.task_clipped, want["taskClipped"] == true, "{name}: clipped");
            }
        }
    }
    for r in g["refusals"].as_array().unwrap() {
        let got = carry_on_refusal(r["mode"].as_str().unwrap(), r["to"].as_str().unwrap());
        // Over `agy acp`, which this Electron does not speak, Antigravity asks before each action.
        if (r["mode"].as_str(), r["to"].as_str()) == (Some("approve-each"), Some("antigravity")) {
            assert_eq!(got, None);
            continue;
        }
        assert_eq!(got.map(Value::from).unwrap_or(Value::Null), r["refusal"], "{r}");
    }
}

#[test]
fn a_ledger_cut_short_is_never_safe_to_carry_on() {
    let meta = json!({"missionId": "m", "runId": "r"});
    let c = reconcile(&meta, &[], true, "route-switch", 2, "2026-11-12T03:00:00.000Z");
    assert_eq!(c["resumeSafety"], "unsafe");
    assert_eq!(c["epoch"], 2);
}

#[test]
fn a_rescue_with_no_reply_is_refused_rather_than_clipped() {
    let meta = json!({"missionId": "m", "runId": "r"});
    let c = reconcile(&meta, &[], false, "route-switch", 1, "2026-11-12T03:00:00.000Z");
    assert!(compose_handoff_prompt(&"x".repeat(9000), &c, "Codex CLI", None, &[], None).is_none());
}

#[test]
fn the_card_offers_the_persons_pick_when_it_can_run_else_the_first_ready_in_electrons_order() {
    let ready: Vec<String> = ["codex", "opencode"].iter().map(|r| (*r).to_owned()).collect();
    let pick = PlanRunsOut { runtime: "opencode".into(), model: Some("opencode/free".into()), automatic: false };
    assert_eq!(carry_on_offer("codex", Some(&pick), &ready), Some(("opencode".into(), Some("opencode/free".into()))));
    // The pick is the agent that stopped, or not ready: the first ready other agent.
    assert_eq!(carry_on_offer("opencode", Some(&pick), &ready), Some(("codex".into(), None)));
    let away = PlanRunsOut { runtime: "claude".into(), model: None, automatic: true };
    assert_eq!(carry_on_offer("codex", Some(&away), &ready), Some(("opencode".into(), None)));
    assert_eq!(carry_on_offer("codex", None, &["codex".to_owned()]), None);
    assert_eq!(parse_plan_runs_out(&json!({"runtime": "gemini"})), None);
    assert_eq!(parse_plan_runs_out(&json!({"runtime": "claude", "model": "account-default", "automatic": true})), Some(away));
}

#[test]
fn a_cold_follow_up_quotes_the_conversation_oldest_first_and_alone_says_nothing_extra() {
    use crate::carry_on::{compose_cold_follow_up, EarlierTurn};
    let turns = vec![
        EarlierTurn { asked: "Fix the cart".into(), answered: Some("Fixed it.".into()) },
        EarlierTurn { asked: "   ".into(), answered: Some("unquoted".into()) },
        EarlierTurn { asked: "And the tax?".into(), answered: None },
    ];
    assert_eq!(
        compose_cold_follow_up(&turns, "Why?", false),
        "This conversation has earlier turns, but not in your session: it could not be resumed. What was said, oldest first:\n\n- Asked: \"Fix the cart\" -- answered: \"Fixed it.\"\n- Asked: \"And the tax?\" -- no reply was recorded.\n\nThe person now asks:\n\nWhy?"
    );
    assert!(compose_cold_follow_up(&turns, "Why?", true).starts_with("The person went back to an earlier point in this conversation and changed their message there."));
    assert_eq!(compose_cold_follow_up(&[], "Why?", false), "Why?");
}

// case: reads a turn that started and never ended as cut off, and never a finished, failed or unstarted one
#[test]
fn reads_a_turn_that_started_and_never_ended_as_cut_off_and_never_a_finished_failed_or_unstarted_one() {
    let started = json!({"type": "run.started", "payload": {}});
    assert!(cut_off_mid_turn(Some("interrupted"), &[started.clone(), json!({"type": "message.delta"})]));
    assert!(cut_off_mid_turn(None, &[started.clone(), json!({"type": "message.delta"})]));
    assert!(!cut_off_mid_turn(Some("interrupted"), &[]));
    assert!(!cut_off_mid_turn(Some("interrupted"), &[started.clone(), json!({"type": "run.cancelled"})]));
    assert!(!cut_off_mid_turn(Some("failed"), &[started.clone()]));
    assert!(!cut_off_mid_turn(Some("completed"), &[started.clone(), json!({"type": "run.completed"})]));

    // Direct carry_decision coverage for cut-off, finished-with-message, same-agent, and appended-message rules.
    let cut_only = CarryOnAlso { cut_off: true, message: None, account: None };
    let picked = carry_decision(None, &[started.clone()], "codex", "codex", "ask", &cut_only).unwrap();
    assert!(picked.cut_off && picked.prompt == cut_off_prompt("codex"));
    assert!(carry_decision(None, &[started.clone()], "codex", "claude", "ask", &CarryOnAlso::default()).is_err());
    let done = vec![started.clone(), json!({"type": "run.completed"})];
    let with_msg = CarryOnAlso { cut_off: false, message: Some("Review it.".into()), account: None };
    assert_eq!(carry_decision(Some("completed"), &done, "codex", "claude", "ask", &with_msg).unwrap().prompt, "Review it.");
    assert!(carry_decision(Some("completed"), &done, "codex", "claude", "ask", &CarryOnAlso::default()).is_err());
    assert!(carry_decision(Some("completed"), &done, "codex", "codex", "ask", &with_msg).is_err());
    let ran_out = vec![started, json!({"type": "route.limit_detected", "payload": {"kind": "quota-exhausted"}})];
    let appended = carry_decision(Some("failed"), &ran_out, "codex", "claude", "ask", &CarryOnAlso { cut_off: false, message: Some("Then push it.".into()), account: None }).unwrap();
    assert!(appended.prompt.ends_with("\n\nThen push it."), "{}", appended.prompt);
}

// case: carries a turn on with the same agent only on another account than the one whose plan ran out
#[test]
fn the_same_agent_can_carry_on_only_with_a_different_added_account() {
    const MAX: &str = "account_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const PRO: &str = "account_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let events = [serde_json::json!({"type":"run.failed","payload":{"kind":"quota-exhausted","message":"limit"}})];
    let attempt = |spent, new: Option<&str>| carry_decision_with_account(
        Some("failed"), &events, "claude", "claude", "accept-edits",
        &CarryOnAlso { account: new.map(str::to_owned), ..Default::default() }, spent);
    assert!(attempt(None, Some(MAX)).is_ok());
    assert!(attempt(Some(PRO), Some(MAX)).is_ok());
    assert_eq!(attempt(Some(MAX), Some(MAX)).unwrap_err(), "Claude Code is the agent whose plan ran out.");
    assert_eq!(attempt(Some(PRO), None).unwrap_err(), "Claude Code is the agent whose plan ran out.");
    assert!(attempt(None, Some("../elsewhere")).is_err());
}

// carry-on.ts:125: what stopped the turn does not matter, only whose account it would go on with.
#[test]
fn a_failed_or_finished_turn_moves_to_another_account_of_its_agent_too() {
    const MAX: &str = "account_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const PRO: &str = "account_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let crashed = [serde_json::json!({"type":"run.started"}), serde_json::json!({"type":"run.failed","payload":{"kind":"process-failed","message":"exit 1"}})];
    let done = [serde_json::json!({"type":"run.started"}), serde_json::json!({"type":"run.completed","payload":{}})];
    let attempt = |phase, events: &[serde_json::Value], new: Option<&str>, message: Option<&str>| carry_decision_with_account(
        Some(phase), events, "claude", "claude", "accept-edits",
        &CarryOnAlso { account: new.map(str::to_owned), message: message.map(str::to_owned), ..Default::default() }, Some(PRO));
    assert!(attempt("failed", &crashed, Some(MAX), None).is_ok());
    assert_eq!(attempt("failed", &crashed, Some(PRO), None).unwrap_err(), "Claude Code is the agent that just failed.");
    assert_eq!(attempt("completed", &done, Some(MAX), Some("Now the tests.")).unwrap().prompt, "Now the tests.");
    assert_eq!(attempt("completed", &done, Some(PRO), Some("Now the tests.")).unwrap_err(), "Claude Code already runs this conversation: send it the message instead.");
}

// packages/mission-store/src/checkpoint.ts:108-113 and :168: a finished action's name is `.slice(0, 300)` and the
// reply kept with the checkpoint is cut at MAX_CHECKPOINT_SUMMARY_LENGTH, both in JavaScript's UTF-16 units, in which
// an emoji is two.
#[test]
fn a_checkpoint_cuts_action_names_and_the_reply_in_utf16_units_as_electron_does() {
    let events = vec![
        json!({"type": "tool.started", "sequence": 1, "payload": {"itemId": "t1", "toolKind": "command_execution", "name": "shell", "command": "\u{1F642}".repeat(400)}}),
        json!({"type": "tool.completed", "sequence": 2, "payload": {"itemId": "t1"}}),
        json!({"type": "message.delta", "sequence": 3, "payload": {"itemId": "m1", "text": "\u{1F642}".repeat(2_500), "final": true}}),
    ];
    let checkpoint = reconcile(&json!({"missionId": "m", "runId": "r"}), &events, false, "plan", 1, "2026-12-23T00:00:00.000Z");
    // "command_execution: shell: " is 26 units, so 274 are left for 137 emoji.
    assert_eq!(checkpoint["settledNames"], json!([format!("command_execution: shell: {}", "\u{1F642}".repeat(137))]));
    assert_eq!(checkpoint["assistantSummary"], json!("\u{1F642}".repeat(2_000)));
}
