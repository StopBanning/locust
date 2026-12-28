//! The files a message attached, placed where THIS run can read them (Electron's `main/attachments-for-run.ts`, M16).
//!
//! The message names its files relative to the project folder, and copies of outside files land in
//! `<project>/.locust/attachments`. A teammate with Own branch runs in `<project>/.locust/worktrees/<id>`, and one with
//! its own folder runs somewhere else entirely, so the paths pointed at nothing -- and Claude Code and OpenCode refuse
//! reads outside the folder they run in, so the file never reached the model.
//!
//! So, when the run's folder is not the project folder:
//!
//!   - a copy under `.locust/attachments` is copied to the same path in the run's folder, and the line is unchanged;
//!   - a project file the run's folder also has is left alone: in a worktree that is the teammate's own branch's copy
//!     of it, the one it works on;
//!   - a project file the run's folder does not have is copied into that folder's `.locust/attachments`, and the line
//!     names the copy.
//!
//! Only what the runtime is SENT changes; the recorded prompt keeps the project's paths, which is what the thread's
//! tiles open. A file that cannot be placed is left as it was named: the runtime's own read then says what is missing,
//! which is more than a silent drop would.
//!
//! And a PDF, wherever the run is, is opened for the agent first (0.713, `crate::pdf::readable_pdf`): its text and page
//! pictures go into the run folder's `.locust/attachments`, and a paragraph between the file list and the person's
//! words says where (`readable_pdf_note`). A PDF that cannot be read is sent as it was, and the runtime tries it its own
//! way. Unlike Electron, a PDF named by an absolute path is opened too: the native composer names a dropped or pasted
//! PDF where it is rather than copying it into `.locust/attachments` first, and Electron's copy would have been opened.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use crate::attachments::{ATTACHMENT_DIR, MAX_PASTED_BYTES, attachment_destination, basename, exclude_with, extname, split_attachments, with_attachments_note};
use crate::pdf::{ReadablePdf, is_pdf_path, readable_pdf_note};

/// A text file the person picked, dropped, or pasted in the composer. Electron keeps a picked
/// project file by relative path and copies an outside pick into its own directory (main/index.ts:
/// 7238–7277). The clipboard uses its byte limit and is copied even when the original is inside.
pub fn take_text_attachment(workspace: &Path, source: &Path, pasted: bool) -> Result<String, &'static str> {
    take_text_attachment_receipt(workspace,source,pasted).map(|(path,_)|path)
}

/// This receipt says whether this very pick made a copy, rather than
/// inferring it from the .locust/attachments path that a person can also pick.
pub fn take_text_attachment_receipt(workspace: &Path, source: &Path, pasted: bool) -> Result<(String,bool), &'static str> {
    const COPY_REFUSED: &str = "Those files could not be copied into the folder your teammates work in.";
    const EMPTY_PASTE: &str = "There was nothing on the clipboard to attach.";
    const LARGE_PASTE: &str = "That is too large to paste. Attach it with the + button instead.";
    let workspace = workspace.canonicalize().map_err(|_| COPY_REFUSED)?;
    let source_real = source.canonicalize().map_err(|_| COPY_REFUSED)?;
    let mut read = std::fs::File::options();
    read.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A Finder drop can name something that is not a regular file. A pipe
        // with a .txt suffix must not park the window while it waits for a writer.
        read.custom_flags(libc::O_NONBLOCK);
    }
    let mut input = read.open(&source_real).map_err(|_| COPY_REFUSED)?;
    let meta = input.metadata().map_err(|_| COPY_REFUSED)?;
    if !meta.is_file() {
        return Err(COPY_REFUSED);
    }
    if pasted && meta.len() == 0 {
        return Err(EMPTY_PASTE);
    }
    if pasted && meta.len() > MAX_PASTED_BYTES as u64 {
        return Err(LARGE_PASTE);
    }
    if !pasted && let Ok(relative) = source_real.strip_prefix(&workspace) {
        return relative.to_str().map(|path| (path.replace(std::path::MAIN_SEPARATOR, "/"),false)).ok_or(COPY_REFUSED);
    }
    // Do not follow a symlink for either directory: a selected outside file
    // authorizes one copy into the workspace, not writes elsewhere.
    let mut dir = workspace.clone();
    for part in ATTACHMENT_DIR.split('/') {
        dir.push(part);
        match std::fs::create_dir(&dir) {
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => return Err(COPY_REFUSED),
            _ => {},
        }
        if !std::fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir()) {
            return Err(COPY_REFUSED);
        }
    }
    let name = source.file_name().and_then(|name| name.to_str()).ok_or(COPY_REFUSED)?;
    let mut taken = HashSet::new();
    loop {
        let relative = attachment_destination(name, &taken).map_err(|_| COPY_REFUSED)?;
        let path = workspace.join(&relative);
        // The directory can change between two concurrent attaches. Reserve the name
        // without replacing a file instead of trusting a read_dir result.
        let mut create = std::fs::File::options();
        create.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            // Like copyFile, do not turn a private source into a public copy.
            create.mode(meta.permissions().mode() & 0o777);
        }
        let mut out = match create.open(&path) {
            Ok(out) => out,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                taken.insert(relative[ATTACHMENT_DIR.len() + 1..].to_owned());
                continue;
            }
            Err(_) => return Err(COPY_REFUSED),
        };
        let copied = if pasted {
            // The clipboard source may grow after stat. Read just enough to check;
            // a refused transfer leaves no partial saved copy.
            std::io::copy(&mut (&mut input).take(MAX_PASTED_BYTES as u64 + 1), &mut out)
        } else {
            std::io::copy(&mut input, &mut out)
        };
        drop(out);
        let result = match copied {
            Ok(n) if pasted && n == 0 => Err(EMPTY_PASTE),
            Ok(n) if pasted && n > MAX_PASTED_BYTES as u64 => Err(LARGE_PASTE),
            Ok(_) => Ok((relative,true)),
            Err(_) => Err(COPY_REFUSED),
        };
        if result.is_ok() {
            keep_out_of_git(&workspace);
        } else {
            let _ = std::fs::remove_file(path);
        }
        return result;
    }
}

/// The prompt to send a run in `run_cwd`, its files placed there from `workspace` and its PDFs opened for the agent
/// (above). A message without attachments, or one with nothing to move and no PDF opened, comes back exactly as given.
pub fn attachments_for_run(prompt: &str, workspace: &Path, run_cwd: &Path) -> String {
    attachments_for_run_with(prompt, workspace, run_cwd, |folder, pdf, name| {
        crate::pdf::readable_pdf(folder, pdf, name, crate::pdf::MAX_PICTURES).ok()
    })
}

/// `attachments_for_run` with the PDF opener given (Electron's `readablePdf` argument): the app's is PDFKit's.
pub fn attachments_for_run_with(
    prompt: &str,
    workspace: &Path,
    run_cwd: &Path,
    readable_pdf: impl FnMut(&Path, &str, &str) -> Option<ReadablePdf>,
) -> String {
    placed_with(prompt, workspace, run_cwd, copy_named, readable_pdf).prompt
}

/// What a run is sent, and the files of Locust's own that message now names (Electron's `attachmentsPlacedForRun`):
/// every one under `.locust/attachments` of the run's folder, a PDF's text and pictures included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedForRun {
    pub prompt: String,
    pub files: Vec<String>,
}

/// The same placing for a turn on the cloud computer (0.762). Its files leave this computer, so each is read through
/// its own folder and never through a link that leads out of it; one that is refused is left as it was named.
#[cfg(unix)]
pub(crate) fn attachments_placed_for_cloud(prompt: &str, workspace: &Path, run_cwd: &Path) -> PlacedForRun {
    attachments_placed_for_cloud_with(prompt, workspace, run_cwd, |folder, pdf, name| {
        crate::pdf::readable_pdf(folder, pdf, name, crate::pdf::MAX_PICTURES).ok()
    })
}

#[cfg(unix)]
pub(crate) fn attachments_placed_for_cloud_with(
    prompt: &str,
    workspace: &Path,
    run_cwd: &Path,
    mut readable_pdf: impl FnMut(&Path, &str, &str) -> Option<ReadablePdf>,
) -> PlacedForRun {
    placed_with(prompt, workspace, run_cwd, copy_beneath, |folder, pdf, name| {
        let root = std::fs::File::open(folder).ok()?;
        crate::page_preview::open_beneath(&root, Path::new(pdf)).ok()?;
        readable_pdf(folder, pdf, name)
    })
}

fn placed_with(
    prompt: &str,
    workspace: &Path,
    run_cwd: &Path,
    copy: impl Fn(&Path, &str, &Path, &str) -> bool,
    mut readable_pdf: impl FnMut(&Path, &str, &str) -> Option<ReadablePdf>,
) -> PlacedForRun {
    let (text, attachments) = split_attachments(prompt);
    if attachments.is_empty() {
        return PlacedForRun { prompt: prompt.to_owned(), files: Vec::new() };
    }
    let placed = if same_path(workspace, run_cwd) { attachments.clone() } else { placed_for_run(&attachments, workspace, run_cwd, copy) };
    let mut readables = Vec::new();
    let mut names: HashSet<String> = HashSet::new();
    for path in &placed {
        let source = run_cwd.join(path);
        if !is_pdf_path(path) || !(Path::new(path).is_absolute() || inside(run_cwd, &source)) {
            continue;
        }
        let name = distinct_name(basename(path), &names);
        names.insert(name.clone());
        if let Some(readable) = readable_pdf(run_cwd, path, &name) {
            readables.push(readable);
        }
    }
    // A PDF opened into `.locust/`: out of git, as every copy is.
    if !readables.is_empty() {
        keep_out_of_git(run_cwd);
    }
    let note = readable_pdf_note(&readables);
    let ours = format!("{ATTACHMENT_DIR}/");
    let mut files: Vec<String> = Vec::new();
    for path in placed.iter().filter(|path| path.starts_with(&ours))
        .chain(readables.iter().flat_map(|readable| readable.text.iter().chain(&readable.pictures)))
    {
        if !files.contains(path) {
            files.push(path.clone());
        }
    }
    let prompt = if placed == attachments && note.is_none() {
        prompt.to_owned()
    } else {
        with_attachments_note(&text, &placed, note.as_deref())
    };
    PlacedForRun { prompt, files }
}

/// Whether a message names a file by its place on this computer that the person did not pick in the composer. Such a
/// name may be words somebody pasted, so it is never read or sent to another computer.
#[cfg(any(unix, test))]
pub(crate) fn names_an_unpicked_file(prompt: &str, picked: &[String]) -> bool {
    split_attachments(prompt).1.iter().map(|listed| listed_name(listed))
        .any(|name| Path::new(&name).is_absolute() && !picked.contains(&name))
}

/// A listed name as the person's file is called: one holding a control character is quoted in the list.
#[cfg(any(unix, test))]
fn listed_name(listed: &str) -> String {
    if listed.starts_with('"') { serde_json::from_str(listed).unwrap_or_else(|_| listed.to_owned()) } else { listed.to_owned() }
}

/// Files the person picked from outside the project, copied into its `.locust/attachments`, and the message naming the
/// copies (Electron's index.ts:7238-7277 does it at the pick; the native composer names a pick where it is until the
/// message goes to another computer). The copies made here are taken away again unless `keep` is called, so a start that
/// was refused leaves nothing behind and its words come back as they were.
#[cfg(any(unix, test))]
pub(crate) struct PickedCopies {
    pub prompt: String,
    made: Vec<PathBuf>,
}

#[cfg(any(unix, test))]
impl PickedCopies {
    pub fn place(prompt: &str, picked: &[String], project: &Path) -> Result<Self, &'static str> {
        let mut copies = Self { prompt: prompt.to_owned(), made: Vec::new() };
        let (text, mut listed) = split_attachments(prompt);
        let mut moved = false;
        for listed in &mut listed {
            let name = listed_name(listed);
            if !Path::new(&name).is_absolute() || !picked.contains(&name) {
                continue;
            }
            let source = Path::new(&name);
            let in_project = project.canonicalize().ok().zip(source.canonicalize().ok())
                .is_some_and(|(project, source)| source.starts_with(project));
            let placed = take_text_attachment(project, source, false)?;
            if !in_project {
                copies.made.push(project.join(&placed));
            }
            *listed = placed;
            moved = true;
        }
        if moved {
            copies.prompt = with_attachments_note(&text, &listed, None);
        }
        Ok(copies)
    }

    pub fn keep(mut self) {
        self.made.clear();
    }
}

#[cfg(any(unix, test))]
impl Drop for PickedCopies {
    fn drop(&mut self) {
        for copy in &self.made {
            let _ = std::fs::remove_file(copy);
        }
    }
}

/// Electron's `distinctName`: the name, or the first `-2`, `-3` before its extension that is not taken.
pub(crate) fn distinct_name(name: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(name) {
        return name.to_owned();
    }
    let extension = extname(name);
    let stem = &name[..name.len() - extension.len()];
    (2..).map(|n| format!("{stem}-{n}{extension}")).find(|candidate| !taken.contains(candidate)).unwrap_or_default()
}

/// The message's files, placed where a run outside the project folder reads them (above).
fn placed_for_run(attachments: &[String], workspace: &Path, run_cwd: &Path, copy: impl Fn(&Path, &str, &Path, &str) -> bool) -> Vec<String> {
    // The files already in Locust's own folder keep their names there, wherever they stand in the list.
    let ours = format!("{ATTACHMENT_DIR}/");
    let mut taken: HashSet<String> = attachments.iter().filter_map(|path| path.strip_prefix(&ours)).map(str::to_owned).collect();
    let mut placed = Vec::with_capacity(attachments.len());
    let mut copied = false;
    for path in attachments {
        // An absolute path replaces the base in Rust's `join` (Node's appends it): either way it is no file inside the
        // project, so it is left as named.
        let source = workspace.join(path);
        if !inside(workspace, &source) {
            placed.push(path.clone());
            continue;
        }
        if path.starts_with(&format!("{ATTACHMENT_DIR}/")) {
            if copy(workspace, path, run_cwd, path) {
                copied = true;
            }
            placed.push(path.clone());
            continue;
        }
        if run_cwd.join(path).is_file() {
            placed.push(path.clone());
            continue;
        }
        // A name that is no file name stays as the person named it, like a file that could not be copied.
        let Ok(relative) = attachment_destination(path, &taken) else {
            placed.push(path.clone());
            continue;
        };
        let name = relative[ATTACHMENT_DIR.len() + 1..].to_owned();
        taken.insert(name);
        if copy(workspace, path, run_cwd, &relative) {
            copied = true;
            placed.push(relative);
        } else {
            placed.push(path.clone());
        }
    }
    if copied {
        keep_out_of_git(run_cwd);
    }
    placed
}

fn copy_named(from: &Path, path: &str, to: &Path, relative: &str) -> bool {
    let (source, destination) = (from.join(path), to.join(relative));
    destination.parent().is_some_and(|parent| std::fs::create_dir_all(parent).is_ok()) && std::fs::copy(source, destination).is_ok()
}

/// `copy_named` with no link followed on either side: a file reached through one is not the folder's own.
#[cfg(unix)]
fn copy_beneath(from: &Path, path: &str, to: &Path, relative: &str) -> bool {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let Ok(root) = std::fs::File::open(from) else { return false };
    let Ok(mut input) = crate::page_preview::open_beneath(&root, Path::new(path)) else { return false };
    let Some(meta) = input.metadata().ok().filter(|meta| meta.is_file()) else { return false };
    let mut dir = to.to_path_buf();
    for part in Path::new(relative).parent().into_iter().flat_map(Path::components) {
        dir.push(part);
        let _ = std::fs::create_dir(&dir);
        if !std::fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir()) {
            return false;
        }
    }
    let mut output = std::fs::File::options();
    output.write(true).create(true).truncate(true).mode(meta.permissions().mode() & 0o777).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    output.open(to.join(relative)).is_ok_and(|mut output| std::io::copy(&mut input, &mut output).is_ok())
}

/// A path with `.` and `..` resolved by its words alone, as Node's `relative` sees it.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn same_path(a: &Path, b: &Path) -> bool {
    // One folder reached by two names is still one folder: copying a file onto itself would empty it.
    lexical(a) == lexical(b) || a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(a, b)| a == b)
}

/// Strictly inside `root`: the root itself, and anything that climbs out of it, are not.
fn inside(root: &Path, path: &Path) -> bool {
    let (root, path) = (lexical(root), lexical(path));
    path != root && path.starts_with(&root)
}

/// `.locust/` out of the run folder's commits, the way the project's copies are kept out: `.git/info/exclude`, never
/// the owner's `.gitignore`. A linked worktree shares its project's, and a folder inside a repository has the one above
/// it; a folder that is in no repository has nothing to do. Not writable: the copy still reaches the run.
pub(crate) fn keep_out_of_git(folder: &Path) {
    let Some(root) = folder.ancestors().find(|at| at.join(".git").exists()) else { return };
    let git = crate::worktrees::common_directory_of(root);
    if git.is_dir() {
        let _ = add_to_exclude(&git.join("info").join("exclude"));
    }
}

/// Writes a copy Locust keeps in a project's own `.locust/`, through no link: a folder that came from somebody else can
/// hold one at that very name, leading to a file of the person's. Written whole beside its place, then put there.
pub(crate) fn write_own_copy(folder: &Path, relative: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let link = || std::io::Error::other("a link stands where Locust keeps its copy");
    let (within, leaf) = relative.rsplit_once('/').unwrap_or(("", relative));
    let mut dir = folder.to_path_buf();
    for part in within.split('/').filter(|part| !part.is_empty()) {
        dir.push(part);
        match std::fs::create_dir(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        if !std::fs::symlink_metadata(&dir)?.is_dir() {
            return Err(link());
        }
    }
    let path = dir.join(leaf);
    match std::fs::symlink_metadata(&path) {
        Ok(there) if !there.is_file() => return Err(link()),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let temporary = dir.join(format!(".locust-copy-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    let written = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary)
        .and_then(|mut file| std::io::Write::write_all(&mut file, bytes))
        .and_then(|()| std::fs::rename(&temporary, &path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(e);
    }
    Ok(path)
}

/// The `.locust/` line added to a repository's exclude file. Read as bytes and only ever added to: the person's own
/// rules can be in any alphabet, and one that would not read as text once cost them the whole list.
pub(crate) fn add_to_exclude(exclude: &Path) -> std::io::Result<()> {
    let current = match std::fs::read(exclude) {
        Ok(current) => current,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    let text = String::from_utf8_lossy(&current);
    let Some(next) = exclude_with(&text) else { return Ok(()) };
    if let Some(parent) = exclude.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::OpenOptions::new().append(true).create(true).open(exclude)?;
    std::io::Write::write_all(&mut file, next[text.len()..].as_bytes())
}

#[cfg(test)]
#[path = "attachments_for_run_tests.rs"]
mod attachments_for_run_tests;
