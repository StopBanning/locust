//! Conversations Electron starts, or goes on writing, while this app runs (Colin's ask 78, 17-18 Dec 2026).
//!
//! Electron's window hears of a conversation it did not start from its own host, which announces each start it makes
//! (`mission-started`, App.tsx:3444-3455 at 3f8b2e0b2); the engine's start feed is this app's same announcement
//! ([`crate::engine_api::conversation_starts_changed`]). Electron's process writes its own ledger folder, which this app
//! only reads ([`crate::native::electron_ledger_dir`]), and nothing announces those writes here. So the folder is
//! looked at, and a conversation new to it, or one written into since the last look, goes out on that same feed: the
//! window reads its list again, as for a start of its own, and the list puts each conversation where its last record
//! puts it (mission-history.ts:801, `lastUpdatedAt` descending) and says whether its turn still runs.
//!
//! Electron keeps one file per turn: `createMission` makes it with its first record (mission-store index.ts:2035-2060)
//! and every later record of the turn is appended to it, a turn added to an older conversation being a new file that
//! continues it (codex-mission.ts:2996-3030, `continuesFrom`). An append leaves the folder's own time where it was, so a
//! look takes each file's length and modified time: metadata only, never a file's contents. What changed is read by
//! the list itself, which reads again only the files whose length or time moved (history_cache.rs).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// How often the folder is looked at: the pace the shared engine's client reads the engine at (engine_process.rs
/// `READ_EVERY`), well inside the 10 s Electron gives itself to notice a file another program wrote
/// (routine-file-watch.ts:30-34, `POLL_MS`).
const EVERY: Duration = Duration::from_millis(500);
/// After this many looks that found nothing (half a minute), the folder is looked at four times less often until something
/// changes: each look asks for the size and time of every conversation there is, all day, Electron running or not.
const QUIET_LOOKS: u32 = 60;

/// A conversation file as a look sees it: its length and modified time.
type Stamp = (u64, Option<SystemTime>);

/// What the last look at the folder found.
#[derive(Default)]
pub(crate) struct Seen {
    dir: Option<PathBuf>,
    files: HashMap<String, Stamp>,
}

impl Seen {
    /// Looks at `dir`; true when it holds a conversation with a record in it that the last look at the same folder
    /// did not, or one whose file changed since. A first look, or a look at another folder (the store moved), only
    /// takes what is there.
    pub(crate) fn look(&mut self, dir: Option<PathBuf>) -> bool {
        if dir != self.dir {
            self.files = dir.as_deref().map(stamps).unwrap_or_default();
            self.dir = dir;
            return false;
        }
        let Some(dir) = self.dir.as_deref() else { return false };
        let files = stamps(dir);
        // A file still empty is not yet a conversation: its first record is (mission-store index.ts:2048-2051).
        let changed = files.iter().any(|(id, stamp)| stamp.0 > 0 && self.files.get(id) != Some(stamp));
        self.files = files;
        changed
    }
}

/// Each conversation file in the folder, by id, with its length and modified time, from the folder's listing alone.
fn stamps(dir: &Path) -> HashMap<String, Stamp> {
    let mut files = HashMap::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".jsonl")) else { continue };
        if let Ok(meta) = entry.metadata()
            && meta.is_file()
        {
            files.insert(id.to_owned(), (meta.len(), meta.modified().ok()));
        }
    }
    files
}

static WATCHING: std::sync::Once = std::sync::Once::new();

fn pace(every: Duration, quiet: u32) -> Duration {
    if quiet < QUIET_LOOKS { every } else { every * 4 }
}

fn watch_loop(
    mut seen: Seen,
    every: Duration,
    dir: impl Fn() -> Option<PathBuf>,
    on_change: impl Fn(),
    stop: impl Fn() -> bool,
) {
    let mut quiet = 0u32;
    while !stop() {
        std::thread::sleep(pace(every, quiet));
        if stop() {
            return;
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if seen.look(dir()) {
                quiet = 0;
                on_change();
            } else {
                quiet = quiet.saturating_add(1);
            }
        }));
    }
}

/// Starts the looks, once per process, when a window gives its wake. The first look is taken here, before this
/// returns, so a conversation written after it is new to the second.
pub(crate) fn watch() {
    WATCHING.call_once(|| {
        let mut seen = Seen::default();
        seen.look(crate::native::electron_ledger_dir());
        let _ = std::thread::Builder::new().name("other-app-starts".into()).spawn(move || {
            watch_loop(
                seen,
                EVERY,
                crate::native::electron_ledger_dir,
                crate::engine_api::conversation_starts_changed,
                || false,
            );
        });
    });
}

#[cfg(test)]
#[path = "other_app_starts_tests.rs"]
mod tests;
