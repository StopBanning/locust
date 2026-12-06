//! `live_for_thread` keeps Electron's `starting` line only for this window's own first send (round 28, Track A):
//! a pane opened to read, still loading with no items and nothing in flight, keeps the line its own record gives.
use super::*;

fn reading_pane(live: Option<locust_core::thread_view::LiveLine>) -> LedgerPane {
    let header = Teammate {
        id: "tm_codec".into(),
        name: "Codec".into(),
        role: "Code & Migrations".into(),
        runtime: Some("codex".into()),
        model: None,
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    };
    let mut snapshot = ledger::Snapshot::default();
    snapshot.live = live;
    LedgerPane {
        header,
        conversation: Conversation { conversation_id: Some("m_old".into()), turns: vec![("You".into(), "An old question".into())] },
        items: Vec::new(),
        dir: std::env::temp_dir(),
        worker: None,
        snapshot,
        cold_tip: None,
        due: f64::MAX,
        loading: true,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    }
}

#[test]
fn a_pane_opened_to_read_keeps_its_own_live_line_while_it_loads() {
    let live = locust_core::thread_view::live_line(&[], true, "2026-12-04T00:00:00Z", false);
    assert!(live.is_some(), "a running turn with no events has a live line");
    let mut s = State::default();
    s.ledger = Some(reading_pane(live));
    assert!(s.flight.is_none(), "nothing of this window's is in flight");
    assert!(live_for_thread(&s).is_some(), "the pane's own live line is kept, not dropped for a first send's");
}
