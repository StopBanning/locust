//! The message box while a turn works (Electron main 51dfe35d4, 30 Nov: "Composer: a running turn's placeholder is
//! 'Queue a message for <name>…'"). Colin: the old "Say what is next — it goes to <name> when this finishes…" wrapped
//! to two lines and was "way too much text". Expected words are Electron's, written out.
use super::*;

/// Ash's conversation on screen, its turn running, with or without a message waiting in the queue.
fn running(queued: bool) -> State {
    let mut s = State::default();
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_ash".into(), name: "Ash".into(), role: String::new(), runtime: Some("claude".into()),
            model: Some("opus".into()), account: None, busy: true, runs_in: "accept-edits".into(), folder: None },
        conversation: Conversation { conversation_id: Some("c_ash".into()), turns: vec![] },
        items: vec![], dir: std::path::PathBuf::new(), worker: None,
        snapshot: ledger::Snapshot { tip: "mission_queue_placeholder".into(), running: true, ..Default::default() },
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    pages::show(&mut s, pages::Page::Conversation);
    if queued {
        s.queue_rows.push(composer::QueuedRow {
            id: "q1".into(), key: "c_ash".into(), text: "Then the tests.".into(), origin: composer::Origin::Person,
            attachments: vec![], issue: None, restored: false, held: None, retry_at: None, tries: None,
        });
    }
    s
}

// case: Composer.tsx:1166 (main af9822642, 51dfe35d4) — a running turn's placeholder is 'Queue a message for <name>…'
#[test]
fn a_running_turn_s_box_says_queue_a_message_for_its_teammate() {
    let s = running(false);
    assert!(composer_running(&s), "the turn on screen is running");
    assert_eq!(composer_placeholder(&s), "Queue a message for Ash…");
    // Composer.tsx:1167: with a message already queued, the box still says how to change it.
    assert_eq!(composer_placeholder(&running(true)), "Edit the queued message to change it…");
}
