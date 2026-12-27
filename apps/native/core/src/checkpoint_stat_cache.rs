//! A checkpoint's optional memory of the bytes it already read. This is not a
//! hold: collection may remove any unreferenced hash, so reuse checks its
//! actual blob under the caller's capture lease. Corrupt/absent memory costs
//! another read, not an incomplete checkpoint.
use super::{MAX_FILES, MAX_FILE, save, retention};
use crate::{changes, store::Store};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, Metadata},
    io,
    path::Path,
    sync::OnceLock,
    time::{Duration, SystemTime, Instant},
};

const NAME: &str = "locust-kept-native.json";
const LIMIT: u64 = 32 * 1024 * 1024;
const RACY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    size: u64,
    modified: SystemTime,
    // Unix detects both replacement and a writer restoring its old mtime.
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    ctime: i64,
    #[cfg(unix)]
    ctime_ns: i64,
}
impl Stamp {
    fn of(meta: &Metadata) -> Option<Self> {
        if !meta.is_file() { return None; }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Some(Self {
            size: meta.len(),
            modified: meta.modified().ok()?,
            #[cfg(unix)] dev: meta.dev(),
            #[cfg(unix)] ino: meta.ino(),
            #[cfg(unix)] ctime: meta.ctime(),
            #[cfg(unix)] ctime_ns: meta.ctime_nsec(),
        })
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct KnownFile {
    source: Stamp,
    blob: Stamp,
    hash: String,
    kept_at: SystemTime,
}
type Entries = BTreeMap<String, KnownFile>;
fn valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn blob_stamp(dir: &Path, hash: &str) -> Option<Stamp> {
    if !valid_hash(hash) { return None; }
    let path = dir.join("blobs").join(hash);
    if !fs::symlink_metadata(path.parent()?).ok()?.is_dir() { return None; }
    Stamp::of(&fs::symlink_metadata(path).ok()?)
}

pub(super) struct Cache { prior: Entries, next: Entries }
impl Cache {
    pub(super) fn load(store: &Store, dir: &Path) -> Self {
        let prior: Entries = retention::checked_read(store, &dir.join(NAME), LIMIT)
            .ok().flatten().and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(|m: &Entries| m.len() <= MAX_FILES)
            .unwrap_or_default();
        Self { prior, next: Entries::new() }
    }

    /// The existing lease spans this check to safe hold publication.
    /// A recent, future or changed timestamp is never evidence of a match.
    pub(super) fn reuse(&mut self, dir: &Path, path: &str, meta: &Metadata) -> Option<String> {
        // On platforms without a stable change identity, timestamps alone
        // cannot certify replacement. Continue to keep a full copy.
        if !cfg!(unix) { return None; }
        let was = self.prior.get(path)?;
        let source = Stamp::of(meta)?;
        if source != was.source
            || !was.kept_at.duration_since(source.modified).is_ok_and(|age| age > RACY)
            || blob_stamp(dir, &was.hash).as_ref() != Some(&was.blob)
            || was.blob.size != source.size
        { return None; }
        let hash = was.hash.clone();
        self.next.insert(path.to_owned(), was.clone());
        Some(hash)
    }

    /// Only stable source metadata surrounding a real read can be remembered.
    pub(super) fn kept(&mut self, dir: &Path, path: &str, hash: &str, size: u64,
        before: &Metadata, after: &Metadata, kept_at: SystemTime)
    {
        let (Some(source), Some(later), Some(blob)) = (Stamp::of(before), Stamp::of(after), blob_stamp(dir, hash)) else { return; };
        if source != later || source.size != size || blob.size != size || size > MAX_FILE { return; }
        self.next.insert(path.to_owned(), KnownFile { source, blob, hash: hash.to_owned(), kept_at });
    }

    pub(super) fn persist(self, store: &Store, dir: &Path) {
        // Also drop names which disappeared or could not be read. The cache
        // is advisory; another process replacing it with an older complete
        // observation merely forces another metadata comparison/read.
        if self.next == self.prior { return; }
        if let Ok(bytes) = serde_json::to_vec(&self.next)
            && bytes.len() as u64 <= LIMIT
        {
            let _ = save(store, dir, NAME, &bytes);
        }
    }
}

static GIT_HERE: OnceLock<bool> = OnceLock::new();
pub(super) fn git_here(workspace: &Path) -> bool {
    *GIT_HERE.get_or_init(|| git(workspace, &["--version"]).is_ok())
}
pub(super) fn git(workspace: &Path, args: &[&str]) -> Result<String,String> {
    #[cfg(test)] metrics::process();
    changes::git(workspace,args)
}
fn listing_ready(store: &Store, dir: &Path) -> bool {
    // No remembered process map: the private repository might be removed.
    // An init interrupted before these files/dirs exist is not ready.
    let regular = |name: &str| fs::symlink_metadata(dir.join(name)).is_ok_and(|m|m.is_file());
    let folder = |name: &str| fs::symlink_metadata(dir.join(name)).is_ok_and(|m|m.is_dir());
    store.check(dir).is_ok_and(|p|p==dir)
        && regular("HEAD") && regular("config") && folder("objects") && folder("refs")
        && retention::checked_read(store,&dir.join("locust-owner"),32).ok().flatten().as_deref()==Some(b"native")
}
pub(super) fn ensure_listing(store: &Store, workspace: &Path, dir: &Path) -> io::Result<()> {
    if store.check(dir)?!=dir { return Err(io::Error::other("Checkpoint listing moved.")); }
    if listing_ready(store,dir) { return Ok(()); }
    let checkpoint = dir.parent().ok_or_else(||io::Error::other("Checkpoint store moved."))?;
    let lock = crate::shared_write::open_at(store,checkpoint,"listing-init").map_err(io::Error::other)?;
    let deadline=Instant::now()+Duration::from_secs(2);
    let _lock=loop {
        match lock.try_lock() {
            Ok(())=>break crate::shared_write::Locked::new(lock),
            Err(fs::TryLockError::WouldBlock) if Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(5)),
            Err(e)=>return Err(io::Error::other(e)),
        }
    };
    if listing_ready(store,dir) { return Ok(()); }
    // The checked writer prevents a replaced listing directory taking init
    // outside the checkpoint store. Do not reinitialise a sound store.
    let ordinary=crate::child_paths::text(dir)?;
    let _=crate::child_paths::ordinary(workspace)?;
    save(store,dir,"locust-owner",b"native")?;
    git(workspace,&["init","-q","--bare",&ordinary]).map_err(io::Error::other)?;
    Ok(())
}

#[cfg(test)]
pub(super) mod metrics {
    use std::cell::Cell;
    #[derive(Copy,Clone,Default,Debug,PartialEq,Eq)]
    pub(in super::super) struct Counts { pub files:u64,pub bytes:u64,pub blob_bytes:u64,pub processes:u64 }
    thread_local!{static COUNTS:Cell<Counts>=Cell::new(Counts::default());}
    pub(in super::super) fn take()->Counts{COUNTS.replace(Counts::default())}
    pub(in super::super) fn read(bytes:u64){let mut c=COUNTS.get();c.files+=1;c.bytes+=bytes;COUNTS.set(c);}
    pub(in super::super) fn blob_read(bytes:u64){let mut c=COUNTS.get();c.blob_bytes+=bytes;COUNTS.set(c);}
    pub(super) fn process(){let mut c=COUNTS.get();c.processes+=1;COUNTS.set(c);}
}
