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
    let Some(copies) = &s.settings_panel.own_copies else { return };
    let key = (copies.folder.clone(), teammate_id.to_owned());
    if s.own_copy_removals.contains_key(&key) { return; }
    let store = s.data.clone();
    #[cfg(test)]
    let fresh = copies.fresh_fixture.clone();
    #[cfg(test)]
    let live = copies.live_fixture.clone();
    let job = Latest::default().own_workers();
    if let Some(wake) = &s.send_waker { job.set_waker(wake.clone()); }
    let (folder, id) = key.clone();
    job.request((folder, id, discard, store), move |(folder, id, discard, store)| {
        // WorktreeRow.tsx:37–45,53–65; index.ts:9768–9778. The row
        // stays disabled until its own fresh engine and git answer.
        #[cfg(test)]
        let running = if let Some(fresh) = fresh {
            fresh.lock().unwrap().clone()
        } else if let Some(live) = live {
            Ok(live.lock().unwrap().clone())
        } else { locust_core::engine_api::api().running_now() };
        #[cfg(not(test))]
        let running = locust_core::engine_api::api().running_now();
        let refusal = match running {
            Ok(missions) if store.as_ref().is_some_and(|store| missions.iter().any(|mission|
                locust_core::people::owner_of(store, mission).as_deref() == Some(id.as_str()))) =>
                Some("A run is live in that worktree. Stop it first.".into()),
            Ok(missions) if !missions.is_empty() && store.is_none() => Some("That worktree could not be removed.".into()),
            Ok(_) => None,
            Err(_) => Some("That worktree could not be removed.".into()),
        };
        if let Some(message) = refusal { return Err(Answer { message, changes: None }); }
        let manager = Manager::new(std::path::Path::new(&folder));
        manager.remove(&id, discard.as_deref()).map_err(|message| {
            let changes = manager.uncommitted(&id).ok()
                .filter(|c| !c.is_empty() && message == locust_core::worktrees::has_changes_message(c));
            Answer { message, changes }
        })
    });
    s.own_copy_removals.insert(key, job);
}

pub(super) fn poll_remove(s: &mut State) -> bool {
    let answers: Vec<_> = s.own_copy_removals.iter().filter_map(|(key, job)| {
        // Check settlement before taking the answer. A worker can land
        // between separate take() and is_pending() calls; it is not a refusal.
        if job.is_pending() { return None; }
        let answer = job.take().unwrap_or_else(|| Err(Answer {
            message: "That worktree could not be removed.".into(), changes: None,
        }));
        Some((key.clone(), answer))
    }).collect();
    let changed = !answers.is_empty();
    for ((folder, id), answer) in answers {
        s.own_copy_removals.remove(&(folder.clone(), id.clone()));
        // A late receipt cannot overwrite the list for a newly opened folder.
        if let Some(copies) = s.settings_panel.own_copies.as_mut().filter(|copies| copies.folder == folder) {
            match answer {
                Ok(()) => {
                    copies.list.retain(|tree| tree.teammate_id != id);
                    copies.answers.remove(&id);
                }
                Err(answer) => { copies.answers.insert(id, answer); }
            }
        }
    }
    changed
}

/// Like an unmounted or disabled WorktreeRow (WorktreeRow.tsx:49-70), a row from the old folder
/// or a question that has already been answered cannot remove a copy.
fn still_shown(s: &State, folder: &str, id: &str, discard: Option<&[String]>) -> bool {
    let Some(copies) = &s.settings_panel.own_copies else { return false };
    copies.folder == folder
        && !s.own_copy_removals.contains_key(&(folder.to_owned(), id.to_owned()))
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
        .cursor(if disabled { rune::Cursor::Default } else { rune::Cursor::Pointer })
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
        let working = s.own_copy_removals.contains_key(&(copies.folder.clone(), id.clone()));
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
                let mut button = ghost(&l, format!("own-copy-remove-{id}"), if in_use { "In use" } else { "Remove" }, false, known != Some(false) || working)
                    .help(if in_use { "A run is live in this worktree".to_owned() } else if known.is_none() {
                        "The engine has not answered yet.".into()
                    } else { format!("Remove the worktree; the branch {} stays", tree.branch) });
                if known == Some(false) && !working {
                    button = button.on_press(move |s: &mut State| {
                        if still_shown(s, &folder, &remove_id, None) {
                            remove(s, &remove_id, None);
                        }
                    });
                }
                line = line.child(if known == Some(false) && !working { button } else { button.hit() });
            }
            Some(changes) => {
                let keep_id = id.clone();
                let drop_id = id.clone();
                let keep_folder = copies.folder.clone();
                let drop_folder = copies.folder.clone();
                let kept = changes.clone();
                // WorktreeRow.tsx:63–67 disables both answers while this exact row works.
                let keep = ghost(&l, format!("own-copy-keep-{id}"), "Keep it", false, working);
                let drop = ghost(&l, format!("own-copy-delete-{id}"), "Delete the changes and remove", true, working);
                let keep = if working { keep.hit() } else { keep.on_press(move |s: &mut State| {
                    if still_shown(s, &keep_folder, &keep_id, Some(&kept)) {
                        if let Some(c) = &mut s.settings_panel.own_copies { c.answers.remove(&keep_id); }
                    }
                }) };
                let drop = if working { drop.hit() } else { drop.on_press(move |s: &mut State| {
                    if still_shown(s, &drop_folder, &drop_id, Some(&changes)) { remove(s, &drop_id, Some(changes.clone())); }
                }) };
                line = line.child(row().key(format!("own-copy-confirm-{id}")).gap(l.t.px("space-2"))
                    .role("group").label(format!("Remove {who}'s copy")).child(keep).child(drop));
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

#[cfg(test)]
pub(crate) fn wait_for_remove_test(s: &mut State) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !s.own_copy_removals.is_empty() {
        poll_remove(s);
        assert!(std::time::Instant::now() < deadline, "copy removal did not answer");
        std::thread::yield_now();
    }
}
