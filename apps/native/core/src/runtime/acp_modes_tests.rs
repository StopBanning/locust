//! The modes "Your own agent" offers and the one the person chose (round 32 piece 6, Colin's ask 50, 7 Dec 2026), kept
//! the way Settings keeps what an agent said (acp_capabilities): a file in the app's data folder, written whole.
use super::*;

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
    for (id, name) in [("plan", "Plan"), ("architect", "Plan first"), ("ask", "Ask"), ("read-only", "Read only")] {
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
fn a_choice_the_agent_stops_offering_is_forgotten() {
    let t = temp();
    let mut kept = AcpModesStore::new(&t.0);
    kept.remember("acp", &[mode("code", "Code"), mode("architect", "Plan first")]);
    assert!(kept.choose("acp", Some("architect")));
    kept.remember("acp", &[mode("code", "Code")]);
    assert_eq!(kept.chosen("acp"), None);
    assert!(kept.choose("acp", None), "back to the agent's own default");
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
