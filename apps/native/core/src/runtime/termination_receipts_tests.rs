//! Actual owned drivers, without a real runtime or provider.
use super::{Runtime, Turn, process, copilot::PrintCopilot, cursor::Cursor, muse::Muse, antigravity::Antigravity};
use crate::{approval::Mode, store::Store, ledger_write::LedgerWriter};
use std::{path::PathBuf, process::Command, sync::atomic::{AtomicU64,Ordering}, time::{Duration,Instant}};

static NEXT:AtomicU64=AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new()->Self {
        let path=std::env::temp_dir().join(format!("locust-termination-receipt-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn child(&self)->Command{
        let mut command=Command::new(std::env::current_exe().unwrap());
        command.args(["--exact","runtime::termination_receipts_tests::job250_termination_peer","--nocapture"])
            .env("LOCUST_JOB250_D1_PEER",&self.0).current_dir(&self.0);
        command
    }
    fn wait_ready(&self) {
        let until=Instant::now()+crate::load_waits::UNDER_LOAD;
        while !self.0.join("ready").exists() {
            assert!(Instant::now()<until,"stand-in never started");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn turn(&self)->Turn{
        Turn{prompt:"Made-up termination witness".into(),folder:self.0.clone(),model:None,effort:None,
            resume:None,mode:Mode::Ask,approvals:None,mission_id:"termination_fixture".into(),run_id:"run_termination_fixture".into()}
    }
}
impl Drop for Fixture{
    fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}
}

#[test]
fn job250_termination_peer(){
    // A test child alone receives this environment. No process-wide mutation.
    let Some(path)=std::env::var_os("LOCUST_JOB250_D1_PEER").map(PathBuf::from) else{return;};
    std::fs::write(path.join("ready"),"ready").unwrap();
    let until=Instant::now()+Duration::from_secs(30);
    while !path.join("release").exists() && Instant::now()<until {
        std::thread::sleep(Duration::from_millis(5));
    }
    if std::env::var_os("LOCUST_JOB250_D1_PROTOCOL").is_some() {
        use std::io::Write;
        println!("{}",serde_json::json!({"method":"turn/completed","params":{"threadId":"fixture-thread","turn":{"id":"fixture-turn","status":"interrupted"}}}));
        std::io::stdout().flush().unwrap();
        while Instant::now()<until {std::thread::sleep(Duration::from_millis(5));}
    }
    std::process::exit(0);
}

struct QueryRefused;
impl QueryRefused {
    fn set(refused:bool)->Self {
        process::refuse_tree_query_for_test(refused);
        Self
    }
}
impl Drop for QueryRefused {
    fn drop(&mut self){process::refuse_tree_query_for_test(false);}
}

fn terminal_receipt(rt:&mut dyn Runtime, fixture:&Fixture, runtime:&str, unconfirmed:bool){
    let store=Store::new(fixture.0.join("native"),fixture.0.join("electron")).unwrap();
    let transfer=fixture.turn();
    let mut writer=LedgerWriter::create_runtime(&store,&transfer.mission_id,&transfer.prompt,
        "account-default","fixture-runtime",runtime,&[],None).unwrap();
    let until=Instant::now()+crate::load_waits::UNDER_LOAD;
    loop {
        assert!(Instant::now()<until,"driver did not emit a terminal receipt");
        let Some(e)=rt.next_event().unwrap() else{continue;};
        if !matches!(e.kind.as_str(),"run.failed"|"run.completed"|"run.cancelled"){continue;}
        assert_eq!(e.payload["process"]["terminationUnconfirmed"],unconfirmed,"{runtime} terminal evidence");
        writer.append(&e.kind,e.payload,e.thread.as_deref()).unwrap();
        let bytes=std::fs::read_to_string(&writer.path).unwrap();
        let last:serde_json::Value=serde_json::from_str(bytes.lines().last().unwrap()).unwrap();
        assert_eq!(last["event"]["payload"]["process"]["terminationUnconfirmed"],unconfirmed,"durable terminal evidence");
        break;
    }
}

macro_rules! road_test{
    ($test:ident,$driver:ty,$runtime:literal)=>{
        #[test]
        fn $test(){
            for (road,unknown) in [("eof",false),("eof",true),("force",true),("transport",true)]{
                let fixture=Fixture::new();
                let mut driver=<$driver>::spawn(&mut fixture.child()).unwrap();
                fixture.wait_ready();
                driver.start(&fixture.turn()).unwrap();
                let _query=QueryRefused::set(unknown);
                if road=="eof"{std::fs::write(fixture.0.join("release"),"release").unwrap();}
                else{driver.terminal_road_for_test(road);}
                terminal_receipt(&mut driver,&fixture,$runtime,unknown);
            }
        }
    }
}
road_test!(job250_copilot_owns_every_terminal_receipt,PrintCopilot,"copilot");
road_test!(job250_cursor_owns_every_terminal_receipt,Cursor,"cursor");
road_test!(job250_muse_owns_every_terminal_receipt,Muse,"muse");
road_test!(job250_agy_owns_every_terminal_receipt,Antigravity,"antigravity");

#[cfg(unix)]
#[test]
fn job250_real_group_is_present_then_absent_after_the_held_root_exits(){
    let fixture=Fixture::new();
    let mut child=process::spawn(&mut fixture.child(),std::process::Stdio::null(),std::process::Stdio::null()).unwrap();
    fixture.wait_ready();
    assert!(!process::actual_group_empty_for_test(child.id()).unwrap());
    assert!(!process::await_owned_tree(&mut child,Duration::ZERO).confirmed);
    std::fs::write(fixture.0.join("release"),"release").unwrap();
    assert!(process::await_owned_tree(&mut child,crate::load_waits::UNDER_LOAD).confirmed);
}

#[test]
fn job250_acp_stop_receipt_follows_the_owned_tree_query(){
    for unknown in [false,true]{
        let fixture=Fixture::new();
        let mut command=Command::new("python3");
        command.arg(concat!(env!("CARGO_MANIFEST_DIR"),"/../scripts/fixtures/m4-acp.py"))
            .arg(if unknown {"stop"} else {"lost"}).current_dir(&fixture.0);
        let mut driver=super::acp::Acp::spawn(&mut command).unwrap();
        let _query=QueryRefused::set(unknown);
        driver.start(&fixture.turn()).unwrap();
        if unknown {driver.stop().unwrap();}
        terminal_receipt(&mut driver,&fixture,"acp",unknown);
    }
}


#[test]
fn job250_codex_local_cancel_receipt_finishes_its_own_server(){
    for road in ["force","transport","protocol"]{
        let fixture=Fixture::new();
        let mut command=fixture.child();
        if road=="protocol"{command.env("LOCUST_JOB250_D1_PROTOCOL","1");}
        let mut driver=super::codex::Codex::spawn(&mut command).unwrap();
        fixture.wait_ready();
        let _query=QueryRefused::set(true);
        driver.terminal_road_for_test(road);
        if road=="protocol"{std::fs::write(fixture.0.join("release"),"release").unwrap();}
        terminal_receipt(&mut driver,&fixture,"codex",true);
    }
}

#[test]
fn job250_claude_stop_keeps_an_unconfirmed_tree_in_its_last_record(){
    let fixture=Fixture::new();
    let mut driver=super::claude::Claude::spawn(&mut fixture.child()).unwrap();
    fixture.wait_ready();
    driver.start(&fixture.turn()).unwrap();
    let _query=QueryRefused::set(true);
    driver.stop().unwrap();
    terminal_receipt(&mut driver,&fixture,"claude",true);
}

#[test]
fn job250_opencode_serve_stop_receipt_does_not_assume_root_is_tree(){
    for unknown in [false,true]{
        let fixture=Fixture::new();
        let mut driver=super::opencode_serve::Serve::new(fixture.child(),std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
        driver.terminal_peer_for_test(&mut fixture.child());
        fixture.wait_ready();
        let _query=QueryRefused::set(unknown);
        driver.expire_stop_for_test();
        terminal_receipt(&mut driver,&fixture,"opencode",unknown);
    }
}
