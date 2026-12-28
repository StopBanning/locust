//! Settings' project folder (Electron Screens.tsx:2110–2210 at 3dd0bca2).
use super::*;
use crate::look::controls::Look;
use std::path::{Path, PathBuf};

const WARN: &str = "New conversations start in the folder you choose. Anything running keeps going in its own folder.";
const PICK: &str = "Choose the folder your teammates work in";
// Screens.tsx:2125–2133. Native's old fold first said there was no folder picker.
const MORE_WORDS: &[&str] = &[
    "Changing the folder changes where new conversations start. Anything running keeps going in its own folder.",
    "A notes file named LOCUST.md at the folder’s root is given to every teammate, on every AI agent, before each run. A teammate with Own copy on works in its own copy of the folder (a git worktree of its repository), kept under .locust/worktrees. Each turn it finishes is saved on its branch as a commit; Review changes in its conversation shows them and lands them on your branch as one commit of yours. Removing one here keeps its branch.",
];

#[derive(Default)]
pub(super) struct ProjectFolder {
    brief: Option<(String, Option<locust_core::teammate_setup::LocustMdSetup>)>,
    notice: Option<String>,
    generation: u64,
}

pub(super) fn reload(s: &mut State) {
    // Do not read the project from the child conversation or the profile's own directory.
    let folder = active_project_folder(s);
    s.settings_panel.project_folder.brief = folder.map(|folder| {
        let brief = locust_core::teammate_setup::read_workspace_brief(Path::new(&folder), None);
        (folder, brief)
    });
    s.settings_panel.project_folder.notice = None;
    let current = &mut s.settings_panel.project_folder.generation;
    *current = current.wrapping_add(1);
}

fn folder_is_current(s: &State, folder: Option<&str>) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings)
        && shown_page(s) == Some(SettingsPageId::Workspace)
        && active_project_folder(s).as_deref() == folder
}

fn choose(s: &mut State, tx: &mut Tx, folder: Option<String>, generation: u64) {
    if s.settings_panel.project_folder.generation != generation || !folder_is_current(s, folder.as_deref()) {
        return;
    }
    if s.data.is_none() {return;}
    s.settings_panel.project_folder.notice = None;
    if crate::restored_folders_card::scan_for_settings(s,folder.clone(),generation) {return;}
    choose_after_restore(s,tx,folder,generation);
}

pub(crate) fn choose_after_restore(s:&mut State,tx:&mut Tx,folder:Option<String>,generation:u64) {
    if s.settings_panel.project_folder.generation != generation || !folder_is_current(s, folder.as_deref()) {return;}
    let Some(root) = s.data.as_ref().map(|store| store.root().to_path_buf()) else { return };
    let options = rune::FileDialogOptions {
        title: PICK.into(),
        directory: folder.as_deref().map(PathBuf::from).or_else(locust_core::home_folder::path),
        ..Default::default()
    }.accept_label("Work here");
    tx.open_folder(options, move |s: &mut State, answer, tx| {
        if s.settings_panel.project_folder.generation != generation || !folder_is_current(s, folder.as_deref()) {
            return;
        }
        if !s.data.as_ref().is_some_and(|store| store.root() == root.as_path()) { return; }
        let path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(_) => {
                s.settings_panel.project_folder.notice = Some("The folder could not be chosen. The workspace is unchanged.".into());
                return;
            }
        };
        let Ok(real) = path.canonicalize() else {
            s.settings_panel.project_folder.notice = Some("The chosen folder could not be saved.".into());
            return;
        };
        let Some(path_text) = real.to_str() else {
            s.settings_panel.project_folder.notice = Some("The chosen folder could not be saved.".into());
            return;
        };
        let exe = std::env::current_exe().ok();
        let install = real_install_folder(exe.as_deref());
        if locust_core::workspace_launch::is_inside_directory(path_text, install.as_deref(), cfg!(windows)) {
            s.settings_panel.project_folder.notice = Some("That is where Locust itself is installed. Pick a project folder instead.".into());
            return;
        }
        if !real.is_dir() {
            s.settings_panel.project_folder.notice = Some("The chosen folder could not be saved.".into());
            return;
        }
        // Main's current workspace: switch in place, do not stop a run or relocate any stored data.
        // Electron main/index.ts:5518–5556; App.tsx:7272–7281. The visible Electron warning above is older.
        #[cfg(not(test))]
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        #[cfg(test)]
        let now = "2026-11-08T16:24:00.000Z".to_owned();
        // App.tsx:7275–7280: the one folder switch clears the shown conversation, its focus and carry.
        match crate::pages::open_project_folder(s, &real, &now, tx) {
            Ok(()) => {
                let project = s.home.folder_path.clone().expect("successful workspace switch");
                let ws = workspace_settings::workspace_id_for(Path::new(&project));
                let command = s.settings_panel.settings.check_commands.get(&ws).cloned().unwrap_or_default();
                s.settings_panel.check_command.replace_text(command);
                crate::own_copies::reload(s, Some(project));
                reload(s);
            }
            Err(_) => s.settings_panel.project_folder.notice = Some("The chosen folder could not be saved.".into()),
        }
    });
}

// shell.css:686–704,710–713. The boxed control is 30px border-box, 12px inline padding and 13px text.
fn action(l: &Look, key: &str, words: &str, disabled: bool) -> El {
    row().key(key.to_owned()).center().h(30.0).px(l.t.px("space-5") + 1.0)
        .border(1.0, l.c("border-control")).radius(l.t.px("radius-control"))
        .fill(l.c("bg-control")).hover(l.c("hover-surface")).hover_border(l.c("hover-border"))
        .focus_ring(3.0, 0.0, l.c("focus-glow")).role("button").label(words.to_owned())
        .opacity(if disabled {0.5} else {1.0}).opacity_motion(rune::Anim::INSTANT).focusable(!disabled).disabled(disabled)
        .child(text(words.to_owned()).font(type_::BODY).color(l.c("text-secondary")))
}

pub(crate) fn folder_row(s: &State, l: &Look, folder: Option<String>) -> El {
    let missing = folder.is_none();
    let (label, words) = match folder.as_deref() {
        Some(path) => (if s.home.folder_invented {"Teammates work in a folder Locust made"} else {"Teammates work in"}, path),
        None => ("No folder chosen", "Pick a project folder before the first mission."),
    };
    let label_style = type_::FACT_LABEL;
    let generation = s.settings_panel.project_folder.generation;
    row().key("settings-project-folder-row").w_full().gap(l.t.px("space-4")).center_y().py(11.0)
        .child(col().grow(1.0).shrink().min_w(0.0).gap(l.t.px("space-1"))
            // shell.css:3440–3459 and 25927–25986: the path is mono, but label overrides are not.
            .child(text(label).font(label_style).color(l.c("text-secondary")).wrap())
            .child(text(words.to_owned()).key("settings-project-path")
                .font(if missing { type_::BODY_INHERITED } else { type_::BODY_INHERITED.mono() })
                .color(l.c("text-primary")).wrap_anywhere()))
        .child(action(l, "settings-project-choose", if missing {"Choose folder"} else {"Change"}, s.data.is_none())
            .help(if missing {PICK} else {"Choose another folder for new conversations."})
            .on_press_tx(move |s: &mut State, tx| choose(s, tx, folder.clone(), generation)))
}

fn line(l: &Look, key: &str, row: El) -> El {
    // shell.css:25795–25807; the border is at the top, not around this row.
    col().w_full().key(key.to_owned())
        .child(el().w_full().h(1.0).fill(l.c("text-primary").alpha(0.08)))
        .child(row.py(11.0))
}

fn tag(l: &Look, words: &str) -> El {
    // shell.css:26156–26189; a 6px dot painted back at 3px, not a pill.
    row().center_y().gap(6.0).child(el().w(6.0).h(6.0).radius(crate::look::shape::PROJECT_FOLDER_SETTINGS_TAG_CORNER).fill(l.c("text-muted")))
        .child(text(words.to_owned()).font(rune::TextStyle { weight: 500.0, ..type_::LABEL }).color(l.c("text-muted")))
}

fn brief_row(l: &Look, brief: Option<&locust_core::teammate_setup::LocustMdSetup>) -> El {
    let words = match brief {
        None => "None in this folder. Add a notes file named LOCUST.md at its root and every teammate, on every AI agent, is given it before each run.".to_owned(),
        Some(info) => format!("{} line{} briefed to every teammate before each run{}.", info.lines,
            if info.lines == 1 { "" } else { "s" },
            if info.truncated {
                " — longer than 200 lines, so the rest is not loaded. Put long checklists in files of their own and name them in LOCUST.md; a teammate reads one when it applies"
            } else { "" }),
    };
    line(l, "settings-project-brief",
        row().w_full().items_baseline().gap(l.t.px("space-5")).child(tag(l, "Locust.md"))
            .child(components::note(l, words).grow(1.0).shrink()))
}

/// The folder Locust is installed in, as its real path. The pick is held against it as a real path
/// (`canonicalize` above), so a link anywhere in the install folder's path (an app run from a linked
/// folder) must not let the install folder through.
fn real_install_folder(exe: Option<&Path>) -> Option<String> {
    let dir = locust_core::workspace_launch::startup_install_directory(exe)?;
    Some(std::fs::canonicalize(&dir).ok().and_then(|real| real.to_str().map(str::to_owned)).unwrap_or(dir))
}

// Write just one workspace entry. workspace_settings::save fills absent keys from the old
// document, so it resurrects the last command or count if a UI first removes it from an in-memory map.
fn write_check_entry(
    store: &locust_core::store::Store, field: &str, ws: &str, next: Option<serde_json::Value>,
    still_saved: impl FnOnce(&workspace_settings::WorkspaceSettings) -> bool,
) -> Result<workspace_settings::WorkspaceSettings, String> {
    use serde_json::json;
    let lock = locust_core::people::hold_writes_for(store)?;
    let mut team = locust_core::people::team_locked(store)?;
    if !still_saved(&workspace_settings::parse_settings(&team["settings"])) {
        return workspace_settings::load(store);
    }
    if team["settings"].is_null() { team["settings"] = json!({}); }
    let settings = team["settings"].as_object_mut().ok_or("The team's settings could not be read.")?;
    let field = settings.entry(field).or_insert_with(|| json!({}));
    let map = field.as_object_mut().ok_or("The folder’s check settings could not be read.")?;
    if let Some(next) = next { map.insert(ws.to_owned(), next); }
    else { map.remove(ws); }
    store.save_json("teammates.json", &team)?;
    drop(lock);
    workspace_settings::load(store)
}

fn set_check(s: &mut State, folder: &str, ws: &str, before: &str) {
    if !folder_is_current(s, Some(folder)) {
        return;
    }
    let old = s.settings_panel.settings.check_commands.get(ws).map(String::as_str).unwrap_or_default();
    let next = s.settings_panel.check_command.text.trim();
    if old != before || next == old {
        return;
    }
    let next = if next.is_empty() { Some(String::new()) } else { locust_core::edit_check::parsed_check_command(next) };
    let Some(next) = next else {
        s.settings_panel.error = "A check is one line, and shorter than this one. Nothing was saved.".into();
        return;
    };
    let Some(store) = s.data.as_ref() else { return };
    // Write Native's store only, merging the one field into the current on-disk workspace settings.
    // The preserved Electron settings seed remains read-only (workspace_settings.rs:248–317).
    let result = write_check_entry(store, "checkCommands", ws,
        (!next.is_empty()).then(|| serde_json::json!(next)),
        |settings| settings.check_commands.get(ws).map(String::as_str).unwrap_or_default() == before);

    match result {
        Ok(settings) => {
            let saved = settings.check_commands.get(ws).cloned().unwrap_or_default();
            // App.tsx:1764–1780: a check receipt owns its own map, not
            // another Settings control's possibly pending choice.
            s.settings_panel.settings.check_commands = settings.check_commands;
            if saved == next {
                s.settings_panel.check_command.replace_text(saved);
                s.settings_panel.error.clear();
            } else {
                // Another window's command is under it now. The next press is a choice made knowing that.
                s.settings_panel.error = "This check was changed somewhere else, so yours was not saved. Press Save again to use yours.".into();
            }
        }
        Err(reason) => s.settings_panel.error = reason,
    }
}

fn set_fixes(s: &mut State, folder: &str, ws: &str, before: Option<u32>, next: Option<u32>) {
    if !folder_is_current(s, Some(folder)) || before == next {
        return;
    }
    let panel = &s.settings_panel.settings;
    if panel.check_fixes.get(ws).copied() != before
        || (next.is_some() && before.is_none() && !panel.check_commands.contains_key(ws))
    {
        return;
    }
    let Some(store) = s.data.as_ref() else { return };
    let result = write_check_entry(store, "checkFixes", ws, next.map(|n| serde_json::json!(n)),
        |settings| settings.check_fixes.get(ws).copied() == before
            && (next.is_none() || before.is_some() || settings.check_commands.contains_key(ws)));

    match result {
        Ok(settings) => {
            // A fix-count receipt must not roll back another control.
            s.settings_panel.settings.check_fixes = settings.check_fixes;
            s.settings_panel.error.clear();
        }
        Err(reason) => s.settings_panel.error = reason,
    }
}

// shell.css:3624–3649,3679–3683. These are the numeric segments, not the UI-face word segments.
fn numeric_choice(l: &Look, key: String, n: u32, selected: bool) -> El {
    // shell.css:3679–3683, tokens.css:565: code font, 11.5px tabular figures.
    let style = rune::TextStyle { weight: 500.0, ..type_::SIDEBAR_MONO_CAPTION }
        .family(l.ty.mono.family).features("'tnum' 1");
    let ink = l.c(if selected { "text-primary" } else { "text-muted" });
    let mut cell = row().key(key).center().hover_group().role("radio").checked(selected)
        .focusable(true).focus_ring(1.0, 0.0, l.c("focus-ring")).min_w(34.0).h(24.0)
        .px(l.t.px("space-5")).radius(crate::look::shape::PROJECT_FOLDER_SETTINGS_NUMERIC_CHOICE_CELL)
        .child(text(n.to_string()).font(style).color(ink).group_color(l.c(if selected { "text-primary" } else { "text-secondary" })));
    if selected {
        cell = cell.fill(l.c("segment-thumb"));
        for shadow in l.t.shadows("segment-thumb-shadow") {
            cell = cell.box_shadow(shadow);
        }
    } else {
        cell = cell.hover(l.c("hover-surface"));
    }
    cell
}

fn check_row(s: &State, l: &Look, folder: &str) -> El {
    use locust_core::edit_check::{DEFAULT_CHECK_FIXES, MAX_CHECK_FIXES};
    let ws = workspace_settings::workspace_id_for(Path::new(folder));
    let panel = &s.settings_panel;
    let saved = panel.settings.check_commands.get(&ws).cloned().unwrap_or_default();
    let draft = panel.check_command.text.trim();
    let changed = draft != saved;
    let has = !saved.is_empty();
    let tries = panel.settings.check_fixes.get(&ws).copied();
    let save_label = if draft.is_empty() && has { "Turn off" } else { "Save" };
    let submit = {
        let (folder, ws, saved) = (folder.to_owned(), ws.clone(), saved.clone());
        move |s: &mut State| set_check(s, &folder, &ws, &saved)
    };
    let choice = |label: &str, key: &str, next, no_check| {
        let (folder, ws) = (folder.to_owned(), ws.clone());
        let checked = tries == next;
        components::segmented_choice(l, key, label, checked).label(chosen_label(label, checked))
            // CSS transitions ground and border only (shell.css:686–713); disabled opacity lands immediately.
            .disabled(no_check).focusable(!no_check).opacity(if no_check {0.5} else {1.0})
            .opacity_motion(rune::Anim::INSTANT)
            .on_press(move |s: &mut State| set_fixes(s, &folder, &ws, tries, next))
    };
    let can_start = has || tries.is_some();
    let on = if can_start {
        choice("Send it back to fix", "settings-check-fix-on", Some(tries.unwrap_or(DEFAULT_CHECK_FIXES)), false)
            .label(chosen_label("Send it back to fix", tries.is_some()))
    } else {
        choice("Send it back to fix", "settings-check-fix-on", Some(DEFAULT_CHECK_FIXES), true).help("Save a check first.")
    };
    let mut ways = row().w_full().flex_wrap().center_y().gap(l.t.px("space-3"))
        .child(components::note(l, "When it fails"))
        .child(components::segmented(l, "settings-check-fix-options", "When it fails", [
            choice("Show me", "settings-check-fix-off", None, false),
            on,
        ]));
    if let Some(tries) = tries {
        ways = ways.child(components::note(l, "at most"))
            .child(components::segmented(l, "settings-check-fix-count", "at most",
                (1..=MAX_CHECK_FIXES).map(|n| {
                    let (folder, ws) = (folder.to_owned(), ws.clone());
                    numeric_choice(l, format!("settings-check-fix-{n}"), n, n == tries)
                        .label(chosen_label(&format!("{n} {}", if n == 1 { "fix" } else { "fixes" }), n == tries))
                        .on_press(move |s: &mut State| set_fixes(s, &folder, &ws, Some(tries), Some(n)))
                })))
            .child(components::note(l, if tries == 1 { "fix" } else { "fixes" }));
    }
    line(l, "settings-project-check", col().w_full().gap(l.t.px("space-5"))
        .child(tag(l, "Check after edits"))
        .child(components::note(l, "A command Locust runs in a teammate's folder after a turn that changed files, such as npm test. Only failures that were not there at the last check count. Set here only: a project never chooses its own."))
        .child(row().w_full().gap(l.t.px("space-3")).center_y()
            .child(text_input(&panel.check_command, type_::COMPOSER_CHIP.mono()).key("settings-check-command")
                .single_line().label("Check after edits").h(34.0).px(11.0).py((34.0 - type_::COMPOSER_CHIP.line_px()) * 0.5)
                .grow(1.0).shrink().min_w(0.0).radius(l.t.px("radius-button")).border(1.0,l.c("border-card"))
                .fill(l.c("bg-raised")).color(l.c("text-primary")).placeholder("npm test",l.c("text-muted"))
                .on_edit(|s: &mut State| &mut s.settings_panel.check_command)
                .on_submit({ let submit = submit.clone(); move |s: &mut State, _: &mut Tx| submit(s) }))
            .child(action(l, "settings-check-save", save_label, !changed).on_press(submit)))
        .child(col().w_full().gap(l.t.px("space-2")).child(ways)
            .child(components::note(l, check_fix_note(has, tries)).key("settings-check-fix-note"))))
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let l = Look::of(p);
    let folder = active_project_folder(s);
    let mut card = col().w_full().child(folder_row(s, &l, folder.clone()));
    if let Some(note) = &s.settings_panel.project_folder.notice {
        card = card.child(components::note(&l, note.clone()).role("alert"));
    }
    if let Some(folder) = folder.as_deref() {
        card = card.child(components::note(&l, WARN).key("settings-project-warns").pb(l.t.px("space-4")));
        if let Some((_, brief)) = s.settings_panel.project_folder.brief.as_ref().filter(|(from, _)| from == folder) {
            card = card.child(brief_row(&l, brief.as_ref()));
        }
        card = card.child(check_row(s, &l, folder));
        if s.settings_panel.own_copies.as_ref().is_some_and(|copies| copies.folder == folder) {
            card = card.child(el().w_full().h(1.0).fill(l.c("text-primary").alpha(0.08)))
                .child(crate::own_copies::section(s, p));
        }
    }
    col().key(section_key("Project folder")).w_full().pb(14.0)
        .child(first_section_heading("Project folder", p))
        .child(components::setting_lede(&l, "settings-project-lede", PROJECT_FOLDER_LEDE).pretty_lines().mb(10.0))
        .child(crate::how_it_works::fold(&l, &s.settings_panel.folds, "project-folder", MORE_WORDS, |s: &mut State| {
            if folder_is_current(s, active_project_folder(s).as_deref()) {
                s.settings_panel.folds.toggle("project-folder");
            }
        }))
        // shell.css:25890–25910: first section's inner card, two points block padding.
        .child(components::settings_box(&l, "settings-project-card", card).py(2.0))
}

#[cfg(test)]
#[path = "project_folder_settings_tests.rs"]
mod tests;
