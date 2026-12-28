//! A brief pasted into a new conversation picks its own folder (COLIN-ASKS row 74; a Rust-only addition,
//! docs/KNOWN-DIFFERENCES.md "A pasted brief picks its folder"). When the message's first line is `Folder: <path>`
//! and that path is a folder, Locust opens it as Home's Choose folder would, keeps the message in the box, and the
//! chip shows it before anything is sent. Once per folder named: choosing another folder by hand afterwards stands.

use super::*;
use std::path::Path;

/// Called each frame: true when it changed what the window shows.
pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    // A line still being typed names every folder on its way: `/`, then `/Users`. It counts once it has ended.
    if !s.draft.text.trim_start().contains('\n') {
        s.folder_line_tried = None;
        return false;
    }
    let home = locust_core::home_folder::path();
    let Some(named) = locust_core::folder_line::named_folder(&s.draft.text, home.as_deref()) else {
        s.folder_line_tried = None;
        return false;
    };
    if s.folder_line_tried.as_ref() == Some(&named) || started(s) {
        return false;
    }
    s.folder_line_tried = Some(named.clone());
    pick(s, &named, tx)
}

/// A conversation that has a turn keeps the folder it ran in (native::resolve_run_folder).
/// Home and the other pages' boxes always start a new one; a fresh conversation has no record yet.
fn started(s: &State) -> bool {
    crate::page_shown(s) == crate::pages::Page::Conversation
        && (s.ledger.is_some()
            || crate::selected_conversation(s).is_some_and(|(_, conversation)| conversation.conversation_id.is_some()))
}

fn pick(s: &mut State, named: &Path, tx: &mut Tx) -> bool {
    let shown = named.to_string_lossy();
    if s.home.folder_path.as_deref().map(Path::new) == Some(named) {
        return false;
    }
    // native::folder_for: a teammate's own folder comes before the open one, so opening another would not move it.
    if let Some(teammate) = s.teammates.get(s.selected)
        && let Some(own) = teammate.folder.as_deref()
    {
        s.status = format!("{} always works in {own}, so the message's Folder line was not used.", teammate.name);
        s.status_tone = StatusTone::Amber;
        return true;
    }
    if !named.is_dir() {
        s.status = format!("The message's Folder line names {shown}, which is not a folder here.");
        s.status_tone = StatusTone::Amber;
        return true;
    }
    let words = s.draft.text.clone();
    // Choose folder sends a conversation page Home; a pasted brief stays on the page it was pasted into.
    let page = crate::page_shown(s);
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    match crate::pages::open_project_folder(s, named, &now, tx) {
        Ok(()) => {
            if crate::page_shown(s) != page {
                crate::pages::show(s, page);
            }
            s.draft.replace_text(&words);
            s.draft.focused = true;
            s.status = format!("Working in {}, as the message's first line says.", locust_core::folders::folder_name(&shown));
            s.status_tone = StatusTone::Muted;
        }
        Err(e) => {
            s.status = e;
            s.status_tone = StatusTone::Amber;
        }
    }
    true
}

#[cfg(test)]
#[path = "folder_line_pick_tests.rs"]
mod tests;
