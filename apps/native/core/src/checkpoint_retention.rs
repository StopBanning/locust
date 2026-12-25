//! Local checkpoint retention, separate from the project's working files.
//! A workspace lease spans capture/finish, reads and Undo/put-back. A turn's
//! durable hold is written before a capture can become visible to a runtime,
//! and remains until its final record is durable. Crash-unknown holds and
//! claims are never guessed away. Old data files without these birth marks
//! are not proof that their bytes can be removed.
use super::{Snapshot, base, hand_over, save, save_with, valid_id};
use crate::{shared_write::Locked, store::Store};
use serde::{Deserialize,Serialize,de::DeserializeOwned};
use serde_json::Value;
use std::{
    collections::{BTreeMap,BTreeSet},
    fs::{self,File,OpenOptions,TryLockError},
    io::{self,Read},
    path::{Path,PathBuf},
    time::{Duration,Instant,SystemTime},
};

const KEY:&str="checkpoint-use";
pub(super) const KEPT_TURNS:usize=60; // Electron checkpoints.ts:46–48
pub(super) const YOUNG:Duration=Duration::from_secs(60*60); // checkpoints-plain.ts:40,258,272
const MANAGED_MARK:&[u8]=b"Locust checkpoint blob v1";
const HOLD_VERSION:u32=1;
const MAX_RECORD_BYTES:u64=32*1024*1024;
const MAX_SCAN_ENTRIES:usize=250_000;
const MAX_SCAN_BYTES:u64=128*1024*1024;
const MAX_REFS:usize=600_000;
const MAX_TURN_REMOVALS:usize=64;
const MAX_BLOB_REMOVALS:usize=512;
const COLLECTION_TIME:Duration=Duration::from_secs(2);
const UNKNOWN:&str="The turn's Undo record could not be read.";
const HOLD_UNKNOWN:&str="Checkpoint copies are held by an unfinished or unreadable receipt.";
pub(super) const CLAIMED:&str="Undo was started but its answer was not confirmed. Check the files before asking again.";

fn unknown()->io::Error{io::Error::other(UNKNOWN)}
fn held()->io::Error{io::Error::other(HOLD_UNKNOWN)}

fn metadata(path:&Path)->io::Result<Option<fs::Metadata>>{
    match fs::symlink_metadata(path){
        Ok(m)=>Ok(Some(m)),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(None),
        Err(e)=>Err(e),
    }
}
fn checked_dir(path:&Path)->io::Result<bool>{
    match metadata(path)?{None=>Ok(false),Some(m) if m.is_dir()=>Ok(true),_=>Err(unknown())}
}
pub(super) fn checked_read(store:&Store,path:&Path,limit:u64)->io::Result<Option<Vec<u8>>>{
    if let Some(parent)=path.parent(){
        if !checked_dir(parent)?{return Ok(None);}
        if store.check(parent)?!=parent{return Err(unknown());}
    }
    match metadata(path)?{
        None=>return Ok(None),
        Some(m) if m.is_file()&&m.len()<=limit=>{},
        _=>return Err(unknown()),
    }
    let mut options=OpenOptions::new(); options.read(true);
    #[cfg(unix)]{
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK);
    }
    let file=options.open(path)?;
    if !file.metadata()?.is_file(){return Err(unknown());}
    #[cfg(any(target_os="macos",target_os="linux"))]
    store.check_open_file(&file)?;
    #[cfg(not(any(target_os="macos",target_os="linux")))]
    if store.check(path)?!=path{return Err(unknown());}
    let mut bytes=Vec::new(); file.take(limit+1).read_to_end(&mut bytes)?;
    if bytes.len() as u64>limit{return Err(unknown());}
    Ok(Some(bytes))
}
pub(super) fn read_json<T:DeserializeOwned>(store:&Store,path:&Path)->io::Result<Option<T>>{
    checked_read(store,path,MAX_RECORD_BYTES)?.map(|bytes|serde_json::from_slice(&bytes).map_err(io::Error::other)).transpose()
}
fn lease(store:&Store,dir:&Path,exclusive:bool,wait:Duration)->io::Result<Locked>{
    let file=crate::shared_write::open_at(store,dir,KEY).map_err(io::Error::other)?;
    let deadline=Instant::now()+wait;
    loop{
        let tried=if exclusive{file.try_lock()}else{file.try_lock_shared()};
        match tried{
            Ok(())=>return Ok(Locked::new(file)),
            Err(TryLockError::WouldBlock) if Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(5)),
            Err(TryLockError::WouldBlock)=>return Err(io::Error::other(super::CHECKPOINT_BUSY)),
            Err(TryLockError::Error(e))=>return Err(e),
        }
    }
}
pub(super) fn capture_lease(store:&Store,dir:&Path)->io::Result<Locked>{
    lease(store,dir,false,Duration::from_secs(2))
}
pub(super) fn read_lease(store:&Store,dir:&Path)->io::Result<Option<Locked>>{
    if !checked_dir(dir)?{return Ok(None);}
    lease(store,dir,false,Duration::from_millis(100)).map(Some)
}
pub(super) fn undo_lease(store:&Store,dir:&Path)->io::Result<Locked>{
    // No mutation runs while another process is capturing either copy,
    // reading its bytes, or undoing another turn in the same store.
    lease(store,dir,true,Duration::from_millis(100))
}

// A rename has to be durable before its predecessor is released. The Store
// writer syncs the file; Unix also syncs the containing directory.
#[cfg(test)]
thread_local!{static FAIL_DIR_SYNC:std::cell::RefCell<Option<PathBuf>>=const{std::cell::RefCell::new(None)};}
pub(super) fn sync_dir(dir:&Path)->io::Result<()>{
    #[cfg(test)]
    if FAIL_DIR_SYNC.with(|slot|{
        let mut slot=slot.borrow_mut();
        if slot.as_deref()==Some(dir){slot.take();true}else{false}
    }){return Err(io::Error::other("Fixture directory sync failed."));}
    #[cfg(unix)]{File::open(dir)?.sync_all()?;}
    #[cfg(not(unix))]{let _=dir;}
    Ok(())
}
pub(super) fn durable_save(store:&Store,dir:&Path,name:&str,bytes:&[u8])->io::Result<()>{
    save(store,dir,name,bytes)?;
    sync_dir(dir)?;
    // New directories themselves must be durable as well.
    if let Some(parent)=dir.parent(){sync_dir(parent)?;}
    Ok(())
}

/// Delete only a known regular file inside the checkpoint namespace. The
/// Unix unlink is relative to a directory walked without following links,
/// so a replacement symlink cannot turn collection into a project write.
fn remove_owned(store:&Store,path:&Path)->io::Result<()>{
    if !path.starts_with(store.root().join("checkpoints"))||store.check(path)?!=path
        ||!fs::symlink_metadata(path)?.is_file(){return Err(held());}
    #[cfg(unix)]{
        use std::{ffi::CString,os::fd::{AsRawFd,FromRawFd,OwnedFd},os::unix::ffi::OsStrExt};
        let parent=path.parent().ok_or_else(held)?;
        let name=CString::new(path.file_name().ok_or_else(held)?.as_bytes()).map_err(io::Error::other)?;
        let root=CString::new("/").map_err(io::Error::other)?;
        let flags=libc::O_RDONLY|libc::O_DIRECTORY|libc::O_NOFOLLOW|libc::O_CLOEXEC;
        let first=unsafe{libc::open(root.as_ptr(),flags)};
        if first<0{return Err(io::Error::last_os_error());}
        let mut current=unsafe{OwnedFd::from_raw_fd(first)};
        for part in parent.components(){
            let std::path::Component::Normal(part)=part else{
                if matches!(part,std::path::Component::RootDir){continue;}return Err(held());
            };
            let part=CString::new(part.as_bytes()).map_err(io::Error::other)?;
            let next=unsafe{libc::openat(current.as_raw_fd(),part.as_ptr(),flags)};
            if next<0{return Err(io::Error::last_os_error());}
            current=unsafe{OwnedFd::from_raw_fd(next)};
        }
        let mut stat:libc::stat=unsafe{std::mem::zeroed()};
        if unsafe{libc::fstatat(current.as_raw_fd(),name.as_ptr(),&mut stat,libc::AT_SYMLINK_NOFOLLOW)}<0{return Err(io::Error::last_os_error());}
        if stat.st_mode&libc::S_IFMT!=libc::S_IFREG{return Err(held());}
        if unsafe{libc::unlinkat(current.as_raw_fd(),name.as_ptr(),0)}<0{return Err(io::Error::last_os_error());}
        Ok(())
    }
    #[cfg(not(unix))]
    {fs::remove_file(path)}
}

fn valid_hash(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))}

/// The birth receipt precedes a formerly absent blob. A legacy blob is
/// deliberately not adopted merely because a new turn reads the same bytes:
/// an older interrupted capture may still name it without a hold.
pub(super) fn save_blob(store:&Store,dir:&Path,digest:&str,bytes:&[u8])->io::Result<()>{
    if !valid_hash(digest){return Err(unknown());}
    let path=dir.join("blobs").join(digest);
    match metadata(&path)?{
        // Marker and blob are only handed to the drive here: `sync_capture_dirs`
        // flushes it once for the whole capture. The capture has already
        // durably held the unknown pending state, so the directories can
        // be synced together once, before publishing the complete hold.
        // A lost birth mark would only leave unowned, uncollectible bytes.
        None=>save_with(store,&dir.join("managed-blobs"),digest,MANAGED_MARK,hand_over)?,
        Some(m) if m.is_file()=>{},
        _=>return Err(unknown()),
    }
    save_with(store,&dir.join("blobs"),digest,bytes,hand_over)
}

#[derive(Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="kebab-case")]
enum Phase{CapturingBefore,Before,CapturingAfter,After}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Held{
    version:u32,
    workspace:PathBuf,
    token:String,
    mission:Option<String>,
    phase:Phase,
    before:BTreeSet<String>,
    after:BTreeSet<String>,
}
impl Held{
    fn check(&self,workspace:&Path,token:&str)->io::Result<()>{
        if self.version!=HOLD_VERSION||self.workspace!=workspace||self.token!=token||valid_id(token).is_err()
            ||self.mission.as_deref().is_some_and(|id|valid_id(id).is_err())
            ||self.before.iter().chain(&self.after).any(|h|!valid_hash(h))
            ||self.before.len()>super::MAX_FILES||self.after.len()>super::MAX_FILES{return Err(held());}
        match self.phase{
            Phase::CapturingBefore if self.mission.is_none()&&self.before.is_empty()&&self.after.is_empty()=>Ok(()),
            Phase::Before if self.mission.is_none()&&self.after.is_empty()=>Ok(()),
            Phase::CapturingAfter if self.mission.is_some()&&self.after.is_empty()=>Ok(()),
            Phase::After if self.mission.is_some()=>Ok(()),
            _=>Err(held()),
        }
    }
}
pub(super) struct CaptureHold{
    _lease:Locked,
    dir:PathBuf,
    state:Held,
}
impl CaptureHold{
    pub(super) fn begin(store:&Store,workspace:&Path)->io::Result<Self>{
        let dir=base(store,workspace)?;
        if dir.starts_with(workspace){return Err(io::Error::other("Checkpoint data cannot be inside the folder being kept."));}
        let lease=capture_lease(store,&dir)?;
        let token=crate::native::uuid_v4().unwrap_or_else(|_|format!("{}-{}",std::process::id(),crate::invariants::unique_nanos()));
        valid_id(&token)?;
        let state=Held{version:HOLD_VERSION,workspace:workspace.to_owned(),token,mission:None,phase:Phase::CapturingBefore,before:BTreeSet::new(),after:BTreeSet::new()};
        let hold=Self{_lease:lease,dir,state};
        hold.persist(store)?;
        if let Some(parent)=hold.dir.parent(){sync_dir(parent)?;}
        #[cfg(test)] pause_at("before-pending");
        Ok(hold)
    }
    fn persist(&self,store:&Store)->io::Result<()>{
        durable_save(store,&self.dir.join("holds"),&format!("{}.json",self.state.token),&serde_json::to_vec(&self.state).map_err(io::Error::other)?)
    }
    /// On a Mac a full sync of any one of these also empties the drive's cache, so the copies `hand_over` left there
    /// are on the drive before the hold names them.
    fn sync_capture_dirs(&self)->io::Result<()>{
        for kind in ["blobs","managed-blobs"]{
            let dir=self.dir.join(kind);
            if checked_dir(&dir)?{sync_dir(&dir)?;}
        }
        sync_dir(&self.dir)
    }
    pub(super) fn before(&mut self,store:&Store,snapshot:&Snapshot)->io::Result<()>{
        self.state.before=snapshot.files.values().cloned().collect();
        self.state.phase=Phase::Before;
        self.sync_capture_dirs()?;
        self.persist(store)?;
        #[cfg(test)] pause_at("before-held");
        Ok(())
    }
    pub(super) fn starting_after(&mut self,store:&Store,id:&str)->io::Result<()>{
        self.state.mission=Some(valid_id(id)?.to_owned());
        self.state.phase=Phase::CapturingAfter;
        self.persist(store)?;
        #[cfg(test)] pause_at("after-pending");
        Ok(())
    }
    pub(super) fn after(&mut self,store:&Store,snapshot:&Snapshot)->io::Result<()>{
        self.state.after=snapshot.files.values().cloned().collect();
        self.state.phase=Phase::After;
        self.sync_capture_dirs()?;
        self.persist(store)?;
        #[cfg(test)] pause_at("after-held");
        Ok(())
    }
    pub(super) fn token(&self)->&str{&self.state.token}
    /// Called only once no checkpoint could have been used, or after the
    /// exact durable turn record names this hold. Drop alone never releases it.
    pub(super) fn release(self)->io::Result<()>{
        let holds=self.dir.join("holds");
        fs::remove_file(holds.join(format!("{}.json",self.state.token)))?;
        sync_dir(&holds)
    }
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Retired{version:u32,workspace:PathBuf,mission:String,hold_id:Option<String>,receipt:bool}
impl Retired{
    fn check(&self,workspace:&Path,id:&str)->io::Result<()>{
        if self.version!=HOLD_VERSION||self.workspace!=workspace||self.mission!=id
            ||self.hold_id.as_deref().is_some_and(|h|valid_id(h).is_err()){return Err(unknown());}
        Ok(())
    }
}
pub(super) fn retired(store:&Store,dir:&Path,workspace:&Path,id:&str)->io::Result<Option<bool>>{
    let marker=read_json::<Retired>(store,&dir.join("retired").join(format!("{}.json",valid_id(id)?)))?;
    marker.map(|m|{m.check(workspace,id)?;Ok(m.receipt)}).transpose()
}
pub(super) fn claim_exists(store:&Store,dir:&Path,id:&str)->io::Result<bool>{
    checked_read(store,&dir.join("claims").join(format!("{}.json",valid_id(id)?)),4096).map(|read|read.is_some())
}
pub(super) fn claim(store:&Store,dir:&Path,id:&str)->io::Result<()>{
    use std::io::Write;
    let claims=dir.join("claims");
    let mut file=store.create_new_file_in(&claims,&format!("{}.json",valid_id(id)?))?;
    file.write_all(b"Undo started; do not retry")?;
    file.sync_all()?;
    sync_dir(&claims)?;
    sync_dir(dir)?;
    #[cfg(test)] pause_at("undo-claimed");
    Ok(())
}
pub(super) fn release_claim(dir:&Path,id:&str)->io::Result<()>{
    let claims=dir.join("claims");
    fs::remove_file(claims.join(format!("{}.json",valid_id(id)?)))?;
    sync_dir(&claims)
}
pub(super) fn receipt(store:&Store,dir:&Path,id:&str)->io::Result<Option<Value>>{
    let answer=read_json::<Value>(store,&dir.join("receipts").join(format!("{}.json",valid_id(id)?)))?;
    if answer.as_ref().is_some_and(|r|
        !r["restored"].as_array().is_some_and(|a|a.iter().all(Value::is_string))
        ||!r["leftAlone"].as_array().is_some_and(|a|a.iter().all(|row|row["path"].is_string()&&row["why"].is_string()))
        ||r.get("at").is_some_and(|at|at.as_str().is_none_or(|t|chrono::DateTime::parse_from_rfc3339(t).is_err()))
    ){return Err(unknown());}
    Ok(answer)
}

#[derive(Default,Debug,PartialEq,Eq)]
pub(super) struct Collected{pub(super) turns:usize,pub(super) blobs:usize}

struct Budget{entries:usize,bytes:u64,deadline:Instant}
impl Budget{
    fn new()->Self{Self{entries:0,bytes:0,deadline:Instant::now()+COLLECTION_TIME}}
    fn tick(&mut self)->io::Result<()>{
        self.entries+=1;
        if self.entries>MAX_SCAN_ENTRIES||Instant::now()>=self.deadline{Err(held())}else{Ok(())}
    }
    fn metadata(&mut self,bytes:u64)->io::Result<()>{
        self.bytes=self.bytes.saturating_add(bytes);
        if self.bytes>MAX_SCAN_BYTES{Err(held())}else{Ok(())}
    }
}
struct Entry{id:String,path:PathBuf,modified:SystemTime,len:u64}
fn entries(dir:&Path,suffix:&str,budget:&mut Budget)->io::Result<Vec<Entry>>{
    if !checked_dir(dir)?{return Ok(vec![]);}
    let mut out=Vec::new();
    for entry in fs::read_dir(dir)?{
        budget.tick()?;
        let entry=entry?;
        let name=entry.file_name().into_string().map_err(|_|held())?;
        // Only final names are authority. A partial hold is unknown; a
        // completed hold with a leftover temporary file is still unknown.
        let id=name.strip_suffix(suffix).ok_or_else(held)?;
        if valid_id(id).is_err(){return Err(held());}
        let meta=entry.path().symlink_metadata()?;
        if !meta.is_file(){return Err(held());}
        out.push(Entry{id:id.to_owned(),path:entry.path(),modified:meta.modified()?,len:meta.len()});
    }
    Ok(out)
}
fn young(modified:SystemTime,now:SystemTime)->bool{
    now.duration_since(modified).map_or(true,|age|age<YOUNG)
}
fn hashes(record:&Value)->io::Result<(BTreeSet<String>,BTreeSet<String>)>{
    let collect=|key:&str|->io::Result<BTreeSet<String>>{
        let map=record[key].as_object().ok_or_else(held)?;
        if map.len()>super::MAX_FILES{return Err(held());}
        map.values().map(|h|h.as_str().filter(|s|valid_hash(s)).map(str::to_owned).ok_or_else(held)).collect()
    };
    Ok((collect("before")?,collect("after")?))
}
fn add_refs(refs:&mut BTreeSet<String>,names:impl IntoIterator<Item=String>)->io::Result<()>{
    for name in names{
        refs.insert(name);
        if refs.len()>MAX_REFS{return Err(held());}
    }
    Ok(())
}
struct TurnRow{entry:Entry,hold:Option<String>,before:BTreeSet<String>,after:BTreeSet<String>,claimed:bool,receipt:bool}
fn load_turn(store:&Store,dir:&Path,workspace:&Path,entry:Entry,budget:&mut Budget)->io::Result<TurnRow>{
    budget.tick()?;
    budget.metadata(entry.len)?;
    let row=read_json::<Value>(store,&entry.path)?.ok_or_else(held)?;
    if row["workspace"].as_str().map(Path::new)!=Some(workspace)||!row["shared"].is_boolean()
        ||!row["notKept"].as_array().is_some_and(|a|a.iter().all(Value::is_string)){return Err(held());}
    let hold=match row.get("holdId"){None=>None,Some(v)=>Some(v.as_str().filter(|s|valid_id(s).is_ok()).ok_or_else(held)?.to_owned())};
    let (before,after)=hashes(&row)?;
    for kind in ["claims","receipts"]{
        if let Some(meta)=metadata(&dir.join(kind).join(format!("{}.json",entry.id)))?{budget.metadata(meta.len())?;}
    }
    let claimed=claim_exists(store,dir,&entry.id)?;
    let receipt=receipt(store,dir,&entry.id)?.is_some();
    if retired(store,dir,workspace,&entry.id)?==Some(true)&&!receipt{return Err(held());}
    Ok(TurnRow{entry,hold,before,after,claimed,receipt})
}

/// Called by the existing finish worker after its durable record and lease
/// release. No timer, startup scan, or wait for another process.
pub(super) fn collect(store:&Store,workspace:&Path)->io::Result<Collected>{
    collect_at(store,workspace,SystemTime::now())
}
fn collect_at(store:&Store,workspace:&Path,now:SystemTime)->io::Result<Collected>{
    let workspace=workspace.canonicalize()?;
    let dir=base(store,&workspace)?;
    let Ok(_lease)=crate::shared_write::try_lock_at(store,&dir,KEY) else{return Ok(Collected::default())};
    let mut budget=Budget::new();
    let pending_name="collection-pending";
    let pending=checked_read(store,&dir.join(pending_name),64)?;
    if pending.as_deref().is_some_and(|b|b!=b"Checkpoint collection is pending"){return Err(held());}
    let mut listed=entries(&dir.join("turns"),".json",&mut budget)?;
    if listed.len()<=KEPT_TURNS&&pending.is_none(){return Ok(Collected::default());}
    listed.sort_by(|a,b|b.modified.cmp(&a.modified).then_with(||b.id.cmp(&a.id)));
    let mut rows=BTreeMap::<String,TurnRow>::new();
    let mut order=vec![];
    for entry in listed{
        let row=load_turn(store,&dir,&workspace,entry,&mut budget)?;
        order.push(row.entry.id.clone());
        rows.insert(row.entry.id.clone(),row);
    }
    // A surviving unknown claim whose turn is not readable cannot name its
    // old blobs. Nothing in the workspace may be swept on that evidence.
    for entry in entries(&dir.join("claims"),".json",&mut budget)?{
        budget.tick()?;budget.metadata(entry.len)?;
        if !claim_exists(store,&dir,&entry.id)?{return Err(held());}
        if !rows.contains_key(&entry.id)&&!(retired(store,&dir,&workspace,&entry.id)?==Some(true)&&receipt(store,&dir,&entry.id)?.is_some()){
            return Err(held());
        }
    }
    for entry in entries(&dir.join("receipts"),".json",&mut budget)?{
        budget.tick()?;budget.metadata(entry.len)?;
        if receipt(store,&dir,&entry.id)?.is_none(){return Err(held());}
        if !rows.contains_key(&entry.id)&&retired(store,&dir,&workspace,&entry.id)?!=Some(true){return Err(held());}
    }
    let mut refs=BTreeSet::new();
    let mut stale_holds=vec![];
    let mut protected_turns=BTreeSet::new();
    for entry in entries(&dir.join("holds"),".json",&mut budget)?{
        budget.tick()?;budget.metadata(entry.len)?;
        let hold=read_json::<Held>(store,&entry.path)?.ok_or_else(held)?;
        hold.check(&workspace,&entry.id)?;
        // A crash before either snapshot became definite may have saved
        // bytes not yet named. This is still unknown, not an empty hold.
        if matches!(hold.phase,Phase::CapturingBefore|Phase::CapturingAfter){return Err(held());}
        let completed=hold.phase==Phase::After&&hold.mission.as_ref().and_then(|m|rows.get(m)).is_some_and(|row|
            row.hold.as_deref()==Some(&hold.token)&&row.before==hold.before&&row.after==hold.after);
        if completed{stale_holds.push(entry.path);}
        else{
            if let Some(id)=hold.mission{protected_turns.insert(id);}
            add_refs(&mut refs,hold.before.into_iter().chain(hold.after))?;
        }
    }
    let mut remove_turns=vec![];
    let mut more=false;
    for (position,id) in order.iter().enumerate(){
        let row=&rows[id];
        let eligible=position>=KEPT_TURNS&&!young(row.entry.modified,now)&&!(row.claimed&&!row.receipt)&&!protected_turns.contains(id);
        if !eligible||remove_turns.len()>=MAX_TURN_REMOVALS{
            more|=eligible;
            add_refs(&mut refs,row.before.iter().cloned().chain(row.after.iter().cloned()))?;
        }else{remove_turns.push(id.clone());}
    }
    if remove_turns.is_empty()&&pending.is_none(){return Ok(Collected::default());}
    // Preflight every managed birth receipt before deleting records or
    // bytes; only bytes born in this implementation can be unlinked.
    let mut remove_blobs=vec![];
    let managed=dir.join("managed-blobs");
    for entry in entries(&managed,"",&mut budget)?{
        budget.tick()?;budget.metadata(entry.len)?;
        if !valid_hash(&entry.id)||checked_read(store,&entry.path,128)?.as_deref()!=Some(MANAGED_MARK){return Err(held());}
        if refs.contains(&entry.id)||young(entry.modified,now){continue;}
        let path=dir.join("blobs").join(&entry.id);
        let candidate=match metadata(&path)?{
            None=>Some((None,entry.path)),
            Some(meta) if meta.is_file()&&!young(meta.modified()?,now)=>Some((Some(path),entry.path)),
            Some(meta) if meta.is_file()=>None,
            _=>return Err(held()),
        };
        if let Some(candidate)=candidate{
            if remove_blobs.len()>=MAX_BLOB_REMOVALS{more=true;}else{remove_blobs.push(candidate);}
        }
    }
    let mut result=Collected::default();
    durable_save(store,&dir,pending_name,b"Checkpoint collection is pending")?;
    #[cfg(test)] pause_at("collect-pending");
    // Full preflight succeeded. Remove exact completed holds while the
    // matching complete turn records still exist, then retire old records.
    for path in stale_holds{budget.tick()?;remove_owned(store,&path)?;}
    if checked_dir(&dir.join("holds"))?{sync_dir(&dir.join("holds"))?;}
    for id in remove_turns{
        if budget.tick().is_err(){return Ok(result);}
        let row=&rows[&id];
        let marker=Retired{version:HOLD_VERSION,workspace:workspace.clone(),mission:id.clone(),hold_id:row.hold.clone(),receipt:row.receipt};
        durable_save(store,&dir.join("retired"),&format!("{id}.json"),&serde_json::to_vec(&marker).map_err(io::Error::other)?)?;
        #[cfg(test)] pause_at("collect-retired");
        remove_owned(store,&row.entry.path)?;
        #[cfg(test)] pause_at("collect-turn-unlinked");
        result.turns+=1;
    }
    // No blob can be removed until every retiring record is durably gone.
    sync_dir(&dir.join("turns"))?;
    #[cfg(test)] pause_at("collect-turns-synced");
    let mut marks=vec![];
    for (blob,mark) in remove_blobs{
        if budget.tick().is_err(){more=true;break;}
        if let Some(blob)=blob{
            remove_owned(store,&blob)?;
            #[cfg(test)] pause_at("collect-blob-unlinked");
            result.blobs+=1;
        }
        marks.push(mark);
    }
    // The birth mark stays durable until its byte path really disappeared.
    if checked_dir(&dir.join("blobs"))?{sync_dir(&dir.join("blobs"))?;}
    for mark in marks{
        remove_owned(store,&mark)?;
        #[cfg(test)] pause_at("collect-birth-unlinked");
    }
    if checked_dir(&managed)?{sync_dir(&managed)?;}
    #[cfg(test)] pause_at("collect-births-synced");
    if !more{
        remove_owned(store,&dir.join(pending_name))?;
        sync_dir(&dir)?;
    }
    Ok(result)
}

#[cfg(test)]
pub(super) fn pause_at(point:&str){
    if std::env::var("LOCUST_JOB226_CHECKPOINT_PAUSE").ok().as_deref()!=Some(point){return;}
    use std::io::Write;
    println!("checkpoint-held");
    std::io::stdout().flush().unwrap();
    // The child test waits for the parent's controlled kill.
    let mut word=String::new();
    let _=std::io::stdin().read_line(&mut word);
}

#[cfg(test)]
#[path="checkpoint_retention_tests.rs"]
mod tests;
