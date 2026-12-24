//! The app's native Send to OpenCode on the guarded cloud computer. Each
//! scenario runs in its own process: no test-owned engine or shut-down flag
//! can be shared with another native window/turn test.
use super::*;
use crate::cloud_turn_dispatch::CloudDispatchError;
use crate::cloud_turns::{CloudTurnState, recorded_state};
use std::{fs, os::unix::fs::PermissionsExt, sync::atomic::AtomicUsize, time::{Duration, Instant}};

#[test]
fn job215_c_native_open_code_send_prepares_records_drives_and_settles_once() {
    const CHILD: &str = "LOCUST_TEST_NATIVE_CLOUD_OPENCODE";
    let Some(scenario) = std::env::var(CHILD).ok() else {
        let (_, module) = module_path!().split_once("::").unwrap();
        let test = format!("{module}::job215_c_native_open_code_send_prepares_records_drives_and_settles_once");
        for which in ["run","stop","quit","v2","off","moved-copy","bad-effort","switched-protocol","approval","quit-approval","unknown-version","unknown"] {
            let mut child = Command::new(std::env::current_exe().unwrap());
            child.args(["--exact", &test]).env(CHILD,which).env_remove("LOCUST_NATIVE_CLOUD")
                .env("OPENCODE_SERVER_PASSWORD","local-fixture-password")
                .env("OPENCODE_CONFIG_CONTENT","{}")
                .env("HTTP_PROXY","http://127.0.0.1:1")
                .env("HTTPS_PROXY","http://127.0.0.1:1")
                .env("ALL_PROXY","http://127.0.0.1:1")
                .env("http_proxy","http://127.0.0.1:1")
                .env("https_proxy","http://127.0.0.1:1")
                .env("all_proxy","http://127.0.0.1:1");
            if which!="off" { child.env("LOCUST_NATIVE_CLOUD","1"); }
            let output = child.output().unwrap();
            assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
                "{which}: {}\n{}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));
        }
        return;
    };
    let root = std::env::temp_dir().join(format!("locust-native-cloud-oc-{}",std::process::id()));
    struct Clean(PathBuf);
    impl Drop for Clean { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    fs::create_dir(root.join("work")).unwrap();
    fs::create_dir(root.join("remote")).unwrap();
    let _clean=Clean(root.clone());
    let source=root.join("work").canonicalize().unwrap();
    let remote=root.join("remote");
    let fake=remote.join("fake-gh");
    fs::write(&fake,crate::runtime::opencode_serve::CLOUD_TEST_SERVER).unwrap();
    fs::set_permissions(&fake,fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(remote.join("scenario"),match scenario.as_str() {"stop"=>"stop","quit"=>"close","switched-protocol"=>"switched-protocol","approval"=>"approval","quit-approval"=>"quit-approval","unknown"=>"lost",_=>"finish"}).unwrap();
    let store=Store::new(root.join("native"),root.join("electron")).unwrap();
    let _installed=hooks::install(store.clone(),Some((PathBuf::from("/bin/sh"),vec![
        "-c".into(),"printf local > \"$1\"".into(),"fixture".into(),root.join("local-launched").to_string_lossy().into(),
    ])));
    let _free=crate::model_lists::hold_free_routes_for_test(false);
    crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState {
        path:"fixture-policy.json".into(),present:true,
        policy:crate::org_policy::parse_policy(&json!({}),&mut |_|{}).unwrap(),error:None,
    }));
    let make_job=|| Send {
        teammate:Teammate {id:"tm_fixture".into(),name:"Fixture".into(),role:String::new(),
            runtime:Some("opencode".into()),model:Some("fixture/model".into()),account:None,busy:false,
            runs_in:"ask".into(),folder:Some(source.to_string_lossy().into())},
        conversation:Some("mission_prior".into()),prompt:"fixture prompt".into(),model:Some("fixture/model".into()),
        effort:Some(if scenario=="bad-effort" {"nonesuch"} else {"high"}.into()),
    };
    let approval=matches!(scenario.as_str(),"approval"|"quit-approval");
    let mode=if approval {Mode::ApproveEach} else {Mode::Ask};
    let origin=|| Origin {mode:Some(mode),window_send_id:Some("fixture-send".into()),..Default::default()};
    let begins=Arc::new(AtomicUsize::new(0));
    let begin_count=begins.clone();
    if scenario=="off" {
        assert!(matches!(send_cloud(make_job(),origin()),Err(CloudDispatchError::RuntimeStartFailed{message}) if message==crate::cloud_service::OFF_REASON));
        assert!(!store.root().join("cloud-turns.json").exists());
        assert!(!remote.join("launches").exists() && !root.join("local-launched").exists());
        return;
    }
    let mut prior=LedgerWriter::create_runtime_with(&store,"mission_prior","earlier words","fixture/model","opencode","opencode",
        &["serve".into()],None,&json!({"cwd":source,"workspaceId":crate::workspace_settings::workspace_id_for(&source),
        "mode":mode.as_str(),"cloudComputer":true,"cliVersion":if scenario=="switched-protocol" {"2.0.0"} else {"1.18.27"}})).unwrap();
    prior.append("run.completed",json!({"runtimeThreadId":"fixture-session"}),Some("fixture-session")).unwrap();
    drop(prior);
    let (service,settlements)=crate::cloud_service::native_fixture_open_code_service(&store,&source,fake.clone());
    let begin_store=store.clone();
    let moved=scenario=="moved-copy";
    let switched=scenario=="switched-protocol";
    cloud_native::BEGIN_DRIVER.with(|hook| *hook.borrow_mut()=Some(Box::new(move |input,stop,say,mode,effort,resume| {
        begin_count.fetch_add(1,Ordering::SeqCst);
        assert_eq!(input.runtime,"opencode");
        assert_eq!(input.version.as_deref(),Some("1.18.27"));
        assert_eq!(resume.as_deref(),(!switched).then_some("fixture-session"));
        assert!(!begin_store.write_path(&input.mission_id).unwrap().exists(),"prepare has to precede local ledger write");
        crate::cloud_service::test_begin_native_driver(&service,input,stop,say,mode,effort,resume)
            .map(|mut run| { if moved { run.target.codespace="another-computer".into(); } run })
    })));
    if scenario=="v2" { cloud_native::OPENCODE_VERSION.with(|v|*v.borrow_mut()=Some("2.0.0".into())); }
    if scenario=="unknown-version" { cloud_native::OPENCODE_VERSION.with(|v|*v.borrow_mut()=Some("3.0.0".into())); }
    let answer=crate::engine_process::cloud_send_loopback(make_job(),origin());
    if scenario=="v2" {
        assert!(matches!(answer,Err(CloudDispatchError::RuntimeStartFailed{message})
            if message=="OpenCode 2 runs on this computer through ACP. Turn Cloud off for this conversation, or choose an OpenCode 1 installation for the cloud route."));
        assert_eq!(begins.load(Ordering::SeqCst),0);
        assert!(!remote.join("launches").exists());
        return;
    }
    if scenario=="unknown-version" {
        assert!(matches!(answer,Err(CloudDispatchError::RuntimeStartFailed{message}) if message.contains("OpenCode 3.0.0 is not supported")));
        assert_eq!(begins.load(Ordering::SeqCst),0);
        assert!(!remote.join("launches").exists());
        return;
    }
    if scenario=="moved-copy" {
        assert!(matches!(answer,Err(CloudDispatchError::AdmissionUncertain{..})));
        assert_eq!(begins.load(Ordering::SeqCst),1);
        assert!(!remote.join("launches").exists());
        return;
    }
    if scenario=="bad-effort" {
        // OpenCode silently ignores an unknown variant. Native must say it
        // rather than preparing the computer and asking it with that word.
        assert!(matches!(answer,Err(CloudDispatchError::RuntimeStartFailed{message}) if message.contains("takes no effort level")));
        assert_eq!(begins.load(Ordering::SeqCst),0);
        assert!(!remote.join("launches").exists());
        return;
    }
    let id=answer.unwrap().turn.unwrap();
    let ledger=store.write_path(&id).unwrap();
    let record=|| fs::read_to_string(&ledger).unwrap();
    assert!(record().contains("mission.created") && record().contains("fixture-send"));
    if approval {
        let deadline=Instant::now()+Duration::from_secs(30);
        let card=loop {
            let waiting=waiting_approvals_for(&id);
            if !waiting.is_empty() {
                assert_eq!(waiting.len(),1);
                break waiting.into_iter().next().unwrap();
            }
            assert!(Instant::now()<deadline,"the ordinary OpenCode approval did not reach the window");
            std::thread::yield_now();
        };
        assert_eq!(card.mission_id,id);
        assert_eq!(card.cwd.as_deref(),Some("/workspaces/.locust/t_abcdef"));
        let label=format!("{} {}",card.summary,card.detail);
        assert!(label.contains("echo fixture"),"the ordinary approval was not shown after the credential refusal");
        assert!(remote.join("credential-refused").exists(),"an action containing the ephemeral credential must be refused before ordinary approval");
        for word in fs::read_to_string(remote.join("secret")).unwrap().lines() { assert!(!label.contains(word)); }
        if scenario=="approval" {
            decide_approval(&card.approval_id,Decision::ApproveOnce,None).unwrap();
        }
    }
    if scenario=="stop" {
        crate::load_waits::wait_for("the prompt reached the forwarded server",|| remote.join("prompt").exists());
        stop("mission_prior").unwrap();
        assert!(!remote.join("abort").exists());
        fs::write(remote.join("release"),"yes").unwrap();
        crate::load_waits::wait_for("the one remote abort",||remote.join("abort").exists());
        fs::write(remote.join("idle"),"yes").unwrap();
    } else if matches!(scenario.as_str(),"quit"|"quit-approval") {
        if scenario=="quit" { crate::load_waits::wait_for("the forwarded turn began",|| remote.join("working").exists()); }
        shutdown_in_background_for(Duration::from_secs(8));
        wait_for_shutdown();
        assert!(shutdown_receipt().is_ok());
    }
    let until=Instant::now()+Duration::from_secs(30);
    while TURN_THREADS.load(Ordering::SeqCst)>0 {
        assert!(Instant::now()<until,"the native OpenCode cloud worker did not end");
        std::thread::yield_now();
    }
    assert_eq!(fs::read_to_string(remote.join("launches")).unwrap().lines().count(),1);
    assert_eq!(remote.join("new-session").exists(),scenario=="switched-protocol",
        "a cloud reply keeps its own session except when the OpenCode protocols differ");
    assert!(!root.join("local-launched").exists());
    assert!(!record().contains("OPENCODE_SERVER_PASSWORD") && !record().contains("codespace ssh"));
    for word in fs::read_to_string(remote.join("secret")).unwrap().lines() {
        assert!(!record().contains(word),"the forwarded credential reached the ledger");
    }
    let state=recorded_state(&store.root().join("cloud-turns.json"),&id);
    if matches!(scenario.as_str(),"quit"|"quit-approval") {
        assert!(!remote.join("abort").exists() && !remote.join("approval").exists());
        assert!(!record().contains("run.cancelled") && !record().contains("run.completed") && !record().contains("run.failed"));
        assert_eq!(state,Some(CloudTurnState::Working));
        assert_eq!(settlements.load(Ordering::SeqCst),0);
    } else if scenario=="unknown" {
        assert!(record().contains("run.failed") && !record().contains("run.cancelled"));
        assert_eq!(state,Some(CloudTurnState::Working));
        assert_eq!(settlements.load(Ordering::SeqCst),0);
        assert!(!remote.join("abort").exists());
    } else {
        assert_ne!(state,Some(CloudTurnState::Working));
        assert_eq!(settlements.load(Ordering::SeqCst),1);
        if scenario=="stop" {
            assert_eq!(fs::read_to_string(remote.join("aborts")).unwrap(),"abort\n");
            assert!(remote.join("abort").exists() && record().contains("run.cancelled"));
        } else {
            assert!(record().contains("answer from the cloud") && record().contains("run.completed"));
            if approval {
                assert!(remote.join("approval").exists());
                assert!(record().contains("Locust refused an OpenCode request that contained its cloud connection credential."));
            }
            let duplicate=crate::engine_process::cloud_send_loopback(make_job(),origin());
            assert!(matches!(duplicate,Err(CloudDispatchError::AdmissionUncertain{..})));
            assert_eq!(begins.load(Ordering::SeqCst),1);
        }
    }
}
