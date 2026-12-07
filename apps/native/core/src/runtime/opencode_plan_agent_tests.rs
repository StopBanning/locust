//! OpenCode's Plan is its own `plan` agent (round 32 piece 5, Colin's ask 50, 7 Dec 2026): OpenCode's server takes the
//! agent by name on the message (`prompt_async`'s `agent`, as OpenCode's SDK `SessionPromptData.body.agent`), and its
//! built-in agents are `build` and `plan`. Locust's read-only permissions stay the plan agent's own, so the agent's
//! defaults never widen what the run may do. Locust told it "PLAN FIRST" instead before.
use super::*;

#[test]
fn a_plan_turn_is_sent_to_opencodes_plan_agent() {
    let ran = run(&recorded(), Mode::Plan, None, |t, rt| {
        t.prompt = "Plan the retry change.".into();
        rt
    });
    let sent = ran.server.sent("/prompt_async").unwrap();
    assert_eq!(sent["agent"], json!("plan"), "{sent}");
    assert_eq!(sent["parts"], json!([{"type": "text", "text": "Plan the retry change."}]));
}

#[test]
fn no_other_mode_names_an_agent() {
    for mode in [Mode::Ask, Mode::AcceptEdits, Mode::Auto] {
        let ran = run(&recorded(), mode, None, |_, rt| rt);
        let sent = ran.server.sent("/prompt_async").unwrap();
        assert!(sent.get("agent").is_none(), "{mode:?}: {sent}");
    }
}

#[test]
fn the_plan_agent_keeps_the_read_only_permissions() {
    let ran = run(&recorded(), Mode::Plan, None, |_, rt| rt);
    let config: Value = serde_json::from_str(ran.server.spawned()["config"].as_str().unwrap()).unwrap();
    let plan = &config["agent"]["plan"]["permission"];
    for writes in ["edit", "write", "patch"] {
        assert_eq!(plan[writes], json!("deny"), "{config}");
    }
    assert_eq!(plan["bash"], json!("ask"), "{config}");
    assert_eq!(plan, &config["permission"], "the plan agent asks no less than the run: {config}");
}

#[test]
fn the_brief_tells_opencode_nothing_about_planning() {
    for mode in [Mode::Ask, Mode::Plan, Mode::AcceptEdits, Mode::Auto] {
        assert_eq!(crate::briefing::plan_section_for("opencode", mode), None, "{mode:?}");
    }
}

#[test]
fn the_plan_agent_is_given_what_the_run_is_given_after_its_config_was_written() {
    // A reference folder is added to the run's permissions after the mode's config is written (native.rs); the plan
    // agent must be able to read it too, so its copy is taken when the process is spawned.
    let mut c = Command::new("opencode");
    c.args(["serve", "--port", "0", "--hostname", "127.0.0.1"]);
    let written = crate::runtime::opencode_config::legacy_config(Mode::Plan, None);
    let referenced = crate::runtime::opencode_config::with_references(written, Mode::Plan, &["/work/reference"]);
    assert_ne!(referenced["agent"]["plan"]["permission"], referenced["permission"], "the stand-in needs a stale copy");
    c.env("OPENCODE_CONFIG_CONTENT", referenced.to_string());
    let rt = OpenCode::spawn(&mut c).unwrap();
    let sent = rt.command.get_envs().find(|(k, _)| *k == "OPENCODE_CONFIG_CONTENT").and_then(|(_, v)| v).unwrap();
    let config: Value = serde_json::from_str(sent.to_str().unwrap()).unwrap();
    assert_eq!(config["agent"]["plan"]["permission"], config["permission"], "{config}");
    assert_eq!(config["agent"]["plan"]["permission"]["external_directory"]["/work/reference/**"], json!("allow"), "{config}");
}
