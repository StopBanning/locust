//! Row 52 of Colin's 28 Nov look: Rust drew red dots at the right end of some rows; Electron draws a dot at the left of
//! every row, before its face (Sidebar.tsx:976-985, `.lc-conv > .lc-dot`, `.lc-dot { width: 6px; height: 6px }`), in
//! the tone status.ts `missionPhaseView` gives its phase: amber while it needs you, the footprint empty while it runs,
//! red failed or interrupted, muted cancelled, amber for an incomplete record, and the completed one quiet
//! (`.lc-conv .lc-dot.is-quiet { background: transparent }`). No Electron test pins the drawing; these measure it.
//! Round 22 ("a port is a port") took out the green "finished while you were away" dot Rust had added: Electron's
//! Sidebar.tsx:976-985 draws only the amber, working and phase-tone dots, so an unseen finish wears the quiet dot.
use super::*;
use rune::{Env, Runtime};

const AT: &str = "2026-11-28T07:31:07.919Z";

fn add(s: &mut State, id: &str, phase: &str) {
    s.recent.push(ConversationRow { id: id.into(), title: format!("Conversation {id}"), teammate: "Wren".into(),
        started_by: "native".into(), state: phase.into(), updated: AT.into() });
    s.ledger_summaries.insert(id.into(), ledger::Summary {
        mission_id: id.into(), title: format!("Conversation {id}"), runtime: "codex".into(), created_at: AT.into(),
        updated: AT.into(), started_by_kind: Some("native".into()), ..Default::default()
    });
}

fn wren() -> State {
    let mut s = State::default();
    s.demo = true;
    s.teammates.push(Teammate { id: "tm_wren".into(), name: "Wren".into(), role: "Custom".into(), runtime: None,
        model: None, account: None, busy: false, runs_in: "ask".into(), folder: None });
    s
}

fn draw(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, |s, _| sidebar(s, &Palette::new(true)), (crate::window_glass::SIDEBAR_WIDTH, 1400.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

/// The left dot of conversation `id`, whichever kind it is.
fn dot_of(rt: &Runtime<State>, id: &str) -> rune::ElementInfo {
    ["conversation-dot-", "conversation-needs-you-dot-", "conversation-working-", "conversation-unseen-dot-"]
        .iter()
        .find_map(|k| rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(format!("{k}{id}").as_str())))
        .unwrap_or_else(|| panic!("no dot on {id}"))
}

fn tone(name: &str) -> rune::Color {
    crate::look::controls::Look::new(true).c(name)
}

fn every_phase() -> Runtime<State> {
    let mut s = wren();
    for (id, phase) in [("done", "completed"), ("live", "running"), ("broke", "failed"), ("cut", "interrupted"), ("stopped", "cancelled"), ("asks", "completed")] {
        add(&mut s, id, phase);
    }
    s.ledger_summaries.get_mut("asks").unwrap().waiting_question = Some("Which folder?".into());
    draw(s)
}

// Measured against Sidebar.tsx:976-985 and `.lc-dot`: every row has its 6-point dot first, before the face, and none
// at the row's right end.
#[test]
fn every_row_wears_its_dot_at_the_left_before_its_face() {
    let rt = every_phase();
    for id in ["done", "live", "broke", "cut", "stopped", "asks"] {
        let row = info(&rt, &format!("recent-{id}")).rect;
        let dot = dot_of(&rt, id).rect;
        let face = info(&rt, &format!("conversation-owner-{id}")).rect;
        let title = info(&rt, &format!("conversation-title-{id}")).rect;
        assert_eq!((dot[2], dot[3]), (6.0, 6.0), "{id}");
        assert!(dot[0] + dot[2] < face[0], "{id}: the dot {dot:?} before the face {face:?}");
        assert!(dot[0] - row[0] <= 10.0, "{id}: at the row's left: {dot:?} in {row:?}");
        assert!(dot[0] < title[0], "{id}: never after the title");
        assert!(((dot[1] + 3.0) - (row[1] + row[3] / 2.0)).abs() < 0.5, "{id}: centred on its row");
    }
    // Every title starts on one x: a running row's empty footprint keeps the place a dot takes.
    let xs: Vec<f32> = ["done", "live", "broke", "asks"].iter().map(|id| info(&rt, &format!("conversation-title-{id}")).rect[0]).collect();
    assert!(xs.windows(2).all(|w| w[0] == w[1]), "{xs:?}");
}

// Measured against status.ts `missionPhaseView` and shell.css's tones: amber waits, red failed or interrupted, muted
// cancelled, the completed one quiet, and the running one's footprint empty.
#[test]
fn the_dots_colour_is_the_tone_electron_gives_the_phase() {
    let rt = every_phase();
    assert_eq!(dot_of(&rt, "asks").fill, tone("amber-text"), "it needs you");
    assert_eq!(dot_of(&rt, "broke").fill, tone("red-text"), "failed");
    assert_eq!(dot_of(&rt, "cut").fill, tone("red-text"), "interrupted");
    assert_eq!(dot_of(&rt, "stopped").fill, tone("text-muted"), "cancelled");
    assert_eq!(dot_of(&rt, "done").fill.a, 0.0, "completed: the footprint stays, the colour goes");
    let live = dot_of(&rt, "live");
    assert_eq!(live.key.as_deref(), Some("conversation-working-live"));
    assert_eq!(live.fill.a, 0.0, "running: the footprint, empty, while the title shimmers");
}

// The order Sidebar.tsx:976-985 and `missionPhaseView` decide it in. (The fourth argument, whether the finish had been
// seen, went with Rust's own unseen mark in round 22: Electron's choice never reads it.)
#[test]
fn which_dot_a_row_wears() {
    assert_eq!(row_dot_of("running", true, 0), RowDot::NeedsYou);
    assert_eq!(row_dot_of("running", false, 2), RowDot::Working);
    assert_eq!(row_dot_of("failed", false, 0), RowDot::Red);
    assert_eq!(row_dot_of("interrupted", false, 0), RowDot::Red);
    assert_eq!(row_dot_of("completed", false, 1), RowDot::Incomplete);
    // Sidebar.tsx:976-985: a completed row is the quiet dot and a cancelled one muted, seen or not.
    assert_eq!(row_dot_of("completed", false, 0), RowDot::Quiet);
    assert_eq!(row_dot_of("cancelled", false, 0), RowDot::Cancelled);
    assert_eq!(row_dot_of("cancelled", false, 0), RowDot::Cancelled);
    assert_eq!(row_dot_of("completed", false, 0), RowDot::Quiet);
}

// Sidebar.tsx:976-985 (round 22): a finish not yet seen keeps the quiet dot in the left slot, as Electron's row does;
// no green mark, nothing said.
#[test]
fn colins_unseen_dot_takes_the_left_slot() {
    let mut s = wren();
    add(&mut s, "away", "completed");
    add(&mut s, "here", "completed");
    s.home.to_look_at.insert("away".into());
    let rt = draw(s);
    let away = dot_of(&rt, "away");
    let here = dot_of(&rt, "here");
    assert_eq!(away.key.as_deref(), Some("conversation-unseen-dot-away"));
    assert_eq!(away.fill, tone("text-primary"), "the text's own colour (Colin, 21 Dec)");
    assert_eq!(away.label, None);
    assert_eq!(away.rect[0], here.rect[0], "the slot the quiet dot holds on the next row");
}
