//! The leave-out strip above the box ("It carries ..." and its Leave out buttons) is for a reply that would go to
//! ANOTHER runtime than the last turn's. Electron (App.tsx `continuationNote`, shared/route-at-start.ts:87-99) reads
//! the next reply's runtime as the composer does: a pick made here, else the conversation's own last route; and it
//! shows nothing while the conversation's run is active (`!liveRunIsActive`).
//! Colin, 10 Dec (ask 67): after Codex ran out and the turn was carried on with Claude, the strip stayed up under the
//! running Claude turn, because the carry-on removes the pick and the strip read Codec's own runtime (codex).
use super::*;

fn omit_buttons(s: State) -> usize {
    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("handoff-omit-"))).count()
}

fn scene() -> State {
    let mut s = State::default();
    crate::scenes::reviews_handed_scene(&mut s);
    s
}

fn set_tip_runtime(s: &mut State, runtime: &str) {
    let pane = s.ledger.as_mut().expect("the scene opens a conversation");
    pane.snapshot.turn_metas.last_mut().expect("a turn").runtime = runtime.into();
}

// case: the strip shows for a reply picked on another runtime, and never while the turn runs
#[test]
fn the_strip_is_for_a_picked_runtime_and_never_while_the_turn_runs() {
    assert!(omit_buttons(scene()) > 0, "the scene's reply crosses runtimes");
    let mut running = scene();
    running.ledger.as_mut().unwrap().snapshot.running = true;
    assert_eq!(omit_buttons(running), 0, "a running turn has no reply to carry yet");
}

/// The conversation after a carry-on: no pick (carry_on_account removes it), Codec is codex by its own settings, and
/// the last turn ran on Claude.
fn carried() -> State {
    let mut s = scene();
    s.picks.clear();
    s.page_picks.clear();
    set_tip_runtime(&mut s, "claude");
    for teammate in s.teammates.iter_mut() {
        teammate.runtime = Some("codex".into());
    }
    s
}

// case: after a carry-on (no pick), the next reply stays on the conversation's own runtime: no strip
#[test]
fn after_a_carry_on_the_next_reply_stays_on_the_turns_runtime() {
    assert_eq!(omit_buttons(carried()), 0, "the carried-on turn's runtime is where the next reply goes");
    // Picking Codex again for the reply is a crossing: the strip says what it would carry.
    let mut picked = carried();
    let header = picked.ledger.as_ref().unwrap().header.id.clone();
    picked.picks.insert(header, TurnPick { runtime: Some("codex".into()), model: "gpt-6.2-sol".into(), effort: None, account: None });
    assert!(omit_buttons(picked) > 0, "a reply picked back on Codex carries the Claude turn");
}
