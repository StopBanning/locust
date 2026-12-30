//! The modes "Your own agent" offers and the one the person chose (round 32 piece 6, Colin's ask 50, 7 Dec 2026), kept
//! the way Settings keeps what an agent said (acp_capabilities): a file in the app's data folder, written whole.
use super::*;
use std::path::PathBuf;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn temp() -> Temp {
    let dir = std::env::temp_dir().join(format!("locust-acp-modes-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(&dir).unwrap();
    Temp(dir)
}
fn mode(id: &str, name: &str) -> AgentMode {
    AgentMode { id: id.into(), name: name.into(), description: None }
}

#[test]
fn a_planning_or_asking_mode_reads_only_and_one_that_acts_does_not() {
    for (id, name) in [
        ("plan", "Plan"),
        ("architect", "Plan first"),
        ("ask", "Ask"),
        ("read-only", "Read only"),
        ("plan", "Architect"),
        ("read-only", "Inspect"),
    ] {
        assert!(reads_only(&mode(id, name)), "{id}");
    }
    for (id, name) in [("code", "Code"), ("default", "Always ask permission"), ("bypassPermissions", "Bypass permissions"), ("orchestrator", "Orchestrator")] {
        assert!(!reads_only(&mode(id, name)), "{id}");
    }
}

#[test]
fn what_the_agent_offered_and_the_persons_choice_survive_a_restart() {
    let t = temp();
    let mut kept = AcpModesStore::new(&t.0);
    kept.remember("acp", &[mode("code", "Code"), mode("architect", "Plan first")]);
    assert!(kept.choose("acp", Some("architect")));
    assert!(!kept.choose("acp", Some("orchestrator")), "never offered");
    let mut again = AcpModesStore::new(&t.0);
    again.load();
    assert_eq!(again.offered_by("acp"), [mode("code", "Code"), mode("architect", "Plan first")]);
    assert_eq!(again.chosen("acp").as_deref(), Some("architect"));
}

#[test]
fn a_choice_the_agent_stops_offering_is_held_until_a_deliberate_replacement() {
    let t = temp();
    let mut kept = AcpModesStore::new(&t.0);
    kept.remember("acp", &[mode("code", "Code"), mode("architect", "Plan first")]);
    assert!(kept.choose("acp", Some("architect")));
    kept.remember("acp", &[mode("code", "Code")]);
    // Revised requirement: a vanished planning choice must never be
    // interpreted as consent to the agent's writing default.
    assert_eq!(kept.chosen("acp").as_deref(), Some("architect"));
    assert!(!kept.choose("acp", None), "choose one of the modes the agent offers now");
    kept.remember("acp", &[]);
    assert!(kept.choose("acp", None), "back to the agent's own default only when none are offered");
    assert_eq!(kept.chosen("acp"), None);
}

#[test]
fn the_menu_offers_the_agents_modes_in_its_own_words_with_the_read_only_lock() {
    let menu = crate::mode_facts::own_modes_from(&[mode("code", "Code"), mode("architect", "Plan first")]);
    assert_eq!(
        menu,
        [
            crate::mode_facts::OwnMode { id: "code".into(), label: "Code".into(), description: None, read_only: false },
            crate::mode_facts::OwnMode { id: "architect".into(), label: "Plan first".into(), description: None, read_only: true },
        ]
    );
    // An agent that offered nothing keeps Approve each.
    assert!(crate::mode_facts::own_modes_from(&[]).is_empty());
    assert_eq!(crate::mode_facts::modes_for("acp", None), ["approve-each"]);
}

#[test]
fn the_windows_pick_reaches_an_engine_that_loaded_the_menu_before_the_pick() {
    let t = temp();
    let offered = [mode("code", "Code"), mode("architect", "Plan first")];
    let mut engine = AcpModesStore::new(&t.0);
    engine.remember("acp", &offered);
    let mut window = AcpModesStore::new(&t.0);
    window.load();
    assert!(window.choose("acp", Some("architect")));
    assert_eq!(engine.chosen("acp").as_deref(), Some("architect"));
    // The engine can learn modes from a session started before the choice was made.
    engine.remember("acp", &offered);
    assert_eq!(window.chosen("acp").as_deref(), Some("architect"));
    let mut reopened = AcpModesStore::new(&t.0);
    reopened.load();
    assert_eq!(reopened.chosen("acp").as_deref(), Some("architect"));
}

#[test]
fn the_windows_loaded_menu_keeps_modes_the_engine_learned_later() {
    let t = temp();
    let old = [mode("code", "Code"), mode("architect", "Plan first")];
    let new = [mode("code", "Code"), mode("architect", "Plan first"), mode("ask", "Ask")];
    let mut engine = AcpModesStore::new(&t.0);
    engine.remember("acp", &old);
    let mut window = AcpModesStore::new(&t.0);
    window.load();
    engine.remember("acp", &new);
    assert_eq!(window.offered_by("acp"), new);
    assert!(window.choose("acp", Some("ask")));
    let mut reopened = AcpModesStore::new(&t.0);
    reopened.load();
    assert_eq!(reopened.offered_by("acp"), new);
    assert_eq!(reopened.chosen("acp").as_deref(), Some("ask"));
}

// The actual public menu entry points and engine-side launch read use the
// same on-disk state, not the test-only thread-local store.
#[test]
fn an_engine_process_reads_the_mode_chosen_from_a_window_process() {
    let t = temp();
    let mut kept = AcpModesStore::new(&t.0);
    let offered = [mode("code", "Code"), mode("architect", "Plan first")];
    kept.remember("acp", &offered);
    let exe = std::env::current_exe().unwrap();
    let mut child = std::process::Command::new(exe)
        .args(["--exact", "runtime::acp_modes::acp_modes_tests::acp_mode_reader_child", "--nocapture"])
        .env("LOCUST_NATIVE_DATA", &t.0)
        .env("LOCUST_JOB199_MODE_CHILD", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::inherit())
        .spawn().unwrap();
    use std::io::{BufRead, Write};
    let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
    loop {
        let mut line = String::new();
        assert_ne!(output.read_line(&mut line).unwrap(), 0, "child before ready");
        // With one test thread the harness prints "test <name> ... " first, on this same line.
        if line.trim_end().ends_with("MODE-READER-READY") { break; }
    }
    // Production's menu operation writes a new choice while the engine's
    // first-loaded copy would have remembered no selection.
    assert!(kept.choose("acp", Some("architect")));
    child.stdin.take().unwrap().write_all(b"go\n").unwrap();
    let status = child.wait().unwrap();
    assert!(status.success(), "mode reader: {status}");
}

#[test]
fn acp_mode_reader_child() {
    if std::env::var_os("LOCUST_JOB199_MODE_CHILD").is_none() { return; }
    assert_eq!(chosen_for("acp"), None);
    assert_eq!(offered_for("acp").len(), 2);
    println!("MODE-READER-READY");
    use std::io::Write;
    std::io::stdout().flush().unwrap();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "go");
    assert_eq!(chosen_for("acp").as_deref(), Some("architect"));
    assert_eq!(chosen_for_launch("acp").unwrap().as_deref(), Some("architect"));
    remember_offered("acp", &[mode("code", "Code"), mode("architect", "Plan first")]);
    assert_eq!(chosen_for("acp").as_deref(), Some("architect"));
}

#[test]
fn a_bad_mode_index_is_not_replaced_or_used_as_the_agents_default() {
    let t = temp();
    let mut kept = AcpModesStore::new(&t.0);
    let path = t.0.join(FILE_NAME);
    std::fs::write(&path, "broken").unwrap();
    let error = kept.snapshot("acp").unwrap_err();
    assert!(!error.is_empty());
    assert!(!kept.choose("acp", None));
    kept.remember("acp", &[mode("code", "Code")]);
    assert_eq!(std::fs::read_to_string(path).unwrap(), "broken");
    OWN.with_borrow_mut(|own| *own = Some(AcpModesStore::new(&t.0)));
    let launch = chosen_for_launch("acp");
    let checked = checked_choice_for_launch("acp");
    OWN.with_borrow_mut(|own| *own = None);
    assert!(launch.is_err(), "{launch:?}");
    assert!(checked.is_err(), "{checked:?}");
}

#[test]
fn a_mode_pick_cannot_write_through_another_processs_mutation_gate() {
    let t = temp();
    let mut kept = AcpModesStore::new(&t.0);
    kept.remember("acp", &[mode("code", "Code"), mode("architect", "Plan first")]);
    let gate = crate::shared_write::lock(&kept.store, FILE_NAME).unwrap();
    // Independent descriptors exercise the same OS gate (not a process mutex).
    assert!(!kept.choose("acp", Some("architect")));
    assert_eq!(kept.chosen("acp"), None);
    // The read above completed with the gate held, so menu reads never wait on it.
    drop(gate);
    assert!(kept.choose("acp", Some("architect")));
    assert_eq!(kept.chosen("acp").as_deref(), Some("architect"));
}

#[test]
fn job258_f2003_withdrawn_explicit_mode_never_launches_the_default() {
    own_store_for_this_thread();
    remember_offered("acp", &[mode("code", "Code"), mode("architect", "Plan first")]);
    assert!(choose_for("acp", Some("architect")));
    assert_eq!(chosen_for_launch("acp").unwrap().as_deref(), Some("architect"));
    remember_offered("acp", &[mode("code", "Code")]);
    assert!(chosen_for_launch("acp").is_err(), "an absent choice is not the agent's writing default");
    assert_eq!(chosen_for("acp").as_deref(), Some("architect"));
    remember_offered("acp", &[]);
    assert!(chosen_for_launch("acp").is_err(), "a second observation of an empty list cannot clear the choice");
    assert!(choose_for("acp", None), "an explicit default choice with no offered modes");
    assert_eq!(chosen_for_launch("acp"), Ok(None));
    remember_offered("acp", &[mode("code", "Code"), mode("architect", "Plan first")]);
    assert!(choose_for("acp", Some("architect")));
    remember_offered("acp", &[mode("code", "Code")]);
    assert!(chosen_for_launch("acp").is_err());
    assert!(choose_for("acp", Some("code")), "the person deliberately chooses an offered mode");
    assert_eq!(chosen_for_launch("acp").unwrap().as_deref(), Some("code"));
}

#[test]
fn job258_f2003_same_id_can_never_change_a_saved_planning_choice_to_writing() {
    own_store_for_this_thread();
    remember_offered("acp", &[mode("architect", "Plan first")]);
    assert!(choose_for("acp", Some("architect")));
    assert_eq!(chosen_for_launch("acp").unwrap().as_deref(), Some("architect"));
    remember_offered("acp", &[mode("architect", "Write files")]);
    assert!(chosen_for_launch("acp").is_err(), "the ID matches but the person's read-only choice does not");
    assert_eq!(chosen_for("acp").as_deref(), Some("architect"));
    remember_offered("acp", &[mode("architect", "Write files")]);
    assert!(chosen_for_launch("acp").is_err(), "a second receipt cannot turn the held choice into consent");
    assert!(choose_for("acp", Some("architect")), "only a deliberate new choice of the writing mode");
    assert_eq!(chosen_for_launch("acp").unwrap().as_deref(), Some("architect"));
}

#[test]
fn job258_f2003_legacy_choice_keeps_its_old_classification_before_an_offer_replaces_it() {
    let t = temp();
    let mut kept = AcpModesStore::new(&t.0);
    let old = mode("architect", "Plan first");
    // The previous schema had a chosen ID but no separate classification.
    kept.store.save_json(FILE_NAME, &json!({
        "schemaVersion": 1, "agents": {"acp": {"offered": [mode_json(&old)], "chosen": "architect"}}
    })).unwrap();
    kept.remember("acp", &[mode("architect", "Write files")]);
    let again = AcpModesStore::new(&t.0);
    let (offered, chosen) = again.checked_snapshot("acp").unwrap();
    assert_eq!(choice_problem(&offered, chosen.as_ref()), Some(CHANGED_MODE));
    assert_eq!(chosen.unwrap().read_only, true);
}

#[test]
fn job258_f2003_an_old_planning_menu_row_cannot_pick_new_writing_semantics() {
    own_store_for_this_thread();
    remember_offered("acp", &[mode("architect", "Plan first")]);
    assert!(choose_offered_mode("acp", "architect", true));
    remember_offered("acp", &[mode("architect", "Write files")]);
    assert!(!choose_offered_mode("acp", "architect", true), "stale planning row");
    assert!(chosen_for_launch("acp").is_err());
    assert!(choose_offered_mode("acp", "architect", false), "actual writing row only");
    assert_eq!(checked_choice_for_launch("acp").unwrap().unwrap().read_only, false);
}
