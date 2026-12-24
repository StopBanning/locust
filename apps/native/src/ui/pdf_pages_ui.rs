//! A PDF in the window (Electron 0.714: `PdfTile.tsx`, `PdfPages.tsx`, `pdfPages.ts`). Among the files going with the
//! next message a PDF is a card: a page marked PDF, its name and how many pages it has, never the path it sits at. Open
//! in the viewer it is its pages: the pictures Locust drew of it (`pdf::readable_pdf`), one under another, each
//! numbered, and the pages it did not draw said rather than left out. A picture of a page runs nothing, which is why
//! the viewer shows a PDF at all.
//!
//! The composer can reuse the first page after the viewer has read it. Until then, or if the picture cannot be
//! displayed, it keeps the PDF mark.
use super::*;
use std::collections::HashMap;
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
        .child(page)
        .child(
            col()
                .gap(1.0)
                .child(text(name).font(type_::LABEL).color(p.text))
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

pub(super) struct RememberedPdf {
    reading: crate::pdf::ReadablePdf,
    source: Option<SourceStamp>,
}

/// An opened viewer holds its original reading. An attachment card only reuses
/// it while the file it represents is still the file that was read.
static READ: LazyLock<Mutex<HashMap<(std::path::PathBuf, String), RememberedPdf>>> = LazyLock::new(Default::default);

pub(super) fn prepare_read(folder: &std::path::Path, path: &str, reading: crate::pdf::ReadablePdf) -> RememberedPdf {
    RememberedPdf { reading, source: source_stamp(folder.to_str(), path).ok().flatten() }
}

pub(super) fn keep_prepared(folder: &std::path::Path, path: &str, reading: RememberedPdf) {
    READ.lock().unwrap_or_else(|e| e.into_inner()).insert((folder.to_path_buf(), path.to_owned()), reading);
}

pub(super) fn keep(folder: &std::path::Path, path: &str, reading: crate::pdf::ReadablePdf) {
    keep_prepared(folder, path, prepare_read(folder, path, reading));
}

fn remembered(folder: &std::path::Path, path: &str) -> Option<crate::pdf::ReadablePdf> {
    let cache = READ.lock().unwrap_or_else(|e| e.into_inner());
    Some(cache.get(&(folder.to_path_buf(), path.to_owned()))?.reading.clone())
}

fn kept_for_card(key: &CardKey, stamp: Option<&SourceStamp>) -> Option<CardReading> {
    let stamp = stamp?;
    let folder = std::path::PathBuf::from(key.0.as_deref()?);
    let cache = READ.lock().unwrap_or_else(|e| e.into_inner());
    let entry = cache.get(&(folder, key.1.clone()))?;
    (entry.source.as_ref() == Some(stamp)).then(|| CardReading {
        pages: Some(entry.reading.pages),
        thumb: entry.reading.pictures.first().cloned(),
    })
}

/// A successful PDF read has its own viewer, even when no pages could be drawn (FileViewer.tsx:350–352).
pub(super) fn pages(s: &State, path: &str, p: &Palette) -> Option<El> {
    let folder = crate::reply_actions::viewer_folder(s)?;
    let read = remembered(&folder, path)?;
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
    for (i, picture) in read.pictures.iter().enumerate() {
        let n = i + 1;
        let surface = el().key(format!("pdf-raster/{i}")).w_full().max_w(PAGE_WIDTH_CAP)
            .shrink_weight(0.0).radius(radius)
            .box_shadow(rune::Shadow { spread: 1.0, color: l.c("border-strong"), ..Default::default() });
        let mut surface = match crate::step_pictures::viewer_pdf_picture(s, picture, &folder) {
            Some(image) => surface.pixels(image.pixels()).role("image").label(format!("{name}, page {n}")),
            None => surface.aspect_ratio(WAITING_RATIO).fill(l.c("bg-control")).label(format!("Page {n}, being drawn")),
        };
        for shadow in l.t.shadows("shadow-pending") { surface = surface.box_shadow(shadow); }
        list = list.child(col().key(format!("pdf-pages/page-{n}")).w_full().center_y()
            .shrink_weight(0.0).gap(PAGE_CAPTION_GAP).child(surface)
            .child(text(format!("{n} of {}", read.pages)).key(format!("pdf-number/{i}"))
                .font(caption).color(l.c("text-muted"))));
    }
    if let Some(more) = more_said(read.pictures.len(), read.pages) {
        let size = l.t.px("text-description");
        let face = rune::TextStyle { size, ..type_::BODY }.lh(size * type_::LEADING);
        let measure = NOTE_MEASURE * rune::text::measure("0", &[], face, None).0;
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
