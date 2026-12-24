//! Settings › Project folder › "OWN COPIES" (Electron `Screens.tsx` and `WorktreeRow.tsx`): each teammate's own copy of
//! the folder, its branch, and Remove. Removing keeps the branch; a copy with uncommitted work names it first, and is
//! removed only for exactly those changes (`worktrees::Manager::remove`).

use super::*;
use locust_core::worktrees::{Manager, WorktreeInfo};

/// Electron's WorktreeRow names at most this many changes, then "and N more".
const NAMED: usize = 6;

/// A Remove that came back with something to say: why it failed, or the changes it would delete.
#[derive(Clone, Debug, Default)]
pub(super) struct Answer {
    pub message: String,
    pub changes: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct OwnCopies {
    pub folder: String,
    /// Why own copies cannot be made here, when they cannot.
    pub reason: Option<String>,
    pub list: Vec<WorktreeInfo>,
    pub answers: std::collections::HashMap<String, Answer>,
    #[cfg(test)]
    live_fixture: Option<std::sync::Arc<std::sync::Mutex<Vec<String>>>>,
    #[cfg(test)]
    fresh_fixture: Option<std::sync::Arc<std::sync::Mutex<Result<Vec<String>, String>>>>,
}

/// Tests elsewhere name a running mission (as the row tests do) without a fake engine for the whole process.
#[cfg(test)]
pub(super) fn with_live_missions(live: Vec<String>) -> OwnCopies {
    OwnCopies { live_fixture: Some(std::sync::Arc::new(std::sync::Mutex::new(live))), ..Default::default() }
}

/// The engine's answer to a check made right now, over what the window last drew (nothing running).
#[cfg(test)]
pub(super) fn with_fresh_answer(fresh: Result<Vec<String>, String>) -> OwnCopies {
    OwnCopies { fresh_fixture: Some(std::sync::Arc::new(std::sync::Mutex::new(fresh))), ..with_live_missions(Vec::new()) }
}

/// Read the folder's copies again (git's own list; a few bounded git calls).
pub(super) fn reload(s: &mut State, folder: Option<String>) {
    s.settings_panel.own_copies = folder.map(|folder| {
        let manager = Manager::new(std::path::Path::new(&folder));
        let probe = manager.probe();
        OwnCopies {
            reason: probe.reason,
            list: manager.list(),
            answers: Default::default(),
            folder,
            #[cfg(test)]
            live_fixture: None,
            #[cfg(test)]
            fresh_fixture: None,
        }
    });
}

fn remove(s: &mut State, teammate_id: &str, discard: Option<Vec<String>>) {
    // Like WORKTREE_REMOVE_CHANNEL (index.ts:9768–9778), ask again at the destructive press.
    // The shared engine's rendering snapshot can still be missing a turn admitted in another process.
    let refusal = match running_missions(s, true) {
        Ok(missions) if owns_running_mission(s, teammate_id, &missions) =>
            Some("A run is live in that worktree. Stop it first.".into()),
        Ok(_) => None,
        Err(_) => Some("That worktree could not be removed.".into()),
    };
    if let Some(message) = refusal {
        if let Some(copies) = &mut s.settings_panel.own_copies {
            copies.answers.insert(teammate_id.to_owned(), Answer { message, changes: None });
        }
        return;
    }
    let Some(copies) = &s.settings_panel.own_copies else { return };
    let folder = copies.folder.clone();
    let manager = Manager::new(std::path::Path::new(&folder));
    match manager.remove(teammate_id, discard.as_deref()) {
        Ok(()) => reload(s, Some(folder)),
        Err(message) => {
            // Uncommitted work: named, so the person can keep it or delete exactly that. Only the refusal that says so is
            // that answer (index.ts:9745-9747 `WorktreeHasChangesError`); any other failure on a copy that happens to have
            // changes is shown as itself (index.ts:9749).
            let changes = manager
                .uncommitted(teammate_id)
                .ok()
                .filter(|c| !c.is_empty() && message == locust_core::worktrees::has_changes_message(c));
            if let Some(copies) = &mut s.settings_panel.own_copies {
                copies.answers.insert(teammate_id.to_owned(), Answer { message, changes });
            }
        }
    }
}

/// Like an unmounted or disabled WorktreeRow (WorktreeRow.tsx:49-70), a row from the old folder
/// or a question that has already been answered cannot remove a copy.
fn still_shown(s: &State, folder: &str, id: &str, discard: Option<&[String]>) -> bool {
    let Some(copies) = &s.settings_panel.own_copies else { return false };
    copies.folder == folder
        && copies.list.iter().any(|tree| tree.teammate_id == id)
        && copies.answers.get(id).and_then(|answer| answer.changes.as_deref()) == discard
}

fn name_of(s: &State, teammate_id: &str) -> String {
    s.teammates.iter().find(|t| t.id == teammate_id).map(|t| t.name.clone()).unwrap_or_else(|| teammate_id.to_owned())
}

/// A run is live in this copy: its teammate owns a running turn.
fn known_busy(s: &State, teammate_id: &str) -> Option<bool> {
    running_missions(s, false).ok().map(|missions| owns_running_mission(s, teammate_id, &missions))
}
pub(super) fn busy(s: &State, teammate_id: &str) -> bool {
    known_busy(s, teammate_id).unwrap_or(true)
}

fn owns_running_mission(s: &State, teammate_id: &str, missions: &[String]) -> bool {
    let Some(store) = &s.data else { return false };
    missions.iter().any(|mission| locust_core::people::owner_of(store, mission).as_deref() == Some(teammate_id))
}

/// The running turns asked of the engine now, for a press that deletes or replaces what they write. The list the window
/// draws from can still be missing a turn another window or the phone just started.
#[cfg(test)]
pub(super) fn running_now(s: &State) -> Result<Vec<String>, String> {
    running_missions(s, true)
}

fn running_missions(_s: &State, fresh: bool) -> Result<Vec<String>, String> {
    #[cfg(test)]
    if let Some(copies) = &_s.settings_panel.own_copies {
        if fresh && let Some(live) = &copies.fresh_fixture {
            return live.lock().unwrap().clone();
        }
        if let Some(live) = &copies.live_fixture {
            return Ok(live.lock().unwrap().clone());
        }
    }
    let engine = locust_core::engine_api::api();
    if fresh { engine.running_now() } else {
        crate::drawn_engine_presentation(_s).map(|answer| answer.running.clone())
            .ok_or_else(|| "The engine has not answered yet.".to_owned())
    }
}

/// The note under a row whose Remove found uncommitted work (Electron's WorktreeRow, word for word).
pub(super) fn changes_note(who: &str, branch: &str, changes: &[String]) -> String {
    let named: Vec<&str> = changes.iter().take(NAMED).map(String::as_str).collect();
    let more = changes.len().saturating_sub(named.len());
    let one = changes.len() == 1;
    format!(
        "{who}'s copy has {} uncommitted {} not on {branch}: {}{}. Removing it deletes {} for good.",
        changes.len(),
        if one { "change that is" } else { "changes that are" },
        named.join(", "),
        if more > 0 { format!(", and {more} more") } else { String::new() },
        if one { "it" } else { "them" }
    )
}

/// `.lc-ghostbutton` (shell.css:11272-11288 at 3f8b2e0b2): 32 high, 15 across, the control radius, a 1-point strong
/// edge on nothing, secondary words at `--lc-text-control` (14); under the pointer the strong hover surface and the
/// hover edge. `--danger` (shell.css:4025-4027) words it in red. Disabled it draws the same (no rule changes it) and
/// presses nothing. Every box is `border-box` (shell.css:11-14), so the words sit inside the edge as well as the 15,
/// and the 32 holds the edge: one element, its words centred in it.
fn ghost(l: &crate::look::controls::Look, key: String, words: &str, danger: bool, disabled: bool) -> El {
    let line = rune::text::measure(words, &[], l.ty.control, None).1;
    text(words.to_owned())
        .font(l.ty.control)
        .color(l.c(if danger { "red-text" } else { "text-secondary" }))
        .key(key)
        .h(32.0)
        .px(1.0 + 15.0)
        .py(((32.0 - line) / 2.0).max(0.0))
        .radius(l.t.px("radius-control"))
        .border(1.0, l.c("border-strong"))
        .hover(l.c("hover-surface-strong"))
        .hover_border(l.c("hover-border"))
        .cursor(rune::Cursor::Pointer)
        .role("button")
        .label(words.to_owned())
        .focusable(!disabled)
        .disabled(disabled)
}

// shell.css:2853–2864 and :26156–26189: a muted, unboxed dot tag, in sentence case.
fn own_copies_tag(l: &crate::look::controls::Look) -> El {
    let ink = l.c("text-muted");
    let ty = type_::SETTINGS_POLICY_TAG;
    let dot = 6.0;
    row().key("own-copies-tag").gap(6.0).center_y()
        .child(el().key("own-copies-tag-dot").w(dot).h(dot).radius(crate::look::shape::disc_radius(dot)).fill(ink)
            .offset(0.0, 0.05 * ty.line_px()).a11y_hidden())
        .child(text("OWN COPIES").key("own-copies-tag-words").label("OWN COPIES")
            .text_case(rune::TextCase::Sentence).font(ty).color(ink))
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let Some(copies) = &s.settings_panel.own_copies else { return el() };
    let note = match (&copies.reason, copies.list.is_empty()) {
        (Some(reason), _) => format!("{reason} A teammate with Own copy on cannot start until this is fixed."),
        (None, true) => "None yet. Turn Own copy on in a teammate's card and its next run makes one.".to_owned(),
        (None, false) => {
            "Removing one keeps its branch, with what was committed on it; uncommitted changes are named before anything is deleted.".to_owned()
        }
    };
    // Screens.tsx:2192–2199 `.lc-policyrow.lc-policyrow--stack`: a row that wraps (shell.css:3977–3979), its tag,
    // note and list 12 apart either way (`.lc-policyrow` gap `--lc-space-5`, shell.css:12333–12336) and from the top
    // (`align-items: flex-start`); 11 above and below in Settings (shell.css:25783–25787), whose card paints the hairline.
    let mut column = row()
        .key("own-copies")
        .w_full()
        .flex_wrap()
        .items_start()
        .gap(l.t.px("space-5"))
        .py(11.0)
        .child(own_copies_tag(&l))
        .child(crate::settings_panel::components::note(&l, note).key("own-copies-receipt"));
    // `.lc-worktreelist` (shell.css:3981-3987): the cards 2 apart (`--lc-space-1`), 4 under what is above
    // (`--lc-space-2`).
    // `flex-basis: 100%`: the list always takes a line of its own.
    let mut list = col().key("own-copy-list").w_full().gap(l.t.px("space-1")).mt(l.t.px("space-2"));
    for tree in &copies.list {
        let id = tree.teammate_id.clone();
        let who = name_of(s, &id);
        let answer = copies.answers.get(&id);
        let known = known_busy(s, &id);
        let in_use = known == Some(true);
        // `.lc-worktreerow` (shell.css:3989-3994): the name, the branch and the actions on 1 : 1.4 : their own width, 6
        // apart; the name in primary at the body's 13.5, the branch muted at 11 in the code font, on one line, its
        // folder on hover (WorktreeRow.tsx:51).
        let mut line = row()
            .key(format!("own-copy-{id}"))
            .w_full()
            .gap(l.t.px("space-3"))
            .center_y()
            .child(row().key(format!("own-copy-who-{id}")).grow(1.0).min_w(0.0).child(text(who.clone()).font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING)).color(l.c("text-primary")).truncate()))
            .child(
                row()
                    .key(format!("own-copy-branch-{id}"))
                    .grow(1.4)
                    .min_w(0.0)
                    .child(text(tree.branch.clone()).font(type_::WORKTREE_BRANCH).color(l.c("text-muted")).truncate())
                    // WorktreeRow.tsx:51: the folder is a title, not the branch's spoken name.
                    .help(tree.path.clone()),
            );
        match answer.and_then(|a| a.changes.clone()) {
            None => {
                let remove_id = id.clone();
                let folder = copies.folder.clone();
                let mut button = ghost(&l, format!("own-copy-remove-{id}"), if in_use { "In use" } else { "Remove" }, false, known != Some(false))
                    .help(if in_use { "A run is live in this worktree".to_owned() } else if known.is_none() {
                        "The engine has not answered yet.".into()
                    } else { format!("Remove the worktree; the branch {} stays", tree.branch) });
                if known == Some(false) {
                    button = button.on_press(move |s: &mut State| {
                        if still_shown(s, &folder, &remove_id, None) {
                            remove(s, &remove_id, None);
                        }
                    });
                }
                line = line.child(button);
            }
            Some(changes) => {
                let keep_id = id.clone();
                let drop_id = id.clone();
                let keep_folder = copies.folder.clone();
                let drop_folder = copies.folder.clone();
                let kept = changes.clone();
                // `.lc-worktreerow__confirm` (shell.css:4013-4016): the two answers 4 apart, a group named for whose copy.
                line = line.child(
                    row()
                        .key(format!("own-copy-confirm-{id}"))
                        .gap(l.t.px("space-2"))
                        .role("group")
                        .label(format!("Remove {who}'s copy"))
                        .child(ghost(&l, format!("own-copy-keep-{id}"), "Keep it", false, false).on_press(move |s: &mut State| {
                            if still_shown(s, &keep_folder, &keep_id, Some(&kept)) {
                                if let Some(c) = &mut s.settings_panel.own_copies {
                                    c.answers.remove(&keep_id);
                                }
                            }
                        }))
                        .child(
                            ghost(&l, format!("own-copy-delete-{id}"), "Delete the changes and remove", true, false)
                                .on_press(move |s: &mut State| {
                                    if still_shown(s, &drop_folder, &drop_id, Some(&changes)) {
                                        remove(s, &drop_id, Some(changes.clone()));
                                    }
                                }),
                        ),
                );
            }
        }
        // In Settings the card has no edge and the control fill (`.lc-settingcard .lc-worktreerow`, shell.css:12549-
        // 12552), the card radius (tokens.css:585) and 4 by 6 of padding (shell.css:3995).
        let mut card = col()
            .key(format!("own-copy-card-{id}"))
            .w_full()
            .gap(l.t.px("space-3"))
            .py(l.t.px("space-2"))
            .px(l.t.px("space-3"))
            .radius(l.t.px("radius-card"))
            .fill(l.c("bg-control"))
            .child(line);
        if let Some(a) = answer {
            // `.lc-worktreerow__note` (shell.css:4018-4023): across the card, secondary at 13; a status beside the
            // confirmation, an alert for anything else (WorktreeRow.tsx:73).
            let said = match &a.changes {
                Some(changes) => changes_note(&who, &tree.branch, changes),
                None => a.message.clone(),
            };
            card = card.child(
                text(said)
                    .font(type_::BODY)
                    .color(l.c("text-secondary"))
                    .w_full()
                    .wrap()
                    .key(format!("own-copy-note-{id}"))
                    .role(if a.changes.is_some() { "status" } else { "alert" }),
            );
        }
        list = list.child(card);
    }
    if !copies.list.is_empty() {
        column = column.child(list);
    }
    column
}

#[cfg(test)]
#[path = "own_copies_live_tests.rs"]
mod live_tests;

#[cfg(test)]
#[path = "own_copies_row_tests.rs"]
mod row_tests;
