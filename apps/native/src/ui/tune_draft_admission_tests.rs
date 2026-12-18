//! a-comparison-keeps-each-columns-instructions.test.ts:97 (Electron 3f8b2e0b2): "drafts only from an owned finished
//! conversation on the teammate's own route and effort". Electron's draft handler (index.ts:5597-5607) asks for the two
//! alternatives only when the turn's ledger holds a finished run, the conversation is the teammate's own
//! (`missionOwners`), and the turn ran on the teammate's saved runtime, model and account; the card still opens, with
//! the refusal's words in place of the drafts (App.tsx:4936-4943). Expected words are Electron's, written out.
use super::*;
use serde_json::json;

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const TIP: &str = "m_tune_admission";

/// Wren's finished conversation on screen. Wren is saved on Gemini (a runtime the native engine refuses by name, so
/// a draft that is asked for never starts a process); `ran` is the turn's own metadata, `owner` the conversation's
/// recorded teammate, `finished` whether its ledger holds a run's end, `account` the one Wren's saved route names.
fn wren(ran: serde_json::Value, owner: &str, finished: bool, account: Option<&str>) -> (Temp, State) {
    let dir = Temp(std::env::temp_dir().join(format!("tune-admission-{}", locust_core::invariants::unique_nanos())));
    let store = locust_core::store::Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    let ledger = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger).unwrap();
    let mut meta = json!({"missionId": TIP, "prompt": "Explain the cause.", "createdAt": "2026-10-20T12:00:00Z"});
    for (k, v) in ran.as_object().unwrap() {
        meta[k] = v.clone();
    }
    let mut rows = vec![
        json!({"schemaVersion": 27, "recordType": "mission.created", "metadata": meta}),
        json!({"schemaVersion": 27, "recordType": "mission.event", "event": {"sequence": 1, "occurredAt": "2026-10-20T12:00:01Z", "type": "run.started", "payload": {}}}),
    ];
    if finished {
        rows.push(json!({"schemaVersion": 27, "recordType": "mission.event", "event": {"sequence": 2, "occurredAt": "2026-10-20T12:00:02Z", "type": "run.completed", "payload": {}}}));
    }
    std::fs::write(ledger.join(format!("{TIP}.jsonl")), rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    let mut route = json!({"runtime": "gemini", "model": "gemini-3.8-flash", "mode": "ask"});
    if let Some(account) = account {
        route["account"] = json!(account);
    }
    let team = json!({"schemaVersion": 1, "teammates": [
        {"teammateId": "tm_wren", "name": "Wren", "role": "Custom", "instructions": "Be concise.", "route": route},
        {"teammateId": "tm_ash", "name": "Ash", "role": "Custom", "instructions": "", "route": {"runtime": "gemini", "model": "gemini-3.8-flash", "mode": "ask"}},
    ], "missionOwners": {TIP: owner}, "settings": {}});
    store.save_json("teammates.json", &team).unwrap();
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s.teammates.push(Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Custom".into(),
        runtime: Some("gemini".into()), model: Some("gemini-3.8-flash".into()), account: None, busy: false, runs_in: "ask".into(), folder: None });
    s.selected = 0;
    s.conversations.insert("tm_wren".into(), Conversation { conversation_id: Some(TIP.into()), turns: vec![] });
    s.status_tone = StatusTone::Green;
    s.data = Some(store);
    (dir, s)
}

fn its_own() -> serde_json::Value {
    json!({"runtime": "gemini", "model": "gemini-3.8-flash", "resolvedRouteId": "gemini"})
}

/// The card opened with nothing asked for, and what it says in place of the drafts.
fn refused(s: &mut State) -> String {
    open_from_composer(s);
    let card = s.tune_card.as_ref().expect("the tune card opens, as Electron's does before its draft is answered");
    assert!(!card.drafting, "no draft was asked for");
    assert!(card.draft_mission_id.is_none(), "no side turn was started");
    assert_eq!(card.work_inst.text, "Be concise.", "the drafts stay copies of Current");
    card.draft_note.clone().unwrap_or_default()
}

// case: drafts only from an owned finished conversation on the teammate’s own route and effort
#[test]
fn drafts_only_from_an_owned_finished_conversation_on_the_teammates_own_route_and_effort() {
    // index.ts:5601: a turn whose ledger holds no run.completed, run.failed or run.cancelled.
    let (_dir, mut s) = wren(its_own(), "tm_wren", false, None);
    assert_eq!(refused(&mut s), "Finish a turn in this conversation first. Nothing was started.");

    // index.ts:5602-5604: the conversation is another teammate's.
    let (_dir, mut s) = wren(its_own(), "tm_ash", true, None);
    assert_eq!(refused(&mut s), "Open a teammate’s conversation first. Nothing was started.");

    // index.ts:5605: the turn ran on another model, runtime or account than the teammate's saved route.
    const ANOTHER: &str = "This conversation uses another model or account. Drafts were not requested; you can write the two alternatives yourself.";
    let (_dir, mut s) = wren(json!({"runtime": "gemini", "model": "gemini-3.1-pro", "resolvedRouteId": "gemini"}), "tm_wren", true, None);
    assert_eq!(refused(&mut s), ANOTHER);
    let (_dir, mut s) = wren(json!({"runtime": "codex", "model": "gemini-3.8-flash", "resolvedRouteId": "codex"}), "tm_wren", true, None);
    assert_eq!(refused(&mut s), ANOTHER);
    // Wren's route names an account; the turn ran on the agent's own sign-in.
    let (_dir, mut s) = wren(its_own(), "tm_wren", true, Some("account_work"));
    assert_eq!(refused(&mut s), ANOTHER);
}
