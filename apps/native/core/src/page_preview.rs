//! Capability URLs for previews. Only the page's directory is exposed; never the project above it.
use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Component, Path, PathBuf},
};
use url::Url;
#[path = "page_preview_rules.rs"]
pub mod rules;
pub const PAGE_SCHEME: &str = "locust-page";
const MAX_BYTES: u64 = 64 * 1024 * 1024;
struct Root {
    path: PathBuf,
    directory: File,
}
#[derive(Default)]
pub struct Pages {
    roots: HashMap<String, Root>,
}
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    pub mime: String,
}
/// A file's length and when it was last written: enough to tell that it has changed.
pub type Stamp = (u64, std::time::SystemTime);
fn refused(status: u16, words: &str) -> Response {
    Response {
        status,
        body: words.as_bytes().to_vec(),
        mime: "text/plain; charset=utf-8".into(),
    }
}
pub fn is_page_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
}
/// Electron `page-preview.ts` (0.446): a comparison column's copy under `.locust/compare/cmp_<id>-[abc]/`
/// is removed once one is kept, and the kept page then lives in the folder itself at the same relative path.
fn kept_compare_relative(full: &Path) -> Option<PathBuf> {
    let normalized = full.to_string_lossy().replace('\\', "/");
    let marker = "/.locust/compare/";
    let (_, after) = normalized.rsplit_once(marker)?;
    let (slot_dir, rest) = after.split_once('/')?;
    let rest_body = slot_dir.strip_prefix("cmp_")?;
    let (id_part, slot_part) = rest_body.rsplit_once('-')?;
    if id_part.is_empty()
        || !id_part.bytes().all(|b| b.is_ascii_alphanumeric())
        || !matches!(slot_part, "a" | "b" | "c")
        || rest.is_empty()
    {
        return None;
    }
    let rel = Path::new(rest);
    if rel
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    Some(rel.to_path_buf())
}
pub fn never_served(path: &Path) -> bool {
    let parts: Vec<_> = path
        .components()
        .filter_map(|c| {
            if let Component::Normal(p) = c {
                // A Mac disk reads the long s and its joined forms as s and st, and lower case leaves them alone.
                Some(p.to_string_lossy().to_lowercase().replace('ſ', "s").replace(['ﬅ', 'ﬆ'], "st"))
            } else {
                None
            }
        })
        // Electron splits a name on `\` too, on every system: a Mac file really called `x\.env` is still refused.
        .flat_map(|p| p.split('\\').filter(|p| !p.is_empty()).map(str::to_owned).collect::<Vec<_>>())
        .collect();
    parts.iter().enumerate().any(|(i, p)| {
        p.starts_with('.')
            || if i + 1 < parts.len() {
                ["secret", "secrets", "credentials", "private", "keys"].contains(&p.as_str())
            } else {
                p.starts_with("id_rsa")
                    || p.starts_with("id_dsa")
                    || p.starts_with("id_ecdsa")
                    || p.starts_with("id_ed25519")
                    || p.rsplit_once('.').is_some_and(|(stem, ext)| {
                        [
                            "pem", "key", "p12", "pfx", "jks", "keystore", "kdbx", "ppk", "asc",
                            "gpg",
                        ]
                        .contains(&ext)
                            || (["json", "yaml", "yml", "toml", "txt"].contains(&ext)
                                && (["credentials", "secret", "secrets"].contains(&stem)
                                    || stem.starts_with("service-account")))
                    })
            }
    })
}
#[cfg(unix)]
pub(crate) fn open_beneath(dir: &File, path: &Path) -> std::io::Result<File> {
    use std::os::fd::{AsRawFd, FromRawFd};
    let mut held = dir.try_clone()?;
    let parts: Vec<_> = path.components().collect();
    for (index, c) in parts.iter().enumerate() {
        let Component::Normal(name) = c else {
            return Err(std::io::Error::other("Outside the page's folder."));
        };
        use std::os::unix::ffi::OsStrExt;
        let name = std::ffi::CString::new(name.as_bytes())?;
        // Each component is anchored to the previously opened directory; no path-following race.
        let flags = libc::O_RDONLY
            | libc::O_NOFOLLOW
            | libc::O_CLOEXEC
            | libc::O_NONBLOCK
            | if index + 1 < parts.len() {
                libc::O_DIRECTORY
            } else {
                0
            };
        let fd = unsafe { libc::openat(held.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        held = unsafe { File::from_raw_fd(fd) };
    }
    Ok(held)
}
#[cfg(windows)]
pub(crate) fn open_beneath(dir: &File, path: &Path) -> std::io::Result<File> {
    crate::store_windows::open_preview_beneath(dir, path)
}
#[cfg(not(any(unix, windows)))]
pub(crate) fn open_beneath(_dir: &File, _path: &Path) -> std::io::Result<File> {
    Err(std::io::Error::other(
        "Page previews are unavailable on this platform.",
    ))
}
/// The caller's current page root still has to be a local directory.
/// Unix preserves the system's chosen-root spelling (e.g. /tmp on macOS).
/// Windows never asks about a path beyond a root reparse point.
fn approved_page_root(folder:&Path)->std::io::Result<PathBuf>{
    #[cfg(windows)]
    {crate::store_windows::open_preview_root(folder).and_then(|held|crate::store_windows::preview_final_path(&held))}
    #[cfg(not(windows))]
    {folder.canonicalize()}
}
impl Pages {
    pub fn url_for(&mut self, path: &Path, workspace: Option<&Path>) -> Result<String, String> {
        if !is_page_path(path) {
            return Err("Only a web page (.html) opens as a page.".into());
        }
        let workspace = workspace.ok_or("No conversation folder.")?;
        #[cfg(not(windows))]
        let canonical = approved_page_root(workspace).map_err(|_| "No conversation folder.")?;
        #[cfg(windows)]
        let (canonical,base)={
            // Even a selected root can have been replaced. Establish it
            // through C3's local held-directory walk, not a canonicalization
            // that might follow a newly inserted network reparse point.
            let base=crate::store_windows::open_preview_root(workspace).map_err(|_|"No conversation folder.")?;
            let canonical=crate::store_windows::preview_final_path(&base).map_err(|_|"No conversation folder.")?;
            (canonical,base)
        };
        // The chosen folder can itself have a system spelling such as /tmp on a Mac.
        // Below that root, neither a symlink nor a parent component is authority.
        let relative = if path.is_absolute() {
            path.strip_prefix(workspace).or_else(|_| path.strip_prefix(&canonical))
                .map_err(|_| "That page is outside the folder your teammates work in, so Locust will not open it.")?
        } else { path };
        if relative.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err("That page is outside the folder your teammates work in, so Locust will not open it.".into());
        }
        #[cfg(not(windows))]
        let base = open_beneath(&File::open("/").map_err(|_| "No conversation folder.")?,
            canonical.strip_prefix("/").map_err(|_| "No conversation folder.")?)
            .map_err(|_| "No conversation folder.")?;
        let mut relative = relative.to_path_buf();
        if let Err(why) = open_beneath(&base, &relative) {
            // A kept comparison moves to the original folder; a symlink, permission
            // refusal or any other error is not evidence that the copy was kept.
            if why.kind() != std::io::ErrorKind::NotFound {
                return Err("That page is not there. The teammate named it but did not write it.".into());
            }
            relative = kept_compare_relative(&canonical.join(&relative))
                .ok_or("That page is not there. The teammate named it but did not write it.")?;
        }
        let parent_relative = relative.parent().ok_or("That page is not there. The teammate named it but did not write it.")?;
        let parent = canonical.join(parent_relative);
        let directory = open_beneath(&base, parent_relative).map_err(|_| "That page is not there. The teammate named it but did not write it.")?;
        let file_name = relative.file_name().ok_or("Not an address.")?;
        let file = open_beneath(&directory, Path::new(file_name)).map_err(|_| "That page is not there. The teammate named it but did not write it.")?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err("That page is not there. The teammate named it but did not write it.".into());
        }
        let token = if let Some((token, _)) = self.roots.iter().find(|(_, r)| r.path == parent) {
            token.clone()
        } else {
            let raw = crate::native::uuid_v4().map_err(|e| e.to_string())?.replace('-', "");
            let token = raw[..24.min(raw.len())].to_owned();
            self.roots.insert(token.clone(), Root { path: parent, directory });
            token
        };
        let mut u = Url::parse(&format!("{PAGE_SCHEME}://{token}/")).map_err(|e| e.to_string())?;
        u.path_segments_mut()
            .map_err(|_| "Not an address.")?
            .push(&file_name.to_string_lossy());
        Ok(u.to_string())
    }
    /// Close capabilities rooted in one of the exact copies the window
    /// is about to retire. This only compares already-held directory names;
    /// it does not open a path or grant authority to the kept project.
    pub(crate) fn revoke_in_roots(&mut self, copies: &[PathBuf]) -> bool {
        let previous = self.roots.len();
        self.roots.retain(|_, root| !copies.iter().any(|copy| {
            #[cfg(windows)]
            { root.path.ancestors().any(|parent| crate::store_windows::preview_path_matches(parent, copy)) }
            #[cfg(not(windows))]
            { root.path.starts_with(copy) }
        }));
        self.roots.len() != previous
    }
    pub fn read(&self, address: &str, workspace: Option<&Path>) -> Response {
        match workspace {
            Some(w) => self.read_in(address, &[w]),
            None => self.read_in(address, &[]),
        }
    }
    /// The stamp of the file an address names, or None where there is none. It is only looked at: nothing of it is read,
    /// and what a page may have stays `read_in`'s to say.
    pub fn stamp(&self, address: &str) -> Option<Stamp> {
        if !no_climb(address) { return None; }
        let u = Url::parse(address).ok().filter(|u| local_origin(u))?;
        let root = self.roots.get(u.host_str()?)?;
        if !root.still_here() { return None; }
        let decoded = decode(u.path()).ok()?;
        let inside = Path::new(decoded.trim_start_matches('/'));
        if inside.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
            return None;
        }
        if never_served(inside) { return None; }
        let mut file = open_beneath(&root.directory, inside).ok()?;
        if file.metadata().ok()?.is_dir() {
            file = open_beneath(&file, Path::new("index.html")).ok()?;
        }
        let meta = file.metadata().ok()?;
        if !meta.is_file() { return None; }
        Some((meta.len(), meta.modified().ok()?))
    }
    /// A browser tool's pinned turn folder, not the window's current selected folder.
    pub(crate) fn belongs_to(&self, address: &str, folder: &Path) -> bool {
        let Some(url) = Url::parse(address).ok().filter(|u| local_origin(u)) else { return false; };
        let Some(root) = url.host_str().and_then(|host| self.roots.get(host)) else { return false; };
        root.still_here() && approved_page_root(folder).is_ok_and(|folder| root.path.starts_with(folder))
    }
    pub fn read_in(&self, address: &str, allowed_roots: &[&Path]) -> Response {
        let Ok(u) = Url::parse(address) else {
            return refused(400, "Not an address.");
        };
        if !local_origin(&u) || !no_climb(address) {
            return refused(403, "Outside the page's folder.");
        }
        let Some(root) = u.host_str().and_then(|h| self.roots.get(h)) else {
            return refused(404, "Nothing is served here.");
        };
        if !root.still_here()
            || !allowed_roots
                .iter()
                .filter_map(|p| approved_page_root(p).ok())
                .any(|p| root.path.starts_with(p))
        {
            return refused(403, "Outside the page's folder.");
        }
        let decoded = match decode(u.path()) {
            Ok(s) => s,
            Err(()) => return refused(400, "Not an address."),
        };
        let inside = Path::new(decoded.trim_start_matches('/'));
        if inside
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return refused(403, "Outside the page's folder.");
        }
        if never_served(inside) {
            return refused(403, "Hidden files and keys are never served to a page.");
        }
        // Never canonicalize a resource path: even a metadata lookup must
        // not follow a page's symlink. Open each component below the retained
        // directory, and open a directory's index below that exact handle.
        let mut file = match open_beneath(&root.directory, inside) {
            Ok(file) => file,
            Err(why) => return open_refusal(why),
        };
        let mut served = inside.to_path_buf();
        if file.metadata().is_ok_and(|m| m.is_dir()) {
            file = match open_beneath(&file, Path::new("index.html")) {
                Ok(index) => index,
                Err(why) => return open_refusal(why),
            };
            served.push("index.html");
        }
        let Ok(meta) = file.metadata() else {
            return refused(404, "Not found.");
        };
        if !meta.is_file() {
            return refused(404, "Not found.");
        }
        if meta.len() > MAX_BYTES {
            return refused(413, "Too large to serve here.");
        }
        let mut body = vec![];
        if file.take(MAX_BYTES + 1).read_to_end(&mut body).is_err() {
            return refused(404, "Not found.");
        }
        if body.len() as u64 > MAX_BYTES {
            return refused(413, "Too large to serve here.");
        }
        Response {
            status: 200,
            body,
            mime: mime(&served).into(),
        }
    }
}
fn open_refusal(why: std::io::Error) -> Response {
    #[cfg(unix)]
    if matches!(why.raw_os_error(), Some(libc::ELOOP) | Some(libc::ENOTDIR)) {
        // ENOTDIR includes a non-final symlink opened with O_DIRECTORY|O_NOFOLLOW.
        return refused(403, "Outside the page's folder.");
    }
    #[cfg(windows)]
    if why.kind() != std::io::ErrorKind::NotFound {
        return refused(403, "Outside the page's folder.");
    }
    let _ = why;
    refused(404, "Not found.")
}

/// The authority of one mounted page. A fresh mount issues a fresh random origin even
/// if another page shows the same folder; dropping it drops the retained descriptor.
/// No host-wide roots, no other page's origin, and no read by a URL alone.
pub(crate) struct MountedPage {
    pages: Pages,
    address: String,
    workspace: PathBuf,
}

impl MountedPage {
    pub(crate) fn open(path: &Path, folder: &Path) -> Result<Self, String> {
        let workspace = approved_page_root(folder).map_err(|_| "No conversation folder.")?;
        let mut pages = Pages::default();
        let address = pages.url_for(path, Some(folder))?;
        Ok(Self { pages, address, workspace })
    }
    /// Called immediately before closing the owning tab.
    pub(crate) fn revoke_in_roots(&mut self, copies: &[PathBuf]) -> bool {
        self.pages.revoke_in_roots(copies)
    }
    pub(crate) fn address(&self) -> &str { &self.address }
    pub(crate) fn owns(&self, address: &str) -> bool {
        Url::parse(address).ok().filter(|u| local_origin(u))
            .and_then(|u| u.host_str().map(|host| self.pages.roots.contains_key(host)))
            .unwrap_or(false)
    }
    pub(crate) fn root(&self) -> &Path {
        &self.pages.roots.values().next().expect("a mounted page has one root").path
    }
    pub(crate) fn read(&self, address: &str) -> Response {
        self.pages.read_in(address, &[&self.workspace])
    }
    pub(crate) fn stamp(&self, address: &str) -> Option<Stamp> {
        self.pages.stamp(address)
    }
    pub(crate) fn belongs_to(&self, address: &str, folder: &Path) -> bool {
        self.pages.belongs_to(address, folder)
    }
}

pub(crate) fn gone() -> Response { refused(404, "Nothing is served here.") }

/// URL's parser normalizes literal and percent-encoded dot segments. Judge the
/// original path before that normalization, so a forbidden climb never aliases index.
fn no_climb(address: &str) -> bool {
    let Some((_, after)) = address.split_once("://") else { return false; };
    let path = after.split(['?', '#']).next().unwrap_or("");
    let path = path.split_once('/').map_or("", |(_, path)| path);
    decode(path).is_ok_and(|path| !path.split(['/', '\\']).any(|segment| segment == ".."))
}
fn local_origin(u: &Url) -> bool {
    u.scheme() == PAGE_SCHEME && u.username().is_empty() && u.password().is_none() && u.port().is_none()
}

impl Root {
    fn still_here(&self) -> bool {
        #[cfg(unix)] {
            use std::os::unix::fs::MetadataExt;
            let Ok(base) = File::open("/") else { return false; };
            let Ok(relative) = self.path.strip_prefix("/") else { return false; };
            let Ok(now) = open_beneath(&base, relative).and_then(|dir| dir.metadata()) else { return false; };
            let Ok(held) = self.directory.metadata() else { return false; };
            now.is_dir() && now.dev() == held.dev() && now.ino() == held.ino()
        }
        #[cfg(windows)]
        { crate::store_windows::preview_root_matches(&self.path, &self.directory) }
        #[cfg(not(any(unix, windows)))]
        { false }
    }
}

fn decode(s: &str) -> Result<String, ()> {
    let mut bytes = vec![];
    let mut source = s.bytes();
    while let Some(b) = source.next() {
        if b == b'%' {
            let a = source
                .next()
                .and_then(|c| (c as char).to_digit(16))
                .ok_or(())?;
            let b = source
                .next()
                .and_then(|c| (c as char).to_digit(16))
                .ok_or(())?;
            bytes.push((16 * a + b) as u8);
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8(bytes).map_err(|_| ())
}
fn mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "txt" | "md" | "csv" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "wasm" => "application/wasm",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
#[path = "page_preview_tests.rs"]
mod tests;

