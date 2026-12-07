//! A conversation's reference folders in the composer (ReferenceChips.tsx): the folder chip's menu offers "Add a
//! reference…", the picker adds a folder on this computer through the native dialog, and each reference is a chip
//! above the message box with its access note and a remove button. A new conversation holds its chips as a draft
//! until its first turn binds them.

use super::*;
use locust_core::references;

/// The key the chips belong to: the conversation, or a teammate's new conversation.
fn key_now(s: &State) -> Option<String> {
    conversation_draft_key(s)
}

fn conversation_now(s: &State) -> Option<String> {
    selected_conversation(s).and_then(|(_, c)| c.conversation_id.clone())
}

/// When the conversation on screen changes, its references are read again; a new conversation starts with none.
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
    s.reference_work.repository = TextEdit::default();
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
            Ok(items) => items,
            Err(why) => {
                s.reference_work.load_failed = true;
                s.reference_note = Some(why);
                Vec::new()
            }
        },
        _ => Vec::new(),
    };
    refresh(s);
}

/// The ids a send passes: the chips on screen.
pub(super) fn ids(s: &State) -> Vec<String> {
    s.reference_items.iter().map(|i| i.id.clone()).collect()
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
fn change(s: &mut State, next: Vec<references::Item>) -> Result<(), String> {
    if let Some(id) = conversation_now(s) {
        let store = s.data.as_ref().ok_or("References could not be saved. Nothing was sent.")?;
        let next_ids = next.iter().map(|item| item.id.clone()).collect::<Vec<_>>();
        references::set(store, &id, &next_ids)?;
    }
    s.reference_items = next;
    Ok(())
}

fn kept_add(s: &mut State, item: references::Item) {
    let mut next = s.reference_items.clone();
    next.push(item.clone());
    match change(s, next) {
        Ok(()) => {
            s.reference_picker = false;
            s.reference_work.github = false;
            s.reference_work.repository = TextEdit::default();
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
    if let Err(why) = change(s, next) {
        s.reference_note = Some(why);
        return;
    }
    if let Some(store) = s.data.as_ref()
        && let Err(why) = references::discard(store, id)
    {
        s.reference_note = Some(why);
    }
}

/// The folder chip's menu (Composer.tsx `.lc-menu lc-menu--folders`, "Work in folder"): Add a reference... over its
/// line, then Choose a folder..., open over the folder chip as Electron's is.
pub(super) fn folder_menu(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    if !s.reference_menu {
        return None;
    }
    use crate::thread_view::{menu_card, menu_item, FOLDER_MENU_W};
    let owner = Target::read(s);
    let add = menu_item(l, "folder-menu-reference", "Add a reference...", Some(("Read another folder or GitHub repository", l.c("text-muted"))), false, true)
        .role("menuitem")
        .on_press(move |s: &mut State| {
            if s.reference_menu && owner.current(s) {
                s.reference_menu = false;
                s.reference_work.github = false;
                s.reference_picker = true;
            }
        });
    let choose = menu_item(l, "folder-menu-choose", "Choose a folder...", None, false, true)
        .role("menuitem")
        .on_press_tx(|s: &mut State, tx| {
            s.reference_menu = false;
            crate::restored_folders_card::choose_workspace(s, tx);
        });
    Some(menu_card(l, "folder-menu", FOLDER_MENU_W, "folder-chip").label("Work in folder").child(add).child(choose))
}

/// ReferenceChips.tsx:94–97; shell.css:21845–21875. This uses the same ring, top highlight and paddings as the
/// composer chips without changing the composer or the shared controls for this picker.
fn picker_button(l: &crate::look::controls::Look, words: &str, with_folder: bool, disabled: bool) -> El {
    let ring = rune::Shadow { spread: 1.0, color: l.c("chip-ring"), inset: true, ..rune::Shadow::default() };
    let top = rune::Shadow { y: 1.0, color: l.c("chip-highlight"), inset: true, ..rune::Shadow::default() };
    let pill = row().h(36.0).pl(11.0).pr(14.0).center_y().gap(6.0).radius(crate::look::shape::REFERENCE_CHIPS_PICKER_BUTTON_PILL)
        .fill(l.c("chip-bg")).box_shadow(ring).box_shadow(top)
        .focusable(!disabled).disabled(disabled).role("button")
        .focus_ring(2.0, 2.0, l.c("lime-border-strong")).label(words.to_owned());
    let pill = if disabled {
        pill.opacity(0.5)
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
        pill.child(crate::look::controls::glyph(l, &crate::look::icons::FOLDER, 13.0, Some(l.c("chip-text")))
            .key("reference-folder-icon"))
    } else {
        pill
    };
    pill.child(text(words.to_owned()).font(type_::CHIP_BUTTON).color(l.c("chip-text")))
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
    epoch: u64,
    /// The folder this conversation's turns stood in (references.cwd), which the chips' notes are worked out against.
    pub(crate) cwd: Option<String>,
    tx: std::sync::mpsc::Sender<Answer>,
    rx: std::sync::mpsc::Receiver<Answer>,
}

impl Default for Work {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        Work { github: false, repository: TextEdit::default(), busy: false, load_failed: false, epoch: 0, cwd: None, tx, rx }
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

fn add_github(s: &mut State, owner: &Target) {
    if !available(s, owner) || !s.reference_work.github || s.reference_work.repository.text.trim().is_empty() {
        return;
    }
    let Some(store) = s.data.clone() else {
        s.reference_note = Some("References are not available yet. Nothing was added.".into());
        return;
    };
    // ReferenceChips.tsx:98. The engine validates the GitHub target before it downloads.
    let value: String = s.reference_work.repository.text.chars().take(240).collect();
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
