//! File-backed drawing inputs are sampled at picks and polls, never by a draw callback.
//! Stamps keep repeated polls from rereading their bytes. Presses that write continue
//! to validate the current record separately from what the window last drew.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(PartialEq, Eq)]
enum Stamp {
    Present {
        len: u64,
        modified: Option<SystemTime>,
        #[cfg(unix)]
        identity: (u64, u64, i64, i64),
    },
    Missing(ErrorKind),
}

impl Stamp {
    fn at(path: &Path) -> Self {
        let meta = match path.metadata() {
            Ok(meta) => meta,
            Err(error) => return Self::Missing(error.kind()),
        };
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self::Present {
            len: meta.len(),
            modified: meta.modified().ok(),
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
        }
    }
}

pub(super) struct DiskValue<T> {
    input: Vec<(PathBuf, Stamp)>,
    value: T,
    #[cfg(test)]
    pub(super) reads: usize,
}

impl<T: Default> Default for DiskValue<T> {
    fn default() -> Self {
        Self {
            input: Vec::new(),
            value: T::default(),
            #[cfg(test)]
            reads: 0,
        }
    }
}

impl<T> DiskValue<T> {
    pub(super) fn value(&self) -> &T { &self.value }

    pub(super) fn refresh(&mut self, paths: &[PathBuf], read: impl FnOnce() -> T) -> bool {
        let input: Vec<_> = paths.iter().map(|path| (path.clone(), Stamp::at(path))).collect();
        if self.input == input {
            return false;
        }
        self.value = read();
        self.input = input;
        #[cfg(test)]
        { self.reads += 1; }
        true
    }
}

pub(super) fn profile_paths(store: &locust_core::store::Store, relative: &str) -> [PathBuf; 2] {
    [store.root().join(relative), store.electron().join(relative)]
}

pub(super) const LESSONS_FILE: &str = "tune-lessons.json";
