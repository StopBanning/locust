//! The detached updater's journal and same-volume directory exchange. The
//! bundle's public name never goes away on an exchange-capable filesystem.
//! A pending receipt is evidence, never permission to repeat an exchange.
use serde::{Deserialize,Serialize};
use std::{fs::{self,File,OpenOptions},io::{self,Read,Write},path::{Path,PathBuf},process::{Child,Command},time::{Duration,Instant}};
use std::os::unix::{ffi::OsStrExt,fs::{MetadataExt,OpenOptionsExt},io::{AsRawFd,FromRawFd,RawFd},process::CommandExt};

pub const FLAG:&str="--update-swap";
pub const INTERRUPTED:&str="Locust's last update did not finish. Open Check for updates to try again.";
pub const UNREADABLE:&str="Locust could not read its last update's outcome. Nothing was repeated.";
const RECEIPT:&str=".Locust-update.outcome";
const LOCK:&str=".Locust-update.lock";
const STAGE:&str=".Locust-update.app";

#[derive(Clone,Copy,Debug,Deserialize,Serialize,PartialEq,Eq)]
struct Identity{device:u64,inode:u64}
#[derive(Clone,Copy,Debug)]
pub(crate) struct PreparedIdentity{old:Identity,new:Identity}
fn identity(path:&Path)->io::Result<Identity>{
    let m=fs::symlink_metadata(path)?;
    if !m.is_dir(){return Err(io::Error::other("not an app directory"));}
    Ok(Identity{device:m.dev(),inode:m.ino()})
}
#[derive(Clone,Copy,Debug,Deserialize,Serialize,PartialEq,Eq)]
enum Phase{Pending,Exchanged,Opened,Failed}
#[derive(Debug,Deserialize,Serialize)]
struct Receipt{old:Identity,new:Identity,phase:Phase,parent:u32}
struct Paths{app:PathBuf,stage:PathBuf,receipt:PathBuf,lock:PathBuf}
impl Paths{
    fn new(app:&Path)->io::Result<Self>{
        if !app.is_absolute() || !app.extension().is_some_and(|e|e=="app"){return Err(io::Error::other("not an app bundle"));}
        let parent=app.parent().ok_or_else(||io::Error::other("bundle has no parent"))?;
        Ok(Self{app:app.to_owned(),stage:parent.join(STAGE),receipt:parent.join(RECEIPT),lock:parent.join(LOCK)})
    }
    fn parent(&self)->&Path{self.app.parent().unwrap()}
    fn read(&self)->io::Result<Receipt>{
        let file=OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(&self.receipt)?;
        if !file.metadata()?.is_file(){return Err(io::Error::other("not an update receipt"));}
        let mut bytes=Vec::new();
        file.take(4097).read_to_end(&mut bytes)?;
        if bytes.len()>4096{return Err(io::Error::other("invalid update receipt"));}
        serde_json::from_slice(&bytes).map_err(io::Error::other)
    }
    fn write(&self,receipt:&Receipt)->io::Result<()>{
        // An atomic, synced receipt replacement in the same parent. The
        // stage lease serializes these writes; create_new never follows a link.
        static NEXT:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
        let tmp=self.parent().join(format!(".Locust-update.outcome-{}-{}",std::process::id(),NEXT.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
        let mut file=OpenOptions::new().create_new(true).write(true).mode(0o600).open(&tmp)?;
        let result=(||{
            serde_json::to_writer(&mut file,receipt).map_err(io::Error::other)?;
            file.flush()?;file.sync_all()?;
            #[cfg(target_os="macos")]
            if unsafe{libc::fcntl(file.as_raw_fd(),libc::F_FULLFSYNC)}==-1{return Err(io::Error::last_os_error());}
            fs::rename(&tmp,&self.receipt)?;
            self.sync_parent()
        })();
        if result.is_err(){let _=fs::remove_file(&tmp);}
        result
    }
    fn sync_parent(&self)->io::Result<()>{File::open(self.parent())?.sync_all()}
    fn validate_lease(&self,file:&File)->io::Result<()>{
        let open=file.metadata()?;let named=fs::symlink_metadata(&self.lock)?;
        if !named.is_file() || !open.is_file() || (open.dev(),open.ino())!=(named.dev(),named.ino()){
            return Err(io::Error::other("update lease changed"));
        }
        Ok(())
    }
}

/// Only unsupported exchange operations use the prior two-rename fallback.
/// A permission/space/I/O failure is not evidence of missing exchange support.
/// macOS says ENOTSUP (45), not EOPNOTSUPP (102), for ExFAT, FAT and HFS+ volumes; on Linux the two are one number.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum ExchangeKind{Atomic,Legacy}
fn native_exchange(paths:&Paths)->io::Result<()>{
    let a=std::ffi::CString::new(paths.app.as_os_str().as_bytes())?;
    let b=std::ffi::CString::new(paths.stage.as_os_str().as_bytes())?;
    // Mac-only line: same-volume renameatx_np RENAME_SWAP (APFS/HFS+ support
    // is determined by the actual call, not by guessing the volume's type).
    #[cfg(target_os="macos")]
    let result=unsafe{libc::renameatx_np(libc::AT_FDCWD,a.as_ptr(),libc::AT_FDCWD,b.as_ptr(),libc::RENAME_SWAP)};
    #[cfg(target_os="linux")]
    let result=unsafe{libc::renameat2(libc::AT_FDCWD,a.as_ptr(),libc::AT_FDCWD,b.as_ptr(),libc::RENAME_EXCHANGE)};
    if result==0{Ok(())}else{Err(io::Error::last_os_error())}
}
fn exchange(paths:&Paths)->io::Result<ExchangeKind>{exchange_with(paths,native_exchange)}
fn exchange_with(paths:&Paths,native:impl FnOnce(&Paths)->io::Result<()>)->io::Result<ExchangeKind>{
    let error=match native(paths){Ok(())=>return Ok(ExchangeKind::Atomic),Err(error)=>error};
    if !error.raw_os_error().is_some_and(|e|[libc::ENOSYS,libc::ENOTSUP,libc::EOPNOTSUPP,libc::EINVAL].contains(&e)){return Err(error);}
    // Legacy fallback: explicitly non-atomic on a volume that cannot swap.
    let mut old=paths.app.as_os_str().to_owned();old.push(".replaced");let old=PathBuf::from(old);
    match fs::symlink_metadata(&old){
        Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
        _=>return Err(io::Error::other("an earlier backup still exists")),
    }
    fs::rename(&paths.app,&old)?;
    if let Err(error)=fs::rename(&paths.stage,&paths.app){
        let _=fs::rename(&old,&paths.app);return Err(error);
    }
    // Keep the previous directory at STAGE until another verified prep.
    fs::rename(old,&paths.stage)?;
    Ok(ExchangeKind::Legacy)
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Boundary{BeforeExchange,AfterExchange,BeforeOutcome,BeforeOpen}
fn finish(paths:&Paths,mut receipt:Receipt,mut checkpoint:impl FnMut(Boundary)->io::Result<()>,open:impl FnOnce(&Path)->io::Result<()>)->io::Result<()>{
    if receipt.phase!=Phase::Pending || identity(&paths.app)?!=receipt.old || identity(&paths.stage)?!=receipt.new{
        return Err(io::Error::other("update directories changed"));
    }
    checkpoint(Boundary::BeforeExchange)?;
    exchange(paths)?;
    checkpoint(Boundary::AfterExchange)?;
    paths.sync_parent()?;
    checkpoint(Boundary::BeforeOutcome)?;
    receipt.phase=Phase::Exchanged;paths.write(&receipt)?;
    checkpoint(Boundary::BeforeOpen)?;
    open(&paths.app)?;
    receipt.phase=Phase::Opened;paths.write(&receipt)
}

/// The directory identities are taken at the end of the verified copy,
/// not guessed later when the final shutdown receipt arrives.
pub(crate) fn prepared(app:&Path)->io::Result<PreparedIdentity>{
    let paths=Paths::new(app)?;
    let old=identity(&paths.app)?;let new=identity(&paths.stage)?;
    if old==new || old.device!=new.device{return Err(io::Error::other("update directories are not separate siblings"));}
    Ok(PreparedIdentity{old,new})
}

fn sync_tree(path:&Path)->io::Result<()>{
    let m=fs::symlink_metadata(path)?;
    if m.is_symlink(){return Ok(());}
    if m.is_dir(){
        for entry in fs::read_dir(path)?{sync_tree(&entry?.path())?;}
    }else if !m.is_file(){return Err(io::Error::other("update contains a non-file"));}
    File::open(path)?.sync_all()
}

fn begin(paths:&Paths,lease:&File,checked:PreparedIdentity)->io::Result<()>{
    paths.validate_lease(lease)?;
    match fs::symlink_metadata(&paths.receipt){
        Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
        _=>return Err(io::Error::other("an earlier update's outcome has not been read")),
    }
    paths.write(&Receipt{old:checked.old,new:checked.new,phase:Phase::Pending,parent:std::process::id()})?;
    if identity(&paths.app)?!=checked.old || identity(&paths.stage)?!=checked.new {
        return Err(io::Error::other("the verified update directories changed"));
    }
    // Sync the staged tree before the directory exchange. Never follow a
    // framework's symlink outside this tree. The receipt itself was synced
    // first so a failed flush is not lost on a later launch.
    sync_tree(&paths.stage)?;
    paths.sync_parent()
}

/// Inherit only the exact lease, by opening its close-on-exec bit in the
/// child after fork. No process-wide descriptor mutation or unlock/relock.
fn spawn_inheriting(command:&mut Command,lease:&File)->io::Result<Child>{
    let fd=lease.as_raw_fd();
    unsafe{command.pre_exec(move||{
        let flags=libc::fcntl(fd,libc::F_GETFD);
        if flags==-1 || libc::fcntl(fd,libc::F_SETFD,flags & !libc::FD_CLOEXEC)==-1{return Err(io::Error::last_os_error());}
        Ok(())
    });}
    command.spawn()
}

/// Launch from the original executable before exit. The caller must transfer
/// ownership on success, closing (not unlocking) its original descriptor.
pub(crate) fn handoff(app:&Path,lease:&File,checked:PreparedIdentity)->io::Result<Child>{
    let paths=Paths::new(app)?;
    begin(&paths,lease,checked)?;
    let mut command=Command::new(std::env::current_exe()?);
    #[cfg(not(test))]
    command.args([FLAG,&std::process::id().to_string(),&lease.as_raw_fd().to_string()]);
    // The core test executable has libtest's main, not the app's CLI
    // dispatcher. Run the same helper function in that real child.
    #[cfg(test)]
    command.args(["--exact","update_exchange::tests::job247_exchange_native_handoff_child","--nocapture"])
        .env("LOCUST_JOB247_HANDOFF_APP",app)
        .env("LOCUST_JOB247_HANDOFF_PID",std::process::id().to_string())
        .env("LOCUST_JOB247_HANDOFF_FD",lease.as_raw_fd().to_string());
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).process_group(0);
    match spawn_inheriting(&mut command,lease){
        Ok(child)=>Ok(child),
        Err(error)=>{
            if let Ok(mut receipt)=paths.read(){receipt.phase=Phase::Failed;let _=paths.write(&receipt);}
            Err(error)
        }
    }
}

fn wait_for_parent(pid:i32)->io::Result<()> {
    let until=Instant::now()+Duration::from_secs(120);
    loop{
        if unsafe{libc::kill(pid,0)}==-1 && io::Error::last_os_error().raw_os_error()==Some(libc::ESRCH){return Ok(());}
        if Instant::now()>=until{return Err(io::Error::other("Locust did not close"));}
        std::thread::sleep(Duration::from_millis(200));
    }
}
fn running_app()->io::Result<PathBuf>{
    let exe=std::env::current_exe()?;
    let app=exe.parent().and_then(Path::parent).and_then(Path::parent).ok_or_else(||io::Error::other("missing app bundle"))?;
    Paths::new(app).map(|p|p.app)
}
/// Early CLI route, before anything opens a store or starts a UI.
pub fn helper_main()->io::Result<()>{
    let mut args=std::env::args().skip(2);
    let pid=args.next().and_then(|s|s.parse::<i32>().ok()).filter(|&n|n>1).ok_or_else(||io::Error::other("missing update parent"))?;
    let fd=args.next().and_then(|s|s.parse::<RawFd>().ok()).filter(|&n|n>2).ok_or_else(||io::Error::other("missing update lease"))?;
    if args.next().is_some(){return Err(io::Error::other("invalid update arguments"));}
    let paths=Paths::new(&running_app()?)?;
    run_helper(paths,pid,fd,|app|{
        let status=Command::new("/usr/bin/open").arg(app).status()?;
        if status.success(){Ok(())}else{Err(io::Error::other("Locust could not reopen"))}
    })
}

fn run_helper(paths:Paths,pid:i32,fd:RawFd,open:impl Fn(&Path)->io::Result<()>)->io::Result<()>{
    let flags=unsafe{libc::fcntl(fd,libc::F_GETFD)};
    if flags==-1 || unsafe{libc::fcntl(fd,libc::F_SETFD,flags|libc::FD_CLOEXEC)}==-1{return Err(io::Error::last_os_error());}
    // SAFETY: F_GETFD above established a valid inherited descriptor, this is
    // its sole Rust owner. It must not propagate to the newly opened app.
    let file=unsafe{File::from_raw_fd(fd)};
    paths.validate_lease(&file)?;
    // On the inherited OFD this succeeds without converting ownership;
    // a different open file that has no authority cannot acquire our lease.
    file.try_lock().map_err(io::Error::other)?;
    let lease=crate::shared_write::Locked::new(file);
    let receipt=paths.read()?;
    if receipt.parent!=pid as u32{return Err(io::Error::other("update parent changed"));}
    let closed=wait_for_parent(pid);
    let gone=closed.is_ok();
    let result=closed.and_then(|()|finish(&paths,receipt,|_|Ok(()),&open));
    if result.is_err(){if let Ok(mut receipt)=paths.read(){receipt.phase=Phase::Failed;let _=paths.write(&receipt);}}
    drop(lease);
    // Locust has closed, and the person asked for it back: whatever stands there is what they would open by hand, and
    // its start says that the update did not finish.
    if result.is_err() && gone && fs::symlink_metadata(&paths.app).is_ok_and(|m|m.is_dir()){let _=open(&paths.app);}
    result
}

/// Once at startup, under the same gate. If a helper is still finishing,
/// wait briefly on the service worker, not the window. Never reuse a
/// receipt as permission to swap or discard a directory.
pub fn packaged_app()->bool{running_app().is_ok()}
const PROFILE_FAILURE:&str=".restart-interrupted";
/// A second, profile-local outcome only when the handoff itself failed and
/// its containing directory could not retain a receipt. No key or path is
/// written. The update-cache directory is already classified as transient.
pub(crate) fn note_handoff_failure(cache:&Path)->io::Result<()>{
    fs::create_dir_all(cache)?;
    let path=cache.join(PROFILE_FAILURE);
    let file=match OpenOptions::new().write(true).create_new(true).mode(0o600).open(path){
        Ok(file)=>file,
        Err(error) if error.kind()==io::ErrorKind::AlreadyExists=>return Ok(()),
        Err(error)=>return Err(error),
    };
    file.sync_all()?;
    File::open(cache)?.sync_all()
}
pub fn note_abandoned_install()->io::Result<()>{
    let store=crate::store::Store::local()?;
    note_handoff_failure(&store.root().join("mac-updates"))
}
pub(crate) fn take_profile_failure(cache:&Path)->Option<String>{
    let path=cache.join(PROFILE_FAILURE);
    match fs::symlink_metadata(&path){
        Ok(m) if m.is_file()=>{},
        Ok(_)=>return Some(UNREADABLE.into()),
        Err(error) if error.kind()==io::ErrorKind::NotFound=>return None,
        Err(_)=>return Some(UNREADABLE.into()),
    }
    match fs::remove_file(path){
        Ok(())=>{let _=File::open(cache).and_then(|f|f.sync_all());Some(INTERRUPTED.into())},
        Err(error) if error.kind()==io::ErrorKind::NotFound=>None,
        Err(_)=>Some(UNREADABLE.into()),
    }
}
pub fn startup_notice()->Option<String>{
    let bundle=take_notice(&running_app().ok()?);
    let profile=crate::store::Store::local().ok().and_then(|s|take_profile_failure(&s.root().join("mac-updates")));
    bundle.or(profile)
}

pub(crate) fn take_notice(app:&Path)->Option<String>{
    let paths=Paths::new(app).ok()?;
    match fs::symlink_metadata(&paths.receipt){
        Err(e) if e.kind()==io::ErrorKind::NotFound=>return None,
        Err(_)=>return Some(UNREADABLE.into()),
        Ok(_)=>{},
    }
    let file=match OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(&paths.lock){
        Ok(file)=>file,Err(_)=>return Some(UNREADABLE.into()),
    };
    if paths.validate_lease(&file).is_err(){return Some(UNREADABLE.into());}
    let until=Instant::now()+Duration::from_secs(5);
    loop{
        match file.try_lock(){
            Ok(())=>break,
            Err(std::fs::TryLockError::WouldBlock) if Instant::now()<until=>std::thread::sleep(Duration::from_millis(20)),
            Err(_)=>return Some(UNREADABLE.into()),
        }
    }
    let _lease=crate::shared_write::Locked::new(file);
    let receipt=match paths.read(){
        Ok(receipt)=>receipt,
        Err(error) if error.kind()==io::ErrorKind::NotFound=>return None,
        Err(_)=>{
            // Keep unreadable evidence, never interpret it as a completed
            // swap. Reserve one archive name; never overwrite either record.
            let archive=paths.parent().join(".Locust-update.outcome.unreadable");
            if fs::symlink_metadata(&paths.receipt).is_ok_and(|m|m.is_file())
                && fs::symlink_metadata(&archive).is_err_and(|e|e.kind()==io::ErrorKind::NotFound){
                let _=fs::rename(&paths.receipt,&archive).and_then(|()|paths.sync_parent());
            }
            return Some(UNREADABLE.into());
        }
    };
    let completed=receipt.phase==Phase::Opened && identity(&paths.app).ok()==Some(receipt.new);
    // Do not claim a notice was consumed if deleting it failed.
    if fs::remove_file(&paths.receipt).is_err(){return Some(UNREADABLE.into());}
    let _=paths.sync_parent();
    (!completed).then(||INTERRUPTED.into())
}

#[cfg(test)]
#[path="update_exchange_tests.rs"]
mod tests;
