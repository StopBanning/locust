//! The conversation header's `⋯` (App.tsx `headerActions`): what the open conversation offers, each entry present
//! only where it is true, opened as the window's one menu (context_menu.rs). Verbose or Normal first; Send feedback
//! about this conversation, carrying what was said in it; Delete conversation, asked in place, once nothing runs.
use super::*;
use crate::context_menu::{Item, MenuState};

/// The latest turn's id, which the whole conversation is found by (Electron's `liveRun.data.missionId`).
fn latest_turn(s: &State) -> Option<String> {
    s.ledger.as_ref().and_then(|pane| pane.snapshot.turn_metas.last()).map(|m| m.mission_id.clone()).filter(|id| !id.is_empty())
}

/// The entries, in Electron's order, for the conversation on screen.
pub(super) fn items(s: &State) -> Vec<Item> {
    let mut items = vec![Item::new(if verbose(s) { "Normal" } else { "Verbose" }, "header:verbose")];
    // Open in terminal (OpenInTerminal.tsx): first after Verbose, and only there; absent while the run holds the session.
    if let Some(offer) = crate::terminal_panel::shown_terminal(s).filter(|offer| offer.disabled.is_none()) {
        items.push(Item::new(&format!("Open in terminal ({})", offer.runtime_name), "header:terminal"));
    }
    // Ask on the side (0.461), next: where the runtime can copy its session and there is a turn to copy. An entry here,
    // not a header icon of its own.
    if crate::side_chat::can_ask_on_the_side(s) {
        items.push(Item::new("Ask on the side", "header:ask-on-side"));
    }
    if let Some(review) = crate::review_action::menu_item(s) {
        items.push(review);
    }
    // Present only where there is something to save (savableMissionId): absent, never disabled.
    if save_as_routine_id(s).is_some() {
        items.push(Item::new("Save conversation as routine", "header:save-routine"));
    }
    if s.ledger.is_some() {
        items.push(Item::new("Send feedback", "header:feedback"));
    }
    if latest_turn(s).is_some() && !turn_running(s) {
        items.push(Item::new("Delete conversation", "delete").danger("Delete for good?"));
    }
    items
}

/// How the turn `mission_id` ended, as the window holds it: the open snapshot for its tip, the summaries for the rest.
fn phase_of(s: &State, mission_id: &str) -> Option<&'static str> {
    let pane = s.ledger.as_ref()?;
    let sum = s.ledger_summaries.get(mission_id);
    if pane.snapshot.tip == mission_id || pane.snapshot.turn_metas.last().is_some_and(|m| m.mission_id == mission_id) {
        return Some(if pane.snapshot.running {
            "running"
        } else if pane.snapshot.interrupted {
            "interrupted"
        } else if pane.snapshot.failed {
            "failed"
        } else if sum.is_some_and(|sum| sum.cancelled) {
            "cancelled"
        } else {
            "completed"
        });
    }
    sum.map(|sum| if sum.running { "running" } else if sum.failed { "failed" } else if sum.cancelled { "cancelled" } else { "completed" })
}

/// The conversation on screen, when it can be saved as a routine right now (App.tsx `saveAsRoutineId`): its latest
/// turn finished, nothing runs, and the person typed something in it. The draft is read from the turns the window
/// already holds, the same check the shelf's Save makes, so the two entrances cannot disagree.
pub(super) fn save_as_routine_id(s: &State) -> Option<String> {
    let pane = s.ledger.as_ref()?;
    let latest = pane.snapshot.turn_metas.last()?;
    let by_id: std::collections::HashMap<String, ledger::Metadata> =
        pane.snapshot.turn_metas.iter().map(|m| (m.mission_id.clone(), m.clone())).collect();
    let has_draft = locust_core::routine_draft::routine_draft(latest, &by_id, |id| phase_of(s, id).map(str::to_owned)).is_some();
    locust_core::routine_draft::savable_mission_id(Some(&latest.mission_id), phase_of(s, &latest.mission_id), turn_running(s), has_draft)
        .map(str::to_owned)
}

/// The turns on screen as a report reads them (feedback.ts `conversationText`): what was typed, what was said, and a
/// failure's words where the turn ended on one.
pub(super) fn conversation_for_report(s: &State) -> Option<String> {
    let pane = s.ledger.as_ref()?;
    let mut turns: Vec<locust_core::report_problem::ReportTurn> = Vec::new();
    for item in &pane.items {
        match item {
            ledger::Item::User(prompt) => turns.push(locust_core::report_problem::ReportTurn { prompt: prompt.clone(), reply: String::new(), failed_message: None }),
            ledger::Item::Assistant { text, .. } => {
                if let Some(turn) = turns.last_mut() {
                    let said = locust_core::protocol_tags::shown_text(text);
                    turn.reply = locust_core::thread_view::turn_text([turn.reply.as_str(), said.trim()]);
                }
            }
            ledger::Item::Note { level, text } if level == "error" => {
                if let Some(turn) = turns.last_mut() {
                    turn.failed_message = Some(text.clone());
                }
            }
            _ => {}
        }
    }
    if turns.is_empty() {
        return None;
    }
    let speaker = selected_conversation(s).map(|(t, _)| t.name.clone()).unwrap_or_else(|| "The teammate".into());
    Some(locust_core::report_problem::conversation_text(&turns, &speaker))
}

/// What the header's own entries do; the rest are the conversation menu's (`context_menu::run`).
pub(super) fn run(s: &mut State, action: &str) -> bool {
    match action {
        "header:verbose" => settings_panel::toggle_transcript_view(s),
        "header:terminal" => crate::terminal_panel::open_in_terminal(s),
        "header:ask-on-side" => crate::side_chat::open_from_state(s),
        "header:save-routine" => {
            if let Some(tip) = save_as_routine_id(s) {
                crate::routines_panel::save_conversation(s, &tip);
            }
        }
        "header:feedback" => {
            let conversation = conversation_for_report(s);
            crate::feedback_dialog::open(s, conversation);
        }
        other if crate::review_action::run_action(s, other) => {}
        _ => return false,
    }
    true
}

/// Electron `.lc-headicon` (shell.css:15856–15874 at 3f8b2e0b2): 30 square, control radius, transparent in muted ink,
/// hover surface and primary ink under the pointer, 15px glyph (App.tsx:10429,10449).
fn header_icon_button(
    l: &crate::look::controls::Look,
    key: &'static str,
    icon: &'static rune::Icon,
    label: String,
    help: String,
) -> El {
    let primary = l.c("text-primary");
    let e = row()
        .key(key)
        .w(30.0)
        .h(30.0)
        .center()
        .radius(l.t.px("radius-control"))
        .child(crate::look::controls::glyph(l, icon, 15.0, Some(l.c("text-muted"))).group_color(primary))
        .role("button")
        .label(label)
        .help(help)
        .hover(l.c("hover-surface"))
        .hover_group()
        .cursor(rune::Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 1.0, l.c("border-strong"));
    // M1 and M2: the header icons' shared press and fade (look::press).
    let e = crate::look::press::hover_fade(e, crate::look::press::Fade::HEAD_ICON);
    crate::look::press::pressed_wash(l, e, l.c("hover-surface"))
}

/// The `⋯` button, at the end of the header's actions; it opens the menu under itself. No entries, no button.
pub(super) fn control(s: &State, p: &Palette) -> Option<El> {
    if items(s).is_empty() {
        return None;
    }
    let l = crate::look::controls::Look::new(p.dark);
    // App.tsx:10431-10453 at 3f8b2e0b2: aria-label="More actions", title="More actions", 15px dots glyph in .lc-headicon.
    Some(
        header_icon_button(&l, "thread-header-more", &crate::look::icons::DOTS, "More actions".into(), "More actions".into())
            .on_press(|s: &mut State| {
                let r = s.header_menu_at;
                let target = latest_turn(s).unwrap_or_default();
                s.row_menu = Some(MenuState {
                    x: r[0] + r[2] - crate::context_menu::MENU_WIDTH,
                    y: r[1] + r[3] + 4.0,
                    title: "Conversation actions".into(),
                    target,
                    anchor: None,
                    items: items(s),
                    armed: None,
                    open_sub: None,
                });
            })
            .on_layout(|s: &mut State, r| {
                if s.header_menu_at != r {
                    s.header_menu_at = r;
                }
            }),
    )
}

/// What the folder button says when the folder is gone (main/index.ts WORKSPACE_OPEN_CHANNEL).
pub(super) const FOLDER_GONE: &str = "That folder is not there any more. Choose it again in the chat box.";
/// What it says when the file manager would not open it (Electron returns `shell.openPath`'s own words; the opener here
/// has none).
pub(super) const FOLDER_NOT_OPENED: &str = "The file manager could not open that folder.";

/// The folder button's name for screen readers (App.tsx `aria-label`): "Open <the folder's name> in the file manager".
pub(super) fn folder_label(path: &str) -> String {
    let name = locust_core::folders::folder_name(path);
    format!("Open {} in the file manager", if name.is_empty() { "the folder" } else { name.as_str() })
}

/// The folder Locust has open, handed to `open` (main/index.ts WORKSPACE_OPEN_CHANNEL): a folder that is no longer
/// there is said as Electron says it and nothing opens; what `open` says when it fails is the answer.
pub(super) fn open_workspace_folder(path: &str, open: &mut dyn FnMut(&std::path::Path) -> Result<(), String>) -> Result<(), String> {
    let dir = std::path::Path::new(path);
    if !dir.is_dir() {
        return Err(FOLDER_GONE.to_owned());
    }
    open(dir)
}

#[cfg(test)]
thread_local! {
    /// The folders a test's presses handed to the file manager, on this test's thread; a test opens no Finder.
    pub(super) static OPENED_FOLDERS: std::cell::RefCell<Vec<std::path::PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The computer's file manager (Electron `shell.openPath`): Finder on a Mac, the desktop's opener on Linux. A folder
/// opens, it cannot run.
fn file_manager(dir: &std::path::Path) -> Result<(), String> {
    #[cfg(test)]
    {
        OPENED_FOLDERS.with(|opened| opened.borrow_mut().push(dir.to_path_buf()));
        Ok(())
    }
    #[cfg(not(test))]
    {
        let opener = if cfg!(target_os = "macos") { "/usr/bin/open" } else { "xdg-open" };
        let mut cmd = std::process::Command::new(opener);
        cmd.arg(dir);
        locust_core::runtime::process::own_group(&mut cmd);
        match cmd.status() {
            Ok(status) if status.success() => Ok(()),
            Ok(_) => Err(FOLDER_NOT_OPENED.to_owned()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// THE FOLDER BUTTON (App.tsx 0.797, 0.850): after Browser, before More, the folder Locust has open, opened in the
/// file manager; its hover names the path. Only while a folder is open. Electron shows a failure in the button's
/// tooltip; the window says it on the line over the message box, where its other notes are.
pub(super) fn folder_control(s: &State, p: &Palette) -> Option<El> {
    let path = s.home.folder_path.clone()?;
    let l = crate::look::controls::Look::new(p.dark);
    // App.tsx:10419-10429 at 3f8b2e0b2: .lc-headicon with 15px folder glyph.
    Some(
        header_icon_button(&l, "thread-header-folder", &crate::look::icons::FOLDER, folder_label(&path), format!("Open the folder: {path}"))
            .on_press(move |s: &mut State| {
                if let Err(problem) = open_workspace_folder(&path, &mut file_manager) {
                    s.composer_note = Some(problem);
                }
            }),
    )
}

#[cfg(test)]
#[path = "header_menu_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "the_header_is_a_row_of_icons_tests.rs"]
mod the_header_is_a_row_of_icons_tests;
