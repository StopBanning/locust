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

#[derive(Clone, PartialEq, Eq)]
struct CardReading {
    pages: Option<usize>,
    thumb: Option<String>,
}

struct CardFile {
    stamp: Option<SourceStamp>,
    reading: CardReading,
}

type CardKey = (Option<String>, String);

#[derive(Default)]
pub(super) struct PdfCards {
    scope: std::cell::RefCell<Option<(u64, Option<(String, Option<String>)>)>>,
    files: std::cell::RefCell<HashMap<CardKey, CardFile>>,
    due: f64,
}

fn read_card(key: &CardKey, stamp: Option<&SourceStamp>) -> CardReading {
    if let Some(read) = kept_for_card(key, stamp) {
        return read;
    }
    let pages = stamp.filter(|s| (1..=crate::pdf::MAX_PDF_BYTES).contains(&s.len))
        .and_then(|s| check_file(|| std::fs::read(&s.path)).ok())
        .and_then(|bytes| crate::pdf::page_count(&bytes));
    CardReading { pages, thumb: None }
}

fn card_scope(s: &State) -> (u64, Option<(String, Option<String>)>) {
    (s.page_visit, selected_conversation(s).map(|(t, thread)| (t.id.clone(), thread.conversation_id.clone())))
}

fn card_reading(s: &State, path: &str) -> CardReading {
    let scope = card_scope(s);
    let folder = selected_conversation(s).and_then(|(t, _)| t.folder.clone());
    let mut previous = s.pdf_cards.scope.borrow_mut();
    let mut files = s.pdf_cards.files.borrow_mut();
    if previous.as_ref() != Some(&scope) {
        files.clear();
        *previous = Some(scope);
    }
    let key = (folder, path.to_owned());
    if let Some(file) = files.get(&key) {
        return file.reading.clone();
    }
    let stamp = source_stamp(key.0.as_deref(), &key.1);
    let reading = read_card(&key, stamp.as_ref());
    files.insert(key, CardFile { stamp, reading: reading.clone() });
    reading
}

/// Check the files already drawn with the current thread on the data poll, not on paint.
pub(super) fn poll_changed(s: &mut State, now: f64) -> bool {
    if now < s.pdf_cards.due { return false; }
    let scope = card_scope(s);
    if s.pdf_cards.scope.get_mut().as_ref() != Some(&scope) {
        s.pdf_cards.files.get_mut().clear();
        return false;
    }
    let files = s.pdf_cards.files.get_mut();
    if files.is_empty() { return false; }
    s.pdf_cards.due = now + 1.0;
    let mut changed = false;
    for (key, file) in files {
        let stamp = source_stamp(key.0.as_deref(), &key.1);
        let reading = if stamp != file.stamp {
            read_card(key, stamp.as_ref())
        } else if let Some(kept) = kept_for_card(key, stamp.as_ref()) {
            // Opening a PDF can make a thumbnail available without changing the source.
            kept
        } else {
            continue;
        };
        changed |= reading != file.reading;
        *file = CardFile { stamp, reading };
    }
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
#[derive(PartialEq, Eq)]
struct SourceStamp {
    path: std::path::PathBuf,
    len: u64,
    modified: Option<std::time::SystemTime>,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

fn source_stamp(folder: Option<&str>, path: &str) -> Option<SourceStamp> {
    let rooted = crate::file_menu::rooted_path(path, folder);
    let path = check_file(|| std::fs::canonicalize(rooted)).ok()?;
    let meta = check_file(|| std::fs::metadata(&path)).ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Some(SourceStamp {
        path, len: meta.len(), modified: meta.modified().ok(),
        #[cfg(unix)]
        identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
    })
}

struct RememberedPdf {
    reading: crate::pdf::ReadablePdf,
    source: Option<SourceStamp>,
}

/// An opened viewer holds its original reading. An attachment card only reuses
/// it while the file it represents is still the file that was read.
static READ: LazyLock<Mutex<HashMap<(std::path::PathBuf, String), RememberedPdf>>> = LazyLock::new(Default::default);

pub(super) fn keep(folder: &std::path::Path, path: &str, reading: crate::pdf::ReadablePdf) {
    let source = source_stamp(folder.to_str(), path);
    READ.lock().unwrap_or_else(|e| e.into_inner()).insert(
        (folder.to_path_buf(), path.to_owned()),
        RememberedPdf { reading, source },
    );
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
    let folder = std::path::PathBuf::from(selected_conversation(s)?.0.folder.as_deref()?);
    let read = remembered(&folder, path)?;
    let name = crate::file_menu::file_base_name(path);
    let mut list = col().key("pdf-pages").w_full().gap(12.0);
    for (i, picture) in read.pictures.iter().enumerate() {
        let n = i + 1;
        let shown = match crate::step_pictures::thread_picture(s, picture) {
            Some(image) => {
                let fit = image.size().map(|[w, h]| 300.0 * h.max(1) as f32 / w.max(1) as f32).unwrap_or(400.0);
                el().size(300.0, fit).pixels(image.pixels()).border(1.0, p.hairline).role("image").label(format!("{name}, page {n}"))
            }
            None => el().w(300.0).h(400.0).fill(p.raised).label(format!("Page {n}, being drawn")),
        };
        list = list.child(
            col()
                .key(format!("pdf-pages/page-{n}"))
                .gap(4.0)
                .child(shown)
                .child(text(format!("{n} of {}", read.pages)).font(type_::LABEL).color(p.muted)),
        );
    }
    if let Some(more) = more_said(read.pictures.len(), read.pages) {
        list = list.child(text(more).key("pdf-pages/more").font(type_::LABEL).color(p.muted).wrap_anywhere());
    }
    Some(col().grow(1.0).min_h(0.0).w_full().scroll(ScrollSpec { stick_bottom: false }).child(list))
}

#[cfg(test)]
#[path = "pdf_pages_ui_tests.rs"]
mod pdf_pages_ui_tests;

#[cfg(test)]
#[path = "pdf_card_fallback_tests.rs"]
mod pdf_card_fallback_tests;
