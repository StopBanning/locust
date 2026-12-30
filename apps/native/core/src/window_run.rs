//! Machine-local receipts for the window process.
use crate::process_identity::{self, Observation, UnixBirth};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub(crate) const DIRECTORY: &str = "window-runs";
const MAX_RECORD_BYTES: u64 = 512;
const CLAIMED: &str = "taken";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    boot: String,
    pid: u32,
    birth: String,
}

pub struct WindowRun {
    store: Store,
    path: PathBuf,
    boot: &'static str,
}

impl WindowRun {
    pub fn start(store: &Store) -> Option<Self> {
        let boot = process_identity::boot_id()?;
        let record = Record {
            boot: boot.into(),
            pid: std::process::id(),
            birth: process_identity::self_unix_birth()?.suffix(),
        };
        let directory = store.root().join(DIRECTORY);
        let name = format!("{}.json", crate::native::uuid_v4().ok()?);
        let bytes = serde_json::to_vec(&record).ok()?;
        store
            .write_new_file_in(&directory, &name, |file| file.write_all(&bytes))
            .ok()?;
        Some(Self {
            store: store.clone(),
            path: directory.join(name),
            boot,
        })
    }

    // A panic must leave the receipt behind, including when it unwinds.
    pub fn close(&self) {
        self.remove(&self.path);
    }

    pub fn take_crashes(&self) -> bool {
        let directory = self.store.root().join(DIRECTORY);
        if !self.in_store(&directory) {
            return false;
        }
        let Ok(entries) = fs::read_dir(directory) else {
            return false;
        };
        let mut found = false;
        for entry in entries.flatten() {
            let path = entry.path();
            // One a window claimed and did not get to remove: it was told already.
            if path.extension().is_some_and(|ext| ext == CLAIMED) {
                self.remove(&path);
                continue;
            }
            if path == self.path || path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let Some((record, birth)) = self.read(&path) else {
                continue;
            };
            if record.boot != self.boot {
                self.remove(&path);
            } else if process_identity::observe(record.pid) == Observation::Gone
                || process_identity::unix_birth(record.pid)
                    .is_some_and(|actual| birth.different(&actual))
            {
                // Only the window that takes the record away gets to announce it.
                found |= self.claim(&path);
            }
        }
        found
    }

    fn in_store(&self, path: &Path) -> bool {
        self.store.check(path).is_ok_and(|checked| checked == path)
    }

    fn remove(&self, path: &Path) {
        if self.in_store(path) {
            let _ = fs::remove_file(path);
        }
    }

    /// Two programs that remove one file at the same moment can both be told it worked (macOS, measured). A rename has
    /// one winner.
    fn claim(&self, path: &Path) -> bool {
        let taken = path.with_extension(CLAIMED);
        let won = self.in_store(path) && fs::rename(path, &taken).is_ok();
        if won {
            self.remove(&taken);
        }
        won
    }

    fn read(&self, path: &Path) -> Option<(Record, UnixBirth)> {
        if !self.in_store(path) {
            return None;
        }
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.open(path).ok()?;
        self.store.check_open_file(&file).ok()?;
        let mut bytes = Vec::new();
        file.take(MAX_RECORD_BYTES + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > MAX_RECORD_BYTES {
            return None;
        }
        let record: Record = serde_json::from_slice(&bytes).ok()?;
        if record.pid == 0
            || i32::try_from(record.pid).is_err()
            || record.boot.len() != 32
            || !record.boot.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let birth = UnixBirth::parse(&record.birth)?;
        Some((record, birth))
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
#[path = "window_run_tests.rs"]
mod tests;
