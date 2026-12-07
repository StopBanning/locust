//! An OpenCode Plan turn through the engine (round 32 piece 5, Colin's ask 50, 7 Dec 2026): its message goes to
//! OpenCode's own `plan` agent (`prompt_async`'s `agent`, as OpenCode's SDK `SessionPromptData.body.agent`), and its
//! brief is no longer told to plan. It is still told it has no shell, as every read-only OpenCode run is (A2.20).
use super::*;

fn opencode_turn(t: &Temp, mode: &str) -> Value {
    *crate::invariants::lock(&hooks::STATE) = (Some(t.store()), opencode_hook("success"));
    let mut mine = opencode_job(t, "Plan the retry change.");
    mine.teammate.runs_in = mode.into();
    mine.model = Some("opencode/muse-spark-1.3-contributor-free".into());
    let started = send(mine).unwrap();
    finished(&started.conversation_id);
    let asked = sent_log(t, "opencode-requests.jsonl");
    asked.iter().rev().find(|r| r["path"] == "prompt_async").unwrap()["body"].clone()
}

#[test]
fn an_opencode_plan_turn_goes_to_its_plan_agent_untold_to_plan() {
    let t = Temp::new();
    let _hook = hooks::install(t.store(), opencode_hook("success"));
    let body = opencode_turn(&t, "plan");
    assert_eq!(body["agent"], "plan", "{body}");
    let told = body["parts"][0]["text"].as_str().unwrap();
    assert!(told.contains("Plan the retry change."), "{told}");
    assert!(!told.contains("PLAN FIRST"), "{told}");
    assert!(told.contains(&crate::briefing::opencode_read_only_section()), "{told}");
}

#[test]
fn ask_and_accept_edits_opencode_turns_name_no_agent() {
    let t = Temp::new();
    let _hook = hooks::install(t.store(), opencode_hook("success"));
    for mode in ["ask", "accept-edits"] {
        let body = opencode_turn(&t, mode);
        assert!(body.get("agent").is_none(), "{mode}: {body}");
    }
}
