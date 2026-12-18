//! Opening a conversation swaps the thread at once (App.tsx `openLedgerRow` / `onSelectTeammate`: React replaces the
//! thread's items in one render, with no transition). Rune fades every element it mounts or removes in an animated
//! change, so an opening that does not settle its commit drew the conversation left behind under the one opened, and
//! two model names over each other in the message box, for a fifth of a second (seen 18 Dec on exec 3cd29e85e).
use super::*;

fn listed(s: &mut State, id: &str, title: &str) -> ConversationRow {
    s.ledger_summaries.insert(
        id.into(),
        ledger::Summary {
            mission_id: id.into(),
            title: title.into(),
            runtime: "codex".into(),
            model: "gpt-5".into(),
            created_at: "2026-12-18T00:00:00Z".into(),
            updated: "2026-12-18T00:00:00Z".into(),
            ..Default::default()
        },
    );
    ConversationRow {
        id: id.into(),
        teammate: "Codex".into(),
        title: title.into(),
        started_by: "ledger".into(),
        state: "completed".into(),
        updated: "2026-12-18T00:00:00Z".into(),
    }
}

// case: App.tsx openLedgerRow — a listed conversation replaces the thread in one render
#[test]
fn opening_a_listed_conversation_lands_at_once() {
    let mut s = State::default();
    team_scene(&mut s);
    s.demo = false;
    let row = listed(&mut s, "mission-a", "First");
    let mut tx = Tx::default();
    open_recent(&mut s, row, &mut tx);
    assert!(tx.settles(), "opening a listed conversation must not fade the one left behind under it");
}

// case: App.tsx onSelectTeammate — a teammate's conversation replaces the screen in one render
#[test]
fn opening_a_teammates_conversation_lands_at_once() {
    let mut s = State::default();
    team_scene(&mut s);
    s.demo = false;
    let mut tx = Tx::default();
    select_teammate(&mut s, "codec", &mut tx);
    assert!(tx.settles(), "choosing a teammate must not fade the screen left behind under theirs");
}

// case: App.tsx followRouteOf — the mode menu of the conversation left behind does not stay open over the next one
#[test]
fn opening_a_listed_conversation_closes_the_mode_menu() {
    let mut s = State::default();
    team_scene(&mut s);
    s.demo = false;
    s.mode_menu = true;
    let row = listed(&mut s, "mission-b", "Second");
    open_recent(&mut s, row, &mut Tx::default());
    assert!(!s.mode_menu, "the mode menu stayed open over the conversation just opened");
}

// case: JumpToBottom.tsx — the way back down belongs to the thread it sits in, not to the one left behind
#[test]
fn opening_another_conversation_does_not_carry_the_way_back_down() {
    let mut s = State::default();
    team_scene(&mut s);
    s.demo = false;
    let first = listed(&mut s, "mission-c", "Scrolled up");
    open_recent(&mut s, first, &mut Tx::default());
    s.thread_away = true;
    let second = listed(&mut s, "mission-d", "Short");
    open_recent(&mut s, second, &mut Tx::default());
    assert!(!s.thread_away, "the jump-to-bottom button followed the person into a conversation they never scrolled");
}
