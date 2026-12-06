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

/// App.tsx:7275–7280: accept the host's successful workspace change before dropping the shown
/// conversation and its folder question. The turn itself keeps running in its own folder.
pub(crate) fn open_project_folder(s: &mut State, path: &std::path::Path, now: &str, tx: &mut Tx) -> Result<(), String> {
    let store = s.data.as_ref().ok_or("The data folder is unavailable.")?;
    // main/index.ts:6404: a folder offered earlier can disappear before its Open press lands.
    if !path.is_dir() {
        return Err(format!("{} is not there any more.", path.display()));
    }
    // main/index.ts:2090: keep the already-known spelling of the same folder.
    let known = locust_core::folders::same_as(store, path).ok();
    let path = known.as_deref().map(std::path::Path::new).unwrap_or(path);
    let entry = locust_core::folders::use_folder(store, path, now)?;
    native::set_open_folder(store, std::path::Path::new(&entry.path))?;

    // Detach local observation, keep the old conversation's draft under its own key, and never
    // leave a conversation target in the new folder merely because a different page covered it.
    let was_conversation = is(s, Page::Conversation);
    fresh_conversation(s);
    if let Some(teammate) = s.teammates.get(s.selected) {
        s.conversations.insert(teammate.id.clone(), Conversation::default());
    }
    s.folder_question = None;
    s.carry_offer = None;
    s.composer_mode = None;
    s.mode_menu = false;
    s.home.folder_path = Some(entry.path);
    s.home.folder_invented = false;
    if was_conversation {
        show(s, Page::Home);
    }
    tx.blur();

    // App.tsx:7555–7559 refreshes history only after a successful switch.
    refresh_recent(s);
    Ok(())
}

pub(crate) fn is(s: &State, page: Page) -> bool {
    s.page == page
}

#[cfg(test)]
#[path = "pages_tests.rs"]
mod pages_tests;

#[cfg(test)]
#[path = "project_folder_switch_tests.rs"]
mod project_folder_switch_tests;
