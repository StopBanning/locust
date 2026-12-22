//! Machine ownership survives a restart; a display name alone is never a receipt.
use super::{valid_name, valid_repo};
use crate::cloud_turns::cloud_task_dir;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX: u64 = 4 * 1024 * 1024;
const UNREADABLE: &str =
    "The cloud computer receipts could not be read. No new computer was started.";
const UNWRITABLE: &str = "The cloud computer receipts could not be saved.";
pub(super) const PENDING: &str = "An earlier cloud computer start has no confirmed receipt. Check your existing computers before starting another.";

pub(super) struct ReceiptFile(PathBuf);
struct ReceiptLock(File);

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
    pub(super) pending: bool,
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
                file.write(&owned, false, &BTreeMap::new())?;
                drop(lock);
                Ok((file, owned))
            }
            Err(_) => Err(UNREADABLE.into()),
        }
    }

    fn lock(&self) -> Result<ReceiptLock, String> {
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.0.with_extension("receipts-lock"))
            .map_err(|_| UNWRITABLE)?;
        lock.try_lock()
            .map_err(|_| "Cloud computer receipts are busy. Try again.".to_owned())?;
        Ok(ReceiptLock(lock))
    }

    pub(super) fn update(&self) -> Result<ReceiptUpdate<'_>, String> {
        let lock = self.lock()?;
        let (owned, pending, accounts) = self.read().map_err(|_| UNREADABLE)?;
        Ok(ReceiptUpdate {
            file: self,
            _lock: lock,
            owned,
            pending,
            accounts,
        })
    }

    pub(super) fn read(
        &self,
    ) -> io::Result<(BTreeMap<String, String>, bool, BTreeMap<String, u64>)> {
        let root = read_json(&self.0)?;
        if root["version"].as_u64() != Some(1) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let pending = root["pending"]
            .as_bool()
            .ok_or(io::ErrorKind::InvalidData)?;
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
        Ok((owned, pending, accounts))
    }

    fn write(
        &self,
        owned: &BTreeMap<String, String>,
        pending: bool,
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
            let bytes =
                json!({ "version": 1, "owned": owned, "pending": pending, "accounts": accounts })
                    .to_string();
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
    pub(super) fn save(&self, pending: bool) -> Result<(), String> {
        self.file.write(&self.owned, pending, &self.accounts)
    }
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
