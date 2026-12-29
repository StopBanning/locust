//! Native writes never share Electron's data directory, including through symlinks.
use std::{
    io,
    path::{Component, Path, PathBuf},
};

#[cfg(not(windows))]
pub(crate) fn resolved(path: &Path) -> io::Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut out = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            _ => {
                out.push(part);
                if out.symlink_metadata().is_ok() {
                    out = out.canonicalize()?;
                }
            }
        }
    }
    Ok(out)
}

// Resolve the absolute Windows volume before walking its components, never
// a drive-relative intermediate "C:". Preserve the existing dot-dot semantics. The handle writer
// independently checks the resulting volume and held ancestor identities.
#[cfg(windows)]
pub(crate) fn resolved(path:&Path)->io::Result<PathBuf>{
    let absolute=if path.is_absolute(){path.to_path_buf()}else{std::env::current_dir()?.join(path)};
    let mut parts=absolute.components();
    let Some(Component::Prefix(prefix))=parts.next() else{return Err(io::Error::other("Data path has no Windows volume"));};
    if !matches!(parts.next(),Some(Component::RootDir)){return Err(io::Error::other("Data path is not absolute"));}
    let mut out=PathBuf::from(prefix.as_os_str());
    out.push(std::path::MAIN_SEPARATOR_STR);
    out=out.canonicalize()?;
    for part in parts{
        match part{
            Component::ParentDir=>{out.pop();}
            Component::CurDir=>{}
            Component::Normal(name)=>{
                out.push(name);
                match out.symlink_metadata(){
                    Ok(_)=>out=out.canonicalize()?,
                    Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
                    Err(e)=>return Err(e),
                }
            }
            _=>return Err(io::Error::other("Invalid Windows data path component")),
        }
    }
    Ok(out)
}

/// Codex's own folders: `~/.codex` and `CODEX_HOME`. Native never writes there (Codex keeps its login and sessions in
/// them). Taken from the two variables, so a test can pass them in without touching the environment.
pub fn codex_homes(
    home: Option<std::ffi::OsString>,
    codex_home: Option<std::ffi::OsString>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(home) = home
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .filter(|h| h.is_absolute())
    {
        out.push(home.join(".codex"));
    }
    if let Some(codex) = codex_home
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .filter(|h| h.is_absolute())
    {
        out.push(codex);
    }
    out
}

#[derive(Clone)]
pub struct Store {
    root: PathBuf,
    electron: PathBuf,
    /// Folders native refuses to write inside besides Electron's: Codex's own.
    codex: Vec<PathBuf>,
}
/// Where this Locust's own data and Electron's are, from the environment and Electron's usual folder.
///
/// The real app reads Electron's folder beside its own (`<electron>-native`). A copy started on other data
/// (`LOCUST_NATIVE_DATA`, as the door, the dogfood drives and the measuring scripts do) reads only its own copy: Electron's
/// data is `LOCUST_ELECTRON_DATA` when that is set, else `<LOCUST_NATIVE_DATA>/electron`, never the person's real
/// Electron folder (29 Nov, Big Brother's side-by-side drive: a copy listed 76 runs where its seed held 62, because it
/// also read the real 600 MB mission-ledger).
pub fn local_folders(
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
    usual_electron: Option<PathBuf>,
) -> Option<(PathBuf, PathBuf)> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(root) = set("LOCUST_NATIVE_DATA") {
        let electron = set("LOCUST_ELECTRON_DATA").unwrap_or_else(|| root.join("electron"));
        return Some((root, electron));
    }
    let electron = set("LOCUST_ELECTRON_DATA").or(usual_electron)?;
    let mut native = electron.as_os_str().to_owned();
    native.push("-native");
    Some((PathBuf::from(native), electron))
}

pub(crate) const ROUTINES_FULL: &str = "Routine store is full; reduce saved routines before starting more work.";

/// A folder while a copy's changes go into it: `Store::hold_folders`.
pub struct FolderLease {
    _lock: crate::shared_write::Locked,
}

/// Kept by the window that admitted a durable queue removal. The receipt
/// survives the lease, but a second window cannot recover a still-live send.
pub struct QueueDispatchLease {
    _lock: crate::shared_write::Locked,
}

/// The most of a data file that is read. The references file keeps two short lines for every turn there ever was, and
/// a send that cannot read it is refused: at the other files' limit that came after some eleven thousand turns. The
/// teammates file keeps one line for every turn, whose it was, and every send reads it too.
pub(crate) fn most_bytes(name: &str) -> u64 {
    if matches!(name, "conversation-references.json" | "teammates.json") { 64 << 20 } else { 2 << 20 }
}

/// What a routine's step that is starting still has to write once it has: its turn and its run, or why it is held.
/// Without room for that the agent would work while its routine says it never began.
const ROOM_TO_SAY_HOW_IT_WENT: usize = 4096;

/// Whether the routines may be saved so: within what is read back, and with room left for every step that has yet to
/// say how it went. Without that room it may still say it, or take less than it did; never start another step, whose
/// receipt can be shorter than the one of the step before it.
fn routines_fit(body: &str, saved: &Path) -> bool {
    // As it stands in the record; in a person's own words the quotes are escaped.
    let (most, now) = (most_bytes("routines.json") as usize, body.matches(r#""status":"dispatching""#).count());
    if body.len() > most { return false }
    if body.len() + now * ROOM_TO_SAY_HOW_IT_WENT <= most { return true }
    let starting = |body: &str| -> Option<Vec<String>> {
        let file: serde_json::Value = serde_json::from_str(body).ok()?;
        Some(file["routines"].as_array()?.iter().map(|row| &row["execution"]).filter(|one| one["status"] == "dispatching")
            .map(|one| format!("{} {}", one["attemptId"], one["step"])).collect())
    };
    let Ok(before) = std::fs::read_to_string(saved) else { return false };
    let (Some(was), Some(is)) = (starting(&before), starting(body)) else { return false };
    is.iter().all(|one| was.contains(one)) && (is.len() < was.len() || body.len() <= before.len())
}

impl Store {
    pub fn local() -> io::Result<Self> {
        let (root, electron) = local_folders(|name| std::env::var_os(name), crate::engine::default_data_folder())
            .ok_or_else(|| io::Error::other("Electron data folder could not be determined"))?;
        Self::new(root, electron)
    }
    pub fn new(root: PathBuf, electron: PathBuf) -> io::Result<Self> {
        let codex = codex_homes(std::env::var_os("HOME"), std::env::var_os("CODEX_HOME"));
        #[cfg(windows)]
        let codex = {
            let mut all = codex;
            for home in codex_homes(std::env::var_os("USERPROFILE"), None) {
                if !all.contains(&home) { all.push(home); }
            }
            all
        };
        Self::with_codex(root, electron, codex)
    }
    pub fn with_codex(root: PathBuf, electron: PathBuf, codex: Vec<PathBuf>) -> io::Result<Self> {
        #[cfg(any(test, feature = "test-hooks"))]
        {
            crate::test_isolation::require_temporary(&root);
            crate::test_isolation::require_temporary(&electron);
        }
        let mut store = Self {
            root: PathBuf::new(),
            electron,
            codex,
        };
        store.root = store.check(&root)?;
        Ok(store)
    }
    /// Resolve `path` (symlinks and `..`) and refuse it when it is, or lies inside, Electron's data folder or one of
    /// Codex's own folders.
    pub fn check(&self, path: &Path) -> io::Result<PathBuf> {
        let path = resolved(path)?;
        self.refuse(&path)?;
        Ok(path)
    }
    fn refuse(&self, resolved_path: &Path) -> io::Result<()> {
        if resolved_path.starts_with(resolved(&self.electron)?) {
            return Err(io::Error::other(
                "Refusing to write inside Electron's data folder",
            ));
        }
        for folder in &self.codex {
            if resolved_path.starts_with(resolved(folder)?) {
                return Err(io::Error::other(
                    "Refusing to write inside Codex's own folder",
                ));
            }
        }
        Ok(())
    }
    pub fn check_open_file(&self, file: &std::fs::File) -> io::Result<()> {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            use std::os::{fd::AsRawFd, unix::fs::MetadataExt};
            let metadata = file.metadata()?; // fstat, never stat the requested pathname.
            if !metadata.is_file() {
                return Err(io::Error::other("Opened ledger is not a regular file"));
            }
            #[cfg(target_os = "macos")]
            let location = {
                use std::os::unix::ffi::OsStrExt;
                let mut path = [0u8; libc::PATH_MAX as usize];
                if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, path.as_mut_ptr()) }
                    == -1
                {
                    return Err(io::Error::last_os_error());
                }
                let end = path
                    .iter()
                    .position(|b| *b == 0)
                    .ok_or_else(|| io::Error::other("Invalid F_GETPATH result"))?;
                PathBuf::from(std::ffi::OsStr::from_bytes(&path[..end]))
            };
            #[cfg(target_os = "linux")]
            let location = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))?;
            self.check(&location).map_err(|e| {
                io::Error::other(format!(
                    "{e}; opened ledger at {}; empty file left in place (not deleted)",
                    location.display()
                ))
            })?;
            let located = std::fs::metadata(&location)?;
            if metadata.dev() != located.dev() || metadata.ino() != located.ino() {
                return Err(io::Error::other(
                    "Opened ledger location changed before validation",
                ));
            }
            Ok(())
        }
        #[cfg(windows)]
        {
            crate::store_windows::check_open(self, file)
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
        {
            let _ = file;
            Err(io::Error::other(
                "Opened ledger location verification is unsupported on this platform",
            ))
        }
    }
    #[cfg(windows)]
    pub(crate) fn protected_folders(&self) -> impl Iterator<Item=&Path> {
        std::iter::once(self.electron.as_path()).chain(self.codex.iter().map(PathBuf::as_path))
    }

    #[cfg(windows)]
    pub(crate) fn write_checked_replacement(
        &self, dir:&Path, name:&str, temporary:&str, replace:bool,
        write:impl FnOnce(&mut std::fs::File)->io::Result<()>,
    )->io::Result<()> {
        let mut held=crate::store_windows::create(self,dir,temporary,true)?;
        let outcome=write(&mut held).and_then(|()|crate::store_windows::publish(&held,std::ffi::OsStr::new(name),replace));
        if outcome.is_err(){crate::store_windows::cleanup(&held);}
        outcome
    }

    /// An exclusive, direct file write. Unlike the legacy File-only
    /// creator, the Windows path retains all checked parent and protected
    /// identities throughout the callback. The result is not a handle that
    /// callers can use for a later unchecked publication.
    pub(crate) fn write_new_file_in(
        &self, dir: &Path, name: &str,
        write: impl FnOnce(&mut std::fs::File) -> io::Result<()>,
    ) -> io::Result<()> {
        #[cfg(windows)]
        { crate::store_windows::write_new(self, dir, name, write) }
        #[cfg(not(windows))]
        { write(&mut self.create_new_file_in(dir, name)?) }
    }

    pub fn electron(&self) -> &Path {
        &self.electron
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn ledger_dir(&self) -> io::Result<PathBuf> {
        self.check(&self.root.join("mission-ledger"))
    }
    /// Durable busy-turn queue (Electron `queued-messages.json`), native folder only.
    pub fn queued_messages_path(&self) -> io::Result<PathBuf> {
        self.check(&self.root.join("queued-messages.json"))
    }
    /// Every Native queue transaction takes the same OS-held data lock.
    /// The synchronous legacy restore path never waits on a worker/process.
    pub fn hold_queue_writes(&self, wait: bool) -> Result<crate::shared_write::Locked,String> {
        if wait { crate::shared_write::lock(self,"queued-messages.json") }
        else {crate::shared_write::try_lock(self,"queued-messages.json")}
    }
    /// A live window's queued Send owns its receipt until an answer, or
    /// until the operating system releases the descriptor when it dies.
    pub fn hold_queue_dispatch(&self, key: &str) -> Result<QueueDispatchLease, String> {
        use sha2::{Digest, Sha256};
        // Address keys can contain ':' and be long. A stable digest is a
        // bounded filename on every supported filesystem.
        let name = format!("{:x}", Sha256::digest(key.as_bytes()));
        let dir = self.root.join("queue-dispatch");
        crate::shared_write::try_lock_at(self, &dir, &name).map(|lock| QueueDispatchLease { _lock: lock })
    }

    /// One copy's changes at a time go into a folder. Two of them (a comparison's and a routine's, or from two windows)
    /// would each find the folder as it was, and the second would write over the first. One turn for every folder: a
    /// copy of `project` and one of `project/docs` change the same files, and a comparison in either writes from the
    /// top of the repository.
    pub fn hold_folders(&self) -> Result<FolderLease, String> {
        crate::shared_write::hold(&self.root.join("folder-writes"), "any").map(|lock| FolderLease { _lock: lock })
    }

    /// Pasted / copied-in attachments (Electron `.locust/attachments`), native folder only.
    pub fn attachments_dir(&self) -> io::Result<PathBuf> {
        self.check(&self.root.join(".locust").join("attachments"))
    }
    /// Conversation titles/pins/settled — Electron shape (`teammates.json`), native folder only.
    pub fn teammates_json_path(&self) -> io::Result<PathBuf> {
        self.check(&self.root.join("teammates.json"))
    }
    /// Seed an independent native file once. An unreadable source is never treated as empty.
    pub fn seeded_json(
        &self,
        name: &str,
        empty: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.seeded_json_from(name, empty, false)
    }

    /// A read within a transaction that already holds this file's shared write lock.
    pub(crate) fn seeded_json_locked(
        &self,
        name: &str,
        empty: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.seeded_json_from(name, empty, true)
    }

    fn seeded_json_from(
        &self,
        name: &str,
        empty: serde_json::Value,
        locked: bool,
    ) -> Result<serde_json::Value, String> {
        use std::io::{Read, Write};
        let path = self
            .check(&self.root.join(name))
            .map_err(|e| e.to_string())?;
        // A file of no bytes is never one this app wrote (save_json writes JSON whole, through a rename): it is what a
        // crash between creating the name and writing it left before (review 13 Dec, D6), and it is seeded again.
        let is_empty = || std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == 0);
        // Unlike seeding a missing name with a no-replace link, repairing a zero-byte file renames
        // over an old name. That must share the transaction gate too. A plain read must never wait
        // for it, including from paint: if busy, the next ordinary read can recover the file.
        let _repair = if !locked && is_empty() && matches!(
            name, "folders.json" | "teammates.json" | "memories.json" | "routines.json" | "approval-rules.json" | "conversation-references.json" | "terminal-imports.json"
        ) {
            Some(crate::shared_write::try_lock(self, name)?)
        } else {
            None
        };
        // Recheck after acquisition, because a writer may already have repaired and changed it.
        let empty_left = is_empty();
        if !path.exists() || empty_left {
            let source = self.electron.join(name);
            let body = match std::fs::read(&source) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == io::ErrorKind::NotFound => empty.to_string().into_bytes(),
                Err(e) => return Err(e.to_string()),
            };
            if body.len() as u64 > most_bytes(name) {
                return Err("Data file is too large".into());
            }
            let _: serde_json::Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
            // Written whole under a temporary name first, then linked to its own name, which fails if another seeding
            // got there first (its copy is the same). The name never exists empty, so a crash cannot leave it so.
            let tmp = format!("{name}.{}.tmp", crate::native::uuid_v4().map_err(|e| e.to_string())?);
            #[cfg(windows)]
            {
                let placed=self.write_checked_replacement(&self.root,name,&tmp,empty_left,|file|{
                    file.write_all(&body)?;
                    file.sync_all()
                });
                match placed{
                    Err(e) if !empty_left && e.kind()==io::ErrorKind::AlreadyExists=>{},
                    Err(e)=>return Err(e.to_string()),
                    Ok(())=>{},
                }
            }
            #[cfg(not(windows))]
            {
                let mut file = self.create_new_file_in(&self.root, &tmp).map_err(|e| e.to_string())?;
                let placed = (|| {
                    file.write_all(&body)?;
                    file.sync_all()?;
                    self.check(&path)?;
                    if empty_left {
                        return std::fs::rename(self.root.join(&tmp), &path);
                    }
                    match std::fs::hard_link(self.root.join(&tmp), &path) {
                        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => Err(e),
                        _ => Ok(()),
                    }
                })();
                let _ = std::fs::remove_file(self.root.join(&tmp));
                placed.map_err(|e| e.to_string())?;
            }
        }
        let mut text = String::new();
        std::fs::File::open(path)
            .map_err(|e| e.to_string())?
            .take(most_bytes(name) + 1)
            .read_to_string(&mut text)
            .map_err(|e| e.to_string())?;
        if text.len() as u64 > most_bytes(name) {
            return Err("Data file is too large".into());
        }
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }
    pub fn save_json(&self, name: &str, value: &serde_json::Value) -> Result<(), String> {
        use std::io::Write;
        #[cfg(test)]
        crate::shared_write_tests::before_save(self, name);
        let path = self
            .check(&self.root.join(name))
            .map_err(|e| e.to_string())?;
        let body = value.to_string();
        // The reader's bound also belongs at the routine store's only
        // publication boundary, including saved execution and history.
        if name == "routines.json" && !routines_fit(&body, &path) {
            return Err(ROUTINES_FULL.into());
        }
        let tmp = format!(
            "{name}.{}.tmp",
            crate::native::uuid_v4().map_err(|e| e.to_string())?
        );
        #[cfg(windows)]
        {
            let _=path;
            self.write_checked_replacement(&self.root,name,&tmp,true,|file|{
                file.write_all(body.as_bytes())?;
                file.sync_all()
            }).map_err(|e|e.to_string())
        }
        #[cfg(not(windows))]
        {
            let mut file = self
                .create_new_file_in(&self.root, &tmp)
                .map_err(|e| e.to_string())?;
            let result = (|| {
                file.write_all(body.as_bytes())?;
                file.sync_all()?;
                self.check(&path)?;
                std::fs::rename(self.root.join(&tmp), path)
            })();
            if result.is_err() {
                let _ = std::fs::remove_file(self.root.join(tmp));
            }
            result.map_err(|e: io::Error| e.to_string())
        }
    }
    /// Projects / groups — Electron shape (`groups.json`), native folder only.
    pub fn groups_json_path(&self) -> io::Result<PathBuf> {
        self.check(&self.root.join("groups.json"))
    }
    /// Rooms — Electron shape (`rooms.json`), native folder only.
    pub fn rooms_json_path(&self) -> io::Result<PathBuf> {
        self.check(&self.root.join("rooms.json"))
    }
    pub fn write_path(&self, id: &str) -> io::Result<PathBuf> {
        if id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(io::Error::other("Invalid mission ID"));
        }
        self.check(&self.ledger_dir()?.join(format!("{id}.jsonl")))
    }

    /// Create `name` (exclusively, mode 0600) in the directory `dir`, creating missing directories, WITHOUT ever
    /// following a symlink and without creating anything inside a folder native must not write.
    ///
    /// `dir` is a path already resolved by `check`. It is walked from `/` one component at a time with
    /// `openat(O_DIRECTORY | O_NOFOLLOW)`, so a component swapped for a symlink after the check is refused rather than
    /// followed (`O_NOFOLLOW` on the whole path would guard only its last component). Each directory descriptor is
    /// compared with Electron's and Codex's folders BEFORE it is used, and the file is created with
    /// `openat(O_CREAT | O_EXCL | O_NOFOLLOW)` relative to the final descriptor. A refusal therefore happens before
    /// anything exists on the far side: nothing is created, nothing needs deleting.
    #[cfg(unix)]
    pub fn create_new_file_in(&self, dir: &Path, name: &str) -> io::Result<std::fs::File> {
        use std::ffi::CString;
        use std::os::fd::{FromRawFd, OwnedFd};
        use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
        if name.is_empty()
            || name.contains('/')
            || name == "."
            || name == ".."
            || name.contains('\0')
        {
            return Err(io::Error::other("Invalid ledger file name"));
        }
        if !dir.is_absolute() {
            return Err(io::Error::other(
                "Ledger directory must be an absolute path",
            ));
        }
        // Identities native must never create inside: Electron's folder and Codex's, where they exist.
        let mut forbidden: Vec<(u64, u64)> = Vec::new();
        for folder in std::iter::once(&self.electron).chain(self.codex.iter()) {
            if let Ok(m) = std::fs::metadata(folder) {
                forbidden.push((m.dev(), m.ino()));
            }
        }
        let fail = || io::Error::last_os_error();
        let cstr = |bytes: &[u8]| {
            CString::new(bytes).map_err(|_| io::Error::other("Invalid path component"))
        };
        let identity = |fd: &OwnedFd| -> io::Result<()> {
            use std::os::fd::AsRawFd;
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0 {
                return Err(io::Error::last_os_error());
            }
            if (st.st_mode & libc::S_IFMT) != libc::S_IFDIR {
                return Err(io::Error::other("Ledger path component is not a directory"));
            }
            if forbidden.contains(&(st.st_dev as u64, st.st_ino as u64)) {
                return Err(io::Error::other(
                    "Refusing to write inside Electron's or Codex's own folder; nothing was created",
                ));
            }
            Ok(())
        };
        use std::os::fd::AsRawFd;
        let root = cstr(b"/")?;
        let first = unsafe {
            libc::open(
                root.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if first < 0 {
            return Err(fail());
        }
        let mut current = unsafe { OwnedFd::from_raw_fd(first) };
        identity(&current)?;
        for part in dir.components() {
            let Component::Normal(part) = part else {
                if matches!(part, Component::RootDir) {
                    continue;
                }
                return Err(io::Error::other("Ledger directory must be a resolved path"));
            };
            let part = cstr(part.as_bytes())?;
            let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
            let mut next = unsafe { libc::openat(current.as_raw_fd(), part.as_ptr(), flags) };
            if next < 0 && io::Error::last_os_error().kind() == io::ErrorKind::NotFound {
                // Missing: made here, relative to a directory already verified; a racing symlink loses to NOFOLLOW.
                if unsafe { libc::mkdirat(current.as_raw_fd(), part.as_ptr(), 0o700) } != 0
                    && io::Error::last_os_error().kind() != io::ErrorKind::AlreadyExists
                {
                    return Err(fail());
                }
                next = unsafe { libc::openat(current.as_raw_fd(), part.as_ptr(), flags) };
            }
            if next < 0 {
                return Err(io::Error::other(format!(
                    "Refusing to follow {}: {} (a symlink or changed directory in the ledger path); nothing was created",
                    String::from_utf8_lossy(part.to_bytes()),
                    io::Error::last_os_error()
                )));
            }
            current = unsafe { OwnedFd::from_raw_fd(next) };
            identity(&current)?;
        }
        let file = cstr(name.as_bytes())?;
        let fd = unsafe {
            libc::openat(
                current.as_raw_fd(),
                file.as_ptr(),
                libc::O_WRONLY
                    | libc::O_APPEND
                    | libc::O_CREAT
                    | libc::O_EXCL
                    | libc::O_NOFOLLOW
                    | libc::O_CLOEXEC,
                0o600 as libc::c_uint,
            )
        };
        if fd < 0 {
            return Err(fail());
        }
        Ok(unsafe { std::fs::File::from_raw_fd(fd) })
    }
    // Callers of this legacy File-only API may close the handle and publish
    // by pathname. Keep it refused on Windows; LedgerWriter, save/seed and
    // checked locks instead use their held Windows authority directly.
    #[cfg(not(unix))]
    pub fn create_new_file_in(&self, _dir: &Path, _name: &str) -> io::Result<std::fs::File> {
        Err(io::Error::other(
            "Ledger creation is unsupported on this platform",
        ))
    }
}

/// Publish an export only after its complete contents are on disk. Resolve
/// the chosen name first so a symlink keeps pointing at the replacement.
pub(crate) fn replace_export(path: &Path, bytes: &[u8], store: Option<&Store>) -> io::Result<()> {
    use std::io::Write;

    let target = match store {
        Some(store) => store.check(path)?,
        None => resolved(path)?,
    };
    let dir = target
        .parent()
        .ok_or_else(|| io::Error::other("The export needs a destination file."))?;
    if !std::fs::metadata(dir)?.is_dir() {
        return Err(io::Error::other("The export destination has no parent directory."));
    }
    let temporary = format!(".locust-export-{}.tmp", crate::native::uuid_v4()?);
    let sibling = dir.join(&temporary);
    let old = std::fs::metadata(&target).ok();
    // A new file is made as any program makes one: the person's umask, or on Windows the folder, says who may read it.
    // One that takes an older file's place is given that file's own mode before a word is in it.
    let mut file = match store {
        #[cfg(not(windows))]
        Some(store) if old.is_some() => store.create_new_file_in(dir, &temporary),
        _ => std::fs::OpenOptions::new().write(true).create_new(true).open(&sibling),
    }
    .map_err(|err| io::Error::other(format!("Could not create a temporary file beside the export: {err}")))?;
    #[cfg(unix)]
    let moded = old.as_ref().map_or(Ok(()), |old| file.set_permissions(old.permissions()));
    #[cfg(not(unix))]
    let moded: io::Result<()> = Ok(());
    let written = moded.and_then(|()| file.write_all(bytes)).and_then(|()| file.sync_all());
    drop(file);
    let published = written.and_then(|()| {
        if let Some(store) = store
            && store.check(&target)? != target
        {
            return Err(io::Error::other("The export destination moved while it was being saved."));
        }
        #[cfg(windows)]
        if old.is_some() && crate::store_windows::take_the_place_of(&target, &sibling) {
            return Ok(());
        }
        std::fs::rename(&sibling, target)
    });
    if published.is_err() {
        let _ = std::fs::remove_file(sibling);
    }
    published
}

/// Every file `Store::seeded_json` copies from Electron's folder the first time the Rust app touches it: people.rs
/// (teammates, memories), folders.rs, routines.rs, approval_rule_store.rs, references.rs, workspace_settings.rs
/// (appearance), session_import.rs and runtime_terminal.rs (terminal imports), folder_confirmation.rs (cautions).
/// A file newly given to `seeded_json` belongs here too, or seeding again leaves it stale.
pub const SEEDED_FILES: [&str; 9] = [
    "teammates.json",
    "memories.json",
    "folders.json",
    "routines.json",
    "approval-rules.json",
    "conversation-references.json",
    "appearance.json",
    "terminal-imports.json",
    "folder-cautions.json",
];

/// Settings the Rust app reads from its own folder without ever seeding them (the door's switches, "Let apps see your
/// conversations", and the apps let in from anywhere): only seeding again carries them over, or they stay Off. Neither
/// holds a sign-in: remote-mcp.json keeps only hashes of an app's keys, never a key. Sign-in, token, key and account
/// files (own-models.json, agent-accounts, teammate-keys.json) are not here and are never copied.
pub const SEEDED_SETTINGS: [&str; 2] = ["locust-mcp.json", "remote-mcp.json"];

/// What `Store::reseed_from_electron` did, file by file. A pet Electron has is named `pets/<id>`.
#[derive(Debug, Default, PartialEq)]
pub struct Reseeded {
    /// Copied fresh from Electron's folder.
    pub copied: Vec<String>,
    /// The Rust copies those replaced, each now in `aside`.
    pub moved_aside: Vec<String>,
    /// `<root>/seeded-before-<stamp>/`, when anything was moved there.
    pub aside: Option<PathBuf>,
    /// Already the same as Electron's: left as they are.
    pub unchanged: Vec<String>,
    /// Not copied, and why; the Rust copy of each is untouched.
    pub skipped: Vec<(String, String)>,
}

impl Store {
    /// Seed again from Electron (Cutover 1): each of `SEEDED_FILES` and `SEEDED_SETTINGS` that Electron's folder has,
    /// readable and JSON, replaces the Rust copy, and the replaced copy is moved into `<root>/seeded-before-<stamp>/`,
    /// never deleted. Every Electron file is read and checked before anything is replaced; one that cannot be read or
    /// is not JSON leaves its Rust copy as it is. The pets Electron's `pets/` folder holds (the looks the teammates
    /// chose) are carried the same way, a whole pet at a time, each held to the rules a pet read here is held to.
    /// Electron's folder is only read. Refused while an engine holds this data folder,
    /// which would write its own copies back over these.
    #[cfg(windows)]
    pub fn reseed_from_electron(&self, _stamp:&str)->Result<Reseeded,String>{
        // The multi-file aside move and pet directory replacement have not
        // received a held-handle road. Do not even open their old path lock.
        Err("Seeding again requires checked data replacement on Windows. Nothing was changed.".into())
    }
    #[cfg(not(windows))]
    pub fn reseed_from_electron(&self, stamp: &str) -> Result<Reseeded, String> {
        use std::io::{Read, Write};
        const LIMIT: usize = 2 * 1024 * 1024;
        if stamp.is_empty() || !stamp.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err("Invalid stamp for the folder the old copies go to".into());
        }
        std::fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.check(&self.root.join(crate::engine_process::LOCK)).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        // flock(LOCK_EX | LOCK_NB) on Unix, LockFileEx on Windows; let go when `lock` drops.
        if lock.try_lock().is_err() {
            return Err("Locust is running on this data folder. Quit it, then seed again.".into());
        }
        let lock = crate::shared_write::Locked::new(lock);
        let mut done = Reseeded::default();
        let mut fresh = Vec::new();
        for name in SEEDED_FILES.into_iter().chain(SEEDED_SETTINGS) {
            let mut body = Vec::new();
            let read = std::fs::File::open(self.electron.join(name))
                .and_then(|file| file.take(LIMIT as u64 + 1).read_to_end(&mut body));
            let why = match read {
                Err(e) if e.kind() == io::ErrorKind::NotFound => "Electron's folder has none".to_owned(),
                Err(e) => format!("Electron's copy could not be read ({e})"),
                Ok(_) if body.len() > LIMIT => "Electron's copy is too large".to_owned(),
                Ok(_) => match serde_json::from_slice::<serde_json::Value>(&body) {
                    Ok(_) => {
                        fresh.push((name, body));
                        continue;
                    }
                    Err(e) => format!("Electron's copy is not JSON ({e})"),
                },
            };
            done.skipped.push((name.to_owned(), why));
        }
        for (name, body) in fresh {
            // None: already the same; Some(moved_aside): copied.
            let outcome = (|| -> Result<Option<bool>, String> {
                let path = self.check(&self.root.join(name)).map_err(|e| e.to_string())?;
                let old = match std::fs::read(&path) {
                    Ok(old) if old == body => return Ok(None),
                    Ok(_) => true,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                    Err(e) => return Err(format!("the Rust copy could not be read ({e})")),
                };
                let tmp = format!("{name}.{}.seeding", crate::native::uuid_v4().map_err(|e| e.to_string())?);
                let mut file = self.create_new_file_in(&self.root, &tmp).map_err(|e| e.to_string())?;
                let written = file.write_all(&body).and_then(|()| file.sync_all());
                let tmp = self.root.join(tmp);
                let kept = (|| -> Result<(), String> {
                    written.map_err(|e| e.to_string())?;
                    if old {
                        let aside = self
                            .check(&self.root.join(format!("seeded-before-{stamp}")))
                            .map_err(|e| e.to_string())?;
                        std::fs::create_dir_all(&aside).map_err(|e| e.to_string())?;
                        let to = aside.join(name);
                        if to.symlink_metadata().is_ok() {
                            return Err(format!("{} already holds one", aside.display()));
                        }
                        std::fs::rename(&path, &to).map_err(|e| e.to_string())?;
                        done.aside = Some(aside);
                    }
                    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
                })();
                if kept.is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
                kept.map(|()| Some(old))
            })();
            match outcome {
                Ok(None) => done.unchanged.push(name.to_owned()),
                Ok(Some(moved)) => {
                    if moved {
                        done.moved_aside.push(name.to_owned());
                    }
                    done.copied.push(name.to_owned());
                }
                Err(why) => done.skipped.push((name.to_owned(), why)),
            }
        }
        self.reseed_pets(stamp, &mut done);
        drop(lock);
        Ok(done)
    }

    /// The pets Electron's `pets/` folder holds, copied into this one's: one that reads (its pet.json and its sheet are
    /// checked by `PetLibrary`, links and oversize refused) and differs from the Rust copy replaces it, the Rust pet
    /// moved into `<aside>/pets/<id>`; one already the same is left alone. A pet only Rust has stays.
    #[cfg(not(windows))]
    fn reseed_pets(&self, stamp: &str, done: &mut Reseeded) {
        use crate::bot_spec::PetSource;
        use crate::pet_library::{PET_JSON_MAX, PetLibrary};
        let theirs = self.electron.join("pets");
        let library = |root: PathBuf| PetLibrary::new(root, self.root.join("pets-bundled"), None, None);
        let from = library(theirs.clone());
        for pet in from.list().into_iter().filter(|pet| pet.source == PetSource::Gallery) {
            let name = format!("pets/{}", pet.id);
            let outcome = (|| -> Result<Option<bool>, String> {
                let (sheet, _) = from.sheet(PetSource::Gallery, &pet.id)?;
                let meta_path = theirs.join(&pet.id).join("pet.json");
                let meta = match std::fs::symlink_metadata(&meta_path) {
                    Ok(info) if info.is_file() && info.len() <= PET_JSON_MAX => std::fs::read(&meta_path).map_err(|e| e.to_string())?,
                    _ => return Err("Electron's pet.json is not a plain file of a pet's size".into()),
                };
                let ours = self.check(&self.root.join("pets")).map_err(|e| e.to_string())?;
                let path = self.check(&ours.join(&pet.id)).map_err(|e| e.to_string())?;
                let old = match std::fs::symlink_metadata(&path) {
                    Ok(info) if info.is_dir() => {
                        if std::fs::read(path.join("pet.json")).ok().as_deref() == Some(meta.as_slice())
                            && std::fs::read(path.join("spritesheet.webp")).ok().as_deref() == Some(sheet.as_slice())
                        {
                            return Ok(None);
                        }
                        true
                    }
                    Ok(_) => return Err("the Rust copy is not a folder".into()),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                    Err(e) => return Err(format!("the Rust copy could not be read ({e})")),
                };
                std::fs::create_dir_all(&ours).map_err(|e| e.to_string())?;
                let incoming = ours.join(format!(".incoming-{}-{}", pet.id, crate::native::uuid_v4().map_err(|e| e.to_string())?));
                let kept = (|| -> Result<(), String> {
                    std::fs::create_dir(&incoming).map_err(|e| e.to_string())?;
                    let write = |file: &str, bytes: &[u8]| -> Result<(), String> {
                        use std::io::Write;
                        let mut file = std::fs::File::create_new(incoming.join(file)).map_err(|e| e.to_string())?;
                        file.write_all(bytes).and_then(|()| file.sync_all()).map_err(|e| e.to_string())
                    };
                    write("spritesheet.webp", &sheet)?;
                    write("pet.json", &meta)?;
                    if old {
                        let aside = self
                            .check(&self.root.join(format!("seeded-before-{stamp}")).join("pets"))
                            .map_err(|e| e.to_string())?;
                        std::fs::create_dir_all(&aside).map_err(|e| e.to_string())?;
                        let to = aside.join(&pet.id);
                        if to.symlink_metadata().is_ok() {
                            return Err(format!("{} already holds one", aside.display()));
                        }
                        std::fs::rename(&path, &to).map_err(|e| e.to_string())?;
                        done.aside = Some(self.root.join(format!("seeded-before-{stamp}")));
                    }
                    std::fs::rename(&incoming, &path).map_err(|e| e.to_string())
                })();
                if kept.is_err() {
                    let _ = std::fs::remove_dir_all(&incoming);
                }
                kept.map(|()| Some(old))
            })();
            match outcome {
                Ok(None) => done.unchanged.push(name),
                Ok(Some(moved)) => {
                    if moved {
                        done.moved_aside.push(name.clone());
                    }
                    done.copied.push(name);
                }
                Err(why) => done.skipped.push((name, why)),
            }
        }
    }
}

#[cfg(test)]
#[path = "store_reseed_tests.rs"]
mod reseed_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<std::ffi::OsString> + 'a {
        move |name| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| v.into())
    }

    #[test]
    fn a_copy_on_its_own_data_never_reads_the_real_electron_folder() {
        let real = PathBuf::from("/Users/someone/Library/Application Support/@teammate/desktop");
        // The real app: Electron's folder and its own beside it.
        assert_eq!(
            local_folders(env(&[]), Some(real.clone())),
            Some((PathBuf::from("/Users/someone/Library/Application Support/@teammate/desktop-native"), real.clone()))
        );
        // A copy: its Electron data is inside the copy, whatever HOME says.
        let (root, electron) = local_folders(env(&[("LOCUST_NATIVE_DATA", "/copy/rust")]), Some(real.clone())).unwrap();
        assert_eq!((root, electron.clone()), (PathBuf::from("/copy/rust"), PathBuf::from("/copy/rust/electron")));
        assert!(!electron.starts_with(&real));
        // A copy seeded with an Electron folder of its own names it.
        let pair = local_folders(env(&[("LOCUST_NATIVE_DATA", "/copy/rust"), ("LOCUST_ELECTRON_DATA", "/copy/electron")]), Some(real.clone()));
        assert_eq!(pair, Some((PathBuf::from("/copy/rust"), PathBuf::from("/copy/electron"))));
        // An empty variable counts as unset, as Electron reads it.
        assert_eq!(local_folders(env(&[("LOCUST_NATIVE_DATA", "")]), Some(real.clone())).unwrap().1, real);
    }

    fn store_for(electron: &Path, codex: Vec<PathBuf>) -> Store {
        // A store rooted somewhere harmless, to ask `check` about other paths.
        let root = electron.parent().unwrap().join("native-ok");
        Store::with_codex(root, electron.to_path_buf(), codex).unwrap()
    }
    #[test]
    fn rejects_electron_descendants_and_symlink_aliases() {
        let temp = std::env::temp_dir().join(format!("locust-guard-{}", std::process::id()));
        let electron = temp.join("electron");
        std::fs::create_dir_all(&electron).unwrap();
        let store = store_for(&electron, vec![]);
        assert!(store.check(&electron).is_err());
        assert!(store.check(&electron.join("new/../ledger")).is_err());
        assert!(store.check(&temp.join("electron-native")).is_ok());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&electron, temp.join("alias")).unwrap();
            assert!(store.check(&temp.join("alias/new")).is_err());
        }
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn codex_homes_are_refused_with_folders_inside_and_symlink_aliases() {
        let temp = std::env::temp_dir().join(format!("locust-codexguard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        let electron = temp.join("electron");
        let home = temp.join("home");
        let codex = home.join(".codex");
        let custom = temp.join("custom-codex-home");
        for d in [&electron, &codex, &custom] {
            std::fs::create_dir_all(d).unwrap();
        }
        // `~/.codex` comes from HOME, and CODEX_HOME when set (both; empty or relative values are ignored).
        assert_eq!(
            codex_homes(Some(home.clone().into()), Some(custom.clone().into())),
            vec![codex.clone(), custom.clone()]
        );
        assert_eq!(
            codex_homes(Some(home.clone().into()), None),
            vec![codex.clone()]
        );
        assert!(codex_homes(Some("".into()), Some("relative".into())).is_empty());
        let homes = codex_homes(Some(home.clone().into()), Some(custom.clone().into()));
        // LOCUST_NATIVE_DATA pointing at either folder, or anywhere inside, cannot become a native root.
        for bad in [
            codex.clone(),
            codex.join("mission-ledger"),
            codex.join("a/b/../c"),
            custom.clone(),
            custom.join("sessions"),
        ] {
            let error = Store::with_codex(bad.clone(), electron.clone(), homes.clone())
                .err()
                .map(|e| e.to_string());
            assert!(
                error.as_deref().is_some_and(|e| e.contains("Codex")),
                "{}: {error:?}",
                bad.display()
            );
        }
        #[cfg(unix)]
        {
            // Symlink aliases resolving there are refused too (to the folder, to a folder inside it).
            std::fs::create_dir_all(codex.join("inner")).unwrap();
            std::os::unix::fs::symlink(&codex, temp.join("alias-codex")).unwrap();
            std::os::unix::fs::symlink(codex.join("inner"), temp.join("alias-inner")).unwrap();
            std::os::unix::fs::symlink(&custom, temp.join("alias-custom")).unwrap();
            for bad in [
                temp.join("alias-codex"),
                temp.join("alias-codex/x"),
                temp.join("alias-inner"),
                temp.join("alias-custom/y"),
            ] {
                assert!(
                    Store::with_codex(bad.clone(), electron.clone(), homes.clone()).is_err(),
                    "{}",
                    bad.display()
                );
            }
        }
        // A sibling that merely shares a prefix is fine, and so is the default `<electron>-native`.
        assert!(
            Store::with_codex(home.join(".codex-native"), electron.clone(), homes.clone()).is_ok()
        );
        assert!(
            Store::with_codex(
                temp.join("electron-native"),
                electron.clone(),
                homes.clone()
            )
            .is_ok()
        );
        // The ledger directory and every write path inherit the refusal.
        let store = Store::with_codex(temp.join("native"), electron, homes).unwrap();
        assert!(store.write_path("ok").is_ok());
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn local_store_refuses_the_real_codex_home_from_the_environment() {
        // The default build of the store reads HOME and CODEX_HOME itself: `Store::new` refuses what they name.
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap();
        let electron =
            std::env::temp_dir().join(format!("locust-env-electron-{}", std::process::id()));
        std::fs::create_dir_all(&electron).unwrap();
        let error = Store::new(home.join(".codex").join("mission-ledger"), electron.clone())
            .err()
            .map(|e| e.to_string());
        assert!(
            error.as_deref().is_some_and(|e| e.contains("Codex")),
            "{error:?}"
        );
        std::fs::remove_dir_all(electron).unwrap();
    }
}
