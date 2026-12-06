//! The current page in the main pane.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Changes,
    Routines,
    Boot,
    Board,
    Home,
    Settings,
    Team,
    Benchmarks,
    Missions,
    Compare,
    Rooms,
    Conversation,
}

/// Change the page and finish the page-specific close work.
pub(crate) fn show(s: &mut State, page: Page) {
    if is(s, Page::Rooms) {
        crate::room_screen::close(s);
    }
    crate::missions_screen::close(s);
    s.compare.active_id = None;
    s.page = page;
}

pub(crate) fn is(s: &State, page: Page) -> bool {
    s.page == page
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod pages_tests;
