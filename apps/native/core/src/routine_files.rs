//! FOLDER WATCHERS (main/routine-file-watch.ts, 0.522), for routines that run "when a new file arrives in a folder".
//!
//!   - The first look is a BASELINE: what is in the folder then starts nothing.
//!   - A new file counts once it has STOPPED CHANGING for [`SETTLE_MS`].
//!   - A file a teammate wrote is not an arrival. While any run is live, a file that settles is HELD; each turn's
//!     checkpoint record names what it wrote, and those are let go ([`FileArrivals::wrote`]). What is left once runs
//!     have been quiet for [`RELEASE_MS`] came from someone else.
//!   - At most [`MAX_FIRES_PER_HOUR`] runs an hour, per routine.
//!   - Files arriving together go to ONE run, named together.
//!   - Top level only, no hidden or temporary names, and only inside the project folder.
//!
//! Polled, never a file-system watch, and every look is given the time: tests pass a clock, as `routines/schedule.rs`
//! does. One difference from Electron: a native teammate works in a folder of its own, so each watched routine names
//! the project folder its schedule's folder is inside, rather than one folder for the whole window.
use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};
use crate::store::Store;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

pub const POLL_MS: i64 = 10_000;
pub const SETTLE_MS: i64 = 20_000;
pub const MAX_FIRES_PER_HOUR: usize = 6;
pub const RELEASE_MS: i64 = 15_000;
const MAX_ENTRIES: usize = 2_000;
const MAX_PENDING: usize = 20;
/// The files already run for, all routines together: past it the oldest is let go, or a busy folder would one day fill the
/// record and stop every watcher.
const MAX_CLAIMS: usize = 5_000;
const MOST_BYTES: u64 = 32 * 1024 * 1024;
const HOUR_MS: i64 = 3_600_000;

/// `PASSING`: hidden, Office lock and partly downloaded names.
fn passing(name: &str) -> bool {
    if name.starts_with('.') || name.starts_with("~$") {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    ["tmp", "temp", "crdownload", "part", "partial", "download"]
        .iter()
        .any(|ext| lower.ends_with(&format!(".{ext}")))
}

/// `path.resolve` without touching the disk: `.` and `..` folded away.
fn resolve(base: &Path, rest: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in base.join(rest).components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The watched folder, absolute, when it is inside the project; None otherwise (`watchedPath`).
pub fn watched_path(project: &Path, folder: &str) -> Option<PathBuf> {
    let root = resolve(project, Path::new(""));
    let path = resolve(&root, Path::new(folder));
    (path != root && path.starts_with(&root)).then_some(path)
}

/// One path, the same however it was spelled: Windows does not tell `C:\Work` from `c:\work` (`samePath`). Electron
/// compares exactly everywhere else, macOS included, and so does this.
fn same_path(one: &Path, other: &Path) -> bool {
    if cfg!(windows) {
        one.to_string_lossy().to_lowercase() == other.to_string_lossy().to_lowercase()
    } else {
        one == other
    }
}

/// What step 1 is told, before its own words: the files, by name, inside the folder (`arrivalNote`).
pub fn arrival_note(folder: &str, files: &[String]) -> String {
    let named = named(folder, files);
    if files.len() == 1 {
        format!("A new file just arrived: {named}. This run is for it.")
    } else {
        format!("{} new files just arrived: {named}. This run is for them.", files.len())
    }
}

/// `inbox/a.pdf, inbox/b.pdf`: each file inside its folder, with forward slashes.
pub fn named(folder: &str, files: &[String]) -> String {
    let where_ = folder.replace('\\', "/");
    files.iter().map(|name| format!("{where_}/{name}")).collect::<Vec<_>>().join(", ")
}

/// One routine to watch: its id, the project folder, and the folder inside it its schedule names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watch {
    pub routine_id: String,
    pub project: PathBuf,
    pub folder: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stamp {
    volume: u64,
    identity: [u8; 16],
    size: u64,
    secs: i64,
    nanos: u32,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() { return None; }
    #[cfg(unix)]
    let (volume, identity, secs, nanos, size) = {
        use std::os::unix::fs::MetadataExt;
        let mut identity = [0; 16];
        identity[..8].copy_from_slice(&meta.ino().to_le_bytes());
        (meta.dev(), identity, meta.mtime(), u32::try_from(meta.mtime_nsec()).ok()?, meta.len())
    };
    #[cfg(windows)]
    let (volume, identity, secs, nanos, size) = {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        if meta.file_attributes() & 0x400 != 0 { return None; }
        let file = std::fs::OpenOptions::new().read(true).custom_flags(0x00200000).open(path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.file_attributes() & 0x400 != 0 { return None; }
        let (id, _) = crate::store_windows::file_cache_identity(&file).ok()?;
        let time = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
        (id.volume, id.id, i64::try_from(time.as_secs()).ok()?, time.subsec_nanos(), meta.len())
    };
    #[cfg(not(any(unix, windows)))]
    return None;
    #[cfg(any(unix, windows))]
    Some(Stamp { volume, identity, size, secs, nanos })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArrivalStamp { name: String, stamp: Stamp }

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClaimedFile { project: PathBuf, folder: String, arrival: ArrivalStamp }

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Watched {
    project: PathBuf,
    folder: String,
    seen: BTreeMap<String, Stamp>,
    settling: BTreeMap<String, (Stamp, i64)>,
    pending: Vec<ArrivalStamp>,
    held: Vec<ArrivalStamp>,
    fires: Vec<i64>,
    baselined: bool,
}

/// `createFileArrivals`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileArrivals {
    by_routine: BTreeMap<String, Watched>,
    #[serde(default)]
    claims: BTreeMap<String, Vec<ClaimedFile>>,
    writing_at: Option<i64>,
    #[serde(default)]
    pub(crate) turns_seen: std::collections::HashMap<PathBuf, std::collections::HashSet<String>>,
}

fn leaf(name: &str) -> bool {
    let mut parts = Path::new(name).components();
    matches!(parts.next(), Some(Component::Normal(_))) && parts.next().is_none()
        // Only Windows reads a backslash as a folder; elsewhere it is a letter like any other, and a name with one that was
        // watched but could not be read back threw away what every routine was waiting for.
        && !name.contains('/') && (cfg!(unix) || !name.contains('\\'))
}

const FILE: &str = "routine-arrivals.json";
const UNREADABLE: &str = "Saved file arrivals could not be read. This may already have started.";
const CHANGED: &str = "The waiting file arrivals changed. Nothing was started.";

fn complete_names(path: &Path) -> Option<BTreeMap<String, Stamp>> {
    let mut names = BTreeMap::new();
    for entry in std::fs::read_dir(path).ok()? {
        let entry = entry.ok()?;
        if !entry.file_type().ok()?.is_file() { continue; }
        let Ok(name) = entry.file_name().into_string() else { continue };
        if passing(&name) { continue; }
        let receipt = stamp(&entry.path())?;
        names.insert(name, receipt);
        if names.len() > MAX_ENTRIES { return None; }
    }
    Some(names)
}

impl FileArrivals {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn valid_receipt(value: &Value) -> bool {
        value["project"].as_str().is_some_and(|p| Path::new(p).is_absolute())
            && value["folder"].as_str().is_some_and(|f| !f.is_empty())
            && serde_json::from_value::<Vec<ArrivalStamp>>(value["files"].clone()).is_ok_and(|a| {
                !a.is_empty() && a.len() <= MAX_PENDING && a.iter().all(|a| leaf(&a.name))
                    && a.iter().map(|a| &a.name).collect::<std::collections::BTreeSet<_>>().len() == a.len()
            })
    }

    /// The owner's record, or a new one when it cannot be read: the old one is kept under another name, and the first look
    /// counts every file already there as seen. So nothing runs twice, and what came while Locust was closed is missed.
    pub(crate) fn load_or_start_over(store: &Store) -> Result<Self, String> {
        Self::load(store).or_else(|unread| {
            let still = || if Self::load(store).is_ok() { Err(unread) } else { Ok(()) };
            crate::shared_write::set_aside(store, FILE, still).map(|()| Self::new())
                // Another Locust may have written a good one meanwhile.
                .or_else(|why| Self::load(store).map_err(|_| why))
        })
    }

    /// The owner's durable observation. A corrupt file stays unknown.
    pub(crate) fn load(store: &Store) -> Result<Self, String> {
        let path = store.root().join(FILE);
        if store.check(&path).map_err(|_| UNREADABLE)? != path { return Err(UNREADABLE.into()); }
        let Some(raw) = crate::scout::store::checked_receipt(&path, MOST_BYTES).map_err(|_| UNREADABLE)? else { return Ok(Self::new()); };
        if raw["version"] != 1 { return Err(UNREADABLE.into()); }
        let state: Self = serde_json::from_value(raw["state"].clone()).map_err(|_| UNREADABLE)?;
        if state.claims.values().flatten().any(|c| !leaf(&c.arrival.name)) || state.by_routine.values().any(|w| {
            w.seen.len() > MAX_ENTRIES || w.settling.len() > MAX_ENTRIES
                || w.pending.len() + w.held.len() > MAX_PENDING
                || w.seen.keys().chain(w.settling.keys()).any(|name| !leaf(name))
                || w.pending.iter().chain(&w.held).any(|a| !leaf(&a.name))
        }) { return Err(UNREADABLE.into()); }
        Ok(state)
    }

    pub(crate) fn save(&self, store: &Store) -> Result<(), String> {
        let value = serde_json::json!({"version":1, "state":self});
        if value.to_string().len() as u64 > MOST_BYTES { return Err(UNREADABLE.into()); }
        store.save_json(FILE, &value)?;
        #[cfg(unix)]
        std::fs::File::open(store.root()).and_then(|dir| dir.sync_all()).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub(crate) fn matches_watch(&self, routine: &str, project: &Path, folder: &str) -> bool {
        self.by_routine.get(routine).is_some_and(|w| same_path(&w.project, project) && w.folder == folder)
    }

    pub(crate) fn checked_ready(&mut self, routine: &str, now: i64) -> Result<Vec<String>, String> {
        let Some(w) = self.by_routine.get(routine) else { return Ok(Vec::new()); };
        let folder = watched_path(&w.project, &w.folder).ok_or(UNREADABLE)?;
        let names = complete_names(&folder).ok_or(UNREADABLE)?;
        let valid: Vec<_> = w.pending.iter().filter(|a| names.get(&a.name) == Some(&a.stamp)).map(|a| a.name.clone()).collect();
        Ok(self.ready(routine, now).into_iter().filter(|n| valid.contains(n)).collect())
    }

    /// Bind the exact settled file to the attempt before a send.
    pub(crate) fn receipt(&self, routine: &str, files: &[String]) -> Result<Value, String> {
        let watched = self.by_routine.get(routine).ok_or(CHANGED)?;
        let folder = watched_path(&watched.project, &watched.folder).ok_or(CHANGED)?;
        let mut exact = Vec::new();
        for name in files {
            if !leaf(name) { return Err(CHANGED.into()); }
            let arrival = watched.pending.iter().find(|a| &a.name == name).ok_or(CHANGED)?;
            if stamp(&folder.join(name)).as_ref() != Some(&arrival.stamp) { return Err(CHANGED.into()); }
            exact.push(arrival.clone());
        }
        Ok(serde_json::json!({"project":watched.project,"folder":watched.folder,"files":exact}))
    }

    fn claim_stamps(&mut self, routine: &str, project: &Path, folder: &str, exact: &[ArrivalStamp]) {
        let latest = self.claims.entry(routine.to_owned()).or_default();
        for arrival in exact {
            let record = ClaimedFile { project: project.to_owned(), folder: folder.to_owned(), arrival: arrival.clone() };
            if !latest.contains(&record) { latest.push(record); }
        }
        while self.claims.values().map(Vec::len).sum::<usize>() > MAX_CLAIMS {
            let Some(most) = self.claims.values_mut().max_by_key(|c| c.len()) else { break };
            most.remove(0);
        }
    }

    /// Consume before spawn, or retire after a lost receipt. A recovery
    /// must never retire a newer replacement at the same name.
    pub(crate) fn consume(&mut self, routine: &str, receipt: &Value, now: i64, recovery: bool) -> Result<(), String> {
        if !Self::valid_receipt(receipt) { return Err(UNREADABLE.into()); }
        let exact: Vec<ArrivalStamp> = serde_json::from_value(receipt["files"].clone()).map_err(|_| UNREADABLE)?;
        let project = PathBuf::from(receipt["project"].as_str().ok_or(UNREADABLE)?);
        let folder = receipt["folder"].as_str().ok_or(UNREADABLE)?;
        match self.by_routine.get_mut(routine) {
            Some(watched) if same_path(&watched.project, &project) && watched.folder == folder => {
                if !recovery {
                    let dir = watched_path(&watched.project, &watched.folder).ok_or(CHANGED)?;
                    if exact.iter().any(|a| !watched.pending.contains(a) || stamp(&dir.join(&a.name)).as_ref() != Some(&a.stamp)) {
                        return Err(CHANGED.into());
                    }
                }
                let before = watched.pending.len();
                watched.pending.retain(|a| !exact.contains(a));
                if watched.pending.len() != before { watched.fires.push(now); }
            }
            _ if recovery => {}
            _ => return Err(CHANGED.into())
        }
        // A receipt is not a cache entry: it is retained even when the
        // folder or watch goes away; the exact file could return later.
        self.claim_stamps(routine, &project, folder, &exact);
        Ok(())
    }

    /// A definite refusal can return only the version that is still present.
    pub(crate) fn restore(&mut self, routine: &str, receipt: &Value, now: i64) -> Result<(), String> {
        let exact: Vec<ArrivalStamp> = serde_json::from_value(receipt["files"].clone()).map_err(|_| UNREADABLE)?;
        if exact.is_empty() || exact.len() > MAX_PENDING || exact.iter().any(|a| !leaf(&a.name)) { return Err(UNREADABLE.into()); }
        let watched = self.by_routine.get_mut(routine).ok_or(CHANGED)?;
        let folder = watched_path(&watched.project, &watched.folder).ok_or(CHANGED)?;
        if serde_json::json!(watched.project) != receipt["project"] || receipt["folder"] != watched.folder { return Err(CHANGED.into()); }
        for arrival in exact.iter().rev() {
            if stamp(&folder.join(&arrival.name)).as_ref() == Some(&arrival.stamp) && !watched.pending.contains(arrival) {
                watched.pending.insert(0, arrival.clone());
            }
        }
        // What came meanwhile makes room for what is given back: it is let go unseen, so a later look finds it again.
        while watched.pending.len() + watched.held.len() > MAX_PENDING {
            let Some(newest) = watched.pending.pop() else { break };
            watched.seen.remove(&newest.name);
        }
        if let Some(at) = watched.fires.iter().rposition(|at| *at == now) { watched.fires.remove(at); }
        let project = watched.project.clone();
        let folder = watched.folder.clone();
        if let Some(claims) = self.claims.get_mut(routine) {
            claims.retain(|c| !(same_path(&c.project, &project) && c.folder == folder && exact.contains(&c.arrival)));
        }
        Ok(())
    }

    /// Look at every watched folder. `writing`: a teammate's run is live now, so what settles is held until that
    /// turn says what it wrote.
    pub fn poll(&mut self, watching: &[Watch], now: i64, writing: bool) {
        if writing {
            self.writing_at = Some(now);
        }
        let quiet = self.writing_at.is_none_or(|at| now - at >= RELEASE_MS);
        // A routine no longer watching -- removed, or its schedule changed -- is forgotten.
        self.by_routine.retain(|id, held| {
            watching.iter().any(|w| &w.routine_id == id && w.folder == held.folder && w.project == held.project)
        });
        for watch in watching {
            let Some(path) = watched_path(&watch.project, &watch.folder) else { continue };
            let claims = self.claims.get(&watch.routine_id);
            let watched = self.by_routine.entry(watch.routine_id.clone()).or_insert_with(|| Watched {
                project: watch.project.clone(),
                folder: watch.folder.clone(),
                ..Watched::default()
            });
            // No observed absence may be inferred from a failed or capped
            // listing, including the first look at an oversized directory.
            let Some(names) = complete_names(&path) else { continue };
            if !watched.baselined {
                watched.seen = names;
                watched.baselined = true;
                continue;
            }
            // A changed file is a new arrival, even at a name previously seen.
            // A queued name can only describe the currently settled file;
            // never send a replacement using an earlier file's receipt.
            watched.seen.retain(|name, _| names.contains_key(name));
            watched.pending.retain(|arrival| names.get(&arrival.name) == Some(&arrival.stamp));
            watched.held.retain(|arrival| names.get(&arrival.name) == Some(&arrival.stamp));
            for (name, receipt) in &names {
                if watched.seen.get(name) == Some(receipt) || claims.is_some_and(|claims| claims.iter().any(|c|
                    same_path(&c.project, &watch.project) && c.folder == watch.folder
                        && c.arrival.name == *name && c.arrival.stamp == *receipt))
                { continue; }
                match watched.settling.get(name) {
                    Some((stamp, since)) if stamp == receipt && now - since >= SETTLE_MS => {}
                    Some((stamp, _)) if stamp == receipt => continue,
                    _ => {
                        watched.settling.insert(name.clone(), (receipt.clone(), now));
                        continue;
                    }
                }
                if watched.held.len() + watched.pending.len() < MAX_PENDING {
                    watched.settling.remove(name);
                    watched.seen.insert(name.clone(), receipt.clone());
                    watched.held.push(ArrivalStamp { name: name.clone(), stamp: receipt.clone() });
                }
            }
            watched.settling.retain(|name, _| names.contains_key(name));
            // Runs quiet long enough for every turn to have said what it wrote: what is held came from someone else.
            if quiet && !watched.held.is_empty() {
                for arrival in std::mem::take(&mut watched.held) {
                    if !watched.pending.contains(&arrival) {
                        watched.pending.push(arrival);
                    }
                }
            }
        }
    }

    /// A turn ended having changed these paths, relative to `workspace` with `/`: none of them is an arrival.
    pub fn wrote(&mut self, workspace: &Path, paths: &[String]) {
        for watched in self.by_routine.values_mut() {
            let Some(folder) = watched_path(&watched.project, &watched.folder) else { continue };
            for path in paths {
                let full = resolve(workspace, Path::new(path));
                if !full.parent().is_some_and(|p| same_path(p, &folder)) {
                    continue;
                }
                let Some(name) = full.file_name().and_then(|n| n.to_str()).map(str::to_owned) else { continue };
                watched.settling.remove(&name);
                watched.held.retain(|one| one.name != name);
                watched.pending.retain(|one| one.name != name);
                // The current version is seen, not every future file of this name.
                if let Some(receipt) = stamp(&full) { watched.seen.insert(name, receipt); }
            }
        }
    }

    /// The settled new files a routine may run for now, or none (none waiting, or its hour is full).
    pub fn ready(&mut self, routine_id: &str, now: i64) -> Vec<String> {
        let Some(watched) = self.by_routine.get_mut(routine_id) else { return Vec::new() };
        if watched.pending.is_empty() {
            return Vec::new();
        }
        watched.fires.retain(|at| now - at < HOUR_MS);
        if watched.fires.len() >= MAX_FIRES_PER_HOUR { Vec::new() } else { watched.pending.iter().map(|a| a.name.clone()).collect() }
    }

    /// A run started for these files.
    pub fn fired(&mut self, routine_id: &str, files: &[String], now: i64) {
        if let Some(watched) = self.by_routine.get_mut(routine_id) {
            let exact: Vec<_> = watched.pending.iter().filter(|arrival| files.contains(&arrival.name)).cloned().collect();
            watched.pending.retain(|arrival| !files.contains(&arrival.name));
            watched.fires.push(now);
            let project = watched.project.clone();
            let folder = watched.folder.clone();
            self.claim_stamps(routine_id, &project, &folder, &exact);
        }
    }
}

#[cfg(test)]
mod tests {
    //! a-file-arriving-starts-its-routine.test.ts: the watcher's own cases.
    use super::*;
    use std::fs;
    use std::collections::BTreeSet;

    const T0: i64 = 1_000_000;

    struct Project(PathBuf);
    impl Drop for Project {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn project() -> Project {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "locust-watch-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("inbox")).unwrap();
        Project(root.canonicalize().unwrap())
    }
    fn watching(root: &Path) -> Vec<Watch> {
        vec![Watch { routine_id: "rt_1".into(), project: root.into(), folder: "inbox".into() }]
    }
    fn set_mtime(path: &Path, ms: i64) {
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms as u64);
        fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
    }

    #[test]
    fn starts_nothing_for_what_is_there_at_the_first_look_and_counts_a_new_file_once_it_stops_changing() {
        let p = project();
        let root = &p.0;
        fs::write(root.join("inbox/old.csv"), "old\n").unwrap();
        let mut arrivals = FileArrivals::new();
        let w = watching(root);
        arrivals.poll(&w, T0, false);
        assert!(arrivals.ready("rt_1", T0).is_empty());
        fs::write(root.join("inbox/new.csv"), "new\n").unwrap();
        arrivals.poll(&w, T0 + 1_000, false);
        assert!(arrivals.ready("rt_1", T0 + 1_000).is_empty());
        // Still changing: the clock of settling starts again.
        fs::write(root.join("inbox/new.csv"), "new, longer\n").unwrap();
        arrivals.poll(&w, T0 + SETTLE_MS, false);
        assert!(arrivals.ready("rt_1", T0 + SETTLE_MS).is_empty());
        arrivals.poll(&w, T0 + SETTLE_MS * 2 + 1, false);
        assert_eq!(arrivals.ready("rt_1", T0 + SETTLE_MS * 2 + 1), vec!["new.csv"]);
    }

    #[test]
    fn f1307_the_same_name_is_a_new_arrival_only_after_a_known_absence() {
        let p = project();
        let root = &p.0;
        let inbox = root.join("inbox");
        let file = inbox.join("report.csv");
        let mut arrivals = FileArrivals::new();
        let w = watching(root);
        arrivals.poll(&w, T0, false);
        fs::write(&file, "first").unwrap();
        arrivals.poll(&w, T0 + 1, false);
        let t = T0 + SETTLE_MS + 2;
        arrivals.poll(&w, t, false);
        let first = arrivals.ready("rt_1", t);
        assert_eq!(first, ["report.csv"]);
        arrivals.fired("rt_1", &first, t);
        // Temporarily inaccessible is unknown, *not* a successful empty list.
        fs::rename(&inbox, root.join("held")).unwrap();
        arrivals.poll(&w, t + 1, false);
        fs::rename(root.join("held"), &inbox).unwrap();
        arrivals.poll(&w, t + 2, false);
        arrivals.poll(&w, t + SETTLE_MS + 3, false);
        assert!(arrivals.ready("rt_1", t + SETTLE_MS + 3).is_empty());
        // A complete read of the empty directory proves this old name gone.
        fs::remove_file(&file).unwrap();
        let t = t + SETTLE_MS + 4;
        arrivals.poll(&w, t, false);
        fs::write(&file, "second").unwrap();
        arrivals.poll(&w, t + 1, false);
        arrivals.poll(&w, t + SETTLE_MS + 2, false);
        let next = arrivals.ready("rt_1", t + SETTLE_MS + 2);
        assert_eq!(next, ["report.csv"]);
        arrivals.fired("rt_1", &next, t + SETTLE_MS + 2);
        arrivals.poll(&w, t + SETTLE_MS * 2 + 3, false);
        assert!(arrivals.ready("rt_1", t + SETTLE_MS * 2 + 3).is_empty());
    }

    #[test]
    fn f1307_an_arrival_already_held_or_pending_cannot_be_requeued_on_its_return() {
        for writing in [false, true] {
            let p = project();
            let root = &p.0;
            let file = root.join("inbox/report.csv");
            let mut arrivals = FileArrivals::new();
            let w = watching(root);
            arrivals.poll(&w, T0, false);
            fs::write(&file, "first").unwrap();
            arrivals.poll(&w, T0 + 1, writing);
            let t = T0 + SETTLE_MS + 2;
            arrivals.poll(&w, t, writing);
            fs::remove_file(&file).unwrap();
            arrivals.poll(&w, t + 1, writing);
            fs::write(&file, "replacement waiting arrival").unwrap();
            arrivals.poll(&w, t + 2, writing);
            let quiet = t + RELEASE_MS + 2;
            arrivals.poll(&w, quiet, false);
            // Job257 F1311: a changed identity, size or mtime is a new
            // arrival and must settle in its own right, not inherit an
            // earlier arrival's elapsed settle clock.
            assert!(arrivals.ready("rt_1", quiet).is_empty());
            let quiet = quiet.max(t + 2 + SETTLE_MS);
            arrivals.poll(&w, quiet, false);
            let first = arrivals.ready("rt_1", quiet);
            assert_eq!(first, ["report.csv"]);
            arrivals.fired("rt_1", &first, quiet);
            arrivals.poll(&w, quiet + SETTLE_MS + 3, false);
            assert!(arrivals.ready("rt_1", quiet + SETTLE_MS + 3).is_empty(),
                "a single waiting arrival was queued again");
        }
    }

    #[test]
    fn f1307_a_capped_listing_cannot_forget_a_previously_seen_file() {
        let p = project();
        let root = &p.0;
        let file = root.join("inbox").join("already.csv");
        fs::write(&file, "existing").unwrap();
        let mut arrivals = FileArrivals::new();
        let w = watching(root);
        arrivals.poll(&w, T0, false);
        // The original file temporarily goes away while the folder's eligible
        // entries exceed the bounded listing. That read cannot prove absence.
        let held = root.join("already-held.csv");
        // Preserve the exact file while the read is incomplete. A
        // replacement at the old name is a new arrival under Job257.
        fs::rename(&file, &held).unwrap();
        for n in 0..=MAX_ENTRIES {
            fs::write(root.join("inbox").join(format!("f{n:04}.csv")), "").unwrap();
        }
        arrivals.poll(&w, T0 + 1, false);
        for n in 0..=MAX_ENTRIES {
            fs::remove_file(root.join("inbox").join(format!("f{n:04}.csv"))).unwrap();
        }
        fs::rename(&held, &file).unwrap();
        arrivals.poll(&w, T0 + 2, false);
        arrivals.poll(&w, T0 + SETTLE_MS + 3, false);
        assert!(arrivals.ready("rt_1", T0 + SETTLE_MS + 3).is_empty());
    }

    #[test]
    fn f1308_every_settled_file_waits_for_its_batch_instead_of_being_forgotten() {
        let p = project();
        let root = &p.0;
        let mut arrivals = FileArrivals::new();
        let w = watching(root);
        arrivals.poll(&w, T0, false);
        let expected: BTreeSet<String> = (0..50).map(|n| format!("file-{n:02}.csv")).collect();
        for name in &expected {
            fs::write(root.join("inbox").join(name), "fixture").unwrap();
        }
        arrivals.poll(&w, T0 + 1, false);
        let t = T0 + SETTLE_MS + 2;
        arrivals.poll(&w, t, false);
        let mut sent = BTreeSet::new();
        for (round, expected_count) in [20, 20, 10].into_iter().enumerate() {
            let now = t + round as i64;
            arrivals.poll(&w, now, false);
            let ready = arrivals.ready("rt_1", now);
            assert_eq!(ready.len(), expected_count, "only one bounded batch at a time");
            for name in &ready { assert!(sent.insert(name.clone()), "a file was offered twice"); }
            arrivals.fired("rt_1", &ready, now);
        }
        assert_eq!(sent, expected);
        arrivals.poll(&w, t + SETTLE_MS + 3, false);
        assert!(arrivals.ready("rt_1", t + SETTLE_MS + 3).is_empty());
    }

    #[test]
    fn skips_hidden_temporary_and_partly_downloaded_names_and_folders() {
        let p = project();
        let root = &p.0;
        let mut arrivals = FileArrivals::new();
        let w = watching(root);
        arrivals.poll(&w, T0, false);
        for name in [".DS_Store", "~$budget.xlsx", "a.tmp", "b.crdownload", "c.part"] {
            fs::write(root.join("inbox").join(name), "x").unwrap();
        }
        fs::create_dir(root.join("inbox/sub")).unwrap();
        arrivals.poll(&w, T0 + 1, false);
        arrivals.poll(&w, T0 + SETTLE_MS + 2, false);
        assert!(arrivals.ready("rt_1", T0 + SETTLE_MS + 2).is_empty());
    }

    #[test]
    fn runs_at_most_six_times_an_hour_and_files_waiting_past_that_wait_for_the_hour() {
        let p = project();
        let root = &p.0;
        let mut arrivals = FileArrivals::new();
        let w = watching(root);
        arrivals.poll(&w, T0, false);
        let mut now = T0;
        for index in 0..=MAX_FIRES_PER_HOUR {
            let path = root.join(format!("inbox/f{index}.txt"));
            fs::write(&path, index.to_string()).unwrap();
            set_mtime(&path, now);
            arrivals.poll(&w, now + 1, false);
            arrivals.poll(&w, now + SETTLE_MS + 2, false);
            now += SETTLE_MS + 3;
            let ready = arrivals.ready("rt_1", now);
            if index < MAX_FIRES_PER_HOUR {
                assert_eq!(ready, vec![format!("f{index}.txt")]);
                arrivals.fired("rt_1", &ready, now);
            } else {
                assert!(ready.is_empty());
            }
        }
        assert_eq!(arrivals.ready("rt_1", now + 3_600_000), vec![format!("f{MAX_FIRES_PER_HOUR}.txt")]);
    }

    #[test]
    fn is_a_folder_inside_the_project_by_name_never_outside_it() {
        let valid = |f: &str| crate::routines::schedule::valid(&serde_json::json!({"kind": "files", "folder": f}));
        assert!(valid("inbox"));
        assert!(valid("docs/incoming"));
        for bad in ["", "..", "../x", "a/../../x", "C:\\Windows", "/etc", "in:box", "."] {
            assert!(!valid(bad), "{bad}");
        }
        let p = project();
        let root = &p.0;
        assert_eq!(watched_path(root, "inbox"), Some(root.join("inbox")));
        assert_eq!(watched_path(root, "../other"), None);
        assert_eq!(watched_path(root, "."), None);
    }

    #[test]
    fn a_file_a_teammate_wrote_starts_nothing_held_while_a_run_is_live_and_let_go_when_its_turn_says_it_wrote_it() {
        let p = project();
        let root = &p.0;
        let mut arrivals = FileArrivals::new();
        let w = watching(root);
        arrivals.poll(&w, T0, false);
        fs::write(root.join("inbox/summary.md"), "Three invoices.\n").unwrap();
        arrivals.poll(&w, T0 + 1, true);
        arrivals.poll(&w, T0 + SETTLE_MS + 2, true);
        assert!(arrivals.ready("rt_1", T0 + SETTLE_MS + 2).is_empty());
        arrivals.wrote(root, &["inbox/summary.md".into(), "notes/elsewhere.md".into()]);
        arrivals.poll(&w, T0 + SETTLE_MS + RELEASE_MS + 10, false);
        assert!(arrivals.ready("rt_1", T0 + SETTLE_MS + RELEASE_MS + 10).is_empty());
    }

    #[test]
    fn a_persons_file_that_landed_while_it_worked_is_told_apart_and_still_starts_the_routine() {
        let p = project();
        let root = &p.0;
        let mut arrivals = FileArrivals::new();
        let w = watching(root);
        arrivals.poll(&w, T0, false);
        fs::write(root.join("inbox/summary.md"), "mine\n").unwrap();
        fs::write(root.join("inbox/invoice-1060.pdf"), "theirs\n").unwrap();
        arrivals.poll(&w, T0 + 1, true);
        arrivals.poll(&w, T0 + SETTLE_MS + 2, true);
        // The turn's record is written as it ends, so a moment of quiet is waited for before anything held counts.
        arrivals.poll(&w, T0 + SETTLE_MS + 3, false);
        assert!(arrivals.ready("rt_1", T0 + SETTLE_MS + 3).is_empty());
        arrivals.wrote(root, &["inbox/summary.md".into()]);
        arrivals.poll(&w, T0 + SETTLE_MS + 2 + RELEASE_MS, false);
        assert_eq!(arrivals.ready("rt_1", T0 + SETTLE_MS + 2 + RELEASE_MS), vec!["invoice-1060.pdf"]);
    }

    #[test]
    fn a_file_is_let_go_even_when_its_turn_ends_before_it_has_stopped_changing() {
        let p = project();
        let root = &p.0;
        let mut arrivals = FileArrivals::new();
        let w = watching(root);
        arrivals.poll(&w, T0, false);
        fs::write(root.join("inbox/report.csv"), "a,b\n").unwrap();
        arrivals.wrote(root, &["inbox/report.csv".into()]);
        arrivals.poll(&w, T0 + 1, false);
        arrivals.poll(&w, T0 + SETTLE_MS + 2, false);
        assert!(arrivals.ready("rt_1", T0 + SETTLE_MS + 2).is_empty());
    }

    #[test]
    fn a_file_replaced_since_the_last_look_is_not_the_one_that_was_ready() {
        let p = project();
        let file = p.0.join("inbox/report.csv");
        let mut arrivals = FileArrivals::new();
        let w = watching(&p.0);
        arrivals.poll(&w, T0, false);
        fs::write(&file, "first").unwrap();
        arrivals.poll(&w, T0 + 1, false);
        let now = T0 + SETTLE_MS + 2;
        arrivals.poll(&w, now, false);
        assert_eq!(arrivals.checked_ready("rt_1", now).unwrap(), ["report.csv"]);
        fs::write(&file, "another one, still being written").unwrap();
        assert!(arrivals.checked_ready("rt_1", now).unwrap().is_empty(), "it settles in its own right first");
    }

    #[test]
    fn step_one_is_told_the_files_by_name() {
        let ready = vec!["invoice-1043.pdf".to_owned(), "invoice-1051.pdf".to_owned()];
        assert_eq!(
            arrival_note("inbox", &ready),
            "2 new files just arrived: inbox/invoice-1043.pdf, inbox/invoice-1051.pdf. This run is for them."
        );
        assert_eq!(arrival_note("in\\box", &ready[..1]), "A new file just arrived: in/box/invoice-1043.pdf. This run is for it.");
    }

    #[test]
    fn a_file_replaced_before_its_run_is_neither_bound_to_it_nor_given_back() {
        let p = project();
        let (w, file) = (watching(&p.0), p.0.join("inbox/report.csv"));
        let mut arrivals = FileArrivals::new();
        arrivals.poll(&w, T0, false);
        fs::write(&file, "the first report\n").unwrap();
        arrivals.poll(&w, T0 + 1, false);
        arrivals.poll(&w, T0 + SETTLE_MS + 2, false);
        let names = ["report.csv".to_owned()];
        let receipt = arrivals.receipt("rt_1", &names).unwrap();
        arrivals.consume("rt_1", &receipt, T0 + SETTLE_MS + 3, false).unwrap();
        let mut as_it_was = arrivals.clone();
        as_it_was.restore("rt_1", &receipt, T0 + SETTLE_MS + 3).unwrap();
        assert_eq!(as_it_was.by_routine["rt_1"].pending.len(), 1, "the same file is given back");

        fs::write(&file, "another report, longer than the first\n").unwrap();
        // Waiting still, but no longer the file on the disk.
        assert!(as_it_was.receipt("rt_1", &names).is_err());
        // A refused run gives back only what is still there.
        arrivals.restore("rt_1", &receipt, T0 + SETTLE_MS + 3).unwrap();
        assert!(arrivals.by_routine["rt_1"].pending.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_unix_filename_does_not_erase_other_watches_on_restart() {
        let p = project();
        let store = Store::new(p.0.join("native"), p.0.join("electron")).unwrap();
        let mut watches = watching(&p.0);
        watches.push(Watch { routine_id: "rt_2".into(), project: p.0.clone(), folder: "other".into() });
        fs::create_dir(p.0.join("other")).unwrap();
        fs::write(p.0.join(r"inbox/a\b.csv"), "existing").unwrap();
        let mut arrivals = FileArrivals::new();
        arrivals.poll(&watches, T0, false);
        fs::write(p.0.join("other/report.csv"), "new").unwrap();
        arrivals.poll(&watches, T0 + 1, false);
        let now = T0 + SETTLE_MS + 2;
        arrivals.poll(&watches, now, false);
        arrivals.save(&store).unwrap();
        let mut reopened = FileArrivals::load_or_start_over(&store).unwrap();
        assert_eq!(reopened.ready("rt_2", now), ["report.csv"]);
    }

    #[test]
    fn the_saved_record_of_files_already_run_for_stays_bounded_in_a_busy_folder() {
        let p = project();
        let w = watching(&p.0);
        let mut arrivals = FileArrivals::new();
        arrivals.poll(&w, T0, false);
        for n in 0..=MAX_CLAIMS as i64 {
            // One file an hour, each run for and then taken away, for longer than the record keeps.
            let at = T0 + (n + 1) * HOUR_MS;
            let name = format!("report-{n}.csv");
            fs::write(p.0.join("inbox").join(&name), "rows\n").unwrap();
            arrivals.poll(&w, at, false);
            arrivals.poll(&w, at + SETTLE_MS + 1, false);
            assert_eq!(arrivals.ready("rt_1", at + SETTLE_MS + 1), [name.clone()]);
            arrivals.fired("rt_1", &[name.clone()], at + SETTLE_MS + 1);
            fs::remove_file(p.0.join("inbox").join(&name)).unwrap();
        }
        let saved = serde_json::to_value(&arrivals).unwrap();
        let kept: usize = saved["claims"].as_object().unwrap().values().map(|c| c.as_array().unwrap().len()).sum();
        assert!(kept <= MAX_CLAIMS, "{kept} files kept");
    }
}
