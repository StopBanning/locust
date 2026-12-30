//! Bounded byte checkpoints owned by native. Never resets a user's index or branch.
use crate::store::Store;
#[cfg(test)] use crate::changes;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
#[path="checkpoint_retention.rs"]
mod retention;
#[path="checkpoint_stat_cache.rs"]
mod stat_cache;
#[cfg(windows)]
#[path="checkpoint_undo_windows.rs"]
mod undo_windows;

#[cfg(all(windows,test))]
pub(crate) fn pause_undo_write(point:&str){retention::pause_at(point);}

pub(crate) const MAX_FILE: u64 = 10 * 1024 * 1024;
const MAX_FILES: usize = 20_000;
const MAX_BYTES: u64 = 300 * 1024 * 1024;
type Files = BTreeMap<String, String>;
type Active = BTreeMap<PathBuf, Vec<Arc<AtomicBool>>>;
static ACTIVE: OnceLock<Mutex<Active>> = OnceLock::new();
static UNDO: Mutex<()> = Mutex::new(());
pub(crate) fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn base(store: &Store, workspace: &Path) -> io::Result<PathBuf> {
    let workspace = workspace.canonicalize()?;
    let expected=store.root().join("checkpoints").join(format!(
        "{}.plain",
        &hash(workspace.to_string_lossy().to_lowercase().as_bytes())[..32]
    ));
    if store.check(&expected)?!=expected{return Err(io::Error::other("Checkpoint data moved."));}
    Ok(expected)
}
/// Write beside, then rename into place so a reader never sees half a file (Electron `writeWhole`).
/// A leftover corrupt final name is replaced; a complete match is left alone.
fn save(store: &Store, dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    save_with(store, dir, name, bytes, |file| {
        #[cfg(test)]
        FORCED_SAVES.with(|n| n.set(n.get() + 1));
        file.sync_all()
    })
}

#[cfg(test)]
thread_local! {
    static FORCED_SAVES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Hand one of many copies to the drive without waiting for the drive to empty its own cache. On a Mac that wait is
/// about 3 ms a file (measured), so a first copy of 5,000 files held the first message back 15 s. Whoever saves this way
/// flushes the drive once, before anything relies on the copies: `CaptureHold::sync_capture_dirs`.
fn hand_over(file: &fs::File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        if unsafe { libc::fsync(file.as_raw_fd()) } < 0 { return Err(io::Error::last_os_error()); }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        file.sync_all()
    }
}

fn save_with(store: &Store, dir: &Path, name: &str, bytes: &[u8], settle: fn(&fs::File) -> io::Result<()>) -> io::Result<()> {
    let path = dir.join(name);
    if path.is_file()
        && fs::read(&path)
            .inspect(|bytes| {
                #[cfg(test)] if dir.file_name().and_then(|n|n.to_str())==Some("blobs"){stat_cache::metrics::blob_read(bytes.len() as u64);}
                #[cfg(not(test))] let _=bytes;
            })
            .ok()
            .is_some_and(|existing| existing == bytes)
    {
        return Ok(());
    }
    let tmp = format!(
        "{name}.{}.part",
        crate::native::uuid_v4().unwrap_or_else(|_| format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ))
    );
    #[cfg(windows)]
    {
        return store.write_checked_replacement(dir,name,&tmp,true,|file|{
            file.write_all(bytes)?;
            settle(file)?;
            #[cfg(test)] retention::pause_temporary(dir);
            Ok(())
        });
    }
    #[cfg(not(windows))]
    {
    let mut file = store.create_new_file_in(dir, &tmp)?;
    let result = (|| {
        file.write_all(bytes)?;
        settle(&file)?;
        #[cfg(test)] retention::pause_temporary(dir);
        fs::rename(dir.join(&tmp), &path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(dir.join(&tmp));
    }
    result
    }
}
fn safe(root: &Path, relative: &str) -> io::Result<PathBuf> {
    let rel = Path::new(relative);
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) || relative.is_empty() {
        return Err(io::Error::other("outside this folder"));
    }
    let mut path = root.to_owned();
    for c in rel.components() {
        path.push(c);
        if path
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
        {
            return Err(io::Error::other("symbolic link left alone"));
        }
    }
    Ok(path)
}
fn bytes(path: &Path) -> io::Result<Vec<u8>> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut out = Vec::new();
    Read::by_ref(&mut file)
        .take(MAX_FILE + 1)
        .read_to_end(&mut out)?;
    if out.len() as u64 > MAX_FILE {
        return Err(io::Error::other("file too large"));
    }
    Ok(out)
}
fn read_copy(path: &Path) -> io::Result<(Vec<u8>,fs::Metadata,fs::Metadata)> {
    #[cfg(test)] stat_cache_tests::before_open(path);
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut file = options.open(path)?;
    let before=file.metadata()?;
    if !before.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut out = Vec::new();
    Read::by_ref(&mut file)
        .take(MAX_FILE + 1)
        .read_to_end(&mut out)?;
    if out.len() as u64 > MAX_FILE {
        return Err(io::Error::other("file too large"));
    }
    #[cfg(test)] stat_cache_tests::after_read(path);
    let after=file.metadata()?;
    Ok((out,before,after))
}
fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>, unseen: &mut Vec<String>) -> io::Result<()> {
    if depth > 32 {
        return Err(io::Error::other(
            "This folder is nested more than 32 folders deep, too deep to keep a copy of before each turn.",
        ));
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_dir() {
            if !not_walked(&name) {
                walk(root, &entry.path(), depth + 1, out, unseen)?;
                continue;
            }
        } else if kind.is_file()
            && !name.starts_with("~$")
            && !matches!(
                name.to_lowercase().as_str(),
                "desktop.ini" | "thumbs.db" | ".ds_store"
            )
        {
            out.push(
                entry
                    .path()
                    .strip_prefix(root)
                    .map_err(io::Error::other)?
                    .to_string_lossy()
                    .into_owned(),
            );
            if out.len() > MAX_FILES {
                return Err(io::Error::other(TOO_MANY_FILES));
            }
            continue;
        }
        unseen.push(entry.path().strip_prefix(root).map_err(io::Error::other)?.to_string_lossy().into_owned());
    }
    Ok(())
}
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub files: Files,
    pub not_kept: Vec<String>,
    /// What is in the folder and not in `files`: what git ignores, a repository inside this one, a link, a folder the
    /// listing does not go into. A folder stands for everything in it. Without this a file that only came into the
    /// listing during the turn looked like one the turn had made, and Undo deleted it.
    unseen: std::collections::BTreeSet<String>,
    /// The repositories inside this one: nothing in them is kept, so the person is told Undo does not reach there.
    own_repositories: std::collections::BTreeSet<String>,
    /// The permissions of a file that has others than most.
    modes: BTreeMap<String, u32>,
    // A direct public capture has no Turn hold or final record. Keep its
    // shared lease alive for as long as the returned snapshots are used.
    _lease: Option<Arc<crate::shared_write::Locked>>,
}
impl Snapshot {
    fn had_unseen(&self, path: &str) -> bool {
        Path::new(path).ancestors().filter_map(Path::to_str).any(|at| !at.is_empty() && self.unseen.contains(at))
    }
}
pub fn take(store:&Store,workspace:&Path)->io::Result<Snapshot>{
    let dir=base(store,workspace)?;
    if dir.starts_with(workspace){return Err(io::Error::other("Checkpoint data cannot be inside the folder being kept."));}
    let lease=retention::capture_lease(store,&dir)?;
    let mut snapshot=take_copy(store,workspace,stat_cache::git_here(workspace),std::time::Instant::now(),false)?;
    snapshot._lease=Some(Arc::new(lease));
    Ok(snapshot)
}
fn take_held(store:&Store,workspace:&Path)->io::Result<Snapshot>{
    take_copy(store,workspace,stat_cache::git_here(workspace),std::time::Instant::now(),true)
}

/// How long a folder found too big to keep is believed, before it is listed again (TOO_BIG_REMEMBERED_MS): finding
/// it out lists and stats every file, 0.35 s a turn in a 300 MB folder, to say the same thing every turn.
const TOO_MANY_FILES: &str = "This folder has more than 20,000 files, too many to keep a copy of before each turn.";
const TOO_MANY_BYTES: &str = "This folder holds more than 300 MB of files, too much to keep a copy of before each turn.";
pub(crate) const PRE_FLIGHT_NOTE: &str = "host.checkpoint-not-kept";
pub const TOO_BIG_REMEMBERED: std::time::Duration = std::time::Duration::from_secs(10 * 60);
type Refusals = std::collections::HashMap<PathBuf, (std::time::Instant, String)>;
static TOO_BIG: OnceLock<Mutex<Refusals>> = OnceLock::new();
const MAX_REMEMBERED_REFUSALS: usize = 256;

fn remember_refusal(known: &mut Refusals, dir: &Path, why: String, until: std::time::Instant, real_now: std::time::Instant) {
    known.retain(|_, (expires, _)| *expires > real_now);
    if !known.contains_key(dir) && known.len() >= MAX_REMEMBERED_REFUSALS {
        if let Some(oldest) = known.iter().min_by_key(|(_, (expires, _))| *expires).map(|(path, _)| path.clone()) {
            known.remove(&oldest);
        }
    }
    known.insert(dir.to_path_buf(), (until, why));
}

/// Refuse a folder for being too big, and remember it for that folder alone.
fn too_big(dir: &Path, why: String, now: std::time::Instant) -> io::Error {
    if let Ok(mut known) = TOO_BIG.get_or_init(Mutex::default).lock() {
        remember_refusal(&mut known, dir, why.clone(), now + TOO_BIG_REMEMBERED, std::time::Instant::now());
    }
    io::Error::other(why)
}

#[cfg(test)]
fn take_with_git(store: &Store, workspace: &Path, git_here: bool) -> io::Result<Snapshot> {
    take_with_git_at(store, workspace, git_here, std::time::Instant::now())
}

#[cfg(test)]
fn take_with_git_at(store: &Store, workspace: &Path, git_here: bool, now: std::time::Instant) -> io::Result<Snapshot> {
    take_copy(store,workspace,git_here,now,false)
}
fn take_copy(store: &Store, workspace: &Path, git_here: bool, now: std::time::Instant, held:bool) -> io::Result<Snapshot> {
    let dir = base(store, workspace)?;
    let believed = TOO_BIG
        .get_or_init(Mutex::default)
        .lock()
        .ok()
        .and_then(|mut known| {
            // Other folders expire by the real clock, even while a different project is opened. The
            // explicit clock argument is a seam for this folder only.
            known.retain(|_, (expires, _)| *expires > std::time::Instant::now());
            if known.get(&dir).is_some_and(|(expires, _)| *expires <= now) { known.remove(&dir); }
            known.get(&dir).map(|(_, why)| why.clone())
        });
    if let Some(why) = believed {
        return Err(io::Error::other(why));
    }
    if dir.starts_with(workspace) {
        return Err(io::Error::other(
            "Checkpoint data cannot be inside the folder being kept.",
        ));
    }
    let mut listed = vec![];
    let mut unseen = vec![];
    // A private bare index lists every file the project's ignore rules allow, even tracked ignored files,
    // exactly as Electron's checkpoint store does. No project filters are executed.
    if git_here {
        let git_dir = dir.join("listing.git");
        let git_arg=crate::child_paths::text(&git_dir)?;
        let work_arg=crate::child_paths::text(workspace)?;
        stat_cache::ensure_listing(store,workspace,&git_dir)?;
        let list = |which: &[&str]| -> io::Result<Vec<String>> {
            let (git_dir, work_tree) = (format!("--git-dir={git_arg}"), format!("--work-tree={work_arg}"));
            let args = [&[git_dir.as_str(), work_tree.as_str(), "ls-files", "--others", "--exclude-standard", "-z"], which].concat();
            let output = stat_cache::git(workspace, &args).map_err(io::Error::other)?;
            Ok(output.split('\0').filter(|s| !s.is_empty()).map(str::to_owned).collect())
        };
        listed = list(&[])?;
        unseen = list(&["--ignored", "--directory"])?;
    } else if let Err(e) = walk(workspace, workspace, 0, &mut listed, &mut unseen) {
        let why = e.to_string();
        return Err(if why.contains("too many to keep") { too_big(&dir, why, now) } else { e });
    }
    if listed.len() > MAX_FILES {
        return Err(too_big(&dir, TOO_MANY_FILES.into(), now));
    }
    // Check the entire budget before reading or writing any blobs (checkpoints.ts).
    let mut kept = Vec::new();
    let mut not_kept = vec![];
    let mut modes = BTreeMap::new();
    let mut own_repositories = std::collections::BTreeSet::new();
    let mut total = 0u64;
    for p in listed {
        let full = match safe(workspace, &p) {
            Ok(p) => p,
            Err(_) => {
                unseen.push(p);
                continue;
            }
        };
        // One unreadable path must not kill the whole snapshot (Electron skips with lstat/read catch).
        let info = match fs::symlink_metadata(&full) {
            Ok(info) => info,
            Err(e) => {
                // It is there and cannot be looked at (its folder is closed): not kept, so Undo never takes it for a file
                // the turn made. One that is gone needs no word, but a name that is not text was read with a stand-in
                // letter, so the file is there under its own name and is not kept either.
                if e.kind() != io::ErrorKind::NotFound || p.contains(char::REPLACEMENT_CHARACTER) {
                    not_kept.push(p);
                }
                continue;
            }
        };
        if !info.is_file() {
            // Locust's own folder holds the teammates' copies, which are nobody's repository to name.
            if info.is_dir() && !p.starts_with(".locust/") && full.join(".git").exists() {
                own_repositories.insert(p.trim_end_matches('/').to_owned());
            }
            unseen.push(p);
            continue;
        }
        if info.len() > MAX_FILE {
            not_kept.push(p);
            continue;
        }
        total += info.len();
        if total > MAX_BYTES {
            return Err(too_big(&dir, TOO_MANY_BYTES.into(), now));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = info.permissions().mode() & 0o7777;
            if mode != 0o644 {
                modes.insert(p.clone(), mode);
            }
        }
        kept.push(p);
    }
    let mut files = Files::new();
    let mut copied = 0u64;
    let mut cache=stat_cache::Cache::load(store,&dir);
    for p in kept {
        let Ok(full) = safe(workspace, &p) else { continue };
        // Check current metadata again: preflight may have raced a writer.
        let reused=fs::symlink_metadata(&full).ok().and_then(|m|
            cache.reuse(&dir,&p,&m).map(|hash|(hash,m.len())));
        let (hash,size)=if let Some(reused)=reused {reused}else{
            // A file it could not read is not kept: Undo must leave it alone, never take it for one the turn made.
            let (content,before,after)=match read_copy(&full) {
                Ok(content) => content,
                Err(_) => { not_kept.push(p); continue; }
            };
            let size=content.len() as u64;
            #[cfg(test)] stat_cache::metrics::read(size);
            if copied+size>MAX_BYTES{return Err(too_big(&dir,TOO_MANY_BYTES.into(),now));}
            let hash=hash(&content);
            if held{retention::save_blob(store,&dir,&hash,&content)?;}
            else{save(store,&dir.join("blobs"),&hash,&content)?;}
            cache.kept(&dir,&p,&hash,size,&before,&after,std::time::SystemTime::now());
            (hash,size)
        };
        // A file may grow between the size check and copy. Reused bytes also count.
        copied+=size;
        if copied>MAX_BYTES{return Err(too_big(&dir,TOO_MANY_BYTES.into(),now));}
        files.insert(p,hash);
    }
    cache.persist(store,&dir);
    let unseen = unseen.into_iter().map(|p| p.trim_end_matches('/').to_owned()).collect();
    Ok(Snapshot { files, not_kept, unseen, own_repositories, modes, _lease:None })
}
pub struct Turn {
    workspace: PathBuf,
    before: io::Result<Snapshot>,
    shared: Arc<AtomicBool>,
    hold: Option<retention::CaptureHold>,
}
/// Whether what a turn changes in one of these folders shows in the other's copies: they are the same, or one is inside
/// the other and its copies go in there. A teammate's own copy under `.locust` and a repository of its own do not.
fn one_sees_the_other(a: &Path, b: &Path) -> bool {
    let (outer, within) = match (a.strip_prefix(b), b.strip_prefix(a)) {
        (Ok(within), _) => (b, within),
        (_, Ok(within)) => (a, within),
        _ => return false,
    };
    let git = stat_cache::git_here(outer);
    let mut at = outer.to_owned();
    within.components().all(|part| {
        at.push(part);
        let name = part.as_os_str().to_string_lossy();
        name != ".locust" && if git { !at.join(".git").exists() } else { !not_walked(&name) }
    })
}
/// A folder a listing without git does not go into.
fn not_walked(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "node_modules" | "__pycache__" | "venv" | "site-packages")
}

impl Turn {
    pub fn begin(store: &Store, workspace: &Path) -> Self {
        Self::begin_with(store, workspace, take_held)
    }

    fn begin_with(
        store: &Store,
        workspace: &Path,
        snapshot: fn(&Store, &Path) -> io::Result<Snapshot>,
    ) -> Self {
        let _undo = UNDO.lock().unwrap_or_else(|e| e.into_inner());
        let workspace = workspace
            .canonicalize()
            .unwrap_or_else(|_| workspace.into());
        let shared = Arc::new(AtomicBool::new(false));
        if let Ok(mut active) = ACTIVE.get_or_init(Mutex::default).lock() {
            for (_, entries) in active.iter().filter(|(folder, entries)| !entries.is_empty() && one_sees_the_other(folder, &workspace)) {
                shared.store(true, Ordering::SeqCst);
                for e in entries.iter() {
                    e.store(true, Ordering::SeqCst)
                }
            }
            active.entry(workspace.clone()).or_default().push(shared.clone())
        } else {
            shared.store(true, Ordering::SeqCst)
        }
        // A capture may not even start until its durable hold and shared
        // lease exist. An ordinary read/write failure before a runtime sees
        // a before copy can discard the unused hold; a crash cannot.
        let (before,hold)=match retention::CaptureHold::begin(store,&workspace){
            Ok(mut hold)=>match snapshot(store,&workspace){
                Ok(before)=>match hold.before(store,&before){
                    Ok(())=>(Ok(before),Some(hold)),
                    Err(e)=>(Err(e),Some(hold)),
                },
                Err(e)=>{let _=hold.release();(Err(e),None)}
            },
            Err(e)=>(Err(e),None),
        };
        Self { before, workspace, shared, hold }
    }
    /// The same reasons Electron returns on caps. Never forward a path-bearing OS error to the thread.
    pub(crate) fn refusal(&self) -> Option<&'static str> {
        let why = self.before.as_ref().err()?.to_string();
        [TOO_MANY_FILES, TOO_MANY_BYTES].into_iter().find(|note| *note == why)
    }

    pub fn is_shared(&self) -> bool {
        self.shared.load(Ordering::SeqCst)
    }

    /// Removes this turn from `ACTIVE` once its runtime process has exited, so a run started while the
    /// after-snapshot is still being taken (or started by the relay afterwards) is not marked as sharing the folder
    /// with a finished run (`qa-0365-concurrency.test.ts`).
    pub fn leave_active(&self) {
        if let Ok(mut a) = ACTIVE.get_or_init(Mutex::default).lock()
            && let Some(v) = a.get_mut(&self.workspace)
        {
            v.retain(|e| !Arc::ptr_eq(e, &self.shared));
            if v.is_empty() {
                a.remove(&self.workspace);
            }
        }
    }

    /// Reads the pre-turn UTF-8 text of `rel` from this turn's checkpoint, bounded to `MAX_COMPARED_FILE_BYTES`.
    pub fn before_text(&self, store: &Store, rel: &str) -> Option<String> {
        safe(&self.workspace, rel).ok()?;
        let hash = self.before.as_ref().ok()?.files.get(rel)?;
        let dir = base(store, &self.workspace).ok()?;
        let bytes = blob(&dir, hash).ok()?;
        read_utf8_up_to(&bytes, 2 * 1024 * 1024)
    }

    pub fn finish(self, store: &Store, id: &str) -> io::Result<()> {
        self.finish_reporting_edits(store, id).map(|_| ())
    }
    pub fn finish_reporting_edits(self, store: &Store, id: &str) -> io::Result<bool> {
        self.finish_reporting_changes(store, id).map(|(edited, _)| edited)
    }

    /// As `finish_reporting_edits`, with the paths the host itself saw change (A2.17): None when another run shared
    /// the folder, since then the host cannot say whose change a path was.
    pub fn finish_reporting_changes(self, store: &Store, id: &str) -> io::Result<(bool, Option<Vec<String>>)> {
        self.finish_with(store, id, take_held)
    }

    fn finish_with(
        mut self,
        store: &Store,
        id: &str,
        snapshot: fn(&Store, &Path) -> io::Result<Snapshot>,
    ) -> io::Result<(bool, Option<Vec<String>>)> {
        self.leave_active();
        let before = self
            .before
            .as_ref()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let hold=self.hold.as_mut().ok_or_else(||io::Error::other("Checkpoint hold unavailable"))?;
        hold.starting_after(store,id)?;
        let after = match snapshot(store, &self.workspace){
            Ok(after)=>after,
            Err(e)=>{
                // The runtime is over and no after snapshot exists: no
                // consumer could use this incomplete turn's bytes.
                if let Some(hold)=self.hold.take(){let _=hold.release();}
                return Err(e);
            }
        };
        hold.after(store,&after)?;
        let edited = before.files != after.files;
        let mut not = before.not_kept.clone();
        not.extend(after.not_kept.iter().cloned());
        not.sort();
        not.dedup();
        // Only in one of the two listings, and in the folder all along: the turn neither made nor removed them.
        let unseen: Vec<&String> = after.files.keys().filter(|p| !before.files.contains_key(*p) && before.had_unseen(p))
            .chain(before.files.iter().filter(|(p, was)| !after.files.contains_key(*p) && still_there(&self.workspace, p, was, &after)).map(|(p, _)| p))
            .collect();
        let modes: BTreeMap<_, _> = before.modes.iter().filter(|(p, _)| !after.files.contains_key(*p)).collect();
        let own_repositories: std::collections::BTreeSet<&String> = before.own_repositories.union(&after.own_repositories).collect();
        let value = json!({"workspace":self.workspace,"before":before.files,"after":after.files,"notKept":not,"unseen":unseen,"ownRepositories":own_repositories,"modes":modes,"shared":self.shared.load(Ordering::SeqCst),"holdId":hold.token()});
        #[cfg(test)] retention::pause_at("before-record");
        retention::durable_save(
            store,
            &base(store, &self.workspace)?.join("turns"),
            &format!("{}.json", valid_id(id)?),
            value.to_string().as_bytes(),
        )?;
        #[cfg(test)] retention::pause_at("record-written");
        let seen = (!self.shared.load(Ordering::SeqCst)).then(|| changed(&value));
        // The write is durable before releasing its hold. The operation's
        // existing worker can collect only once the lease is no longer held.
        if let Some(hold)=self.hold.take(){let _=hold.release();}
        let _=retention::collect(store,&self.workspace);
        Ok((edited, seen))
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        self.leave_active();
    }
}
/// A file that left the listing and not the folder. One found under a new spelling of its name is not that.
fn still_there(workspace: &Path, path: &str, was: &str, after: &Snapshot) -> bool {
    safe(workspace, path).and_then(|full| bytes(&full)).is_ok_and(|now| hash(&now) == was)
        && !after.files.keys().any(|p| p.to_lowercase() == path.to_lowercase())
}
fn valid_id(id: &str) -> io::Result<&str> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        Err(io::Error::other("Invalid turn"))
    } else {
        Ok(id)
    }
}
pub fn records(store: &Store, workspace: &Path) -> io::Result<Vec<(String, Value)>> {
    let root=base(store,workspace)?;
    let Some(_lease)=retention::read_lease(store,&root)? else{return Ok(vec![])};
    let dir=root.join("turns");
    let entries=match fs::read_dir(dir){
        Ok(entries)=>entries,
        Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(vec![]),
        Err(e)=>return Err(e),
    };
    let mut out=vec![];
    for e in entries {
        let e=e?;
        let path=e.path();
        let Some(id)=path.file_stem().and_then(|p|p.to_str()).filter(|s|valid_id(s).is_ok()) else{continue};
        let mut value:Value=retention::read_json(store,&path)?.ok_or_else(||io::Error::other("The turn's Undo record could not be read."))?;
        if !value.is_object(){return Err(io::Error::other("The turn's Undo record could not be read."));}
        if let Some(receipt)=retention::receipt(store,&root,id)?{
            value["undone"]=receipt;
        }else if retention::claim_exists(store,&root,id)?{
            #[cfg(windows)]
            if let Ok(Some(p))=undo_windows::Journal::single(store,&root,id,&value).and_then(|j|j.checked_pending(&value)){
                value["undoResume"]=json!(p.path);
                out.push((id.to_owned(),value));
                continue;
            }
            value["undoUnknown"]=json!(true);
        }
        out.push((id.to_owned(),value));
    }
    out.sort_by(|a,b|b.0.cmp(&a.0));
    Ok(out)
}

/// Read-only per-turn diffs reconstructed from checkpoint before/after blobs. Empty when shared or absent.
/// Whether a turn's own checkpoint has been written. The engine finishes it after the turn's last ledger record, so a
/// window that reads the turn as ended a moment earlier would find no diff and take "nothing changed" for an answer.
pub fn turn_recorded(store: &Store, workspace: &Path, id: &str) -> bool {
    let Ok(id)=valid_id(id) else{return false};
    let Ok(workspace)=workspace.canonicalize() else{return false};
    let Ok(dir)=base(store,&workspace) else{return false};
    let Ok(Some(_lease))=retention::read_lease(store,&dir) else{return false};
    match fs::symlink_metadata(dir.join("turns").join(format!("{id}.json"))){
        Ok(meta)=>meta.is_file(),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>retention::retired(store,&dir,&workspace,id).is_ok_and(|r|r.is_some()),
        Err(_)=>false,
    }
}

pub fn turn_diffs(
    store: &Store,
    workspace: &Path,
    id: &str,
) -> io::Result<Vec<crate::changes::File>> {
    let id = valid_id(id)?;
    let workspace = workspace.canonicalize().unwrap_or_else(|_| workspace.to_path_buf());
    let dir = base(store, &workspace)?;
    let Some(_lease)=retention::read_lease(store,&dir)? else{return Ok(Vec::new())};
    #[cfg(test)] retention::pause_at("reader-held");
    let turn_path=dir.join("turns").join(format!("{id}.json"));
    let Some(value)=retention::read_json::<Value>(store,&turn_path)? else{
        // A retired record is known finished but has no retained copy;
        // an invalid retirement receipt is a read failure, not empty.
        retention::retired(store,&dir,&workspace,id)?;
        return Ok(Vec::new());
    };
    if value["shared"] == true {
        return Ok(Vec::new());
    }
    let before: Files = serde_json::from_value(value["before"].clone())?;
    let after: Files = serde_json::from_value(value["after"].clone())?;
    let mut out = Vec::new();
    for path in changed(&value) {
        let b_hash = before.get(&path);
        let a_hash = after.get(&path);
        if b_hash.is_none() && a_hash.is_none() {
            continue;
        }
        let status = match (b_hash, a_hash) {
            (None, Some(_)) => "ADDED",
            (Some(_), None) => "DELETED",
            _ => "MODIFIED",
        };
        let b_bytes = match b_hash {
            Some(h) => blob(&dir, h)?,
            None => Vec::new(),
        };
        let a_bytes = match a_hash {
            Some(h) => blob(&dir, h)?,
            None => Vec::new(),
        };
        let hunks = if b_bytes.contains(&0) || a_bytes.contains(&0) {
            Vec::new()
        } else if let (Ok(old), Ok(new)) = (std::str::from_utf8(&b_bytes), std::str::from_utf8(&a_bytes)) {
            unified_hunks(old, new)
        } else {
            Vec::new()
        };
        out.push(crate::changes::File {
            path,
            status: status.into(),
            hunks,
        });
    }
    Ok(out)
}

fn split_diff_lines(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<&str> = s.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    lines
}

/// Build unified-diff hunks (3-line context) between two text versions.
pub(crate) fn unified_hunks(old: &str, new: &str) -> Vec<crate::changes::Hunk> {
    use crate::changes::{Hunk, Row};
    let a = split_diff_lines(old);
    let b = split_diff_lines(new);
    let mut prefix = 0usize;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while prefix + suffix < a.len()
        && prefix + suffix < b.len()
        && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let am = a.len() - prefix - suffix;
    let bm = b.len() - prefix - suffix;
    if am == 0 && bm == 0 {
        return Vec::new();
    }
    let mut ops: Vec<(char, Option<usize>, Option<usize>, String)> = Vec::with_capacity(a.len() + b.len());
    for i in 0..prefix {
        ops.push((' ', Some(i + 1), Some(i + 1), a[i].to_owned()));
    }
    let a_mid = &a[prefix..prefix + am];
    let b_mid = &b[prefix..prefix + bm];
    if (am + 1).saturating_mul(bm + 1) <= 2_000_000 {
        let cols = bm + 1;
        let mut dp = vec![0u32; (am + 1) * cols];
        for i in (0..am).rev() {
            for j in (0..bm).rev() {
                dp[i * cols + j] = if a_mid[i] == b_mid[j] {
                    dp[(i + 1) * cols + (j + 1)] + 1
                } else {
                    dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0usize, 0usize);
        while i < am || j < bm {
            if i < am && j < bm && a_mid[i] == b_mid[j] {
                ops.push((' ', Some(prefix + i + 1), Some(prefix + j + 1), a_mid[i].to_owned()));
                i += 1;
                j += 1;
            } else if i < am && (j == bm || dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)]) {
                ops.push(('-', Some(prefix + i + 1), None, a_mid[i].to_owned()));
                i += 1;
            } else {
                ops.push(('+', None, Some(prefix + j + 1), b_mid[j].to_owned()));
                j += 1;
            }
        }
    } else {
        for (i, line) in a_mid.iter().enumerate() {
            ops.push(('-', Some(prefix + i + 1), None, (*line).to_owned()));
        }
        for (j, line) in b_mid.iter().enumerate() {
            ops.push(('+', None, Some(prefix + j + 1), (*line).to_owned()));
        }
    }
    for k in 0..suffix {
        ops.push((
            ' ',
            Some(a.len() - suffix + k + 1),
            Some(b.len() - suffix + k + 1),
            a[a.len() - suffix + k].to_owned(),
        ));
    }

    const CTX: usize = 3;
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (idx, op) in ops.iter().enumerate() {
        if op.0 == ' ' {
            continue;
        }
        let start = idx.saturating_sub(CTX);
        let end = (idx + CTX + 1).min(ops.len());
        if let Some(last) = ranges.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
        } else {
            ranges.push((start, end));
        }
    }

    ranges
        .into_iter()
        .map(|(start, end)| {
            let slice = &ops[start..end];
            let old_start = slice.iter().find_map(|o| o.1).unwrap_or(0);
            let new_start = slice.iter().find_map(|o| o.2).unwrap_or(0);
            let rows = slice
                .iter()
                .map(|(kind, old_no, new_no, text)| Row {
                    kind: *kind,
                    old: *old_no,
                    new: *new_no,
                    text: text.clone(),
                })
                .collect();
            Hunk {
                old: old_start,
                new: new_start,
                heading: String::new(),
                rows,
            }
        })
        .collect()
}
/// Undo's receipt for a turn, if it was undone: what was put back and what was left (read only; no lock is taken).
pub fn undone(store: &Store, workspace: &Path, id: &str) -> Option<Value> {
    let workspace = workspace.canonicalize().ok()?;
    let dir=base(store,&workspace).ok()?;
    let _lease=retention::read_lease(store,&dir).ok()??;
    retention::receipt(store,&dir,valid_id(id).ok()?).ok()?
}
/// What a turn's foot may offer (Electron checkpoints.ts `state`, TurnUndo): nothing, nothing because the folder was
/// shared, Undo for so many files, or what Undo already did.
pub const CHECKPOINT_BUSY:&str="Checkpoint copies are in use. Try again when the turn has finished.";
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoState {
    None,
    Shared,
    Unknown(String),
    Resume { path:String },
    /// `own_repositories`: the ones inside the folder, whose changes Undo does not reach.
    Ready { files: usize, not_kept: Vec<String>, own_repositories: Vec<String> },
    Undone { restored: Vec<String>, left_alone: Vec<(String, String)> },
}

/// The turn's undo state, in Electron's order: undone first, then shared, then ready when it changed a file.
pub fn undo_state(store: &Store, workspace: &Path, id: &str) -> UndoState {
    fn read(store:&Store,workspace:&Path,id:&str)->io::Result<UndoState>{
        let id=valid_id(id)?;
        let workspace=workspace.canonicalize()?;
        let dir=base(store,&workspace)?;
        let Some(_lease)=retention::read_lease(store,&dir)? else{return Ok(UndoState::None)};
        let state=undo_read(store,&dir,&workspace,id)?;
        if let Some(record)=state.record.as_ref(){validate_undo_record(record,&workspace)?;}
        if let Some(receipt)=state.receipt{return Ok(UndoState::from_receipt(&receipt));}
        if state.claimed{
            #[cfg(windows)]
            if let Some(record)=state.record.as_ref(){
                let journal=undo_windows::Journal::single(store,&dir,id,record)?;
                if let Some(p)=journal.checked_pending(record)?{return Ok(UndoState::Resume{path:p.path});}
            }
            return Err(io::Error::other(retention::CLAIMED));
        }
        let Some(record)=state.record else{return Ok(UndoState::None)};
        if record["shared"]==true{return Ok(UndoState::Shared);}
        match changed(&record).len(){
            0=>Ok(UndoState::None),
            files=>Ok(UndoState::Ready{files,not_kept:strings(&record["notKept"]),own_repositories:strings(&record["ownRepositories"])}),
        }
    }
    read(store,workspace,id).unwrap_or_else(|e|{
        let why=e.to_string();
        UndoState::Unknown(if why==retention::CLAIMED||why==CHECKPOINT_BUSY{why}else{"The turn's Undo record could not be read.".into()})
    })
}
struct UndoRead{record:Option<Value>,receipt:Option<Value>,claimed:bool}
fn undo_read(store:&Store,dir:&Path,workspace:&Path,id:&str)->io::Result<UndoRead>{
    let unknown=||io::Error::other("The turn's Undo record could not be read.");
    let record=retention::read_json::<Value>(store,&dir.join("turns").join(format!("{id}.json")))?;
    let receipt=retention::receipt(store,dir,id)?;
    let claimed=retention::claim_exists(store,dir,id)?;
    let retired=retention::retired(store,dir,workspace,id)?;
    if record.is_none(){
        // A deliberately retired turn is known to have no retained copy.
        // A lost record with a claim or receipt, or a lost known receipt,
        // must not be confused with that known answer.
        if retired==Some(true)&&receipt.is_none(){return Err(unknown());}
        if receipt.is_some()&&retired!=Some(true){return Err(unknown());}
        if claimed&&receipt.is_none(){return Err(io::Error::other(retention::CLAIMED));}
    }
    if retired==Some(true)&&receipt.is_none(){return Err(unknown());}
    Ok(UndoRead{record,receipt,claimed})
}
/// Browser-facing state (main/index.ts:3442–3452). Unreadable/claimed is
/// unknown, not a missing record. Retired receipts retain their result.
pub fn undo_state_checked(store:&Store,workspace:&Path,id:&str)->io::Result<Value>{
    let id=valid_id(id)?;
    let workspace=workspace.canonicalize()?;
    let dir=base(store,&workspace)?;
    let Some(_lease)=retention::read_lease(store,&dir)? else{return Ok(json!({"kind":"none"}))};
    undo_state_unleased(store,&dir,&workspace,id)
}
fn undo_state_unleased(store:&Store,dir:&Path,workspace:&Path,id:&str)->io::Result<Value>{
    let state=undo_read(store,dir,workspace,id)?;
    if let Some(record)=state.record.as_ref(){validate_undo_record(record,workspace)?;}
    if let Some(receipt)=state.receipt{return typed_undo_receipt(&receipt);}
    if state.claimed{
        #[cfg(windows)]
        if let Some(record)=state.record.as_ref(){
            let journal=undo_windows::Journal::single(store,dir,id,record)?;
            if let Some(p)=journal.checked_pending(record)?{return Ok(json!({"kind":"ready","files":1,"notKept":[],"resume":p.path}));}
        }
        return Err(io::Error::other(retention::CLAIMED));
    }
    let Some(record)=state.record else{return Ok(json!({"kind":"none"}));};
    if record["shared"]==true{return Ok(json!({"kind":"shared"}));}
    let files=changed(&record).len();
    if files==0{Ok(json!({"kind":"none"}))}
    else{Ok(json!({"kind":"ready","files":files,"notKept":record["notKept"]}))}
}

fn validate_undo_record(record:&Value,workspace:&Path)->io::Result<()>{
    let unknown=||io::Error::other("The turn's Undo record could not be read.");
    if record["workspace"].as_str().map(Path::new)!=Some(workspace)
        || !record["shared"].is_boolean()
        || !record["notKept"].as_array().is_some_and(|rows|rows.iter().all(Value::is_string))
        || !["before","after"].iter().all(|key|record[key].as_object().is_some_and(|rows|rows.values().all(|h|
            h.as_str().is_some_and(|h|h.len()==64&&h.bytes().all(|b|b.is_ascii_hexdigit())))))
    {return Err(unknown());}
    Ok(())
}

fn typed_undo_receipt(receipt:&Value)->io::Result<Value>{
    let malformed=||io::Error::other("The turn's Undo receipt could not be read.");
    let at=receipt["at"].as_str().ok_or_else(||io::Error::other("This Undo receipt did not record its time."))?;
    if chrono::DateTime::parse_from_rfc3339(at).is_err(){return Err(malformed());}
    let restored=receipt["restored"].as_array().filter(|a|a.iter().all(Value::is_string)).ok_or_else(malformed)?;
    let left=receipt["leftAlone"].as_array().ok_or_else(malformed)?;
    let left=left.iter().map(|row|Some(json!({"path":row["path"].as_str()?,"why":row["why"].as_str()?})))
        .collect::<Option<Vec<_>>>().ok_or_else(malformed)?;
    Ok(json!({"kind":"undone","at":at,"restored":restored,"leftAlone":left}))
}

/// What the Undo card adds when a repository of its own stands inside the folder; nothing when there is none.
pub fn not_covered_words(own_repositories: &[String]) -> String {
    match own_repositories {
        [] => String::new(),
        [one] => format!(" Not covered: changes inside {one}, a repository of its own."),
        several => format!(" Not covered: changes inside {}, each a repository of its own.", several.join(", ")),
    }
}
/// The same, from a turn's record.
pub fn not_covered_by(record: &Value) -> String {
    not_covered_words(&strings(&record["ownRepositories"]))
}
fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_owned)).collect()
}

impl UndoState {
    /// Undo's receipt as the state it leaves: what was put back, and each file left alone with why.
    pub fn from_receipt(receipt: &Value) -> Self {
        let left_alone = receipt["leftAlone"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|f| (f["path"].as_str().unwrap_or("").to_owned(), f["why"].as_str().unwrap_or("").to_owned()))
            .collect();
        UndoState::Undone { restored: strings(&receipt["restored"]), left_alone }
    }

    /// TurnUndo's `putBack`: Undo ran and put at least one file back, so the card above may say "undone".
    pub fn put_back(&self) -> bool {
        matches!(self, UndoState::Undone { restored, .. } if !restored.is_empty())
    }
}

/// A receipt, as Undo leaves one, for a test of what follows an undone turn.
#[cfg(test)]
pub(crate) fn put_receipt(store: &Store, workspace: &Path, id: &str, receipt: &Value) {
    let dir = base(store, workspace).unwrap().join("receipts");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{id}.json")), receipt.to_string()).unwrap();
}
pub fn changed(v: &Value) -> Vec<String> {
    let before: Files = serde_json::from_value(v["before"].clone()).unwrap_or_default();
    let after: Files = serde_json::from_value(v["after"].clone()).unwrap_or_default();
    let mut paths: Vec<_> = before
        .keys()
        .chain(after.keys())
        .filter(|p| {
            before.get(*p) != after.get(*p)
                && !["notKept", "unseen"].iter().any(|key| v[key]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|n| n.as_str() == Some(p.as_str()))))
        })
        .cloned()
        .collect();
    paths.sort();
    paths.dedup();
    paths
}
pub fn undo(store: &Store, workspace: &Path, id: &str) -> io::Result<Value> {
    if crate::engine_api::shared() {
        return crate::engine_api::api().undo_checkpoint(workspace, id).map_err(io::Error::other);
    }
    undo_here(store, workspace, id)
}

pub(crate) fn undo_here(store: &Store, workspace: &Path, id: &str) -> io::Result<Value> {
    undo_impl(store,workspace,id,false)
}
/// The browser's typed state is checked under the same undo/folder gate,
/// not just in an earlier UI read.
pub(crate) fn undo_here_checked(store:&Store,workspace:&Path,id:&str)->io::Result<Value>{
    undo_impl(store,workspace,id,true)
}
fn undo_impl(store:&Store,workspace:&Path,id:&str,typed:bool)->io::Result<Value>{
    #[cfg(windows)]
    let workspace_authority=crate::store_windows::WorkspaceUndo::open(store,workspace)?;
    #[cfg(windows)]
    let workspace=workspace_authority.root();
    #[cfg(not(windows))]
    let canonical = workspace.canonicalize()?;
    #[cfg(not(windows))]
    let workspace = canonical.as_path();
    let _lock = UNDO
        .lock()
        .map_err(|_| io::Error::other("Undo unavailable"))?;
    if ACTIVE
        .get_or_init(Mutex::default)
        .lock()
        .map_err(|_| io::Error::other("Undo unavailable"))?
        .keys()
        .any(|busy| one_sees_the_other(busy, workspace))
    {
        return Err(io::Error::other("A turn is still running in this folder."));
    }
    let id=valid_id(id)?;
    let dir=base(store,workspace)?;
    let _lease=retention::undo_lease(store,&dir)?;
    if typed {
        let state=undo_state_unleased(store,&dir,workspace,id)?;
        if state["kind"]!="ready" && state["kind"]!="resume"{return Ok(state);}
    }
    let state=undo_read(store,&dir,workspace,id)?;
    if let Some(mut saved)=state.receipt{
        if typed{return typed_undo_receipt(&saved);}
        if let Some(object)=saved.as_object_mut(){object.remove("at");}
        return Ok(saved);
    }
    #[cfg(not(windows))]
    if state.claimed{return Err(io::Error::other(retention::CLAIMED));}
    let value=state.record.ok_or_else(||io::Error::other("No record of what this turn changed was kept."))?;
    if value["shared"] == true {
        return Err(io::Error::other(
            "This turn shared its folder with another run.",
        ));
    }
    #[cfg(windows)]
    validate_undo_record(&value,workspace)?;
    let before: Files = serde_json::from_value(value["before"].clone())?;
    let after: Files = serde_json::from_value(value["after"].clone())?;
    // Claim before any filesystem mutation. A legacy claim cannot be
    // replayed; Windows may resume only its exact durable pending file.
    #[cfg(windows)]
    let journal=undo_windows::Journal::single(store,&dir,id,&value)?;
    #[cfg(windows)]
    let pending=if state.claimed{
        Some(journal.checked_pending(&value)?.ok_or_else(||io::Error::other(retention::CLAIMED))?)
    }else{
        if journal.pending()?.is_some(){return Err(io::Error::other(retention::CLAIMED));}
        retention::claim(store,&dir,id)?;
        None
    };
    #[cfg(not(windows))]
    retention::claim(store,&dir,id)?;
    let mut restored = vec![];
    let mut left = vec![];
    let paths = changed(&value);
    let respelled = respelled(workspace, &paths, &before, &after);
    for p in paths {
        #[cfg(windows)]
        if pending.is_some(){
            if let Some(why)=journal.outcome(&p)?{
                match why{None=>restored.push(p),Some(why)=>left.push(json!({"path":p,"why":why}))}
                continue;
            }
            if pending.as_ref().is_some_and(|pending|pending.path!=p){
                left.push(json!({"path":p,"why":"Undo was interrupted before this file was put back."}));
                continue;
            }
        }
        #[cfg(not(windows))]
        if respelled.values().any(|old| *old == p) {
            continue; // with its new spelling
        }
        let result = (|| -> io::Result<()> {
            #[cfg(windows)]
            if respelled.iter().any(|(new, old)| *new == p || *old == p) {
                return Err(io::Error::other("only the capitals in its name changed"));
            }
            #[cfg(not(windows))]
            {
            let full = safe(workspace, &p)?;
            store.check(&full)?;
            let current = match bytes(&full) {
                Ok(b) => Some(hash(&b)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(e) => return Err(e),
            };
            if current.as_ref() != after.get(&p) {
                return Err(io::Error::other(if current.is_none() {
                    "removed since the turn"
                } else {
                    "changed since the turn"
                }));
            }
            }
            #[cfg(not(windows))]
            let old_spelling = respelled.get(&p);
            #[cfg(windows)]
            let old_spelling: Option<&String> = None;
            let content = before
                .get(old_spelling.unwrap_or(&p))
                .map(|was| {
                    #[cfg(windows)]
                    let content=undo_windows::blob(store,&dir,was)?;
                    #[cfg(not(windows))]
                    let content = fs::read(dir.join("blobs").join(was))?;
                    if hash(&content) != *was {
                        return Err(io::Error::other("kept bytes are damaged"));
                    }
                    Ok(content)
                })
                .transpose()?;
            #[cfg(windows)]
            {
                let old=pending.as_ref().map(|pending|undo_windows::blob(store,&dir,&pending.old)).transpose()?;
                let resume=pending.as_ref().zip(old.as_deref()).map(|(p,bytes)|(p.identity,bytes));
                workspace_authority.restore(&p,after.get(&p),content.as_deref(),resume,|identity|{
                    let old=after.get(&p).ok_or_else(||io::Error::other("The interrupted Undo record could not be read."))?;
                    let wanted=before.get(&p).ok_or_else(||io::Error::other("The interrupted Undo record could not be read."))?;
                    journal.begin(&p,identity,old,wanted)
                })?;
            }
            #[cfg(not(windows))]
            {
                restore(workspace, &p, after.get(&p), content.as_deref(), value["modes"][&p].as_u64())?;
                if let Some(old) = old_spelling {
                    respell(workspace, &p, old)?;
                }
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                #[cfg(windows)]
                journal.finish(&p,None)?;
                #[cfg(not(windows))]
                restored.extend(respelled.get(&p).cloned());
                restored.push(p);
                #[cfg(all(windows,test))]
                retention::pause_at("job250-undo-file-written");
            }
            #[cfg(windows)]
            Err(e) if e.get_ref().is_some_and(|source|source.is::<crate::store_windows::WorkspaceUndoUncertain>())=>return Err(e),
            #[cfg(windows)]
            Err(e) if pending.is_some()&&!e.get_ref().is_some_and(|source|source.is::<crate::store_windows::WorkspaceUndoResumeRefused>())=>{
                // The journaled file may still have torn bytes. A failed
                // open, read of a kept copy, or progress receipt is NOT a
                // checked refusal; retain its pending authority so a
                // deliberate later retry can verify it again.
                return Err(io::Error::other(retention::CLAIMED));
            }
            Err(e) => {
                let why=e.to_string();
                #[cfg(windows)]
                journal.finish(&p,Some(why.clone()))?;
                left.push(json!({"path":p,"why":why}));
            },
        }
    }
    #[cfg(test)] retention::pause_at("undo-written");
    let receipt = json!({"at":crate::ledger_write::now(),"restored":restored,"leftAlone":left});
    retention::durable_save(
        store,
        &dir.join("receipts"),
        &format!("{id}.json"),
        receipt.to_string().as_bytes(),
    )?;
    #[cfg(windows)]
    journal.remove_completed(&changed(&value));
    if typed{return typed_undo_receipt(&receipt);}
    let mut raw=receipt; raw.as_object_mut().expect("undo receipt object").remove("at");
    Ok(raw)
}

/// The new spelling of each name that a turn wrote in other capitals only, with the old one, on a drive that takes the two
/// for one name. As two changes, the old name is "changed since" and the new one a file the turn made: Undo deleted it.
fn respelled(workspace: &Path, paths: &[String], before: &Files, after: &Files) -> BTreeMap<String, String> {
    let gone: BTreeMap<String, &String> = paths.iter().filter(|p| before.contains_key(*p) && !after.contains_key(*p)).map(|p| (p.to_lowercase(), p)).collect();
    if gone.is_empty() {
        return BTreeMap::new();
    }
    let one_file = |a: &str, b: &str| {
        let (Ok(a), Ok(b)) = (fs::symlink_metadata(workspace.join(a)), fs::symlink_metadata(workspace.join(b))) else { return false };
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            (a.dev(), a.ino()) == (b.dev(), b.ino())
        }
        #[cfg(not(unix))]
        {
            a.len() == b.len()
        }
    };
    paths
        .iter()
        .filter(|p| !before.contains_key(*p))
        .filter_map(|new| gone.get(&new.to_lowercase()).filter(|old| one_file(new, old)).map(|old| (new.clone(), (*old).clone())))
        .collect()
}
/// Gives the first part of the name that differs its old capitals: the file, or the folder it is in.
#[cfg(not(windows))]
fn respell(workspace: &Path, new: &str, old: &str) -> io::Result<()> {
    let (mut from, mut to) = (workspace.to_owned(), workspace.to_owned());
    for (n, o) in Path::new(new).components().zip(Path::new(old).components()) {
        from.push(n);
        to.push(o);
        if n != o {
            fs::rename(&from, &to)?;
            from.clone_from(&to);
        }
    }
    Ok(())
}

/// What putting back the files some turns changed would do (Electron 0.502 `reverseChanges`, 0.512 all or none): the
/// files that can go back exactly as they were before the first of those turns, and each that cannot, with why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PutBackPlan {
    /// Files that would go back, sorted.
    pub files: Vec<String>,
    /// Files (or turns with no record) that cannot, with why. Any one of them holds back the whole set.
    pub cannot: Vec<(String, String)>,
    steps: Vec<PutBackStep>,
    /// The turns whose own changes the set holds, each with the files it changed that go back.
    turns: Vec<(String, Vec<String>)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct PutBackStep {
    path: String,
    /// The hash the file has now (the newest turn's after), which the write checks again.
    expected: Option<String>,
    /// The hash and bytes it goes back to; None: the file did not exist, so it goes.
    target_hash: Option<String>,
    target: Option<Vec<u8>>,
    /// The bytes it has now, to write back if a later file in the set cannot be written.
    now: Option<Vec<u8>>,
    /// The permissions a file that is gone comes back with.
    mode: Option<u64>,
}

fn read_utf8_up_to(bytes: &[u8], max: usize) -> Option<String> {
    if bytes.len() > max || bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes.to_vec()).ok()
}

/// Reads a file's UTF-8 text from a recorded turn checkpoint (`before` state), refusing traversal, symlinks, or unknown ids.
pub fn file_at(store: &Store, workspace: &Path, id: &str, rel: &str) -> Option<String> {
    if id.eq_ignore_ascii_case("head") {
        return None;
    }
    let valid = valid_id(id).ok()?;
    let workspace = workspace.canonicalize().ok()?;
    safe(&workspace, rel).ok()?;
    let dir = base(store, &workspace).ok()?;
    let _lease=retention::read_lease(store,&dir).ok()??;
    let record:Value=retention::read_json(store,&dir.join("turns").join(format!("{valid}.json"))).ok()??;
    let hash = record["before"][rel].as_str()?;
    let bytes = blob(&dir, hash).ok()?;
    read_utf8_up_to(&bytes, 2 * 1024 * 1024)
}

fn blob(dir: &Path, hash_wanted: &str) -> io::Result<Vec<u8>> {
    let content = fs::read(dir.join("blobs").join(hash_wanted))?;
    if hash(&content) != hash_wanted {
        return Err(io::Error::other("kept bytes are damaged"));
    }
    Ok(content)
}

/// Read only. The turns are the ones an edit sets aside, oldest first. A turn already undone is skipped (its files are
/// back); a turn with no record of what it changed, or one that shared its folder with another run, holds the set
/// back; a file that changed since the newest turn left it, or whose turns' records do not follow one another, cannot
/// go back exactly.
pub fn plan_put_back(store: &Store, workspace: &Path, turns: &[String]) -> io::Result<PutBackPlan> {
    let workspace=workspace.canonicalize()?;
    let dir=base(store,&workspace)?;
    let _lease=retention::read_lease(store,&dir)?;
    plan_put_back_unleased(store,&workspace,&dir,turns)
}
fn plan_put_back_unleased(store:&Store,workspace:&Path,dir:&Path,turns:&[String])->io::Result<PutBackPlan>{
    let mut chains: BTreeMap<String, Vec<(String, Option<String>, Option<String>)>> = BTreeMap::new();
    let mut plan = PutBackPlan::default();
    let mut undone = Vec::new();
    let mut modes = BTreeMap::new();
    for id in turns {
        if valid_id(id).is_err() {
            plan.cannot.push((id.clone(), "it is not a reply of this folder".into()));
            continue;
        }
        let state=match undo_read(store,dir,workspace,id){
            Ok(state)=>state,
            Err(why)=>{plan.cannot.push((format!("a reply ({id})"),why.to_string()));continue;}
        };
        if let Some(receipt)=state.receipt{
            // A partial Undo is a real receipt but is not a
            // proof that all of this turn's changes are back. Never let
            // an all-or-none put-back skip the remaining files as done.
            if let Some(left)=receipt["leftAlone"].as_array().filter(|rows|!rows.is_empty()){
                plan.cannot.extend(left.iter().map(|row|(
                    row["path"].as_str().unwrap_or(id).to_owned(),
                    row["why"].as_str().unwrap_or("the previous Undo left this file alone").to_owned()
                )));
                continue;
            }
            undone.push(id);continue;
        }
        if state.claimed{plan.cannot.push((format!("a reply ({id})"),retention::CLAIMED.into()));continue;}
        let Some(value)=state.record else{
            plan.cannot.push((format!("a reply ({id})"),"no record of what it changed was kept".into()));
            continue;
        };
        if let Err(why)=validate_undo_record(&value,workspace){
            plan.cannot.push((format!("a reply ({id})"),why.to_string()));continue;
        }
        let paths = changed(&value);
        if value["shared"] == true && !paths.is_empty() {
            plan.cannot.extend(paths.into_iter().map(|p| (p, "the reply shared this folder with another run".into())));
            continue;
        }
        let before: Files = serde_json::from_value(value["before"].clone()).unwrap_or_default();
        let after: Files = serde_json::from_value(value["after"].clone()).unwrap_or_default();
        for p in paths {
            modes.insert(p.clone(), value["modes"][&p].as_u64());
            chains.entry(p.clone()).or_default().push((id.clone(), before.get(&p).cloned(), after.get(&p).cloned()));
        }
    }
    #[cfg(windows)]
    let authority=if chains.is_empty(){None}else{Some(crate::store_windows::WorkspaceUndo::open(store,workspace)?)};
    'files: for (path, chain) in chains {
        if chain.windows(2).any(|w| w[0].2 != w[1].1) {
            plan.cannot.push((path, "the replies' recorded changes do not follow one another".into()));
            continue;
        }
        let checked = (|| -> io::Result<Option<PutBackStep>> {
            #[cfg(windows)]
            let now=authority.as_ref().ok_or_else(||io::Error::other("Undo unavailable"))?.read(&path)?;
            #[cfg(not(windows))]
            let now={
                let full = safe(&workspace, &path)?;
                store.check(&full)?;
                match bytes(&full) {
                    Ok(b) => Some(b),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                    Err(e) => return Err(e),
                }
            };
            let (_, _, newest) = chain.last().expect("a chain has a turn");
            let (_, oldest, _) = &chain[0];
            let current = now.as_ref().map(|b| hash(b));
            if current != *newest {
                return Err(io::Error::other(if current.is_none() { "removed since the replies" } else { "changed since the replies" }));
            }
            if current == *oldest {
                return Ok(None);
            }
            #[cfg(windows)]
            let target=oldest.as_ref().map(|h|undo_windows::blob(store,dir,h)).transpose()?;
            #[cfg(not(windows))]
            let target = oldest.as_ref().map(|h| blob(&dir, h)).transpose()?;
            Ok(Some(PutBackStep { path: path.clone(), expected: current, target_hash: oldest.clone(), target, now, mode: modes.get(&path).copied().flatten() }))
        })();
        match checked {
            Ok(Some(step)) => plan.steps.push(step),
            Ok(None) => continue 'files,
            Err(e) => plan.cannot.push((path, e.to_string())),
        }
    }
    plan.files = plan.steps.iter().map(|s| s.path.clone()).collect();
    // One already undone keeps its own claim and receipt: a second claim is refused, and nothing would go back.
    for id in turns.iter().filter(|id| !undone.contains(id)) {
        let own: Vec<String> = plan.steps.iter().map(|s| s.path.clone()).filter(|p| changed_by(&dir, id, p)).collect();
        if !own.is_empty() {
            plan.turns.push((id.clone(), own));
        }
    }
    Ok(plan)
}

/// Whether the turn's record lists this path as changed.
fn changed_by(dir: &Path, id: &str, path: &str) -> bool {
    fs::read(dir.join("turns").join(format!("{id}.json"))).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| changed(&v).iter().any(|p| p == path))
}

/// 0.502 and 0.512: put back what the set-aside turns changed, all of it or none. Nothing is written when any file
/// cannot go back (the answer says which could have: `heldBack`); a write that fails puts back the ones already written.
/// The turns whose files went back are then marked undone, as Undo marks one. Never while a turn runs in the folder.
/// Answers `{"putBack": [...], "leftAlone": [{path, why}], "heldBack": [...]}`.
pub fn put_back(store: &Store, workspace: &Path, turns: &[String]) -> io::Result<Value> {
    if crate::engine_api::shared() {
        return crate::engine_api::api().put_back_checkpoint(workspace, turns).map_err(io::Error::other);
    }
    put_back_here(store, workspace, turns)
}

pub(crate) fn put_back_here(store: &Store, workspace: &Path, turns: &[String]) -> io::Result<Value> {
    #[cfg(windows)]
    let authority=crate::store_windows::WorkspaceUndo::open(store,workspace)?;
    #[cfg(windows)]
    let workspace=authority.root();
    #[cfg(not(windows))]
    let canonical = workspace.canonicalize()?;
    #[cfg(not(windows))]
    let workspace = canonical.as_path();
    let _lock = UNDO.lock().map_err(|_| io::Error::other("Undo unavailable"))?;
    if ACTIVE.get_or_init(Mutex::default).lock().map_err(|_| io::Error::other("Undo unavailable"))?.keys().any(|busy| one_sees_the_other(busy, workspace)) {
        return Err(io::Error::other("A turn is still running in this folder."));
    }
    let dir=base(store,workspace)?;
    let _lease=retention::undo_lease(store,&dir)?;
    let plan=plan_put_back_unleased(store,workspace,&dir,turns)?;
    let words = |held: &[(String, String)]| held.iter().map(|(path, why)| json!({"path": path, "why": why})).collect::<Vec<_>>();
    if !plan.cannot.is_empty() {
        return Ok(json!({"putBack": [], "leftAlone": words(&plan.cannot), "heldBack": plan.files}));
    }
    #[cfg(windows)]
    let journal=undo_windows::Journal::batch(store,&dir,turns,&plan)?;
    #[cfg(windows)]
    if journal.pending()?.is_some(){return Err(io::Error::other(retention::CLAIMED));}
    // A multi-turn put-back is an Undo too. A crash after any write may
    // leave an unknown result, so claim all its exact turns first.
    let mut claims:Vec<&str>=vec![];
    for (id,_) in &plan.turns{
        if let Err(e)=retention::claim(store,&dir,id){
            // No working file has been touched yet. Our already-created
            // claims can be released; that failing claim remains unknown.
            for id in &claims{let _=retention::release_claim(store,&dir,id);}
            return Err(e);
        }
        claims.push(id);
    }
    let mut done: Vec<&PutBackStep> = Vec::new();
    for step in &plan.steps {
        #[cfg(windows)]
        let result=authority.restore(&step.path,step.expected.as_ref(),step.target.as_deref(),None,|identity|{
            journal.begin(&step.path,identity,step.expected.as_deref().ok_or_else(||io::Error::other(retention::CLAIMED))?,
                step.target_hash.as_deref().ok_or_else(||io::Error::other(retention::CLAIMED))?)
        }).and_then(|()|journal.clear_pending(&step.path).map_err(|_|io::Error::other(crate::store_windows::WorkspaceUndoUncertain)));
        #[cfg(not(windows))]
        let result=restore(workspace, &step.path, step.expected.as_ref(), step.target.as_deref(), step.mode);
        if let Err(error)=result {
            #[cfg(windows)]
            if error.get_ref().is_some_and(|source|source.is::<crate::store_windows::WorkspaceUndoUncertain>()) || journal.pending()?.is_some(){
                return Err(io::Error::other(retention::CLAIMED));
            }
            // The ones already written go back to how they were, so the folder is never half put back.
            let mut restored=true;
            for undo in done.iter().rev() {
                #[cfg(windows)]
                {
                    let answer=authority.restore(&undo.path,undo.target_hash.as_ref(),undo.now.as_deref(),None,|identity|{
                        journal.begin(&undo.path,identity,undo.target_hash.as_deref().ok_or_else(||io::Error::other(retention::CLAIMED))?,
                            undo.expected.as_deref().ok_or_else(||io::Error::other(retention::CLAIMED))?)
                    }).and_then(|()|journal.clear_pending(&undo.path));
                    if answer.is_err(){restored=false;break;}
                }
                #[cfg(not(windows))]
                {restored&=restore(workspace,&undo.path,undo.target_hash.as_ref(),undo.now.as_deref(), None).is_ok();}
            }
            // The failed step may itself have an uncertain result. Only
            // a full proof of unchanged original bytes releases claims.
            #[cfg(windows)]
            let original=plan.steps.iter().all(|step|authority.read(&step.path).is_ok_and(|now|now.as_deref().map(hash)==step.expected));
            #[cfg(not(windows))]
            let original=plan.steps.iter().all(|step|{
                safe(workspace,&step.path).ok().is_some_and(|path|match bytes(&path){
                    Ok(now)=>Some(hash(&now))==step.expected,
                    Err(e) if e.kind()==io::ErrorKind::NotFound=>step.expected.is_none(),
                    Err(_)=>false,
                })
            });
            if restored&&original{for id in &claims{let _=retention::release_claim(store,&dir,id);}}
            #[cfg(windows)]
            if !restored || !original{return Err(io::Error::other(retention::CLAIMED));}
            let others: Vec<&String> = plan.files.iter().filter(|p| **p != step.path).collect();
            return Ok(json!({"putBack": [], "leftAlone": [{"path": step.path, "why": format!("it could not be written ({error})")}], "heldBack": others}));
        }
        done.push(step);
    }
    #[cfg(test)] retention::pause_at("put-back-written");
    // Each turn's files are back: Undo has nothing to do on it, and the panel shows it undone.
    #[cfg(windows)]
    let mut receipts_saved=true;
    for (id, own) in &plan.turns {
        let receipt = json!({"at":crate::ledger_write::now(),"restored": own, "leftAlone": [], "putBackByEdit": true});
        if let Err(error) = retention::durable_save(store, &dir.join("receipts"), &format!("{id}.json"), receipt.to_string().as_bytes()) {
            #[cfg(windows)]
            {receipts_saved=false;}
            eprintln!("The put-back receipt for {id} was not kept: {error}");
        }
    }
    #[cfg(windows)]
    if receipts_saved{journal.remove_completed(&[]);}else{return Err(io::Error::other(retention::CLAIMED));}
    Ok(json!({"putBack": plan.files, "leftAlone": [], "heldBack": []}))
}

#[cfg(test)]
#[path = "putting_back_tests.rs"]
mod putting_back_tests;

#[cfg(test)]
#[path = "checkpoint_undo_parity_tests.rs"]
mod checkpoint_undo_parity_tests;

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) struct Temp(pub(super) PathBuf);
    impl Temp {
        fn new() -> Self {
            static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let p = std::env::temp_dir().join(format!(
                "undo-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(p.join("workspace")).unwrap();
            Self(p)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    pub(super) fn setup() -> (Temp, Store, PathBuf) {
        let t = Temp::new();
        let store = Store::with_codex(t.0.join("native"), t.0.join("electron"), vec![]).unwrap();
        let ws = t.0.join("workspace");
        fs::write(ws.join("notes"), b"one\r\ntwo\r\n").unwrap();
        fs::write(ws.join("gone"), b"\0binary\xff").unwrap();
        (t, store, ws)
    }
    fn edit(ws: &Path) {
        fs::write(ws.join("notes"), b"one\r\nTWO\r\n").unwrap();
        fs::remove_file(ws.join("gone")).unwrap();
        fs::write(ws.join("made"), b"new\n").unwrap();
    }
    fn is_git(w: &Path) {
        assert!(std::process::Command::new("git").args(["init", "-q"]).current_dir(w).status().unwrap().success());
    }
    fn undo_turn(s: &Store, w: &Path, id: &str, work: impl FnOnce()) -> Value {
        let turn = Turn::begin(s, w);
        assert!(turn.before.is_ok(), "{:?}", turn.before);
        work();
        turn.finish(s, id).unwrap();
        undo(s, w, id).unwrap()
    }
    /// Files that were in the folder all along and only came into the listing: Undo has no copy of them, and leaves them.
    #[test]
    fn undo_never_deletes_what_git_did_not_list_before_the_turn() {
        let (_t, s, w) = setup();
        is_git(&w);
        fs::write(w.join(".gitignore"), "private.env\ndata/\n").unwrap();
        fs::write(w.join("private.env"), "key").unwrap();
        fs::create_dir_all(w.join("data/deep")).unwrap();
        fs::write(w.join("data/deep/rows.csv"), "1,2").unwrap();
        fs::create_dir_all(w.join("app/src")).unwrap();
        is_git(&w.join("app"));
        fs::write(w.join("app/src/main.rs"), "fn main() {}").unwrap();
        let receipt = undo_turn(&s, &w, "run_unignored", || {
            fs::write(w.join(".gitignore"), "").unwrap();
            fs::remove_dir_all(w.join("app/.git")).unwrap();
            fs::write(w.join("made"), "new").unwrap();
        });
        assert_eq!(receipt["restored"], json!([".gitignore", "made"]), "{receipt}");
        for (kept, words) in [("private.env", "key"), ("data/deep/rows.csv", "1,2"), ("app/src/main.rs", "fn main() {}")] {
            assert_eq!(fs::read_to_string(w.join(kept)).unwrap(), words);
        }
        assert!(!w.join("made").exists());
    }
    #[test]
    fn undo_never_deletes_what_the_plain_listing_leaves_out_when_the_turn_makes_a_repository() {
        let (_t, s, w) = setup();
        fs::create_dir_all(w.join(".config")).unwrap();
        fs::write(w.join(".config/mine.toml"), "a = 1").unwrap();
        fs::create_dir_all(w.join("node_modules/pkg")).unwrap();
        fs::write(w.join("node_modules/pkg/index.js"), "1").unwrap();
        undo_turn(&s, &w, "run_init", || is_git(&w));
        assert_eq!(fs::read_to_string(w.join(".config/mine.toml")).unwrap(), "a = 1");
        assert_eq!(fs::read_to_string(w.join("node_modules/pkg/index.js")).unwrap(), "1");
    }
    #[cfg(unix)]
    #[test]
    fn a_link_that_a_turn_replaced_with_a_file_is_not_taken_away_by_undo() {
        let (_t, s, w) = setup();
        std::os::unix::fs::symlink("notes", w.join("linked.md")).unwrap();
        undo_turn(&s, &w, "run_link", || {
            fs::remove_file(w.join("linked.md")).unwrap();
            fs::write(w.join("linked.md"), "written through").unwrap();
        });
        assert_eq!(fs::read_to_string(w.join("linked.md")).unwrap(), "written through");
    }
    /// A file the turn told git to ignore is still in the folder: not deleted, so nothing about it is undone.
    #[test]
    fn a_file_the_turn_only_hid_from_git_is_not_called_deleted() {
        let (_t, s, w) = setup();
        is_git(&w);
        fs::write(w.join("local.cfg"), "mine").unwrap();
        let turn = Turn::begin(&s, &w);
        fs::write(w.join(".gitignore"), "local.cfg\n").unwrap();
        let (_, seen) = turn.finish_reporting_changes(&s, "run_hid").unwrap();
        assert_eq!(seen, Some(vec![".gitignore".to_owned()]));
    }
    #[test]
    fn undo_gives_a_name_its_old_capitals_and_keeps_the_file() {
        let (_t, s, w) = setup();
        fs::write(w.join("README.md"), "words").unwrap();
        fs::create_dir(w.join("Docs")).unwrap();
        fs::write(w.join("Docs/one.md"), "one").unwrap();
        fs::write(w.join("Docs/two.md"), "two").unwrap();
        let receipt = undo_turn(&s, &w, "run_capitals", || {
            fs::rename(w.join("README.md"), w.join("readme.md")).unwrap();
            fs::rename(w.join("Docs"), w.join("docs")).unwrap();
            fs::write(w.join("docs/two.md"), "two, changed").unwrap();
        });
        let names = |dir: &Path| {
            let mut names: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        };
        #[cfg(not(windows))]
        {
            assert_eq!(receipt["leftAlone"], json!([]), "{receipt}");
            assert!(names(&w).contains(&"README.md".to_owned()) && names(&w).contains(&"Docs".to_owned()), "{:?}", names(&w));
            assert_eq!(fs::read_to_string(w.join("Docs/two.md")).unwrap(), "two");
        }
        let _ = (&receipt, &names);
        assert_eq!(fs::read_to_string(w.join("README.md")).or_else(|_| fs::read_to_string(w.join("readme.md"))).unwrap(), "words");
        assert_eq!(fs::read_to_string(w.join("Docs/one.md")).or_else(|_| fs::read_to_string(w.join("docs/one.md"))).unwrap(), "one");
    }
    #[test]
    fn a_turn_in_a_folder_inside_this_one_is_a_turn_in_this_one() {
        let (_t, s, w) = setup();
        let inner = w.join("packages/app");
        fs::create_dir_all(&inner).unwrap();
        let (outer_turn, inner_turn) = (Turn::begin(&s, &w), Turn::begin(&s, &inner));
        assert!(outer_turn.is_shared() && inner_turn.is_shared());
        fs::write(inner.join("theirs"), "theirs").unwrap();
        outer_turn.finish(&s, "run_outer").unwrap();
        assert!(undo(&s, &w, "run_outer").is_err());
        inner_turn.finish(&s, "run_inner").unwrap();
        // One that still runs in there holds an Undo out here back.
        undo_turn(&s, &w, "run_alone", || fs::write(w.join("a"), "a").unwrap());
        let turn = Turn::begin(&s, &w);
        fs::write(w.join("b"), "b").unwrap();
        turn.finish(&s, "run_before").unwrap();
        let running = Turn::begin(&s, &inner);
        assert!(undo(&s, &w, "run_before").unwrap_err().to_string().contains("still running"));
        drop(running);
        undo(&s, &w, "run_before").unwrap();
    }
    #[test]
    fn a_teammates_own_copy_and_a_repository_inside_this_one_are_folders_of_their_own() {
        let (_t, s, w) = setup();
        is_git(&w);
        for inside in [".locust/worktrees/tm_a", "vendor/lib"] {
            fs::create_dir_all(w.join(inside)).unwrap();
        }
        is_git(&w.join("vendor/lib"));
        for inside in [".locust/worktrees/tm_a", "vendor/lib"] {
            let (outer, inner) = (Turn::begin(&s, &w), Turn::begin(&s, &w.join(inside)));
            assert!(!outer.is_shared() && !inner.is_shared(), "{inside}");
        }
    }
    #[cfg(unix)]
    #[test]
    fn a_deleted_file_comes_back_with_the_permissions_it_had() {
        use std::os::unix::fs::PermissionsExt;
        let (_t, s, w) = setup();
        for (name, mode) in [("run.sh", 0o755), ("private.key", 0o600), ("plain", 0o644)] {
            fs::write(w.join(name), name).unwrap();
            fs::set_permissions(w.join(name), fs::Permissions::from_mode(mode)).unwrap();
        }
        undo_turn(&s, &w, "run_deleted", || for name in ["run.sh", "private.key", "plain"] { fs::remove_file(w.join(name)).unwrap() });
        for (name, mode) in [("run.sh", 0o755), ("private.key", 0o600), ("plain", 0o644)] {
            assert_eq!(fs::metadata(w.join(name)).unwrap().permissions().mode() & 0o777, mode, "{name}");
        }
    }
    #[cfg(unix)]
    #[test]
    fn an_undo_that_could_not_write_leaves_nothing_of_its_own_in_the_folder() {
        let (_t, s, w) = setup();
        let turn = Turn::begin(&s, &w);
        fs::write(w.join("notes"), "changed").unwrap();
        turn.finish(&s, "run_full").unwrap();
        FAIL_ONE_RESTORE.set(true);
        let receipt = undo(&s, &w, "run_full").unwrap();
        assert!(receipt["leftAlone"].to_string().contains("disk is full"), "{receipt}");
        assert_eq!(fs::read_to_string(w.join("notes")).unwrap(), "changed");
        assert!(!fs::read_dir(&w).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".locust-undo")));
    }
    /// A file an earlier Undo had to leave holds the whole put-back, and is named.
    #[test]
    fn an_edit_does_not_say_all_is_back_when_an_undo_left_a_file() {
        let (_t, s, w) = setup();
        let turn = Turn::begin(&s, &w);
        fs::write(w.join("a"), "a").unwrap();
        fs::write(w.join("b"), "b").unwrap();
        turn.finish(&s, "run_partly").unwrap();
        fs::write(w.join("b"), "b, and the person's").unwrap();
        undo(&s, &w, "run_partly").unwrap();
        let plan = plan_put_back(&s, &w, &["run_partly".to_owned()]).unwrap();
        assert_eq!(plan.cannot.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["b"]);
    }
    /// An Undo that was started for a turn whose record is gone is not "nothing to undo".
    #[test]
    fn a_started_undo_without_its_record_is_not_called_none() {
        let (_t, s, w) = setup();
        assert_eq!(undo_state_checked(&s, &w, "run_1").unwrap()["kind"], "none");
        let claims = base(&s, &w.canonicalize().unwrap()).unwrap().join("claims");
        fs::create_dir_all(&claims).unwrap();
        fs::write(claims.join("run_1.json"), b"{}").unwrap();
        assert!(undo_state_checked(&s, &w, "run_1").is_err());
        assert_eq!(undo_state_checked(&s, &w, "run_2").unwrap()["kind"], "none", "only that turn");
    }
    #[test]
    fn restores_bytes_edits_additions_and_deletions_once() {
        let (_t, s, w) = setup();
        let turn = Turn::begin(&s, &w);
        edit(&w);
        turn.finish(&s, "run_1").unwrap();
        let records = records(&s, &w).unwrap();
        assert_eq!(changed(&records[0].1), vec!["gone", "made", "notes"]);
        let result = undo(&s, &w, "run_1").unwrap();
        assert_eq!(result["restored"].as_array().unwrap().len(), 3);
        assert_eq!(fs::read(w.join("notes")).unwrap(), b"one\r\ntwo\r\n");
        assert_eq!(fs::read(w.join("gone")).unwrap(), b"\0binary\xff");
        assert!(!w.join("made").exists());
        fs::write(w.join("made"), "made again").unwrap();
        assert_eq!(undo(&s, &w, "run_1").unwrap(), result);
        assert_eq!(fs::read_to_string(w.join("made")).unwrap(), "made again");
        assert!(!w.join(".git").exists());
    }
    #[test]
    fn later_edits_and_removals_are_left_alone() {
        let (_t, s, w) = setup();
        let turn = Turn::begin(&s, &w);
        edit(&w);
        turn.finish(&s, "run_1").unwrap();
        fs::write(w.join("notes"), "the person wrote this").unwrap();
        fs::remove_file(w.join("made")).unwrap();
        let r = undo(&s, &w, "run_1").unwrap();
        assert_eq!(r["leftAlone"].as_array().unwrap().len(), 2);
        assert_eq!(
            fs::read_to_string(w.join("notes")).unwrap(),
            "the person wrote this"
        );
        assert!(
            r["leftAlone"]
                .to_string()
                .contains("removed since the turn")
        );
    }
    #[test]
    fn overlapping_turns_are_never_offered_or_undone() {
        let (_t, s, w) = setup();
        let a = Turn::begin(&s, &w);
        let b = Turn::begin(&s, &w);
        edit(&w);
        assert!(undo(&s, &w, "absent").is_err());
        a.finish(&s, "run_a").unwrap();
        b.finish(&s, "run_b").unwrap();
        for (_, r) in records(&s, &w).unwrap() {
            assert_eq!(r["shared"], true)
        }
        assert!(undo(&s, &w, "run_a").is_err());
    }
    #[test]
    fn a_turn_that_left_active_does_not_mark_the_next_turn_as_shared() {
        let (_t, s, w) = setup();
        let a = Turn::begin(&s, &w);
        a.leave_active();
        let b = Turn::begin(&s, &w);
        assert!(!a.is_shared());
        assert!(!b.is_shared());
        a.finish(&s, "run_a").unwrap();
        b.finish(&s, "run_b").unwrap();
    }
    // TurnUndo's states (checkpoints.ts `state`): nothing without a record or a change, nothing for a shared folder,
    // Undo for so many files, then what Undo did, which stays said.
    #[test]
    fn a_turns_foot_offers_undo_only_for_its_own_change_then_says_what_undo_did() {
        let (_t, s, w) = setup();
        assert_eq!(undo_state(&s, &w, "run_1"), UndoState::None);
        let quiet = Turn::begin(&s, &w);
        quiet.finish(&s, "run_quiet").unwrap();
        assert_eq!(undo_state(&s, &w, "run_quiet"), UndoState::None);
        let turn = Turn::begin(&s, &w);
        edit(&w);
        turn.finish(&s, "run_1").unwrap();
        assert_eq!(undo_state(&s, &w, "run_1"), UndoState::Ready { files: 3, not_kept: vec![], own_repositories: vec![] });
        assert!(!undo_state(&s, &w, "run_1").put_back());
        undo(&s, &w, "run_1").unwrap();
        let after = undo_state(&s, &w, "run_1");
        assert!(matches!(&after, UndoState::Undone { restored, left_alone } if restored.len() == 3 && left_alone.is_empty()), "{after:?}");
        assert!(after.put_back());
        let a = Turn::begin(&s, &w);
        let b = Turn::begin(&s, &w);
        edit(&w);
        a.finish(&s, "run_a").unwrap();
        b.finish(&s, "run_b").unwrap();
        assert_eq!(undo_state(&s, &w, "run_a"), UndoState::Shared);
        // Undo that put nothing back is not "undone" on the card.
        assert!(!UndoState::from_receipt(&serde_json::json!({"restored": [], "leftAlone": [{"path": "a", "why": "changed since"}]})).put_back());
    }
    #[test]
    fn without_git_walk_skips_dot_folders_and_dependencies() {
        let (_t, s, w) = setup();
        for name in [
            ".locust",
            ".git",
            "node_modules",
            "venv",
            "__pycache__",
            "site-packages",
        ] {
            fs::create_dir(w.join(name)).unwrap();
            fs::write(w.join(name).join("x"), "skip").unwrap()
        }
        let a = take_with_git(&s, &w, false).unwrap();
        assert_eq!(a.files.len(), 2);
        edit(&w);
        let b = take_with_git(&s, &w, false).unwrap();
        save(
            &s,
            &base(&s, &w).unwrap().join("turns"),
            "plain.json",
            json!({"workspace":w.canonicalize().unwrap(),"shared":false,"before":a.files,"after":b.files,"notKept":[]})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(
            undo(&s, &w, "plain").unwrap()["restored"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
    }
    #[test]
    fn git_ignore_and_raw_bytes_never_run_filters_or_fsmonitor() {
        let (_t, s, w) = setup();
        fs::write(w.join(".gitignore"), "ignored\n").unwrap();
        fs::write(w.join("ignored"), "skip").unwrap();
        fs::write(w.join(".gitattributes"), "* filter=evil\n").unwrap();
        changes::git(&w, &["init", "-q"]).unwrap();
        changes::git(&w, &["config", "core.fsmonitor", "touch should-not-exist"]).unwrap();
        let a = take(&s, &w).unwrap();
        assert!(!a.files.contains_key("ignored"));
        assert!(!w.join("should-not-exist").exists());
        assert_eq!(
            fs::read(base(&s, &w).unwrap().join("blobs").join(&a.files["notes"])).unwrap(),
            b"one\r\ntwo\r\n"
        );
    }
    #[test]
    fn too_large_files_named_never_deleted_by_undo() {
        let (_t, s, w) = setup();
        fs::write(w.join("large"), vec![0; MAX_FILE as usize + 1]).unwrap();
        let a = Turn::begin(&s, &w);
        assert_eq!(a.before.as_ref().unwrap().not_kept, vec!["large"]);
        fs::write(w.join("large"), "small now").unwrap();
        edit(&w);
        a.finish(&s, "large_turn").unwrap();
        undo(&s, &w, "large_turn").unwrap();
        assert_eq!(fs::read_to_string(w.join("large")).unwrap(), "small now");
    }
    #[test]
    fn refuses_traversal_and_symlink_restore() {
        let (_t, s, w) = setup();
        assert!(safe(&w, "../outside").is_err());
        assert!(safe(&w, "/absolute").is_err());
        let a = Turn::begin(&s, &w);
        edit(&w);
        a.finish(&s, "turn").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("gone", w.join("notes-link")).unwrap();
            assert!(safe(&w, "notes-link").is_err());
            fs::remove_file(w.join("notes")).unwrap();
            std::os::unix::fs::symlink("gone", w.join("notes")).unwrap();
            let r = undo(&s, &w, "turn").unwrap();
            assert!(r["leftAlone"].to_string().contains("symbolic link"));
        }
    }
    #[test]
    fn save_replaces_corrupt_blob_atomically() {
        let (_t, s, w) = setup();
        let dir = base(&s, &w).unwrap().join("blobs");
        fs::create_dir_all(&dir).unwrap();
        let content = b"hello-checkpoint-bytes";
        let name = hash(content);
        fs::write(dir.join(&name), b"partial").unwrap();
        save(&s, &dir, &name, content).unwrap();
        assert_eq!(fs::read(dir.join(&name)).unwrap(), content);
        save(&s, &dir, &name, content).unwrap();
        assert_eq!(fs::read(dir.join(&name)).unwrap(), content);
        assert!(
            !fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .any(|e| e.file_name().to_string_lossy().ends_with(".part"))
        );
    }
    #[test]
    fn unreadable_paths_are_skipped_not_fatal() {
        let (_t, s, w) = setup();
        fs::write(w.join("ok"), b"yes").unwrap();
        fs::write(w.join("secret"), b"no").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(w.join("secret"), fs::Permissions::from_mode(0o000)).unwrap();
        }
        #[cfg(windows)]
        let denied = {
            use std::os::windows::fs::OpenOptionsExt;
            let held=fs::OpenOptions::new().read(true).share_mode(0).open(w.join("secret")).unwrap();
            assert!(fs::read(w.join("secret")).is_err(), "the fixture really refuses a read");
            held
        };
        let snap = take_with_git(&s, &w, false).unwrap();
        #[cfg(windows)]
        drop(denied);
        assert!(snap.files.contains_key("ok"));
        assert!(!snap.files.contains_key("secret"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(w.join("secret"), fs::Permissions::from_mode(0o644));
        }
    }
    /// A file the copy could not read before the turn is not kept, so Undo leaves it alone: it was there before the
    /// turn, and Undo must never delete it as a file the turn made (checkpoints-plain.ts gives no Undo at all).
    /// Only a user that file permissions bind can see it fail; root reads the file anyway.
    #[test]
    fn undo_never_deletes_a_file_it_could_not_copy_before_the_turn() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let (_t, s, w) = setup();
            fs::write(w.join("data.csv"), b"keep").unwrap();
            fs::set_permissions(w.join("data.csv"), fs::Permissions::from_mode(0o000)).unwrap();
            let turn = Turn::begin(&s, &w);
            // The turn makes it readable again, and changes nothing else.
            fs::set_permissions(w.join("data.csv"), fs::Permissions::from_mode(0o644)).unwrap();
            turn.finish(&s, "run_unreadable").unwrap();
            let receipt = undo(&s, &w, "run_unreadable").unwrap();
            assert_eq!(fs::read(w.join("data.csv")).unwrap(), b"keep", "Undo deleted a file that was there before the turn");
            assert!(!receipt["restored"].as_array().unwrap().iter().any(|p| p == "data.csv"), "{receipt}");
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let (_t,s,w)=setup();
            fs::write(w.join("data.csv"),b"keep").unwrap();
            let held=fs::OpenOptions::new().read(true).share_mode(0).open(w.join("data.csv")).unwrap();
            assert!(fs::read(w.join("data.csv")).is_err(), "the fixture really refuses a read");
            let turn=Turn::begin(&s,&w);
            drop(held);
            turn.finish(&s,"run_unreadable").unwrap();
            let receipt=undo(&s,&w,"run_unreadable").unwrap();
            assert_eq!(fs::read(w.join("data.csv")).unwrap(),b"keep","Undo deleted a file that was there before the turn");
            assert!(!receipt["restored"].as_array().unwrap().iter().any(|p|p=="data.csv"),"{receipt}");
        }
    }
    /// A folder that lists its names and lets nothing in it be looked at (read, no search): the same rule.
    #[test]
    fn undo_never_deletes_a_file_it_could_not_look_at_before_the_turn() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let (_t, s, w) = setup();
            fs::create_dir(w.join("closed")).unwrap();
            fs::write(w.join("closed/data.csv"), b"keep").unwrap();
            fs::set_permissions(w.join("closed"), fs::Permissions::from_mode(0o444)).unwrap();
            let turn = Turn::begin(&s, &w);
            fs::set_permissions(w.join("closed"), fs::Permissions::from_mode(0o755)).unwrap();
            turn.finish(&s, "run_closed").unwrap();
            // Nothing the turn made: there may be nothing to undo at all.
            let _ = undo(&s, &w, "run_closed");
            assert_eq!(fs::read(w.join("closed/data.csv")).unwrap(), b"keep", "Undo deleted a file that was there before the turn");
        }
    }
    #[test]
    fn restore_keeps_existing_file_mode() {
        let (_t, s, w) = setup();
        fs::write(w.join("tool.sh"), b"#!/bin/sh\necho a\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(w.join("tool.sh"), fs::Permissions::from_mode(0o755)).unwrap();
            let turn = Turn::begin(&s, &w);
            fs::write(w.join("tool.sh"), b"#!/bin/sh\necho b\n").unwrap();
            fs::set_permissions(w.join("tool.sh"), fs::Permissions::from_mode(0o755)).unwrap();
            turn.finish(&s, "mode_turn").unwrap();
            undo(&s, &w, "mode_turn").unwrap();
            assert_eq!(fs::read(w.join("tool.sh")).unwrap(), b"#!/bin/sh\necho a\n");
            assert_eq!(
                fs::metadata(w.join("tool.sh"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o755
            );
        }
    }
    /// A kept copy damaged on the drive since the turn is never written into the folder: the file keeps what the turn
    /// left, and Undo says why it was left.
    #[test]
    fn undo_leaves_a_file_whose_kept_copy_is_damaged() {
        let (_t, s, w) = setup();
        let turn = Turn::begin(&s, &w);
        edit(&w);
        turn.finish(&s, "run_damaged").unwrap();
        let kept = base(&s, &w).unwrap().join("blobs").join(hash(b"one\r\ntwo\r\n"));
        assert!(kept.is_file(), "the copy of notes is kept");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&kept, fs::Permissions::from_mode(0o644)).unwrap();
        }
        fs::write(&kept, b"one\r\ntw").unwrap();
        let r = undo(&s, &w, "run_damaged").unwrap();
        assert_eq!(fs::read(w.join("notes")).unwrap(), b"one\r\nTWO\r\n", "the damaged copy is not written over the file");
        assert!(r["leftAlone"].to_string().contains("kept bytes are damaged"), "{r}");
        assert!(!r["restored"].to_string().contains("\"notes\""), "{r}");
    }
}

#[cfg(all(test, unix))]
thread_local! { static FAIL_ONE_RESTORE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// Hold each parent directory open without following links, including during the final write/removal.
#[cfg(unix)]
fn restore(
    root: &Path,
    relative: &str,
    expected: Option<&String>,
    content: Option<&[u8]>,
    was_mode: Option<u64>,
) -> io::Result<()> {
    use std::{
        ffi::CString,
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd},
            unix::ffi::OsStrExt,
        },
    };
    let c = |p: &std::ffi::OsStr| CString::new(p.as_bytes()).map_err(io::Error::other);
    let root_c = c(root.as_os_str())?;
    let raw = unsafe {
        libc::open(
            root_c.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut parent = unsafe { OwnedFd::from_raw_fd(raw) };
    let parts: Vec<_> = Path::new(relative).components().collect();
    for part in &parts[..parts.len() - 1] {
        let name = c(part.as_os_str())?;
        let mut raw = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
            )
        };
        if raw < 0
            && content.is_some()
            && io::Error::last_os_error().kind() == io::ErrorKind::NotFound
        {
            if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o755) } < 0 {
                return Err(io::Error::last_os_error());
            }
            raw = unsafe {
                libc::openat(
                    parent.as_raw_fd(),
                    name.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW,
                )
            };
        }
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        parent = unsafe { OwnedFd::from_raw_fd(raw) };
    }
    let name = c(parts
        .last()
        .ok_or_else(|| io::Error::other("outside this folder"))?
        .as_os_str())?;
    let raw = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW,
        )
    };
    // Keep the existing mode across replace-by-rename (Electron truncates in place and preserves it).
    let mut mode = was_mode.map_or(0o644, |was| was as libc::mode_t & 0o7777);
    let current = if raw < 0 {
        if io::Error::last_os_error().kind() != io::ErrorKind::NotFound {
            return Err(io::Error::last_os_error());
        }
        None
    } else {
        let mut f = unsafe { fs::File::from_raw_fd(raw) };
        let meta = f.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::other("not a regular file"));
        }
        use std::os::unix::fs::PermissionsExt;
        mode = meta.permissions().mode() as libc::mode_t & 0o7777;
        let mut b = Vec::new();
        Read::by_ref(&mut f)
            .take(MAX_FILE + 1)
            .read_to_end(&mut b)?;
        Some(hash(&b))
    };
    if current.as_ref() != expected {
        return Err(io::Error::other("changed since the turn"));
    }
    if let Some(content) = content {
        // Replace the directory entry so a hard link cannot change another file.
        let temp = CString::new(format!(
            ".locust-undo-{}-{}",
            &crate::checkpoints::hash(relative.as_bytes())[..16],
            crate::invariants::unique_nanos()
        ))
        .map_err(io::Error::other)?;
        let raw = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                temp.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
                0o600,
            )
        };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut f = unsafe { fs::File::from_raw_fd(raw) };
        #[cfg(test)]
        let content = if FAIL_ONE_RESTORE.take() { Err(io::Error::other("the disk is full")) } else { Ok(content) };
        #[cfg(not(test))]
        let content = Ok::<_, io::Error>(content);
        if let Err(err) = content.and_then(|content| f.write_all(content)).and_then(|()| f.sync_all()) {
            let _ = unsafe { libc::unlinkat(parent.as_raw_fd(), temp.as_ptr(), 0) };
            return Err(err);
        }
        if unsafe { libc::fchmod(f.as_raw_fd(), mode) } < 0 {
            let err = io::Error::last_os_error();
            let _ = unsafe { libc::unlinkat(parent.as_raw_fd(), temp.as_ptr(), 0) };
            return Err(err);
        }
        if unsafe {
            libc::renameat(
                parent.as_raw_fd(),
                temp.as_ptr(),
                parent.as_raw_fd(),
                name.as_ptr(),
            )
        } < 0
        {
            let err = io::Error::last_os_error();
            let _ = unsafe { libc::unlinkat(parent.as_raw_fd(), temp.as_ptr(), 0) };
            return Err(err);
        }
    } else if unsafe { libc::unlinkat(parent.as_raw_fd(), name.as_ptr(), 0) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
#[cfg(not(any(unix,windows)))]
fn restore(
    _root: &Path,
    _relative: &str,
    _expected: Option<&String>,
    _content: Option<&[u8]>,
    _was_mode: Option<u64>,
) -> io::Result<()> {
    Err(io::Error::other(
        "Safe Undo is unavailable on this platform.",
    ))
}

#[cfg(test)]
#[path = "too_big_remembered_tests.rs"]
mod too_big_remembered_tests;

#[cfg(test)]
#[path="checkpoint_stat_cache_tests.rs"]
mod stat_cache_tests;
