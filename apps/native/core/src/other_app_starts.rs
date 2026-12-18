//! Conversations Electron starts while this app runs (Colin's ask 78, 17 Dec 2026).
//!
//! Electron's window hears of a conversation it did not start from its own host, which announces each start it makes
//! (`mission-started`, App.tsx:3444-3455 at 3f8b2e0b2); the engine's start feed is this app's same announcement
//! ([`crate::engine_api::conversation_starts_changed`]). Electron's process writes its own ledger folder, which this app
//! only reads ([`crate::native::electron_ledger_dir`]), and nothing announces those starts here. So the folder is
//! looked at, and a conversation new to it goes out on that same feed: the window reads its list again, as for a start
//! of its own.
//!
//! A look reads the folder's own modified time, and lists it only when that moved or a file in it was still empty: a
//! conversation's file is made empty and given its first record after (mission-store index.ts:2048-2051).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How often the folder is looked at: the pace the shared engine's client reads the engine at (engine_process.rs
/// `READ_EVERY`), well inside the 10 s Electron gives itself to notice a file another program wrote
/// (routine-file-watch.ts:30-34, `POLL_MS`).
const EVERY: Duration = Duration::from_millis(500);

/// What the last look at the folder found.
#[derive(Default)]
pub(crate) struct Seen {
    dir: Option<PathBuf>,
    modified: Option<SystemTime>,
    ids: HashSet<String>,
    empty: bool,
}

impl Seen {
    /// Looks at `dir`; true when it holds a conversation with a record in it that the last look at the same folder
    /// did not. A first look, or a look at another folder (the store moved), only takes what is there.
    pub(crate) fn look(&mut self, dir: Option<PathBuf>) -> bool {
        if dir != self.dir {
            self.modified = modified(dir.as_deref());
            (self.ids, self.empty) = dir.as_deref().map(conversations).unwrap_or_default();
            self.dir = dir;
            return false;
        }
        let Some(dir) = self.dir.as_deref() else { return false };
        let now = modified(Some(dir));
        if now == self.modified && !self.empty {
            return false;
        }
        self.modified = now;
        let (ids, empty) = conversations(dir);
        let new = ids.iter().any(|id| !self.ids.contains(id));
        (self.ids, self.empty) = (ids, empty);
        new
    }
}

fn modified(dir: Option<&Path>) -> Option<SystemTime> {
    std::fs::metadata(dir?).ok()?.modified().ok()
}

/// The conversations in the folder that have a record, and whether any file there is still empty.
fn conversations(dir: &Path) -> (HashSet<String>, bool) {
    let mut ids = HashSet::new();
    let mut empty = false;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".jsonl")) else { continue };
        match entry.metadata() {
            Ok(meta) if meta.is_file() && meta.len() > 0 => {
                ids.insert(id.to_owned());
            }
            Ok(meta) if meta.is_file() => empty = true,
            _ => {}
        }
    }
    (ids, empty)
}

static WATCHING: std::sync::Once = std::sync::Once::new();

/// Starts the looks, once per process, when a window gives its wake. The first look is taken here, before this
/// returns, so a conversation written after it is new to the second.
pub(crate) fn watch() {
    WATCHING.call_once(|| {
        let mut seen = Seen::default();
        seen.look(crate::native::electron_ledger_dir());
        let _ = std::thread::Builder::new().name("other-app-starts".into()).spawn(move || loop {
            std::thread::sleep(EVERY);
            if seen.look(crate::native::electron_ledger_dir()) {
                crate::engine_api::conversation_starts_changed();
            }
        });
    });
}

#[cfg(test)]
#[path = "other_app_starts_tests.rs"]
mod tests;
