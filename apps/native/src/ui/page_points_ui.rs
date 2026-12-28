//! Point at a part of the browser page (Electron `BrowserPanel.tsx` BrowserPointButton and `PagePointChips.tsx`,
//! 0.660): the point button in the browser panel (and Ctrl+Shift+C, ⌘⇧C here), the parts waiting in the chat box with
//! a note each and a way to remove them, and Send, which carries each as a block a teammate reads as page content and
//! its picture as an attachment. What is read, and whether a picture may be taken, is `locust_core::browser_point`'s;
//! the page itself is run by the WKWebView host (`browser_mac::point`).

use super::*;
use locust_core::browser_point::{
    PagePointChip, PointAnswer, PointControl, add_page_point, begin_browser_point, browser_point_control, is_browser_point_shortcut,
    message_of_page_points, note_on_page_point, style_summary, without_page_point,
};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

/// How long a pick may wait on the person before it is let go (Electron `PICK_WAIT_MS`).
const PICK_WAIT: Duration = Duration::from_secs(5 * 60);
/// Electron `.lc-pagepoint__shot`: 72x48 screenshot thumbnail beside the chip's text.
const SHOT_WIDTH: f32 = 72.0;
const SHOT_HEIGHT: f32 = 48.0;
pub(super) const PAGE_PARTS_FOLDER: &str = "page-parts";

#[derive(Default)]
pub(super) struct PagePoints {
    pub chips: Vec<PagePointChip>,
    /// Each chip's note as it is typed, by chip id.
    pub notes: HashMap<String, TextEdit>,
    /// Decoded thumbnail images keyed by picture file path.
    pub pictures: std::cell::RefCell<HashMap<String, Option<rune::Image>>>,
    /// A pick running in a tab: its answer, when it began, and the tab.
    pub waiting: Option<(Receiver<PointAnswer>, Instant, u64)>,
    /// The address of a page that would not run the picker.
    pub blocked: Option<String>,
    pub next: u64,
    /// The parts the message being sent took out of the box, until its send holds them.
    pub going: Vec<Part>,
    /// The parts waiting in drafts that are not on screen, by draft.
    pub parked: HashMap<String, Vec<Part>>,
}

/// A part and its note as it is typed.
pub(super) type Part = (PagePointChip, Option<TextEdit>);

fn active_tab(s: &State) -> Option<(u64, String)> {
    active_of(&crate::invariants::lock(&s.browser.host))
}

fn active_of(host: &crate::browser::Host) -> Option<(u64, String)> {
    host.tabs.iter().find(|t| Some(t.id) == host.active).map(|t| (t.id, t.url.clone()))
}

pub(super) fn control(s: &State) -> PointControl {
    control_of(&crate::invariants::lock(&s.browser.host), s)
}

/// The button's state from a host already held (the panel draws with it locked).
pub(super) fn control_of(host: &crate::browser::Host, s: &State) -> PointControl {
    let page = active_of(host).filter(|(_, url)| !url.is_empty());
    let blocked = page.as_ref().is_some_and(|(_, url)| s.page_points.blocked.as_deref() == Some(url.as_str()));
    browser_point_control(host.refusal.as_deref(), blocked, s.page_points.waiting.is_some(), page.is_some())
}

/// Starts a pick in the open tab, or lets the running one go.
pub(super) fn toggle(s: &mut State) {
    if let Some((_, _, tab)) = &s.page_points.waiting {
        push(s, *tab, crate::browser::Command::CancelPoint);
        return;
    }
    let refusal = crate::invariants::lock(&s.browser.host).refusal.clone();
    if let Err(why) = begin_browser_point(refusal.as_deref()) {
        s.status = why;
        s.status_tone = StatusTone::Muted;
        return;
    }
    if control(s).disabled {
        return;
    }
    let Some((tab, _)) = active_tab(s) else { return };
    let (reply, answer) = sync_channel(1);
    push(s, tab, crate::browser::Command::Point { reply });
    s.page_points.waiting = Some((answer, Instant::now(), tab));
}

fn push(s: &State, tab: u64, command: crate::browser::Command) {
    let mut host = crate::invariants::lock(&s.browser.host);
    if let Some(t) = host.tabs.iter_mut().find(|t| t.id == tab) {
        t.commands.push_back(command);
    }
}

/// Ctrl+Shift+C (⌘⇧C) points while the browser is open.
pub(super) fn key(s: &mut State, event: &KeyEvent, repeat: bool) -> bool {
    // BrowserPanel.tsx:154–166 handles the visible browser's Escape and
    // ignores OS repeats of the shortcut before invoking pointRef.
    if !crate::invariants::lock(&s.browser.host).open { return false; }
    if event.key == Key::Escape && s.page_points.waiting.is_some() {
        toggle(s);
        return true;
    }
    let c = match &event.key {
        Key::Command(k) => *k,
        Key::Text(t) if event.mods.ctrl => t.chars().next().unwrap_or(' '),
        _ => return false,
    };
    if !is_browser_point_shortcut(event.mods.ctrl, event.mods.cmd, event.mods.shift, event.mods.alt, c) {
        return false;
    }
    if !repeat { toggle(s); }
    true
}

/// The pick's answer, when it has come: a part goes into the box with its picture; a page that will not run the
/// picker is remembered so its button says so; a pick left too long is let go.
pub(super) fn poll(s: &mut State) -> bool {
    let Some((answer, began, tab)) = &s.page_points.waiting else { return false };
    let (began, tab) = (*began, *tab);
    let answer = match answer.try_recv() {
        Ok(answer) => answer,
        Err(TryRecvError::Empty) => {
            if began.elapsed() > PICK_WAIT {
                push(s, tab, crate::browser::Command::CancelPoint);
                s.page_points.waiting = None;
                return true;
            }
            return false;
        }
        Err(TryRecvError::Disconnected) => PointAnswer::Nothing,
    };
    s.page_points.waiting = None;
    take_answer(s, answer);
    true
}

pub(super) fn take_answer(s: &mut State, answer: PointAnswer) {
    match answer {
        PointAnswer::Nothing => {}
        PointAnswer::Refused { message, blocked } => {
            if blocked {
                s.page_points.blocked = active_tab(s).map(|(_, url)| url);
            }
            s.status = message;
            s.status_tone = StatusTone::Muted;
        }
        PointAnswer::Picked { point, png } => {
            if s.page_points.chips.len() >= locust_core::browser_point::MAX_PAGE_POINTS {
                s.status = locust_core::browser_point::EIGHT_IN_THE_BOX.into();
                s.status_tone = StatusTone::Muted;
                return;
            }
            s.page_points.next += 1;
            let id = format!("point-{}", s.page_points.next);
            let attachment = png.and_then(|png| keep_picture(s, &id, &png));
            let chip = PagePointChip { id: id.clone(), point, note: String::new(), attachment };
            match add_page_point(&mut s.page_points.chips, chip) {
                Ok(()) => {
                    s.page_points.notes.insert(id, empty_note());
                }
                Err(why) => {
                    s.status = why.into();
                    s.status_tone = StatusTone::Muted;
                }
            }
        }
    }
}

/// The picture of a part, kept in the app's own data folder until it is sent with the message.
pub(super) fn keep_picture(s: &State, id: &str, png: &[u8]) -> Option<String> {
    let folder = s.data.as_ref()?.root().join(PAGE_PARTS_FOLDER);
    std::fs::create_dir_all(&folder).ok()?;
    let path = folder.join(format!("{id}-{}.png", locust_core::native::uuid_v4().ok()?.replace('-', "")));
    std::fs::write(&path, png).ok()?;
    Some(path.to_string_lossy().into_owned())
}

fn chip_picture(s: &State, path: &str) -> Option<rune::Image> {
    let cache = s.image_cache.as_ref()?;
    let mut kept = s.page_points.pictures.borrow_mut();
    if !kept.contains_key(path) {
        let file = std::path::PathBuf::from(path);
        let image = file.is_file().then(|| cache.file(file, SHOT_HEIGHT, 2.0));
        kept.insert(path.to_owned(), image);
    }
    let image = kept.get(path)?.clone()?;
    if HEADLESS.load(std::sync::atomic::Ordering::Relaxed) || cfg!(test) {
        let _ = image.wait();
    }
    (image.is_ready() && image.error().is_none()).then_some(image)
}

fn remove(s: &mut State, id: &str) {
    if let Some(path) = s.page_points.chips.iter().find(|c| c.id == id).and_then(|c| c.attachment.clone()) {
        s.page_points.pictures.borrow_mut().remove(&path);
        let _ = std::fs::remove_file(path);
    }
    without_page_point(&mut s.page_points.chips, id);
    s.page_points.notes.remove(id);
}

// PagePointChips.tsx:36–42: the one-line note counts UTF-16 code units, as HTML's maxLength does.
fn empty_note() -> TextEdit {
    TextEdit::default().max_utf16(500)
}

/// The parts waiting in the chat box. Nothing here is sent until Send; Tab reaches each note and remove button.
pub(super) fn chips(s: &State, p: &Palette) -> Option<El> {
    if s.page_points.chips.is_empty() {
        return None;
    }
    let l = crate::look::controls::Look::of(p);
    // shell.css:24910–24921 and tokens.css: the tray is inset, with four points also below it.
    let gap = l.t.px("space-2");
    let radius = l.t.px("radius-control");
    let edge = l.c("border-control");
    let mono = type_::SIDEBAR_MONO_CAPTION.lh(type_::SIDEBAR_MONO_CAPTION.size * type_::LEADING);
    let caption = type_::SIDEBAR_CAPTION.lh(type_::SIDEBAR_CAPTION.size * 1.35);
    let mut list = col().gap(gap).mx(gap).mb(gap).key("page-points")
        .role("group").label("Pointed parts of the page");
    for chip in &s.page_points.chips {
        let id = chip.id.clone();
        let point = &chip.point;
        let mut body = col().grow(1.0).min_w(0.0).shrink().gap(2.0)
            .child(text(point.selector().to_owned()).key(format!("{id}/where"))
                .font(mono).color(l.c("text-primary")).truncate().help(point.url().to_owned()));
        if let Some(source) = point.source() {
            body = body.child(text(source.words()).key(format!("{id}/source"))
                .font(mono).color(l.c("text-secondary")).truncate());
        }
        if !point.styles().is_empty() {
            body = body.child(text(style_summary(point.styles(), 4)).key(format!("{id}/styles"))
                .font(mono).color(l.c("text-muted")).truncate());
        }
        if let Some(note) = point.picture_note() {
            body = body.child(text(note.to_owned()).key(format!("{id}/picture-note"))
                .font(caption).color(l.c("text-secondary")).wrap());
        }
        let edit = s.page_points.notes.get(&id).cloned().unwrap_or_else(empty_note);
        let at = id.clone();
        body = body.child(
            text_input(&edit, type_::BODY)
                .key(format!("{id}/note"))
                .label(format!("Note on {}", point.selector()))
                .placeholder("Add a note", p.muted)
                .color(l.c("text-primary"))
                .px(6.0).py(4.0)
                .fill(l.c("bg-field"))
                .border(1.0, edge).border_layout().radius(radius)
                .w_full().min_w(0.0).single_line()
                .on_edit(move |s: &mut State| s.page_points.notes.entry(at.clone()).or_insert_with(empty_note)),
        );
        let mut row_el = row().w_full().items_start().gap(gap).px(8.0).py(6.0).radius(radius)
            .border(1.0, edge).border_layout().fill(l.c("bg-raised-2")).key(format!("{id}/chip"));
        if let Some(picture) = &chip.attachment {
            // AttachedImage.tsx:54–66 and shell.css:24912–24913: a blank reserved slot until decoded;
            // always cover the box rather than shrinking it to the image aspect ratio.
            let mut shot = el().key(format!("{id}/picture")).size(SHOT_WIDTH, SHOT_HEIGHT)
                .radius(radius).fill(l.c("bg-chrome"));
            if let Some(image) = chip_picture(s, picture) {
                shot = shot.role("img").label(picture.clone()).help(picture.clone())
                    .pixels_fit(image.pixels(), rune::SurfaceFit::Fill);
            } else {
                shot = shot.a11y_hidden();
            }
            row_el = row_el.child(shot);
        }

        let gone = id.clone();
        row_el = row_el.child(body).child(
            el().key(format!("{id}/remove"))
                .role("button").label(format!("Remove {}", point.selector()))
                .help("Remove this part and its picture")
                .padding(3.0).radius(radius)
                .hover(l.c("bg-control")).hover_group().cursor(rune::Cursor::Pointer)
                .focusable(true)
                .child(rune::icon(&crate::look::icons::CLOSE, 12.0).key(format!("{id}/remove-icon"))
                    .color(l.c("text-muted")).group_color(l.c("text-primary")).a11y_hidden())
                .on_press(move |s: &mut State| remove(s, &gone)),
        );
        list = list.child(row_el);
    }
    Some(list)
}

/// The message with the waiting parts after the person's words, and the attachments with their pictures; the box is
/// left as it is, so a message that is not taken (a queue already full) keeps them.
pub(super) fn with_points(s: &State, typed: &str, attached: &[String]) -> (String, Vec<String>) {
    let mut attached = attached.to_vec();
    if s.page_points.chips.is_empty() {
        return (typed.to_owned(), attached);
    }
    let mut chips = s.page_points.chips.clone();
    for (id, edit) in &s.page_points.notes {
        note_on_page_point(&mut chips, id, &edit.text);
    }
    let (blocks, pictures) = message_of_page_points(&chips);
    for picture in pictures {
        if !attached.contains(&picture) {
            attached.push(picture);
        }
    }
    (if typed.trim().is_empty() { blocks } else { format!("{typed}\n\n{blocks}") }, attached)
}

/// Another draft is in the box: the parts picked for the one that left wait with it, as its words do, and the arriving
/// one's are shown. Electron drops them (App.tsx:8567). A pick still under way was for the draft that left.
pub(super) fn change_draft(s: &mut State, previous: Option<&str>, next: Option<&str>) {
    if let Some((_, _, tab)) = s.page_points.waiting.take() {
        push(s, tab, crate::browser::Command::CancelPoint);
    }
    if let Some(previous) = previous {
        let parts = waiting(s);
        sent(s);
        if !parts.is_empty() { s.page_points.parked.insert(previous.to_owned(), parts); }
    }
    if let Some(parts) = next.and_then(|next| s.page_points.parked.remove(next)) { put_back(s, parts); }
}

/// Parts of a message that did not go are with the draft it was written in again, on screen or not.
pub(super) fn give_back(s: &mut State, draft_key: &str, parts: Vec<Part>) {
    if parts.is_empty() { return; }
    if s.drafts.current().as_deref() == Some(draft_key) { return put_back(s, parts); }
    let kept = s.page_points.parked.entry(draft_key.to_owned()).or_default();
    let newer = std::mem::replace(kept, parts);
    for part in newer {
        if !kept.iter().any(|(chip, _)| chip.id == part.0.id) { kept.push(part); }
    }
}

/// The box emptied, once its parts went with a message; their pictures stay on disk for it.
pub(super) fn sent(s: &mut State) {
    s.page_points.chips.clear();
    s.page_points.notes.clear();
    s.page_points.pictures.borrow_mut().clear();
}

/// The parts in the box with the notes written on them.
pub(super) fn waiting(s: &State) -> Vec<Part> {
    s.page_points.chips.iter().map(|chip| (chip.clone(), s.page_points.notes.get(&chip.id).cloned())).collect()
}

/// These parts went with a saved message. One whose note was changed since then stays, with the newer note.
pub(super) fn went(s: &mut State, parts: &[Part]) {
    let words = |note: Option<&TextEdit>| note.map_or(String::new(), |note| note.text.clone());
    for (chip, note) in parts {
        if words(s.page_points.notes.get(&chip.id)) != words(note.as_ref()) { continue; }
        s.page_points.chips.retain(|kept| kept != chip);
        s.page_points.notes.remove(&chip.id);
    }
    if s.page_points.chips.is_empty() { s.page_points.pictures.borrow_mut().clear(); }
}

/// The message with the waiting parts after the person's words, and their pictures attached; the box is emptied.
pub(super) fn take_into(s: &mut State, typed: &str) -> String {
    let (message, attached) = with_points(s, typed, &s.attached);
    s.attached = attached;
    s.page_points.going = waiting(s);
    sent(s);
    message
}

/// Parts whose message did not go are in the box on screen again.
pub(super) fn put_back(s: &mut State, parts: Vec<Part>) {
    for (chip, note) in parts {
        if s.page_points.chips.iter().any(|kept| kept.id == chip.id) { continue; }
        if let Some(note) = note { s.page_points.notes.insert(chip.id.clone(), note); }
        s.page_points.chips.push(chip);
    }
}

#[cfg(test)]
#[path = "page_points_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "page_points_parity_tests.rs"]
mod parity_tests;

#[cfg(test)]
#[path = "page_points_policy_case_tests.rs"]
mod page_points_policy_case_tests;

#[cfg(test)]
#[path = "page_points_port_tests.rs"]
mod port_tests;
