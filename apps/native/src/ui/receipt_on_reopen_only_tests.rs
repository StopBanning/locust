//! The durable receipt, card or quiet "Details", closes only a conversation opened from its record, as Electron's
//! (Thread.tsx draws `ReceiptCard` only for `restoredMission`, which App.tsx passes only while `liveRun.restored`; any
//! update for the run turns `restored` off). A turn that finishes in front of the person closes with nothing more until
//! the conversation is opened again (Big Brother's review of 28 Nov, finding 1).
use super::*;
use locust_core::ledger::{Item, Snapshot};

fn meta() -> ledger::Metadata {
    ledger::Metadata {
        mission_id: "mission_r1".into(),
        prompt: "A quick check".into(),
        runtime: "claude".into(),
        model: "opus".into(),
        cli_version: Some("2.1.322".into()),
        ..Default::default()
    }
}

fn state(restored: bool) -> State {
    let mut s = State::default();
    let header = Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Engineer".into(), runtime: Some("claude".into()),
        model: None, account: None, busy: false, runs_in: "local".into(), folder: None };
    s.teammates = vec![header.clone()];
    let items = vec![
        Item::User("A quick check".into()),
        Item::Assistant { item_id: "a".into(), text: "Done.".into(), r#final: true },
    ];
    let snapshot = Snapshot { turn_metas: vec![meta()], tip: "mission_r1".into(), ..Default::default() };
    let conversation = Conversation { conversation_id: Some("mission_r1".into()), turns: vec![("You".into(), "A quick check".into())] };
    s.ledger = Some(LedgerPane { cold_tip: None, header, conversation, items, dir: std::path::PathBuf::new(), worker: None, snapshot,
        due: f64::INFINITY, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0 });
    s.ledger_restored = restored;
    s
}

fn drawn(s: State) -> Vec<rune::ElementInfo> {
    let mut rt = rune::Runtime::new(s, |s, _| crate::thread_view(s, &Palette::new(true)), (1000.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements()
}

fn has(drawn: &[rune::ElementInfo], key: &str) -> bool {
    drawn.iter().any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

#[test]
fn a_turn_that_finished_in_front_of_the_person_closes_with_nothing_more() {
    let live = drawn(state(false));
    assert!(!has(&live, "receipt-details") && !has(&live, "durable-receipt"), "a receipt after a live finish");
    let reopened = drawn(state(true));
    assert!(has(&reopened, "receipt-details"), "a reopened conversation closes with its quiet Details");
}

#[test]
fn a_failed_turn_keeps_its_card_back_until_the_conversation_is_reopened_too() {
    let mut s = state(false);
    s.ledger.as_mut().unwrap().snapshot.failed = true;
    assert!(!has(&drawn(s), "durable-receipt"), "Electron shows no receipt for a live run, even one that failed");
    let mut s = state(true);
    s.ledger.as_mut().unwrap().snapshot.failed = true;
    assert!(has(&drawn(s), "durable-receipt"), "reopened, a failed turn's receipt is a card");
}

#[test]
fn a_run_seen_while_the_conversation_is_open_makes_it_live_until_it_is_opened_again() {
    let mut s = state(true);
    s.ledger.as_mut().unwrap().snapshot.running = true;
    crate::failed_turn_cards::note_live(&mut s);
    assert!(!s.ledger_restored, "a run seen while open");
    // It stays live after the run ends: only opening it again restores it.
    s.ledger.as_mut().unwrap().snapshot.running = false;
    crate::failed_turn_cards::note_live(&mut s);
    assert!(!s.ledger_restored);
    // Nothing running: a reopened conversation stays restored.
    let mut s = state(true);
    crate::failed_turn_cards::note_live(&mut s);
    assert!(s.ledger_restored);
}

#[test]
fn opening_a_conversation_from_its_record_restores_it_and_one_this_window_waits_on_does_not() {
    let header = || Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Engineer".into(), runtime: Some("claude".into()),
        model: None, account: None, busy: false, runs_in: "local".into(), folder: None };
    let mut rt = rune::Runtime::new(state(false), |s, _| crate::thread_view(s, &Palette::new(true)), (1000.0, 800.0), rune::Env::new(true, 1.0));
    rt.update(|s, tx| crate::begin_ledger(s, "mission_r2".into(), "Another".into(), header(), None, tx));
    assert!(rt.state.ledger_restored, "opened from its record");
    rt.update(|s, tx| crate::begin_ledger(s, "mission_r3".into(), "Just sent".into(), header(), Some("mission_r3".into()), tx));
    assert!(!rt.state.ledger_restored, "opened for the turn this window just sent");
}

#[test]
fn the_windows_poll_notices_a_run_while_the_conversation_is_open() {
    let mut s = state(true);
    s.ledger.as_mut().unwrap().snapshot.running = true;
    // Set up already, so the poll installs no browser tools for the whole test process (the dot's flag, 29 Nov).
    s.browser.initialized = true;
    let mut rt = rune::Runtime::new(s, |_, _| rune::col(), (400.0, 300.0), rune::Env::new(true, 1.0));
    rt.update(|s, tx| {
        crate::poll(s, 0.0, tx);
    });
    assert!(!rt.state.ledger_restored, "the window's poll saw the run and the conversation is live");
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn words(rt: &rune::Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

// One press on Details opens the receipt with its rows showing, as Electron's ReceiptCard does with its single `open`
// state (Thread.tsx: `routine && !open` draws Details; the card's rows draw under `open`). The dot's job 39 found Rust
// took two presses; pressing the summary folds it back to Details.
#[test]
fn one_press_on_details_opens_the_receipt_and_its_summary_folds_it_back() {
    let mut rt = rune::Runtime::new(state(true), |s, _| crate::thread_view(s, &Palette::new(true)), (1000.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    press(&mut rt, "receipt-details");
    let shown = words(&rt);
    for label in ["Runtime", "Ran on", "Run", "Checkpoints", "Ledger"] {
        assert!(shown.iter().any(|w| w == label), "{label} shows after one press on Details: {shown:?}");
    }
    press(&mut rt, "receipt-summary");
    let drawn = rt.elements();
    assert!(has(&drawn, "receipt-details") && !has(&drawn, "durable-receipt"), "the summary folds it back to Details");
}
