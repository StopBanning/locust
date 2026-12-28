//! Read-only reply code and workspace file controls.
use super::*;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[path = "reply_inline_file_menu.rs"]
mod inline_file_menu;
#[path = "file_view_history.rs"]
pub(super) mod history;
pub(super) use inline_file_menu::{activity_row as activity_file_menu, run as run_inline_file_choice};

pub(super) fn open_changes_file_menu(s: &mut State, folder: &Path, path: &str, at: rune::PointerPress) {
    inline_file_menu::open_changes(s, folder, path, at);
}


#[derive(Clone, Debug, PartialEq)]
pub struct FileTarget {
    pub path: String,
    pub start: usize,
    pub end: usize,
}

/// Electron CopyButton feedback: "Copied" / "Not copied", timed out the same way.
#[derive(Clone, Debug, PartialEq)]
pub struct CopyFeedback {
    pub key: u64,
    pub ok: bool,
    pub until: Instant,
    pub(super) refusal: Option<String>,
}

pub(super) fn body_key(body: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    body.hash(&mut hasher);
    hasher.finish()
}

/// Syntax highlights for a reply code block; stays plain while live or past 60,000 UTF-16 units.
pub(crate) fn highlight_reply_code(
    live: bool,
    language: Option<&str>,
    code: &str,
) -> Vec<(std::ops::Range<usize>, rune_kit::syntax::Paint)> {
    if live || code.encode_utf16().count() > 60_000 {
        Vec::new()
    } else {
        use rune_kit::syntax::{Paint, Syntax};
        let language = language.map(str::trim);
        let is = |names: &[&str]| language.is_some_and(|lang| names.iter().any(|name| lang.eq_ignore_ascii_case(name)));
        // The measured Shiki shellscript light and dark colors (codeColors.ts:34,65–70,
        // 136–143; shell.css:1544–1561): the command is a function, and bare flags and
        // arguments use the same string ink as quoted arguments.
        if is(&["bash", "sh", "shell", "zsh", "console", "shellscript"]) {
            return rune_kit::syntax::shell_with_arguments(code);
        }
        if is(&["json", "jsonc"]) {
            let highlighted = rune_kit::syntax::highlight(language, code);
            // The Shiki JSON grammars make keys keywords, colon/comma punctuation, and
            // leave the enclosing braces/brackets in the code block's foreground.
            let mut tokens = Vec::with_capacity(highlighted.len());
            for (range, paint) in highlighted.iter() {
                match paint {
                    Paint::Kind(Syntax::Property) => tokens.push((range.clone(), Paint::Kind(Syntax::Keyword))),
                    Paint::Kind(Syntax::Punctuation) => {
                        for (offset, byte) in code.as_bytes()[range.clone()].iter().enumerate() {
                            if matches!(byte, b':' | b',') {
                                let start = range.start + offset;
                                tokens.push((start..start + 1, *paint));
                            }
                        }
                    }
                    _ => tokens.push((range.clone(), *paint)),
                }
            }
            return tokens;
        }
        crate::look::code_ink::reply_scopes(language, code)
    }
}

/// Shared by the thread and Compare. A closure's captured live state is
/// not part of Rune's type-based highlighter identity unless named here.
pub(crate) fn reply_highlighter(live: bool) -> rune_kit::syntax::Highlighter {
    rune_kit::syntax::Highlighter::new(move |language, code| {
        highlight_reply_code(live, language, code)
    }).key(live)
}

/// A file's language from its name (`codeColors.ts` `languageOfPath`): `cart.py` -> `Some("py")`,
/// `src/App.TSX` -> `Some("tsx")`, `deploy/Dockerfile` -> `Some("dockerfile")`; `None` for dotfiles
/// like `.env`, bare names like `README`, or unrecognised extensions like `notes.txt`.
pub(crate) fn language_of_path(path: &str) -> Option<String> {
    let name = path.replace('\\', "/").rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    match name.as_str() {
        "dockerfile" => return Some("dockerfile".into()),
        "makefile" | ".bashrc" | ".zshrc" => return Some("shellscript".into()),
        ".gitconfig" | ".editorconfig" => return Some("ini".into()),
        _ => {}
    }
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 == name.len() {
        return None;
    }
    let ext = &name[dot + 1..];
    let known = matches!(
        ext,
        "ts" | "mts" | "cts" | "typescript" | "tsx" | "js" | "mjs" | "cjs" | "javascript" | "jsx"
            | "json" | "jsonc" | "py" | "python" | "sh" | "bash" | "zsh" | "shell" | "console" | "shellscript"
            | "ps1" | "pwsh" | "ps" | "powershell" | "bat" | "cmd" | "batch"
            | "css" | "html" | "htm" | "markdown" | "md" | "yaml" | "yml" | "toml"
            | "rs" | "rust" | "go" | "golang" | "java" | "kotlin" | "kt" | "swift"
            | "c" | "h" | "cpp" | "c++" | "cc" | "hpp" | "csharp" | "cs" | "c#"
            | "ruby" | "rb" | "php" | "sql" | "diff" | "patch" | "xml" | "svg"
            | "dockerfile" | "docker" | "ini" | "cfg" | "conf" | "lua"
    );
    known.then(|| ext.to_owned())
}

/// Words and settle times from `CopyButton.tsx` (1_600 ms copied, 4_000 ms refused).
pub fn copy_said(ok: bool) -> (&'static str, Duration) {
    if ok {
        ("Copied", crate::look::motion::REPLY_COPY_SUCCESS_HOLD)
    } else {
        ("Not copied", crate::look::motion::REPLY_COPY_FAILURE_HOLD)
    }
}

pub fn copy_label(feedback: Option<&CopyFeedback>, body: &str, now: Instant) -> &'static str {
    let key = body_key(body);
    match feedback {
        Some(f) if f.key == key && now < f.until => copy_said(f.ok).0,
        _ => "Copy",
    }
}

pub fn settle_copy_feedback(body: &str, ok: bool, now: Instant) -> CopyFeedback {
    let (_, hold) = copy_said(ok);
    CopyFeedback {
        key: body_key(body),
        ok,
        until: now + hold,
        refusal: None,
    }
}

pub(super) fn request_copy(tx: &mut Tx, body: String) {
    let key = body.clone();
    request_copy_for(tx, body, key);
}

/// The receipt can belong to a control whose source text is only read on press.
pub(super) fn request_copy_for(tx: &mut Tx, body: String, key: String) {
    // CopyButton.tsx:31–37 settles from this write's receipt. An old
    // identical clipboard value does not prove that this write succeeded.
    tx.copy_with_status(body, move |s: &mut State, ok, tx| {
        s.copy_feedback = Some(settle_copy_feedback(&key, ok, Instant::now()));
        let hold = copy_said(ok).1;
        tx.wake_after(hold);
    });
}
pub fn file_target(raw: &str) -> Option<FileTarget> {
    let raw = raw.trim().trim_start_matches("file://");
    // A link writes a space as %20. A name that only holds a percent sign cannot be decoded and stays as written.
    let decoded = raw.contains('%').then(|| locust_core::reply_pictures::decode_file_path(raw)).flatten();
    let raw = decoded.as_deref().unwrap_or(raw);
    if raw.contains("://") || raw.contains('\0') {
        return None;
    }
    // Plain path chips (no :line) still count when they look like file paths.
    if !raw.contains(':')
        && !raw.contains('#')
        && !crate::file_menu::looks_like_file_path(raw)
        && !raw.contains('/')
        && !raw.contains('.')
    {
        return None;
    }
    let re = crate::invariants::regex(r"^(.*?)(?::(\d+)(?:-(\d+))?|#L(\d+)(?:-L?(\d+))?)?$");
    let c = re.captures(raw)?;
    let path = c.get(1)?.as_str();
    if path.is_empty() || (!path.contains('/') && !path.contains('.')) {
        return None;
    }
    let start = c
        .get(2)
        .or_else(|| c.get(4))
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(1usize)
        .max(1);
    let end = c
        .get(3)
        .or_else(|| c.get(5))
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(start)
        .max(start);
    Some(FileTarget {
        path: path.into(),
        start,
        end,
    })
}

/// The words of a file the viewer may show: held to the conversation's folder, then read as Electron's text channel
/// reads one (`locust_core::text_files`): only a kind of file a teammate writes to be read, nothing past a quarter of a
/// megabyte (refused whole, never cut), and bytes that are not UTF-8 shown as the replacement character.
pub fn read_file(root: &Path, target: &FileTarget) -> Result<String, String> {
    use locust_core::text_files;
    // The kind of file is judged first, by the name the message gave it: nothing on disk is touched for a file the
    // viewer will not open.
    if !text_files::is_viewable_text(&target.path) {
        return Err(text_files::NOT_OPENED.into());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let Ok(path) = root.join(&target.path).canonicalize() else {
        return Err(text_files::NOT_THERE.into());
    };
    if !path.starts_with(&root) {
        return Err("This file is outside the conversation's folder.".into());
    }
    text_files::read_viewable_text(&target.path, &path)
}

/// A csv or tsv file's text, as Electron's text channel reads a sheet before it asks the allowlist (`SHEET_EXTENSIONS`,
/// `MAX_SHEET_FILE_BYTES`): held to the conversation's folder, refused whole past 8 MB, read as UTF-8 text.
fn read_sheet_text(root: &Path, target: &FileTarget) -> Result<String, String> {
    const MAX_SHEET_FILE_BYTES: u64 = 8 * 1024 * 1024;
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let Ok(path) = root.join(&target.path).canonicalize() else {
        return Err(locust_core::text_files::NOT_THERE.into());
    };
    if !path.starts_with(&root) {
        return Err("This file is outside the conversation's folder.".into());
    }
    let Ok(measured) = std::fs::metadata(&path) else {
        return Err(locust_core::text_files::NOT_THERE.into());
    };
    if !measured.is_file() {
        return Err("That is a folder, not a file.".into());
    }
    if measured.len() > MAX_SHEET_FILE_BYTES {
        return Err(format!(
            "That spreadsheet is {}KB, too big to show here. Save a copy and open it in Excel or Sheets.",
            (measured.len() as f64 / 1024.0 + 0.5).floor()
        ));
    }
    match std::fs::read(&path) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Err(_) => Err(locust_core::text_files::NOT_THERE.into()),
    }
}

/// The refusal CopyButton.tsx:37 says in its hover words when the clipboard did not take the text.
pub(super) const CLIPBOARD_REFUSED: &str = "The clipboard did not take it, so nothing was copied.";

/// CopyButton.tsx: the copy glyph, a check with "Copied" once it lands, "Not copied" if the clipboard refused; the words
/// at `--lc-text-description` in the button's own colour, `--lc-space-1` after the icon (`.lc-copy__said`,
/// shell.css:23117 at 3f8b2e0b2, inside `.lc-agentline__copy`'s `gap: var(--lc-space-1)`, :23086), and the hover words
/// "Copy", "Copied" or why nothing was copied (CopyButton.tsx:45).
pub(super) fn copy_button(feedback: Option<&CopyFeedback>, body: String, p: &Palette) -> El {
    let label = copy_label(feedback, &body, Instant::now());
    copy_button_after_reading_label(label, body, p)
}

/// CopyButton.tsx:44: the state changes the verb, not what is being copied.
pub(super) fn copy_accessible_name(word: &str, subject: &str) -> String {
    format!("{} {subject}", if word == "Copied" { "Copied" } else { "Copy" })
}

/// .lc-copy__said (shell.css:23117–23120); the containing button supplies its own ink.
pub(super) fn copy_receipt(l: &crate::look::controls::Look, word: &str, hover_ink: rune::Color) -> El {
    text(word.to_owned())
        .font(rune::TextStyle { size: l.t.px("text-description"), ..type_::BODY })
        .color(l.c("text-muted")).group_color(hover_ink).ml(l.t.px("space-1"))
}

fn copy_button_after_reading_label(label: &'static str, body: String, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let (glyph, said, help) = match label {
        "Copied" => (&crate::look::icons::CHECK, Some(label), "Copied"),
        "Not copied" => (&crate::look::icons::COPY, Some(label), CLIPBOARD_REFUSED),
        _ => (&crate::look::icons::COPY, None, "Copy"),
    };
    let tone = l.c("text-muted");
    let ease = crate::look::press::ease(crate::look::motion::CONTROL_HOVER_SECONDS);
    let mut e = row()
        .gap(l.t.px("space-1"))
        .py(3.0) // shell.css:23087, padding: 3px 6px.
        .px(6.0)
        .center_y()
        .radius(l.t.px("radius-control"))
        .hover(l.c("bg-control")).hover_group().hover_motion(ease, ease)
        .child(crate::look::controls::glyph(&l, glyph, 12.0, Some(tone)).group_color(l.c("text-primary")));
    if let Some(said) = said {
        e = e.child(
            copy_receipt(&l, said, l.c("text-primary")),
        );
    }
    e.role("button")
        .label(copy_accessible_name(label, "this reply"))
        .help(help)
        .focusable(true)
        .on_press_tx(move |_s: &mut State, tx| request_copy(tx, body.clone()))
}

/// Copy for code that stands outside a code block's own corner; `what` is what it copies, as it is spoken.
pub(super) fn copy_code_button(s: &State, code: &str, what: &str, p: &Palette) -> El {
    let said = copy_label(s.copy_feedback.as_ref(), code, Instant::now());
    let kept = code.to_owned();
    copy_button_after_reading_label(said, kept.clone(), p)
        .label(copy_accessible_name(said, what))
        .on_key(crate::sidebar::enter_on_conversation_button(move |_, tx| request_copy(tx, kept.clone())))
}

pub(super) fn open_file(s: &mut State, target: FileTarget) {
    let root = if locust_core::image_files::is_image_path(&target.path) {
        crate::activity_drawers::foot_workspace(s).map(PathBuf::from)
    } else {
        crate::thread_view::conversation_folder(s)
    };
    open_file_in(s, target, root.as_deref());
}

/// App.tsx:2296–2348: a host read answers before its viewer is installed.
/// Keep the last open file while the new read waits, not an invented loading
/// pane or an empty document. The caller's exact folder owns the read.
pub(super) fn open_file_in(s: &mut State, target: FileTarget, folder: Option<&Path>) {
    if folder.is_none() || locust_core::image_files::is_image_path(&target.path) {
        // Raster image decoding already has the picture worker. A missing
        // folder has nothing on disk to ask for.
        let body = folder.map(|_| String::new()).ok_or_else(|| "This conversation has no folder.".into());
        install_view(s, target, body, folder);
        return;
    }
    let folder = folder.unwrap().to_path_buf();
    let read_target = target.clone();
    let read_folder = folder.clone();
    let images = s.image_cache.clone();
    request_file(s, target, Some(folder), None, None, move || Some(read_at(read_target, read_folder, images.as_deref())));
}

/// The column's own worker checks the durable comparison and its file
/// containment before providing the exact admitted folder/target.
pub(super) fn open_file_for_column(
    s: &mut State, target: FileTarget, column: crate::compare_view::ColumnFiles,
    check: impl FnOnce() -> Option<(FileTarget, PathBuf, Option<String>)> + Send + 'static,
) {
    let folder = column.folder().map(Path::to_path_buf);
    let images = s.image_cache.clone();
    request_file(s, target, folder, Some(column), None, move || {
        let (target, folder, refused) = check()?;
        Some(match refused {
            Some(why) => FileRead { target, folder, document: Err(why) },
            None => read_at(target, folder, images.as_deref()),
        })
    });
}

/// A side file's read belongs to its recorded folder/membership, even if
/// the middle's project has a different file of the same name.
pub(super) fn open_file_for_beside(s:&mut State,target:FileTarget,side:crate::beside::BesideFiles){
    let Some(folder)=side.folder().map(Path::to_path_buf) else {return;};
    let read_folder=folder.clone();
    let read_target=target.clone();
    let images=s.image_cache.clone();
    request_file(s,target,Some(folder),None,Some(side),move|| {
        // Images normally defer reading to the viewer. Require the same
        // physical containment proof before installing a side image.
        if locust_core::image_files::is_image_path(&read_target.path) {
            let safe=read_folder.canonicalize().ok().zip(read_folder.join(&read_target.path).canonicalize().ok())
                .is_some_and(|(root,path)|path.starts_with(&root)&&path.is_file());
            if !safe{return Some(FileRead{target:read_target,folder:read_folder,document:Err("This file could not be read in the conversation's folder.".into())});}
        }
        Some(read_at(read_target,read_folder,images.as_deref()))
    });
}

#[derive(PartialEq, Eq)]
struct OpenOrigin {
    page: crate::pages::Page,
    visit: u64,
    draft: Option<String>,
    folder: Option<String>,
    project: Option<String>,
}
impl OpenOrigin {
    fn current(s: &State) -> Self {
        Self {
            page: page_shown(s), visit: s.page_visit,
            draft: crate::composer_wiring::conversation_draft_key(s),
            folder: selected_conversation(s).and_then(|(t,_)| t.folder.clone()),
            project: s.home.folder_path.clone(),
        }
    }
}

struct PendingFile {
    target: FileTarget,
    folder: Option<PathBuf>,
    origin: OpenOrigin,
    column: Option<crate::compare_view::ColumnFiles>,
    side: Option<crate::beside::BesideFiles>,
}
#[derive(Default)]
pub(super) struct FileReads {
    // One independent serial Latest slot. Superseding an opening keeps its
    // answer out, even if the old PDF extraction is still writing its pages.
    job: Option<rune::Latest<Option<FileRead>>>,
    pending: Option<PendingFile>,
}

fn request_file(
    s: &mut State, target: FileTarget, folder: Option<PathBuf>,
    column: Option<crate::compare_view::ColumnFiles>,
    side: Option<crate::beside::BesideFiles>,
    read: impl FnOnce() -> Option<FileRead> + Send + 'static,
) {
    let origin = OpenOrigin::current(s);
    let column_key = column.as_ref().map(|column| column.menu_key());
    if s.file_open.pending.as_ref().is_some_and(|pending|
        pending.target == target && pending.folder == folder && pending.origin == origin
            && pending.column.as_ref().map(|column| column.menu_key()) == column_key
            && pending.side == side)
    { return; }
    #[cfg(test)]
    let held = s.file_open_hold.take();
    let panic_refusal = if column.is_none() { folder.as_ref().map(|folder| FileRead {
        target: target.clone(), folder: folder.clone(),
        document: Err("Locust could not read that file. Nothing was changed.".into()),
    }) } else { None };
    let job = s.file_open.job.get_or_insert_with(|| s.waiting.sibling().own_workers());
    job.request((), move |()| {
        #[cfg(test)]
        if let Some(held) = held { held(); }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or(panic_refusal)
    });
    s.file_open.pending = Some(PendingFile { target, folder, origin, column, side });
}

pub(super) fn cancel_file_open(s: &mut State) {
    s.file_open.pending = None;
    if let Some(job) = &s.file_open.job { job.cancel(); }
}

pub(super) fn poll_file_open(s: &mut State) -> bool {
    let Some(job) = &s.file_open.job else { return false };
    if job.is_pending() { return false; }
    let Some(pending) = s.file_open.pending.take() else { return false };
    let Some(Some(answer)) = job.take() else { return false };
    if (pending.side.is_none() && pending.origin != OpenOrigin::current(s))
        || pending.column.as_ref().is_some_and(|column| !column.active(s))
        || pending.side.as_ref().is_some_and(|side| !side.active(s)) { return false; }
    let FileRead { target, folder, document } = answer;
    install_read_document(s, target, &folder, document);
    s.compare.file_column = pending.column;
    true
}

#[cfg(test)]
pub(super) fn wait_for_file_open_test(s: &mut State) {
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while s.file_open.pending.is_some() {
        poll_file_open(s);
        assert!(std::time::Instant::now() < until, "the file read never answered");
        std::thread::yield_now();
    }
}

pub(super) fn install_view(s: &mut State, target: FileTarget, body: Result<String, String>, folder: Option<&Path>) {
    cancel_file_open(s);
    s.compare.file_column = None;
    release_document(s);
    #[cfg(test)]
    let fixture = folder.and_then(|folder| crate::pdf_pages_ui::fixture_view(folder, &target.path));
    s.file_view = Some((target, body));
    #[cfg(test)]
    if let Some(pdf) = fixture { s.file_document = Some(ViewerDocument::Pdf(pdf)); }
    s.file_view_folder = folder.map(Path::to_path_buf);
    s.file_view_draft = crate::composer_wiring::conversation_draft_key(s);
    s.viewer_image_view = None;
    history::opened(s, folder);
    crate::file_view_page::opened(s);
}

struct FileRead {
    target: FileTarget,
    folder: PathBuf,
    document: Result<ReadDocument, String>,
}
fn read_at(target: FileTarget, folder: PathBuf, images: Option<&rune::ImageCache>) -> FileRead {
    let document = if locust_core::image_files::is_image_path(&target.path) {
        Ok(ReadDocument::Words(String::new()))
    } else { read_document(&folder, &target, images) };
    FileRead { target, folder, document }
}

// A viewer owns its installed parsed object. Another window can read the same spelling (or
// a changed copy of that file) without replacing the first viewer's reading or selected tab.
pub(super) enum ViewerDocument {
    Pdf(crate::pdf_pages_ui::PdfViewer),
    Office(crate::office::OfficeDocument),
    Sheet(crate::sheet_view::WorkbookViewer),
}

pub(super) fn release_document(s: &mut State) {
    s.file_document = None;
    s.file_view_generation = s.file_view_generation.wrapping_add(1);
    crate::step_pictures::clear_viewer(s);
}

// A superseded worker response never installs a document. The same success road is used by the
// fixtures, including the parsed PDF fixture on hosts without PDFKit.
pub(super) enum ReadDocument {
    Words(String),
    Pdf(String, crate::pdf_pages_ui::PdfViewer),
    Office(String, crate::office::OfficeDocument),
    Sheet(String, crate::office::Workbook),
}

pub(super) fn install_read_document(s: &mut State, target: FileTarget, folder: &Path, document: Result<ReadDocument, String>) {
    let (body, owned) = match document {
        Ok(ReadDocument::Words(words)) => (Ok(words), None),
        Ok(ReadDocument::Pdf(words, pdf)) => {
            crate::pdf_pages_ui::keep_view_reading(folder, &target.path, &pdf);
            (Ok(words), Some(ViewerDocument::Pdf(pdf)))
        }
        Ok(ReadDocument::Office(words, doc)) => (Ok(words), Some(ViewerDocument::Office(doc))),
        Ok(ReadDocument::Sheet(words, book)) => (Ok(words), Some(ViewerDocument::Sheet(crate::sheet_view::WorkbookViewer::new(book)))),
        Err(why) => (Err(why), None),
    };
    install_view(s, target, body, Some(folder));
    s.file_document = owned;
}

/// UTF-8 text, or extracted PDF/office/sheet words when the path is one of those.
fn read_document(root: &Path, target: &FileTarget, images: Option<&rune::ImageCache>) -> Result<ReadDocument, String> {
    let ext = crate::file_menu::file_extension(&target.path);
    if ext == "pdf" || crate::pdf::is_pdf_path(&target.path) {
        let name = crate::file_menu::file_base_name(&target.path);
        // Write its text and page PNGs into .locust/attachments (Electron readablePdf, as pdf-pages.ts does), then show the text.
        crate::pdf::decide_pdf_pages(&target.path, &root.to_string_lossy()).map_err(str::to_owned)?;
        let (words, pages) = crate::pdf_pages_ui::read_pdf_viewer(root, &target.path, &name, images)?;
        return Ok(ReadDocument::Pdf(words, pages));
    }
    if ext == "docx" || ext == "pptx" {
        let bytes = read_office_file(root, target)?;
        let doc = crate::office::read_office(&bytes, &ext)?;
        let words = crate::office::document_words(&crate::file_menu::file_base_name(&target.path), &doc);
        return Ok(ReadDocument::Office(words, doc));
    }
    if ext == "xlsx" {
        let bytes = read_office_file(root, target)?;
        let book = crate::office::read_xlsx(&bytes)?;
        let words = format_workbook(&book);
        return Ok(ReadDocument::Sheet(words, book));
    }
    if ext == "csv" || ext == "tsv" {
        let text = read_sheet_text(root, target)?;
        // Named after the file, as Electron's host names it (`csvWorkbook(name, ...)`).
        let book = crate::office::read_csv(crate::file_menu::file_base_name(&target.path).as_str(), &text, ext == "tsv");
        let words = format_workbook(&book);
        return Ok(ReadDocument::Sheet(words, book));
    }
    read_file(root, target).map(ReadDocument::Words)
}

/// main/index.ts:7049–7066,7072–7090: Office and spreadsheet reads keep the same folder containment as text.
fn read_office_file(root: &Path, target: &FileTarget) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let path = root.join(&target.path).canonicalize().map_err(|_| locust_core::text_files::NOT_THERE)?;
    if !path.starts_with(&root) {
        return Err("This file is outside the conversation's folder.".into());
    }
    let limit = crate::office::MAX_OFFICE_FILE_BYTES;
    let size = path.metadata().map_err(|_| locust_core::text_files::NOT_THERE)?;
    if !size.is_file() {
        return Err("That is a folder, not a file.".into());
    }
    if size.len() > limit {
        return Err("That document is too large to show here.".into());
    }
    let file = std::fs::File::open(path).map_err(|_| locust_core::text_files::NOT_THERE)?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(|_| locust_core::text_files::NOT_THERE)?;
    if bytes.len() as u64 > limit {
        return Err("That document is too large to show here.".into());
    }
    Ok(bytes)
}

fn office_document_view(s: &State, path: &str, p: &Palette) -> Option<El> {
    use crate::office::DocumentKind;
    if !matches!(crate::file_menu::file_extension(path).as_str(), "docx" | "pptx") {
        return None;
    }
    let ViewerDocument::Office(document) = s.file_document.as_ref()? else { return None };
    let slides = document.kind == DocumentKind::Slides;
    Some(col().grow(1.0).min_h(0.0).w_full().scroll(ScrollSpec { stick_bottom: false })
        .child(document_reading_view(document, slides, &s.settings_panel.settings.reply_size, p)))
}

/// DocumentView.tsx. Each block is literal text, never reparsed as Markdown.
fn document_reading_view(document: &crate::office::OfficeDocument, slides: bool, reply_size: &str, p: &Palette) -> El {
    use crate::office::DocumentBlock;
    let l = crate::look::controls::Look::of(p);
    let size = type_::prose_px(reply_size);
    let leading: f32 = l.t.raw("leading-prose").parse().expect("--lc-leading-prose is a number");
    let prose = type_::prose(reply_size).lh(size * leading);
    let small_gap = l.t.px("space-2");
    // shell.css:21417–21436. The Rust reply's prose family is the existing native fallback.
    let paragraph = |words: &str| text(words.to_owned()).font(prose).color(l.c("text-primary")).wrap_anywhere();
    let note = |words: String| text(words).font(l.ty.mono.lh(l.ty.mono.size * leading)).color(l.c("text-muted")).wrap_anywhere();
    let mut body = col().key("office-document").w_full().min_w(0.0).gap(small_gap).child(note(if slides {
        "The words on each slide, in order. Pictures and layout are not shown.".into()
    } else {
        "The words in this document. Pictures and layout are not shown.".into()
    }));
    if document.blocks.is_empty() {
        body = body.child(paragraph(if slides { "This deck has no words on its slides." } else { "This document has no words in it." }));
    }
    let mut seen_h3 = false;
    for (idx, block) in document.blocks.iter().enumerate() {
        let block = match block {
            // The document supplies the heading's inherited em. shell.css:17172–17191.
            DocumentBlock::Heading { level, text: words } => {
                let level = (*level).clamp(1, 3);
                seen_h3 |= level == 1;
                let px = size * match level { 1 => 1.15, 2 => 1.05, _ => 1.0 };
                let face = rune::TextStyle { size: px, weight: 600.0, ..prose.lh(px * 1.3) };
                paragraph(words).role("heading").level(level as u32).font(face).mt(small_gap)
                    .color(l.c(if level == 3 { "text-secondary" } else { "text-primary" }))
            }
            DocumentBlock::Paragraph { text } => paragraph(text),
            DocumentBlock::Item { depth, text: words } => {
                // shell.css:21442–21446: a 12px hanging bullet, not a prefix in the copied text.
                row().w_full().min_w(0.0).items_start().pl(2.0 + *depth as f32 * 18.0)
                    .child(text("•").font(prose).color(l.c("text-muted")).w(12.0).a11y_hidden())
                    .child(paragraph(words).grow(1.0).min_w(0.0))
            }
            DocumentBlock::Slide { number, title } => {
                let space_6 = l.t.px("space-3");
                let title_size = size * 1.05;
                // shell.css:21450–21470 splits the text on a line with a rule and one common baseline.
                let mut slide = row().w_full().min_w(0.0).items_end().gap(small_gap)
                    .mt(if seen_h3 { l.t.px("space-4") } else { small_gap })
                    .pt(space_6)
                    .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
                    .border_layout()
                    .role("heading").level(3)
                    .child(note(format!("Slide {number}")).no_wrap());
                seen_h3 = true;
                if let Some(title) = title {
                    let face = rune::TextStyle { size: title_size, weight: 600.0, ..prose.lh(title_size * leading) };
                    slide = slide.child(paragraph(title).font(face).min_w(0.0).shrink());
                }
                slide
            }
            DocumentBlock::Table { rows } => document_reading_table(rows, reply_size, &l),
        };
        body = body.child(block.key(format!("office-block-{idx}")));
    }
    if document.more > 0 {
        body = body.child(note(format!("{} more parts are not shown here.", document.more)));
    }
    body
}

/// shell.css:19045–19079. Rack literal cells at the widest unwrapped text in each column.
fn document_reading_table(rows: &[Vec<String>], reply_size: &str, l: &crate::look::controls::Look) -> El {
    let font = type_::reply_table(reply_size).features("'tnum' 1");
    let header = rune::TextStyle { weight: 500.0, ..font };
    let px = l.t.px("space-3");
    let py = l.t.px("space-2");
    let mut widths = vec![0.0f32; rows.iter().map(Vec::len).max().unwrap_or(0)];
    for (index, cells) in rows.iter().enumerate() {
        let face = if index == 0 { header } else { font };
        for (col, cell) in cells.iter().enumerate() {
            widths[col] = widths[col].max(rune::text::measure(cell, &[], face, None).0 + 2.0 * px);
        }
    }
    let mut table = col().role("table").w(widths.iter().sum());
    for (index, cells) in rows.iter().enumerate() {
        let (face, ink, role) = if index == 0 {
            (header, "text-secondary", "columnheader")
        } else {
            (font, "text-primary", "cell")
        };
        let line = cells.iter().zip(&widths).fold(row().role("row"), |line, (cell, width)| {
            line.child(text(cell.clone()).w(*width).font(face).color(l.c(ink)).no_wrap().px(px).py(py).role(role))
        });
        table = table.child(line);
        if index == 0 || index + 1 < rows.len() {
            table = table.child(el().key(format!("rule-{index}")).w_full().h(1.0).fill(l.c("border-hairline")).a11y_hidden());
        }
    }
    col().w_full().min_w(0.0).mt(py).mb(py).scroll_x().child(table)
}

fn format_workbook(book: &crate::office::Workbook) -> String {
    let mut blocks = Vec::new();
    for sheet in &book.sheets {
        blocks.push(crate::office::DocumentBlock::Heading {
            level: 2,
            text: sheet.name.clone(),
        });
        let table_rows: Vec<Vec<String>> = sheet
            .rows
            .iter()
            .map(|row| row.iter().map(|c| c.text.clone()).collect())
            .collect();
        if !table_rows.is_empty() {
            blocks.push(crate::office::DocumentBlock::Table { rows: table_rows });
        }
    }
    crate::office::document_words(
        "workbook",
        &crate::office::OfficeDocument { kind: crate::office::DocumentKind::Word, blocks, more: 0 },
    )
}

/// Lost bytes belong to the runtime's voice. Code samples and inline mentions stay prose/code.
#[cfg(test)]
pub(super) fn reply(s: &State, body: &str, live: bool, p: &Palette) -> El {
    reply_with_copy(s, body, live, true, p)
}

/// A reply, with Copy under it only when `copy` (the turn's last reply, `speech_runs::last_speech`). Its status chips
/// are only drawn: this is a reply with no box to write into (a file preview).
pub(super) fn reply_with_copy(s: &State, body: &str, live: bool, copy: bool, p: &Palette) -> El {
    reply_with(s, body, live, copy, false, false, p)
}

/// A reply in a conversation's thread, which has the box: a status chip in it can be changed (StatusChip.tsx, 0.733).
/// It is the one reply with a strip of the pictures its links name (Thread.tsx:338 on Electron main, 3dd0bca, is the
/// only `AgentText` given `pictures`): a document, a file or a cloud answer drawn the same way reads none.
pub(super) fn reply_in_thread(s: &State, body: &str, live: bool, copy: bool, p: &Palette) -> El {
    reply_with(s, body, live, copy, true, true, p)
}

pub(super) fn reply_beside(s:&State,body:&str,live:bool,p:&Palette,side:&crate::beside::BesideFiles)->El{
    reply_with_at(s,body,live,false,false,false,p,Some(side))
}

/// A status in a teammate's tracker, being changed: the reply it is in, its tone now, and the row it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StatusChange {
    pub reply: u64,
    pub tone: String,
    pub item: String,
}

/// Thread.tsx:343,688 and CopyButton.tsx:44: the hidden-at-rest button is still named and in keyboard order.
pub(super) fn thread_copy_button(s: &State, body: String, p: &Palette) -> El {
    let label = copy_label(s.copy_feedback.as_ref(), &body, Instant::now());
    let l = crate::look::controls::Look::of(p);
    let button = copy_button_after_reading_label(label, body, p)
        .focusable(true).focus_ring(2.0, 1.0, l.c("focus-ring"));
    // shell.css:23083–23115, including the exception for completed Copy feedback. Group opacity does not
    // remove the control from the accessibility tree or the Tab order.
    if label == "Copied" { button } else { button.group_opacity(0.0, 1.0) }
}

/// Keep Copy under every turn's last reply (REVIEW-ui-changes-2026-11-26.md change 8).
/// Job 66 changes the newest reply's resting visibility too, not which replies can be copied.
pub(super) fn with_thread_copy(reply: El, s: &State, body: &str, scope: &str, newest: bool, p: &Palette) -> El {
    let prefix = if newest { "reply-copy" } else { "reply-copy-hover" };
    let hover = format!("copy-reply/{scope}");
    let button = thread_copy_button(s, body.into(), p).key(format!("{prefix}/{}", body_key(body)))
        .hover_group_shared(hover.clone());
    // shell.css:23070–23081: the tools start 6px left and 2px below the reply;
    // the absolutely placed holder has no height, even when Copy says "Copied".
    // The shared hover includes the button itself, which lies outside the reply's rectangle.
    reply.hover_group_shared(hover).hover_group_focus()
        .child(row().h(0.0).pin(Some(-6.0), None, None, Some(-2.0))
            .child(button.pin(Some(0.0), Some(0.0), None, None)))
}

/// A press on a status chip: where the thread has a box it opens the other statuses under that reply (a second press
/// closes them); anywhere else the chip is the plain chip it was.
pub(super) fn status_pressed(s: &mut State, url: &str, can_draft: bool, reply: u64) {
    let Some((tone, item)) = crate::markdown_prep::status_of_link(url) else { return };
    if !can_draft {
        return;
    }
    let change = StatusChange { reply, tone, item };
    s.status_change = if s.status_change.as_ref() == Some(&change) { None } else { Some(change) };
}

/// The other statuses, under the reply whose chip was pressed: picking one writes "Mark <the row> as <status>." into the
/// box for the person to send, never a change made behind the teammate's back.
fn status_menu(s: &State, change: &StatusChange, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    // .lc-statusmenu is an ordered column (shell.css:8288–8295), not a wrapping toolbar.
    let mut strip = col()
        .key("status-change")
        .role("menu")
        .label(format!("Change the status of {}", change.item))
        .gap(2.0)
        .padding(4.0)
        .radius(l.t.px("radius-control"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c("border-hairline"))
        .border_layout()
        .items_start()
        .child(text(format!("Change the status of {}", change.item)).font(type_::LABEL).color(p.muted));
    for shadow in l.t.shadows("shadow-dropdown") {
        strip = strip.box_shadow(shadow);
    }
    for (label, tone) in crate::markdown_prep::STATUS_CHOICES.iter().filter(|(_, tone)| *tone != change.tone) {
        let ask = crate::markdown_prep::status_ask(&change.item, label);
        let look = crate::markdown_prep::reply_link_look(&crate::markdown_prep::status_link(tone, &change.item), p.dark);
        let mut chip = text((*label).to_owned()).font(type_::LABEL).padding(4.0).radius(crate::look::shape::REPLY_ACTIONS_STATUS_STRIP_CORNER);
        if let Some((span, _)) = look {
            if let Some(ink) = span.color {
                chip = chip.color(ink);
            }
            if let Some(tint) = span.bg {
                chip = chip.fill(tint);
            }
        }
        let held = change.clone();
        strip = strip.child(
            row().w_full().items_start().px(4.0).py(3.0)
                .radius(l.t.px("radius-control")).hover(l.c("bg-control"))
                .child(chip)
                .key(format!("status-change-{}", tone))
                .role("menuitem")
                .label((*label).to_owned())
                .focusable(true)
                .on_press(move |s: &mut State| {
                    if s.status_change.as_ref() != Some(&held) { return; }
                    s.status_change = None;
                    // Below what is being written, never over it.
                    let gap = if s.draft.text.trim().is_empty() { "" } else { "\n\n" };
                    let end = s.draft.text.len();
                    s.draft.set_caret(end);
                    s.draft.insert(&format!("{gap}{ask}"));
                    s.draft.focused = true;
                }),
        );
    }
    crate::window_glass::frosted_surface(s, p.dark, strip)
}

fn reply_with(s:&State,body:&str,live:bool,copy:bool,can_draft:bool,pictures:bool,p:&Palette)->El{
    reply_with_at(s,body,live,copy,can_draft,pictures,p,None)
}
fn reply_with_at(s: &State, body: &str, live: bool, copy: bool, can_draft: bool, pictures: bool, p: &Palette, side:Option<&crate::beside::BesideFiles>) -> El {
    let mut out = col().w_full().gap(8.0);
    let mut start = 0;
    let mut offset = 0;
    let mut code_offset = 0;
    let mut fence: Option<(char, usize)> = None;
    for line in body.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        let trimmed = bare.trim_start_matches(' ');
        let indent = bare.len() - trimmed.len();
        let marker = trimmed.chars().next().unwrap_or(' ');
        let count = trimmed.chars().take_while(|c| *c == marker).count();
        if indent <= 3 && (marker == '`' || marker == '~') && count >= 3 {
            match fence {
                Some((kind, size)) if kind == marker && count >= size
                    && trimmed[count..].trim().is_empty() => fence = None,
                None => fence = Some((marker, count)),
                _ => {}
            }
        } else if fence.is_none() && let Some(bytes) = bare
            .strip_prefix("<truncated ").and_then(|t| t.strip_suffix(" bytes>"))
            .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            if start < offset {
                out = out.child(reply_markdown_at(s, &body[start..offset], live, false, can_draft, pictures, p, &mut code_offset, true, side));
            }
            // ThreadItems.tsx:577–578 and shell.css:10429–10436 at 3f8b2e0b2.
            // The surrounding reply stack already supplies the eight-point gap.
            let l = crate::look::controls::Look::of(p);
            let px = l.t.px("text-mono-label");
            let font = rune::TextStyle { weight: 400.0, ..l.ty.label }
                .lh(px * type_::LEADING).tracking(0.02 * px);
            out = out.child(col().key(format!("runtime-gap-{offset}")).w_full()
                .child(el().key(format!("runtime-gap-rule-{offset}"))
                    .pin(Some(0.0), Some(0.0), None, Some(0.0))
                    .w(2.0).fill(l.c("border-control")).a11y_hidden())
                .child(col().w_full().pl(10.0).pr(8.0).py(6.0)
                    .child(text(format!("{bytes} bytes the runtime did not keep"))
                        .role("note").font(font).color(l.c("text-muted")).w_full().wrap())));
            start = offset + line.len();
        }
        offset += line.len();
    }
    if start == 0 {
        return reply_markdown_at(s,body,live,copy,can_draft,pictures,p,&mut 0,false,side);
    }
    if start < body.len() {
        out = out.child(reply_markdown_at(s, &body[start..], live, false, can_draft, pictures, p, &mut code_offset, false, side));
    }
    // A reply with a gap in it still copies whole, once.
    if copy {
        out = out.child(row().justify_end().child(copy_button(s.copy_feedback.as_ref(), body.into(), p)));
    }
    out
}

#[cfg(test)]
pub(super) fn reply_markdown_for_tests(s: &State, body: &str, p: &Palette) -> El {
    reply_markdown(s, body, false, true, true, true, p)
}

/// The reply as it is drawn while it is still arriving.
#[cfg(test)]
pub(super) fn live_reply_markdown_for_tests(s: &State, body: &str, p: &Palette) -> El {
    reply_markdown(s, body, true, true, true, true, p)
}

/// A displayed equation keeps its glyph dimensions, even when it is much
/// wider than the reply. MathTex.tsx:31–33; shell.css:22392–22398:
/// the equation scrolls within its own line, not the conversation.
pub(super) fn math_image_size(px: [u32; 2], max_w: f32) -> Option<(f32, f32)> {
    let [pw, ph] = px;
    if pw == 0 || ph == 0 { return None; }
    let mut w = pw as f32 / 2.0;
    let mut h = ph as f32 / 2.0;
    // Inline mathematics is still a word in a wrapping paragraph.
    if w > max_w {
        h *= max_w / w;
        w = max_w;
    }
    Some((w, h))
}

fn math_image_el(image: &rune::Image, alt: &str, scale: f32) -> Option<El> {
    let (w, h) = math_image_size(image.size()?, f32::INFINITY)?;
    Some(col().w_full().min_w(0.0).scroll_x().child(
        el().role("image").label(if alt.is_empty() { "Math" } else { alt })
            .size(w * scale, h * scale).pixels(image.pixels()),
    ))
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum InlinePiece {
    Text(String),
    Math {
        alt: String,
        src: String,
        /// None for a displayed formula standing in the paragraph: it has no line of words to sit on.
        baseline: Option<f32>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum ReplySegment {
    Markdown(String),
    InlineMathPara { pieces: Vec<InlinePiece> },
}

fn is_block_starter(line: &str) -> bool {
    let t = line.trim_start();
    if t.is_empty() {
        return true;
    }
    if t.starts_with('#')
        || t.starts_with('>')
        || t.starts_with('|')
        || t.starts_with("```")
        || t.starts_with("~~~")
    {
        return true;
    }
    if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
        return true;
    }
    if matches!(t, "---" | "***" | "___")
        || (t.len() >= 3 && (t.bytes().all(|b| b == b'-') || t.bytes().all(|b| b == b'*') || t.bytes().all(|b| b == b'_')))
    {
        return true;
    }
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0
        && digits <= 9
        && t[digits..].starts_with(['.', ')'])
        && t[digits + 1..].starts_with([' ', '\t'])
    {
        return true;
    }
    false
}

/// Whether a block starter also starts its block straight after a line of prose. A numbered list there must begin at 1
/// (CommonMark), and a sentence may break before `2. `, `#5` or `|x|`.
fn interrupts_prose(line: &str) -> bool {
    let t = line.trim();
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 {
        return &t[..digits] == "1";
    }
    if t.starts_with('#') {
        return t.trim_start_matches('#').starts_with([' ', '\t']);
    }
    !t.starts_with('|') || (t.len() > 1 && t.ends_with('|'))
}

/// Parse a paragraph into prose and inline-math pieces when it contains at least one inline
/// `![alt](locust-math:...)` listed in `inline_math`.
fn parse_inline_math_pieces(
    para: &str,
    inline_math: &std::collections::HashMap<String, f32>,
) -> Option<Vec<InlinePiece>> {
    let marker = format!("]({}", crate::math_tex::MATH_SRC_PREFIX);
    let mut pieces = Vec::new();
    let mut pos = 0usize;
    let mut has_math = false;
    while let Some(rel_mid) = para[pos..].find(&marker) {
        let mid = pos + rel_mid;
        let src_start = mid + 2;
        // The formula's own `![` is the last one before it. An earlier one is the person's words, as in `vec![0; n]`.
        let Some(rel_open) = para[pos..mid].rfind("![") else {
            break;
        };
        let Some(rel_close) = para[src_start..].find(')') else {
            break;
        };
        let open = pos + rel_open;
        let close = src_start + rel_close;
        let src = &para[src_start..close];
        if open > pos {
            pieces.push(InlinePiece::Text(para[pos..open].replace('\n', " ")));
        }
        let baseline = inline_math.get(src).copied();
        has_math |= baseline.is_some();
        pieces.push(InlinePiece::Math {
            alt: para[open + 2..mid].to_owned(),
            src: src.to_owned(),
            baseline,
        });
        pos = close + 1;
    }
    if !has_math {
        return None;
    }
    if pos < para.len() {
        pieces.push(InlinePiece::Text(para[pos..].replace('\n', " ")));
    }
    Some(pieces)
}

/// Split prepared Markdown into plain Markdown chunks and paragraphs containing inline math so
/// inline formulas draw inside their sentence instead of breaking it into blocks.
pub(super) fn split_inline_math_segments(
    markdown: &str,
    inline_math: &std::collections::HashMap<String, f32>,
) -> Vec<ReplySegment> {
    if inline_math.is_empty() {
        return vec![ReplySegment::Markdown(markdown.to_owned())];
    }
    let mut segments = Vec::new();
    let mut md_buf = String::new();
    let mut para_buf = String::new();
    let mut fence: Option<(u8, usize)> = None;

    let flush_md = |segments: &mut Vec<ReplySegment>, md_buf: &mut String| {
        if !md_buf.trim().is_empty() {
            segments.push(ReplySegment::Markdown(std::mem::take(md_buf)));
        } else {
            md_buf.clear();
        }
    };
    let flush_para = |segments: &mut Vec<ReplySegment>,
                      md_buf: &mut String,
                      para_buf: &mut String| {
        if para_buf.is_empty() {
            return;
        }
        let para = std::mem::take(para_buf);
        if let Some(pieces) = parse_inline_math_pieces(para.trim_end_matches(['\r', '\n']), inline_math) {
            flush_md(segments, md_buf);
            segments.push(ReplySegment::InlineMathPara { pieces });
        } else {
            md_buf.push_str(&para);
        }
    };

    for line in markdown.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let lead = trimmed.trim_start();
        if let Some((mark, n)) = fence {
            md_buf.push_str(line);
            let run = lead.bytes().take_while(|&b| b == mark).count();
            if run >= n && lead[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if lead.starts_with("```") || lead.starts_with("~~~") {
            let mark = lead.as_bytes()[0];
            let run = lead.bytes().take_while(|&b| b == mark).count();
            flush_para(&mut segments, &mut md_buf, &mut para_buf);
            fence = Some((mark, run));
            md_buf.push_str(line);
            continue;
        }
        if trimmed.trim().is_empty() {
            flush_para(&mut segments, &mut md_buf, &mut para_buf);
            md_buf.push_str(line);
            continue;
        }
        let standalone_display_math = lead.starts_with("![")
            && lead.ends_with(')')
            && lead.contains(crate::math_tex::MATH_SRC_PREFIX)
            && parse_inline_math_pieces(lead, inline_math).is_none();
        let starts_a_block = is_block_starter(trimmed) && (para_buf.is_empty() || interrupts_prose(trimmed));
        if standalone_display_math || starts_a_block {
            flush_para(&mut segments, &mut md_buf, &mut para_buf);
            md_buf.push_str(line);
            continue;
        }
        para_buf.push_str(line);
    }
    flush_para(&mut segments, &mut md_buf, &mut para_buf);
    flush_md(&mut segments, &mut md_buf);
    segments
}

/// Resolved single-line height and baseline (in points from box top) for `font`, the paragraph's.
pub(super) fn body_text_metrics(font: rune::TextStyle) -> (f32, f32) {
    let (_, h) = rune::text::measure("H", &[], font, None);
    let lh = if h > 0.0 { h } else { font.line_px() };
    let base = rune::text::ink("H", font)
        .map(|i| i.bounds[1] + i.bounds[3])
        .unwrap_or(lh * 0.78);
    (lh, base)
}

/// The spans of a paragraph set in `font` beside inline maths, as `markdown_style` draws the same Markdown: inline code
/// is its `.lc-code--inline` span (shell.css:1858 and :16422), its border `inline_code_rings`.
pub(super) fn inline_markdown_spans(
    inl: &rune_kit::markdown::Inline,
    p: &Palette,
    font: rune::TextStyle,
) -> Vec<rune::Span> {
    let style = reply_ink(p);
    let mut spans = Vec::new();
    for &(a, b, st) in &inl.spans {
        let mut sp = rune::Span::new(a, b);
        match st {
            rune_kit::markdown::Style::Strong => sp.weight = Some(600.0),
            rune_kit::markdown::Style::Em => sp = style.emphasis_span_drawn(a, b),
            rune_kit::markdown::Style::Code => sp = style.inline_code_span_drawn(a, b, font.size),
            // The spaces either side of the code, as wide as its chip's room, as rune-kit sizes them.
            rune_kit::markdown::Style::CodePad => {
                let pad = &inl.text[a..b];
                let wide = rune::text::measure(pad, &[], font, None).0;
                if wide <= 0.0 {
                    continue;
                }
                sp.size = Some(font.size * type_::INLINE_CODE_PAD / wide);
            }
            rune_kit::markdown::Style::Link => {
                let url = inl
                    .links
                    .iter()
                    .find(|l| (l.0, l.1) == (a, b))
                    .map(|l| l.2.as_str());
                if let Some(own) = url.and_then(|u| file_label(u, font.size, p.code)
                    .or_else(|| crate::markdown_prep::reply_link_look(u, p.dark).map(|(span, _)| span)))
                {
                    sp = rune::Span {
                        start: a as u32,
                        end: b as u32,
                        ..own
                    };
                } else {
                    let (ink, line) = crate::reply_link_ink(p);
                    sp.color = Some(ink);
                    sp.underline = Some(line);
                }
            }
            rune_kit::markdown::Style::LinkNote => sp = style.link_note_drawn(a, b, font.size),
            rune_kit::markdown::Style::LinkStatus => sp = sp.size(font.size * 0.82).weight(500.0),
            rune_kit::markdown::Style::Strike => continue,
        }
        spans.push(sp);
    }
    spans
}

/// Inline code's border in a paragraph beside inline maths, as `markdown_style` rings its chips (shell.css:1862
/// `border: 1px solid var(--lc-border-hairline)`), by byte range of `inl.text`.
pub(super) fn inline_code_rings(inl: &rune_kit::markdown::Inline, p: &Palette) -> Vec<(usize, usize, rune::Color, f32)> {
    let Some((ring, width)) = markdown_style(p).inline_code_ring_drawn() else { return Vec::new() };
    inl.spans
        .iter()
        .filter(|s| matches!(s.2, rune_kit::markdown::Style::Code))
        .map(|&(a, b, _)| (a, b, ring, width))
        .collect()
}

/// Byte ranges of strikethrough runs in `inl`, matching `rune_kit::markdown::Renderer::select_inline`.
pub(super) fn inline_strike_ranges(inl: &rune_kit::markdown::Inline) -> Vec<(usize, usize)> {
    inl.spans
        .iter()
        .filter_map(|&(a, b, st)| match st {
            rune_kit::markdown::Style::Strike => Some((a, b)),
            _ => None,
        })
        .collect()
}

/// StatusChip.tsx:17–26: the change action explains whose status it changes; a plain chip
/// outside a conversation has no such invitation.
fn status_help(url: &str, can_draft: bool) -> Option<String> {
    if !can_draft {
        return None;
    }
    let (_, item) = crate::markdown_prep::status_of_link(url)?;
    Some(format!("Change the status of {item}"))
}

#[derive(Clone)]
pub(super) struct ReplyLinkRefusal {
    scope: Option<String>,
    reply: u64,
    url: String,
    why: String,
}

fn reply_link_scope(s: &State, side: Option<&crate::beside::BesideFiles>) -> Option<String> {
    side.map(|side| side.key_prefix()).or_else(|| crate::conversation_draft_key(s))
}

fn handle_scoped_reply_link(s:&mut State,url:&str,can_draft:bool,chip_reply:u64,tx:&mut Tx,side:Option<&crate::beside::BesideFiles>){
    if let Some(side)=side {
        if !side.active(s){return;}
        if let Some(target)=file_target(url){
            // RoomScreen.tsx:1308–1315 passes no onOpenFile, and
            // ThreadItems.tsx:76–82 refuses a non-web address in place.
            if side.is_room() {
                s.reply_link_refusal=Some(ReplyLinkRefusal{scope:reply_link_scope(s,Some(side)),reply:chip_reply,
                    url:url.into(),why:locust_core::published_links::NOT_OPENED.into()});
            }else {side.open(s,target);}
            return;
        }
        // Beside has no status editing or arbitrary-scheme action. Preserve its
        // original web-only road, even when a URL happens to look like a mark.
        if !locust_core::published_links::is_web_link(url){return;}
    }
    if side.is_some() || (crate::markdown_prep::status_of_link(url).is_none() && !crate::markdown_prep::is_own_mark(url) && file_target(url).is_none()) {
        let scope = reply_link_scope(s, side);
        crate::published_cards::open_web_link(s,url);
        // ThreadItems.tsx:71–99: the web call's refusal belongs beside the link
        // that was pressed, not to PublishedCards or the next reply.
        if s.reply_link_refusal.as_ref().is_some_and(|old| old.scope==scope && old.reply==chip_reply && old.url==url) {
            s.reply_link_refusal=None;
        }
        if let Some((address,why))=&s.link_refusal {
            if address==url {
                s.reply_link_refusal=Some(ReplyLinkRefusal{scope,reply:chip_reply,url:address.clone(),why:why.clone()});
            }
        }
    } else if side.is_none() {handle_reply_link(s,url,can_draft,chip_reply,tx);}
}

fn handle_reply_link(s: &mut State, url: &str, can_draft: bool, chip_reply: u64, tx: &mut Tx) {
    if crate::markdown_prep::status_of_link(url).is_some() {
        status_pressed(s, url, can_draft, chip_reply);
        if can_draft && s.status_change.is_some() {
            tx.scroll_into_view_in("messages", "status-change");
        }
    } else if crate::markdown_prep::is_own_mark(url) {
        // A status chip or a colour swatch: drawn, never opened.
    } else if let Some(target) = file_target(url) {
        open_file(s, target);
    } else {
        // A web address opens in the person's browser; any other scheme is refused, and says so.
        crate::published_cards::open_web_link(s, url);
    }
}

/// A reply link under the pointer: its ink kept, the underline drawn full (shell.css:16497 `.lc-link:hover`).
pub(super) fn reply_link_hover(p: &Palette) -> rune::LinkPaint {
    let ink = crate::reply_link_ink(p).0;
    rune::LinkPaint::new().color(ink).underline(ink)
}

// Electron's local labels are words, not primary links (ThreadItems.tsx:306–312).
// shell.css:16356–16362 uses secondary mono at 0.92 of the surrounding text, without a rule.
const FILE_LABEL_EM: f32 = 0.92;
/// The language's icon before a file name, and the room after it (`Palette::for_client`).
const FILE_ICON: f32 = 14.0;
const FILE_ICON_GAP: f32 = 4.0;

fn file_label_path(url: &str) -> Option<&str> {
    url.strip_prefix("file://").filter(|path| path.starts_with('/'))
}

/// The language's drawing for a file named in a reply, its size and the room after it.
pub(super) fn file_label_icon(url: &str, dark: bool) -> Option<(rune::Pixels, f32, f32)> {
    let name = file_label_path(url)?;
    let name = file_target(name).map_or_else(|| name.to_owned(), |target| target.path);
    super::file_icons::before_name(&name, dark).map(|pixels| (pixels, FILE_ICON, FILE_ICON_GAP))
}

pub(super) fn file_label(url: &str, base: f32, ink: Color) -> Option<rune::Span> {
    file_label_path(url)?;
    Some(rune::Span::new(0, 0).mono().size(base * FILE_LABEL_EM).color(ink))
}

fn file_label_menu(s: &mut State, owner: Option<&inline_file_menu::Owner>, id: &str, at: rune::PointerPress) {
    if let Some(path) = file_label_path(id) {
        // Editor/reveal offers still go through the same location and draft checks as inline code.
        if let Some(id) = inline_file_menu::span_id(path.split('#').next().unwrap_or(path)) {
            inline_file_menu::open(s, owner, &id, at);
        }
    } else {
        inline_file_menu::open(s, owner, id, at);
    }
}

fn wire_inline_links(
    mut item: El,
    links: &[(usize, usize, String)],
    p: &Palette,
    can_draft: bool,
    chip_reply: u64,
    owner: Option<&inline_file_menu::Owner>,
    side:Option<&crate::beside::BesideFiles>,
) -> El {
    // Hover keeps the ink and draws the underline full (shell.css:16497 `.lc-link:hover`).
    let default_hover = reply_link_hover(p);
    let mut has_file_label = false;
    for (a, b, url) in links {
        if let Some(path) = file_label_path(url) {
            let id = inline_file_menu::span_id(path.split('#').next().unwrap_or(path)).unwrap_or_else(|| url.clone());
            item = item.secondary_text_span_with_help(*a..*b, id, url.clone());
            has_file_label = true;
            continue;
        }
        let hover = crate::markdown_prep::reply_link_look(url, p.dark)
            .map_or(default_hover, |(_, h)| h);
        let mut link = rune::Link::new(*a..*b, url.clone()).hover(hover);
        if let Some(help) = crate::markdown_prep::link_host(url) {
            link = link.help(help);
        }
        item = item.link(link);
    }
    let side=side.cloned();
    item = item.on_link(move |s: &mut State, url, tx| handle_scoped_reply_link(s,url,can_draft,chip_reply,tx,side.as_ref()));
    if has_file_label {
        let owner = owner.cloned();
        item = item.on_link_secondary(move |s: &mut State, id, at, _| inline_file_menu::open(s, owner.as_ref(), id, at));
    }
    item
}

/// The completed Changes walkthrough is inline prose, not a Markdown document
/// (ChangesPanel.tsx:230,268–272; ThreadItems.tsx:251–257,279–342).
pub(super) fn walkthrough_prose(words: &str, p: &Palette, font: rune::TextStyle, ink: Color) -> El {
    // Walkthrough's reader collects each field as one line (walkthrough.rs).
    // A leading joiner keeps "1. ..." and "# ..." from becoming blocks; remove
    // it again before drawing and before giving Rune the byte ranges.
    const PREFIX: &str = "\u{2060}";
    let marked = format!("{PREFIX}{words}");
    let mut inline = match rune_kit::markdown::parse(&marked).into_iter().next() {
        Some(rune_kit::markdown::Block::Para(inline)) if inline.text.starts_with(PREFIX) => inline,
        _ => return text(words).font(font).color(ink).pretty_lines(),
    };
    inline.text.drain(..PREFIX.len());
    for (a, b, _) in &mut inline.spans {
        *a = a.saturating_sub(PREFIX.len());
        *b = b.saturating_sub(PREFIX.len());
    }
    for (a, b, _) in &mut inline.links {
        *a = a.saturating_sub(PREFIX.len());
        *b = b.saturating_sub(PREFIX.len());
    }
    rune_kit::markdown::add_link_notes(&mut inline, crate::markdown_prep::link_host_note);
    let mut spans = inline_markdown_spans(&inline, p, font);
    // ThreadItems.tsx:307–312: a non-web target is a label with a title,
    // never a clickable address. Keep the user's chosen reply-link ink.
    for (a, b, url) in &inline.links {
        if !locust_core::published_links::is_web_link(url) {
            if let Some(span) = spans.iter_mut().find(|span| span.start == *a as u32 && span.end == *b as u32) {
                *span = rune::Span::new(*a, *b).mono().size(font.size * FILE_LABEL_EM).color(p.code);
            }
        }
    }
    let rings = inline_code_rings(&inline, p);
    let strikes = inline_strike_ranges(&inline);
    let mut line = rune::rich(inline.text, spans).font(font).color(ink)
        .pretty_lines().span_rings(rings);
    for (a, b) in strikes {
        line = line.strike(a, b, None);
    }
    for (a, b, url) in inline.links {
        if locust_core::published_links::is_web_link(&url) {
            let mut link = rune::Link::new(a..b, url.clone()).hover(reply_link_hover(p));
            if let Some(host) = crate::markdown_prep::link_host(&url) {
                link = link.help(host);
            }
            line = line.link(link);
        } else {
            line = line.secondary_text_span_with_help(a..b, url.clone(), url);
        }
    }
    line.on_link(|s: &mut State, url, _| crate::published_cards::open_web_link(s, url))
}

fn prose_flex_items(
    raw: &str,
    p: &Palette,
    font: rune::TextStyle,
    space_w: f32,
    trail_space: bool,
    can_draft: bool,
    chip_reply: u64,
    file_menu_owner: Option<&inline_file_menu::Owner>,
    link_status: &rune_kit::markdown::LinkStatus,
    side:Option<&crate::beside::BesideFiles>,
) -> Vec<El> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let parsed = rune_kit::markdown::parse(trimmed);
    let inl = parsed.into_iter().find_map(|b| match b {
        rune_kit::markdown::Block::Para(i) => Some(i),
        _ => None,
    });
    let (plain, spans, strikes, links, rings, file_spans, statuses) = match inl {
        Some(mut i) => {
            rune_kit::markdown::add_link_notes(&mut i, crate::markdown_prep::link_host_note);
            rune_kit::markdown::add_link_statuses(&mut i,link_status);
            let statuses:Vec<_>=i.spans.iter().filter_map(|(a,b,kind)| {
                if !matches!(kind,rune_kit::markdown::Style::LinkStatus){return None}
                let (_,_,url)=i.links.iter().find(|l|l.1==*a)?;
                let (_,said,style)=link_status(url,font.size)?;
                Some((*a,*b,said,style))
            }).collect();
            let sp = inline_markdown_spans(&i, p, font);
            let st = inline_strike_ranges(&i);
            let rg = inline_code_rings(&i, p);
            let files = inline_file_menu::spans(&i);
            (i.text, sp, st, i.links, rg, files, statuses)
        }
        None => (trimmed.to_owned(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()),
    };
    if plain.is_empty() {
        return Vec::new();
    }
    // Keep short phrases intact so tests and selection see contiguous text, while splitting long
    // runs into words so wrapping flows smoothly around inline equations.
    if plain.chars().count() <= 40 {
        let total = plain.len();
        let mut item = rune::rich(plain, spans)
            .font(font)
            .color(p.text)
            .exact_lines()
            .span_rings(rings);
        for (a, b) in strikes {
            item = item.strike(a, b, None);
        }
        if !links.is_empty() {
            item = wire_inline_links(item, &links, p, can_draft, chip_reply, file_menu_owner,side);
        }
        item = inline_file_menu::wire(item, &file_spans, 0..total, file_menu_owner);
        for (i,(a,b,said,style)) in statuses.iter().enumerate(){
            item=item.inline_status(*a..*b,format!("link-status-{i}"),said.clone(),*style);
        }
        if trail_space {
            item = item.mr(space_w);
        }
        return vec![item];
    }
    let mut words = Vec::new();
    let mut idx = 0usize;
    let bytes = plain.as_bytes();
    while idx < bytes.len() {
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        let start = idx;
        while idx < bytes.len() && (!bytes[idx].is_ascii_whitespace() || statuses.iter().any(|(a,b,_,_)|*a<=idx&&idx<*b)) {
            idx += 1;
        }
        if start < idx {
            words.push((start, idx));
        }
    }
    let count = words.len();
    words
        .into_iter()
        .enumerate()
        .map(|(k, (start, end))| {
            let word = plain[start..end].to_owned();
            let word_spans: Vec<rune::Span> = spans
                .iter()
                .filter_map(|sp| {
                    let a = (sp.start as usize).max(start);
                    let b = (sp.end as usize).min(end);
                    (a < b).then(|| {
                        let mut s = sp.clone();
                        s.start = (a - start) as u32;
                        s.end = (b - start) as u32;
                        s
                    })
                })
                .collect();
            let mut item = rune::rich(word, word_spans)
                .font(font)
                .color(p.text)
                .exact_lines();
            for &(ra, rb, c, w) in &rings {
                let (a, b) = (ra.max(start), rb.min(end));
                if a < b {
                    item = item.span_ring(a - start, b - start, c, w);
                }
            }
            for &(sa, sb) in &strikes {
                let a = sa.max(start);
                let b = sb.min(end);
                if a < b {
                    item = item.strike(a - start, b - start, None);
                }
            }
            let word_links: Vec<(usize, usize, String)> = links
                .iter()
                .filter_map(|(la, lb, url)| {
                    let a = (*la).max(start);
                    let b = (*lb).min(end);
                    (a < b).then(|| (a - start, b - start, url.clone()))
                })
                .collect();
            if !word_links.is_empty() {
                item = wire_inline_links(item, &word_links, p, can_draft, chip_reply, file_menu_owner,side);
            }
            item = inline_file_menu::wire(item, &file_spans, start..end, file_menu_owner);
            for (i,(a,b,said,style)) in statuses.iter().enumerate(){
                if start<=*a && *b<=end {
                    item=item.inline_status(a-start..b-start,format!("link-status-{i}"),said.clone(),*style);
                }
            }
            if k + 1 < count || trail_space {
                item = item.mr(space_w);
            }
            item
        })
        .collect()
}

/// A paragraph with inline maths, its words in `font`: the reply's paragraph type (`reply_style`'s body font), as
/// Electron sets the same `p` (`.lc-agentline p`) whether or not it holds maths.
fn render_inline_math_para(
    pieces: &[InlinePiece],
    math_pngs: &std::collections::HashMap<String, std::sync::Arc<[u8]>>,
    image_cache: Option<&std::sync::Arc<rune::ImageCache>>,
    p: &Palette,
    font: rune::TextStyle,
    can_draft: bool,
    chip_reply: u64,
    file_menu_owner: Option<&inline_file_menu::Owner>,
    link_status: &rune_kit::markdown::LinkStatus,
    side:Option<&crate::beside::BesideFiles>,
) -> El {
    let space_w = (rune::text::measure("x x", &[], font, None).0
        - rune::text::measure("xx", &[], font, None).0)
    .max(3.0);
    let (lh, text_base) = body_text_metrics(font);
    // shell.css:22400–22402 uses em units for the equation in the
    // paragraph. Preserve the standard-size raster and scale its actual
    // box and baseline with the paragraph's reading size.
    let math_scale = font.size / type_::prose_px("standard");
    let mut items: Vec<El> = Vec::new();
    let mut i = 0usize;
    let mut pending_prefix: Option<String> = None;
    let mut consumed_prefix_of_next: usize = 0;

    while i < pieces.len() {
        match &pieces[i] {
            InlinePiece::Text(full) => {
                let slice = &full[consumed_prefix_of_next..];
                consumed_prefix_of_next = 0;
                let next_is_math = matches!(pieces.get(i + 1), Some(InlinePiece::Math { .. }));
                if next_is_math && !slice.is_empty() && !slice.ends_with(char::is_whitespace) {
                    if let Some(ws) = slice.rfind(char::is_whitespace) {
                        let body = &slice[..ws];
                        let attach = &slice[ws..].trim_start();
                        items.extend(prose_flex_items(body, p, font, space_w, true, can_draft, chip_reply, file_menu_owner, link_status,side));
                        pending_prefix = Some((*attach).to_owned());
                    } else {
                        pending_prefix = Some(slice.to_owned());
                    }
                } else {
                    let trail = slice.ends_with(char::is_whitespace) || next_is_math;
                    items.extend(prose_flex_items(slice, p, font, space_w, trail, can_draft, chip_reply, file_menu_owner, link_status,side));
                }
            }
            InlinePiece::Math { alt, src, baseline } => {
                let mut suffix: Option<String> = None;
                let mut after_space = false;
                if let Some(InlinePiece::Text(next_text)) = pieces.get(i + 1) {
                    if !next_text.is_empty() && !next_text.starts_with(char::is_whitespace) {
                        let end = next_text.find(char::is_whitespace).unwrap_or(next_text.len());
                        suffix = Some(next_text[..end].to_owned());
                        consumed_prefix_of_next = end;
                        after_space = end < next_text.len();
                    } else {
                        after_space = !next_text.trim().is_empty();
                    }
                } else if i + 1 < pieces.len() {
                    after_space = true;
                }
                let img_el = math_pngs
                    .get(src)
                    .and_then(|bytes| {
                        let cache = image_cache?;
                        let image = cache.load(bytes.clone());
                        let _ = image.wait();
                        let px = image.size()?;
                        let (w, h) = math_image_size(px, super::thread_view::THREAD_MAX / math_scale)?;
                        let (w,h) = (w * math_scale, h * math_scale);
                        let scale_y = h / (px[1] as f32 / 2.0);
                        let d: f32 = baseline.map_or(0.0, |baseline| {
                            let base = baseline * scale_y;
                            (2.0_f32 * ((text_base - lh * 0.5) - (base - h * 0.5))).clamp(-12.0, 12.0)
                        });
                        let raw_img = el()
                            .role("image")
                            .label(if alt.is_empty() { "Math" } else { alt.as_str() })
                            .size(w, h)
                            .pixels(image.pixels());
                        Some(if d > 0.5 {
                            el().pt(d).child(raw_img)
                        } else if d < -0.5 {
                            el().pb(-d).child(raw_img)
                        } else {
                            raw_img
                        })
                    })
                    .unwrap_or_else(|| {
                        text(crate::math_tex::fallback_tex(alt, false))
                            .font(font)
                            .color(p.text)
                            .exact_lines()
                    });
                let mut unit = row().items_center();
                if let Some(pre) = pending_prefix.take() {
                    unit = unit.children(prose_flex_items(&pre, p, font, space_w, false, can_draft, chip_reply, file_menu_owner, link_status,side));
                }
                unit = unit.child(img_el);
                if let Some(suf) = suffix {
                    unit = unit.children(prose_flex_items(&suf, p, font, space_w, false, can_draft, chip_reply, file_menu_owner, link_status,side));
                }
                if after_space {
                    unit = unit.mr(space_w);
                }
                items.push(unit);
            }
        }
        i += 1;
    }
    row().w_full().flex_wrap().items_center().children(items)
}

/// A live reply without the table header still arriving at its end (settledText.ts: "holds a header row back until the
/// rule under it has arrived"). rune-kit draws a `|` line of two cells as a table's head at once, so a line that turns
/// out to be prose would redraw from a table into a paragraph; held, it is drawn once its rule begins, as the table it
/// is. Only a header with nothing under it yet is held: not a row under another `|` line, nor a line inside a fence.
fn without_bare_header(body: &str) -> &str {
    let lines = body.strip_suffix('\n').unwrap_or(body);
    let at = lines.rfind('\n').map_or(0, |i| i + 1);
    let last = &lines[at..];
    let piped = |line: &str| line.trim_start().starts_with('|');
    let rule = |line: &str| line.trim().chars().all(|c| "|:- ".contains(c));
    if !piped(last) || rule(last) {
        return body;
    }
    let above = &lines[..at.saturating_sub(1)];
    let above_line = above.rsplit('\n').next().unwrap_or("");
    let in_fence = above.lines().filter(|l| l.trim_start().starts_with("```")).count() % 2 == 1;
    if (at > 0 && piped(above_line)) || in_fence { body } else { &body[..at] }
}

// A reply's emphasis slants, in the reply face's own italic. Electron keeps it upright at 500 because its reply face,
// Anthropic Sans, ships there without one (shell.css:1476-1509, tokens.css:84-89, 489). Ours is Figtree, which has one.
/// A reply's Markdown in the thread's own type (Electron's `.lc-agentline` rules, shell.css; rows 26 and 39 of the 28
/// Nov look): the app's Markdown colours (`markdown_style`), with
/// - paragraphs and list items at `--lc-text-prose` on a 1.7 line (`.lc-agentline p`), by the person's reply size;
/// - headings at `REPLY_TITLE_EMS` of the words, at 600 on a 1.3 line, all in the reply's own ink;
/// - fenced code in mono 11.5 on a 1.6 line, 12 by 10 inside its frame (`.lc-code`), inline code 0.92em of its words
///   (`.lc-code--inline`, set in `markdown_style`);
/// - lists two of the reply's ems in, their markers in the words' own ink and face half an em before them, 4 between
///   items (Claude's: 2.5em, .5em and 4), so a two-figure number still stands inside the column;
/// - quotes behind a 2-point hairline rule, 6 before their words, in the secondary colour (`.lc-quote`);
/// - list words and marker lines use the chosen paragraph line, and headings scale with it.
/// - blocks spaced as `REPLY_FLOW` says.
pub(super) fn reply_style(p: &Palette, reply_size: &str) -> MarkdownStyle {
    let t = crate::look::tokens(p.dark);
    let [bullet, lift] = type_::reply_bullet(reply_size);
    let size = type_::prose_px(reply_size);
    reply_ink(p)
        .body_font(type_::prose(reply_size))
        // Colin, 23 Dec: long cells wrap, as Claude and ChatGPT draw them; Electron keeps each on one line (shell.css:19070).
        .table_unwrapped()
        .table_wraps(true)
        .table_font(type_::reply_table(reply_size))
        .table_cell_padding(6.0, 4.0)
        .table_header_weight(500.0)
        .table_header_text(p.secondary)
        .table_rules(p.hairline)
        .table_tabular_figures(true)
        .heading_font(1, type_::reply_heading(reply_size, type_::REPLY_TITLE_EMS[0]))
        .heading_font(2, type_::reply_heading(reply_size, type_::REPLY_TITLE_EMS[1]))
        .heading_font(3, type_::reply_heading(reply_size, type_::REPLY_TITLE_EMS[2]))
        .code_block_font(type_::REPLY_CODE)
        .code_block(
            color(if p.dark { "#16191a" } else { "#f7f7f4" }),
            // `.lc-code { border: 1px solid var(--lc-border-card) }` (shell.css:16268).
            if p.glass {
                crate::look::controls::Look::of(p).c("border-card")
            } else if p.dark {
                Color::WHITE.alpha(0.07)
            } else {
                p.text.alpha(0.09)
            },
        )
        .code_block_text(p.secondary)
        .wide_fade(0.0)
        .code_card(rune_kit::markdown::CodeCard {
            radius: crate::look::shape::REPLY_ACTIONS_REPLY_STYLE_OVERLAY,
            stroke: 1.0,
            badge_font: type_::REPLY_CODE_BADGE,
            badge_text: p.muted,
            // `.lc-code__lang { background: var(--lc-bg-raised-2) }` (shell.css:16284-16292), a wash in Liquid glass.
            badge_fill: crate::look::controls::Look::of(p).c("bg-raised-2"),
            badge_border: p.hairline,
        })
        // `.lc-code`'s 10 by 12 plus its 1px border: Rune measures the padding from the card's outer edge, CSS inside the border.
        .code_block_padding(13.0, 11.0)
        .list(size * 2.0, 4.0)
        .list_marker_gap(size * 0.5)
        .list_markers_outside(true)
        .list_nested_indent(size * 1.5, size * 2.0)
        .quote(p.hairline, 2.0, 6.0, p.secondary)
        .list_font(type_::prose(reply_size))
        .list_marker_font(type_::prose(reply_size))
        .list_marker_text(p.text)
        .list_bullet_dot(bullet, lift)
        // ThreadItems.tsx:385–407, shell.css:16327–16343,19224–19227: nested <ul>s
        // keep Chromium's own circle/square shapes. Blink paints the circle with a 1px stroke.
        .browser_nested_bullets(1.0)
        .rule_width(1.0)
        // What a drawing backs its edge labels with: the raised ground its frame stands on (`.lc-replypage`).
        .diagram_surface(t.color("bg-raised"), t.color("border-card"), p.text.alpha(if p.dark { 0.04 } else { 0.025 }))
        .headings_balance(true)
        .block_flow(REPLY_FLOW)
        .prose_family()
}

/// The same painted code chip in ordinary prose and prose laid out with inline maths.
fn reply_ink(p: &Palette) -> MarkdownStyle {
    markdown_style(p).inline_code_font_box(type_::REPLY_INLINE_CODE_PAD_Y)
}

/// How a reply's blocks sit, on Claude's own rhythm at 16 points (its `.prose` rules, 27 Dec 2026): 12 between two
/// paragraphs, 24 over a title and 10 under it, more after a list than between its items, a rule well clear of both
/// sides. Electron sets everything 8 apart, a title 4 more. The first and last block keep no outer margin.
pub(super) const REPLY_FLOW: rune_kit::markdown::BlockFlow = rune_kit::markdown::BlockFlow {
    gap: 8.0,
    trim: true,
    para: [2.0, 2.0],
    heading: [14.0, 0.0],
    code: [2.0, 6.0],
    list: [2.0, 6.0],
    quote: [4.0, 6.0],
    table: [4.0, 8.0],
    rule: [12.0, 12.0],
    media: [2.0, 6.0],
};

fn reply_markdown(s: &State, body: &str, live: bool, copy: bool, can_draft: bool, pictures_linked: bool, p: &Palette) -> El {
    reply_markdown_at(s, body, live, copy, can_draft, pictures_linked, p, &mut 0, false,None)
}

fn reply_markdown_at(s: &State, body: &str, live: bool, copy: bool, can_draft: bool, pictures_linked: bool, p: &Palette,
    code_offset: &mut usize, more_reply: bool, side:Option<&crate::beside::BesideFiles>) -> El {
    let chip_reply = body_key(body);
    let feedback = s.copy_feedback.clone();
    let crate::markdown_prep::Prepared {
        markdown: prepared,
        undrawn,
        math: math_pngs,
        inline_math,
    } = if live {
        crate::markdown_prep::prepare_reply(without_bare_header(body), p.dark)
    } else {
        crate::markdown_prep::prepare_finished_reply(body, p.dark)
    };
    // The local Markdown renderer starts its frame indices at zero. The
    // reply does not: a reported gap or inline equation splits the render
    // into chunks but does not start a new reply. Use the parser's own
    // Code/Mermaid count (also used by take_undrawn_markers).
    let reply_base = *code_offset;
    if more_reply {
        *code_offset += crate::diagram::count_framed_blocks(&prepared);
    }
    let diagram_tabs = s.diagram_code_tab.clone();
    let image_cache = s.image_cache.clone();
    let pictures = if side.is_some(){Default::default()}else{crate::step_pictures::reply_pictures(s,&prepared)};
    // The pictures its links name, once the reply is final: nothing is read while the words are arriving (1 Dec 2026).
    // Only a teammate's reply in its thread has the strip; anywhere else the same words ask for nothing.
    let link_pictures = if live || !pictures_linked { Vec::new() } else { crate::step_pictures::link_pictures(s, body) };
    let link_refusals: std::collections::HashMap<String, String> = link_pictures
        .iter()
        .filter_map(|(link, said)| crate::step_pictures::picture_link_help(&link.href, said).map(|help| (link.href.clone(), help)))
        .collect();
    let framed: std::collections::HashSet<String> = pictures.keys().cloned().collect();
    let style = reply_style(p, &s.settings_panel.settings.reply_size);
    let display_math_scale = type_::prose_px(&s.settings_panel.settings.reply_size) / type_::prose_px("standard");
    let dark = p.dark;
    let page = *p;
    let ink = p.code;
    // A room's own answers have no file to open (RoomScreen.tsx:1308-1315), so their file names stay words.
    let (names_files, opens_files) = (p.names_files, p.names_files && side.is_none_or(|side| !side.is_room()));

    let file_menu_owner = if side.is_some(){None}else{inline_file_menu::owner(s)};
    let standings=crate::pull_request_chip::reply_statuses(s,body,p);
    let refusal=s.reply_link_refusal.as_ref().filter(|held| held.scope==reply_link_scope(s,side) && held.reply==chip_reply).cloned();
    let amber=crate::look::controls::Look::of(p).c("amber-text");
    let link_status:rune_kit::markdown::LinkStatus=std::rc::Rc::new(move |url,base| {
        if let Some(held)=refusal.as_ref().filter(|r|r.url==url) {
            // A plain annotation, not a standing badge. shell.css:16403–16406.
            return Some((format!(" {}",held.why),held.why.clone(),rune::InlineStatusStyle{
                margin_before:base*0.86*0.4,padding:0.0,height:0.0,rise:0.0,
                bg:Color::TRANSPARENT,fg:amber,dot:None,
            }));
        }
        standings(url,base)
    });
    let side_page_controls = side.is_none();
    // A whole page in a teammate's reply runs in it (ThreadItems.tsx:438-441).
    let stages = std::rc::Rc::new(std::cell::RefCell::new(if side.is_none() && pictures_linked { crate::reply_page_ui::stages(s, &prepared, p) } else { Default::default() }));
    let render_md_chunk = |chunk: String, chunk_base: usize, last_chunk: bool| -> El {
        let frame_palette = page;
        let picture_palette = page;
        let feedback = feedback.clone();
        let undrawn = undrawn.clone();
        let math_pngs = math_pngs.clone();
        let diagram_tabs = diagram_tabs.clone();
        let image_cache = image_cache.clone();
        let pictures = pictures.clone();
        let framed = framed.clone();
        let link_refusals = link_refusals.clone();
        let file_menu_owner = file_menu_owner.clone();
        let link_side=side.cloned();
        Markdown::new(chunk)
            .prose_lines()
            .streaming(live)
            // ThreadItems.tsx:450,592,601,607; shell.css:1883–1889. The
            // mark is a single laid-out inline rule, not a blinking timer or text.
            .streaming_tail_rule((live && last_chunk && !more_reply).then(||
                (7.0, 2.0, 1.5, crate::look::controls::Look::of(p).c("lime"))))
            .selectable(true)
            .on_inline_code_secondary(inline_file_menu::span_id, move |s: &mut State, id, at, _| {
                file_label_menu(s, file_menu_owner.as_ref(), id, at);
            })
            .passive_links(move |url, base| (!opens_files).then(|| file_label(url, base, ink)).flatten())
            .link_image(move |url| names_files.then(|| file_label_icon(url, dark)).flatten())
            .on_link_tx(move |s: &mut State, url, tx| handle_scoped_reply_link(s,url,can_draft,chip_reply,tx,link_side.as_ref()))
            // Where a web link really goes, under the pointer, so its label cannot lie about it (linkHost).
            // A link to a local picture the host would not draw says why (1 Dec 2026, step_pictures::link_picture).
            .link_help(move |url| {
                status_help(url, can_draft)
                    .or_else(|| link_refusals.get(url).cloned())
                    .or_else(|| file_label_path(url).map(|_| url.to_owned()))
                    .or_else(|| crate::markdown_prep::link_host(url))
            })
            // The same host in the line, muted, when the link's own words do not name it (ThreadItems.tsx:85-94).
            .link_note(crate::markdown_prep::link_host_note)
            .link_status(link_status.clone())
            // A table's status as a chip, a colour code's swatch (statusChips.ts, hexColourOf).
            .link_style(move |url| {
                file_label_path(url).filter(|_| opens_files)
                    .map(|_| (rune::Span::new(0, 0).mono().color(ink), rune::LinkPaint::new().color(ink).underline(ink)))
                    .or_else(|| crate::markdown_prep::reply_link_look(url, dark))
            })
            .image_frame(move |shown, frame| {
                if frame.src.starts_with(crate::math_tex::MATH_SRC_PREFIX) {
                    return math_image_el(frame.image, frame.alt, display_math_scale).unwrap_or(shown);
                }
                // A picture from the conversation's folder is a rounded card with its caption; math stays inline.
                if !framed.contains(frame.src) {
                    return shown;
                }
                crate::step_pictures::reply_picture_card(frame.image, frame.src, frame.alt, can_draft, &picture_palette).unwrap_or(shown)
            })
            // ThreadImage/AttachedImage mount nothing when the preview host returns no image.
            .omit_unavailable_images()
            .images(move |src| {
                if let Some(picture) = pictures.get(src) {
                    return Some(picture.clone());
                }
                let bytes = math_pngs.get(src)?;
                let cache = image_cache.as_ref()?;
                let image = cache.load(bytes.clone());
                // Headless snaps and the first live frame need the decode done before paint.
                let _ = image.wait();
                Some(image)
            })
            .highlighter(reply_highlighter(live))
            .diagram_frame({
                let tabs = diagram_tabs.clone();
                let side_key=side.map(|side|side.key_prefix());
                let palette = page;
                move |card, frame| {
                    let index = reply_base + chunk_base + frame.index;
                    let key = side_key.as_ref().map_or_else(||body_key(frame.source),|scope|body_key(&format!("{scope}/{}",frame.source)));
                    let code_on = tabs.get(&key).copied().unwrap_or(false);
                    let kind = crate::diagram::diagram_kind_words(crate::diagram::diagram_kind_of(
                        frame.source,
                    ));
                    // ReplyDiagram.tsx:54-84: one framed card, a bar with the two tabs in their track and the kind at its
                    // right, a hairline under it, then the drawing's stage or its text (shell.css:23131-23228).
                    let l = crate::look::controls::Look::of(&palette);
                    let words = crate::reply_figure::words(&l);
                    let tab = |name: &'static str, chosen: bool, code: bool, end: &str| {
                        crate::reply_figure::tab(&l, format!("diagram-{index}/tab-{end}"), name, chosen, move |s: &mut State, _: &mut Tx| {
                            s.diagram_code_tab.insert(key, code);
                        })
                    };
                    let mut bar = crate::reply_figure::bar(&l, format!("diagram-{index}/bar")).child(
                        crate::reply_figure::track(&l, format!("diagram-{index}/tabs"), crate::diagram::TABS_ARIA)
                            .child(tab(crate::diagram::TAB_DIAGRAM, !code_on, false, "diagram"))
                            .child(tab(crate::diagram::TAB_CODE, code_on, true, "code")),
                    );
                    if frame.open {
                        // Electron shows this while its WebView draws. An unclosed Mermaid fence reaches the
                        // reply as plain code (diagram::prepare_reply_markdown), so this is only for a fence
                        // rune-kit still counts as open.
                        bar = bar.child(text(crate::diagram::WAITING).font(words).color(l.c("text-muted")));
                    }
                    bar = bar.child(rune::spacer())
                        .child(text(kind).key(format!("diagram-{index}/kind")).pr(4.0).font(words).color(l.c("text-muted")));
                    let body = if code_on {
                        // Plain source, never a ```mermaid fence again.
                        crate::reply_figure::code(&l, format!("diagram-{index}/code"), frame.source, Some("mermaid"), &palette)
                    } else {
                        // `.lc-replydiagram__stage`: the drawing on the frame's own ground, 20 and 18 around it.
                        card.fill(Color::TRANSPARENT).border(0.0, Color::TRANSPARENT).radius(crate::look::shape::REPLY_DIAGRAM_STAGE).clip_rounded(crate::look::shape::REPLY_DIAGRAM_STAGE).px(18.0).py(20.0)
                    };
                    crate::reply_figure::frame(&l, format!("diagram-{index}")).label("A diagram in this reply").child(bar).child(body)
                }
            })
            .code_frame({
                let feedback = feedback.clone();
                let undrawn = undrawn.clone();
                let stages = stages.clone();
                move |card, frame| {
                    let local_index = chunk_base + frame.index;
                    let index = reply_base + local_index;
                    let p = &frame_palette;
                    if let Some(stage) = crate::reply_page_ui::stage_of(&stages, local_index, frame) { return stage; }
                    if let Some(message) = undrawn.get(&local_index) {
                        let caption = crate::diagram::not_drawn_caption(message);
                        return col()
                            .key(format!("diagram-text-{}", index))
                            .w_full()
                            .gap(4.0)
                            .role("figure")
                            .child(card)
                            .child(
                                text(caption)
                                    .font(type_::LABEL)
                                    .color(p.muted)
                                    .wrap_anywhere(),
                            );
                    }
                    // ThreadItems.tsx:447–451 / shell.css:16263–16308: the
                    // language label lives in a top-right corner of the code
                    // card, not on a strip above it. Keep Native's extra
                    // actions next to that label and reserve their actual
                    // measured width outside the code's horizontal viewport.
                    let l = crate::look::controls::Look::of(p);
                    let gap = 8.0;
                    let badge_width = frame.language
                        .map(|lang| rune::text::measure(&lang.to_uppercase(), &[], type_::REPLY_CODE_BADGE, None).0 + 14.0)
                        .unwrap_or(0.0);
                    // Match the badge's own top/right seat (the CSS's 6/8
                    // inside its 1px border; Rune Kit render.rs:438).
                    let right = 9.0 + if frame.language.is_some() { badge_width + gap } else { 0.0 };
                    let said = copy_label(feedback.as_ref(), frame.source, Instant::now());
                    let copy_width = 24.0 + if said == "Copy" { 0.0 } else {
                        rune::text::measure(said, &[], type_::BODY, None).0 + 2.0 * l.t.px("space-1")
                    };
                    let mut controls = row().key(format!("reply-code-actions-{index}"))
                        // As tall as the badge (its line and 2 above and below), so the two share a middle.
                        .h(type_::REPLY_CODE_BADGE.line_height + 4.0)
                        .pin(None, Some(7.0), Some(right), None).gap(gap).center_y();
                    let mut width = copy_width;
                    if side_page_controls && let Some(open_page) = crate::reply_page_ui::control(frame.source, frame.language, frame.open, index, p) {
                        width += rune::text::measure(crate::reply_page_ui::OPEN_THE_PAGE, &[], type_::LABEL, None).0 + gap;
                        controls = controls.child(open_page);
                    }
                    let code = frame.source.to_owned();
                    let copy_from_key = code.clone();
                    let copy = copy_button_after_reading_label(said, code, p)
                        .key(format!("reply-code-copy-{index}"))
                        .label(copy_accessible_name(said, &format!("code block {}",index+1)))
                        .on_key(crate::sidebar::enter_on_conversation_button(move |_,tx|request_copy(tx,copy_from_key.clone())));
                    // The inner scroll seat runs through the remaining
                    // card width; every code glyph is still scrollable, but
                    // none can paint beneath a corner control.
                    card.pr(right + width + gap).child(controls.child(copy))
                }
            })
            .render(&style)
    };

    let segments = split_inline_math_segments(&prepared, &inline_math);
    let body_el = if segments.len() == 1
        && matches!(segments.first(), Some(ReplySegment::Markdown(_)))
    {
        render_md_chunk(prepared, 0, true)
    } else {
        let mut stack = col().w_full();
        let prose_font = type_::prose(&s.settings_panel.settings.reply_size);
        let mut previous: Option<f32> = None;
        let mut chunk_base = 0;
        let total=segments.len();
        for (at, seg) in segments.into_iter().enumerate() {
            let ([over, under], shown) = match seg {
                ReplySegment::Markdown(md) => {
                    let edges = rune_kit::markdown::flow_edges(&md, live, &REPLY_FLOW);
                    let count = crate::diagram::count_framed_blocks(&md);
                    let shown = render_md_chunk(md, chunk_base, at+1==total);
                    chunk_base += count;
                    // A chunk of nothing but a link's address draws no block, so it takes no room.
                    let Some(edges) = edges else {
                        stack = stack.child(shown);
                        continue;
                    };
                    (edges, shown)
                }
                ReplySegment::InlineMathPara { pieces } => (
                    REPLY_FLOW.para,
                    render_inline_math_para(
                        &pieces,
                        &math_pngs,
                        image_cache.as_ref(),
                        p,
                        prose_font,
                        can_draft,
                        chip_reply,
                        file_menu_owner.as_ref(),
                        &link_status,
                        side,
                    )
                ),
            };
            // Math stays inline in its own paragraph, spaced from the blocks beside it as any other one is.
            let gap = previous.map_or(0.0, |before| before + REPLY_FLOW.gap + over);
            stack = stack.child(shown.mt(gap));
            previous = Some(under);
        }
        stack
    };
    let mut out = col().w_full().gap(8.0).child(body_el);
    // The pictures its links name, under it (Electron's ReplyPictureStrip).
    if let Some(strip) = crate::step_pictures::reply_link_strip(&format!("reply-{chip_reply}"), &link_pictures, p) {
        out = out.child(strip);
    }
    // Electron Thread.tsx:339–340 only gives a published link a control once the reply is whole.
    if !live && let Some(cards) = crate::published_cards::cards(s, body, p) {
        out = out.child(cards);
    }
    if can_draft && let Some(change) = s.status_change.as_ref().filter(|c| c.reply == chip_reply) {
        // Rich-text link actions do not expose their bounds. Give the menu room in the
        // scroller so the last reply can reveal it without covering the composer.
        out = out.child(row().w_full().child(status_menu(s, change, p)));
    }
    if !copy {
        return out;
    }
    out.child(
        row()
            .justify_end()
            .child(copy_button(s.copy_feedback.as_ref(), body.into(), p).key(format!("reply-copy/{chip_reply}"))),
    )
}

/// shell.css:20896–20903 and tokens.css:655: a viewport width, not a
/// fraction of the remaining workroom after the rail.
pub(super) fn viewer_width(window: Option<f32>) -> f32 {
    (window.unwrap_or(1219.0) * 0.44).clamp(420.0, 520.0)
}

#[cfg(test)]
pub(super) fn viewer(s: &State, p: &Palette) -> Option<El> {
    viewer_with_height(s, p, None)
}

#[cfg(test)]
pub(super) fn viewer_with_height(s: &State, p: &Palette, viewport_height: Option<f32>) -> Option<El> {
    viewer_in_window(s, p, None, viewport_height)
}

pub(super) fn viewer_in_window(s: &State, p: &Palette, window: Option<f32>, viewport_height: Option<f32>) -> Option<El> {
    viewer_draw(s, p, window, viewport_height, locust_core::installed_editors::this_platform(), None)
}

/// Synthetic platform/path parity witnesses can supply the installed editors;
/// the real menu asks for them at secondary press, never per animation frame.
#[cfg(test)]
pub(super) fn viewer_on(s: &State, p: &Palette, platform: &'static str, editor_ids: &[&str]) -> Option<El> {
    viewer_draw(s, p, None, None, platform, Some(editor_ids))
}

pub(super) fn viewer_folder(s: &State) -> Option<PathBuf> {
    s.file_view_folder.clone().or_else(|| {
        selected_conversation(s)?;
        crate::thread_view::conversation_folder(s)
    })
}

/// What Reveal opens, named as the file menu names it.
fn reveals_in(platform: &str) -> &'static str {
    match platform {
        "darwin" => "the Finder",
        "linux" => "the file manager",
        _ => "Windows",
    }
}

fn viewer_register(l: &crate::look::controls::Look, platform: &str, running: bool) -> El {
    // FileViewer.tsx:387–395, shell.css:21677–21684.
    let manager = reveals_in(platform);
    let words = if running { crate::file_view_page::register().to_owned() } else { format!("Shown here only: Locust never runs a file a teammate made, or opens it in another app. Reveal shows where it is in {manager}.") };
    text(words)
        .key("file-reader/register").w_full().wrap().font(type_::BODY).color(l.c("text-muted"))
        .px(l.t.px("space-5")).py(l.t.px("space-4"))
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout()
}

/// App.tsx:11168–11180. Only the refusal is hidden by the independent Browser and Terminal panes.
pub(super) fn viewer_in_slot(s: &State) -> bool {
    s.file_view.as_ref().is_some_and(|(_, read)| {
        read.is_ok() || !s.terminal.open && !crate::invariants::lock(&s.browser.host).open
    })
}

fn close_view(s: &mut State, tx: &mut Tx) {
    cancel_file_open(s);
    crate::file_view_page::close(s);
    s.file_view = None;
    release_document(s);
    s.compare.file_column = None;
    s.file_view_folder = None;
    s.file_view_draft = None;
    s.viewer_image_view = None;
    s.file_view_history = history::History::default();
    tx.settle();
}

/// App.tsx:11169–11178; shell.css:21686–21695. A refusal has no file actions,
/// document inset, or viewer foot; the host's own reason stays amber.
fn refusal_view(s: &State, l: &crate::look::controls::Look, target: &FileTarget, why: &str, window: Option<f32>) -> El {
    let name = crate::file_menu::file_base_name(&target.path);
    let heading = if name.is_empty() { "Could not open that file".into() } else { format!("Could not open {name}") };
    let hover = crate::look::press::ease(crate::look::motion::CONTROL_HOVER_SECONDS);
    let head = crate::browser_panel::viewer_head(l, "file-reader/head")
        .child(crate::browser_panel::viewer_name(l, heading).key("file-reader/refused-name").min_w(0.0).shrink())
        .child(rune::spacer())
        .child(crate::browser_panel::viewer_action(l, &crate::look::icons::CLOSE, "file-reader/dismiss", "Dismiss", "Dismiss", false)
            .hover_motion(hover, hover).on_press_tx(close_view));
    let size = l.t.px("text-description");
    let message = text(why.to_owned()).key("file-reader/refused-message")
        .font(rune::TextStyle { size, ..type_::BODY }.lh(size * type_::LEADING))
        .color(l.c("amber-text")).wrap_anywhere();
    let mut pane = col().key("file-reader/refused").role("status").w(viewer_width(window)).h_full().min_h(0.0)
        .fill(l.c("bg-chrome")).border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-hairline")).border_layout()
        .child(head).child(col().w_full().padding(l.t.px("space-5")).child(message));
    if s.layout_compact.get() && window.is_some() {
        pane = pane.pin(None, Some(0.0), Some(0.0), Some(0.0)).raise();
        for shadow in l.t.shadows("shadow-drawer") { pane = pane.box_shadow(shadow); }
    }
    pane
}

fn viewer_draw(s: &State, p: &Palette, window: Option<f32>, viewport_height: Option<f32>, platform: &'static str, editor_ids: Option<&[&str]>) -> Option<El> {
    use crate::look::{controls::Look, icons};
    let (target, body) = s.file_view.as_ref()?;
    let l = Look::of(p);
    if let Err(why) = body {
        return Some(refusal_view(s, &l, target, why, window));
    }
    let folder = viewer_folder(s);
    let absolute = crate::file_menu::rooted_path(&target.path, folder.as_deref().and_then(Path::to_str));
    // FileViewer.tsx:145–206 and the shared .lc-viewer chrome.
    let name = crate::file_menu::file_base_name(&target.path);
    let viewer_owner = inline_file_menu::viewer_owner(s);
    let editors = editor_ids.map(|ids| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>());
    let name = crate::browser_panel::viewer_name(&l, name).min_w(0.0).shrink()
        .key("file-reader/name").label(absolute.clone()).help(absolute.clone())
        .on_secondary_press({
            let viewer_owner = viewer_owner.clone();
            move |s: &mut State, at, _| inline_file_menu::open_viewer(s, viewer_owner.as_ref(), platform, editors.as_deref(), at)
        });
    let hover = crate::look::press::ease(crate::look::motion::CONTROL_HOVER_SECONDS);
    let action = |icon, key, words| crate::browser_panel::viewer_action(&l, icon, key, words, words, false)
        .hover_motion(hover, hover);
    let head = crate::browser_panel::viewer_head(&l, "file-reader/head")
        .child(crate::look::controls::glyph(&l, &icons::FILE, 13.0, Some(l.c("text-muted"))).key("file-reader/icon").a11y_hidden())
        .child(name).child(rune::spacer());
    let head = crate::file_view_page::chrome(s, &l, head)
        .child(action(&icons::FOLDER, "file-reader/reveal", "Show it in the file manager")
            .on_press({
                let viewer_owner = viewer_owner.clone();
                move |s: &mut State| {
                    if viewer_owner.is_some() && inline_file_menu::viewer_owner(s) == viewer_owner {
                        crate::handed_files::reveal_viewer_file(s);
                    }
                }
            }))
        .child(action(&icons::DOWNLOAD, "file-reader/save", "Save a copy…")
            .on_press_tx({
                let viewer_owner = viewer_owner.clone();
                move |s: &mut State, tx| {
                    if viewer_owner.is_some() && inline_file_menu::viewer_owner(s) == viewer_owner {
                        crate::handed_files::save_viewer_copy(s, tx);
                    }
                }
            }))
        .child(action(&icons::CLOSE, "file-reader/close", "Close the file").on_press_tx(close_view));
    let picture = locust_core::image_files::is_image_path(&target.path);
    let mut pane = col().key("file-reader").role("complementary").label(format!("Viewing {absolute}"))
        .w(viewer_width(window)).h_full().min_h(0.0).fill(l.c("bg-chrome"))
        .border_sides([0.0, 0.0, 0.0, 1.0], l.c("border-hairline")).border_layout().child(head);
    if s.layout_compact.get() && window.is_some() {
        // shell.css:9835–9842; the matching workroom inset is in main.rs.
        pane = pane.pin(None, Some(0.0), Some(0.0), Some(0.0)).raise();
        for shadow in l.t.shadows("shadow-drawer") { pane = pane.box_shadow(shadow); }
    }
    if let Some((_, said)) = s.handed_file_refusal.as_ref().filter(|(scope, _)| scope == "file-reader") {
        pane = pane.child(text(said.clone()).font(type_::BODY).color(l.c("amber-text")).wrap().role("status"));
    }
    if let Some(strip) = history::strip(s, p) {
        pane = pane.child(strip);
    }
    if let Some(earlier) = history::selected(s, p) {
        return Some(pane.child(earlier).child(viewer_register(&l, platform, false)));
    }
    if let Some(body) = crate::file_view_page::page_body(s, &l) {
        return Some(pane.child(body).child(viewer_register(&l, platform, true)));
    }
    // A PDF is shown as the pages Locust drew of it (PdfPages, 0.714); its words stay its text when none were drawn.
    let pdf_pages = if body.is_ok() && crate::pdf::is_pdf_path(&target.path) { crate::pdf_pages_ui::pages(s, &target.path, p) } else { None };
    // A spreadsheet is shown as its grid (SheetView, 0.364).
    let sheet = if body.is_ok() { crate::sheet_view::grid(s, &target.path, p, viewport_height) } else { None };
    let office = if body.is_ok() { office_document_view(s, &target.path, p) } else { None };
    // FileViewer.tsx:337,350–358: these readers all sit inside the
    // FileViewer's scroll inset (shell.css:21192–21198), not on its left rule.
    // The refusal and history strip above this reader may come and go while
    // the existing file remains open. Keep each reader's scroll identity.
    let scroll_content = |key, content| col().key(key).w_full().grow(1.0).min_h(0.0)
        .padding(l.t.px("space-5")).scroll(ScrollSpec { stick_bottom: false }).children(content);
    match body {
        Ok(_) if pdf_pages.is_some() => pane = pane.child(scroll_content("file-reader/pdf", pdf_pages)),
        Ok(_) if sheet.is_some() => pane = pane.child(scroll_content("file-reader/sheet", sheet)),
        Ok(_) if office.is_some() => pane = pane.child(scroll_content("file-reader/office", office)),
        Ok(_) if picture => {
            // ThreadImage's press: the picture at the pane's width, with zoom and pan controls (ZoomableImage.tsx).
            let image = if let Some(column) = &s.compare.file_column {
                crate::step_pictures::column_picture(s, column, &target.path)
            } else {
                crate::step_pictures::thread_picture(s, &target.path).or_else(|| match crate::step_pictures::link_picture(s, &target.path) { crate::step_pictures::LinkPicture::Shown(image) => Some(image), _ => None })
            };
            pane = match image.and_then(|image| crate::step_pictures::viewer_picture(s, &image, &target.path, p)) {
                Some(shown) => pane.child(col().key("file-reader/picture").w_full().grow(1.0).min_h(0.0)
                    .padding(l.t.px("space-5")).scroll(ScrollSpec { stick_bottom: false }).child(shown)),
                None => pane.child(text("This picture cannot be shown here.").color(p.muted).wrap_anywhere()),
            };
        }
        // Markdown is rendered as prose, through the renderer every reply uses: drawn, never interpreted.
        Ok(body) if locust_core::text_files::viewer_mode(&target.path) == locust_core::text_files::ViewerMode::Markdown => {
            pane = pane.child(
                col()
                    .key("file-reader/prose")
                    .padding(l.t.px("space-5"))
                    .grow(1.0)
                    .min_h(0.0)
                    .w_full()
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(reply_markdown(s, body, false, false, false, false, p)),
            );
        }
        // FileViewer.tsx:363–370 — Source is a pre of the file itself, not the
        // numbered/ranged line reader. History and a running Page were handled above.
        Ok(body) if locust_core::page_preview::is_page_path(Path::new(&target.path)) => {
            pane = pane.child(crate::file_view_page::source_body(&l, body));
        }
        // Anything else verbatim, in its own scroll box: coloured, numbered and wrapped (file_code_view.rs).
        Ok(body) => {
            pane = pane.child(crate::file_code_view::code_view(s, &l, p, target, body, viewer_width(window)));
        }
        Err(_) => unreachable!("refusal has its own panel"),
    }
    Some(pane.child(viewer_register(&l, platform, false)))
}

#[cfg(test)]
#[path = "the_file_viewer_tests.rs"]
mod the_file_viewer_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_ranges_and_urls() {
        for value in ["src/main.rs:12-18", "src/main.rs#L12-L18"] {
            let t = file_target(value).unwrap();
            assert_eq!((t.start, t.end), (12, 18));
            assert_eq!(t.path, "src/main.rs");
        }
        let spaced = file_target("docs/my%20file.md:12").unwrap();
        assert_eq!((spaced.path.as_str(), spaced.start), ("docs/my file.md", 12));
        assert_eq!(file_target("docs/100%.md").unwrap().path, "docs/100%.md");
        assert!(file_target("src/main.rs%00:1").is_none());
        assert!(file_target("https://example.com/a.rs").is_none());
        assert!(file_target("hello").is_none());
    }
    #[test]
    fn reveal_names_this_computers_own_file_manager() {
        assert_eq!(["darwin", "win32", "linux"].map(reveals_in), ["the Finder", "Windows", "the file manager"]);
    }
    #[test]
    fn code_preserves_unicode_and_has_bounded_colouring() {
        let code = "const café = 'é'; // hi\n";
        let h = rune_kit::syntax::highlight(Some("ts"), code);
        assert!(!h.is_empty());
        for (r, _) in h.iter() {
            assert!(code.get(r.clone()).is_some());
        }
        assert!(rune_kit::syntax::highlight(Some("brainfudge"), "++++").is_empty());
    }
    #[test]
    fn files_are_read_only_and_confined() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(
            read_file(root, &file_target("Cargo.toml:1").unwrap())
                .unwrap()
                .contains("[package]")
        );
        assert!(read_file(root, &file_target("../native/../../outside.txt").unwrap()).is_err());
        // The kind of file is judged first, as Electron's text channel judges it: a file with no listed extension is
        // never opened, wherever it is.
        assert_eq!(
            read_file(root, &file_target("/etc/passwd").unwrap()).unwrap_err(),
            "Locust does not open that kind of file here."
        );
        // A listed kind that is not in the folder is held out of it.
        let outside = std::env::temp_dir().join(format!("locust-viewer-outside-{}.txt", locust_core::invariants::unique_nanos()));
        std::fs::write(&outside, "secret").unwrap();
        let said = read_file(root, &file_target(&outside.to_string_lossy()).unwrap());
        let _ = std::fs::remove_file(&outside);
        assert_eq!(said.unwrap_err(), "This file is outside the conversation's folder.");
        assert!(file_target("file://src/main.rs:3").is_some());
        assert!(file_target("src/main.rs\0:1").is_none());
    }

    #[test]
    fn copy_feedback_words_match_electron() {
        assert_eq!(copy_said(true), ("Copied", Duration::from_millis(1_600)));
        assert_eq!(
            copy_said(false),
            ("Not copied", Duration::from_millis(4_000))
        );
        let now = Instant::now();
        let body = "const total = 1;\n";
        let ok = settle_copy_feedback(body, true, now);
        assert_eq!(copy_label(Some(&ok), body, now), "Copied");
        assert_eq!(
            copy_label(Some(&ok), body, now + Duration::from_millis(1_601)),
            "Copy"
        );
        let bad = settle_copy_feedback(body, false, now);
        assert_eq!(copy_label(Some(&bad), body, now), "Not copied");
        assert_eq!(copy_label(Some(&bad), "other", now), "Copy");
    }
}

#[cfg(test)]
#[path = "file_menu_drawn_tests.rs"]
mod file_menu_drawn_tests;

#[cfg(test)]
#[path = "status_chip_tests.rs"]
mod status_chip_tests;

#[cfg(test)]
#[path = "live2_math_scene_tests.rs"]
mod live2_math_scene_tests;

#[cfg(test)]
#[path = "inline_math_tests.rs"]
mod inline_math_tests;
#[cfg(test)]
#[path = "reply_link_ink_tests.rs"]
mod reply_link_ink_tests;
#[cfg(test)]
#[path = "reply_type_tests.rs"]
mod reply_type_tests;

#[cfg(test)]
#[path = "settled_text_tests.rs"]
mod settled_text_tests;

#[cfg(test)]
#[path = "reply_copy_tests.rs"]
mod reply_copy_tests;

#[cfg(test)]
#[path = "code_path_header_tests.rs"]
mod code_path_header_tests;

#[cfg(test)]
#[path = "reply_file_rows_tests.rs"]
mod reply_file_rows_tests;

#[cfg(test)]
#[path = "reply_diagram_frame_tests.rs"]
mod reply_diagram_frame_tests;

#[cfg(test)]
#[path = "blockers1_diagram_tabs_tests.rs"]
mod blockers1_diagram_tabs_tests;

#[cfg(test)]
#[path = "blockers1_office_view_tests.rs"]
mod blockers1_office_view_tests;

#[cfg(test)]
#[path = "messages_type_tests.rs"]
mod messages_type_tests;

#[cfg(test)]
#[path = "document_view_port_tests.rs"]
mod document_view_port_tests;

#[cfg(test)]
#[path = "copy_button_port_tests.rs"]
mod copy_button_port_tests;

#[cfg(test)]
#[path = "markdown_reply_selection_tests.rs"]
mod markdown_reply_selection_tests;

#[cfg(test)]
#[path = "reply_coloured_code_tests.rs"]
mod reply_coloured_code_tests;

#[cfg(test)]
#[path = "inline_file_menu_130_tests.rs"]
mod inline_file_menu_130_tests;

#[cfg(test)]
#[path = "gemini_local_link_tests.rs"]
mod gemini_local_link_tests;

#[cfg(test)]
#[path = "prose_spacing_tests.rs"]
mod prose_spacing_tests;

#[cfg(test)]
#[path = "file_view_history_tests.rs"]
mod file_view_history_tests;

#[cfg(test)]
#[path = "file_view_chrome_tests.rs"]
mod file_view_chrome_tests;

#[cfg(test)]
#[path = "arriving_reply_kept_tests.rs"]
mod arriving_reply_kept_tests;
#[cfg(test)]
#[path = "job234_stream_caret_tests.rs"]
mod job234_stream_caret_tests;
