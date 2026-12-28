//! Which picture the window may draw (Electron's `main/workspace-image.ts` `readWorkspaceImage`): only one inside the
//! conversation's own folder (a comparison column's copy is its own folder), checked on disk so a link cannot lead
//! out; never a scheme, a data address or a network path; never SVG; never a folder; never past 8 MB. The window reads
//! the file itself (Rune's image cache), so this answers with the path it may read, not the bytes.

use std::path::{Path, PathBuf};

use locust_core::image_files::{MAX_PREVIEW_BYTES, image_media_type};

#[cfg(test)]
thread_local! {
    static DISK_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn take_disk_checks() -> usize { DISK_CHECKS.with(|n| n.replace(0)) }

fn disk<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(test)]
    DISK_CHECKS.with(|n| n.set(n.get() + 1));
    f()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct PictureStamp {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

/// A revision poll must distinguish an absent/non-file from an answer it
/// could not read: the latter cannot withdraw an already drawn image.
pub(super) fn checked_picture_stamp(path: &Path) -> std::io::Result<Option<PictureStamp>> {
    let m = match disk(|| std::fs::symlink_metadata(path)) {
        Ok(m) => m,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !m.is_file() { return Ok(None); }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Ok(Some(PictureStamp {
        len: m.len(), modified: m.modified()?,
        #[cfg(unix)]
        identity: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
    }))
}

/// The file `requested` names, when the window may draw it for a conversation in `folder`; `roots` are the folders the
/// app knows conversations work in, and `folder` must be one of them or inside one. Refusals in Electron's words.
pub fn workspace_image(requested: &str, folder: &Path, roots: &[PathBuf]) -> Result<PathBuf, &'static str> {
    if requested.is_empty() {
        return Err("No path.");
    }
    if !folder.is_absolute() || !roots.iter().any(|root| crate::file_menu::contains(root, folder)) {
        return Err("No workspace.");
    }
    if image_media_type(requested).is_none() {
        return Err("Not an image this app draws.");
    }
    // Schemes (including data:) and network paths never become disk requests; a Windows drive letter is a path.
    if locust_core::invariants::regex(r"(?i)^(?:[a-z][a-z\d+.-]*:)|^[\\/]{2}").is_match(requested)
        && !locust_core::invariants::regex(r"(?i)^[a-z]:[\\/]").is_match(requested)
    {
        return Err("Not a local image.");
    }
    let wanted = folder.join(requested);
    if !crate::file_menu::contains(folder, &wanted) {
        return Err("Outside the workspace.");
    }
    // The folder must itself be one of the known ones on disk, and the picture inside that folder, not only inside them.
    if !disk(||crate::file_menu::inside_on_disk(folder,roots)) { return Err("Outside the workspace."); }
    let checked=disk(||locust_core::file_authority::rooted_file(&wanted,&[folder.to_path_buf()]))
        .map_err(picture_refusal)?;
    checked_picture(checked)
}

/// A picture a finished reply links to (1 Dec 2026, Electron's `readWorkspaceImage` with its `named` lookup): one
/// [`workspace_image`] allows, or one outside the folder that a teammate's own record names (`decide_teammate_file`,
/// 0.787) -- which is how a lane's renders in its own worktree show. Refusals in Electron's words.
pub fn reply_picture(requested: &str, folder: &Path, named: impl FnOnce(&Path) -> bool) -> Result<PathBuf, &'static str> {
    let inside = workspace_image(requested, folder, &[folder.to_path_buf()]);
    if inside != Err("Outside the workspace.") {
        return inside;
    }
    let wanted = folder.join(requested);
    let crate::file_menu::RevealDecision::Ok { path, named: true } = crate::file_menu::decide_teammate_file(&wanted.to_string_lossy(), &[folder.to_path_buf()], named) else {
        return inside;
    };
    let roots=crate::file_menu::read_roots(&path,true,&[]);
    let checked=disk(||locust_core::file_authority::rooted_file(&path,&roots)).map_err(picture_refusal)?;
    checked_picture(checked)
}

fn picture_refusal(why:locust_core::file_authority::ReadRefusal)->&'static str {
    use locust_core::file_authority::ReadRefusal::*;
    match why {
        Outside|LinkedOut=>"Outside the workspace.",
        Missing=>"No such file.",
        NotFile=>"Not a file.",
        TooLarge(_)=>"Too large to preview.",
    }
}
fn checked_picture(checked:locust_core::file_authority::RootedFile)->Result<PathBuf,&'static str>{
    let measured=disk(||checked.file.metadata()).map_err(|_|"Could not be read.")?;
    if !measured.is_file(){return Err("Not a file.");}
    if measured.len()>MAX_PREVIEW_BYTES{return Err("Too large to preview.");}
    Ok(checked.path)
}

#[cfg(test)]
#[path = "workspace_image_tests.rs"]
mod tests;
