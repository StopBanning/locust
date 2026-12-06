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
