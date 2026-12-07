//! OpenCode 2 runs Locust's own `locust` agent over ACP (`session/set_config_option` mode = locust), never OpenCode's
//! `plan` agent, so its Plan turn is still told to plan, last (round 32 piece 5, Colin's ask 50, 7 Dec 2026). Only
//! OpenCode 1's server, which takes the agent on the message, plans in OpenCode's own plan agent.
use super::*;

#[test]
fn an_opencode_2_plan_turn_runs_locusts_agent_and_is_still_told_to_plan_last() {
    let t = Scratch::new("plan");
    let store = make_store(&t.0);
    let work = t.0.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let _guard = native::hooks::install(
        store.clone(),
        Some((
            "python3".into(),
            vec![fixture("m4-opencode-acp.py").to_string_lossy().into_owned(), "logged".into(), "acp".into()],
        )),
    );
    let started = native::send(NativeSend {
        teammate: opencode_teammate(&work, "plan"),
        conversation: None,
        prompt: "Plan the retry change.".into(),
        model: Some("opencode/zen-free".into()),
        effort: None,
    })
    .unwrap();
    wait_for_turn_end(&started.conversation_id);
    let sent = read_acp_log(&work);
    let modes: Vec<&Value> =
        sent.iter().filter(|m| m["method"] == "session/set_config_option" && m["params"]["configId"] == "mode").map(|m| &m["params"]["value"]).collect();
    assert_eq!(modes, vec![&json!("locust")], "{sent:?}");
    let prompt = sent.iter().find(|m| m["method"] == "session/prompt").expect("session/prompt sent");
    let told = prompt["params"]["prompt"][0]["text"].as_str().unwrap_or_else(|| panic!("{prompt}"));
    assert!(told.contains("Plan the retry change."), "{told}");
    assert!(told.ends_with(&crate::briefing::plan_section()), "{told}");
}
