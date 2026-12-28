use super::*;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};
#[derive(Default)]
pub(super) struct Panel {
    pub open: bool,
    pub was_running: bool,
    pub folder: PathBuf,
    pub diff: Option<Result<changes::Folder, String>>,
    pub folded: HashSet<usize>,
    /// The beside pane keeps a disclosure with its path across a Git reread.
    folded_paths: HashSet<String>,
    pub expanded: HashSet<usize>,
    /// Open context folds keyed by (file, hunk, first-hidden-row index), matching Electron per-segment folds.
    pub contexts: HashSet<(usize, usize, usize)>,
    /// Markdown files currently shown as line diffs instead of word passages (`FileViewer.tsx::asLines`).
    pub as_lines: HashSet<usize>,
    /// Selected earlier turn index per file path (`FileViewer.tsx::showing`).
    pub file_turn: HashMap<String, usize>,
    history: HashMap<String, PickedVersion>,
    history_revision: u64,
    /// Per-file toggle to show what that earlier turn changed rather than the rebuilt file (`FileViewer.tsx::asChange`).
    pub file_turn_as_change: HashSet<String>,
    pub files: bool,
    /// Collapsed folder paths in the file tree (`prefix/name/`).
    pub closed_folders: HashSet<String>,
    pub records: Vec<(String, serde_json::Value)>,
    pub asking: Option<String>,
    pub result: Option<String>,
    /// The header's More menu.
    pub menu: bool,
    /// Walk me through it (ChangesPanel.tsx, 0.771): asked, shown, or why not. Ended by closing it, another commit
    /// picked, the change read again, or a turn that may change it.
    pub walk: Option<Walk>,
    walk_owner: Option<WalkOwner>,
}

#[derive(Default)]
struct PickedVersion {
    source: crate::draw_cache::DiskValue<Option<String>>,
    turns: Vec<locust_core::file_versions::FileTurn>,
    revision: Option<u64>,
    showing: Option<usize>,
    rebuilt: Option<locust_core::file_versions::Reversed>,
}

impl Panel {
    pub(super) fn invalidate_history_turns(&mut self) {
        self.history_revision = self.history_revision.wrapping_add(1);
    }
}

/// Pick/poll work, not a paint callback. A patch/disk change recomputes only the
/// selected version. A stable poll stats it but never rereads or reverses the file.
fn refresh_history(s: &mut State) -> bool {
    let Some(panel) = active(s).then_some(&mut s.changes) else {
        return false;
    };
    let items = s.ledger.as_ref().map(|pane| pane.items.as_slice()).unwrap_or(&[]);
    let workspace = panel.folder.to_str().filter(|p| !p.is_empty());
    panel.history.retain(|path, _| panel.file_turn.contains_key(path));
    let mut changed = false;
    for (path, &index) in &panel.file_turn {
        let version = panel.history.entry(path.clone()).or_default();
        let mut turns_changed = false;
        if version.revision != Some(panel.history_revision) {
            let fresh = locust_core::file_versions::file_turns_from_items(items, path, workspace);
            turns_changed = version.turns != fresh;
            version.turns = fresh;
            version.revision = Some(panel.history_revision);
        }
        let showing = (index < version.turns.len()).then_some(index);
        let read = showing.is_some() && !panel.folder.as_os_str().is_empty() && {
            let full = panel.folder.join(path);
            version.source.refresh(std::slice::from_ref(&full), || std::fs::read_to_string(&full).ok())
        };
        if read || turns_changed || version.showing != showing {
            version.showing = showing;
            version.rebuilt = showing
                .zip(version.source.value().as_deref())
                .map(|(i, now)| locust_core::file_versions::file_as_it_was(now, &version.turns, i));
            changed = true;
        }
    }
    changed
}

pub(super) enum Walk {
    Asking,
    Shown(locust_core::walkthrough::Walkthrough),
    Failed(String),
}

/// A folder can stay open while the shown conversation changes. A
/// walkthrough is the recorded turn's answer, not a shared folder note.
#[derive(Clone, PartialEq, Eq)]
struct WalkOwner {
    teammate: String,
    conversation: String,
    mission: String,
    folder: PathBuf,
}

fn walk_owner(s: &State) -> Option<WalkOwner> {
    let (teammate, conversation) = selected_conversation(s)?;
    let conversation = conversation.conversation_id.clone()?;
    let mission = s.ledger.as_ref().map(|pane| pane.snapshot.tip.clone()).filter(|id| !id.is_empty())
        .unwrap_or_else(|| conversation.clone());
    Some(WalkOwner { teammate: teammate.id.clone(), conversation, mission, folder: s.changes.folder.clone() })
}

/// Test/drawing fixtures have no admitted worker; every real press records
/// an owner, and only that exact conversation and turn may display the result.
fn walk_here(s: &State) -> Option<&Walk> {
    if s.changes.walk_owner.as_ref().is_some_and(|owner| walk_owner(s).as_ref() != Some(owner)) {
        return None;
    }
    s.changes.walk.as_ref()
}

/// The walk's answer: the folder it was asked in, and the walkthrough or why not.
pub(super) type WalkAnswer = (PathBuf, Result<locust_core::walkthrough::Walkthrough, String>);

/// App.tsx:11371–11378 supplies walkWith only for a recorded conversation; ChangesPanel.tsx:131
/// requires read files and no active or displayed walk. Recheck those conditions on the press, too.
fn walk_target(s: &State) -> Option<(&Teammate, &str)> {
    let (teammate, conversation) = selected_conversation(s)?;
    let id = conversation.conversation_id.as_deref()?;
    (matches!(&s.changes.diff, Some(Ok(diff)) if !diff.files.is_empty())
        && matches!(walk_here(s), None | Some(Walk::Failed(_))))
        .then_some((teammate, id))
}

/// The conversation on screen's teammate goes through the change shown, read-only, off the window's thread.
fn walk_through(s: &mut State) {
    let Some(_) = walk_target(s) else { return };
    let Some(owner) = walk_owner(s) else { return };
    let mission = owner.mission.clone();
    let items = s.ledger.as_ref().map(|pane| pane.items.as_slice()).unwrap_or(&[]);
    let asks = crate::commit_panel::draft_asks_from(items);
    // What it said when it finished: the conversation's latest final answer.
    let said = items.iter().rev().find_map(|item| match item {
        ledger::Item::Assistant { text, r#final: true, .. } => Some(text.clone()),
        _ => None,
    });
    let folder = s.changes.folder.clone();
    let sha = match &s.changes.diff {
        Some(Ok(diff)) if diff.showing != "all" => Some(diff.showing.clone()),
        _ => None,
    };
    s.changes.walk_owner = Some(owner);
    s.changes.walk = Some(Walk::Asking);
    s.walk_job.request((folder, sha, asks, said, mission), |(folder, sha, asks, said, mission)| {
        let answer = locust_core::walkthrough::walk_recorded(locust_core::engine_api::api(), &mission, &folder, sha.as_deref(), &asks, said.as_deref());
        (folder, answer)
    });
}
fn button(label: impl Into<String>, p: &Palette) -> El {
    let label = label.into();
    text(label.clone())
        .role("button").label(label).focusable(true)
        .font(type_::LABEL)
        .color(p.secondary)
        .padding(7.0)
}
fn root(s: &State) -> Option<PathBuf> {
    crate::thread_view::conversation_folder(s)
}

// App.tsx:7197,10384–10415 (3f8b2e0b2): the conversation's workspace, except on a
// teammate's own branch. An unanswered probe (or one for a different folder)
// is not a reason to hide Changes. Undo belongs to its turn, not another icon.
fn header_folder(s: &State) -> Option<PathBuf> {
    let folder = root(s)?;
    (!crate::review_changes::applies(s)
        && !s.changes_repo.as_ref().is_some_and(|(path, repository)| path == &folder && !repository))
        .then_some(folder)
}

/// ChangesPanel.tsx:39 starts with the files visible only at this window width.
const FILES_AT_WIDTH: f32 = 1300.0;

pub(super) fn active(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Changes)
        || (s.changes.open && crate::terminal_panel::shown_in_workroom(page_shown(s)))
}

pub(super) fn beside_available(s: &State) -> bool {
    s.changes.open && crate::terminal_panel::shown_in_workroom(page_shown(s))
        && root(s).is_some_and(|folder| {
            !s.changes_repo.as_ref().is_some_and(|(path, yes)| *path == folder && !yes)
        })
}

/// App.tsx:9371,11144–11399. Changes occupies the workroom slot only
/// when nothing earlier in that branch owns it. Inspector follows Changes.
pub(super) fn in_slot(s: &State) -> bool {
    beside_available(s)
        && !s.terminal.open
        && !crate::invariants::lock(&s.browser.host).open
        && s.file_view.is_none()
        && !s.background_runs.open
        && !s.cloud.open
        && s.side_chat.is_none()
        && !crate::beside::beside_shown(s)
        && s.review.is_none()
}

pub(super) fn close(s: &mut State) {
    if !s.changes.open && !crate::pages::is(s, crate::pages::Page::Changes) {
        return;
    }
    s.changes.open = false;
    s.changes.menu = false;
    s.changes.walk = None;
    s.changes.walk_owner = None;
    s.changes_job.cancel();
    if crate::pages::is(s, crate::pages::Page::Changes) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
}

pub(super) fn control(s: &State, p: &Palette, window: Option<f32>) -> Option<El> {
    let folder = header_folder(s)?;
    let l = crate::look::controls::Look::of(p);
    Some(crate::look::controls::head_glyph(
        &l, &crate::look::icons::DIFF, "Changes".into(),
        "Changes: every file this folder's branch changed, against where it left its base".into(),
        s.changes.open, false,
    ).key("thread-header-changes").checked(s.changes.open).on_press(move |s: &mut State| {
        if !crate::pages::is(s, crate::pages::Page::Conversation)
            || !crate::terminal_panel::has_shown_run(s)
            || header_folder(s).as_ref() != Some(&folder)
        {
            return;
        }
        // App.tsx:10405–10411 closes the competing panels when opening Changes.
        crate::review_changes::leave(s);
        s.inspector_open = false;
        s.terminal.open = false;
        crate::invariants::lock(&s.browser.host).open = false;
        if s.changes.open {
            close(s);
        } else {
            let running = turn_running(s);
            s.changes = Panel {
                open: true,
                folder: folder.clone(),
                files: window.is_some_and(|w| w >= FILES_AT_WIDTH),
                was_running: running,
                ..Panel::default()
            };
            if !running {
                refresh(s, None);
            }
        }
    }))
}
// Legacy page entry is retained for tests of the existing Undo/history tools.
#[cfg(test)]
pub(super) fn open(s: &mut State) {
    if let Some(folder) = root(s) {
        crate::pages::show(s, crate::pages::Page::Changes);
        s.changes = Panel {
            folder,
            files: true,
            ..Panel::default()
        };
        refresh(s, None)
    }
}
/// ChangesPanel.tsx:61–80 refreshes after a commit and keeps the previous
/// reading while a replacement is in flight.
pub(super) fn committed(s: &mut State, folder: &std::path::Path) {
    if s.changes.open && s.changes.folder == folder && !turn_running(s) {
        refresh(s, None);
    }
}

fn refresh(s: &mut State, sha: Option<&str>) {
    if s.changes.open && turn_running(s) {
        return;
    }
    let folder = s.changes.folder.clone();
    if !s.changes.open {
        s.changes.diff = None;
    }
    let sha = sha.map(str::to_owned);
    let store = native::store();
    s.changes_job
        .request((folder, sha, store), |(folder, sha, store)| {
            let diff = changes::read(&folder, sha.as_deref());
            let records = store
                .map(|store| checkpoints::records(&store, &folder).map_err(|e| e.to_string()))
                .unwrap_or_else(|| Ok(vec![]));
            (folder, diff, records)
        });
    s.changes.folded.clear();
    s.changes.expanded.clear();
    s.changes.contexts.clear();
    s.changes.as_lines.clear();
    s.changes.file_turn.clear();
    s.changes.history.clear();
    s.changes.file_turn_as_change.clear();
    s.changes.closed_folders.clear();
    s.changes.asking = None;
    s.changes.walk = None;
    s.changes.walk_owner = None;
}
/// Undo's answer: the folder, the turn, and the receipt or why it could not.
pub(super) type UndoAnswer = (PathBuf, String, Result<serde_json::Value, String>);

/// Put the turn's files back, off the window's thread (checkpoints::undo reads and writes the folder). One at a time.
pub(super) fn undo_turn(s: &mut State, run: String) {
    let folder = s.changes.folder.clone();
    undo_turn_in(s, folder, run);
}

/// Undo in a named folder: the Changes panel's, or the folder of the turn whose foot was pressed (TurnUndo).
pub(super) fn undo_turn_in(s: &mut State, folder: PathBuf, run: String) {
    if s.undo_job.is_pending() {
        return;
    }
    let store = native::store();
    s.undo_job.request((folder, run, store), |(folder, run, store)| {
        let answer = store.ok_or_else(|| "No native store".to_owned()).and_then(|store| checkpoints::undo(&store, &folder, &run).map_err(|e| e.to_string()));
        (folder, run, answer)
    });
}

/// What Undo did, in words: how many files were put back, and each one left alone with why.
fn undone_words(receipt: &serde_json::Value) -> String {
    let n = receipt["restored"].as_array().map_or(0, Vec::len);
    let mut said = match n {
        0 => "Nothing was put back.".to_owned(),
        1 => "Undone: 1 file put back as it was before this turn.".to_owned(),
        _ => format!("Undone: {n} files put back as they were before this turn."),
    };
    for f in receipt["leftAlone"].as_array().into_iter().flatten() {
        said.push_str(&format!("\n{} left as it is: {}", f["path"].as_str().unwrap_or(""), f["why"].as_str().unwrap_or("")));
    }
    said
}

pub(super) type ReadResult = (
    PathBuf,
    Result<changes::Folder, String>,
    Result<Vec<(String, serde_json::Value)>, String>,
);
pub(super) fn poll(s: &mut State, tx: &mut Tx) -> bool {
    let mut changed = false;
    let folder = root(s);
    if s.changes.walk_owner.as_ref().is_some_and(|owner| {
        !active(s) || folder.as_ref() != Some(&owner.folder) || walk_owner(s).as_ref() != Some(owner)
    }) {
        s.changes.walk = None;
        s.changes.walk_owner = None;
        s.walk_job.cancel(); // read-only result may be dropped; never launch again here
        changed = true;
    }
    if folder != s.changes_repo_root {
        s.changes_repo_root = folder.clone();
        s.changes_repo = None;
        s.changes_repo_job.cancel();
        if let Some(ref folder) = folder {
            s.changes_repo_job.request(folder.clone(), |folder| {
                changes::repository(&folder).map(|yes| (folder, yes))
            });
        }
    }
    // Git that could not say leaves the button: only a plain no hides it (folder-commit.ts:135).
    if let Some(Some(answer)) = s.changes_repo_job.take() {
        s.changes_repo = Some(answer.clone());
        // Electron hides Changes when the bound folder is not a repository.
        if crate::pages::is(s, crate::pages::Page::Changes) && answer.0 == s.changes.folder && !answer.1 {
            close(s);
        }
        changed = true;
    }
    if crate::pages::is(s, crate::pages::Page::Changes) && folder.as_ref() != Some(&s.changes.folder) {
        if crate::pages::is(s, crate::pages::Page::Changes) {
            crate::pages::show(s, crate::pages::Page::Conversation);
        }
        changed = true;
    }
    if s.changes.open && folder.as_ref() != Some(&s.changes.folder) {
        if let Some(folder) = folder.clone() {
            s.changes.folder = folder;
            s.changes.diff = None;
            s.changes.folded_paths.clear();
            if !turn_running(s) {
                refresh(s, None);
            }
        } else {
            close(s);
        }
        changed = true;
    }
    if let Some((folder, diff, records)) = s.changes_job.take()
        && s.changes.folder == folder
    {
        s.changes.diff = Some(diff);
        match records {
            Ok(r) => s.changes.records = r,
            Err(e) => s.changes.result = Some(e),
        }
        changed = true;
    }
    if let Some((folder, run, answer)) = s.undo_job.take() {
        if let Ok(receipt) = &answer {
            crate::turn_undo::heard(s, &run, receipt);
        }
        s.changes.result = Some(match answer {
            Ok(receipt) => undone_words(&receipt),
            Err(e) => e,
        });
        s.changes.asking = None;
        // Read again, so the turn shows its receipt and the diff the folder now has.
        if crate::pages::is(s, crate::pages::Page::Changes) && s.changes.folder == folder {
            let said = s.changes.result.clone();
            refresh(s, None);
            s.changes.result = said;
        }
        changed = true;
    }
    if let Some((folder, answer)) = s.walk_job.take() {
        // A walk ended meanwhile (closed, another commit, read again) is not brought back.
        if s.changes.folder == folder && matches!(s.changes.walk, Some(Walk::Asking)) {
            s.changes.walk = Some(match answer {
                Ok(walk) => Walk::Shown(walk),
                Err(why) => Walk::Failed(why),
            });
            // ChangesPanel.tsx:58 — the completed (or refused) walkthrough
            // starts its reading at the top, once, when the answer lands.
            tx.scroll_to_instant("changes-diffs", 0.0, 0.0);
        }
        changed = true;
    }
    let running = turn_running(s);
    if running && !s.changes.was_running && !matches!(s.changes.walk, Some(Walk::Asking)) {
        s.changes.walk = None;
    }
    if active(s) && s.changes.was_running && !running {
        refresh(s, None);
        changed = true;
    }
    s.changes.was_running = running;
    changed | refresh_history(s)
}

pub(super) fn line_count_marks(added: usize, removed: usize, p: &Palette) -> El {
    // The shared review file header inherits .lc-review__path's mono caption, shell.css:21065–21071.
    let size = crate::look::tokens(p.dark).px("text-mono-caption");
    line_count_marks_at(added, removed, p, size, type_::LEADING)
}

// LineCounts.tsx:17–19 and shell.css:2650–2655. Keep the same marks in the
// inline diff receipt and in headings, irrespective of the host text style.
pub(super) fn line_count_ink(p: &Palette, added: bool) -> Color {
    crate::look::tokens(p.dark).color(if added { "diff-add-mark" } else { "diff-del-mark" })
}

pub(super) fn line_count_marks_at(added: usize, removed: usize, p: &Palette, size: f32, leading: f32) -> El {
    let style = rune::TextStyle { size, line_height: size * leading, ..type_::SIDEBAR_MONO_CAPTION };
    let added_ink = line_count_ink(p, true);
    let removed_ink = line_count_ink(p, false);
    if added > 0 && removed == 0 {
        return text(changes::line_counts(added, 0)).font(style).color(added_ink);
    }
    if removed > 0 && added == 0 {
        return text(changes::line_counts(0, removed)).font(style).color(removed_ink);
    }
    if added > 0 && removed > 0 {
        // Same zero-free words as `line_counts`, split so + is green and − is red.
        return row()
            .gap(0.0)
            .child(text(format!("+{added}")).font(style).color(added_ink))
            .child(text(" ").font(style))
            .child(text(format!("−{removed}")).font(style).color(removed_ink));
    }
    row()
}
/// .lc-viewer__action and .lc-viewer__close (shell.css:21167–21193).
fn viewer_action(p: &Palette, icon: &'static rune::Icon, name: &'static str, active: bool, icon_size: f32) -> El {
    let l = crate::look::controls::Look::of(p);
    row()
        .key(format!("changes-action-{name}"))
        .role("button")
        .label(name)
        .help(name)
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .padding(3.0)
        .radius(crate::look::shape::CHANGES_PANEL_VIEWER_ACTION_CORNER)
        .hover_group().hover(l.c("bg-control"))
        .child(crate::look::controls::glyph(&l, icon, icon_size, Some(l.c(if active { "text-primary" } else { "text-muted" })))
            .group_color(l.c("text-primary")))
}

/// ChangesPanel.tsx's head (`.lc-viewer__head`): the files toggle, the branch and the change's line counts, then More
/// (show or hide files, collapse, expand, refresh) and Close, as icon buttons with their names.
fn head(s: &State, p: &Palette, beside: bool) -> El {
    let panel = &s.changes;
    let l = crate::look::controls::Look::of(p);
    let shortcut = if cfg!(target_os = "macos") { "Cmd+Shift+Y" } else { "Ctrl+Shift+Y" };
    let files = viewer_action(p, &crate::look::icons::COLUMNS, "Show files", panel.files, 13.0)
        .help(format!("Show the files ({shortcut})"))
        .on_press(|s: &mut State| s.changes.files = !s.changes.files)
        .checked(panel.files)
        .key("changes-files");
    let files = if panel.files { files.fill(l.c("bg-control")) } else { files };
    let branch = match &panel.diff {
        Some(Ok(diff)) if !beside || !clean_folder(diff) => format!("{} → {}", diff.base, diff.branch),
        _ => "Changes".into(),
    };
    let mut row_ = row()
        .w_full()
        .center_y()
        // The later .lc-viewer__head (shell.css:21152–21159) wins over .lc-changes__head (7900).
        .gap(l.t.px("space-3"))
        .px(l.t.px("space-5"))
        .py(l.t.px("space-4"))
        .key("changes-head")
        .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline")).border_layout()
        .child(files)
        .child(text(branch).key("changes-branch").font(if beside { description(&l).mono() } else { type_::BODY.mono() })
            .color(l.c("text-secondary")).shrink().truncate());
    if let Some(Ok(diff)) = &panel.diff
        && !diff.files.is_empty()
    {
        let (a, d) = diff.files.iter().map(|f| f.counts()).fold((0, 0), |(x, y), (a, d)| (x + a, y + d));
        // .lc-changes__count, shell.css:7911–7914.
        row_ = row_.child(line_count_marks_at(a, d, p, l.t.px("text-description"), type_::LEADING));
    }
    // Walk me through it: for the conversation on screen, when there is a change, and no walk shown or under way.
    if let Some((teammate, mission)) = walk_target(s) {
        let tip = format!("{} goes through the change as its author would in a review", teammate.name);
        let mission = mission.to_owned();
        let owner = walk_owner(s);
        let folder = panel.folder.clone();
        let ease = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
        // .lc-changes__walk, shell.css:8065–8091.
        let hover_ink = l.c("text-primary");
        row_ = row_.child(rune::spacer()).child(
            row()
                .gap(6.0)
                .center_y()
                .py(3.0)
                .px(9.0)
                .radius(crate::look::shape::CHANGES_PANEL_HEAD_SURFACE)
                .border(1.0, l.c("border-control"))
                .border_layout()
                .hover_group().hover(l.c("bg-control")).hover_motion(ease, ease)
                .child(crate::look::controls::glyph(&l, &crate::look::icons::MESSAGE, 12.0, Some(l.c("text-secondary")))
                    .group_color(hover_ink))
                .child(text("Walk me through it").font(if beside { description(&l) } else { type_::BODY }).color(l.c("text-secondary")).group_color(hover_ink))
                .key("changes-walk")
                .role("button")
                .label("Walk me through it")
                .help(tip)
                .focusable(true)
                .focus_ring(2.0, 1.0, l.c("text-secondary"))
                .on_press(move |s: &mut State| {
                    if active(s) && s.changes.folder == folder
                        && walk_target(s).is_some_and(|(_, id)| id == mission)
                        && walk_owner(s) == owner
                    {
                        walk_through(s);
                    }
                }),
        );
    } else {
        row_ = row_.child(rune::spacer());
    }
    row_
        .child(
            viewer_action(p, &crate::look::icons::DOTS, "More", false, 13.0)
                .on_press(|s: &mut State| s.changes.menu = !s.changes.menu)
                .key("changes-more"),
        )
        .child(
            viewer_action(p, &crate::look::icons::CLOSE, "Close", false, 13.0)
                .on_press(move |s: &mut State| {
                    if beside {
                        close(s);
                    } else {
                        if crate::pages::is(s, crate::pages::Page::Changes) {
                            crate::pages::show(s, crate::pages::Page::Conversation);
                        }
                        s.changes.menu = false;
                    }
                })
                .key("changes-close"),
        )
}

/// The More menu, in Electron's words and order.
fn more_menu(s: &State, p: &Palette, beside: bool) -> El {
    let l = crate::look::controls::Look::of(p);
    let item = |words: &'static str, run: fn(&mut State)| {
        row()
            .w_full()
            .py(if beside { 6.0 } else { 7.0 })
            .px(10.0)
            .radius(crate::look::shape::CHANGES_PANEL_MORE_MENU_CORNER)
            .hover(l.c(if beside { "bg-control" } else { "bg-selected" }))
            .hover_group()
            .child(text(words).font(if beside { description(&l) } else { l.ty.control })
                .color(l.c(if beside { "text-secondary" } else { "text-primary" }))
                .group_color(l.c("text-primary")))
            .role("menuitem")
            .focusable(true)
            .key(format!("changes-menu-{words}"))
            .label(words)
            .on_press(move |s: &mut State| {
                run(s);
                s.changes.menu = false;
            })
    };
    let files_words = if s.changes.files { "Hide files" } else { "Show files" };
    let mut menu = col()
            .key("changes-menu")
            .w(if beside { 190.0 } else { 200.0 })
            .padding(4.0)
            .radius(if beside { crate::look::shape::CHANGES_PANEL_MORE_MENU_CORNER } else { crate::look::shape::CHANGES_PANEL_MORE_MENU_CHANGES_MENU })
            .fill(l.c(if beside { "bg-raised" } else { "bg-raised-2" }))
            .border(1.0, l.c(if beside { "border-hairline" } else { "border-strong" }))
            .role("menu")
            .child(item(files_words, |s| s.changes.files = !s.changes.files))
            .child(item("Collapse all files", |s| {
                if let Some(Ok(d)) = &s.changes.diff {
                    if s.changes.open {
                        s.changes.folded_paths = d.files.iter().map(|f| f.path.clone()).collect();
                    } else {
                        s.changes.folded = (0..d.files.len()).collect();
                    }
                }
            }))
            .child(item("Expand all files", |s| {
                s.changes.folded_paths.clear();
                s.changes.folded.clear();
            }))
            .child(item("Refresh", |s| {
                let showing = s.changes.diff.as_ref().and_then(|d| d.as_ref().ok())
                    .map(|d| d.showing.clone()).filter(|sha| sha != "all");
                refresh(s, showing.as_deref());
            }));
    // shell.css:7938 and tokens.css:592,912,915. Keep the outer ring in Light.
    for shadow in l.t.shadows(if beside { "shadow-dropdown" } else { "shadow-menu" }) {
        menu = menu.box_shadow(shadow);
    }
    if beside {
        // The menu sits 4px below More's bottom edge and ends at its right edge
        // (shell.css:7920–7939). Position it over the body, never put it in flow.
        let action = 13.0 + 2.0 * 3.0;
        crate::window_glass::frosted_surface(s, p.dark, menu).pin(None, Some(l.t.px("space-4") + action + 4.0),
            Some(l.t.px("space-5") + action + l.t.px("space-3")), None)
    } else {
        row().w_full().justify_end().child(crate::window_glass::frosted_surface(s, p.dark, menu))
    }
}

/// A Markdown document's change as passages, `DocumentChange.tsx` / shell.css:21554–21608.
pub(super) fn document_change_view(file_index: usize, f: &changes::File, reply_size: &str, p: &Palette) -> El {
    use locust_core::document_change::ChangedPassage;

    let l = crate::look::controls::Look::of(p);
    let outer_pad = l.t.px("space-5");
    let key = format!("changes-doc-{file_index}");
    let passages = locust_core::document_change::document_changes(f);
    if passages.is_empty() {
        return text("No words changed: only spacing or layout did.")
            // DocumentChange.tsx:10–13: this is a paragraph with no type override
            // (shell.css:24–31,21604–21608), not the reply-size prose used for marked passages.
            .font(crate::look::type_::REPLY_LIST)
            .color(l.c("text-muted"))
            .wrap()
            .px(outer_pad)
            .pb(outer_pad)
            .key(key);
    }

    let prose_px = crate::look::type_::prose_px(reply_size);
    let prose = crate::look::type_::prose(reply_size).lh(prose_px * 1.6);
    // The final group rule overrides the earlier mono, wide tracked uppercase (shell.css:25942–25952).
    let label = rune::TextStyle { size: crate::look::type_::CHANGES_GROUP_LABEL_PX, weight: 600.0, ..l.ty.body.lh(crate::look::type_::CHANGES_GROUP_LABEL_PX * 1.55) };
    let card_gap = l.t.px("space-4");

    let mut list = col()
        .w_full()
        .gap(card_gap)
        .px(outer_pad)
        .pb(outer_pad)
        .key(key)
        .role("list")
        .label("What changed, in the document's words");
    for (idx, passage) in passages.into_iter().enumerate() {
        // DocumentChange.tsx:19–30 — del/ins are text ranges, not separate flex
        // children. Keep the whole passage in one line breaker, including unchanged words.
        let (what, body, del, ins) = match passage {
            ChangedPassage::Changed { before, removed, added, after } => {
                let d = before.len();
                let a = d + removed.len();
                ("Changed", before + &removed + &added + &after, d..a, a..a + added.len())
            }
            ChangedPassage::Added { text: body } => {
                let end = body.len();
                ("Added", body, 0..0, 0..end)
            }
            ChangedPassage::Removed { text: body } => {
                let end = body.len();
                ("Removed", body, 0..end, 0..0)
            }
        };
        let spans = [
            (del.clone(), "diff-del-word", "diff-del-mark"),
            (ins, "diff-add-word", "diff-add-mark"),
        ].into_iter().filter(|(range, ..)| !range.is_empty()).map(|(range, ground, ink)| {
            // shell.css:21588–21601 — this padding occupies space on the line;
            // the background itself follows the font box, not the 1.6 line box.
            rune::Span::new(range.start, range.end).color(l.c(ink)).inline_bg(
                l.c(ground), l.t.px("space-1"), crate::look::shape::CHANGES_PANEL_DOCUMENT_CHANGE_CORNER,
            )
        }).collect();
        let mut words = rune::rich(body, spans)
            .font(prose)
            .color(l.c("text-primary"))
            .w_full().min_w(0.0).wrap_anywhere()
            .key(format!("changes-doc-words-{file_index}-{idx}"));
        if !del.is_empty() {
            words = words.strike(del.start, del.end, None);
        }
        list = list.child(
            col()
                .w_full()
                .role("listitem")
                .gap(l.t.px("space-2"))
                // CSS's padding begins at the inside edge of its 1px border.
                .px(outer_pad)
                .py(card_gap)
                .border(1.0, l.c("border-card"))
                .border_layout()
                .radius(l.t.px("radius-card"))
                .fill(l.c("bg-raised"))
                .key(format!("changes-doc-passage-{file_index}-{idx}"))
                .child(
                    text(what)
                        .self_start()
                        .font(label)
                        .color(l.c("text-secondary"))
                        .key(format!("changes-doc-label-{file_index}-{idx}")),
                )
                .child(words),
        );
    }
    list
}

/// The version strip for a file changed across turns (`FileViewer.tsx`: `CHANGED IN N TURNS`, `1..N`, `Now`).
fn version_strip(
    file_index: usize,
    file_path: &str,
    turns: &[locust_core::file_versions::FileTurn],
    showing: Option<usize>,
    p: &Palette,
) -> El {
    let l = crate::look::controls::Look::of(p);
    let n = turns.len();
    let label = format!("CHANGED IN {n} {}", if n == 1 { "TURN" } else { "TURNS" });
    let mut strip = row()
        .w_full()
        .gap(4.0)
        .px(8.0)
        .py(4.0)
        .center_y()
        .key(format!("changes-versions-{file_index}"))
        .child(
            text(label)
                .font(rune::TextStyle::new(crate::look::type_::CHANGE_VERSION_LABEL_PX, 500.0).mono())
                .color(p.muted),
        )
        .child(rune::spacer());
    for (t_idx, turn) in turns.iter().enumerate() {
        let active = showing == Some(t_idx);
        let path_for_click = file_path.to_owned();
        let chip = button(format!("{}", t_idx + 1), p)
            .key(format!("changes-version-{file_index}-{t_idx}"))
            .role("button")
            .label(format!("Turn {}", t_idx + 1))
            .description(turn.prompt.clone())
            .on_press(move |s: &mut State| {
                s.changes.file_turn_as_change.remove(&path_for_click);
                if s.changes.file_turn.get(&path_for_click) == Some(&t_idx) {
                    s.changes.file_turn.remove(&path_for_click);
                } else {
                    s.changes.file_turn.insert(path_for_click.clone(), t_idx);
                }
                refresh_history(s);
            });
        strip = strip.child(if active {
            chip.fill(l.c("bg-selected")).radius(crate::look::shape::CHANGES_PANEL_VERSION_STRIP_CORNER)
        } else {
            chip
        });
    }
    let now_active = showing.is_none();
    let path_for_now = file_path.to_owned();
    let now_chip = button("Now", p)
        .key(format!("changes-version-{file_index}-now"))
        .role("button")
        .label("Now")
        .description("The file as it is on disk now")
        .on_press(move |s: &mut State| {
            s.changes.file_turn.remove(&path_for_now);
            s.changes.file_turn_as_change.remove(&path_for_now);
            s.changes.history.remove(&path_for_now);
        });
    strip.child(if now_active {
        now_chip.fill(l.c("bg-selected")).radius(crate::look::shape::CHANGES_PANEL_VERSION_STRIP_BUTTON)
    } else {
        now_chip
    })
}

/// Renders the Changes panel's file tree grouped by folder, folders first (`ChangesPanel.tsx::FileTree`).
fn render_file_tree(
    folder: &changes::TreeFolder,
    files: &[changes::File],
    closed: &HashSet<String>,
    beside_folder: Option<&std::path::Path>,
    prefix: &str,
    depth: usize,
    p: &Palette,
    out: &mut Vec<El>,
) {
    let l = crate::look::controls::Look::of(p);
    let beside = beside_folder.is_some();
    for (name, child) in &folder.folders {
        let key = format!("{prefix}{name}/");
        let open = !closed.contains(&key);
        let chevron = if open {
            &crate::look::icons::CHEVRON_DOWN
        } else {
            &crate::look::icons::CHEVRON_RIGHT
        };
        let toggle_key = key.clone();
        let group = row()
                .pl(8.0 + depth as f32 * 12.0)
                .gap(6.0)
                .py(3.0)
                .center_y()
                .child(crate::look::controls::glyph(&l, chevron, 11.0, Some(l.c(if beside { "text-secondary" } else { "text-muted" }))))
                .child(text(name.clone()).font(if beside { description(&l) } else { type_::LABEL })
                    .color(if beside { l.c("text-secondary") } else { p.secondary }))
                .role("button")
                .label(format!("Folder {name}"))
                .on_press(move |s: &mut State| {
                    if !s.changes.closed_folders.remove(&toggle_key) {
                        s.changes.closed_folders.insert(toggle_key.clone());
                    }
                });
        // ChangesPanel.tsx:338–353 uses a button with aria-expanded. The
        // full-page presentation uses the same action and keyboard seat.
        let group = group.key(format!("changes-tree-folder-{key}"))
            .expanded(open).focusable(true);
        out.push(if beside {
            group.w_full().pr(8.0).hover(l.c("hover-surface"))
        } else { group });
        if open {
            render_file_tree(child, files, closed, beside_folder, &key, depth + 1, p, out);
        }
    }
    for &i in &folder.files {
        let f = &files[i];
        let (a, d) = f.counts();
        let path = f.path.clone();
        let display_name = f.path.rsplit('/').next().unwrap_or(&f.path);
        let l = crate::look::controls::Look::of(p);
        // ChangesPanel.tsx:357–373 and shell.css:7983–8014. FileTypeIcon is an activity-row detail;
        // this tree has only a file name and counts.
        let row = row().w_full().pl(20.0 + depth as f32 * 12.0).pr(8.0).py(3.0).gap(6.0).center_y()
                .focusable(true).role("button").label(display_name.to_owned()).help(path.clone())
                .key(format!("changes-tree-file-{i}"))
                .hover(l.c("hover-surface"))
                .child(text(display_name.to_owned()).font(if beside { description(&l) } else { l.ty.body })
                    .color(l.c("text-secondary")).grow(1.0).truncate())
                .child(line_count_marks_at(a, d, p, 11.0, type_::LEADING))
                .on_press_tx(move |s: &mut State, tx| {
                    // A refresh can reorder rows between drawing the tree and pressing it.
                    let Some(Ok(diff)) = &s.changes.diff else { return };
                    let Some(active) = diff.files.iter().position(|file| file.path == path) else { return };
                    if beside {
                        s.changes.folded_paths.remove(&path);
                    } else {
                        s.changes.folded.remove(&active);
                    }
                    // ChangesPanel.tsx:100 scrollIntoView({ block: "start" }).
                    tx.scroll_key_to(format!("changes-file-{active}"), 0.0);
                });
        out.push(if let Some(folder) = beside_folder {
            let folder = folder.to_owned();
            let path = f.path.clone();
            row.on_secondary_press(move |s: &mut State, at, _| {
                crate::reply_actions::open_changes_file_menu(s, &folder, &path, at);
            })
        } else { row });
    }
}

/// shell.css:7969–7975, including the rail’s right hairline.
const FILE_RAIL_WIDTH: f32 = 190.0;

/// The file tree and commits occupy this rail, separate from the diff scroller (shell.css:7969–8046).
fn changed_files(panel: &Panel, diff: &changes::Folder, p: &Palette, beside: bool, body_height: Option<f32>) -> El {
    let l = crate::look::controls::Look::of(p);
    let tree = changes::tree_of(&diff.files);
    let mut rows = Vec::new();
    render_file_tree(&tree, &diff.files, &panel.closed_folders, beside.then_some(panel.folder.as_path()), "", 0, p, &mut rows);
    let mut files = col().w(FILE_RAIL_WIDTH).h_full().min_h(0.0)
        .key("changes-side")
        .label("Changed files")
        .border_sides([0.0, 1.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
        .child(col().w_full().grow(1.0).min_h(0.0).py(l.t.px("space-2")).key("changes-tree")
            .scroll(ScrollSpec { stick_bottom: false }).children(rows));
    if !diff.commits.is_empty() {
        let commit_row = |words: String, sha: String, meta: Option<String>| {
            let active = diff.showing == sha;
            let mut commit = col().w_full().gap(1.0).py(5.0).px(10.0).role("button")
                .label(words.clone()).key(format!("changes-commit-{sha}"))
                .focusable(true).focus_ring(2.0, 1.0, l.c("focus-ring"))
                .fill(if active { l.c("bg-control") } else { Color::TRANSPARENT })
                // The commit on show keeps its ground under the pointer: Rune's hover lies over the fill, and a second wash would
                // brighten it in Liquid glass.
                .hover(if active { Color::TRANSPARENT } else { l.c("hover-surface") })
                .child(text(words.clone()).font(if beside { description(&l) } else { type_::BODY })
                    .color(l.c(if active { "text-primary" } else { "text-secondary" })).truncate());
            if sha != "all" {
                commit = commit.help(words);
            }
            if let Some(meta) = meta {
                commit = commit.child(text(meta).font(rune::TextStyle { size: crate::look::type_::CHANGES_COMMIT_META_PX, line_height: crate::look::type_::CHANGES_COMMIT_META_PX * type_::LEADING, ..type_::LABEL.mono() }).color(l.c("text-muted")).truncate());
            }
            commit.on_press(move |s: &mut State| refresh(s, (sha != "all").then_some(sha.as_str())))
        };
        let mut commits = col().w_full().pb(l.t.px("space-2")).key("changes-commits")
            .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
            .child(row().w_full().py(6.0).px(10.0)
                .child(text("Commits").font(type_::BODY).color(l.c("text-muted")))
                .child(rune::spacer())
                .child(text(diff.commits.len().to_string()).font(type_::BODY.mono()).color(l.c("text-muted"))))
            .child(commit_row("All changes".into(), "all".into(), None));
        for (sha, subject) in &diff.commits {
            let meta = diff.commit_details.get(sha).map(|detail| format!(
                "{} · {} · {}",
                detail.short,
                detail.author,
                locust_core::home_team_state::ago_label(&detail.at, chrono::Utc::now()).unwrap_or_default(),
            ));
            commits = commits.child(commit_row(subject.clone(), sha.clone(), meta));
        }
        if beside {
            // shell.css:8015–8020: a long commit list scrolls in its 40% share;
            // the tree keeps the rest independently.
            if let Some(h) = body_height {
                commits = commits.max_h(h * 0.40);
            }
            commits = commits.scroll(ScrollSpec { stick_bottom: false });
        }
        files = files.child(commits);
    }
    files
}

// Electron's folder-commit.ts:384 reports kind:none before the panel sees an
// empty patch with no commits; Native's git reader keeps those as a Folder.
fn clean_folder(diff: &changes::Folder) -> bool {
    diff.files.is_empty() && diff.commits.is_empty() && diff.raw.trim().is_empty()
}

fn description(l: &crate::look::controls::Look) -> rune::TextStyle {
    let size = l.t.px("text-description");
    rune::TextStyle { size, line_height: size * type_::LEADING, ..type_::BODY }
}

/// .lc-changes__note (shell.css:7964–7968).
fn changes_note(words: impl Into<String>, p: &Palette, beside: bool) -> El {
    let l = crate::look::controls::Look::of(p);
    text(words.into()).font(if beside { description(&l) } else { type_::BODY })
        .color(l.c("text-muted")).padding(l.t.px("space-5")).wrap()
}

/// The same card owns the reading, refusal and summary. ChangesPanel.tsx:216–233 / shell.css:8093–8126.
fn walkthrough_box(walk: &Walk, teammate: &str, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let mut card = col().w_full().gap(6.0).px(14.0).py(12.0)
        .radius(l.t.px("radius-card")).border(1.0, l.c("border-card")).border_layout()
        .fill(l.c("bg-raised")).key("changes-walkthrough").role("status").label("Walkthrough");
    let said = |words: String| {
        text(words).key("changes-walk-said").font(type_::BODY).color(l.c("text-muted")).wrap()
    };
    match walk {
        Walk::Asking => card = card.child(said(format!("{teammate} is walking through the change…"))),
        Walk::Failed(why) => card = card.child(said(why.clone())),
        Walk::Shown(walk) => {
            // The later group-label rule wins over .lc-changes__walkwho's mono
            // capitals (shell.css:25929,25946–25953).
            let label = type_::GROUP_LABEL.lh(type_::LABEL.line_height);
            let close = viewer_action(p, &crate::look::icons::CLOSE, "Close the walkthrough", false, 12.0)
                .on_press(|s: &mut State| s.changes.walk = None)
                .key("changes-walk-close");
            card = card.child(row().w_full().center_y().gap(8.0)
                .child(text(format!("{teammate}’s walkthrough")).font(label)
                    .key("changes-walk-who").color(l.c("text-secondary")))
                .child(rune::spacer()).child(close))
                .child(crate::reply_actions::walkthrough_prose(&walk.summary, p, type_::REPLY_LIST.prose(), l.c("text-primary"))
                    .key("changes-walk-summary"));
        }
    }
    col().w_full().padding(12.0).child(card)
}

pub(super) fn view(s: &State, p: &Palette) -> El {
    panel_view(s, p, None, None)
}

/// App.tsx:11360–11366 mounts this reader beside the conversation.
pub(super) fn beside_view(s: &State, p: &Palette, width: f32, cx: &Cx<State>) -> El {
    panel_view(s, p, Some(width), cx.layout_with("changes-body", |rect| rect[3]))
}

fn panel_view(s: &State, p: &Palette, width: Option<f32>, body_height: Option<f32>) -> El {
    let beside = width.is_some();
    let panel = &s.changes;
    let mut head = col().w_full().gap(6.0).child(self::head(s, p, beside));
    if panel.menu && !beside {
        head = head.child(more_menu(s, p, beside));
    }
    let mut body = col().w_full();
    let mut side = None;
    if !beside && let Some(result) = &panel.result {
        body = body.child(text(result.clone()).color(p.amber).wrap())
    }
    // ChangesPanel.tsx:179–278 draws only the current branch's change.
    // Checkpoint receipts remain available in their own turn and in the legacy fixture.
    for (id, record) in panel.records.iter().filter(|_| !beside) {
        if record["shared"] == true {
            continue;
        }
        if let Some(receipt) = record.get("undone") {
            let n = receipt["restored"].as_array().map_or(0, Vec::len);
            body = body.child(
                text(if n == 0 {
                    "Nothing was put back.".into()
                } else if n == 1 {
                    "Undone: 1 file put back as it was before this turn.".into()
                } else {
                    format!("Undone: {n} files put back as they were before this turn.")
                })
                .color(p.muted)
                .wrap(),
            );
            continue;
        }
        if let Some(path)=record["undoResume"].as_str(){
            let folder=panel.folder.clone();
            let run=id.clone();
            body=body.child(col().w_full().gap(6.0)
                .child(text(format!("Undo was interrupted while putting back {path}. Finish this file only?")).color(p.muted).wrap())
                .child(button(if s.undo_job.is_pending(){"Undoing…"}else{"Finish Undo"},p)
                    .key(format!("changes-undo-resume-{id}"))
                    .disabled(s.undo_job.is_pending()).on_press(move|s:&mut State|{
                        if crate::pages::is(s,crate::pages::Page::Changes)&&s.changes.folder==folder{
                            undo_turn(s,run.clone());
                        }
                    })));
            continue;
        }
        if record["undoUnknown"]==true{
            body=body.child(text("Undo was started but its answer was not confirmed. Check the files before asking again.")
                .color(p.muted).wrap());
            continue;
        }
        let count = checkpoints::changed(record).len();
        if count == 0 {
            continue;
        }
        let run = id.clone();
        let mut undo = col()
            .w_full()
            .gap(6.0)
            .padding(8.0)
            .fill(p.raised)
            .child(text(format!("Turn {id}")).color(p.muted).wrap());
        if panel.asking.as_deref() == Some(id) {
            let not = record["notKept"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|p| p.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let folder = panel.folder.clone();
            let undo_button = button(if s.undo_job.is_pending() { "Undoing…" } else { "Undo" }, p)
                .key(format!("changes-undo-{id}"))
                .role("button")
                .disabled(s.undo_job.is_pending())
                .on_press(move |s: &mut State| {
                    if crate::pages::is(s, crate::pages::Page::Changes) && s.changes.asking.as_deref() == Some(run.as_str()) && s.changes.folder == folder {
                        undo_turn(s, run.clone());
                    }
                });
            undo=undo.child(text(format!("Put back the {} this turn changed, as they were before it? A file changed since is left as it is.{}{}",if count==1{"1 file".into()}else{format!("{count} files")},if not.is_empty(){String::new()}else{format!(" Too large to have been kept: {not}.")},locust_core::checkpoints::not_covered_by(record))).color(p.text).wrap())
            .child(row().w_full().gap(6.0).child(undo_button).child(button("Keep them",p).key("changes-undo-keep").on_press(|s:&mut State|s.changes.asking=None)));
        } else {
            undo = undo.child(
                button("Undo these changes", p)
                    .key(format!("changes-undo-ask-{id}"))
                    .on_press(move |s: &mut State| s.changes.asking = Some(run.clone())),
            )
        }
        body = body.child(undo);
    }
    match &panel.diff {
        Some(Err(e)) => body = body.child(changes_note(if beside {
            "This folder is not a git repository, so there are no changes to show.".to_owned()
        } else { e.clone() }, p, beside)),
        Some(Ok(diff)) => {
            if diff.files.is_empty() {
                body = body.child(
                    changes_note(if beside && !clean_folder(diff) {
                        "This commit changes no files Locust can show."
                    } else {
                        changes::empty_diff_words(diff.commits.len())
                    }, p, beside),
                )
            }
            if panel.files && (!beside || !clean_folder(diff)) {
                side = Some(changed_files(panel, diff, p, beside, body_height));
            }
            let teammate = selected_conversation(s).map_or_else(|| "Your teammate".to_owned(), |(t, _)| t.name.clone());
            if let Some(walk) = walk_here(s) {
                body = body.child(walkthrough_box(walk, &teammate, p));
            }
            let shown = match walk_here(s) {
                Some(Walk::Shown(walk)) => Some(walk),
                _ => None,
            };
            let paths: Vec<&str> = diff.files.iter().map(|f| f.path.as_str()).collect();
            for (position, i) in locust_core::walkthrough::reading_order(&paths, shown).into_iter().enumerate() {
                let f = &diff.files[i];
                let (a, d) = f.counts();
                let open = if beside {
                    !panel.folded_paths.contains(&f.path)
                } else {
                    !panel.folded.contains(&i)
                };
                // .lc-changes__filehead, .lc-changes__filename and .lc-changes__filedir (shell.css:8171–8201).
                let l = crate::look::controls::Look::of(p);
                let chevron = if open { &crate::look::icons::CHEVRON_DOWN } else { &crate::look::icons::CHEVRON_RIGHT };
                let (folder, name) = f.path.rsplit_once('/').unwrap_or(("", f.path.as_str()));
                let file_label = if beside {
                    let style = description(&l);
                    rune::TextStyle { weight: 600.0, ..style }
                } else { type_::TITLE.lh(type_::BODY.line_height) };
                let mut file_head = row()
                    .w_full()
                    .gap(6.0)
                    .py(6.0)
                    .px(10.0)
                    .center_y()
                    .sticky_top(0.0)
                    .fill(l.c("bg-chrome"))
                    .border_layout()
                    .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
                    .border_layout()
                    .child(crate::look::controls::glyph(&l, chevron, 12.0, Some(l.c("text-primary"))))
                    .child(text(name.to_owned()).font(file_label).color(l.c("text-primary")).truncate());
                if !folder.is_empty() {
                    file_head = file_head.child(
                        text(folder.to_owned()).font(rune::TextStyle { size: crate::look::type_::CHANGES_FOLDER_PATH_PX, line_height: crate::look::type_::CHANGES_FOLDER_PATH_PX * type_::LEADING, ..type_::LABEL.mono() }).color(l.c("text-muted")).shrink().truncate(),
                    );
                }
                let path = f.path.clone();
                let folder_at_draw = panel.folder.clone();
                let showing_at_draw = diff.showing.clone();
                let file_head = file_head
                    .child(rune::spacer())
                    .child(line_count_marks_at(a, d, p, 11.0, type_::LEADING))
                    .key(format!("changes-file-{i}"))
                    .expanded(open)
                    .role("button")
                    .label(format!("{} · {}", f.path, f.status))
                    .focusable(true)
                    .focus_ring(2.0, 1.0, l.c("focus-ring"))
                    .on_press(move |s: &mut State| {
                        if !active(s) || s.changes.folder != folder_at_draw
                            || !matches!(&s.changes.diff, Some(Ok(d))
                                if d.showing == showing_at_draw && d.files.get(i).is_some_and(|f| f.path == path))
                        {
                            return;
                        }
                        if beside {
                            if !s.changes.folded_paths.remove(&path) {
                                s.changes.folded_paths.insert(path.clone());
                            }
                        } else if !s.changes.folded.remove(&i) {
                            s.changes.folded.insert(i);
                        }
                    });
                let file_head = if beside {
                    let folder = panel.folder.clone();
                    let path = f.path.clone();
                    file_head.on_secondary_press(move |s: &mut State, at, _| {
                        crate::reply_actions::open_changes_file_menu(s, &folder, &path, at);
                    })
                } else { file_head };
                let mut file = col().w_full().key(format!("changes-section-{i}")).child(file_head);
                if position > 0 {
                    file = file.border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout();
                }
                // Walked through: its place in the reading and its note, with what to check there.
                if let Some(walk) = shown
                    && let Some((order, note)) = locust_core::walkthrough::note_on(walk, &f.path)
                {
                    let l = crate::look::controls::Look::of(p);
                    // .lc-changes__whytext p (shell.css:8153–8166): 1.5 leading and pretty wrapping.
                    let why_style = type_::BODY.lh(type_::BODY.size * 1.5);
                    let mut words = col().gap(4.0).shrink().child(
                        crate::reply_actions::walkthrough_prose(&note.why, p, why_style, l.c("text-secondary"))
                            .key(format!("changes-why-text-{i}")),
                    );
                    if let Some(check) = &note.check {
                        words = words.child(
                            row()
                                .gap(6.0)
                                .child(text("Check").font(rune::TextStyle { weight: 500.0, ..why_style }).color(l.c("amber-text")))
                                .child(crate::reply_actions::walkthrough_prose(check, p, why_style, l.c("text-muted")).shrink()),
                        );
                    }
                    file = file.child(
                        row()
                            .w_full()
                            .gap(10.0)
                            .px(12.0)
                            .py(10.0)
                            .fill(l.c("bg-raised"))
                            .border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
                            .key(format!("changes-why-{i}"))
                            .child(
                                row().w(18.0).h(18.0).mt(1.0).center().radius(crate::look::shape::CHANGES_PANEL_CHANGES_ORDER).fill(l.c("bg-control"))
                                    .key(format!("changes-order-{i}"))
                                    .label(format!("Read it {order} of {}", walk.files.len()))
                                    .child(text(order.to_string()).font(rune::TextStyle { size: crate::look::type_::CHANGES_FOLDER_ORDER_PX, line_height: crate::look::type_::CHANGES_FOLDER_ORDER_PX * type_::LEADING, ..type_::LABEL.mono() }).color(l.c("text-secondary"))),
                            )
                            .child(words),
                    );
                }
                if let Some(w) = width.filter(|_| open) {
                    // ChangesPanel.tsx:278 uses DiffView, including for Markdown.
                    // DocumentChange and earlier-turn views belong to FileViewer.
                    let copy = f.after().map(|after| reply_actions::copy_button(s.copy_feedback.as_ref(), after, p));
                    // The left viewer hairline and optional file rail sit outside the
                    // diff grid (shell.css:7971–7975,20896–20902).
                    let diff_width = w - 1.0 - if panel.files { FILE_RAIL_WIDTH } else { 0.0 };
                    file = file.child(crate::diff_view::diff_view(
                        s, crate::diff_view::Place::Beside { file: i, diff_width }, f, false, None,
                        (panel.folder.to_str(), crate::diff_notes_ui::may_note(s)), copy, p,
                    ));
                } else if open {
                    let selected = panel.history.get(&f.path);
                    let unselected_turns;
                    let turns = if let Some(version) = selected {
                        version.turns.as_slice()
                    } else {
                        let items = s.ledger.as_ref().map(|pane| pane.items.as_slice()).unwrap_or(&[]);
                        let workspace = panel.folder.to_str().filter(|path| !path.is_empty());
                        unselected_turns = locust_core::file_versions::file_turns_from_items(items, &f.path, workspace);
                        unselected_turns.as_slice()
                    };
                    let showing_turn = panel
                        .file_turn
                        .get(&f.path)
                        .copied()
                        .filter(|&idx| idx < turns.len());
                    if !turns.is_empty() {
                        file = file.child(version_strip(i, &f.path, turns, showing_turn, p));
                    }
                    let is_doc = locust_core::text_files::viewer_mode(&f.path)
                        == locust_core::text_files::ViewerMode::Markdown;
                    if let Some(t_idx) = showing_turn {
                        let version = &turns[t_idx];
                        let turn_name = format!("turn {}", t_idx + 1);
                        let rebuilt = selected.filter(|version| version.showing == Some(t_idx))
                            .and_then(|version| version.rebuilt.as_ref());
                        let as_change = panel.file_turn_as_change.contains(&f.path);
                        match rebuilt {
                            Some(locust_core::file_versions::Reversed::Ok(body)) if !as_change => {
                                let note = match body {
                                    None => format!("The file was not there after {turn_name}."),
                                    Some(_) => format!("The file as it was after {turn_name}."),
                                };
                                let path_toggle = f.path.clone();
                                file = file.child(
                                    row()
                                        .w_full()
                                        .gap(8.0)
                                        .px(8.0)
                                        .center_y()
                                        .child(
                                            text(note)
                                                .color(p.muted)
                                                .key(format!("changes-version-note-{i}")),
                                        )
                                        .child(
                                            button(format!("What {turn_name} changed"), p)
                                                .key(format!("changes-version-as-change-{i}"))
                                                .on_press(move |s: &mut State| {
                                                    s.changes.file_turn_as_change.insert(path_toggle.clone());
                                                }),
                                        ),
                                );
                                if let Some(body) = body {
                                    file = file.child(
                                        text(body.clone())
                                            .color(p.text)
                                            .wrap()
                                            .px(8.0)
                                            .py(4.0)
                                            .key(format!("changes-version-body-{i}")),
                                    );
                                }
                            }
                            other => {
                                let mut note_row = row()
                                    .w_full()
                                    .gap(8.0)
                                    .px(8.0)
                                    .center_y()
                                    .child(text(format!("What {turn_name} changed.")).color(p.muted));
                                match other {
                                    Some(locust_core::file_versions::Reversed::Ok(_)) => {
                                        let path_toggle = f.path.clone();
                                        note_row = note_row.child(
                                            button(format!("The file as it was after {turn_name}"), p)
                                                .key(format!("changes-version-as-was-{i}"))
                                                .on_press(move |s: &mut State| {
                                                    s.changes.file_turn_as_change.remove(&path_toggle);
                                                }),
                                        );
                                    }
                                    Some(locust_core::file_versions::Reversed::Err(why)) => {
                                        note_row = note_row.child(
                                            text(format!(
                                                "It cannot be shown as it was, because {why}. The file itself is under Now."
                                            ))
                                            .color(p.muted)
                                            .wrap()
                                            .key(format!("changes-version-refused-{i}")),
                                        );
                                    }
                                    None => {
                                        note_row = note_row.child(
                                            text("The file itself is under Now.").color(p.muted),
                                        );
                                    }
                                }
                                file = file.child(note_row);
                                if is_doc && !panel.as_lines.contains(&i) {
                                    file = file.child(document_change_view(i, &version.file, &s.settings_panel.settings.reply_size, p));
                                } else {
                                    for h in &version.file.hunks {
                                        file = file.child(
                                            text(format!("{} {}", h.range(), h.heading)).color(p.muted),
                                        );
                                        for r in &h.rows {
                                            file = file.child(crate::diff_view::code_row(r, &r.text, 0, &[], None, p));
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        let show_words = is_doc && !panel.as_lines.contains(&i);
                        if show_words {
                            file = file.child(document_change_view(i, f, &s.settings_panel.settings.reply_size, p));
                            file = file.child(
                                button("Show the lines that changed", p)
                                    .key(format!("changes-doc-lines-{i}"))
                                    .on_press(move |s: &mut State| {
                                        s.changes.as_lines.insert(i);
                                    }),
                            );
                        } else {
                            if is_doc {
                                file = file.child(
                                    button("Show it as words", p)
                                        .key(format!("changes-doc-words-{i}"))
                                        .on_press(move |s: &mut State| {
                                            s.changes.as_lines.remove(&i);
                                        }),
                                );
                            }
                            let copy = f.after().map(|after| reply_actions::copy_button(s.copy_feedback.as_ref(), after, p));
                            file = file.child(crate::diff_view::diff_view(
                                s,
                                crate::diff_view::Place::Panel(i),
                                f,
                                diff.truncated,
                                None,
                                (s.changes.folder.to_str(), crate::diff_notes_ui::may_note(s)),
                                copy,
                                p,
                            ));
                        }
                    }
                }
                body = body.child(file);
            }
            if diff.truncated {
                body = body.child(
                    changes_note("The rest is too large to show here. Your own git has all of it.", p, beside),
                );
            }
        }
        None => body = body.child(changes_note("Reading the folder’s changes…", p, beside)),
    }
    let mut content = row().key("changes-body").w_full().grow(1.0).min_h(0.0);
    if beside {
        // ChangesPanel.tsx:170–177 and changesKeys.ts:10–14: the shortcut is
        // handled in the body, not on whatever else is open beside it.
        content = content.on_key(|s: &mut State, event, _| {
            let modifier = if cfg!(target_os = "macos") {
                event.mods.cmd && !event.mods.ctrl
            } else {
                // Rune sets both cmd (primary shortcut) and ctrl here;
                // logo is what Electron calls metaKey (changesKeys.ts:13).
                event.mods.ctrl && !event.mods.logo
            };
            if active(s) && modifier && event.mods.shift && !event.mods.alt
                && (event.is_command('y') || matches!(&event.key, rune::Key::Text(key) if key.eq_ignore_ascii_case("y")))
            {
                s.changes.files = !s.changes.files;
                true
            } else {
                false
            }
        });
    }
    if let Some(side) = side {
        content = content.child(side);
    }
    let l = crate::look::controls::Look::of(p);
    // .lc-viewer, shell.css:20883–20902; the host still controls which pane contains it.
    let frame = col()
        .key("changes-panel")
        .min_w(0.0)
        .h_full()
        .fill(l.c("bg-chrome"))
        .border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-hairline"))
        .border_layout()
        .child(head)
        .child(content.child(
            body.key("changes-diffs").grow(1.0).min_w(0.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }),
        ));
    if let Some(width) = width {
        let frame = frame.w(width).min_w(width).role("complementary").label("Changes");
        if panel.menu { frame.child(more_menu(s, p, beside)) } else { frame }
    } else {
        frame.grow(1.0)
    }
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn scene(s: &mut State) {
    team_scene(s);
    crate::pages::show(s, crate::pages::Page::Changes);
    s.changes = Panel {
        files: true,
        diff: Some(Ok(changes::Folder {
            base: "main".into(),
            branch: "locust/native-changes".into(),
            files: changes::parse(
                "diff --git a/src/cart.ts b/src/cart.ts\n--- a/src/cart.ts\n+++ b/src/cart.ts\n@@ -1,4 +1,4 @@\n /* The cart total. */\n-export const total = (items: number[]) => sum(items) * 2\n+export const total = (items: number[]) => sum(items)\n const label = \"done\"\n return total\n",
            ),
            ..changes::Folder::default()
        })),
        ..Panel::default()
    };
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn undo_scene(s: &mut State) {
    scene(s);
    s.changes.records = vec![(
        "mission_example".into(),
        serde_json::json!({"before":{"src/cart.ts":"old","notes.md":"old"},"after":{"src/cart.ts":"new","notes.md":"new"},"notKept":["video.mp4"]}),
    )];
    s.changes.asking = Some("mission_example".into());
}
#[cfg(any(test, feature = "tooling"))]
pub(super) fn undo_light_scene(s: &mut State) {
    undo_scene(s);
    s.appearance = Some(false);
}

#[cfg(test)]
mod tests {
    #[test]
    fn light_changes_menu_paints_electrons_dropdown_shadow_ring() {
        use super::*;
        use rune::{Env, Runtime};

        let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
        let light = tokens.split_once(":root[data-theme='light'] {").unwrap().1;
        let shadow = light.split_once("--lc-shadow-dropdown: ").unwrap().1.split(';').next().unwrap();
        let ring = shadow.rsplit_once("rgba(").unwrap().1;
        let expected = crate::look::parse_color(&format!("rgba({ring}")).unwrap().premul(1.0);
        let mut rt = Runtime::new(State::default(), |s, _| {
            el().w_full().h_full().child(more_menu(s, &Palette::new(false), true))
        }, (600.0, 400.0), Env::new(false, 1.0));
        rt.frame(0.0);
        let (rect, _) = rt.presented("changes-menu").unwrap();
        assert!(rt.instances.iter().any(|i| i.border == expected && i.rect[2] > rect[2]));
    }


    // Syntax colour is the toolkit's job, so this check of a diff's two sides lives with the window.
    #[test]
    fn a_change_is_coloured_as_two_whole_sides() {
        let f = crate::changes::parse("--- a/cart.ts\n+++ b/cart.ts\n@@ -1,4 +1,4 @@\n /* cart,\n    priced */\n-export const total = 2\n+export const total = 1\n const label = \"done\"\n").remove(0);
        let h = &f.hunks[0];
        let (b, a) = h.sides();
        assert!(b.contains("total = 2"));
        assert!(a.contains("total = 1"));
        for code in [a, b] {
            let highlights = rune_kit::syntax::highlight(Some("ts"), &code);
            assert!(!highlights.is_empty());
            for (range, _) in highlights.iter() {
                assert!(code.get(range.clone()).is_some())
            }
        }
    }

    // ---- Electron renderer/src/the-changes-panel-lists-every-file.test.tsx ----------------------------------------

    const SAMPLE_DIFF: &str = "\
diff --git a/src/cart.py b/src/cart.py
--- a/src/cart.py
+++ b/src/cart.py
@@ -1,2 +1,3 @@
 def total(items):
-    return 0
+    return sum(items)
+
diff --git a/src/shop/price.py b/src/shop/price.py
--- a/src/shop/price.py
+++ b/src/shop/price.py
@@ -1 +1 @@
-PRICE = 1
+PRICE = 2
diff --git a/README.md b/README.md
new file mode 100644
--- /dev/null
+++ b/README.md
@@ -0,0 +1 @@
+# Shop";

    // case: counts each file’s added and removed lines
    #[test]
    fn counts_each_files_added_and_removed_lines() {
        let files = crate::changes::parse(SAMPLE_DIFF);
        let got: Vec<(&str, (usize, usize))> = files.iter().map(|f| (f.path.as_str(), f.counts())).collect();
        assert_eq!(
            got,
            vec![
                ("src/cart.py", (2, 1)),
                ("src/shop/price.py", (1, 1)),
                ("README.md", (1, 0)),
            ]
        );
    }

    // case: groups them by folder, each folder’s own files under it
    #[test]
    fn groups_them_by_folder_each_folders_own_files_under_it() {
        let files = crate::changes::parse(SAMPLE_DIFF);
        let root = crate::changes::tree_of(&files);
        let paths_of = |idxs: &[usize]| -> Vec<&str> { idxs.iter().map(|&i| files[i].path.as_str()).collect() };
        assert_eq!(paths_of(&root.files), vec!["README.md"]);
        let src = root.folder("src").expect("src folder");
        assert_eq!(paths_of(&src.files), vec!["src/cart.py"]);
        let src_subfolders: Vec<&str> = src.folders.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(src_subfolders, vec!["shop"]);
        assert_eq!(paths_of(&src.folder("shop").expect("shop folder").files), vec!["src/shop/price.py"]);

        // And the panel draws the folder tree in the headless window, folders before root files.
        let mut s = super::State::default();
        crate::pages::show(&mut s, crate::pages::Page::Changes);
        s.changes = super::Panel {
            files: true,
            diff: Some(Ok(crate::changes::Folder {
                base: "main".into(),
                branch: "feature".into(),
                showing: "all".into(),
                files,
                ..crate::changes::Folder::default()
            })),
            ..super::Panel::default()
        };
        let mut rt = rune::Runtime::new(
            s,
            |s, _| super::view(s, &super::Palette::new(true)),
            (1000.0, 800.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let mut texts = String::new();
        for t in rt.elements().into_iter().filter_map(|e| e.text) {
            texts.push_str(&t);
            texts.push('\n');
        }
        assert!(texts.contains("src\n"), "src folder heading missing: {texts}");
        assert!(texts.contains("shop\n"), "shop folder heading missing: {texts}");
        assert!(texts.contains("price.py"), "price.py missing: {texts}");
        assert!(texts.contains("README.md"), "README.md missing: {texts}");
        assert!(
            texts.find("src\n").unwrap() < texts.find("README.md").unwrap(),
            "folders must be drawn before root files: {texts}"
        );
    }
}

#[cfg(test)]
#[path = "changes_panel_diff_tests.rs"]
mod changes_panel_diff_tests;
#[cfg(test)]
#[path = "changes_walkthrough_tests.rs"]
mod changes_walkthrough_tests;
#[cfg(test)]
#[path = "changes_document_tests.rs"]
mod changes_document_tests;
#[cfg(test)]
#[path = "changes_versions_tests.rs"]
mod changes_versions_tests;

#[cfg(test)]
#[path = "file_versions_strip_tests.rs"]
mod file_versions_strip_tests;

#[cfg(test)]
#[path = "changes_files_highlight_tests.rs"]
mod changes_files_highlight_tests;

#[cfg(test)]
#[path = "changes_panel_port_tests.rs"]
mod port_tests;

#[cfg(test)]
#[path = "line_counts_ported_tests.rs"]
mod line_counts_ported_tests;

#[cfg(test)]
#[path = "document_change_port_tests.rs"]
mod document_change_port_tests;

#[cfg(test)]
#[path = "changes_tree_file_ported_tests.rs"]
mod changes_tree_file_ported_tests;

#[cfg(test)]
#[path = "changes_panel_redraw_tests.rs"]
mod redraw_tests;

#[cfg(test)]
#[path = "changes_beside_tests.rs"]
mod beside_tests;
