//! A conversation's reference folders in the composer (ReferenceChips.tsx): the folder chip's menu offers "Add a
//! reference…", the picker adds a folder on this computer through the native dialog, and each reference is a chip
//! above the message box with its access note and a remove button. A new conversation holds its chips as a draft
//! until its first turn binds them.

use super::*;
use locust_core::references;

const REPOSITORY_MAX_LENGTH: usize = 240; // ReferenceChips.tsx:97 maxLength

fn repository_edit() -> TextEdit {
    TextEdit::default().html_input_max_length(REPOSITORY_MAX_LENGTH)
}

/// The key the chips belong to: the conversation, or a teammate's new conversation.
fn key_now(s: &State) -> Option<String> {
    conversation_draft_key(s)
}

fn conversation_now(s: &State) -> Option<String> {
    composer_target(s).and_then(|target| target.conversation_id().map(str::to_owned))
}

/// Reading a saved conversation uses the store; returning to a pending draft restores just its own chips.
pub(super) fn poll(s: &mut State) -> bool {
    let key = key_now(s).unwrap_or_default();
    if s.references_key == key {
        // Answers are heard only for the chips they were asked for: the key is settled first.
        return heard(s);
    }
    s.references_key = key;
    // A download that was running for the chips that went is kept by nothing: heard discards it, now the key is new.
    heard(s);
    s.reference_menu = false;
    s.reference_picker = false;
    s.reference_note = None;
    s.reference_work.github = false;
    s.reference_work.busy = false;
    s.reference_work.repository = repository_edit();
    s.reference_work.epoch = s.reference_work.epoch.wrapping_add(1);
    read_list(s);
    true
}

fn read_list(s: &mut State) {
    s.reference_note = None;
    s.reference_work.load_failed = false;
    s.reference_work.cwd = conversation_now(s).zip(s.data.clone()).and_then(|(id, store)| references::cwd(&store, &id));
    s.reference_items = match (conversation_now(s), s.data.as_ref()) {
        (Some(id), Some(store)) => match references::select(store, Some(&id), None) {
            Ok(items) => {
                // Once these IDs have become the saved conversation's references, they are no longer
                // in an unsent draft (Electron clears its pending draft on sent, ReferenceChips.tsx:55).
                s.reference_work.bound_to_conversation(&items);
                items
            }
            Err(why) => {
                s.reference_work.load_failed = true;
                s.reference_note = Some(why);
                Vec::new()
            }
        },
        (None, _) => s.reference_work.draft_items.get(&s.references_key).cloned().unwrap_or_default(),
        (Some(_), None) => Vec::new(),
    };
    refresh(s);
}

fn ids_of(items: &[references::Item]) -> Vec<String> {
    items.iter().map(|i| i.id.clone()).collect()
}

/// The ids a send from the box `key` passes. A button can open a new conversation and send in one press, before `poll`
/// reads that box's chips, so the list on screen counts only when it is that box's. None: the engine reads the
/// conversation's saved list itself. Every press on a conversation's chips is saved there at once, by any window, and
/// what this one last read may lack what another has put on since.
pub(super) fn ids(s: &State, key: &str) -> Option<Vec<String>> {
    if !key.starts_with("pending:") {
        return None;
    }
    if s.references_key == key {
        return (!s.reference_work.load_failed).then(|| ids_of(&s.reference_items));
    }
    Some(s.reference_work.draft_items.get(key).map(|items| ids_of(items)).unwrap_or_default())
}

/// A first message was accepted while another box was on screen: its references wait in the box it left no longer.
pub(super) fn sent(s: &mut State, key: &str, ids: &[String]) {
    if let Some(draft) = s.reference_work.draft_items.get_mut(key) {
        draft.retain(|item| !ids.contains(&item.id));
    }
    s.reference_work.draft_items.retain(|_, draft| !draft.is_empty());
    if s.references_key == key {
        s.reference_items.retain(|item| !ids.contains(&item.id));
    }
}

pub(super) const WAIT_FOR_REFERENCES: &str = "Wait for the references to be ready. Your message is still in the box.";

/// A folder or repository is still being added to the box on screen.
pub(super) fn pending_here(s: &State) -> bool {
    s.reference_work.busy && key_now(s).as_deref() == Some(s.references_key.as_str())
}

/// The owner and generation of a drawn control. The cached poll key alone can be one frame behind.
#[derive(Clone, PartialEq, Eq)]
struct Target {
    key: Option<String>,
    epoch: u64,
}

impl Target {
    fn read(s: &State) -> Self {
        Self { key: key_now(s), epoch: s.reference_work.epoch }
    }

    fn current(&self, s: &State) -> bool {
        *self == Self::read(s)
            && (s.references_key.is_empty() || self.key.as_deref() == Some(s.references_key.as_str()))
    }
}

fn available(s: &State, owner: &Target) -> bool {
    owner.current(s)
        && s.reference_picker
        && !s.reference_work.busy
        && !s.reference_work.load_failed
        && s.reference_items.len() < references::MAX
}

/// Saved conversations keep the new list first. No chip disappears if the list cannot be saved.
fn change(s: &mut State, mut next: Vec<references::Item>, id: &str, add: bool) -> Result<(), String> {
    if let Some(mission) = conversation_now(s) {
        let store = s.data.as_ref().ok_or("References could not be saved. Nothing was sent.")?;
        next = references::change_item(store, &mission, id, add)?;
    } else if let Some(key) = key_now(s) {
        // ReferenceChips.tsx:58–63: an unsent reference belongs to this draft, not whichever view comes next.
        if next.is_empty() {
            s.reference_work.draft_items.remove(&key);
        } else {
            s.reference_work.draft_items.insert(key, next.clone());
        }
    }
    s.reference_items = next;
    Ok(())
}

fn kept_add(s: &mut State, item: references::Item) {
    let mut next = s.reference_items.clone();
    next.push(item.clone());
    match change(s, next, &item.id, true) {
        Ok(()) => {
            s.reference_picker = false;
            s.reference_work.github = false;
            s.reference_work.repository = repository_edit();
            s.reference_note = None;
        }
        Err(why) => {
            if let Some(store) = &s.data {
                let _ = references::discard(store, &item.id);
            }
            s.reference_note = Some(why);
        }
    }
}

fn add_folder(s: &mut State, tx: &mut Tx, owner: &Target) {
    if !available(s, owner) {
        return;
    }
    s.reference_work.epoch = s.reference_work.epoch.wrapping_add(1);
    let owner = Target::read(s);
    begin_add(s);
    let options = rune::FileDialogOptions { title: "Add a reference folder".into(), ..Default::default() };
    tx.open_folder(options, move |s: &mut State, answer, _tx| {
        if !owner.current(s) {
            return;
        }
        s.reference_work.busy = false;
        let path = match answer {
            Ok(Some(path)) => path,
            Ok(None) => return,
            Err(_) => {
                s.reference_note = Some("The reference could not be added. Nothing was sent.".into());
                return;
            }
        };
        let Some(store) = s.data.as_ref() else {
            s.reference_note = Some("References are not available yet. Nothing was added.".into());
            return;
        };
        if s.reference_items.len() >= references::MAX || s.reference_work.load_failed {
            return;
        }
        match references::add_folder(store, &path) {
            Ok(item) => kept_add(s, item),
            Err(why) => s.reference_note = Some(why),
        }
    });
}

fn begin_add(s: &mut State) {
    s.reference_work.busy = true;
    s.reference_note = None;
}

fn remove(s: &mut State, owner: &Target, id: &str, path: &str) {
    if !owner.current(s) || s.reference_work.busy
        || !s.reference_items.iter().any(|item| item.id == id && item.path == path)
    {
        return;
    }
    let mut next = s.reference_items.clone();
    next.retain(|i| i.id != id);
    s.reference_work.epoch = s.reference_work.epoch.wrapping_add(1);
    if let Err(why) = change(s, next, id, false) {
        s.reference_note = Some(why);
        return;
    }
    if let Some(store) = s.data.as_ref()
        && let Err(why) = references::discard(store, id)
    {
        s.reference_note = Some(why);
    }
}

/// Electron main/folders.ts:176 sorts the registry by last use; App.tsx:10883 omits app installs.
pub(super) fn is_install_folder(path: &std::path::Path) -> bool {
    let install = locust_core::workspace_launch::startup_install_directory(std::env::current_exe().ok().as_deref());
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let real_install = install.map(|dir| std::fs::canonicalize(&dir).ok()
        .as_deref().and_then(std::path::Path::to_str).map(str::to_owned).unwrap_or(dir));
    locust_core::workspace_launch::is_inside_directory(&real.to_string_lossy(), real_install.as_deref(), cfg!(windows))
        || real.join("resources").join("app.asar").is_file()
}

pub(super) fn toggle_folder_menu(s: &mut State) {
    s.reference_menu = !s.reference_menu;
    if !s.reference_menu {
        return;
    }
    let mut recent = s.data.as_ref().and_then(|store| locust_core::folders::load(store).ok()).unwrap_or_default();
    // App.tsx:7460 labels the whole known list before the Composer excludes install folders and slices to eight.
    recent = locust_core::folders::folder_labels(&recent);
    recent.sort_by(|a, b| b.last_used_at.as_deref().unwrap_or("").cmp(a.last_used_at.as_deref().unwrap_or("")));
    // Composer.tsx:2657: this menu shows at most eight remembered folders. The disk is asked about no others: one long
    // forgotten may be on a drive that has to wake first.
    s.reference_work.recent_folders = recent.into_iter()
        .filter(|folder| !is_install_folder(std::path::Path::new(&folder.path))).take(8).collect();
}

fn open_recent_folder(s: &mut State, tx: &mut Tx, owner: &Target, row: &locust_core::folders::KnownFolder) {
    if !s.reference_menu || !owner.current(s) {
        return;
    }
    s.reference_menu = false;
    if s.home.folder_path.as_deref() == Some(row.path.as_str()) {
        return;
    }
    // main/index.ts:6385–6392 resolves the chosen id before moving the window. A stale row cannot
    // open a replacement path, and an install stays forbidden even if it appeared since drawing.
    let latest = s.data.as_ref().and_then(|store| locust_core::folders::load(store).ok())
        .and_then(|folders| folders.into_iter().find(|folder| folder.id == row.id));
    let result = if latest.as_ref().is_none_or(|folder| folder.path != row.path) {
        Err("Locust does not know where that folder is.".to_owned())
    } else if is_install_folder(std::path::Path::new(&row.path)) {
        Err("That is where Locust itself is installed. Pick a project folder instead.".to_owned())
    } else {
        #[cfg(not(test))]
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        #[cfg(test)]
        let now = "2026-11-08T16:24:00.000Z".to_owned();
        crate::pages::open_project_folder(s, std::path::Path::new(&row.path), &now, tx)
    };
    if let Err(why) = result {
        s.reference_note = Some(why);
    }
}

/// Composer.tsx:2655–2688: reference first, radio rows with monospaced paths, then Choose a folder.
pub(super) fn folder_menu(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    if !s.reference_menu {
        return None;
    }
    use crate::thread_view::{menu_card, menu_item, FOLDER_MENU_W};
    let owner = Target::read(s);
    let add_owner = owner.clone();
    let add = menu_item(l, "folder-menu-reference", "Add a reference...", Some(("Read another folder or GitHub repository", l.c("text-muted"))), false, true)
        .role("menuitem")
        .focusable(true)
        .on_press(move |s: &mut State| {
            if s.reference_menu && add_owner.current(s) {
                s.reference_menu = false;
                s.reference_work.github = false;
                s.reference_picker = true;
            }
        });
    let pick_owner = owner.clone();
    let choose = menu_item(l, "folder-menu-choose", "Choose a folder...", None, false, true)
        .role("menuitem")
        .focusable(true)
        .on_press_tx(move |s: &mut State, tx| {
            if s.reference_menu && pick_owner.current(s) {
                s.reference_menu = false;
                crate::restored_folders_card::choose_workspace(s, tx);
            }
        });
    let mut menu = crate::window_glass::frosted_surface(s, l.dark, menu_card(l, "folder-menu", FOLDER_MENU_W, "folder-chip")).label("Work in folder").child(add);
    for folder in &s.reference_work.recent_folders {
        let chosen = s.home.folder_path.as_deref() == Some(folder.path.as_str());
        // shell.css:13402–13455,20456–20460: the usual row, with a single ellipsized .lc-mono path.
        let words = col().grow(1.0).shrink().min_w(0.0).gap(2.0)
            .child(text(folder.name.clone()).font(l.ty.control).color(l.c("text-primary")))
            .child(text(folder.path.clone()).font(l.ty.body.mono().lh(l.ty.body.size * 1.4))
                .color(l.c("text-muted")).w_full().truncate().shrink());
        let picked = folder.clone();
        let drawn_owner = owner.clone();
        // shell.css:13413,13416–13418; the same fade as the chat-mode rows.
        let hover = rune::Curve::tween(crate::look::motion::CHAT_MODE_ITEM_HOVER_SECONDS, rune::Easing::EASE);
        let row = row().key(format!("folder-menu-recent-{}", folder.id)).w_full().items_start()
            .gap(l.t.px("space-4")).py(10.0).px(12.0).child(words)
            .children(chosen.then(|| crate::look::controls::glyph(l, &crate::look::icons::CHECK, 13.0, Some(l.c("text-secondary")))))
            .hover(l.c("hover-surface-strong")).hover_motion(hover, hover).role("menuitemradio").checked(chosen)
            .label(folder.name.clone()).help(folder.path.clone()).focusable(true)
            .on_press_tx(move |s: &mut State, tx| open_recent_folder(s, tx, &drawn_owner, &picked));
        menu = menu.child(row);
    }
    Some(menu.child(choose))
}

/// ReferenceChips.tsx:94–97; shell.css:21845–21875. This uses the same ring, top highlight and paddings as the
/// composer chips without changing the composer or the shared controls for this picker.
fn picker_button(l: &crate::look::controls::Look, words: &str, with_folder: bool, disabled: bool) -> El {
    // ReferenceChips.tsx:94–97; shell.css:9153–9156. Disabled changes
    // the inherited ink, not the opacity of the text or its metal pill.
    let ink = l.c(if disabled { "text-muted" } else { "chip-text" });
    let ring = rune::Shadow { spread: 1.0, color: l.c("chip-ring"), inset: true, ..rune::Shadow::default() };
    let top = rune::Shadow { y: 1.0, color: l.c("chip-highlight"), inset: true, ..rune::Shadow::default() };
    let pill = row().h(36.0).pl(11.0).pr(14.0).center_y().gap(6.0).radius(crate::look::shape::REFERENCE_CHIPS_PICKER_BUTTON_PILL)
        .fill(l.c("chip-bg")).box_shadow(ring).box_shadow(top)
        .focusable(!disabled).disabled(disabled).role("button")
        .focus_ring(2.0, 2.0, l.c("lime-border-strong")).label(words.to_owned());
    let pill = if disabled {
        pill
    } else {
        let rest = l.c("chip-bg");
        let hover = l.c("chip-bg-hover");
        // Rune composites hover over the fill; CSS replaces it.
        let hover = if rest.a < 1.0 && hover.a > rest.a {
            let a = (hover.a - rest.a) / (1.0 - rest.a);
            let channel = |w: f32, u: f32| ((w * hover.a - u * rest.a * (1.0 - a)) / a).clamp(0.0, 1.0);
            Color { r: channel(hover.r, rest.r), g: channel(hover.g, rest.g), b: channel(hover.b, rest.b), a }
        } else {
            hover
        };
        pill.hover(hover)
    };
    let pill = if with_folder {
        pill.child(crate::look::controls::glyph(l, &crate::look::icons::FOLDER, 13.0, Some(ink))
            .key("reference-folder-icon"))
    } else {
        pill
    };
    pill.child(text(words.to_owned()).font(type_::CHIP_BUTTON).color(ink))
}

fn reference_note(l: &crate::look::controls::Look, words: impl Into<String>) -> El {
    // shell.css:25011 (10.5px, UI face, inherited line height).
    text(words.into()).font(label_font(l)).color(l.c("text-muted")).wrap()
}

fn label_font(l: &crate::look::controls::Look) -> rune::TextStyle {
    let size = l.t.px("text-mono-label");
    rune::TextStyle { size, ..type_::LABEL }.lh(size * type_::LEADING)
}

/// The picker and the chips beside the message box. Its mount is owned by thread_view.rs.
pub(super) fn view(s: &State, l: &crate::look::controls::Look, teammate: &Teammate) -> Option<El> {
    if !s.reference_picker && s.reference_items.is_empty() && s.reference_note.is_none() && !s.reference_work.busy {
        return None;
    }
    let owner = Target::read(s);
    let gap = l.t.px("space-2");
    let inset = l.t.px("space-3");
    let body = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
    let edge = |e: El| e.radius(l.t.px("radius-control")).border(1.0, l.c("border-control"))
        .border_layout().fill(l.c("hover-surface"));
    let caption = |words: &str| text(words.to_owned()).font(body).color(l.c("text-muted")).wrap().mt(gap).mb(gap);
    let mut out = col().w_full().key("conversation-reference-panel");
    if s.reference_picker {
        let mut picker = col()
            .key("reference-picker")
            .role("group")
            .label("Add a reference")
            .w_full()
            .mt(gap).mb(gap).padding(inset)
            .child(
                row().w_full().center_y()
                    .child(text("Add a reference").font(body).color(l.c("text-primary")))
                    .child(rune::spacer())
                    .child(
                        reference_icon_button(l, "Close reference picker", false)
                            .key("reference-picker-close")
                            .on_press({
                                let owner = owner.clone();
                                move |s: &mut State| if owner.current(s) { s.reference_picker = false; }
                            }),
                    ),
            )
            .child(caption("Another folder to read alongside this conversation. Your chosen mode stays the same."));
        picker = if s.reference_items.len() >= references::MAX {
            picker.child(caption("Five references are attached. Remove one to add another."))
        } else {
            let busy = !available(s, &owner);
            let folder = picker_button(l, "Folder on this computer", true, busy).key("reference-add-folder");
            let github = picker_button(l, "GitHub repository", false, busy).key("reference-github");
            let choices = row().gap(inset).flex_wrap()
                .child(if busy { folder } else { folder.on_press_tx({
                    let owner = owner.clone();
                    move |s: &mut State, tx: &mut Tx| add_folder(s, tx, &owner)
                }) })
                .child(if busy { github } else { github.on_press({
                    let owner = owner.clone();
                    move |s: &mut State| if available(s, &owner) { show_github(s); }
                }) });
            picker = picker.child(choices);
            if s.reference_work.github {
                let empty = s.reference_work.repository.text.trim().is_empty();
                let add = picker_button(l, "Add repository", false, busy || empty).key("reference-add-repository");
                picker = picker.child(
                    col().w_full().mt(inset).items_start()
                        .child(
                            col().w_full().gap(gap)
                                .child(text("GitHub repository").font(body).color(l.c("text-primary")))
                                .child(
                                    text_input(&s.reference_work.repository, body)
                                        .key("reference-repository")
                                        .single_line()
                                        .label("GitHub reference repository")
                                        .w_full().min_w(0.0)
                                        .color(l.c("text-primary"))
                                        .placeholder("owner/repo or https://github.com/owner/repo", l.c("text-faint"))
                                        .fill(Color::TRANSPARENT)
                                        .padding(gap)
                                        .border(1.0, l.c("border-control")).border_layout()
                                        .radius(l.t.px("radius-control"))
                                        .on_input_key({
                                            let owner = owner.clone();
                                            move |s: &mut State, key: &KeyEvent, _: &mut Tx| {
                                                if key.key == Key::Enter {
                                                    add_github(s, &owner);
                                                    true
                                                } else {
                                                    false
                                                }
                                            }
                                        })
                                        .on_edit(|s: &mut State| &mut s.reference_work.repository),
                                ),
                        )
                        .child(if busy || empty { add } else { add.on_press({
                            let owner = owner.clone();
                            move |s: &mut State| add_github(s, &owner)
                        }) }.mt(inset))
                        .child(caption("A shallow copy, up to 500 MB, kept on this computer. Private repositories use your gh sign-in; Locust never signs you in.")),
                );
            }
            picker
        };
        out = out.child(edge(picker));
    }
    if s.reference_work.busy {
        out = out.child(reference_note(l, "Adding reference…").role("status").key("reference-status"));
    }
    if let Some(note) = &s.reference_note {
        out = out.child(reference_note(l, note.clone()).role("alert").key("reference-error"));
    }
    if s.reference_work.load_failed {
        out = out.child(row().key("reference-retry").self_start().role("button").focusable(true)
            .label("Retry references").child(text("Retry references").font(body).color(l.c("text-primary")))
            .on_press({
                let owner = owner.clone();
                move |s: &mut State| if owner.current(s) && s.reference_work.load_failed && !s.reference_work.busy {
                    read_list(s);
                }
            }));
    }
    if !s.reference_items.is_empty() {
        let runtime = teammate.runtime.as_deref().unwrap_or("codex");
        let mut chips = row().w_full().gap(gap).py(gap).flex_wrap()
            .role("group").label("Conversation references");
        for item in &s.reference_items {
            let folder = s.reference_work.cwd.as_deref().or(teammate.folder.as_deref());
            let (include, note) = references::access(runtime, &teammate.runs_in, &item.path, folder, false);
            let note = match &item.problem {
                Some(problem) => format!("{note} {problem}"),
                None => note.to_owned(),
            };
            let id = item.id.clone();
            let path = item.path.clone();
            let busy = s.reference_work.busy || !owner.current(s);
            let remove_button = reference_icon_button(l, &format!("Remove reference {}", item.name), busy)
                .key(format!("reference-remove-{}", item.id));
            let chip = row().key(format!("reference-chip-{}", item.id))
                .gap(gap).padding(gap).min_w(0.0).center_y()
                .child(crate::look::controls::glyph(l, &crate::look::icons::FOLDER, 12.0, Some(l.c("text-muted"))))
                .child(
                    col().gap(2.0).min_w(0.0).shrink()
                        .child(text(item.name.clone()).font(label_font(l).mono()).color(l.c("text-primary")).wrap())
                        .child(reference_note(l, note)),
                )
                .child(if busy { remove_button } else { remove_button.on_press({
                    let owner = owner.clone();
                    move |s: &mut State| remove(s, &owner, &id, &path)
                }) })
                .help(item.path.clone());
            let chip = edge(chip);
            // CSS leaves the words and controls at the same opacity on the unavailable chip.
            chips = chips.child(if include { chip } else { chip.border_dash(3.0, 2.0) });
        }
        out = out.child(chips);
    }
    Some(out)
}

fn reference_icon_button(l: &crate::look::controls::Look, title: &str, disabled: bool) -> El {
    // The 12px SVG is centered in the inherited line box, before the 4px button padding.
    let line = type_::BODY_INHERITED.size * type_::LEADING;
    row().padding(l.t.px("space-2")).center().role("button").label(title.to_owned())
        .focusable(!disabled).disabled(disabled)
        .child(row().h(line).center_y()
            .child(crate::look::controls::glyph(l, &crate::look::icons::CLOSE, 12.0, Some(l.c("text-muted")))))
}

/// What a download answers, on its own thread: the chips' key it was asked for, and the copy or why not.
enum Answer {
    Listed(Target, Result<Vec<references::Item>, String>),
    Added(Target, Result<references::Item, String>),
}

/// The GitHub half of the picker: the box, a download running, and where its answers arrive.
pub(crate) struct Work {
    pub(crate) github: bool,
    pub(crate) repository: TextEdit,
    pub(crate) busy: bool,
    load_failed: bool,
    draft_items: std::collections::HashMap<String, Vec<references::Item>>,
    recent_folders: Vec<locust_core::folders::KnownFolder>,
    epoch: u64,
    /// The folder this conversation's turns stood in (references.cwd), which the chips' notes are worked out against.
    pub(crate) cwd: Option<String>,
    tx: std::sync::mpsc::Sender<Answer>,
    rx: std::sync::mpsc::Receiver<Answer>,
}

impl Default for Work {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Work { github: false, repository: repository_edit(), busy: false, load_failed: false, draft_items: Default::default(), recent_folders: Vec::new(), epoch: 0, cwd: None, tx, rx }
    }
}

impl Work {
    fn bound_to_conversation(&mut self, saved: &[references::Item]) {
        if saved.is_empty() {
            return;
        }
        self.draft_items.retain(|_, draft| {
            draft.retain(|item| !saved.iter().any(|bound| bound.id == item.id));
            !draft.is_empty()
        });
    }
}

/// A conversation's stale GitHub copies are downloaded again off the window's thread; the chips change when they land.
fn refresh(s: &mut State) {
    let (Some(id), Some(store)) = (conversation_now(s), s.data.clone()) else { return };
    let now = locust_core::pull_requests::now_ms();
    if !s.reference_items.iter().any(|item| references::needs_refresh(item, now)) {
        return;
    }
    let (owner, tx) = (Target::read(s), s.reference_work.tx.clone());
    std::thread::spawn(move || {
        let _ = tx.send(Answer::Listed(owner, references::list(&store, &references::Copies::default(), Some(&id))));
    });
}

/// Answers from the download thread, for the chips still on screen.
fn heard(s: &mut State) -> bool {
    let mut changed = false;
    while let Ok(answer) = s.reference_work.rx.try_recv() {
        changed = true;
        match answer {
            Answer::Listed(owner, listed) if owner.current(s) => match listed {
                Ok(items) => s.reference_items = items,
                Err(why) => s.reference_note = Some(why),
            },
            Answer::Listed(..) => {}
            Answer::Added(owner, added) => {
                let here = owner.current(s);
                if here {
                    s.reference_work.busy = false;
                }
                match added {
                    Ok(item) if here && s.reference_items.len() < references::MAX => {
                        kept_add(s, item);
                    }
                    // Asked for in a conversation no longer on screen: the copy is kept by nothing, so it goes.
                    Ok(item) => {
                        if let Some(store) = s.data.clone() {
                            let _ = references::discard(&store, &item.id);
                        }
                    }
                    Err(why) if here => s.reference_note = Some(why),
                    Err(_) => {}
                }
            }
        }
    }
    changed
}

fn show_github(s: &mut State) {
    // ReferenceChips.tsx:97: move focus directly into the newly opened field.
    s.reference_work.github = true;
    s.reference_work.repository.focused = true;
}

fn capped_repository(text: &str) -> &str {
    let mut left = REPOSITORY_MAX_LENGTH;
    for (i, ch) in text.char_indices() {
        let Some(next) = left.checked_sub(ch.len_utf16()) else { return &text[..i] };
        left = next;
    }
    text
}

fn add_github(s: &mut State, owner: &Target) {
    if !available(s, owner) || !s.reference_work.github || s.reference_work.repository.text.trim().is_empty() {
        return;
    }
    let Some(store) = s.data.clone() else {
        s.reference_note = Some("References are not available yet. Nothing was added.".into());
        return;
    };
    // ReferenceChips.tsx:97. Defend the same UTF-16 boundary at dispatch, even if a stale edit was injected.
    let value = capped_repository(&s.reference_work.repository.text).to_owned();
    s.reference_work.epoch = s.reference_work.epoch.wrapping_add(1);
    begin_add(s);
    let (owner, tx) = (Target::read(s), s.reference_work.tx.clone());
    std::thread::spawn(move || {
        let _ = tx.send(Answer::Added(owner, references::github(&store, &references::Copies::default(), &value)));
    });
}

#[cfg(test)]
#[path = "reference_chips_port_tests.rs"]
mod port_tests;

#[cfg(test)]
mod composer_redraw_tests {
    use super::*;
    use rune::{Env, Runtime};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn fixture() -> (Fixture, State, Vec<String>) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!("locust-composer-folders-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let temp = Fixture(root);
        for folder in ["native", "electron"] {
            std::fs::create_dir_all(temp.0.join(folder)).unwrap();
        }
        let data = crate::store::Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
        let mut ids = Vec::new();
        for i in 0..10 {
            let path = temp.0.join(format!("project-{i}"));
            std::fs::create_dir(&path).unwrap();
            let heard = locust_core::folders::use_folder(&data, &path, &format!("2026-11-08T16:24:{i:02}.000Z")).unwrap();
            ids.push(heard.id);
        }
        let mut s = State::default();
        crate::scenes::thread_next_scene(&mut s);
        s.browser.initialized = true;
        s.home.folder_path = Some(temp.0.join("project-9").to_string_lossy().into_owned());
        s.data = Some(data);
        (temp, s, ids)
    }

    fn window(s: State, dark: bool, smoothing: rune::FontSmoothing) -> Runtime<State> {
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(smoothing);
        let mut rt = Runtime::with_text(s, crate::view, (1215.0, 900.0), Env::new(dark, 1.0), fonts);
        frame(&mut rt);
        rt
    }

    // case: Composer.tsx:2654–2672; shell.css:13413,13416–13418: recent folders inherit the menu hover.
    #[test]
    fn a_recent_folder_fades_to_the_menu_hover_ink() {
        let (_fixture, s, ids) = fixture();
        let mut rt = window(s, true, rune::FontSmoothing::Off);
        press(&mut rt, "folder-chip");
        rt.pointer_move(1.0, 1.0);
        frame(&mut rt);
        let key = format!("folder-menu-recent-{}", ids.last().unwrap());
        let (x, y) = rt.find(&key).expect("the saved recent folder in the mounted menu");
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(0.035);
        let during = rt.elements().into_iter().find(|node| node.key.as_deref() == Some(key.as_str())).unwrap().hover;
        assert!(during > 0.0 && during < 1.0, "hover must be part way through, got {during}");
        frame(&mut rt);
        let ink = crate::look::controls::Look::new(true).c("hover-surface-strong");
        assert_eq!(rt.painted_fill(&key).map(|c| c.hex()), Some(ink.hex()));
    }

    fn frame(rt: &mut Runtime<State>) {
        for _ in 0..24 { rt.frame(1.0 / 60.0); }
    }

    fn press(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        frame(rt);
    }

    fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no {key}"))
    }

    #[test]
    fn folder_chip_lists_eight_recent_folders_in_order_and_switches_through_the_window() {
        // case: Composer.tsx:2650–2688, App.tsx:10882–10889; main/folders.ts:176.
        let _families = rune::text::with_families("Figtree", "Geist Mono");
        for (dark, smoothing) in [(true, rune::FontSmoothing::Off), (false, rune::FontSmoothing::On)] {
            let (temp, s, ids) = fixture();
            let mut rt = window(s, dark, smoothing);
            press(&mut rt, "folder-chip");
            assert!(rt.state.reference_menu && rt.find("folder-menu").is_some(), "the folder chip opens its menu");
            let keyed: Vec<_> = rt.elements().into_iter()
                .filter_map(|e| e.key?.strip_prefix("folder-menu-recent-").map(str::to_owned)).collect();
            assert_eq!(keyed, ids[2..].iter().rev().cloned().collect::<Vec<_>>(), "the mounted menu shows the newest eight");
            let top = info(&rt, &format!("folder-menu-recent-{}", ids[9]));
            let next = info(&rt, &format!("folder-menu-recent-{}", ids[8]));
            assert_eq!(top.role, "menuitemradio");
            let here = temp.0.join("project-9").to_string_lossy().into_owned();
            assert_eq!(top.help.as_deref(), Some(here.as_str()));
            assert!(info(&rt, "folder-menu-reference").rect[1] < top.rect[1]);
            assert!(next.rect[1] < info(&rt, "folder-menu-choose").rect[1]);
            press(&mut rt, &format!("folder-menu-recent-{}", ids[8]));
            assert_eq!(rt.state.home.folder_path.as_deref(), temp.0.join("project-8").to_str());
            assert!(!rt.state.reference_menu, "the real switch closes this menu");
        }
    }

    #[test]
    fn a_remembered_folder_that_holds_a_locust_install_is_left_out_of_the_menu() {
        // case: App.tsx:10883 and main/index.ts:2068–2069,5875: the folder list never offers where Locust is installed.
        let _families = rune::text::with_families("Figtree", "Geist Mono");
        let (temp, s, ids) = fixture();
        let install = temp.0.join("project-7").join("resources");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("app.asar"), b"").unwrap();
        let mut rt = window(s, true, rune::FontSmoothing::Off);
        press(&mut rt, "folder-chip");
        let keyed: Vec<_> = rt.elements().into_iter()
            .filter_map(|e| e.key?.strip_prefix("folder-menu-recent-").map(str::to_owned)).collect();
        let want: Vec<_> = [9, 8, 6, 5, 4, 3, 2, 1].iter().map(|&i| ids[i].clone()).collect();
        assert_eq!(keyed, want, "the install folder is skipped and the next older folder fills the eighth row");
    }

    #[test]
    fn pressing_the_folder_already_open_only_closes_the_menu() {
        // case: Composer.tsx:2655–2688: the checked row is the open window's folder; choosing it switches nothing.
        let _families = rune::text::with_families("Figtree", "Geist Mono");
        let (temp, s, ids) = fixture();
        let mut rt = window(s, true, rune::FontSmoothing::Off);
        press(&mut rt, "folder-chip");
        press(&mut rt, &format!("folder-menu-recent-{}", ids[9]));
        assert!(!rt.state.reference_menu, "the press closes the menu");
        assert_eq!(rt.state.home.folder_path.as_deref(), temp.0.join("project-9").to_str());
        let stored = locust_core::folders::load(rt.state.data.as_ref().unwrap()).unwrap();
        let here = stored.iter().find(|f| f.id == ids[9]).unwrap();
        assert_eq!(here.last_used_at.as_deref(), Some("2026-11-08T16:24:09.000Z"), "the open folder is not opened again");
    }

    #[test]
    fn a_recent_folder_that_disappeared_says_why_without_switching() {
        // case: main/index.ts:6385–6392, folder switch refuses a missing folder and reports its path.
        let _families = rune::text::with_families("Figtree", "Geist Mono");
        let (temp, s, ids) = fixture();
        let mut rt = window(s, true, rune::FontSmoothing::Off);
        press(&mut rt, "folder-chip");
        let gone = temp.0.join("project-8");
        std::fs::remove_dir(&gone).unwrap();
        press(&mut rt, &format!("folder-menu-recent-{}", ids[8]));
        assert_eq!(rt.state.home.folder_path.as_deref(), temp.0.join("project-9").to_str());
        let refusal = info(&rt, "reference-error");
        assert_eq!(refusal.role, "alert");
        let expected = format!("{} is not there any more.", gone.display());
        assert_eq!(refusal.text.as_deref(), Some(expected.as_str()));
    }

    #[test]
    fn tagged_chip_names_untag_and_removes_only_that_teammate() {
        // case: Composer.tsx:2144–2165; shell.css:13789–13814.
        let _families = rune::text::with_families("Figtree", "Geist Mono");
        let (_temp, mut s, _) = fixture();
        let names = s.teammates.iter().filter(|m| Some(m.id.as_str()) != s.teammates.get(s.selected).map(|t| t.id.as_str()))
            .map(|m| (m.id.clone(), m.name.clone())).take(2).collect::<Vec<_>>();
        assert_eq!(names.len(), 2, "the tag fixture has two additional teammates");
        let (id, name) = &names[0];
        s.tagged = vec![names[1].0.clone()];
        s.draft.replace_text(format!("@{name}"));
        let mut rt = window(s, true, rune::FontSmoothing::Off);
        let choice_key = format!("tag-choice-{id}");
        let title = format!("Tag {name}: they are sent this message too");
        assert_eq!(info(&rt, &choice_key).help.as_deref(), Some(title.as_str()));
        press(&mut rt, &choice_key);
        let key = format!("untag-{id}");
        let button = info(&rt, &key);
        assert!(button.focusable);
        assert_eq!(button.role, "button");
        let label = format!("Untag {name}");
        assert_eq!(button.label.as_deref(), Some(label.as_str()));
        assert_eq!(button.help.as_deref(), Some(label.as_str()));
        let text = format!("@{name} ×");
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(text.as_str())));
        press(&mut rt, &key);
        assert_eq!(rt.state.tagged, vec![names[1].0.clone()]);
    }

    #[test]
    fn queued_discard_has_electrons_accessible_name_and_discards_only_the_current_queue() {
        // case: Composer.tsx:1974–1976, Discard the queued message.
        let _families = rune::text::with_families("Figtree", "Geist Mono");
        let (_temp, mut s, _) = fixture();
        let key = queue_key_now(&s).expect("the current thread has a queue key");
        let queued = composer::QueuedRow {
            id: "composer-redraw-current".into(), key, text: "A queued follow-up".into(),
            origin: composer::Origin::Person, attachments: vec![], issue: None,
            restored: false, held: None, retry_at: None, wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
        };
        s.queue_rows = vec![queued.clone(), composer::QueuedRow {
            id: "composer-redraw-other".into(), key: "other-conversation".into(), ..queued
        }];
        let mut rt = window(s, false, rune::FontSmoothing::On);
        let button = info(&rt, "queued-discard");
        assert_eq!(button.role, "button");
        assert!(button.focusable);
        assert_eq!(button.label.as_deref(), Some("Discard the queued message"));
        press(&mut rt, "queued-discard");
        assert_eq!(rt.state.queue_rows.len(), 1);
        assert_eq!(rt.state.queue_rows[0].key, "other-conversation");
    }

    #[test]
    fn attachment_group_names_the_count_and_a_stale_remove_does_not_touch_its_neighbor() {
        // case: Composer.tsx:2175,2190–2203; remove the exact entry, not anything sitting at its old index.
        let _families = rune::text::with_families("Figtree", "Geist Mono");
        let (_temp, mut s, _) = fixture();
        s.attached = vec!["notes.txt".into(), "kept.txt".into()];
        let mut rt = window(s, true, rune::FontSmoothing::Off);
        assert_eq!(info(&rt, "composer-attachments").label.as_deref(), Some("2 files attached"));
        let remove = info(&rt, "remove-attachment-notes.txt");
        assert_eq!(remove.label.as_deref(), Some("Remove notes.txt"));
        assert_eq!(remove.help.as_deref(), Some("notes.txt — click to remove"));
        press(&mut rt, "remove-attachment-notes.txt");
        assert_eq!(rt.state.attached, vec!["kept.txt"]);
        let (x, y) = rt.find("remove-attachment-kept.txt").expect("remaining remove");
        rt.state.attached[0] = "replaced.txt".to_owned(); // replacement arrived before another frame
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        frame(&mut rt);
        assert_eq!(rt.state.attached, vec!["replaced.txt"]);
    }
    #[test]
    fn job231_recent_folder_names_are_disambiguated_before_the_eight_row_cut_and_press_keeps_the_id() {
        let (temp, mut s, _) = fixture();
        let store = s.data.as_ref().unwrap().clone();
        let first = temp.0.join("First").join("Shared");
        let second = temp.0.join("Second").join("Shared");
        let hidden = temp.0.join("Older").join("Collision");
        let newest = temp.0.join("Newer").join("Collision");
        for p in [&first,&second,&hidden,&newest] { std::fs::create_dir_all(p).unwrap(); }
        let old = locust_core::folders::use_folder(&store, &hidden, "2025-01-01T00:00:00Z").unwrap();
        let a = locust_core::folders::use_folder(&store, &first, "2027-01-01T00:00:01Z").unwrap();
        let b = locust_core::folders::use_folder(&store, &second, "2027-01-01T00:00:02Z").unwrap();
        let c = locust_core::folders::use_folder(&store, &newest, "2027-01-01T00:00:03Z").unwrap();
        s.home.folder_path=Some(first.to_string_lossy().into_owned());
        let mut rt = window(s, true, rune::FontSmoothing::Off);
        press(&mut rt, "folder-chip");
        for (record, words) in [(&a,"Shared (First)"),(&b,"Shared (Second)"),(&c,"Collision (Newer)")] {
            let key=format!("folder-menu-recent-{}",record.id);
            let drawn=info(&rt,&key);
            assert_eq!(drawn.label.as_deref(),Some(words));
            assert_eq!(drawn.help.as_deref(),Some(record.path.as_str()));
            assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some(words) && e.path.starts_with(&format!("{}/",drawn.path))),"label is drawn, not only accessible");
        }
        assert!(rt.find(&format!("folder-menu-recent-{}",old.id)).is_none());
        assert_eq!(rt.state.home.folder_path.as_deref(),Some(a.path.as_str()));
        press(&mut rt,&format!("folder-menu-recent-{}",b.id));
        assert_eq!(rt.state.home.folder_path.as_deref(),Some(b.path.as_str()));
        let rows=locust_core::folders::load(&store).unwrap();
        assert_eq!(rows.iter().find(|r|r.id==a.id).unwrap().name,"Shared");
        assert_eq!(rows.iter().find(|r|r.id==b.id).unwrap().name,"Shared");
        assert_eq!(rows.iter().find(|r|r.id==b.id).unwrap().path,b.path);
    }

}
