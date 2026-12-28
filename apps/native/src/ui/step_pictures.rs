//! Local ThreadImage thumbnails under individual activity rows and in Markdown replies.
//! Files that are missing, denied, unsupported or undecodable leave their row untouched.

use super::*;
use std::path::{Path, PathBuf};

/// Electron's `.lc-threadimage__picture`: never taller than 320 points, never cropped.
pub(super) const PICTURE_MAX_HEIGHT: f32 = 320.0;
/// The picture viewer's width inside its 340-point pane, until the pane has been laid out and measured.
pub(super) const VIEWER_WIDTH: f32 = 308.0;
/// The picture viewer's pane height, until the pane has been laid out and measured.
pub(super) const VIEWER_HEIGHT: f32 = 420.0;
/// Maximum zoom factor (ZoomableImage.tsx `MAX_SCALE`).
pub(super) const MAX_ZOOM_SCALE: f64 = 8.0;

/// Where the picture sits in the viewer pane and how big (ZoomableImage.tsx `ImageView`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ImageView {
    pub(super) scale: f64,
    pub(super) x: f64,
    pub(super) y: f64,
}

/// The scale a picture opens at: the pane's width, never larger than its own pixels (ZoomableImage.tsx `fitScale`).
pub(super) fn fit_scale(image: (f64, f64), pane: (f64, f64)) -> f64 {
    (pane.0 / image.0).min(1.0)
}

/// The smallest it zooms out to: the whole picture in the pane (ZoomableImage.tsx `wholeScale`).
pub(super) fn whole_scale(image: (f64, f64), pane: (f64, f64)) -> f64 {
    (pane.0 / image.0).min(pane.1 / image.1).min(1.0)
}

/// Keep the picture in the pane: centred where smaller than the pane, edges clamped to the pane where larger
/// (ZoomableImage.tsx `keepInPane`).
pub(super) fn keep_in_pane(view: ImageView, image: (f64, f64), pane: (f64, f64)) -> ImageView {
    let clamp_axis = |at: f64, size: f64, room: f64| -> f64 {
        if size <= room {
            (room - size) / 2.0
        } else {
            at.max(room - size).min(0.0)
        }
    };
    ImageView {
        scale: view.scale,
        x: clamp_axis(view.x, image.0 * view.scale, pane.0),
        y: clamp_axis(view.y, image.1 * view.scale, pane.1),
    }
}

/// Zoom by `factor` keeping the point under the pointer `(px, py)` where it is, between `min_scale` and
/// `MAX_ZOOM_SCALE` (ZoomableImage.tsx `zoomAround`).
pub(super) fn zoom_around(view: ImageView, factor: f64, px: f64, py: f64, min_scale: f64) -> ImageView {
    let scale = (view.scale * factor).max(min_scale).min(MAX_ZOOM_SCALE);
    let ratio = scale / view.scale;
    ImageView {
        scale,
        x: px - (px - view.x) * ratio,
        y: py - (py - view.y) * ratio,
    }
}
type PictureKey = (std::path::PathBuf, String);
type Stamp = crate::workspace_image::PictureStamp;
type StampMap = HashMap<PictureKey, (PathBuf, Option<Stamp>)>;
type Stamps = std::sync::Arc<std::sync::Mutex<StampMap>>;
/// Each picture whose file is no longer as it was drawn: its key, its file, what it was, and what it is now.
type InvalidPictures = Vec<(PictureKey, PathBuf, Option<Stamp>, Option<Stamp>)>;
type Resolution = Result<(PathBuf, Stamp), &'static str>;

#[derive(Clone, PartialEq, Eq, Hash)]
enum PictureKind { Direct, Linked, Column((String, String, String)), ViewerPdf(u64) }

/// A small preview's own key: the comparison column it belongs to, if any, and the picture under `small_key`.
type SmallKey = (Option<(String, String, String)>, PictureKey);

/// The file a preview was read from, and its pixels, already cut and shrunk. A file that would not decode is still
/// watched: a picture caught half-written is read again when the rest of it lands.
type SmallRead = Option<(PathBuf, Stamp, Option<(u32, u32, Vec<u8>)>)>;

/// How tall a closed step line's preview is, and how narrow and wide it may be (Claude's own row, 24 Dec 2026).
pub(super) const SMALL_HEIGHT: f32 = 22.0;
const SMALL_WIDTHS: (f32, f32) = (18.0, 40.0);
/// Pixels to a point in a kept preview.
const SMALL_SCALE: f32 = 2.0;
/// Previews read at once. Each reader holds one whole decoded picture (a Retina screenshot is about 24 MB) until it is
/// shrunk; the next starts when one lands, as its landing draws the line again.
const SMALL_READERS: usize = 2;

struct FirstRead {
    resolved: Resolution,
    #[cfg(test)]
    checks: usize,
}
#[cfg(test)]
type ReadStamp = Box<dyn FnMut(&Path) -> std::io::Result<Option<Stamp>> + Send>;

/// Keep pictures from the active thread; the cache never evicts half of a drawn reply.
#[derive(Default)]
pub(super) struct PictureChecks {
    scope: std::cell::RefCell<Option<(u64, String, Option<String>, std::path::PathBuf)>>,
    stamps: Stamps,
    scan: Latest<InvalidPictures>,
    due: f64,
    #[cfg(test)]
    held_read: Option<ReadStamp>,
    // A separate slot per authorized picture, on Latest's existing worker
    // pool. Scope retirement drops the slots, including any unread answers.
    first: std::cell::RefCell<HashMap<(PictureKind, PictureKey), Latest<FirstRead>>>,
    columns: std::cell::RefCell<HashMap<((String, String, String), PictureKey), Option<rune::Image>>>,
    // Path-only PDF reads (including headless fixtures) are owned by the installed viewer,
    // never the conversation cache. The normal viewer uses its worker-owned PNGs directly.
    viewer: std::cell::RefCell<HashMap<PictureKey, Option<rune::Image>>>,
    decoding: std::cell::RefCell<Vec<(PictureKind, PictureKey, rune::Image)>>,
    /// The small previews at the end of a closed step line: the ones being read, and what each read came to.
    small_reads: std::cell::RefCell<HashMap<SmallKey, Latest<SmallRead>>>,
    small: std::cell::RefCell<HashMap<SmallKey, Option<rune::Image>>>,
    #[cfg(test)]
    worker_checks: std::cell::Cell<usize>,
    #[cfg(test)]
    first_before: std::cell::RefCell<Option<Box<dyn FnOnce() + Send>>>,
    #[cfg(test)]
    live_capture: bool,
}

fn scope_id(s: &State) -> (u64, String, Option<String>) {
    let selected = selected_conversation(s);
    (
        s.page_visit,
        selected.map(|(teammate, _)| teammate.id.clone()).unwrap_or_default(),
        s.ledger.as_ref().and_then(|pane| pane.conversation.conversation_id.clone())
            .or_else(|| selected.and_then(|(_, thread)| thread.conversation_id.clone())),
    )
}

fn clear_scope(s: &State) {
    s.picture_checks.scan.cancel();
    s.thread_pictures.borrow_mut().clear();
    s.link_pictures.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
    s.picture_checks.first.borrow_mut().retain(|(kind, _), _| matches!(kind, PictureKind::ViewerPdf(_)));
    s.picture_checks.columns.borrow_mut().clear();
    s.picture_checks.decoding.borrow_mut().retain(|(kind, _, _)| matches!(kind, PictureKind::ViewerPdf(_)));
    s.picture_checks.small_reads.borrow_mut().clear();
    s.picture_checks.small.borrow_mut().clear();
    s.picture_checks.stamps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
}

/// Replacing or closing one viewer drops its path readers and strong decoded handles immediately.
/// Their asynchronous answers belong to that generation; a later PDF with the same path owns a new read.
pub(super) fn clear_viewer(s: &State) {
    s.picture_checks.viewer.borrow_mut().clear();
    s.picture_checks.first.borrow_mut().retain(|(kind, _), _| !matches!(kind, PictureKind::ViewerPdf(_)));
    s.picture_checks.decoding.borrow_mut().retain(|(kind, _, _)| !matches!(kind, PictureKind::ViewerPdf(_)));
}

#[cfg(test)]
pub(super) fn viewer_handles_for_test(s: &State) -> usize { s.picture_checks.viewer.borrow().len() }

fn scope(s: &State, folder: &Path) {
    let (visit, owner, mission) = scope_id(s);
    let next = (visit, owner, mission, folder.to_owned());
    let mut previous = s.picture_checks.scope.borrow_mut();
    if previous.as_ref() != Some(&next) {
        if previous.is_some() { clear_scope(s); }
        *previous = Some(next);
    }
}

fn column_is_current(s: &State, kind: &PictureKind) -> bool {
    match kind {
        PictureKind::Column(key) => super::compare_view::column_picture_current(s, key),
        PictureKind::ViewerPdf(epoch) => s.file_view.is_some() && *epoch == s.file_view_generation,
        _ => true,
    }
}

fn image_with_stamp(cache: &rune::ImageCache, stamps: &Stamps, key: &PictureKey, path: PathBuf, stamp: Option<Stamp>) -> rune::Image {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    stamp.hash(&mut hash);
    let image = cache.file_revision(&path, PICTURE_MAX_HEIGHT, 2.0, hash.finish());
    stamps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(key.clone()).or_insert((path, stamp));
    image
}

/// Legacy scene and one-frame tests capture a settled frame, by waiting
/// for the *worker*, never by resolving the path on the drawing thread.
/// A live test explicitly exercises the real nonwaiting draw below.
pub(super) fn capture_pictures(#[cfg_attr(not(test), allow(unused_variables))] s: &State) -> bool {
    // HEADLESS is the whole process's, and tests that share one set it: a test says for itself.
    #[cfg(test)]
    return !s.picture_checks.live_capture;
    #[cfg(not(test))]
    HEADLESS.load(std::sync::atomic::Ordering::Relaxed)
}

fn first_picture(
    s: &State, kind: PictureKind, key: &PictureKey,
    resolve: impl FnOnce() -> Result<PathBuf, &'static str> + Send + 'static,
) -> Option<Result<rune::Image, &'static str>> {
    let cache = s.image_cache.as_ref()?;
    let mut first = s.picture_checks.first.borrow_mut();
    let slot_key = (kind.clone(), key.clone());
    let job = first.entry(slot_key.clone()).or_insert_with(|| {
        // The same presentation waker that the existing revision reader
        // has also wakes when a refusal arrives (no decoder needed).
        let job = s.picture_checks.scan.sibling();
        #[cfg(test)]
        let before = s.picture_checks.first_before.borrow_mut().take();
        job.request((), move |()| {
            #[cfg(test)]
            crate::workspace_image::take_disk_checks();
            #[cfg(test)]
            if let Some(before) = before { before(); }
            let resolved = resolve().and_then(|path| {
                match crate::workspace_image::checked_picture_stamp(&path) {
                    Ok(Some(stamp)) => Ok((path, stamp)),
                    Ok(None) => Err("No such file."),
                    Err(_) => Err("Could not be read."),
                }
            });
            FirstRead {
                resolved,
                #[cfg(test)]
                checks: crate::workspace_image::take_disk_checks(),
            }
        });
        job
    });
    if capture_pictures(s) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while job.is_pending() {
            if std::time::Instant::now() >= until { break; }
            std::thread::yield_now();
        }
    }
    let answer = job.take()?;
    first.remove(&slot_key);
    Some(read_image(s, cache, &kind, key, answer))
}

fn read_image(s: &State, cache: &rune::ImageCache, kind: &PictureKind, key: &PictureKey, answer: FirstRead) -> Result<rune::Image, &'static str> {
    #[cfg(test)]
    s.picture_checks.worker_checks.set(s.picture_checks.worker_checks.get() + answer.checks);
    answer.resolved.map(|(path, stamp)| {
        if matches!(kind, PictureKind::ViewerPdf(_)) {
            // A viewer path read is a settled snapshot, not a conversation picture to invalidate later.
            use std::hash::{Hash, Hasher};
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            Some(stamp).hash(&mut hash);
            cache.file_revision(&path, PICTURE_MAX_HEIGHT, 2.0, hash.finish())
        } else { image_with_stamp(cache, &s.picture_checks.stamps, key, path, Some(stamp)) }
    })
}

fn save_answer(s: &State, kind: &PictureKind, key: &PictureKey, answer: Result<rune::Image, &'static str>) {
    if let Ok(image) = &answer && !image.is_ready() {
        s.picture_checks.decoding.borrow_mut().push((kind.clone(), key.clone(), image.clone()));
    }
    match kind {
        PictureKind::Direct => { s.thread_pictures.borrow_mut().insert(key.clone(), answer.ok()); }
        PictureKind::Linked => { s.link_pictures.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key.clone(), Some(answer)); }
        PictureKind::Column(column) => { s.picture_checks.columns.borrow_mut().insert((column.clone(), key.clone()), answer.ok()); }
        PictureKind::ViewerPdf(epoch) => {
            if *epoch == s.file_view_generation && s.file_view.is_some() { s.picture_checks.viewer.borrow_mut().insert(key.clone(), answer.ok()); }
        }
    }
}

/// The real data wake must change the view even when a refusal answers
/// and no decoder runs. Never publish a receipt for a closed thread.
fn poll_first(s: &State) -> bool {
    let id = scope_id(s);
    if s.picture_checks.scope.borrow().as_ref().is_some_and(|(visit, owner, mission, _)| {
        (*visit, owner.as_str(), mission.as_ref()) != (id.0, id.1.as_str(), id.2.as_ref())
    }) {
        clear_scope(s);
        *s.picture_checks.scope.borrow_mut() = None;
    }
    let Some(cache) = s.image_cache.as_ref() else { return false; };
    let mut changed = false;
    s.picture_checks.decoding.borrow_mut().retain(|(kind, _, image)| {
        if !column_is_current(s, kind) { return false; }
        if image.is_ready() { changed = true; false } else { true }
    });
    s.picture_checks.first.borrow_mut().retain(|(kind, key), job| {
        if !column_is_current(s, kind) { return false; }
        if job.is_pending() { return true; }
        let Some(answer) = job.take() else { return true; };
        save_answer(s, kind, key, read_image(s, cache, kind, key, answer));
        changed = true;
        false
    });
    let mut landed = Vec::new();
    s.picture_checks.small_reads.borrow_mut().retain(|key, job| {
        if key.0.as_ref().is_some_and(|column| !super::compare_view::column_picture_current(s, column)) { return false; }
        if job.is_pending() { return true; }
        let Some(answer) = job.take() else { return true; };
        landed.push((key.clone(), answer));
        false
    });
    for (key, answer) in landed {
        save_small(s, cache, key, answer);
        changed = true;
    }
    changed
}

/// The size a picture's small preview is drawn at: one height, as wide as its shape makes it within `SMALL_WIDTHS`.
fn small_size(width: u32, height: u32) -> (f32, f32) {
    let wide = SMALL_HEIGHT * width.max(1) as f32 / height.max(1) as f32;
    (wide.clamp(SMALL_WIDTHS.0, SMALL_WIDTHS.1).round(), SMALL_HEIGHT)
}

/// Read a picture and keep only its preview: cut to the preview's shape (a tall page keeps its top, a wide strip its
/// middle) and shrunk, so a long conversation of screenshots never holds the screenshots.
fn read_small(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turned = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut whole = image::DynamicImage::from_decoder(decoder).ok()?;
    whole.apply_orientation(turned);
    let (w, h) = (whole.width().max(1), whole.height().max(1));
    let (to_w, to_h) = small_size(w, h);
    let shape = to_w / to_h;
    let cut_w = ((h as f32 * shape).round() as u32).clamp(1, w);
    let cut_h = ((w as f32 / shape).round() as u32).clamp(1, h);
    let cut = whole.crop_imm((w - cut_w) / 2, 0, cut_w, cut_h);
    let (px_w, px_h) = ((to_w * SMALL_SCALE) as u32, (to_h * SMALL_SCALE) as u32);
    Some((px_w, px_h, cut.thumbnail_exact(px_w, px_h).into_rgba8().into_raw()))
}

fn save_small(s: &State, cache: &rune::ImageCache, key: SmallKey, answer: SmallRead) {
    let image = answer.and_then(|(path, stamp, pixels)| {
        s.picture_checks.stamps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(key.1.clone()).or_insert((path, Some(stamp)));
        pixels.map(|(w, h, pixels)| cache.rgba(w, h, pixels))
    });
    if let Some(image) = &image && !image.is_ready() {
        s.picture_checks.decoding.borrow_mut().push((PictureKind::Direct, key.1.clone(), image.clone()));
    }
    s.picture_checks.small.borrow_mut().insert(key, image);
}

/// A picture's key among the previews, apart from the same picture drawn whole: a changed file withdraws each by its own.
fn small_key(folder: &Path, path: &str) -> PictureKey {
    (folder.to_path_buf(), format!("small\0{path}"))
}

/// What a closed step line knows of one picture it could show.
pub(super) enum Small {
    Drawn(rune::Image),
    /// Being read, or waiting its turn.
    Coming,
    /// Refused, gone, or not a picture this window can read.
    None,
}

/// The preview of `path`, for the end of a closed step line: read off the window's thread, by the same checks as the
/// whole picture under the open step.
pub(super) fn small_picture(s: &State, column: Option<&super::compare_view::ColumnFiles>, path: &str) -> Small {
    if !locust_core::image_files::is_image_path(path) { return Small::None; }
    let Some(cache) = s.image_cache.as_ref() else { return Small::None };
    let asked = path.to_owned();
    type Resolve = Box<dyn FnOnce() -> Result<PathBuf, &'static str> + Send>;
    let found: Option<(PathBuf, PathBuf, Resolve)> = match column {
        Some(column) => (|| {
            let folder = column.folder()?.to_path_buf();
            Some((folder, column.picture_scope(s)?.to_path_buf(), Box::new(column.picture_request(s, path)?) as Resolve))
        })(),
        None => crate::activity_drawers::foot_workspace(s).map(PathBuf::from).map(|folder| {
            let root = folder.clone();
            (folder.clone(), folder, Box::new(move || crate::workspace_image::workspace_image(&asked, &root, std::slice::from_ref(&root))) as Resolve)
        }),
    };
    let Some((folder, cache_folder, resolve)) = found else { return Small::None };
    scope(s, &cache_folder);
    let key: SmallKey = (column.map(|column| column.menu_key()), small_key(&folder, path));
    if !s.picture_checks.small.borrow().contains_key(&key) {
        let mut reads = s.picture_checks.small_reads.borrow_mut();
        if !reads.contains_key(&key) {
            if reads.len() >= SMALL_READERS { return Small::Coming; }
            let job = s.picture_checks.scan.sibling();
            job.request((), move |()| {
                let path = resolve().ok()?;
                let stamp = crate::workspace_image::checked_picture_stamp(&path).ok()??;
                let pixels = read_small(&path);
                Some((path, stamp, pixels))
            });
            reads.insert(key.clone(), job);
        }
        if !capture_pictures(s) { return Small::Coming; }
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while reads[&key].is_pending() && std::time::Instant::now() < until { std::thread::yield_now(); }
        let Some(answer) = reads[&key].take() else { return Small::Coming };
        reads.remove(&key);
        drop(reads);
        save_small(s, cache, key.clone(), answer);
    }
    let Some(image) = s.picture_checks.small.borrow().get(&key).cloned().flatten() else { return Small::None };
    if capture_pictures(s) { let _ = image.wait(); }
    if !image.is_ready() { return Small::Coming; }
    if image.error().is_some() { Small::None } else { Small::Drawn(image) }
}

/// A small preview as it sits at the end of a closed step line; a press opens the picture beside the conversation.
pub(super) fn small_card(image: &rune::Image, path: &str, l: &crate::look::controls::Look, open: impl Fn(&mut State) + 'static) -> Option<El> {
    let [w, h] = image.size()?;
    let corner = crate::look::shape::STEP_PICTURES_CARD_PICTURE;
    let (w, h) = (w as f32 / SMALL_SCALE, h as f32 / SMALL_SCALE);
    // The edge is a frame round the picture: a dark screenshot has no edge of its own on a dark ground.
    Some(row().key(format!("step-picture:{path}")).size(w + 2.0, h + 2.0).center().shrink_weight(0.0)
        .radius(corner).clip_rounded(corner).border(1.0, l.c("border-card"))
        .child(el().size(w, h).shrink_weight(0.0).pixels(image.pixels()).radius(crate::look::shape::STEP_PICTURES_SMALL_INNER).clip_rounded(crate::look::shape::STEP_PICTURES_SMALL_INNER))
        .role("button").label(format!("Open {path}")).help(path.to_owned()).focusable(true).cursor(rune::Cursor::Pointer)
        .focus_ring(2.0, 2.0, l.c("focus-ring")).on_press(open))
}

#[cfg(test)]
pub(super) fn column_reader_for_test(s: &State, column: &super::compare_view::ColumnFiles, path: &str) -> bool {
    column.folder().is_some_and(|folder| s.picture_checks.first.borrow().contains_key(
        &(PictureKind::Column(column.menu_key()), (folder.to_path_buf(), path.to_owned()))))
}

#[cfg(test)]
pub(super) fn column_receipt_for_test(s: &State, column: &super::compare_view::ColumnFiles, path: &str) -> Option<bool> {
    let key = (column.menu_key(), (column.folder()?.to_path_buf(), path.to_owned()));
    s.picture_checks.columns.borrow().get(&key).map(Option::is_some)
}

#[cfg(test)]
pub(super) fn hold_first_for_test(s: &mut State, before: impl FnOnce() + Send + 'static) {
    s.picture_checks.live_capture = true;
    *s.picture_checks.first_before.get_mut() = Some(Box::new(before));
}

pub(super) fn set_waker(s: &State, waker: Waker) {
    s.picture_checks.scan.set_waker(waker);
}

/// AttachedImage.tsx:7–13, 50–54 reads and takes an answer asynchronously.
/// Native's extra revision check keeps its existing one-second data-poll
/// cadence. Never stat a picture on the window's poll thread, and do not
/// restart a held check or add an idle timer.
pub(super) fn poll_changed(s: &mut State, now: f64) -> bool {
    // Checking pending first means an answer cannot be lost by replacing
    // its slot just as it finishes. An unchanged/unknown answer does not wake.
    let changed_first = poll_first(s) | crate::pdf_pages_ui::poll_viewer_ready(s);
    if s.picture_checks.scan.is_pending() { return changed_first; }
    let changed = s.picture_checks.scan.take().is_some_and(|invalid| invalidate_changed(s, invalid)) | changed_first;
    if now < s.picture_checks.due { return changed; }
    s.picture_checks.due = now + 1.0;
    let previous = s.picture_checks.stamps.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    if previous.is_empty() { return changed; }
    #[cfg(test)]
    let mut held = s.picture_checks.held_read.take();
    s.picture_checks.scan.request_opt(previous, move |previous| {
        let invalid: InvalidPictures = previous.into_iter().filter_map(|(key, (path, was))| {
            #[cfg(test)]
            let stamp = if let Some(read) = held.as_mut() { read(&path) } else { crate::workspace_image::checked_picture_stamp(&path) };
            #[cfg(not(test))]
            let stamp = crate::workspace_image::checked_picture_stamp(&path);
            // A transient refusal is not evidence the previously read
            // picture vanished. Only a measured, different stamp is.
            stamp.ok().filter(|now| *now != was).map(|now| (key, path, was, now))
        }).collect();
        (!invalid.is_empty()).then_some(invalid)
    });
    changed
}

fn invalidate_changed(s: &mut State, invalid: InvalidPictures) -> bool {
    let mut kept = s.link_pictures.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut stamps = s.picture_checks.stamps.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut changed = false;
    for (key, path, was, now) in invalid {
        if stamps.get(&key) != Some(&(path.clone(), was)) { continue; }
        // Still watched, as it is now: a picture deleted and drawn again comes back.
        stamps.insert(key.clone(), (path, now));
        s.thread_pictures.borrow_mut().remove(&key);
        s.picture_checks.columns.borrow_mut().retain(|(_, picture), _| picture != &key);
        s.picture_checks.small.borrow_mut().retain(|(_, picture), _| picture != &key);
        s.picture_checks.decoding.borrow_mut().retain(|(kind, picture, _)| matches!(kind, PictureKind::ViewerPdf(_)) || picture != &key);
        kept.remove(&key);
        changed = true;
    }
    changed
}

/// Fit a picture of `size` pixels inside `max_w` by `max_h` points, keeping its shape, never enlarging it.
pub(super) fn fitted(size: [u32; 2], max_w: f32, max_h: f32) -> (f32, f32) {
    let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
    let scale = (max_w / w).min(max_h / h).min(1.0);
    ((w * scale).round().max(1.0), (h * scale).round().max(1.0))
}

/// The picture for `path` in this conversation, when it may be drawn and has decoded.
pub(super) fn thread_picture(s: &State, path: &str) -> Option<rune::Image> {
    let folder = std::path::PathBuf::from(crate::activity_drawers::foot_workspace(s)?);
    let asked = path.to_owned();
    let root = folder.clone();
    picture_from(s, PictureKind::Direct, path, &folder, &folder, move || {
        crate::workspace_image::workspace_image(&asked, &root, std::slice::from_ref(&root))
    })
}

/// FileViewer.tsx:350–352: each page PNG belongs to the opened PDF's folder.
/// Keep the active thread's cache scope even when the viewer reads a different known root.
pub(super) fn viewer_pdf_picture(s: &State, path: &str, folder: &Path) -> Option<rune::Image> {
    let asked = path.to_owned();
    let root = folder.to_path_buf();
    picture_from(s, PictureKind::ViewerPdf(s.file_view_generation), path, folder, folder, move || {
        crate::workspace_image::workspace_image(&asked, &root, std::slice::from_ref(&root))
    })
}

pub(super) fn column_picture(s: &State, column: &super::compare_view::ColumnFiles, path: &str) -> Option<rune::Image> {
    let folder = column.folder()?;
    let scope = column.picture_scope(s)?;
    let request = column.picture_request(s, path)?;
    picture_from(s, PictureKind::Column(column.menu_key()), path, folder, &scope, request)
}

fn picture_from(
    s: &State, kind: PictureKind, path: &str, folder: &Path, cache_folder: &Path,
    resolve: impl FnOnce() -> Result<PathBuf, &'static str> + Send + 'static,
) -> Option<rune::Image> {
    s.image_cache.as_ref()?;
    if !matches!(kind, PictureKind::ViewerPdf(_)) { scope(s, cache_folder); }
    let key = (folder.to_path_buf(), path.to_owned());
    let known = match &kind {
        PictureKind::Column(column) => s.picture_checks.columns.borrow().get(&(column.clone(), key.clone())).cloned(),
        PictureKind::ViewerPdf(_) => s.picture_checks.viewer.borrow().get(&key).cloned(),
        _ => s.thread_pictures.borrow().get(&key).cloned(),
    };
    let image = match known {
        Some(image) => image?,
        None => {
            let answer = first_picture(s, kind.clone(), &key, resolve)?;
            save_answer(s, &kind, &key, answer.clone());
            answer.ok()?
        }
    };
    // Snapshot captures keep their first settled frame, on the same
    // decode worker. A live window never waits on a reader or decoder.
    if capture_pictures(s) { let _ = image.wait(); }
    (image.is_ready() && image.error().is_none()).then_some(image)
}

fn card(image: &rune::Image, path: &str, caption: Option<&str>, open: bool, focus: Color) -> Option<El> {
    let [source_w, source_h] = image.size()?;
    let (source_w, source_h) = (source_w.max(1) as f32, source_h.max(1) as f32);
    let scale = (PICTURE_MAX_HEIGHT / source_h).min(1.0);
    let (w, h) = (source_w * scale, source_h * scale);
    let image_box = el().key(format!("picture:{path}")).max_w(w).max_h(h).aspect_fit(w / h)
        .child(el().key(format!("picture-image:{path}")).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .pixels(image.pixels()).role("image").label(caption.unwrap_or(path))
            .radius(crate::look::shape::STEP_PICTURES_CARD_PICTURE)
            .clip_rounded(crate::look::shape::STEP_PICTURES_CARD_PICTURE));
    if !open {
        return Some(image_box);
    }
    // ThreadItems.tsx:294 passes the decoded local path to ThreadImage, not the Markdown URL.
    let open_path = locust_core::reply_pictures::local_image_path(path).unwrap_or_else(|| path.to_owned());
    let target = crate::reply_actions::FileTarget { path: open_path.clone(), start: 0, end: 0 };
    // ThreadImage.tsx:11–13 and shell.css:23403: a plain button, not a filled or bordered card.
    // tokens.css:1006–1023 gives buttons a shared keyboard-only focus ring.
    Some(image_box.role("button").label(format!("Open {open_path}")).focusable(true).help(open_path)
        .cursor(rune::Cursor::Pointer)
        .focus_ring(2.0, 2.0, focus)
        .on_press(move |s: &mut State| crate::reply_actions::open_file(s, target.clone())))
}

/// The shared surface around the zoom controls. Liquid floats over the picture (shell.css:25376-25409,
/// 25479-25487 at 3f8b2e0b2), so frost the content already painted behind it, not the desktop.
fn zoom_tools_surface(s: &State, tools: El, l: &crate::look::controls::Look) -> El {
    crate::window_glass::frosted_surface(s, l.dark, tools.fill(l.c("bg-raised")).border(1.0, l.c("border-hairline")))
}

/// The picture in the file viewer, zoomed and panned in its own pane (ZoomableImage.tsx at 3f8b2e0b2). The pane fills
/// the viewer's height, at least 240 (`.lc-zoomimage`, shell.css:21612-21616), and is measured as it lays out; the
/// picture sits where `keep_in_pane` puts it; the tools float over its lower right.
pub(super) fn viewer_picture(s: &State, image: &rune::Image, path: &str, p: &Palette) -> Option<El> {
    let size = image.size()?;
    let natural = (size[0].max(1) as f64, size[1].max(1) as f64);
    let pane = s
        .viewer_pane
        .filter(|(w, h)| *w > 0.0 && *h > 0.0)
        .map(|(w, h)| (f64::from(w), f64::from(h)))
        .unwrap_or((f64::from(VIEWER_WIDTH), f64::from(VIEWER_HEIGHT)));
    let fitted = keep_in_pane(ImageView { scale: fit_scale(natural, pane), x: 0.0, y: 0.0 }, natural, pane);
    let shown = s.viewer_image_view.map(|v| keep_in_pane(v, natural, pane)).unwrap_or(fitted);
    let min_scale = whole_scale(natural, pane);
    // Panning at the opening scale is still "Fit": the label and double-click follow the scale, not the position.
    let at_fit = (shown.scale - fitted.scale).abs() < 1e-6;
    let percent = (shown.scale * 100.0).round() as i64;
    let can_zoom_out = shown.scale > min_scale + 1e-6;
    let can_zoom_in = shown.scale < MAX_ZOOM_SCALE - 1e-6;
    let larger = natural.0 * shown.scale > pane.0 + 0.5 || natural.1 * shown.scale > pane.1 + 0.5;
    // The file's own name, as Electron gives the picture's `alt` (FileViewer.tsx:349).
    let name = path.replace('\\', "/").rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or("image").to_owned();

    let current = move |s: &State| s.viewer_image_view.map(|v| keep_in_pane(v, natural, pane)).unwrap_or(fitted);
    let settle = move |s: &mut State, v: ImageView| s.viewer_image_view = Some(keep_in_pane(v, natural, pane));
    let zoom_at = move |s: &mut State, factor: f64, px: f64, py: f64| {
        let cur = current(s);
        settle(s, zoom_around(cur, factor, px, py, min_scale));
    };
    let zoom_to = move |s: &mut State, factor: f64| zoom_at(s, factor, pane.0 / 2.0, pane.1 / 2.0);
    let actual = move |s: &mut State| {
        let cur = current(s);
        settle(s, zoom_around(cur, 1.0 / cur.scale, pane.0 / 2.0, pane.1 / 2.0, min_scale));
    };
    let fit = |s: &mut State| s.viewer_image_view = None;

    let l = crate::look::controls::Look::of(p);
    let liquid = crate::window_glass::liquid(s);
    // Liquid overrides `--lc-bg-control` in shell.css:25399,25417.
    let control_hover = if liquid { Color::WHITE.alpha(if p.dark { 0.065 } else { 0.45 }) } else { l.c("bg-control") };
    // `.lc-viewer__action` (shell.css:21173-21190): 3 of padding, the control radius, bare in muted ink; under the
    // pointer primary on the control fill. At a limit it is disabled (ZoomableImage.tsx:145,147).
    // The glyph buttons inherit the body's 1.55 line box (shell.css:24-37 and tokens.css:570).
    let action_type = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
    let action = |key: &str, words: &str, label: &str, tip: &str, disabled: bool| {
        row()
            .key(key.to_owned())
            .padding(3.0)
            .center()
            .radius(l.t.px("radius-control"))
            .hover(control_hover)
            .hover_group()
            .child(text(words.to_owned()).font(action_type).color(l.c("text-muted")).group_color(l.c("text-primary")))
            .role("button")
            .label(label.to_owned())
            .help(tip.to_owned())
            .focusable(!disabled)
            .disabled(disabled)
    };
    // `.lc-zoomimage__percent, .lc-zoomimage__actual` (shell.css:21654-21673): at least 44 wide, 4 by 8 of padding, the
    // control radius, bare, secondary at 13 in figures of one width; under the pointer or keyboard focus, primary on
    // the control fill.
    let figure = |key: &str, words: &str, label: &str, tip: &str| {
        row()
            .key(key.to_owned())
            .min_w(44.0)
            .py(4.0)
            .px(8.0)
            .center()
            .radius(l.t.px("radius-control"))
            .hover(control_hover)
            .hover_group_focus()
            .child(text(words.to_owned()).font(type_::ZOOM_FIGURES).color(l.c("text-secondary")).group_color(l.c("text-primary")))
            .role("button")
            .label(label.to_owned())
            .help(tip.to_owned())
            .cursor(rune::Cursor::Pointer)
            .focusable(true)
    };

    let mut zoom_out = action("viewer-zoom-out", "−", "Zoom out", "Zoom out (-)", !can_zoom_out);
    if can_zoom_out {
        zoom_out = zoom_out.cursor(rune::Cursor::Pointer).on_press(move |s: &mut State| zoom_to(s, 0.8));
    }
    let fit_words = if at_fit { "Fit".to_owned() } else { format!("{percent}%") };
    let fit_btn = figure("viewer-zoom-fit", &fit_words, "Fit to the pane", "Fit to the pane (0, or double-click)").on_press(fit);
    let mut zoom_in = action("viewer-zoom-in", "+", "Zoom in", "Zoom in (+)", !can_zoom_in);
    if can_zoom_in {
        zoom_in = zoom_in.cursor(rune::Cursor::Pointer).on_press(move |s: &mut State| zoom_to(s, 1.25));
    }
    let actual_btn = figure("viewer-zoom-actual", "100%", "Actual size", "Its own pixels (1)").on_press(actual);

    // `.lc-zoomimage__tools` (shell.css:21641-21652): over the pane's lower right, 6 in (`--lc-space-3`), the four 2
    // apart in 2 of padding, the hairline, the control radius, the raised ground and the dropdown's shadow.
    let mut tools = row()
        .key("viewer-zoom-tools")
        .pin(None, None, Some(l.t.px("space-3")), Some(l.t.px("space-3")))
        .raise()
        .role("toolbar")
        .label("Zoom")
        .gap(2.0)
        // `border-box` (shell.css:11-14): the 2 of padding inside the 1-point hairline.
        .padding(1.0 + 2.0)
        .center_y()
        .radius(l.t.px("radius-control"))
        .child(zoom_out)
        .child(fit_btn)
        .child(zoom_in)
        .child(actual_btn);
    tools = zoom_tools_surface(s, tools, &l);
    for shadow in l.t.shadows("shadow-dropdown") {
        tools = tools.box_shadow(shadow);
    }

    // `.lc-zoomimage__picture` (shell.css:21631-21639): at the view's corner, its own pixels times the scale; its 10
    // corner and 1-point hairline are drawn before the scale, so they scale with it.
    let scale = shown.scale as f32;
    let picture_el = el()
        .key(format!("viewer-picture:{path}"))
        .pin(Some(shown.x as f32), Some(shown.y as f32), None, None)
        .size((natural.0 * shown.scale) as f32, (natural.1 * shown.scale) as f32)
        .pixels(image.pixels())
        .radius(l.t.px("radius-card") * scale)
        .border(scale, l.c("border-hairline"))
        .role("image")
        .label(name.clone());

    // `.lc-zoomimage__pane` (shell.css:21617-21629): the whole of `.lc-zoomimage`, clipped at the card radius, a 2-point
    // focus ring 2 out; grabbed to pan once the picture is larger than it.
    let mut pane_el = el()
        .key(format!("viewer-picture-pane:{path}"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(l.t.px("radius-card"))
        .clip_rounded(l.t.px("radius-card"))
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        // Electron moves the picture by setting its transform, with no transition: every change lands at once.
        .instant_changes()
        .role("group")
        .label(format!("{name}, {percent}%"))
        .focusable(true)
        .on_layout(|s: &mut State, r: [f32; 4]| {
            if s.viewer_pane != Some((r[2], r[3])) {
                s.viewer_pane = Some((r[2], r[3]));
            }
        })
        .on_key(move |s: &mut State, event: &KeyEvent, _tx: &mut Tx| {
            match &event.key {
                Key::Text(t) if t == "+" || t == "=" => { zoom_to(s, 1.25); true }
                Key::Text(t) if t == "-" || t == "_" => { zoom_to(s, 0.8); true }
                Key::Text(t) if t == "0" => { fit(s); true }
                Key::Text(t) if t == "1" => { actual(s); true }
                _ => false,
            }
        })
        // A pinch, or Ctrl or Command with the wheel, zooms around the pointer (`Math.exp(-deltaY * 0.01)`; Rune's dy is
        // the browser's -deltaY); a plain wheel pans a picture larger than the pane and otherwise passes by
        // (ZoomableImage.tsx:80-102).
        .on_wheel(move |s: &mut State, e: rune::WheelEvent, _: &mut Tx| {
            if e.mods.ctrl || e.mods.cmd || e.mods.logo {
                zoom_at(s, f64::from(e.dy * 0.01).exp(), f64::from(e.x), f64::from(e.y));
                return true;
            }
            if !larger {
                return false;
            }
            let cur = current(s);
            settle(s, ImageView { scale: cur.scale, x: cur.x + f64::from(e.dx), y: cur.y + f64::from(e.dy) });
            true
        })
        .on_magnify(move |s: &mut State, e: rune::MagnifyEvent, _: &mut Tx| {
            zoom_at(s, f64::from(1.0 + e.delta), f64::from(e.x), f64::from(e.y));
            true
        })
        // Double-click fits a zoomed picture and shows a fitted one at its own pixels (ZoomableImage.tsx:110).
        .on_double_press(move |s: &mut State| if at_fit { actual(s) } else { fit(s) })
        .child(picture_el);
    if larger {
        // Dragging pans (ZoomableImage.tsx:122-133), with the grab hand and, held, the grabbing one.
        pane_el = pane_el
            .cursor(if s.viewer_grab.is_some() { rune::Cursor::Grabbing } else { rune::Cursor::Grab })
            .on_drag(move |s: &mut State, d: &mut rune::Drag, _: &mut Tx| match d.phase {
                rune::Phase::Down => {
                    let cur = current(s);
                    s.viewer_grab = Some((cur.x, cur.y));
                }
                rune::Phase::Move => {
                    if let Some((x, y)) = s.viewer_grab {
                        let cur = current(s);
                        settle(s, ImageView { scale: cur.scale, x: x + f64::from(d.dx), y: y + f64::from(d.dy) });
                    }
                }
                _ => s.viewer_grab = None,
            });
    }

    Some(el().key("viewer-zoom").w_full().grow(1.0).min_h(240.0).child(pane_el).child(tools))
}

/// ThreadImage directly after its file row. These insets include the row icon and its two gaps
/// (shell.css:23423–23425); the image itself then fits the remaining column without cropping.
pub(super) fn activity_picture(s: &State, path: &str, p: &Palette) -> Option<El> {
    activity_file_picture(s, path, false, p)
}

pub(super) fn activity_file_picture(s: &State, path: &str, after_preview: bool, p: &Palette) -> Option<El> {
    // AttachedImage.tsx:9 checks the image type before asking the workspace reader.
    if !locust_core::image_files::is_image_path(path) { return None; }
    let image = thread_picture(s, path)?;
    let l = crate::look::controls::Look::of(p);
    let card = card(&image, path, None, true, l.c("focus-ring"))?;
    Some(activity_picture_frame(path, after_preview, &l, card))
}

pub(super) fn column_activity_picture(s: &State, column: &super::compare_view::ColumnFiles, path: &str, after_preview: bool, p: &Palette) -> Option<El> {
    if !locust_core::image_files::is_image_path(path) { return None; }
    let image = column_picture(s, column, path)?;
    let l = crate::look::controls::Look::of(p);
    let mut card = card(&image, path, None, false, l.c("focus-ring"))?;
    let (name, file) = (format!("Open {path}"), path.to_owned());
    let column = column.clone();
    card = card.role("button").focusable(true).label(name).cursor(rune::Cursor::Pointer)
        .focus_ring(2.0, 2.0, l.c("focus-ring")).on_press(move |s: &mut State| column.open(s, &file));
    Some(activity_picture_frame(path, after_preview, &l, card))
}

fn activity_picture_frame(path: &str, after_preview: bool, l: &crate::look::controls::Look, card: El) -> El {
    let gap = l.t.px("space-5");
    let frame = row().key(format!("activity-picture:{path}")).w_full();
    // If a diff/preview sits between the row and the thumbnail (ActivityCard.tsx:651–660,1016),
    // the adjacent-sibling inset no longer applies. It has ThreadImage's ordinary 8px block margins.
    let frame = if after_preview {
        frame.py(l.t.px("space-4"))
    } else {
        frame.pt(l.t.px("space-1")).pr(gap).pb(l.t.px("space-4")).pl(gap * 2.0 + 14.0)
    };
    frame.child(card)
}

/// The pictures a reply's `![alt](path)` images name inside the conversation's folder, decoded, for Markdown's image
/// hook (which cannot reach the state while it draws).
pub(super) fn reply_pictures(s: &State, body: &str) -> HashMap<String, rune::Image> {
    let mut out = HashMap::new();
    if !body.contains("![") {
        return out;
    }
    // The hook looks a picture up by the name the reply's own parser gives it, spaces and brackets included.
    fn named(blocks: &[rune_kit::markdown::Block], into: &mut Vec<String>) {
        use rune_kit::markdown::Block;
        for block in blocks {
            match block {
                Block::Image { src, .. } => into.push(src.clone()),
                Block::Quote(inner) => named(inner, into),
                Block::List { items, .. } => {
                    for item in items { named(item, into); }
                }
                _ => {}
            }
        }
    }
    let mut srcs = Vec::new();
    named(&rune_kit::markdown::parse_cached(body), &mut srcs);
    for src in srcs {
        // A `file://` picture names a path like any other (1 Dec 2026): `workspace_image` never takes a URL.
        if !out.contains_key(&src)
            && let Some(image) = thread_picture(s, &locust_core::reply_pictures::local_image_path(&src).unwrap_or_else(|| src.clone()))
        {
            out.insert(src, image);
        }
    }
    out
}

/// A local Markdown picture with the caption (even an explicitly empty one) beneath it.
pub(super) fn reply_picture_card(image: &rune::Image, src: &str, alt: &str, open: bool, p: &Palette) -> Option<El> {
    let l = crate::look::controls::Look::of(p);
    let picture = card(image, src, Some(alt), open, l.c("focus-ring"))?;
    Some(col().w_full().gap(l.t.px("space-2")).py(l.t.px("space-4"))
        .child(row().w_full().child(picture))
        .child(text(alt).font(type_::LABEL).color(l.c("text-muted")).key("picture-caption")))
}

/// How tall each picture in a reply's link strip is framed (Electron's `.lc-replypicture__frame`: one height, so a row
/// of renders lines up).
pub(super) const LINK_PICTURE_HEIGHT: f32 = 140.0;
/// The widest each picture in a reply's link strip draws (`.lc-replypicture__img`).
pub(super) const LINK_PICTURE_MAX_WIDTH: f32 = 220.0;

/// What the window may say about a picture a reply links to: drawn, still decoding, or refused and why.
#[derive(Clone)]
pub(super) enum LinkPicture {
    Shown(rune::Image),
    Decoding,
    Refused(&'static str),
}

/// A picture a finished reply links to (1 Dec 2026, `locust_core::reply_pictures`): inside the conversation's folder, or
/// outside it and named by a teammate's own record (`workspace_image::reply_picture`), asked of the disk once.
///
/// ThreadItems.tsx:289, App.tsx:2313: ask the host for a linked
/// picture, including its potentially long proof across teammate ledgers.
/// Neither the initial folder check nor that proof belongs on the window.
pub(super) fn link_picture(s: &State, path: &str) -> LinkPicture {
    let Some(folder) = crate::activity_drawers::foot_workspace(s) else {
        return LinkPicture::Refused("No workspace.");
    };
    if s.image_cache.is_none() { return LinkPicture::Decoding; }
    let folder = PathBuf::from(folder);
    scope(s, &folder);
    let key = (folder.clone(), path.to_owned());
    let known = s.link_pictures.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&key).cloned();
    let answer = match known {
        Some(answer) => answer,
        None => {
            let mut folders: Vec<String> = s.teammates.iter().filter_map(|t| t.folder.clone()).filter(|f| !f.is_empty()).collect();
            folders.push(folder.to_string_lossy().into_owned());
            let asked = path.to_owned();
            let answer = first_picture(s, PictureKind::Linked, &key, move || {
                let named = |file: &Path| locust_core::named_files::named_by_a_teammate(&locust_core::named_files::ledger_dirs(), &file.to_string_lossy(), &folders);
                crate::workspace_image::reply_picture(&asked, &folder, named)
            });
            if let Some(answer) = answer.as_ref() {
                save_answer(s, &PictureKind::Linked, &key, answer.clone());
            }
            answer
        }
    };
    let image = match answer {
        Some(Ok(image)) => image,
        Some(Err(why)) => return LinkPicture::Refused(why),
        None => return LinkPicture::Decoding,
    };
    if capture_pictures(s) { let _ = image.wait(); }
    if image.error().is_some() {
        LinkPicture::Refused("Could not be read.")
    } else if image.is_ready() {
        LinkPicture::Shown(image)
    } else {
        LinkPicture::Decoding
    }
}

/// The host's answer for each picture a finished reply links to, by the link as written (for the strip and the hover).
pub(super) fn link_pictures(s: &State, body: &str) -> Vec<(locust_core::reply_pictures::ReplyPictureLink, LinkPicture)> {
    locust_core::reply_pictures::reply_picture_links(body).into_iter().map(|link| {
        let said = link_picture(s, &link.path);
        (link, said)
    }).collect()
}

/// A picture link's hover: where it points, and why its picture is not under the reply when the host said no.
pub(super) fn picture_link_help(href: &str, said: &LinkPicture) -> Option<String> {
    match said {
        LinkPicture::Refused(why) => Some(format!("{href}\n\nPicture not shown: {why}")),
        _ => None,
    }
}

/// The strip under a finished reply (Electron's `ReplyPictureStrip`): each picture it links to that may be drawn, on one
/// height, with the link's words beneath; pressing one opens it in the viewer beside the conversation. A refused picture
/// is not here: its link says why.
pub(super) fn reply_link_strip(scope: &str, pictures: &[(locust_core::reply_pictures::ReplyPictureLink, LinkPicture)], p: &Palette) -> Option<El> {
    let mut strip = row().key(format!("{scope}/link-pictures")).w_full().flex_wrap().items_start().gap(12.0).pt(6.0).pb(4.0);
    let mut any = false;
    for (link, said) in pictures {
        let LinkPicture::Shown(image) = said else { continue };
        let Some(size) = image.size() else { continue };
        let (w, h) = fitted(size, LINK_PICTURE_MAX_WIDTH, LINK_PICTURE_HEIGHT);
        let target = crate::reply_actions::FileTarget { path: link.path.clone(), start: 0, end: 0 };
        let picture = el().size(w, h).pixels(image.pixels());
        let frame = row()
            .key(format!("{scope}/link-picture:{}", link.path))
            .size(w + 2.0, LINK_PICTURE_HEIGHT + 2.0)
            .center()
            .fill(p.raised)
            .radius(crate::look::shape::STEP_PICTURES_REPLY_LINK_STRIP_FRAME)
            .clip_rounded(crate::look::shape::STEP_PICTURES_REPLY_LINK_STRIP_FRAME)
            .border(1.0, p.hairline)
            .child(picture)
            .role("button")
            .label(format!("Open {}", link.caption))
            .help(format!("Open {}", link.path))
            .cursor(rune::Cursor::Pointer)
            .focusable(true)
            .on_press(move |s: &mut State| crate::reply_actions::open_file(s, target.clone()));
        strip = strip.child(
            col().gap(4.0).max_w(w + 2.0).child(frame).child(text(link.caption.clone()).font(type_::LABEL).color(p.muted).truncate()),
        );
        any = true;
    }
    any.then_some(strip)
}

#[cfg(test)]
#[path = "picture_viewer_tests.rs"]
mod viewer_tests;

#[cfg(test)]
#[path = "step_pictures_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "zoomable_image_port_tests.rs"]
mod zoomable_image_port_tests;

#[cfg(test)]
#[path = "zoomable_image_liquid_tests.rs"]
mod zoomable_image_liquid_tests;

#[cfg(test)]
#[path = "step_line_pictures_tests.rs"]
mod step_line_pictures_tests;

#[cfg(test)]
#[path = "step_pictures_electron_cases.rs"]
mod electron_cases;

#[cfg(test)]
#[path = "files_card_picture_gate_tests.rs"]
mod files_card_picture_gate_tests;
