//! A PDF in the window (Electron 0.714: `PdfTile.tsx`, `PdfPages.tsx`, `pdfPages.ts`). Among the files going with the
//! next message a PDF is a card: a page marked PDF, its name and how many pages it has, never the path it sits at. Open
//! in the viewer it is its pages: the pictures Locust drew of it (`pdf::readable_pdf`), one under another, each
//! numbered, and the pages it did not draw said rather than left out. A picture of a page runs nothing, which is why
//! the viewer shows a PDF at all.
//!
//! The composer can reuse the first page after the viewer has read it. Until then, or if the picture cannot be
//! displayed, it keeps the PDF mark.
use super::*;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

/// "PDF · 2 pages", "PDF": what a PDF's card says under its name (`pdfMeta`).
pub(super) fn pdf_meta(pages: Option<usize>) -> String {
    match pages {
        None => "PDF".into(),
        Some(n) => format!("PDF · {n} {}", if n == 1 { "page" } else { "pages" }),
    }
}

/// What the viewer says under the pages it drew when the PDF has more, and nothing when it drew them all.
pub(super) fn more_said(drawn: usize, pages: usize) -> Option<String> {
    (pages > drawn).then(|| {
        format!("Locust drew the first {drawn} of its {pages} pages. Show it in the file manager to read the rest in your PDF app.")
    })
}

#[cfg(test)]
thread_local! {
    static FILE_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn check_file<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(test)]
    FILE_CHECKS.with(|n| n.set(n.get() + 1));
    f()
}

#[derive(Clone, Default, PartialEq, Eq)]
struct CardReading {
    pages: Option<usize>,
    thumb: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
struct CardFile {
    stamp: Option<SourceStamp>,
    reading: CardReading,
}

type CardKey = (Option<String>, String);
struct CardAnswer {
    file: CardFile,
    #[cfg(test)]
    checks: usize,
}

struct CardSlot {
    known: Option<CardFile>,
    job: Latest<CardAnswer>,
}

#[derive(Default)]
pub(super) struct PdfCards {
    scope: std::cell::RefCell<Option<(u64, Option<(String, Option<String>, Option<String>)>)>>,
    files: std::cell::RefCell<HashMap<CardKey, CardSlot>>,
    due: f64,
    // Each card has one slot for its first read and every later check,
    // inheriting this existing window waker.
    reader: Latest<CardAnswer>,
    #[cfg(test)]
    worker_checks: std::cell::Cell<usize>,
    #[cfg(test)]
    read_stamp: std::cell::RefCell<Option<Box<dyn FnOnce(&CardKey) -> std::io::Result<Option<SourceStamp>> + Send>>>,
    #[cfg(test)]
    live_capture: bool,
}

pub(super) fn set_waker(s: &State, waker: Waker) {
    s.pdf_cards.reader.set_waker(waker);
}

fn read_card(key: &CardKey, stamp: Option<&SourceStamp>) -> std::io::Result<CardReading> {
    if let Some(read) = kept_for_card(key, stamp) {
        return Ok(read);
    }
    let pages = match stamp.filter(|s| (1..=crate::pdf::MAX_PDF_BYTES).contains(&s.len)) {
        Some(stamp) => crate::pdf::page_count(&check_file(|| std::fs::read(&stamp.path))?),
        None => None,
    };
    Ok(CardReading { pages, thumb: None })
}

fn card_scope(s: &State) -> (u64, Option<(String, Option<String>, Option<String>)>) {
    (s.page_visit, selected_conversation(s).map(|(t, thread)| (t.id.clone(), thread.conversation_id.clone(), t.folder.clone())))
}

fn ask_card(#[cfg_attr(not(test), allow(unused_variables))] cards: &PdfCards, key: CardKey, slot: &CardSlot) {
    let was = slot.known.clone();
    #[cfg(test)]
    let read_stamp = cards.read_stamp.borrow_mut().take();
    slot.job.request_opt(key, move |key| {
        #[cfg(test)]
        FILE_CHECKS.with(|n| n.set(0));
        // A missing or unreadable *PDF* may be shown as the PDF badge;
        // an I/O refusal is unknown, not evidence that the old thumbnail
        // or count is gone.
        #[cfg(test)]
        let stamp = if let Some(read) = read_stamp { read(&key) } else { source_stamp(key.0.as_deref(), &key.1) };
        #[cfg(not(test))]
        let stamp = source_stamp(key.0.as_deref(), &key.1);
        let stamp = stamp.ok()?;
        let reading = if let Some(known) = was.as_ref().filter(|known| known.stamp == stamp) {
            // The opened reader may have saved a new first-page image.
            kept_for_card(&key, stamp.as_ref()).unwrap_or_else(|| known.reading.clone())
        } else {
            read_card(&key, stamp.as_ref()).ok()?
        };
        let file = CardFile { stamp, reading };
        let changed = was.as_ref() != Some(&file);
        #[cfg(test)]
        let checks = FILE_CHECKS.with(|n| n.replace(0));
        changed.then_some(CardAnswer {
            file,
            #[cfg(test)]
            checks,
        })
    });
}

fn take_card(#[cfg_attr(not(test), allow(unused_variables))] cards: &PdfCards, slot: &mut CardSlot) -> bool {
    // Observe pending before take: a late answer must not be overwritten
    // by a fresh periodic request.
    if slot.job.is_pending() { return false; }
    let Some(answer) = slot.job.take() else { return false; };
    #[cfg(test)]
    cards.worker_checks.set(cards.worker_checks.get() + answer.checks);
    let changed = slot.known.as_ref().map(|f| &f.reading) != Some(&answer.file.reading);
    slot.known = Some(answer.file);
    changed
}

fn card_reading(s: &State, path: &str) -> CardReading {
    let scope = card_scope(s);
    let folder = selected_conversation(s).and_then(|(t, _)| t.folder.clone());
    let mut previous = s.pdf_cards.scope.borrow_mut();
    let mut files = s.pdf_cards.files.borrow_mut();
    if previous.as_ref() != Some(&scope) {
        files.clear(); // retire old requests as well as their receipts
        *previous = Some(scope);
    }
    let key = (folder, path.to_owned());
    let slot = files.entry(key.clone()).or_insert_with(|| {
        let slot = CardSlot { known: None, job: s.pdf_cards.reader.sibling() };
        ask_card(&s.pdf_cards, key, &slot);
        slot
    });
    // Single-frame capture fixtures wait for the same worker; live paint
    // uses the PDF badge until the actual answer has arrived.
    #[cfg(not(test))]
    let capture = HEADLESS.load(std::sync::atomic::Ordering::Relaxed);
    // HEADLESS is the whole process's, and tests that share one set it: a test says for itself.
    #[cfg(test)]
    let capture = !s.pdf_cards.live_capture;
    if capture {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while slot.job.is_pending() {
            if std::time::Instant::now() >= until { break; }
            std::thread::yield_now();
        }
    }
    take_card(&s.pdf_cards, slot);
    slot.known.as_ref().map(|file| file.reading.clone()).unwrap_or_default()
}

/// Check the already drawn files on the existing data poll, with the
/// same one-second cadence and no additional timer or reader.
pub(super) fn poll_changed(s: &mut State, now: f64) -> bool {
    let scope = card_scope(s);
    if s.pdf_cards.scope.borrow().as_ref() != Some(&scope) {
        s.pdf_cards.files.borrow_mut().clear();
        return false;
    }
    let due = now >= s.pdf_cards.due;
    let cards = &s.pdf_cards;
    let mut files = cards.files.borrow_mut();
    if files.is_empty() { return false; }
    let mut changed = false;
    for (key, slot) in files.iter_mut() {
        if slot.job.is_pending() { continue; }
        changed |= take_card(cards, slot);
        if due { ask_card(cards, key.clone(), slot); }
    }
    drop(files);
    if due { s.pdf_cards.due = now + 1.0; }
    changed
}

/// A PDF going with the next message, as a card (`PdfTile`): its name and how many pages, never its path.
pub(super) fn card(s: &State, path: &str, p: &Palette) -> El {
    let CardReading { pages, thumb } = card_reading(s, path);
    let name = crate::file_menu::file_base_name(path);
    let thumb = thumb.as_deref().and_then(|picture| crate::step_pictures::thread_picture(s, picture));
    let mut page = col()
        .key(format!("pdf-card/{path}/page"))
        .a11y_hidden() // PdfTile.tsx:37–38: the page art is not a second PDF announcement.
        .w(22.0)
        .h(28.0)
        .center()
        .radius(crate::look::shape::PDF_PAGES_UI_CARD_PDF_CARD)
        .fill(p.sidebar)
        .border(1.0, p.hairline);
    page = if let Some(image) = thumb {
        let (w, h) = crate::step_pictures::fitted(image.size().unwrap_or([22, 28]), 22.0, 28.0);
        page.child(el().key("pdf-card-thumbnail").size(w, h).pixels(image.pixels()))
    } else {
        page.child(text("PDF").font(type_::LABEL).color(p.muted))
    };
    row()
        .key(format!("pdf-card/{path}"))
        .gap(8.0)
        .center_y()
        .min_w(0.0)
        .shrink()
        .child(page.shrink_weight(0.0))
        .child(
            col()
                .gap(1.0)
                .min_w(0.0)
                .shrink()
                .child(text(name).font(type_::LABEL).color(p.text).min_w(0.0).shrink().truncate())
                .child(text(pdf_meta(pages)).font(type_::LABEL).color(p.muted)),
        )
}

/// A regular source file's identity and change information, without rereading its bytes.
#[derive(Clone, PartialEq, Eq)]
struct SourceStamp {
    path: std::path::PathBuf,
    len: u64,
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

fn source_stamp(folder: Option<&str>, path: &str) -> std::io::Result<Option<SourceStamp>> {
    let rooted = crate::file_menu::rooted_path(path, folder);
    let path = match check_file(|| std::fs::canonicalize(rooted)) {
        Ok(path) => path,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let meta = match check_file(|| std::fs::metadata(&path)) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !meta.is_file() { return Ok(None); }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Ok(Some(SourceStamp {
        path, len: meta.len(), modified: Some(meta.modified()?),
        #[cfg(unix)]
        identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
    }))
}

struct RememberedPdf {
    reading: crate::pdf::ReadablePdf,
    source: Option<SourceStamp>,
}

/// Only this open viewer owns its decoded page handles. They are made from the PDF reader's actual
/// PNG bytes on the file worker, never looked up by mutable generated-path spelling once admitted.
/// The optional path reader is retained for synthetic paths and when no image cache was available.
pub(super) struct PdfViewer {
    memo: Arc<RememberedPdf>,
    total: usize,
    images: Option<Vec<Option<rune::Image>>>,
    ready: std::cell::Cell<usize>,
}

impl PdfViewer {
    fn drawn(&self) -> usize {
        self.images.as_ref().map_or_else(|| self.memo.reading.pictures.len().min(crate::pdf::MAX_PICTURES), Vec::len)
    }
    fn picture(&self, s: &State, index: usize, folder: &Path) -> Option<rune::Image> {
        if let Some(images) = &self.images {
            let image = images.get(index)?.as_ref()?;
            if crate::step_pictures::capture_pictures(s) { let _ = image.wait(); }
            return (image.is_ready() && image.error().is_none()).then(|| image.clone());
        }
        crate::step_pictures::viewer_pdf_picture(s, self.memo.reading.pictures.get(index)?, folder)
    }
}

pub(super) fn poll_viewer_ready(s: &State) -> bool {
    let Some(crate::reply_actions::ViewerDocument::Pdf(pdf)) = s.file_document.as_ref() else { return false; };
    let Some(images) = &pdf.images else { return false; };
    let ready = images.iter().flatten().filter(|image| image.is_ready()).count();
    pdf.ready.replace(ready) != ready
}

// The attachment-card memo only retains path/page metadata, not decoded surfaces. The viewer
// has its own Arc even if another profile/window evicts this row or opens the same spelling.
const MAX_MEMO_ROWS: usize = 128;
const MAX_MEMO_BYTES: usize = 1024 * 1024;
type MemoKey = (PathBuf, String);
#[derive(Default)]
struct PdfMemo {
    rows: HashMap<MemoKey, Arc<RememberedPdf>>,
    order: VecDeque<MemoKey>,
    bytes: usize,
}
fn memo_charge(key: &MemoKey, found: &RememberedPdf) -> usize {
    // Charge all owned path strings, both copies of the key, and a conservative per-row allowance.
    512 + 2 * (key.0.as_os_str().len() + key.1.len()) + found.reading.pdf.capacity()
        + found.reading.text.as_ref().map_or(0, String::capacity)
        + found.reading.pictures.capacity() * std::mem::size_of::<String>()
        + found.reading.pictures.iter().map(String::capacity).sum::<usize>()
        + found.source.as_ref().map_or(0, |source| source.path.as_os_str().len())
}
impl PdfMemo {
    fn keep(&mut self, key: MemoKey, read: Arc<RememberedPdf>, count: usize, byte_limit: usize) {
        if let Some(old) = self.rows.remove(&key) {
            self.bytes -= memo_charge(&key, &old);
            self.order.retain(|k| k != &key);
        }
        let bytes = memo_charge(&key, &read);
        if bytes > byte_limit { return; }
        while self.rows.len() >= count || self.bytes.saturating_add(bytes) > byte_limit {
            let Some(old) = self.order.pop_front() else { return; };
            if let Some(record) = self.rows.remove(&old) { self.bytes -= memo_charge(&old, &record); }
        }
        self.bytes += bytes;
        self.order.push_back(key.clone());
        self.rows.insert(key, read);
    }
}
static READ: LazyLock<Mutex<PdfMemo>> = LazyLock::new(Default::default);

fn prepare_read(folder: &Path, path: &str, mut reading: crate::pdf::ReadablePdf) -> Arc<RememberedPdf> {
    // Cached page-path metadata is not authority to grow the viewer beyond the PDF reader's cap.
    reading.pictures.truncate(crate::pdf::MAX_PICTURES);
    Arc::new(RememberedPdf { reading, source: source_stamp(folder.to_str(), path).ok().flatten() })
}

fn keep_prepared(folder: &Path, path: &str, reading: Arc<RememberedPdf>) {
    READ.lock().unwrap_or_else(|e| e.into_inner()).keep((folder.to_path_buf(), path.to_owned()), reading, MAX_MEMO_ROWS, MAX_MEMO_BYTES);
}

pub(super) fn keep(folder: &Path, path: &str, reading: crate::pdf::ReadablePdf) {
    keep_prepared(folder, path, prepare_read(folder, path, reading));
}

/// The viewer's body and surfaces come from one source reading. A changed source may still leave the
/// current open viewer's pixels intact, but it cannot publish those page paths as another card's new copy.
pub(super) fn read_pdf_viewer(folder: &Path, path: &str, name: &str, cache: Option<&rune::ImageCache>) -> Result<(String, PdfViewer), String> {
    read_pdf_viewer_with(folder, path, name, cache, || crate::pdf::readable_pdf_snapshot(folder, path, name))
}

fn read_pdf_viewer_with(folder: &Path, path: &str, name: &str, cache: Option<&rune::ImageCache>,
    read: impl FnOnce() -> Result<(crate::pdf::ReadablePdf, crate::pdf::PdfReading), String>) -> Result<(String, PdfViewer), String> {
    let before = source_stamp(folder.to_str(), path).ok().flatten();
    let (readable, reading) = read()?;
    let words = crate::pdf::reading_text(name, &reading);
    let mut viewer = viewer_reading(folder, path, readable, reading, cache);
    if viewer.memo.source != before {
        // The memo is still our private Arc; don't attach a fresh stamp to a previous artifact.
        if let Some(memo) = Arc::get_mut(&mut viewer.memo) { memo.source = None; }
    }
    Ok((words, viewer))
}

/// Called on the file read worker: use the PNGs this actual PDF read produced, not a mutable page-file name.
/// At most thirty generated 720pt page thumbnails, each bounded by the existing preview byte limit, may be queued.
/// The image cache itself holds only weak decoded references. A discarded viewer response owns no long-term memo.
fn viewer_reading(folder: &Path, path: &str, readable: crate::pdf::ReadablePdf,
    reading: crate::pdf::PdfReading, cache: Option<&rune::ImageCache>) -> PdfViewer {
    let total = reading.pages;
    let images = cache.map(|cache| reading.pictures.into_iter().take(crate::pdf::MAX_PICTURES).map(|png| {
        // The PDF reader emits PNGs. Apply the same preview-byte cap as an on-disk page.
        (png.len() as u64 <= locust_core::image_files::MAX_PREVIEW_BYTES).then(|| cache.load(png))
    }).collect());
    PdfViewer { memo: prepare_read(folder, path, readable), total, images, ready: std::cell::Cell::new(0) }
}

pub(super) fn keep_view_reading(folder: &Path, path: &str, reading: &PdfViewer) {
    keep_prepared(folder, path, reading.memo.clone());
}

// Old fixture callers supply the path metadata without PDFKit; the same installed-view ownership
// holds it while their real picture worker answers. No production viewer looks up its read in READ.
#[cfg(test)]
pub(super) fn fixture_view(folder: &Path, path: &str) -> Option<PdfViewer> {
    let memo = READ.lock().unwrap_or_else(|e| e.into_inner()).rows.get(&(folder.to_path_buf(), path.to_owned()))?.clone();
    Some(PdfViewer { total: memo.reading.pages, memo, images: None, ready: std::cell::Cell::new(0) })
}

fn kept_for_card(key: &CardKey, stamp: Option<&SourceStamp>) -> Option<CardReading> {
    let stamp = stamp?;
    let folder = std::path::PathBuf::from(key.0.as_deref()?);
    let cache = READ.lock().unwrap_or_else(|e| e.into_inner());
    let entry = cache.rows.get(&(folder, key.1.clone()))?;
    (entry.source.as_ref() == Some(stamp)).then(|| CardReading {
        pages: Some(entry.reading.pages),
        thumb: entry.reading.pictures.first().cloned(),
    })
}

/// A successful PDF read has its own viewer, even when no pages could be drawn (FileViewer.tsx:350–352).
pub(super) fn pages(s: &State, path: &str, p: &Palette) -> Option<El> {
    let folder = crate::reply_actions::viewer_folder(s)?;
    #[cfg(test)]
    let fixture;
    let read = match s.file_document.as_ref() {
        Some(crate::reply_actions::ViewerDocument::Pdf(pdf)) => pdf,
        #[cfg(test)]
        _ => { fixture = fixture_view(&folder, path)?; &fixture },
        #[cfg(not(test))]
        _ => return None,
    };
    // PdfPages.tsx:39–55; shell.css:24497–24540, inside the FileViewer's own scroll.
    const PAGE_STACK_GAP: f32 = 18.0;
    const PAGE_CAPTION_GAP: f32 = 7.0;
    const PAGE_WIDTH_CAP: f32 = 820.0;
    const WAITING_RATIO: f32 = 8.5 / 11.0;
    const NOTE_MEASURE: f32 = 46.0;
    let name = crate::file_menu::file_base_name(path);
    let l = crate::look::controls::Look::of(p);
    let caption_size = l.t.px("text-mono-caption");
    let caption = rune::TextStyle { size: caption_size, ..type_::SIDEBAR_MONO_CAPTION }
        .features("'tnum' 1").lh(caption_size * type_::LEADING);
    let radius = crate::look::shape::PDF_VIEWER_PAGE;
    let mut list = col().key("pdf-pages").w_full().center_y().gap(PAGE_STACK_GAP)
        .pt(l.t.px("space-5")).pb(l.t.px("space-6"));
    for i in 0..read.drawn() {
        let n = i + 1;
        let surface = el().key(format!("pdf-raster/{i}")).w_full().max_w(PAGE_WIDTH_CAP)
            .shrink_weight(0.0).radius(radius)
            .box_shadow(rune::Shadow { spread: 1.0, color: l.c("border-strong"), ..Default::default() });
        let mut surface = match read.picture(s, i, &folder) {
            Some(image) => surface.pixels(image.pixels()).role("image").label(format!("{name}, page {n}")),
            None => surface.aspect_ratio(WAITING_RATIO).fill(l.c("bg-control")).label(format!("Page {n}, being drawn")),
        };
        for shadow in l.t.shadows("shadow-pending") { surface = surface.box_shadow(shadow); }
        list = list.child(col().key(format!("pdf-pages/page-{n}")).w_full().center_y()
            .shrink_weight(0.0).gap(PAGE_CAPTION_GAP).child(surface)
            .child(text(format!("{n} of {}", read.total)).key(format!("pdf-number/{i}"))
                .font(caption).color(l.c("text-muted"))));
    }
    if let Some(more) = more_said(read.drawn(), read.total) {
        let size = l.t.px("text-description");
        let face = rune::TextStyle { size, ..type_::BODY }.lh(size * type_::LEADING);
        let measure = crate::look::controls::ch_width(face,NOTE_MEASURE);
        list = list.child(text(more).key("pdf-pages/more").max_w(measure).font(face).color(l.c("text-muted"))
            .align(rune::Align::Center).wrap());
    }
    Some(list)
}

#[cfg(test)]
#[path = "pdf_pages_ui_tests.rs"]
mod pdf_pages_ui_tests;

#[cfg(test)]
#[path = "pdf_card_fallback_tests.rs"]
mod pdf_card_fallback_tests;
