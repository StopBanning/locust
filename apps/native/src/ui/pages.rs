//! The current page in the main pane.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    let previous_draft = conversation_draft_key(s);
    s.page = page;
    let next_draft = conversation_draft_key(s);
    if next_draft != previous_draft {
        let fill = s.drafts.switch_page(previous_draft, next_draft, &s.draft.text);
        s.draft.replace_text(fill);
    }
}

pub(crate) fn is(s: &State, page: Page) -> bool {
    s.page == page
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod pages_tests;
