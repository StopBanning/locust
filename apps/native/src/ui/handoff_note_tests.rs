//! Colin's yes, 2026-12-02, docs/PLAN-port-not-trace-2026-11-29.md.
//! Only the clean/limit copy changes from Electron's HandoffDivider.tsx:95–107 at 3f8b2e0b2; Electron main has the same
//! copy since PR #66 (HandoffDivider.tsx:95-108 at 3dd0bca), including the limit with actions in doubt.
use super::*;

fn notes(reason: Option<&str>, carried: bool, unsettled: usize) -> Vec<String> {
    let mut s = State::default();
    s.demo = true;
    crate::scenes::carry_on_scene(&mut s);
    let pane = s.ledger.as_mut().expect("the conversation");
    let mut from = ledger::Metadata {
        mission_id: "mission_before_switch".into(),
        runtime: "codex".into(),
        model: "account-default".into(),
        ..Default::default()
    };
    from.checkpoint_unsettled.insert(1, unsettled);
    let mut to = from.clone();
    to.mission_id = "mission_carry_followup".into();
    to.runtime = "claude".into();
    to.checkpoint_epoch = Some(1);
    to.continues_reason = Some("route-switch".into());
    to.started_by_kind = carried.then_some("carry-on".into());
    to.carried_on_for = reason.map(str::to_owned);
    // Draw via the same stitched-item entry as a reopened conversation.
    pane.items = vec![ledger::Item::Handoff { from: Box::new(from), to: Box::new(to) }];
    pane.snapshot.items = pane.items.clone();

    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let words: Vec<_> = rt.elements().into_iter().filter(|el| !el.exiting).filter_map(|el| el.text).collect();
    assert_eq!(words.iter().filter(|word| *word == "Handed off").count(), 1, "{words:?}");
    words.into_iter().filter(|word| {
        word.contains("half-done") || word.contains("was in flight") || word.contains("hit its limit")
            || word.contains("failed") || word.contains("ran out of its plan") || word.contains("never reported back")
    }).collect()
}

// case: the divider says the plan ran out and where the work went
#[test]
fn the_thread_says_the_departing_agent_hit_its_limit_in_one_note() {
    for reason in [None, Some("plan")] {
        assert_eq!(notes(reason, true, 0), ["Codex hit its limit. Nothing left half-done."]);
    }
}

#[test]
fn the_thread_names_a_clean_handoff_without_implying_a_limit() {
    assert_eq!(notes(None, false, 0), ["Nothing left half-done."]);
}

// case: names a process crash on the card and seam, and asks the next agent to reconcile unfinished actions
#[test]
fn the_thread_keeps_the_reason_and_the_exact_unfinished_action_note() {
    let pending = "1 action had started and never reported back. Claude Code was told to check it before building on it.";
    // HandoffDivider.tsx:100 on main (3dd0bca, PR #66): a limit with actions in doubt says who hit it, then the count.
    assert_eq!(notes(Some("plan"), true, 1), [
        "Codex hit its limit.",
        pending,
    ]);
    assert_eq!(notes(Some("process"), true, 1), [
        "Codex’s process failed, so Locust carried the work on with Claude Code.",
        pending,
    ]);
    assert_eq!(notes(Some("provider"), true, 0), [
        "Codex’s provider failed before it did anything, so Locust carried the work on with Claude Code.",
        "Nothing left half-done.",
    ]);
}

// case: Thread.tsx:1737,1813 — a turn with a recorded runtime switch has a seam before its words.
#[test]
fn a_runtime_switch_from_turn_metadata_draws_one_seam_before_the_next_prompt() {
    let mut s = State::default();
    s.demo = true;
    let recorded = |id: &str, runtime: &str| ledger::Metadata {
        mission_id: id.into(),
        runtime: runtime.into(),
        model: "account-default".into(),
        ..Default::default()
    };
    let first = recorded("before", "codex");
    let mut second = recorded("after", "claude");
    second.continues_reason = Some("route-switch".into());
    let items = vec![
        ledger::Item::User("Read the README.".into()),
        ledger::Item::Assistant { item_id: "first-answer".into(), text: "I read it.".into(), r#final: true },
        ledger::Item::User("Check the tests too.".into()),
    ];
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "wren".into(), name: "Wren".into(), role: "Code".into(), runtime: None,
            model: None, account: None, busy: false, runs_in: "ask".into(), folder: None },
        conversation: Conversation { conversation_id: Some("before".into()), turns: vec![] },
        items: items.clone(), dir: Default::default(), worker: None, due: 0.0, loading: false,
        after_tip: None, after_tip_deadline: None, backoff: 0.0,
        snapshot: ledger::Snapshot { turn_metas: vec![first, second], tip: "after".into(), ..Default::default() },
    });
    let mut rt = rune::Runtime::new(s, |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Wren", &Palette::new(true), s),
        (820.0, 600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    let elements = rt.elements();
    let seams: Vec<_> = elements.iter().filter(|el| el.label.as_deref() == Some("Handed off from Codex to Claude Code")).collect();
    assert_eq!(seams.len(), 1, "the recorded switch has exactly one divider");
    let next = elements.iter().find(|el| el.text.as_deref() == Some("Check the tests too.")).expect("the next prompt");
    assert!(seams[0].rect[1] < next.rect[1], "the handoff precedes the turn it explains");
}

fn claude_limit_note(model: &str, reason: &str, unsettled: usize) -> Vec<String> {
    let mut s = State::default();
    crate::scenes::carry_on_scene(&mut s);
    let pane = s.ledger.as_mut().expect("mounted conversation");
    let mut from = ledger::Metadata {
        mission_id: "opus_before_switch".into(),
        runtime: "claude".into(),
        model: model.into(),
        ..Default::default()
    };
    from.checkpoint_unsettled.insert(1, unsettled);
    let to = ledger::Metadata {
        mission_id: "codex_after_switch".into(),
        runtime: "codex".into(),
        model: "account-default".into(),
        checkpoint_epoch: Some(1),
        continues_reason: Some("route-switch".into()),
        started_by_kind: Some("carry-on".into()),
        carried_on_for: Some(reason.into()),
        ..Default::default()
    };
    pane.items = vec![ledger::Item::Handoff { from: Box::new(from), to: Box::new(to) }];
    pane.snapshot.items = pane.items.clone();
    let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter()
        .filter(|el| !el.exiting && el.path.contains("/handoff-body/"))
        .filter_map(|el| el.text)
        .filter(|word| word.contains("half-done") || word.contains("hit its limit") || word.contains("failed") || word.contains("never reported back"))
        .collect()
}

/// Colin's chosen words for a real Opus limit (Ask 15). HandoffDivider.tsx:71
/// already resolves the departed model; :95–107 has the longer pinned copy.
#[test]
fn the_thread_names_opus_once_when_its_limit_leaves_nothing_half_done() {
    for model in ["opus", "claude-opus-4-6"] {
        assert_eq!(claude_limit_note(model, "plan", 0), ["Opus hit its limit. Nothing left half-done."], "{model}");
    }
}

#[test]
fn an_opus_limit_keeps_the_count_when_an_action_was_left_in_doubt() {
    assert_eq!(claude_limit_note("opus", "plan", 1), [
        "Opus hit its limit.",
        "1 action had started and never reported back. Codex was told to check it before building on it.",
    ]);
}

#[test]
fn other_models_and_error_causes_keep_the_runtimes_words() {
    assert_eq!(claude_limit_note("sonnet", "plan", 0), ["Claude Code hit its limit. Nothing left half-done."]);
    assert_eq!(claude_limit_note("opus", "process", 0), [
        "Claude Code’s process failed, so Locust carried the work on with Codex.",
        "Nothing left half-done.",
    ]);
}
