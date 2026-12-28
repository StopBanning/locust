//! Actual local Unix exchange and child descriptor inheritance. No feed,
//! publisher key, external app, process other than our own test child.
use super::*;
use std::io::BufRead;
use std::os::unix::fs::PermissionsExt;
use std::sync::{atomic::{AtomicU64,Ordering},mpsc};

struct Fixture(PathBuf);
impl Fixture{
    fn new()->(Self,Paths){
        static NEXT:AtomicU64=AtomicU64::new(0);
        let root=std::env::temp_dir().join(format!("locust-job247-exchange-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        let paths=Paths::new(&root.join("Locust.app")).unwrap();
        write_app(&paths.app,"old");
        write_app(&paths.stage,"new");
        (Self(root),paths)
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
fn write_app(app:&Path,words:&str){
    let executable=app.join("Contents/MacOS/locust-native");
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::write(&executable,format!("#!/bin/sh\nprintf '%s\\n' '{words}'\n")).unwrap();
    fs::set_permissions(executable,fs::Permissions::from_mode(0o755)).unwrap();
}
fn launch(app:&Path)->String{
    let out=Command::new(app.join("Contents/MacOS/locust-native")).output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}
fn lease(paths:&Paths)->crate::shared_write::Locked{
    let file=OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&paths.lock).unwrap();
    file.try_lock().unwrap();
    crate::shared_write::Locked::new(file)
}
fn at(name:&str)->Option<Boundary>{
    match name{"before-exchange"=>Some(Boundary::BeforeExchange),"after-exchange"=>Some(Boundary::AfterExchange),
        "before-outcome"=>Some(Boundary::BeforeOutcome),"before-open"=>Some(Boundary::BeforeOpen),_=>None}
}

#[test]
fn job247_exchange_helper_child(){
    let Some(app)=std::env::var_os("LOCUST_JOB247_EXCHANGE_APP")else{return;};
    let paths=Paths::new(Path::new(&app)).unwrap();
    let fd:RawFd=std::env::var("LOCUST_JOB247_EXCHANGE_FD").unwrap().parse().unwrap();
    assert!(unsafe{libc::fcntl(fd,libc::F_GETFD)}>=0);
    let file=unsafe{File::from_raw_fd(fd)};
    paths.validate_lease(&file).unwrap();
    file.try_lock().unwrap();
    let _lease=crate::shared_write::Locked::new(file);
    let target=at(&std::env::var("LOCUST_JOB247_EXCHANGE_BREAK").unwrap());
    println!("EXCHANGE-HELPER-READY");std::io::stdout().flush().unwrap();
    let mut line=String::new();std::io::stdin().read_line(&mut line).unwrap();
    finish(&paths,paths.read().unwrap(),|here|{
        if Some(here)==target{std::process::exit(71);}
        Ok(())
    },|app|{
        fs::write(paths.parent().join("opened"),launch(app))?;Ok(())
    }).unwrap();
}
struct HeldChild(Child);
impl Drop for HeldChild{fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}

#[test]
fn job247_exchange_keeps_a_launchable_name_at_every_helper_boundary(){
    for (name,expected) in [("before-exchange","old"),("after-exchange","new"),("before-outcome","new"),("before-open","new"),("complete","new")]{
        let (_fixture,paths)=Fixture::new();
        let held=lease(&paths);
        let checked=prepared(&paths.app).unwrap();
        begin(&paths,&held,checked).unwrap();
        let mut command=Command::new(std::env::current_exe().unwrap());
        command.args(["--exact","update_exchange::tests::job247_exchange_helper_child","--nocapture","--test-threads=1"])
            .env("LOCUST_JOB247_EXCHANGE_APP",&paths.app).env("LOCUST_JOB247_EXCHANGE_FD",held.as_raw_fd().to_string())
            .env("LOCUST_JOB247_EXCHANGE_BREAK",name).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
        let mut child=HeldChild(spawn_inheriting(&mut command,&held).unwrap());
        let output=child.0.stdout.take().unwrap();let (ready,waiting)=mpsc::channel();
        let reader=std::thread::spawn(move||{
            for line in std::io::BufReader::new(output).lines(){
                let Ok(line)=line else{break;};
                if line.trim_end().ends_with("EXCHANGE-HELPER-READY"){let _=ready.send(());}
            }
        });
        waiting.recv_timeout(Duration::from_secs(15)).unwrap();
        // The parent closes its actual descriptor. Explicit unlock here
        // would free the helper's gate, despite its inherited descriptor.
        held.handoff();
        let probe=OpenOptions::new().read(true).write(true).open(&paths.lock).unwrap();
        assert!(matches!(probe.try_lock(),Err(std::fs::TryLockError::WouldBlock)),"lease survives the parent's handoff");
        assert_eq!(launch(&paths.app),"old");
        child.0.stdin.take().unwrap().write_all(b"exchange\n").unwrap();
        let status=child.0.wait().unwrap();
        reader.join().unwrap();
        assert_eq!(status.code(),Some(if name=="complete"{0}else{71}));
        assert_eq!(launch(&paths.app),expected,"the public app name still runs at {name}");
        assert_eq!(launch(&paths.stage),if expected=="old"{"new"}else{"old"},"the other app remains present");
        if name=="complete"{
            assert_eq!(fs::read_to_string(paths.parent().join("opened")).unwrap(),"new");
            assert_eq!(take_notice(&paths.app),None);
        }else{
            assert!(!paths.parent().join("opened").exists());
            assert_eq!(take_notice(&paths.app).as_deref(),Some(INTERRUPTED));
        }
        assert!(!paths.receipt.exists());
        assert_eq!(take_notice(&paths.app),None,"the outcome is consumed once");
        assert_eq!(launch(&paths.app),expected,"startup never replays the exchange");
    }
}

#[test]
fn job247_exchange_refuses_a_replaced_verified_stage_and_an_unrelated_descriptor(){
    let (_fixture,paths)=Fixture::new();
    let held=lease(&paths);
    let checked=prepared(&paths.app).unwrap();
    let wrong=File::create(paths.parent().join("wrong")).unwrap();
    assert!(begin(&paths,&wrong,checked).is_err());
    assert!(!paths.receipt.exists());
    // Rename rather than delete, so the old inode cannot be reused.
    fs::rename(&paths.stage,paths.parent().join("held-original-stage")).unwrap();
    write_app(&paths.stage,"other");
    assert!(begin(&paths,&held,checked).is_err());
    assert_eq!(launch(&paths.app),"old");
    assert_eq!(launch(&paths.stage),"other");
    drop(held);
    assert_eq!(take_notice(&paths.app).as_deref(),Some(INTERRUPTED));
}

#[test]
fn job247_exchange_pending_after_a_swap_cannot_be_replayed(){
    let (_fixture,paths)=Fixture::new();let held=lease(&paths);
    begin(&paths,&held,prepared(&paths.app).unwrap()).unwrap();
    let result=finish(&paths,paths.read().unwrap(),|here|if here==Boundary::AfterExchange{Err(io::Error::other("fixture stopped"))}else{Ok(())},|_|panic!("must not open"));
    assert!(result.is_err());assert_eq!(launch(&paths.app),"new");
    assert!(finish(&paths,paths.read().unwrap(),|_|Ok(()),|_|panic!("must not retry")).is_err());
    assert_eq!(launch(&paths.app),"new");
    drop(held);assert_eq!(take_notice(&paths.app).as_deref(),Some(INTERRUPTED));
}

/// Actual helper invoked by MacUpdater's test-only libtest CLI adapter. It
/// uses run_helper (including waiting for the real parent to die), and the
/// only stand-in is the final open command running our local stub executable.
#[test]
fn job247_exchange_native_handoff_child(){
    let Some(app)=std::env::var_os("LOCUST_JOB247_HANDOFF_APP")else{return;};
    let paths=Paths::new(Path::new(&app)).unwrap();
    let opened=paths.parent().join("opened");
    let pid=std::env::var("LOCUST_JOB247_HANDOFF_PID").unwrap().parse().unwrap();
    let fd=std::env::var("LOCUST_JOB247_HANDOFF_FD").unwrap().parse().unwrap();
    run_helper(paths,pid,fd,|app|fs::write(&opened,launch(app))).unwrap();
}

#[test]
fn job247_exchange_preserves_unreadable_receipt_and_profile_fallback_once(){
    let (_fixture,paths)=Fixture::new();
    let held=lease(&paths);
    fs::write(&paths.receipt,b"not a complete receipt").unwrap();
    drop(held);
    assert_eq!(take_notice(&paths.app).as_deref(),Some(UNREADABLE));
    assert_eq!(fs::read(paths.parent().join(".Locust-update.outcome.unreadable")).unwrap(),b"not a complete receipt");
    assert_eq!(take_notice(&paths.app),None);
    let cache=paths.parent().join("cache");
    note_handoff_failure(&cache).unwrap();
    assert_eq!(take_profile_failure(&cache).as_deref(),Some(INTERRUPTED));
    assert_eq!(take_profile_failure(&cache),None);
    assert_eq!(launch(&paths.app),"old");
}

#[test]
fn job247_exchange_uses_the_kernel_swap_or_only_the_unsupported_fallback(){
    let (_fixture,paths)=Fixture::new();
    // The temporary folder is on a volume that can exchange: ext4 or btrfs on
    // Linux, APFS on a Mac. A volume that cannot reports Legacy rather than
    // claiming that two renames are atomic.
    let used=exchange(&paths).unwrap();
    assert_eq!(used,ExchangeKind::Atomic);
    assert_eq!(launch(&paths.app),"new");
    assert_eq!(launch(&paths.stage),"old");
    let (_fixture,paths)=Fixture::new();
    assert!(exchange_with(&paths,|_|Err(io::Error::from_raw_os_error(libc::EACCES))).is_err());
    assert_eq!(launch(&paths.app),"old");
    assert_eq!(launch(&paths.stage),"new");
    let backup=paths.app.with_extension("app.replaced");
    fs::write(&backup,"made-up unrelated backup").unwrap();
    assert!(exchange_with(&paths,|_|Err(io::Error::from_raw_os_error(libc::ENOSYS))).is_err());
    assert_eq!(fs::read_to_string(&backup).unwrap(),"made-up unrelated backup");
    fs::remove_file(&backup).unwrap();
    fs::create_dir(&backup).unwrap();
    assert!(exchange_with(&paths,|_|Err(io::Error::from_raw_os_error(libc::ENOSYS))).is_err());
    assert!(backup.is_dir(),"an existing empty directory is also unknown");
    fs::remove_dir(backup).unwrap();
    assert_eq!(exchange_with(&paths,|_|Err(io::Error::from_raw_os_error(libc::ENOSYS))).unwrap(),ExchangeKind::Legacy);
    assert_eq!(launch(&paths.app),"new");
    assert_eq!(launch(&paths.stage),"old");
}


/// Each number a system gives for "this volume cannot exchange" leads to the two renames, and no other does.
#[test]
fn every_word_for_a_volume_without_exchange_leads_to_the_two_renames(){
    for unsupported in [libc::ENOSYS,libc::ENOTSUP,libc::EOPNOTSUPP,libc::EINVAL]{
        let (_fixture,paths)=Fixture::new();
        let used=exchange_with(&paths,|_|Err(io::Error::from_raw_os_error(unsupported)));
        assert_eq!(used.unwrap(),ExchangeKind::Legacy,"errno {unsupported}");
        assert_eq!((launch(&paths.app).as_str(),launch(&paths.stage).as_str()),("new","old"));
    }
    for refused in [libc::EACCES,libc::EPERM,libc::ENOSPC,libc::EIO,libc::EXDEV,libc::ENOENT]{
        let (_fixture,paths)=Fixture::new();
        assert!(exchange_with(&paths,|_|Err(io::Error::from_raw_os_error(refused))).is_err(),"errno {refused}");
        assert_eq!((launch(&paths.app).as_str(),launch(&paths.stage).as_str()),("old","new"));
    }
}

#[test]
fn job247_exchange_only_exact_pending_app_and_stage_are_admitted(){
    for change in ["phase","app","stage"]{
        let (_fixture,paths)=Fixture::new();let held=lease(&paths);
        begin(&paths,&held,prepared(&paths.app).unwrap()).unwrap();
        let mut receipt=paths.read().unwrap();
        if change=="phase"{receipt.phase=Phase::Failed;paths.write(&receipt).unwrap();}
        else{
            let moved=if change=="app"{&paths.app}else{&paths.stage};
            fs::rename(moved,paths.parent().join("original")).unwrap();
            write_app(moved,"other");
        }
        assert!(finish(&paths,paths.read().unwrap(),|_|Ok(()),|_|panic!("unproved swap")).is_err());
        assert_eq!(launch(&paths.app),if change=="app"{"other"}else{"old"});
        assert_eq!(launch(&paths.stage),if change=="stage"{"other"}else{"new"});
    }
}

/// An update that could not be put in place leaves the person the Locust they had, open again.
#[test]
fn an_update_that_fails_after_locust_closed_opens_what_is_there(){
    let (_fixture,paths)=Fixture::new();let held=lease(&paths);
    begin(&paths,&held,prepared(&paths.app).unwrap()).unwrap();
    // The Locust that asked has closed: a program of our own that has ended.
    let mut closed=Command::new("/bin/sh").args(["-c","exit 0"]).spawn().unwrap();
    let pid=closed.id();closed.wait().unwrap();
    let mut receipt=paths.read().unwrap();receipt.parent=pid;paths.write(&receipt).unwrap();
    // The checked update is no longer the one that stands ready.
    fs::rename(&paths.stage,paths.parent().join("original")).unwrap();write_app(&paths.stage,"other");
    let fd=unsafe{libc::dup(held.as_raw_fd())};assert!(fd>2);
    held.handoff();
    let (app,opened)=(paths.app.clone(),paths.parent().join("opened"));
    assert!(run_helper(paths,pid as i32,fd,|app|fs::write(&opened,launch(app))).is_err());
    assert_eq!(fs::read_to_string(&opened).unwrap(),"old");
    assert_eq!(take_notice(&app).as_deref(),Some(INTERRUPTED));
}
