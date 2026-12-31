//! A bounded, process-shared mutation gate for Native's own durable indexes.
//! The lock file is never removed: two processes must lock the same file, not
//! two different files with the same name. An open descriptor holds the lock,
//! which the OS gives up on close or process death.
use crate::store::Store;
use std::fs::{File, TryLockError};
#[cfg(not(windows))]
use std::fs::OpenOptions;
#[cfg(not(windows))]
use std::io;
use std::time::{Duration, Instant};

/// A file held under its lock. Letting go unlocks it, rather than leaving that to the file closing: a program Locust is
/// starting at that moment holds a copy of every open file until it is running, and the lock would look taken for as
/// long ("Another Locust…" with no other Locust there).
#[cfg(windows)]
pub(crate) type LockFile=crate::store_windows::Held;
#[cfg(not(windows))]
pub(crate) type LockFile=File;

/// What a save says when another one holds the file.
pub const SAVED_ELSEWHERE: &str = "Another Locust is saving this data. Nothing was changed; please try again.";

#[derive(Debug)]
pub struct Locked(LockFile);

impl Locked {
    /// `file` is already locked by the caller, or is locked through this later.
    pub(crate) fn new(file: impl Into<LockFile>) -> Self { Self(file.into()) }
    /// A successful exec inherited this exact locked file description. Close
    /// our copy without explicitly unlocking the child's. This is only for
    /// update handoff; ordinary writers always unlock in Drop.
    #[cfg(any(target_os="macos",target_os="linux"))]
    pub(crate) fn handoff(self) {
        let held=std::mem::ManuallyDrop::new(self);
        // SAFETY: bypass Locked's destructor, move the owned File once and
        // close it normally; the child retains its own open descriptor.
        drop(unsafe{std::ptr::read(&held.0)});
    }
}
impl Drop for Locked {
    fn drop(&mut self) { let _ = self.0.unlock(); }
}
impl std::ops::Deref for Locked {
    type Target = File;
    fn deref(&self) -> &File { &self.0 }
}
impl std::ops::DerefMut for Locked {
    fn deref_mut(&mut self) -> &mut File { &mut self.0 }
}

/// The lock file beside an index. Creation uses Store's anchored writer; an
/// existing file is opened without creating or truncating anything.
pub(crate) fn open(store: &Store, name: &str) -> Result<LockFile, String> {
    open_at(store, store.root(), name)
}

/// A bounded index may give each member its own operation lock in a
/// dedicated directory; keep the same checked creation and OS lock.
pub(crate) fn open_at(store: &Store, dir: &std::path::Path, name: &str) -> Result<LockFile, String> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')) {
        return Err("Invalid data lock name. Nothing was changed.".into());
    }
    let leaf = format!("{name}.lock");
    let path = dir.join(&leaf);
    let safe = store.check(&path).map_err(|e| e.to_string())?;
    if safe != path {
        return Err("The data lock moved. Nothing was changed.".into());
    }
    #[cfg(windows)]
    {
        return crate::store_windows::open_lock(store,dir,&leaf).map_err(|e|e.to_string());
    }
    #[cfg(not(windows))]
    {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = match options.open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            match store.create_new_file_in(dir, &leaf) {
                Ok(file) => drop(file),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.to_string()),
            }
            options.open(&path).map_err(|e| e.to_string())?
        }
        Err(e) => return Err(e.to_string()),
    };
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    store.check_open_file(&file).map_err(|e| e.to_string())?;
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    if !file.metadata().map_err(|e| e.to_string())?.is_file() || store.check(&path).map_err(|e| e.to_string())? != path {
        return Err("The data lock moved. Nothing was changed.".into());
    }
    Ok(file)
    }
}

/// The same gate for an index that is known by its folder alone: `<dir>/<name>.lock`, held by one program, and one
/// thread of it, at a time. A caller that cannot get it in ten seconds changes nothing.
pub(crate) fn hold(dir: &std::path::Path, name: &str) -> Result<Locked, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).mode(0o600);
    }
    let file = options.open(dir.join(format!("{name}.lock"))).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Locked::new(file)),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Err(TryLockError::WouldBlock) => return Err(SAVED_ELSEWHERE.into()),
            Err(TryLockError::Error(e)) => return Err(e.to_string()),
        }
    }
}

/// Immediate variant for repairing an empty legacy seed: no wait during a
/// read. When another process is changing the index, leave it alone.
pub(crate) fn try_lock(store: &Store, name: &str) -> Result<Locked, String> {
    try_lock_at(store, store.root(), name)
}

pub(crate) fn try_lock_at(store: &Store, dir: &std::path::Path, name: &str) -> Result<Locked, String> {
    let file = open_at(store, dir, name)?;
    match file.try_lock() {
        Ok(()) => Ok(Locked::new(file)),
        Err(TryLockError::WouldBlock) => Err(SAVED_ELSEWHERE.into()),
        Err(TryLockError::Error(e)) => Err(e.to_string()),
    }
}

#[cfg(test)]
thread_local! {
    static ON_CONTENTION: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
pub(crate) fn on_contention_for_test(callback: impl FnOnce() + 'static) {
    ON_CONTENTION.with(|hook| *hook.borrow_mut() = Some(Box::new(callback)));
}
#[cfg(test)]
fn tell_contention_for_test() {
    if let Some(hook) = ON_CONTENTION.with(|hook| hook.borrow_mut().take()) { hook(); }
}

/// Move a file of ours that cannot be read out of the way, whole and under a name of its own, so what it guarded can go
/// on. A link in its place is left alone. `still` looks once nobody else can write it: another window may have put a
/// good one there since the person was shown the bad one.
pub(crate) fn set_aside(store: &Store, name: &str, still: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let _gate = lock(store, name)?;
    still()?;
    let path = store.root().join(name);
    if store.check(&path).map_err(|e| e.to_string())? != path || !std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?.is_file() {
        return Err("The saved file is not one Locust wrote. Nothing was changed.".into());
    }
    std::fs::rename(&path, store.root().join(format!("{name}.unreadable-{}", crate::native::uuid_v4().map_err(|e| e.to_string())?))).map_err(|e| e.to_string())
}

/// Only mutation paths call this; do not acquire it from a paint or an index
/// read. A caller that cannot get the gate in two seconds changes nothing.
pub(crate) fn lock(store: &Store, name: &str) -> Result<Locked, String> {
    let file = open(store, name)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Locked::new(file)),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                #[cfg(test)]
                tell_contention_for_test();
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(TryLockError::WouldBlock) => return Err(SAVED_ELSEWHERE.into()),
            Err(TryLockError::Error(e)) => return Err(e.to_string()),
        }
    }
}
