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
    let previous = conversation_draft_key(s);
    show_without_draft(s, page);
    let next = conversation_draft_key(s);
    switch_draft_box(s, previous, next);
}

/// For a navigation that is still resolving its conversation (select teammate,
/// open recent), do not mount a transient draft before the final key is known.
pub(super) fn show_without_draft(s: &mut State, page: Page) {
    if is(s, Page::Rooms) {
        crate::room_screen::close(s);
    }
    crate::missions_screen::close(s);
    s.compare.active_id = None;
    if s.page != page {
        crate::link_open::clear_if_empty(s);
        // Sidebar.tsx:466–472: leaving the workroom clears both hover deadlines.
        if page != Page::Conversation {
            crate::rail::close(s);
            s.rail_over_face = None;
            s.rail_over_card = false;
        }
        s.page_visit = s.page_visit.wrapping_add(1);
    }
    s.page = page;
}

/// How long a chosen folder waits for a save that is already going on.
const A_SAVE_ELSEWHERE: std::time::Duration = std::time::Duration::from_millis(400);

/// App.tsx:7275–7280: accept the host's successful workspace change before dropping the shown
/// conversation and its folder question. The turn itself keeps running in its own folder.
pub(crate) fn open_project_folder(s: &mut State, path: &std::path::Path, now: &str, tx: &mut Tx) -> Result<(), String> {
    let store = s.data.as_ref().ok_or("The data folder is unavailable.")?;
    if !path.is_dir() {
        return Err(format!("{} is not there any more.", path.display()));
    }
    // Our own background readers hold the folder list for a moment too (Home looks for restored folders on the very press
    // that opens the chooser), and a person's choice is not refused over that. Another program that keeps it still is.
    let until = std::time::Instant::now() + A_SAVE_ELSEWHERE;
    let entry = loop {
        match native::try_switch_open_folder(store, path, now) {
            Err(why) if why == native::SAVED_ELSEWHERE && std::time::Instant::now() < until => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            answer => break answer?,
        }
    };
    land_project_folder(s, entry, tx);
    Ok(())
}

/// The persistent switch on the paired browser's worker.
/// The browser supplies the workspace receipt it read, so a later chooser
/// cannot be overwritten. It runs this part on the desk's action worker.
pub(super) fn save_project_folder(store: &store::Store, path: &std::path::Path, now: &str,
    before: Option<&Option<native::OpenFolderReceipt>>) -> Result<locust_core::folders::KnownFolder, String> {
    // main/index.ts:6389: a folder offered earlier can disappear before its Open press lands.
    if !path.is_dir() {
        return Err(format!("{} is not there any more.", path.display()));
    }
    // main/index.ts:2089: keep the already-known spelling of the same folder.
    let known = locust_core::folders::same_as(store, path).ok();
    let path = known.as_deref().map(std::path::Path::new).unwrap_or(path);
    let entry = locust_core::folders::use_folder(store, path, now)?;
    if let Some(before) = before {
        if native::set_open_folder_if_receipt(store,before,std::path::Path::new(&entry.path))?.is_none() {
            return Err("The open folder changed. Choose it again.".into());
        }
    } else {
        native::set_open_folder(store, std::path::Path::new(&entry.path))?;
    }
    Ok(entry)
}

/// Only the window applies a successful receipt, through the ordinary
/// chooser's UI path. No filesystem read is needed to apply this answer.
pub(super) fn land_project_folder(s: &mut State, entry: locust_core::folders::KnownFolder, tx: &mut Tx) {
    learn_folder_remote(s, &entry);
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
    crate::named_project_send::chosen_folder(s);
    s.workspace_notice=None;
    s.home.folder_path = Some(entry.path);
    s.home.folder_invented = false;
    if was_conversation {
        show(s, Page::Home);
    }
    tx.blur();

    // App.tsx:7555–7559 refreshes history only after a successful switch.
    refresh_recent(s);
}

/// A chooser's durable folder row is already saved. The origin is a local
/// configuration lookup on the existing worker pool, never on its press.
/// Two quick choices of different folders may both finish independently.
pub(super) fn learn_folder_remote(s: &mut State, entry: &locust_core::folders::KnownFolder) {
    if entry.remote.is_some() { return; }
    let Some(store) = s.data.clone() else { return; };
    let job = s.folder_remote_jobs.entry(entry.id.clone()).or_default();
    if let Some(wake) = s.pet_faces.waker.borrow().clone() { job.set_waker(wake); }
    job.request(entry.clone(), move |entry| { let _ = locust_core::folders::learn_remote(&store, &entry); });
}

pub(super) fn poll_folder_remotes(s: &mut State) {
    // No visible state depends on the remote; this simply retires workers.
    s.folder_remote_jobs.retain(|_, job| job.is_pending());
}

// Electron swaps the Settings branch directly (App.tsx:9670–9671); .lc-screen
// (shell.css:11530–11536) has no entrance or exit. Motion review M9 retains the
// Native window's ~130 ms, but separates it into a short exit and a longer entrance.
const PAGE_CLEAR_AT: f32 = 0.040;
// Rune springs take perceptual periods rather than exact durations. These settle
// within the 40 ms and 90 ms windows respectively, including the invisible tail.
const PAGE_EXIT: rune::Spring = rune::Spring::new(0.0135, 0.0);
const PAGE_ENTER: rune::Spring = rune::Spring::new(0.0315, 0.0);

pub(crate) fn pane(s: &State, pane: El, cx: &Cx<State>) -> El {
    // With Reduce Motion on, keep the ordinary slot, including its layout identity.
    // There is no entering or exiting subtree to wake the window after the swap.
    if cx.is_reduced_motion() { return pane; }
    // Include the visit so a quick return does not revive an old pane before
    // its exit has finished: Rune intentionally skips the entrance delay on revive.
    let key = format!("page-pane-{:?}-{}", s.page, s.page_visit);
    // The pane owns the entrance: don't stack a separate implicit fade on every
    // title, row and card. A layout read settles within the mounting commit; wait
    // for the drawn frame before letting later edits animate normally.
    let visit = s.page_visit;
    let pane = if s.drawn_page_visit != visit {
        pane.instant_changes().on_visible(move |s: &mut State, on, tx| {
            if on && s.page_visit == visit && s.drawn_page_visit != visit {
                s.drawn_page_visit = visit;
            } else {
                tx.live_only();
            }
        })
    } else {
        pane
    };
    pane.key(key)
        .transition(rune::Transition::opacity().springs(rune::SpringPair::new(PAGE_ENTER, PAGE_EXIT)))
        .enter_delay(PAGE_CLEAR_AT)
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

#[cfg(test)]
#[path = "page_motion_tests.rs"]
mod page_motion_tests;
