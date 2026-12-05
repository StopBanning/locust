//! one-fact-one-surface.test.ts (apps/desktop/src/renderer/src), 'one mission, one colour': the two cases, over every
//! surface Rust draws a turn's phase on. Electron 3dd0bca status.ts:490-507 (`missionPhaseView`): a completed run whose
//! record is incomplete is amber and says 'receipt incomplete', a clean one is blue. Rust's surfaces: the receipt's
//! view (`mission_phase_view`), the Missions list's tag (`phase_tag`, missions_screen.rs:116, its row at :523) and the
//! sidebar's row dot (`sidebar::row_dot_of`, Sidebar.tsx:976-985).
use super::*;
use crate::sidebar::{RowDot, row_dot_of};

// case: a completed run whose record is incomplete is amber, wherever it is drawn
#[test]
fn a_completed_run_whose_record_is_incomplete_is_amber_wherever_it_is_drawn() {
    let view = mission_phase_view("completed", true);
    assert_eq!(view.tone, "amber");
    assert!(view.label.contains("receipt incomplete"), "{}", view.label);
    assert_eq!(phase_tag("completed", true), ("Completed · receipt incomplete", "amber"));
    assert_eq!(row_dot_of("completed", false, 1), RowDot::Incomplete);
}

// case: and a clean completed run is not
#[test]
fn and_a_clean_completed_run_is_not() {
    let view = mission_phase_view("completed", false);
    assert_eq!(view.tone, "blue");
    assert_eq!(view.label, "Completed");
    assert_eq!(phase_tag("completed", false), ("Completed", "text-muted"));
    assert_eq!(row_dot_of("completed", false, 0), RowDot::Quiet);
}
