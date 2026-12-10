//! Drive the sidebar's real open, keeping the target, header and teammate selection together.
use super::*;

struct Profile(std::path::PathBuf);

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn teammate(id: &str, name: &str) -> Teammate {
    Teammate {
        id: id.into(), name: name.into(), role: "Code & Migrations".into(),
        runtime: Some("codex".into()), model: Some("account-default".into()), account: None,
        busy: false, runs_in: "ask".into(), folder: None,
    }
}

fn window(owners: serde_json::Value) -> (Profile, native::hooks::Guard, State) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("locust-shown-owner-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let electron = dir.join("electron");
    std::fs::create_dir_all(electron.join("mission-ledger")).unwrap();
    std::fs::write(electron.join("teammates.json"), serde_json::to_vec(&serde_json::json!({
        "missionOwners": owners
    })).unwrap()).unwrap();
    let store = store::Store::new(dir.join("native"), electron).unwrap();
    let hook = native::hooks::install(store.clone(), None);
    let mut s = State::default();
    s.teammates = vec![teammate("tm_wren", "Wren"), teammate("tm_booty", "Booty")];
    s.data = Some(store);
    s.route_can_run = true;
    s.selected = 0;
    (Profile(dir), hook, s)
}

fn open(s: &mut State, mission: &str) {
    let date = "2026-12-10T01:00:00Z";
    s.ledger_summaries.insert(mission.into(), ledger::Summary {
        mission_id: mission.into(), title: "Prove the target".into(), runtime: "codex".into(),
        model: "account-default".into(), created_at: date.into(), updated: date.into(),
        ..Default::default()
    });
    s.recent.push(ConversationRow {
        id: mission.into(), teammate: "Codex".into(), title: "Prove the target".into(),
        started_by: "ledger".into(), state: "completed".into(), updated: date.into(),
    });
    let row = recent_as_missions(s).into_iter().find(|r| r.mission_id == mission).expect("listed row");
    open_sidebar_mission(s, &row, &mut Tx::default());
}

fn assert_owner(s: &State, mission: &str, owner: Option<(&str, &str)>) {
    let (header, conversation) = selected_conversation(s).expect("sidebar opened the thread");
    let target = composer_target(s).expect("the composer addresses the shown thread");
    assert_eq!(target.conversation_id(), Some(mission));
    assert_eq!(conversation.conversation_id.as_deref(), Some(mission));
    assert_eq!(header.id, target.teammate.id, "header and composer must use one owner");
    let selected = s.teammates.get(s.selected).map(|mate| mate.id.as_str());
    assert_eq!(selected, owner.map(|(id, _)| id), "the teammate selection must follow the opened conversation");
    match owner {
        Some((id, name)) => {
            assert_eq!(target.teammate.id, id, "the opened run's actual owner is the composer target");
            assert_eq!(thread_view::header_name(s, header), name);
            assert_eq!(composer_placeholder(s), format!("Message {name}…"));
        }
        None => {
            assert_eq!(target.teammate.id, LEDGER_TARGET, "no teammate owns the target");
            assert_eq!(thread_view::header_name(s, header), "Prove the target");
            assert_eq!(composer_placeholder(s), "Write a message…");
        }
    }
}

fn running(s: &mut State, mission: &str, owner: usize) {
    let mate = s.teammates[owner].clone();
    s.flight = Some(Flight { teammate_id: mate.id.clone(), conversation_id: Some(mission.into()),
        header: Some(mate), after_tip: None, message: None });
}

// Electron status.test.ts:955–960; status.ts:1077–1099; App.tsx:7631–7637.
// case: follows the mission's owner, so the header and the composer agree
#[test]
fn opening_a_recorded_conversation_moves_header_composer_and_team_selection_together() {
    let (_profile, _hook, mut s) = window(serde_json::json!({"mission_booty":"tm_booty"}));
    open(&mut s, "mission_booty");
    assert_owner(&s, "mission_booty", Some(("tm_booty", "Booty")));
}

// Electron status.test.ts:962–971; App.tsx:7631–7637.
// case: prefers the run's own owner, which is what the header uses
#[test]
fn a_named_flight_owns_only_its_thread_and_beats_the_owner_file() {
    let (_profile, _hook, mut s) = window(serde_json::json!({
        "mission_conflict":"tm_wren", "mission_booty":"tm_booty"
    }));
    running(&mut s, "mission_unrecorded", 1);
    open(&mut s, "mission_unrecorded");
    assert_owner(&s, "mission_unrecorded", Some(("tm_booty", "Booty")));
    running(&mut s, "mission_conflict", 1);
    open(&mut s, "mission_conflict");
    assert_owner(&s, "mission_conflict", Some(("tm_booty", "Booty")));
    running(&mut s, "mission_somewhere_else", 0);
    open(&mut s, "mission_booty");
    assert_owner(&s, "mission_booty", Some(("tm_booty", "Booty")));
}

// Electron status.test.ts:973–979; status.ts:1093–1099.
// case: addresses nobody for a conversation nobody owns (0.551)
#[test]
fn opening_an_unowned_conversation_clears_a_previous_teammate_but_keeps_the_conversation() {
    let (_profile, _hook, mut s) = window(serde_json::json!({"mission_wren":"tm_wren"}));
    open(&mut s, "mission_wren");
    assert_owner(&s, "mission_wren", Some(("tm_wren", "Wren")));
    open(&mut s, "mission_nobody");
    assert_owner(&s, "mission_nobody", None);
    open(&mut s, "mission_still_nobody");
    assert_owner(&s, "mission_still_nobody", None);
}
