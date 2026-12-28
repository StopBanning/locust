use super::*;
use crate::runtime::test_support::reader_check;
use crate::{
    approval::{Channel, Mode},
    ledger_write::LedgerWriter,
    store::Store,
};
use serde_json::json;
use std::{
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            ".m4-kilo-{}-{}-{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn fixture() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/..")).join("scripts/fixtures/m4-kilo-acp.py")
}
fn drive(rt: &mut Kilo, writer: &mut LedgerWriter) -> Vec<Event> {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut events = vec![];
    loop {
        assert!(Instant::now() < deadline, "Kilo fake timed out");
        if let Some(e) = rt.next_event().unwrap() {
            let terminal = matches!(
                e.kind.as_str(),
                "run.completed" | "run.failed" | "run.cancelled"
            );
            writer
                .append(&e.kind, e.payload.clone(), e.thread.as_deref())
                .unwrap();
            events.push(e);
            if terminal {
                break;
            }
        }
    }
    events
}

#[test]
fn kilo_model_and_mode_defaults() {
    assert_eq!(model_for_run(None), AUTO_FREE_MODEL);
    assert_eq!(model_for_run(Some("account-default")), AUTO_FREE_MODEL);
    assert_eq!(model_for_run(Some("  ")), AUTO_FREE_MODEL);
    assert_eq!(model_for_run(Some("kilo/custom")), "kilo/custom");
    assert_eq!(session_mode(Mode::Ask), "ask");
    assert_eq!(session_mode(Mode::Plan), "ask");
    assert_eq!(session_mode(Mode::AcceptEdits), "code");
    assert_eq!(session_mode(Mode::ApproveEach), "code");
    assert_eq!(session_mode(Mode::Auto), "code");
    let env = isolation_env(Path::new("/tmp/kilo-home"));
    assert!(
        env.iter()
            .any(|(k, v)| k == "KILO_CONFIG_DIR" && v == "/tmp/kilo-home")
    );
    assert!(env.iter().any(|(k, _)| k == "KILO_DISABLE_PROJECT_CONFIG"));
}

#[test]
fn kilo_acp_defaults_to_auto_free_and_rejects_without_host_cards() {
    let temp = Temp::new();
    let store = Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    std::fs::write(store.electron().join("sentinel"), "untouched").unwrap();
    let mut command = Command::new("python3");
    command
        .arg(fixture())
        .arg("acp")
        .arg("success")
        .current_dir(&temp.0);
    let mut rt = Kilo::spawn(&mut command).unwrap();
    let turn = Turn {
        prompt: "Synthetic Kilo prompt".into(),
        folder: temp.0.clone(),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::ApproveEach,
        approvals: Some(Channel::new()),
        mission_id: "kilo_acp".into(),
        run_id: "run_kilo_acp".into(),
    };
    let mut writer = LedgerWriter::create_runtime(
        &store,
        "kilo_acp",
        &turn.prompt,
        AUTO_FREE_MODEL,
        "fake-kilo",
        "kilo",
        &[],
        None,
    )
    .unwrap();
    rt.start(&turn).unwrap();
    let events = drive(&mut rt, &mut writer);
    assert_eq!(events.last().unwrap().kind, "run.completed");
    assert!(
        events
            .iter()
            .any(|e| e.kind == "message.delta" && e.payload["text"] == "Kilo says hi.")
    );
    assert!(events.iter().any(|e| e.kind == "tool.failed"));
    assert!(Channel::new().waiting().is_empty());
    assert_eq!(
        std::fs::read_to_string(store.electron().join("sentinel")).unwrap(),
        "untouched"
    );
    let ledger = std::fs::read_to_string(&writer.path).unwrap();
    // What was thought is the thinking step's own words (acp-events.test.ts), never a message.
    assert!(events.iter().any(|e| e.kind == "step.completed" && e.payload["message"] == "RAW_REASONING_MUST_NOT_SURVIVE"));
    assert!(!events.iter().any(|e| e.kind == "message.delta" && e.payload.to_string().contains("RAW_REASONING")));
    assert!(!ledger.contains("mission.approval"));
    reader_check(&store, "kilo_acp", "completed");
}

#[test]
fn kilo_auto_allows_without_a_card() {
    let temp = Temp::new();
    let store = Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let mut command = Command::new("python3");
    command
        .arg(fixture())
        .arg("acp")
        .arg("auto")
        .current_dir(&temp.0);
    let mut rt = Kilo::spawn(&mut command).unwrap();
    let turn = Turn {
        prompt: "Auto Kilo".into(),
        folder: temp.0.clone(),
        model: Some("kilo/custom".into()),
        effort: None,
        resume: None,
        mode: Mode::Auto,
        approvals: None,
        mission_id: "kilo_auto".into(),
        run_id: "run_kilo_auto".into(),
    };
    let mut writer = LedgerWriter::create_runtime(
        &store,
        "kilo_auto",
        &turn.prompt,
        "kilo/custom",
        "fake-kilo",
        "kilo",
        &[],
        None,
    )
    .unwrap();
    rt.start(&turn).unwrap();
    let events = drive(&mut rt, &mut writer);
    assert_eq!(events.last().unwrap().kind, "run.completed");
    assert!(events.iter().any(|e| e.kind == "tool.completed"));
    reader_check(&store, "kilo_auto", "completed");
}

#[test]
fn kilo_sets_model_before_mode() {
    let temp = Temp::new();
    let store = Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let mut command = Command::new("python3");
    command
        .arg(fixture())
        .arg("acp")
        .arg("order")
        .current_dir(&temp.0);
    let mut rt = Kilo::spawn(&mut command).unwrap();
    let turn = Turn {
        prompt: "Order".into(),
        folder: temp.0.clone(),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::Ask,
        approvals: None,
        mission_id: "kilo_order".into(),
        run_id: "run_kilo_order".into(),
    };
    let mut writer = LedgerWriter::create_runtime(
        &store,
        "kilo_order",
        &turn.prompt,
        AUTO_FREE_MODEL,
        "fake-kilo",
        "kilo",
        &[],
        None,
    )
    .unwrap();
    rt.start(&turn).unwrap();
    let events = drive(&mut rt, &mut writer);
    assert_eq!(events.last().unwrap().kind, "run.completed");
}

#[test]
fn kilo_teammate_uses_native_driver() {
    let t = Temp::new();
    let store = Store::new(t.0.join("native"), t.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let _guard = crate::native::hooks::install(
        store.clone(),
        Some((
            "python3".into(),
            vec![
                fixture().to_string_lossy().into_owned(),
                "acp".into(),
                "success".into(),
            ],
        )),
    );
    let team = crate::native::parse_roster(
        &json!({"schemaVersion":1,"teammates":[{"teammateId":"k1","name":"Kilo","role":"Custom","roleTitle":"Test","hue":"lime","createdAt":"2026-11-09T12:00:00Z","folder":t.0,"route":{"runtime":"kilo","model":"account-default","mode":"ask"}}]}).to_string(),
    )
    .unwrap();
    assert!(crate::native::supported(&team[0]));
    let started = crate::native::send(crate::native::Send {
        teammate: team[0].clone(),
        conversation: None,
        prompt: "Synthetic Kilo prompt".into(),
        model: None,
        effort: None,
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while crate::native::owns(&started.conversation_id) {
        assert!(Instant::now() < deadline);
        // Kilo must not raise a Locust approval card.
        assert!(crate::native::waiting_approvals_for(&started.conversation_id).is_empty());
        std::thread::sleep(Duration::from_millis(10));
    }
    let ledger = std::fs::read_to_string(
        store
            .ledger_dir()
            .unwrap()
            .join(format!("{}.jsonl", started.conversation_id)),
    )
    .unwrap();
    assert!(ledger.contains("run.completed"));
    assert!(!ledger.contains("mission.approval"));
    assert!(ledger.contains(AUTO_FREE_MODEL));
    assert_eq!(
        crate::native::prior_of(&started.conversation_id)
            .unwrap()
            .thread
            .as_deref(),
        Some("s1")
    );
}

#[test]
#[ignore = "real Kilo one-line turn; requires LOCUST_REAL_KILO=1 and kilo on PATH"]
fn real_kilo_one_line() {
    assert_eq!(
        std::env::var("LOCUST_REAL_KILO").ok().as_deref(),
        Some("1"),
        "set LOCUST_REAL_KILO=1 to run this real test"
    );
    let t = Temp::new();
    let store = Store::new(t.0.join("native"), t.0.join("electron")).unwrap();
    std::fs::create_dir_all(store.electron()).unwrap();
    let (home, _) = conversation_home(&store, "real_kilo").unwrap();
    let mut command = crate::runtime::kilo::command(&t.0, &store, &home).unwrap();
    command.current_dir(&t.0);
    let model = model_for_run(None);
    let mut writer = LedgerWriter::create_runtime(
        &store,
        "real_kilo",
        "Reply with OK only.",
        &model,
        &command.get_program().to_string_lossy(),
        "kilo",
        &command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        None,
    )
    .unwrap();
    let mut rt = Kilo::spawn(&mut command).unwrap();
    rt.start(&Turn {
        prompt: "Reply with OK only.".into(),
        folder: t.0.clone(),
        model: Some(model),
        effort: None,
        resume: None,
        mode: Mode::Ask,
        approvals: None,
        mission_id: "real_kilo".into(),
        run_id: "run_real_kilo".into(),
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        assert!(Instant::now() < deadline);
        if let Some(e) = rt.next_event().unwrap() {
            writer
                .append(&e.kind, e.payload, e.thread.as_deref())
                .unwrap();
            if e.kind.starts_with("run.") && e.kind != "run.started" {
                assert_eq!(e.kind, "run.completed");
                break;
            }
        }
    }
}

#[test]
fn a_conversation_keeps_one_kilo_folder_in_the_profile_named_for_it() {
    let temp = Temp::new();
    let store = Store::new(temp.0.join("native"), temp.0.join("electron")).unwrap();
    let (first, made) = conversation_home(&store, "mission_a").unwrap();
    assert!(made);
    std::fs::write(first.join("kilo.db"), "s1").unwrap();
    let (again, made) = conversation_home(&store, "mission_a").unwrap();
    assert_eq!((first.clone(), made), (again, false));
    assert_eq!(std::fs::read_to_string(first.join("kilo.db")).unwrap(), "s1");
    assert!(first.ends_with("kilo-conversations/mission_a"));
    assert_ne!(conversation_home(&store, "mission_b").unwrap().0, first);
    // A name that is not a turn's id names no folder.
    assert!(conversation_home(&store, "../elsewhere").is_err());
    for (_, v) in isolation_env(&first)
        .iter()
        .filter(|(k, _)| k.starts_with("XDG_") || k == "KILO_CONFIG_DIR")
    {
        assert!(std::path::Path::new(v).starts_with(store.check(store.root()).unwrap()));
    }
}

#[test]
fn job250_kilo_unknown_listener_and_startup_exit_are_not_confirmed_or_retried(){
    for listener in [true,false]{
        struct Restore;
        impl Drop for Restore{
            fn drop(&mut self){
                super::super::acp::LISTENING_FAILS.with(|v|v.set(false));
                super::super::acp::LISTEN_CONFIRM_UNKNOWN.with(|v|v.set(false));
                super::super::acp::EXIT_CONFIRM_UNKNOWN.with(|v|v.set(false));
            }
        }
        let _restore=Restore;
        let temp=Temp::new();
        let flag=temp.0.join("crash-once");
        let mut command=Command::new("python3");
        command.arg(fixture()).arg("acp").arg("crash-once").env("LOCUST_KILO_CRASH_FLAG",&flag).current_dir(&temp.0);
        let mut rt=Kilo::spawn(&mut command).unwrap();
        let turn=Turn{prompt:"Synthetic Kilo prompt".into(),folder:temp.0.clone(),model:None,effort:None,resume:None,
            mode:Mode::Ask,approvals:None,mission_id:"fixture-kilo".into(),run_id:"fixture-kilo-run".into()};
        let store=Store::new(temp.0.join("native"),temp.0.join("electron")).unwrap();
        let mut writer=LedgerWriter::create_runtime(&store,&turn.mission_id,&turn.prompt,AUTO_FREE_MODEL,"fake-kilo","kilo",&[],None).unwrap();
        super::super::acp::LISTEN_STOPPED.with(|v|v.set(None));
        super::super::acp::EXIT_CONFIRMED.with(|v|v.set(None));
        super::super::acp::LISTENING_FAILS.with(|v|v.set(listener));
        super::super::acp::LISTEN_CONFIRM_UNKNOWN.with(|v|v.set(listener));
        super::super::acp::EXIT_CONFIRM_UNKNOWN.with(|v|v.set(!listener));
        rt.start(&turn).unwrap();
        let events=drive(&mut rt,&mut writer);
        let end=events.last().unwrap();
        assert_eq!(end.kind,"run.failed");
        assert_eq!(end.payload["process"]["terminationUnconfirmed"],true);
        let code=if listener{"kilo.process-start-failed"}else{"kilo.termination-unconfirmed"};
        let note=events.iter().find(|e|e.payload["code"]==code).unwrap();
        assert_eq!(note.payload["attempts"],1);
        assert_eq!(flag.exists(),!listener);
        if listener {assert_eq!(super::super::acp::LISTEN_STOPPED.with(std::cell::Cell::get),Some(true));}
        else {assert_eq!(super::super::acp::EXIT_CONFIRMED.with(std::cell::Cell::get),Some(true));}
    }
}

#[test]
fn a_stop_before_kilo_started_is_a_stop_and_no_error() {
    let temp = Temp::new();
    let mut rt = Kilo::spawn(&mut Command::new("never-started")).unwrap().with_cancel(Arc::new(AtomicBool::new(true)));
    rt.start(&Turn {
        prompt: "Stop".into(),
        folder: temp.0.clone(),
        model: None,
        effort: None,
        resume: None,
        mode: Mode::Ask,
        approvals: None,
        mission_id: "kilo_stop".into(),
        run_id: "run_kilo_stop".into(),
    })
    .unwrap();
    let mut kinds = vec![];
    while let Some(event) = rt.next_event().unwrap() {
        kinds.push(event.kind);
    }
    assert!(!kinds.iter().any(|kind| kind == "adapter.diagnostic"), "{kinds:?}");
    assert_eq!(kinds.last().map(String::as_str), Some("run.cancelled"));
}
