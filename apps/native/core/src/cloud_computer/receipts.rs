//! Machine ownership survives a restart; a display name alone is never a receipt.
use super::{valid_name, valid_repo};
use crate::cloud_turns::cloud_task_dir;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const MAX: u64 = 4 * 1024 * 1024;
pub(crate) const UNREADABLE: &str =
    "The cloud computer receipts could not be read. No new computer was started.";
pub(super) const UNWRITABLE: &str = "The cloud computer receipts could not be saved.";
pub(super) const PENDING: &str = "An earlier cloud computer start has no confirmed receipt. Check your existing computers before starting another.";

pub(super) struct ReceiptFile(PathBuf);
pub(super) struct ReceiptLock(File);

pub(super) struct RepoOperation {
    // Release the OS lock before waking the next waiter in our process.
    _file: ReceiptLock,
    _local: LocalOperation,
}

struct LocalOperation(PathBuf);

static LOCAL_OPERATIONS: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
static LOCAL_CHANGED: Condvar = Condvar::new();

#[cfg(test)]
static LOCAL_WAITERS: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

impl LocalOperation {
    fn try_once(path: PathBuf) -> Option<Self> {
        let mut held = LOCAL_OPERATIONS.lock().unwrap_or_else(|e| e.into_inner());
        held.insert(path.clone()).then(|| Self(path))
    }

    fn wait(path: PathBuf, cancelled: &dyn Fn() -> bool) -> Result<Self, String> {
        let mut held = LOCAL_OPERATIONS.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let stopped = cancelled();
            if stopped || !held.contains(&path) {
                #[cfg(test)]
                LOCAL_WAITERS.lock().unwrap().remove(&path);
                if stopped {
                    return Err(crate::cloud_service::CLOSED.into());
                }
                held.insert(path.clone());
                return Ok(Self(path));
            }
            #[cfg(test)]
            LOCAL_WAITERS.lock().unwrap().insert(path.clone());
            held = LOCAL_CHANGED.wait_timeout(held, Duration::from_millis(25))
                .unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

impl Drop for LocalOperation {
    fn drop(&mut self) {
        LOCAL_OPERATIONS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
        LOCAL_CHANGED.notify_all();
    }
}

#[derive(Default)]
struct Pending {
    legacy_global: bool,
    repos: BTreeSet<String>,
}

const BUSY: &str = "Cloud computer receipts are busy. Try again.";

impl Drop for ReceiptLock {
    fn drop(&mut self) {
        // Another process may have forked before exec. Explicitly release the
        // lock rather than relying on the last copy of the descriptor closing.
        let _ = self.0.unlock();
    }
}

pub(super) struct ReceiptUpdate<'a> {
    file: &'a ReceiptFile,
    _lock: ReceiptLock,
    pub(super) owned: BTreeMap<String, String>,
    pending: Pending,
    pub(super) accounts: BTreeMap<String, u64>,
}

impl ReceiptFile {
    pub(super) fn open(
        local: &Path,
        electron: &Path,
    ) -> Result<(Self, BTreeMap<String, String>), String> {
        let parent = fs::canonicalize(local.parent().ok_or(UNREADABLE)?).map_err(|_| UNREADABLE)?;
        if electron
            .parent()
            .and_then(|p| fs::canonicalize(p).ok())
            .as_ref()
            == Some(&parent)
        {
            return Err(UNREADABLE.into());
        }
        let local = parent.join(local.file_name().ok_or(UNREADABLE)?);
        let legacy = legacy_source(electron);
        if legacy.as_ref().is_ok_and(|p| p.as_ref() == Some(&local)) {
            return Err(UNREADABLE.into());
        }
        let file = Self(local);
        // Receipt updates publish by atomic rename. Read existing receipts
        // without waiting for an unrelated in-flight provider operation.
        match file.read() {
            Ok((owned, _, _)) => return Ok((file, owned)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(UNREADABLE.into()),
        }
        let lock = file.lock()?;
        match file.read() {
            Ok((owned, _, _)) => Ok((file, owned)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // Electron main/index.ts:6173–6177 uses userData/cloud-turns.json.
                // Read it only on migration, never replace it or infer from a display name.
                let owned = match legacy.map_err(|_| UNREADABLE)? {
                    Some(source) => legacy_receipts(&source)?,
                    None => BTreeMap::new(),
                };
                file.write(&owned, &Pending::default(), &BTreeMap::new())?;
                drop(lock);
                Ok((file, owned))
            }
            Err(_) => Err(UNREADABLE.into()),
        }
    }

    fn lock(&self) -> Result<ReceiptLock, String> {
        lock_file(&self.0.with_extension("receipts-lock"))
    }

    /// One provider operation per normalized repository; paid work does not
    /// monopolize the shared receipt writer. Never delete lock files, since a
    /// waiter may already hold an open descriptor for that inode.
    #[cfg(test)]
    pub(super) fn operation(&self, repo: &str) -> Result<RepoOperation, String> {
        self.operation_until_cancelled(repo, &|| false)
    }

    pub(super) fn operation_until_cancelled(
        &self, repo: &str, cancelled: &dyn Fn() -> bool,
    ) -> Result<RepoOperation, String> {
        let path = self.operation_path(repo)?;
        let local = LocalOperation::wait(path.clone(), cancelled)?;
        let file = lock_file(&path).map_err(|why| {
            if why == BUSY {
                "This repository’s cloud computer is busy. Try again.".into()
            } else {
                why
            }
        })?;
        if cancelled() {
            return Err(crate::cloud_service::CLOSED.into());
        }
        Ok(RepoOperation {
            _file: file,
            _local: local,
        })
    }

    #[cfg(test)]
    pub(crate) fn operation_waiting(local: &Path, repo: &str) -> bool {
        let local = fs::canonicalize(local).unwrap();
        let key = Self(local).operation_path(repo).unwrap();
        LOCAL_WAITERS.lock().unwrap().contains(&key)
    }

    pub(super) fn operation_if_free(&self, repo: &str) -> Option<RepoOperation> {
        let path = self.operation_path(repo).ok()?;
        let local = LocalOperation::try_once(path.clone())?;
        let file = lock_file(&path).ok()?;
        Some(RepoOperation {
            _file: file,
            _local: local,
        })
    }

    fn operation_path(&self, repo: &str) -> Result<PathBuf, String> {
        if !valid_repo(repo) {
            return Err(UNREADABLE.into());
        }
        let digest = Sha256::digest(repo.to_ascii_lowercase().as_bytes());
        let mut name = self.0.as_os_str().to_owned();
        name.push(format!(".{digest:x}.repo-lock"));
        Ok(PathBuf::from(name))
    }

    pub(super) fn list_receipts(
        &self,
        repo: Option<&str>,
    ) -> io::Result<(BTreeMap<String, String>, bool)> {
        let (owned, held, _) = self.snapshot()?;
        let pending = repo.is_some_and(|repo| {
            held.legacy_global || held.repos.contains(&repo.to_ascii_lowercase())
        });
        Ok((owned, pending))
    }

    pub(super) fn update(&self) -> Result<ReceiptUpdate<'_>, String> {
        let lock = self.lock()?;
        let (owned, pending, accounts) = self.snapshot().map_err(|_| UNREADABLE)?;
        Ok(ReceiptUpdate {
            file: self,
            _lock: lock,
            owned,
            pending,
            accounts,
        })
    }

    /// Most conflicts are short atomic file writes. Wait briefly, not for an
    /// older writer's network timeout or a wedged filesystem.
    pub(super) fn update_wait(&self) -> Result<ReceiptUpdate<'_>, String> {
        let start = Instant::now();
        loop {
            match self.update() {
                Err(why) if why == BUSY && start.elapsed() < Duration::from_secs(2) => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                result => return result,
            }
        }
    }

    pub(super) fn update_to_publish(&self) -> Result<ReceiptUpdate<'_>, String> {
        self.update_wait().map_err(|why| {
            if why == UNREADABLE {
                UNWRITABLE.into()
            } else {
                why
            }
        })
    }

    pub(super) fn read(
        &self,
    ) -> io::Result<(BTreeMap<String, String>, bool, BTreeMap<String, u64>)> {
        let (owned, held, accounts) = self.snapshot()?;
        Ok((
            owned,
            held.legacy_global || !held.repos.is_empty(),
            accounts,
        ))
    }

    fn snapshot(&self) -> io::Result<(BTreeMap<String, String>, Pending, BTreeMap<String, u64>)> {
        let root = read_json(&self.0)?;
        if root["version"].as_u64() != Some(1) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let pending = root["pending"]
            .as_bool()
            .ok_or(io::ErrorKind::InvalidData)?;
        let mut held = Pending::default();
        if let Some(repos) = root.get("pendingRepos") {
            for repo in repos.as_array().ok_or(io::ErrorKind::InvalidData)? {
                let repo = repo.as_str().ok_or(io::ErrorKind::InvalidData)?;
                if !valid_repo(repo)
                    || repo != repo.to_ascii_lowercase()
                    || !held.repos.insert(repo.to_owned())
                {
                    return Err(io::ErrorKind::InvalidData.into());
                }
            }
            if pending == held.repos.is_empty() {
                return Err(io::ErrorKind::InvalidData.into());
            }
        } else {
            // An old unqualified marker is never assumed to mean this repo.
            held.legacy_global = pending;
        }
        let items = root["owned"]
            .as_object()
            .ok_or(io::ErrorKind::InvalidData)?;
        let mut owned = BTreeMap::new();
        for (name, value) in items {
            put(
                &mut owned,
                name,
                value.as_str().ok_or(io::ErrorKind::InvalidData)?,
            )
            .map_err(|_| io::ErrorKind::InvalidData)?;
        }
        let mut accounts = BTreeMap::new();
        if let Some(saved) = root.get("accounts") {
            for (name, value) in saved.as_object().ok_or(io::ErrorKind::InvalidData)? {
                let id = value
                    .as_u64()
                    .filter(|id| *id > 0 && owned.contains_key(name))
                    .ok_or(io::ErrorKind::InvalidData)?;
                accounts.insert(name.clone(), id);
            }
        }
        Ok((owned, held, accounts))
    }

    fn write(
        &self,
        owned: &BTreeMap<String, String>,
        pending: &Pending,
        accounts: &BTreeMap<String, u64>,
    ) -> Result<(), String> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let mut tmp = self.0.as_os_str().to_owned();
        tmp.push(format!(
            ".{}.{}.tmp",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let tmp = PathBuf::from(tmp);
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|_| UNWRITABLE)?;
        let result = (|| -> io::Result<()> {
            let mut root = json!({
                "version": 1, "owned": owned,
                "pending": pending.legacy_global || !pending.repos.is_empty(),
                "accounts": accounts,
            });
            if !pending.repos.is_empty() {
                root["pendingRepos"] = json!(pending.repos);
            }
            let bytes = root.to_string();
            if bytes.len() as u64 > MAX {
                return Err(io::ErrorKind::InvalidData.into());
            }
            output.write_all(bytes.as_bytes())?;
            output.sync_all()?;
            drop(output);
            fs::rename(&tmp, &self.0)?;
            #[cfg(unix)]
            File::open(self.0.parent().ok_or(io::ErrorKind::InvalidData)?)?.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result.map_err(|_| UNWRITABLE.to_owned())
    }
}

impl ReceiptUpdate<'_> {
    pub(super) fn pending(&self, repo: &str) -> bool {
        self.pending.legacy_global || self.pending.repos.contains(&repo.to_ascii_lowercase())
    }

    pub(super) fn claim(&mut self, repo: &str) -> Result<(), String> {
        if self.pending(repo) {
            return Err(PENDING.into());
        }
        self.pending.repos.insert(repo.to_ascii_lowercase());
        self.save()
    }

    /// Never clear an old global marker or another repository's marker.
    pub(super) fn complete(&mut self, repo: &str) -> Result<(), String> {
        if self.pending.legacy_global || !self.pending.repos.remove(&repo.to_ascii_lowercase()) {
            return Err(PENDING.into());
        }
        self.save()
    }

    pub(super) fn save(&self) -> Result<(), String> {
        self.file.write(&self.owned, &self.pending, &self.accounts)
    }
}

fn lock_file(path: &Path) -> Result<ReceiptLock, String> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|_| UNWRITABLE)?;
    lock.try_lock().map_err(|_| BUSY.to_owned())?;
    Ok(ReceiptLock(lock))
}

fn read_json(path: &Path) -> io::Result<Value> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = Vec::new();
    File::open(path)?.take(MAX + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    serde_json::from_slice(&data).map_err(io::Error::other)
}

fn put(owned: &mut BTreeMap<String, String>, name: &str, repo: &str) -> Result<(), String> {
    if !valid_name(name)
        || !valid_repo(repo)
        || owned
            .get(name)
            .is_some_and(|old| !old.eq_ignore_ascii_case(repo))
    {
        return Err(UNREADABLE.into());
    }
    owned.insert(name.into(), repo.to_ascii_lowercase());
    Ok(())
}

// Only an absent entry means first launch. If the file entry does exist,
// resolving it (including a symlink) must succeed before importing it.
fn legacy_source(path: &Path) -> io::Result<Option<PathBuf>> {
    match fs::symlink_metadata(path) {
        Ok(_) => fs::canonicalize(path).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn legacy_receipts(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let root = read_json(path).map_err(|_| UNREADABLE)?;
    let tasks = root["tasks"].as_object().ok_or(UNREADABLE)?;
    root["turns"].as_object().ok_or(UNREADABLE)?;
    // The same tasks as recorded_places, but retain the full owner/repository and
    // the provider identifier, including retained tasks not currently shown in UI.
    let mut owned = BTreeMap::new();
    for (key, task) in tasks {
        if cloud_task_dir(key).is_err() || task["taskId"].as_str().is_some_and(|id| id != key) {
            return Err(UNREADABLE.into());
        }
        put(
            &mut owned,
            task["codespace"].as_str().ok_or(UNREADABLE)?,
            task["repo"].as_str().ok_or(UNREADABLE)?,
        )?;
    }
    Ok(owned)
}

#[cfg(test)]
#[path = "receipts_tests.rs"]
mod tests;
