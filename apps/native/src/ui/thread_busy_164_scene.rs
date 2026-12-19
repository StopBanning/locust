//! The same raw four-turn tape used by the Electron Job 164 reference.
//! Open it through the production ledger session, not through hand-built thread items.
use super::*;

const TAPES: [(&str, &str); 4] = [
    ("mission_j164_1", include_str!("../../tests/fixtures/job164/mission_j164_1.jsonl")),
    ("mission_j164_2", include_str!("../../tests/fixtures/job164/mission_j164_2.jsonl")),
    ("mission_j164_3", include_str!("../../tests/fixtures/job164/mission_j164_3.jsonl")),
    ("mission_j164_4", include_str!("../../tests/fixtures/job164/mission_j164_4.jsonl")),
];

pub(crate) fn dark(s: &mut State) {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "locust-job164-{}-{}",
        std::process::id(), SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
    ));
    std::fs::create_dir_all(&dir).expect("synthetic Job 164 ledger folder");
    for (id, tape) in TAPES {
        std::fs::write(dir.join(format!("{id}.jsonl")), tape).expect("synthetic Job 164 turn");
    }
    let mut ledger = ledger::Session::new(dir.clone(), TAPES[0].0.into()).with_headless_replay(
        chrono::DateTime::parse_from_rfc3339("2026-12-18T15:04:00.000Z").ok().map(|at| at.to_utc()),
        false,
    );
    let read = ledger.poll();
    let _ = std::fs::remove_dir_all(&dir);
    let snapshot = read.expect("read the Job 164 conversation through Session");
    assert_eq!(snapshot.turn_metas.len(), TAPES.len(), "the entire fixture chain is readable");
    let first = &snapshot.turn_metas[0];
    let list_row = ConversationRow {
        id: first.mission_id.clone(),
        title: first.prompt.clone(),
        teammate: "Codec".into(),
        started_by: "the person".into(),
        state: "completed".into(),
        updated: "2026-12-18T15:03:20.000Z".into(),
    };
    let conversation = Conversation {
        conversation_id: Some(first.mission_id.clone()),
        turns: Vec::new(),
    };
    crate::scenes::ledger_scene(s, false, false);
    super::seed_picture_agents(s);
    s.voice = crate::voice_panel::Panel::picture();
    s.recent.clear();
    s.recent.push(list_row);
    s.composer_mode = Some("ask".into());
    s.flight = None;
    s.own_turn = None;
    s.ledger_restored = true;
    s.conversations.insert(s.teammates[0].id.clone(), conversation.clone());
    let pane = s.ledger.as_mut().expect("ledger scene mounts a pane");
    pane.conversation = conversation;
    pane.items = snapshot.items.clone();
    pane.snapshot = snapshot;
}

pub(crate) fn light(s: &mut State) {
    dark(s);
    s.appearance = Some(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_job164_tape_replays_four_ordered_turns() {
        let mut state = State::default();
        dark(&mut state);
        let pane = state.ledger.as_ref().unwrap();
        assert_eq!(pane.snapshot.tip, TAPES[3].0);
        assert_eq!(
            pane.items.iter().filter_map(|item| match item {
                ledger::Item::User(words) => Some(words.as_str()), _ => None,
            }).collect::<Vec<_>>(),
            ["Read the release checklist.", "Check the workspace.", "Wait for the check to finish.", "What should I do next?"]
        );
        assert!(!pane.snapshot.running);
    }
}
