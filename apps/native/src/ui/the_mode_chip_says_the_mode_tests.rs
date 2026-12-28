//! THE MODE CHIP SAYS THE MODE ELECTRON'S DOES (chip-1 row 2): the same Claude Code conversation with no teammate, run in
//! Auto, read `Ask` here and `Auto` in Electron, whose App.tsx `followRouteOf` takes the conversation's recorded mode.
//! Drawn headless through `thread_view`; the rule's own cases are in core/src/the_mode_chip_is_the_conversations_tests.rs.
use super::*;
use locust_core::engine::Teammate;
use rune::{Env, Runtime};

fn teammate(id: &str, runs_in: &str) -> Teammate {
    Teammate {
        id: id.into(),
        name: if id == LEDGER_TARGET { "Claude Code".into() } else { "Wren".into() },
        role: if id == LEDGER_TARGET { "Conversation".into() } else { "Code".into() },
        runtime: Some("claude".into()),
        model: Some("opus".into()),
        account: None,
        busy: false,
        runs_in: runs_in.into(),
        folder: None,
    }
}

/// A conversation open on `header`, whose turns recorded `modes` (oldest first; None for a turn that recorded none).
fn open_on(header: Teammate, modes: &[Option<&str>]) -> State {
    let mut s = State::default();
    let mut snapshot = ledger::Snapshot::default();
    snapshot.turn_metas = modes
        .iter()
        .enumerate()
        .map(|(i, mode)| ledger::Metadata { mission_id: format!("mission_{i}"), runtime: "claude".into(), model: "opus".into(), mode: mode.map(str::to_owned), ..Default::default() })
        .collect();
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header,
        conversation: Conversation { conversation_id: Some("mission_0".into()), turns: Vec::new() },
        items: Vec::new(),
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot,
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    s
}

/// The word the mode chip reads, and its spoken label.
fn mode_chip(s: State) -> (String, String) {
    fn view(s: &State, _cx: &mut Cx<State>) -> El {
        crate::thread_view(s, &Palette::new(true))
    }
    let mut rt = Runtime::new(s, view, (1000.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let ([x, y, w, h], _) = rt.presented("mode-chip").expect("the mode chip is drawn");
    let elements = rt.elements();
    let label = elements.iter().find(|e| e.key.as_deref() == Some("mode-chip")).and_then(|e| e.label.clone()).unwrap_or_default();
    let words = elements
        .into_iter()
        .filter_map(|e| {
            let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
            (cx >= x && cx <= x + w && cy >= y && cy <= y + h).then_some(e.text?)
        })
        .collect::<Vec<_>>()
        .join(" ");
    (words, label)
}

// (a) App.tsx `followRouteOf`: "The conversation's last turn recorded its mode; that is what the next turn should start
// on." The fault's conversation: no teammate, run in Auto, so Electron's chip reads `Auto` (status.ts `modeChipLabel`).
#[test]
fn a_conversation_with_no_teammate_that_ran_in_auto_reads_auto() {
    let (words, label) = mode_chip(open_on(teammate(LEDGER_TARGET, ""), &[Some("accept-edits"), Some("auto")]));
    assert_eq!(words, "Auto");
    assert_eq!(label, "Mode: Auto");
}

// (b) App.tsx `selectTeammate`: `setMode(own.mode)` -- a teammate whose own mode is set shows it while nothing has
// recorded another (here a turn recorded before modes were, `mode` absent).
#[test]
fn a_teammate_whose_mode_is_set_reads_its_own_mode() {
    let mut s = State::default();
    s.teammates.push(teammate("tm_1", "approve-each"));
    s.selected = 0;
    s.conversations.insert("tm_1".into(), Conversation::default());
    assert_eq!(mode_chip(s).0, "Approve");
    assert_eq!(mode_chip(open_on(teammate("tm_1", "approve-each"), &[None])).0, "Approve");
}

/// A Claude teammate's conversation whose last turn ran on Cursor goes on with Cursor, which cannot stop and ask: the
/// chip, and the turn itself, take Cursor's modes. A Claude model picked for the next message brings Claude's back.
#[test]
fn the_mode_is_one_the_conversations_own_agent_runs() {
    let on_cursor = || {
        let mut s = open_on(teammate("tm_1", "approve-each"), &[None]);
        let snapshot = &mut s.ledger.as_mut().unwrap().snapshot;
        snapshot.turn_metas[0].runtime = "cursor".into();
        snapshot.tip = "mission_0".into();
        s
    };
    let s = on_cursor();
    assert_eq!(crate::thread_view::route_on_the_chip(&s, &composer_target(&s).unwrap()).0, "cursor");
    assert_ne!(mode_chip(s).0, "Approve");
    let mut s = on_cursor();
    s.picks.insert("tm_1".into(), TurnPick { model: "opus".into(), effort: None, runtime: Some("claude".into()), account: None });
    assert_eq!(mode_chip(s).0, "Approve");
}

// (c) App.tsx `useState<MissionMode>('accept-edits')`: a new conversation with no teammate that nothing has given a
// mode reads `Edit` (status.ts `modeChipLabel('accept-edits')`), not Ask.
#[test]
fn a_new_conversation_that_nothing_gave_a_mode_reads_edit() {
    assert_eq!(mode_chip(open_on(teammate(LEDGER_TARGET, ""), &[])).0, "Edit");
}

// Composer.tsx `onModeChange={setMode}`: a mode picked on the box is the one shown, over the record.
#[test]
fn a_mode_picked_on_the_box_reads_over_the_record() {
    let mut s = open_on(teammate(LEDGER_TARGET, ""), &[Some("auto")]);
    s.composer_mode = Some("plan".into());
    assert_eq!(mode_chip(s).0, "Plan");
}

#[inline(never)]
fn window_after_a_handoff() -> Box<Runtime<State>> {
    // live_handoff::poll keeps the conversation's held header when it
    // opens the new turn. The ledger reader subsequently lands its route.
    let mut s = open_on(teammate("tm_1", "ask"), &[Some("ask"), Some("ask")]);
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.tip = "mission_1".into();
    pane.snapshot.turn_metas[1].runtime = "cursor".into();
    pane.snapshot.turn_metas[1].model = "grok-4.7-low".into();
    Box::new(Runtime::new(s, |s, _| crate::thread_view(s, &Palette::new(true)),
        (1200.0, 900.0), Env::new(true, 1.0)))
}

#[test]
fn job253_the_mode_menu_reads_the_route_this_conversation_was_handed_to() {
    let mut rt = window_after_a_handoff();
    rt.frame(0.0);
    assert_eq!(crate::thread_view::route_on_the_chip(&rt.state,
        &composer_target(&rt.state).unwrap()).0, "cursor", "the composer already knows this is a Cursor conversation");
    let (x, y) = rt.find("mode-chip").expect("mode chip");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    rt.settle_all();
    rt.frame(0.05);
    let tree = rt.accessibility_tree();
    let (_, row) = tree.nodes.iter().find(|(_, node)| node.author_id() == Some("mode-approve-each"))
        .expect("unavailable modes remain listed");
    assert!(row.is_disabled(), "the mode menu must describe the picked conversation's actual Cursor route, not the old Claude header");
    let why = locust_core::mode_facts::unavailable_reason("approve-each", "cursor").unwrap();
    assert_eq!(row.description(), Some(why.as_str()));
    // This is a settings/menu selection only. No turn is sent.
    let (x, y) = rt.find("mode-approve-each").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.05);
    assert_ne!(rt.state.composer_mode.as_deref(), Some("approve-each"));
}

/// A message picked for Claude goes on Claude while the conversation's Cursor turn still runs: the chip names the
/// running turn's agent then, and the send reads the pick it carries first (F4115).
#[test]
fn a_send_while_a_turn_runs_goes_on_the_agent_it_was_picked_for() {
    let mut nobody = teammate(LEDGER_TARGET, "");
    nobody.runtime = None;
    let mut s = open_on(nobody, &[None]);
    let snapshot = &mut s.ledger.as_mut().unwrap().snapshot;
    snapshot.turn_metas[0].runtime = "cursor".into();
    snapshot.tip = "mission_0".into();
    snapshot.running = true;
    s.picks.insert(LEDGER_TARGET.into(), TurnPick { model: "opus".into(), effort: None, runtime: Some("claude".into()), account: None });
    s.selected_ready = true;
    s.route_can_run = true;
    s.test_send = Some(std::sync::Arc::new(|_, _| Err("The fixture starts nothing.".into())));
    s.draft.replace_text("Then the tests.");
    crate::send(&mut s, &mut Tx::default());
    let header = s.flight.as_ref().and_then(|flight| flight.header.as_ref()).expect("the message went");
    assert_eq!(header.runtime.as_deref(), Some("claude"), "on the agent it was picked for");
}
