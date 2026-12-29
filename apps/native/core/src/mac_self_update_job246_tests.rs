//! A throwaway app and signed fixture bytes on disk; no public feed or key.
//! The Mac command stand-ins stage a real directory, then the actual swap
//! script and a replacement executable run locally.
use super::*;
use crate::updates::{AppUpdatePhase, UpdateServiceOptions, create_update_service};
use std::io::Write;
use std::sync::{atomic::AtomicUsize, mpsc};
use std::time::Duration;

const OLD: &str = "0.1.0";
const NEW: &str = "0.2.0";
const IMAGE: &[u8] = b"made up disk image version 0.2.0";
const NAME: &str = "Locust-0.2.0-mac-arm64.dmg";

struct Fixture {
    root: PathBuf,
    key: ring::signature::Ed25519KeyPair,
    fetches: Arc<AtomicUsize>,
    downloads: Arc<AtomicUsize>,
    swaps: Arc<AtomicUsize>,
    quits: Arc<AtomicUsize>,
}
impl Fixture {
    fn new() -> Self {
        static NEXT:AtomicUsize=AtomicUsize::new(0);
        let root=std::env::temp_dir().join(format!("locust-job246-update-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir_all(root.join("Locust.app/Contents/MacOS")).unwrap();
        let f=Self{root,key:crate::update_signature::test_signing::new_key(),fetches:Arc::default(),downloads:Arc::default(),swaps:Arc::default(),quits:Arc::default()};
        write_app(&f.app(),OLD);
        std::fs::write(f.root.join("fixture.dmg"),IMAGE).unwrap();
        f.release(false);
        std::fs::create_dir_all(f.root.join("bin")).unwrap();
        executable(&f.root.join("bin/open"), "#!/bin/sh\n\"$1/Contents/MacOS/locust-native\" > \"$FIXTURE_OPENED\"\n");
        executable(&f.root.join("bin/sleep"),"#!/bin/sh\nexit 0\n");
        f
    }
    fn app(&self)->PathBuf { self.root.join("Locust.app") }
    fn stage(&self)->PathBuf { self.root.join(".Locust-update.app") }
    fn release(&self, wrong_signature:bool) {
        let sha=format!("{:x}",Sha256::digest(IMAGE));
        let key=crate::update_signature::test_signing::new_key();
        let signature=crate::update_signature::test_signing::sign(if wrong_signature {&key}else{&self.key},NEW,NAME,&sha);
        let list=serde_json::json!([{"tag_name":NEW,"assets":[{
            "name":NAME,"browser_download_url":format!("{}{NAME}",crate::updates::DOWNLOADS),
            "size":IMAGE.len(),"digest":format!("sha256:{sha}"),"locust_signature":signature,"locust_app":RUST_APP
        }]}]);
        std::fs::write(self.root.join("feed.json"),serde_json::to_vec(&list).unwrap()).unwrap();
    }
    fn updater(&self,current:&str,cache:&str,truncate:bool,full:Arc<std::sync::atomic::AtomicBool>)->MacUpdater {
        let image=self.root.join("fixture.dmg");
        let downloads=self.downloads.clone();
        let swaps=self.swaps.clone();
        let quits=self.quits.clone();
        let for_swap=self.root.clone();
        let feed=self.root.join("feed.json");
        let fetches=self.fetches.clone();
        create_mac_updater(MacUpdaterOptions {
            current_version:current.into(),arch:"arm64".into(),bundle:self.app(),cache_folder:self.root.join(cache),
            quit:Arc::new(move||{quits.fetch_add(1,Ordering::Relaxed);}),
            pid:Some(999999),
            fetch_releases:Some(Arc::new(move||{fetches.fetch_add(1,Ordering::Relaxed);serde_json::from_slice(&std::fs::read(&feed).map_err(|e|e.to_string())?).map_err(|e|e.to_string())})),
            download:Some(Arc::new(move|url,to,percent|{
                assert_eq!(url,format!("{}{NAME}",crate::updates::DOWNLOADS));
                downloads.fetch_add(1,Ordering::Relaxed);
                let mut data=std::fs::read(&image).map_err(|e|e.to_string())?;
                if truncate{data.truncate(8);}
                std::fs::write(to,data).map_err(|e|e.to_string())?;
                percent(100);Ok(())
            })),
            run:Some(Arc::new(move|cmd,args|{
                let code=match (cmd,args.first().copied()) {
                    ("hdiutil",Some("attach"))=>{write_app(&Path::new(args.last().unwrap()).join("Locust.app"),NEW);0},
                    ("hdiutil",Some("detach"))=>0,
                    ("plutil",_)=>return CommandOutput{code:Some(0),output:RUST_APP.into()},
                    ("ditto",_)=>{
                        let dest=Path::new(args[1]);
                        std::fs::create_dir_all(dest).unwrap();
                        if full.load(Ordering::Acquire) {
                            std::fs::write(dest.join("part"),"incomplete").unwrap();
                            1
                        } else {
                            let source=Path::new(args[0]);
                            let rel="Contents/MacOS/locust-native";
                            std::fs::create_dir_all(dest.join(rel).parent().unwrap()).unwrap();
                            std::fs::copy(source.join(rel),dest.join(rel)).unwrap();
                            0
                        }
                    },
                    ("xattr",_)=>0,
                    _=>panic!("unexpected command {cmd}"),
                };
                CommandOutput{code:Some(code),output:if code==0{String::new()}else{"Disk full (fixture)".into()}}
            })),
            start_swap:Some(Arc::new(move|script,args|{
                swaps.fetch_add(1,Ordering::Relaxed);
                assert!(run_script(script,args,&for_swap).success());
                let _=std::fs::remove_file(script);
            })),
            test_image:None,relaunch:vec![],update_key:Some(crate::update_signature::test_signing::public(&self.key)),
        })
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}

fn executable(path:&Path,body:&str){
    use std::os::unix::fs::PermissionsExt;
    let mut file=std::fs::File::create(path).unwrap();
    file.write_all(body.as_bytes()).unwrap();
    drop(file);
    std::fs::set_permissions(path,std::fs::Permissions::from_mode(0o755)).unwrap();
}
fn write_app(app:&Path,version:&str){
    let exe=app.join("Contents/MacOS/locust-native");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    executable(&exe,&format!("#!/bin/sh\nprintf '%s\\n' '{version}'\n"));
}
fn launch(app:&Path)->String {
    // Another test starting a program just as this one is written holds it open for a moment: Linux says "Text file busy".
    let result=crate::runtime::process::output_when_free(&mut std::process::Command::new(app.join("Contents/MacOS/locust-native"))).unwrap();
    assert!(result.status.success());
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}
fn run_script(script:&Path,args:&[String],root:&Path)->std::process::ExitStatus{
    std::process::Command::new("/bin/sh").arg(script).args(args)
        .env("PATH",format!("{}:/usr/bin:/bin",root.join("bin").display()))
        .env("FIXTURE_OPENED",root.join("opened"))
        .status().unwrap()
}
fn full(value:bool)->Arc<std::sync::atomic::AtomicBool>{Arc::new(std::sync::atomic::AtomicBool::new(value))}
fn check_direct(updater:&mut MacUpdater)->Result<(),String>{
    updater.set_auto_download(true);
    updater.check_for_updates()?.unwrap().download_result.expect("the newly found release has a download")
}

#[test]
fn job246_update_found_checked_swapped_and_running_again_once() {
    let f=Fixture::new();
    let (tx,rx)=mpsc::channel();
    let (held,receipt)=mpsc::channel();
    let live=Arc::new(AtomicUsize::new(1));let count=live.clone();
    let service=create_update_service(UpdateServiceOptions{
        updater:f.updater(OLD,"cache",false,full(false)),current_version:OLD.into(),supported:true,held_back:None,
        check_only:false,package_url:None,live_mission_count:Arc::new(move||count.load(Ordering::Acquire)),
        request_quit:Arc::new(move|then|{held.send(then.unwrap()).unwrap();}),
        on_state_change:Some(Arc::new(move|state|{let _=tx.send(state.clone());})),every_build:false
    });
    assert_eq!(service.check().data().unwrap().phase,AppUpdatePhase::Available);
    let mut phases=Vec::new();
    loop{
        let state=rx.recv_timeout(Duration::from_secs(15)).unwrap();
        phases.push(state.phase);
        if state.phase==AppUpdatePhase::Ready {break;}
        assert_ne!(state.phase,AppUpdatePhase::Failed);
    }
    assert!(phases.contains(&AppUpdatePhase::Checking)&&phases.contains(&AppUpdatePhase::Available)&&phases.contains(&AppUpdatePhase::Downloading));
    assert_eq!(launch(&f.app()),OLD);
    assert_eq!(launch(&f.stage()),NEW);
    assert_eq!(f.downloads.load(Ordering::Relaxed),1);
    assert_eq!(service.install().error().unwrap().message,crate::updates::BUSY_MESSAGE);
    assert!(receipt.try_recv().is_err());
    live.store(0,Ordering::Release);
    assert!(service.install().is_ok());
    assert!(service.install().error().is_some(),"one accepted install, not two shutdowns");
    assert!(service.check().is_ok(),"a later check cannot replace the accepted stage");
    assert_eq!(f.fetches.load(Ordering::Relaxed),1,"a check after acceptance asks no feed");
    let finalise=receipt.recv_timeout(Duration::from_secs(15)).unwrap();
    assert!(receipt.try_recv().is_err());
    assert_eq!(launch(&f.app()),OLD,"install waits for the final shutdown receipt");
    finalise();
    assert_eq!(launch(&f.app()),NEW);
    assert_eq!(std::fs::read_to_string(f.root.join("opened")).unwrap().trim(),NEW,"open ran the replacement's executable");
    assert!(!f.stage().exists());
    assert!(!f.root.join("Locust.app.replaced").exists());
    assert_eq!((f.swaps.load(Ordering::Relaxed),f.quits.load(Ordering::Relaxed)),(1,1));
    drop(service);
    let mut reopened=f.updater(NEW,"cache",false,full(false));
    reopened.set_auto_download(true);
    let check=reopened.check_for_updates().unwrap().unwrap();
    assert_eq!(check.is_update_available,Some(false));
    assert!(check.download_result.is_none());
    assert_eq!(f.downloads.load(Ordering::Relaxed),1);
}

#[test]
fn job246_update_a_second_copy_never_overwrites_the_first_stage() {
    let f=Fixture::new();
    let mut first=f.updater(OLD,"first-cache",false,full(false));
    check_direct(&mut first).unwrap();
    let mut second=f.updater(OLD,"other-cache",false,full(false));
    let why=check_direct(&mut second).unwrap_err();
    assert!(why.contains("Another Locust"),"{why}");
    assert_eq!(f.downloads.load(Ordering::Relaxed),1,"refuse before a second download");
    assert_eq!(launch(&f.stage()),NEW);
    assert_eq!(launch(&f.app()),OLD);
    second.quit_and_install(Some(true),Some(true));
    assert_eq!(f.swaps.load(Ordering::Relaxed),0,"a refused owner cannot install the first owner's stage");
    drop(first);
    check_direct(&mut second).unwrap();
    assert_eq!(f.downloads.load(Ordering::Relaxed),2,"the OS gives up the gate after its owner ends");
    assert_eq!(launch(&f.stage()),NEW);
}

#[test]
fn job246_update_a_failed_new_stage_never_reuses_its_old_ready_receipt() {
    let f=Fixture::new();
    let disk=full(false);
    let mut updater=f.updater(OLD,"cache",false,disk.clone());
    check_direct(&mut updater).unwrap();
    assert_eq!(launch(&f.stage()),NEW);
    disk.store(true,Ordering::Release);
    // A real new preparation of the held release fails while writing its
    // directory. Direct updater entry exercises the superseding stage.
    let why=updater.download_update().unwrap_err();
    assert!(why.contains("Disk full"),"{why}");
    assert!(!f.stage().exists(),"the incomplete directory is removed");
    updater.quit_and_install(Some(true),Some(true));
    assert_eq!(f.swaps.load(Ordering::Relaxed),0);
    assert_eq!(launch(&f.app()),OLD);
    disk.store(false,Ordering::Release);
    updater.download_update().unwrap();
    updater.quit_and_install(Some(true),Some(true));
    updater.quit_and_install(Some(true),Some(true));
    assert_eq!(f.swaps.load(Ordering::Relaxed),1);
    assert_eq!(launch(&f.app()),NEW);
}

#[test]
fn job246_update_wrong_signature_truncated_and_unwritable_stage_leave_old_app() {
    for case in ["wrong-signature","truncated","unwritable-stage"]{
        let f=Fixture::new();
        if case=="wrong-signature"{f.release(true);}
        if case=="unwritable-stage"{std::fs::create_dir(f.stage().with_extension("lock")).unwrap();}
        let mut updater=f.updater(OLD,"cache",case=="truncated",full(false));
        let why=check_direct(&mut updater).unwrap_err();
        match case {
            "wrong-signature"=>assert!(why.contains("not signed"),"{why}"),
            "truncated"=>assert!(why.contains("not the size"),"{why}"),
            _=>assert!(why.contains("update folder could not be opened"),"{why}"),
        }
        assert_eq!(f.downloads.load(Ordering::Relaxed),usize::from(case=="truncated"));
        assert!(!f.stage().exists());
        updater.quit_and_install(Some(true),Some(true));
        assert_eq!(f.swaps.load(Ordering::Relaxed),0);
        assert_eq!(launch(&f.app()),OLD);
    }
}

#[test]
fn job246_update_timeout_does_not_move_a_live_app_and_a_retry_restores_the_old_name() {
    let f=Fixture::new();
    write_app(&f.stage(),NEW);
    let script=f.root.join("swap.sh");std::fs::write(&script,SWAP_SCRIPT).unwrap();
    let args=vec![std::process::id().to_string(),f.app().display().to_string(),f.stage().display().to_string()];
    assert!(!run_script(&script,&args,&f.root).success(),"live PID after the wait is not permission to replace it");
    assert_eq!(launch(&f.app()),OLD);
    assert_eq!(launch(&f.stage()),NEW);
    assert!(!f.root.join("opened").exists());
    // Model a power loss after the first rename. A retried script must never
    // remove the only surviving original. Automatic recovery while no
    // executable exists at APP still requires an atomic native swap.
    let backup=f.root.join("Locust.app.replaced");
    std::fs::rename(f.app(),&backup).unwrap();
    std::fs::remove_dir_all(f.stage()).unwrap();
    let args=vec!["999999".into(),f.app().display().to_string(),f.stage().display().to_string()];
    assert!(run_script(&script,&args,&f.root).success());
    assert_eq!(launch(&f.app()),OLD);
    assert_eq!(std::fs::read_to_string(f.root.join("opened")).unwrap().trim(),OLD);
}

#[test]
fn job246_update_a_republished_version_must_verify_its_new_signature_and_not_install_the_old_stage() {
    let f=Fixture::new();
    let mut updater=f.updater(OLD,"cache",false,full(false));
    check_direct(&mut updater).unwrap();
    assert_eq!(launch(&f.stage()),NEW);
    // The version is unchanged, but another asset's signature is not the
    // receipt already checked. Do not rediscover that old stage as Ready.
    f.release(true);
    let why=check_direct(&mut updater).unwrap_err();
    assert!(why.contains("not signed"),"{why}");
    assert_eq!(f.downloads.load(Ordering::Relaxed),1);
    assert_eq!(launch(&f.stage()),NEW,"the earlier valid bytes remain; its readiness does not");
    updater.quit_and_install(Some(true),Some(true));
    assert_eq!(f.swaps.load(Ordering::Relaxed),0);
    assert_eq!(launch(&f.app()),OLD);
}

#[test]
fn job246_update_service_does_not_call_a_replacement_of_the_same_version_ready() {
    let f=Fixture::new();
    let (tx,rx)=mpsc::channel();
    let service=create_update_service(UpdateServiceOptions {
        updater:f.updater(OLD,"cache",false,full(false)),current_version:OLD.into(),supported:true,held_back:None,
        check_only:false,package_url:None,live_mission_count:Arc::new(||0),
        request_quit:Arc::new(|_|panic!("a check never quits")),
        on_state_change:Some(Arc::new(move|s|{let _=tx.send(s.clone());})),every_build:false,
    });
    service.check();
    loop{if rx.recv_timeout(Duration::from_secs(15)).unwrap().phase==AppUpdatePhase::Ready{break;}}
    // The event is emitted at the end of the staging worker, before its
    // service's active-downloader flag is cleared. Wait for the actual idle
    // worker rather than confuse a joined check with a new feed answer.
    let deadline=std::time::Instant::now()+Duration::from_secs(15);
    f.release(true);
    loop{
        let answer=service.check();
        if f.fetches.load(Ordering::Relaxed)==2 {
            assert_eq!(answer.data().unwrap().phase,AppUpdatePhase::Available);
            break;
        }
        assert!(std::time::Instant::now()<deadline);
        std::thread::yield_now();
    }
    loop {
        let state=rx.recv_timeout(Duration::from_secs(15)).unwrap();
        if state.phase==AppUpdatePhase::Failed {break;}
    }
    assert!(service.install().error().is_some());
    assert_eq!(launch(&f.app()),OLD);
}

#[test]
fn job246_update_refuses_a_lost_stage_and_an_unclear_existing_stage_name() {
    let f=Fixture::new();
    let mut updater=f.updater(OLD,"cache",false,full(false));
    std::fs::write(f.stage(),"a file occupying the stage name").unwrap();
    let why=check_direct(&mut updater).unwrap_err();
    assert!(why.contains("old staged update could not be removed"),"{why}");
    assert_eq!(std::fs::read_to_string(f.stage()).unwrap(),"a file occupying the stage name");
    std::fs::remove_file(f.stage()).unwrap();
    check_direct(&mut updater).unwrap();
    std::fs::remove_dir_all(f.stage()).unwrap();
    updater.quit_and_install(Some(true),Some(true));
    assert_eq!(f.swaps.load(Ordering::Relaxed),0);
    check_direct(&mut updater).unwrap();
    assert_eq!(launch(&f.stage()),NEW,"a missing stage is not still ready");
    assert_eq!(launch(&f.app()),OLD);
}

#[test]
fn job246_update_does_not_follow_a_link_at_the_lock_name_or_quit_without_a_launcher() {
    let f=Fixture::new();
    let target=f.root.join("not-a-lock");
    std::fs::write(&target,"unchanged").unwrap();
    let lock=f.stage().with_extension("lock");
    std::os::unix::fs::symlink(&target,&lock).unwrap();
    let mut updater=f.updater(OLD,"cache",false,full(false));
    let why=check_direct(&mut updater).unwrap_err();
    assert!(why.contains("update folder could not be opened"),"{why}");
    assert_eq!(f.downloads.load(Ordering::Relaxed),0);
    assert_eq!(std::fs::read_to_string(target).unwrap(),"unchanged");
    std::fs::remove_file(&lock).unwrap();
    Arc::get_mut(&mut updater.options).unwrap().start_swap=None;
    check_direct(&mut updater).unwrap();
    updater.quit_and_install(Some(true),Some(true));
    assert_eq!(f.quits.load(Ordering::Relaxed),0);
    assert_eq!(launch(&f.app()),OLD);
}

#[test]
fn job246_update_a_clone_cannot_prepare_the_same_stage_during_a_held_download() {
    let f=Fixture::new();
    let mut updater=f.updater(OLD,"cache",false,full(false));
    let options=Arc::get_mut(&mut updater.options).unwrap();
    let download=options.download.take().unwrap();
    let (entered,held)=mpsc::channel();let (release,resume)=mpsc::channel();
    let resume=Mutex::new(resume);
    options.download=Some(Arc::new(move|url,to,progress|{
        entered.send(()).unwrap();
        resume.lock().unwrap().recv_timeout(Duration::from_secs(15)).unwrap();
        download(url,to,progress)
    }));
    let mut other=updater.clone();
    let first=std::thread::spawn(move||check_direct(&mut updater));
    held.recv_timeout(Duration::from_secs(15)).unwrap();
    // If a mutant starts another downloader it must not wait forever. Run
    // the competing real request, observe whether its downloader starts,
    // and release both paths before checking the result.
    let result=std::thread::spawn(move||other.download_update());
    let deadline=std::time::Instant::now()+Duration::from_secs(15);
    while !result.is_finished() && std::time::Instant::now()<deadline {
        if held.try_recv().is_ok(){let _=release.send(());let _=release.send(());break;}
        std::thread::yield_now();
    }
    let _=release.send(());
    let why=result.join().unwrap().unwrap_err();
    assert!(why.contains("already being prepared"),"{why}");
    first.join().unwrap().unwrap();
    assert_eq!(f.downloads.load(Ordering::Relaxed),1);
}

#[test]
fn job246_update_a_quiet_check_and_a_changed_ready_receipt_cannot_admit_install() {
    use crate::updates::{CheckForUpdatesResult,UpdateInfo, test_support::FakeUpdater};
    let (entered,held)=mpsc::channel(); let (release,resume)=mpsc::channel();
    let resume=Mutex::new(resume);
    let fake=FakeUpdater::with_check(move||{
        entered.send(()).unwrap();
        resume.lock().unwrap().recv_timeout(Duration::from_secs(15)).unwrap();
        Ok(Some(CheckForUpdatesResult{update_info:UpdateInfo{version:NEW.into(),files:None},is_update_available:Some(true),download_result:None}))
    });
    let quits=Arc::new(AtomicUsize::new(0));
    let count=quits.clone();
    let service=create_update_service(UpdateServiceOptions {
        updater:fake.clone(),current_version:OLD.into(),supported:true,held_back:None,
        check_only:false,package_url:None,live_mission_count:Arc::new(||0),
        request_quit:Arc::new(move|_|{count.fetch_add(1,Ordering::Relaxed);}),on_state_change:None,every_build:false
    });
    fake.emit("update-downloaded",Some(EventPayload::version(NEW)));
    let worker={let service=service.clone();std::thread::spawn(move||service.look(true))};
    held.recv_timeout(Duration::from_secs(15)).unwrap();
    let response=service.install();
    release.send(()).unwrap();worker.join().unwrap();
    assert!(response.error().is_some());
    assert_eq!(quits.load(Ordering::Relaxed),0);

    let fake=FakeUpdater::new();
    let (entered,held)=mpsc::channel();let (release,resume)=mpsc::channel();
    let resume=Mutex::new(resume);
    let count=quits.clone();
    let service=create_update_service(UpdateServiceOptions{
        updater:fake.clone(),current_version:OLD.into(),supported:true,held_back:None,
        check_only:false,package_url:None,live_mission_count:Arc::new(move||{
            entered.send(()).unwrap();resume.lock().unwrap().recv_timeout(Duration::from_secs(15)).unwrap();0
        }),request_quit:Arc::new(move|_|{count.fetch_add(1,Ordering::Relaxed);}),on_state_change:None,every_build:false
    });
    fake.emit("update-downloaded",Some(EventPayload::version(NEW)));
    let worker=std::thread::spawn(move||service.install());
    held.recv_timeout(Duration::from_secs(15)).unwrap();
    fake.emit("error",Some(EventPayload::not_locusts_own("made-up invalid signature")));
    release.send(()).unwrap();
    assert!(worker.join().unwrap().error().is_some());
    assert_eq!(quits.load(Ordering::Relaxed),0);
}

// The actual filesystem can refuse the staged sibling lock before a single
// byte is downloaded. A privileged test process may be able to write through
// mode bits; in that case exercise the same refusal with a directory where
// the regular lock file is expected rather than assert that chmod denied it.
#[test]
fn job246_update_read_only_app_folder_leaves_the_old_app_running() {
    use std::os::unix::fs::PermissionsExt;
    struct RestorePermissions(PathBuf,std::fs::Permissions);
    impl Drop for RestorePermissions {
        fn drop(&mut self){let _=std::fs::set_permissions(&self.0,self.1.clone());}
    }
    let f=Fixture::new();
    let original=std::fs::metadata(&f.root).unwrap().permissions();
    let permissions=RestorePermissions(f.root.clone(),original);
    std::fs::set_permissions(&f.root,std::fs::Permissions::from_mode(0o555)).unwrap();
    let probe=f.root.join("permission-probe");
    let probe_result=std::fs::File::create(&probe);
    let privileged=probe_result.is_ok();
    if privileged {
        drop(probe_result);
        drop(permissions);
        std::fs::remove_file(probe).unwrap();
        std::fs::create_dir(f.stage().with_extension("lock")).unwrap();
    } else {
        assert_eq!(probe_result.unwrap_err().kind(),std::io::ErrorKind::PermissionDenied);
        // Keep the guard alive through the updater's real lock-file open.
        let mut updater=f.updater(OLD,"cache",false,full(false));
        assert_eq!(check_direct(&mut updater).unwrap_err(),"The update folder could not be opened. Locust was not changed.");
        updater.quit_and_install(Some(true),Some(true));
        assert_eq!(f.downloads.load(Ordering::Relaxed),0);
        assert_eq!(f.swaps.load(Ordering::Relaxed),0);
        assert_eq!(launch(&f.app()),OLD);
        drop(permissions);
        return;
    }
    let mut updater=f.updater(OLD,"cache",false,full(false));
    assert_eq!(check_direct(&mut updater).unwrap_err(),"The update folder could not be opened. Locust was not changed.");
    updater.quit_and_install(Some(true),Some(true));
    assert_eq!(f.downloads.load(Ordering::Relaxed),0);
    assert_eq!(f.swaps.load(Ordering::Relaxed),0);
    assert_eq!(launch(&f.app()),OLD);
}

#[test]
fn job246_update_stage_lease_child(){
    let Some(stage)=std::env::var_os("LOCUST_JOB246_STAGE_LEASE_CHILD") else{return;};
    // The lock path derives from the actual stage path, exactly as the live
    // updater does. No feed, download or command is invoked by this child.
    let f=Fixture::new();
    let mut updater=f.updater(OLD,"child-cache",false,full(false));
    updater.staged=PathBuf::from(stage);
    updater.claim_stage().unwrap();
    println!("UPDATE-STAGE-READY");
    std::io::stdout().flush().unwrap();
    let mut line=String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    drop(updater);
}

#[test]
fn job246_update_second_process_cannot_download_over_a_held_stage(){
    use std::io::BufRead;
    struct ChildGuard(std::process::Child);
    impl Drop for ChildGuard {
        fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}
    }
    let f=Fixture::new();
    let mut child=ChildGuard(std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact","mac_self_update::job246_tests::job246_update_stage_lease_child","--nocapture","--test-threads=1"])
        .env("LOCUST_JOB246_STAGE_LEASE_CHILD",f.stage())
        .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap());
    let output=child.0.stdout.take().unwrap();
    let (ready,held)=mpsc::channel();
    let reader=std::thread::spawn(move||{
        for line in std::io::BufReader::new(output).lines(){
            let Ok(line)=line else{break;};
            // The single-thread harness can prefix the test name on this line.
            if line.trim_end().ends_with("UPDATE-STAGE-READY"){let _=ready.send(());}
        }
    });
    held.recv_timeout(Duration::from_secs(15)).unwrap();
    let mut updater=f.updater(OLD,"cache",false,full(false));
    let result=check_direct(&mut updater);
    assert_eq!(launch(&f.app()),OLD);
    assert!(result.unwrap_err().contains("Another Locust"));
    assert_eq!(f.downloads.load(Ordering::Relaxed),0);
    assert!(!f.stage().exists());
    child.0.stdin.take().unwrap().write_all(b"release\n").unwrap();
    assert!(child.0.wait().unwrap().success());
    reader.join().unwrap();
    check_direct(&mut updater).unwrap();
    assert_eq!(f.downloads.load(Ordering::Relaxed),1);
    assert_eq!(launch(&f.stage()),NEW);
}

#[test]
fn job246_update_a_nonregular_stage_lock_refuses_without_download(){
    use std::os::unix::ffi::OsStrExt;
    let f=Fixture::new();
    let lock=f.stage().with_extension("lock");
    let name=std::ffi::CString::new(lock.as_os_str().as_bytes()).unwrap();
    // A FIFO really opens read/write nonblocking (unlike a symlink, or a
    // directory opened for writing). The regular-file test must reject it.
    assert_eq!(unsafe{libc::mkfifo(name.as_ptr(),0o600)},0);
    let mut updater=f.updater(OLD,"cache",false,full(false));
    assert_eq!(check_direct(&mut updater).unwrap_err(),"The update folder could not be opened. Locust was not changed.");
    updater.quit_and_install(Some(true),Some(true));
    assert_eq!(f.downloads.load(Ordering::Relaxed),0);
    assert_eq!(f.swaps.load(Ordering::Relaxed),0);
    assert_eq!(launch(&f.app()),OLD);
}

#[test]
fn job246_update_swap_refuses_without_an_original_app_directory(){
    let f=Fixture::new();
    write_app(&f.stage(),NEW);
    let script=f.root.join("swap.sh");
    std::fs::write(&script,SWAP_SCRIPT).unwrap();
    let args=vec!["999999".to_owned(),f.app().display().to_string(),f.stage().display().to_string()];
    let backup=f.root.join("Locust.app.replaced");
    std::fs::remove_dir_all(f.app()).unwrap();
    // An unknown non-directory at the backup name is not evidence of an
    // original app. A refused script must not remove it or open the new app.
    std::fs::write(&backup,"made-up file at backup name").unwrap();
    assert!(!run_script(&script,&args,&f.root).success());
    assert_eq!(std::fs::read_to_string(&backup).unwrap(),"made-up file at backup name");
    assert_eq!(launch(&f.stage()),NEW);
    assert!(!f.app().exists());
    assert!(!f.root.join("opened").exists());
    std::fs::remove_file(backup).unwrap();
    // Nor is an unrelated regular file at APP a bundle that may be replaced.
    std::fs::write(f.app(),"made-up original name collision").unwrap();
    assert!(!run_script(&script,&args,&f.root).success());
    assert_eq!(std::fs::read_to_string(f.app()).unwrap(),"made-up original name collision");
    assert_eq!(launch(&f.stage()),NEW);
    assert!(!f.root.join("opened").exists());
}

#[cfg(any(target_os="macos",target_os="linux"))]
#[test]
fn job247_native_signed_fixture_parent_child(){
    if std::env::var_os("LOCUST_JOB247_SIGNED_PARENT").is_none(){return;}
    let f=Fixture::new();
    let mut updater=f.updater(OLD,"cache",false,full(false));
    updater.native_exchange=true;
    // Stand-in signed feed, real signature+digest, real copy, real service.
    let (tx,rx)=mpsc::channel();
    let (quit,receipt)=mpsc::channel();
    let service=create_update_service(UpdateServiceOptions{
        updater,current_version:OLD.into(),supported:true,held_back:None,check_only:false,package_url:None,
        live_mission_count:Arc::new(||0),request_quit:Arc::new(move|then|quit.send(then.unwrap()).unwrap()),
        on_state_change:Some(Arc::new(move|state|{let _=tx.send(state.clone());})),every_build:false
    });
    assert!(service.check().is_ok());
    loop{
        let next=rx.recv_timeout(Duration::from_secs(15)).unwrap();
        assert_ne!(next.phase,AppUpdatePhase::Failed);
        if next.phase==AppUpdatePhase::Ready{break;}
    }
    assert_eq!(launch(&f.app()),OLD);
    assert_eq!(launch(&f.stage()),NEW);
    assert!(service.install().is_ok());
    assert!(service.install().error().is_some());
    println!("JOB247-SIGNED-ROOT={}",f.root.display());
    std::io::stdout().flush().unwrap();
    receipt.recv_timeout(Duration::from_secs(15)).unwrap()();
    assert_eq!(f.quits.load(Ordering::Relaxed),1);
    // A real process exit; no destructors and no fake parent PID.
    std::process::exit(0);
}

#[cfg(any(target_os="macos",target_os="linux"))]
#[test]
fn job247_native_signed_fixture_found_to_running_via_helper(){
    let output=std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact","mac_self_update::job246_tests::job247_native_signed_fixture_parent_child","--nocapture","--test-threads=1"])
        .env("LOCUST_JOB247_SIGNED_PARENT","1").output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    let text=String::from_utf8_lossy(&output.stdout);
    let root=PathBuf::from(text.lines().find_map(|line|line.split_once("JOB247-SIGNED-ROOT=").map(|(_,s)|s)).unwrap());
    struct Cleanup(PathBuf);
    impl Drop for Cleanup{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    let _cleanup=Cleanup(root.clone());
    let deadline=std::time::Instant::now()+Duration::from_secs(15);
    // The fixture's shell makes the file first and writes the version a moment later.
    while std::fs::read_to_string(root.join("opened")).unwrap_or_default()!=NEW{
        assert!(std::time::Instant::now()<deadline,"the detached helper did not open the fixture");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(std::fs::read_to_string(root.join("opened")).unwrap(),NEW);
    assert_eq!(launch(&root.join("Locust.app")),NEW);
    assert_eq!(launch(&root.join(".Locust-update.app")),OLD);
    assert_eq!(crate::update_exchange::take_notice(&root.join("Locust.app")),None);
    assert!(!root.join(".Locust-update.outcome").exists(),"the successful install is consumed once");
}


#[cfg(any(target_os="macos",target_os="linux"))]
#[test]
fn job247_native_handoff_refused_before_spawn_leaves_a_profile_notice(){
    let f=Fixture::new();
    let mut updater=f.updater(OLD,"cache",false,full(false));
    updater.native_exchange=true;
    check_direct(&mut updater).unwrap();
    let receipt=f.root.join(".Locust-update.outcome");
    std::fs::write(&receipt,b"earlier unreadable outcome").unwrap();
    updater.quit_and_install(Some(true),Some(true));
    assert_eq!(f.quits.load(Ordering::Relaxed),0);
    assert_eq!(f.swaps.load(Ordering::Relaxed),0);
    assert_eq!(std::fs::read(receipt).unwrap(),b"earlier unreadable outcome");
    assert_eq!(launch(&f.app()),OLD);
    assert_eq!(crate::update_exchange::take_profile_failure(&f.root.join("cache")).as_deref(),Some(crate::update_exchange::INTERRUPTED));
    assert_eq!(crate::update_exchange::take_profile_failure(&f.root.join("cache")),None);
}
