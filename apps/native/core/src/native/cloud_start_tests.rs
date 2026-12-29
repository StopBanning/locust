//! Cloud is explicitly addressed at the native start boundary. The shared
//! local gate refuses it safely until the remote driver is attached.
use super::*;
use crate::cloud_turn_dispatch::CloudDispatchError;
use std::fs;

struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-native-cloud-start-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        fs::create_dir(root.join("work")).unwrap();
        Self { root }
    }

    fn store(&self) -> Store {
        Store::new(self.root.join("native"), self.root.join("electron")).unwrap()
    }

    fn send(&self) -> Send {
        Send {
            teammate: Teammate {
                id: "tm_fixture".into(), name: "Fixture".into(), role: String::new(),
                runtime: Some("codex".into()), model: Some("synthetic-model".into()), account: None,
                busy: false, runs_in: "ask".into(), folder: Some(self.root.join("work").to_string_lossy().into()),
            },
            conversation: None, prompt: "Do work on the cloud computer".into(), model: Some("synthetic-model".into()),
            effort: None,
        }
    }

    fn no_local_launch(&self, store: &Store) {
        assert_eq!(fs::read_dir(store.ledger_dir().unwrap()).map(|d| d.count()).unwrap_or(0), 0);
        assert!(!self.root.join("called").exists());
        assert!(!self.root.join("native/cloud-turns.json").exists());
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); }
}

struct Policy;
impl Policy {
    fn with(value: Value) -> Self {
        crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState {
            path: "fixture-policy.json".into(), present: true,
            policy: crate::org_policy::parse_policy(&value, &mut |_| {}).unwrap(), error: None,
        }));
        Self
    }
}
impl Drop for Policy {
    fn drop(&mut self) { crate::org_policy::use_policy_on_this_thread(None); }
}

fn refusal(result: Result<Started, CloudDispatchError>) -> String {
    match result {
        Err(CloudDispatchError::RuntimeStartFailed { message }) => message,
        Err(other) => panic!("unexpected cloud refusal {other:?}"),
        Ok(_) => panic!("unattached cloud sent a turn"),
    }
}

#[cfg(unix)]
#[test]
fn a_cloud_send_checks_the_real_native_gates_and_never_falls_through_to_local() {
    const CHILD: &str = "LOCUST_TEST_NATIVE_CLOUD_ADMISSION";
    if let Some(which) = std::env::var_os(CHILD) {
        let f = Fixture::new();
        let store = f.store();
        // An accidental local fallback can only start this fixture, never an
        // installed provider. The marker and ledger would make the test red.
        let fake = Some((PathBuf::from("/bin/sh"), vec![
            "-c".into(), "printf fixture > \"$1\"".into(), "fixture".into(),
            f.root.join("called").to_string_lossy().into(),
        ]));
        let _installed = hooks::install(store.clone(), fake);
        let _free_routes = crate::model_lists::hold_free_routes_for_test(false);
        let _policy = Policy::with(json!({}));
        if which == "off" {
            assert_eq!(refusal(send_cloud(f.send(), Origin::default())), crate::cloud_service::OFF_REASON);
            f.no_local_launch(&store);
            return;
        }
        // Main/index.ts:10094–10095: resolved route and cloud flag cross policy
        // before any prepare; a cloud refusal must not start a local turn.
        {
            let _managed = Policy::with(json!({"cloud": false}));
            let said = refusal(send_cloud(f.send(), Origin::default()));
            assert!(said.contains("Cloud computers and cloud tasks are off.") && said.contains("(cloud in fixture-policy.json)") && said.ends_with("Nothing was started."), "{said}");
        }
        {
            let _managed = Policy::with(json!({"allowedAgents": ["claude"]}));
            let said = refusal(send_cloud(f.send(), Origin::default()));
            assert!(said.contains("(allowedAgents in fixture-policy.json)") && said.ends_with("Nothing was started."), "{said}");
        }
        {
            let _managed = Policy::with(json!({"highestMode": "ask"}));
            let said = refusal(send_cloud(f.send(), Origin { mode: Some(Mode::AcceptEdits), ..Default::default() }));
            assert!(said.contains("(highestMode in fixture-policy.json)") && said.ends_with("Nothing was started."), "{said}");
        }
        {
            let _managed = Policy::with(json!({"monthlyLimitUsd": 10}));
            let at = chrono::Local::now().to_rfc3339();
            let lines = [
                json!({"recordType":"mission.created","metadata":{"missionId":"mission_fixture","runtime":"opencode","model":"provider/model","createdAt":at}}),
                json!({"recordType":"event","event":{"type":"run.completed","occurredAt":at,"sourceAdapter":"opencode","payload":{"usage":{"usd":10.0}}}}),
            ];
            fs::write(f.root.join("electron/mission-ledger/mission_fixture.jsonl"), lines.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
            let said = refusal(send_cloud(f.send(), Origin::default()));
            assert!(said.contains("10.00 USD") && said.contains("(monthlyLimitUsd in fixture-policy.json)") && said.ends_with("Nothing was started."), "{said}");
        }
        // Remove the fixture policy override to open the same common route.
        let _open = Policy::with(json!({}));
        // codex-mission.ts:1952–1962: these routes cannot use this computer.
        let mut wrong_runtime = f.send();
        wrong_runtime.teammate.runtime = Some("cursor".into());
        assert!(refusal(send_cloud(wrong_runtime, Origin::default())).contains("runs OpenCode, Claude Code and Codex teammates for now."));
        assert_eq!(refusal(send_cloud(f.send(), Origin {
            started_by: Some(json!({"kind":"side","of":"mission_fixture","question":1})), ..Default::default()
        })), "A question on the side is asked on this computer, not on your cloud computer.");
        let mut own_model = f.send();
        own_model.model = Some("own-fixture".into());
        assert_eq!(refusal(send_cloud(own_model, Origin::default())), "A model of your own answers from this computer, so it cannot go to your cloud computer. Pick an OpenCode model, or turn Cloud off.");
        assert_eq!(refusal(send_cloud(f.send(), Origin { account: Some(Some("work".into())), ..Default::default() })),
            "Added accounts run on this computer. Choose This PC's sign-in for a cloud turn.");
        // The window may not ask the engine to prepare a copy that no admitted turn owns.
        assert!(matches!(crate::cloud_service::owner_request(crate::cloud_service::Request::Startup), Err(why) if why.contains("unadmitted cloud turns")));
        // Codex-mission.ts:1954–1956, the transport is not attached yet.
        assert_eq!(refusal(send_cloud(f.send(), Origin::default())), "Cloud is not available in this window.");
        f.no_local_launch(&store);
        return;
    }
    let (_, module) = module_path!().split_once("::").unwrap();
    let test = format!("{module}::a_cloud_send_checks_the_real_native_gates_and_never_falls_through_to_local");
    for enabled in [false, true] {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args(["--exact", &test]).env(CHILD, if enabled { "on" } else { "off" }).env_remove("LOCUST_NATIVE_CLOUD");
        if enabled { child.env("LOCUST_NATIVE_CLOUD", "1"); }
        let output = child.output().unwrap();
        let printed = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && printed.contains("1 passed"), "{printed}\n{}", String::from_utf8_lossy(&output.stderr));
    }
}

#[cfg(unix)]
#[test]
fn the_native_cloud_send_prepares_then_records_and_runs_the_ordinary_driver_once() {
    use std::sync::atomic::AtomicUsize;
    const CHILD: &str = "LOCUST_TEST_NATIVE_CLOUD_ROUTE";
    if let Some(which) = std::env::var_os(CHILD) {
        let f = Fixture::new();
        let store = f.store();
        let root = f.root.join("work").canonicalize().unwrap();
        let _installed = hooks::install(store.clone(), Some((PathBuf::from("/bin/sh"), vec!["-c".into(), "exit 99".into()])));
        let _free_routes = crate::model_lists::hold_free_routes_for_test(false);
        let _policy = Policy::with(json!({}));
        let launches = Arc::new(AtomicUsize::new(0));
        let missing = which == "setup";
        let service = if missing { crate::cloud_service::native_fixture_missing_service(&store) }
            else { crate::cloud_service::native_fixture_service(&store, &root, which != "sign-in") };
        if !missing {
            // The synthetic previous ledger and its native cloud receipt agree.
            let mut prior = LedgerWriter::create_runtime_with(&store, "mission_prior", "previous words", "synthetic-model", "codex", "codex", &["app-server".into()], None,
                &json!({"cwd":root,"workspaceId":crate::workspace_settings::workspace_id_for(&root),"mode":"ask","cloudComputer":true})).unwrap();
            prior.append("run.completed", json!({"runtimeThreadId":"prior-thread"}), Some("prior-thread")).unwrap();
            drop(prior);
        }
        let store_launch = store.clone();
        let launch_count = launches.clone();
        let service_store = store.clone();
        let source = root.clone();
        let scenario = which.to_string_lossy().into_owned();
        let ready_file = f.root.join("remote-ready");
        let interrupt_file = f.root.join("remote-interrupt");
        let ready_to_launch = ready_file.clone();
        let interrupt_to_launch = interrupt_file.clone();
        let begun = Arc::new(AtomicUsize::new(0));
        let begins = begun.clone();
        cloud_native::BEGIN.with(|begin| *begin.borrow_mut() = Some(Box::new(move |input, stop, say| {
            begins.fetch_add(1, Ordering::SeqCst);
            if scenario == "settling" { return Err(CloudDispatchError::RuntimeStartFailed { message: "reached the copy".into() }); }
            // The reservation exists, but its new ledger must not exist before prepare.
            assert!(owns(&input.mission_id));
            assert_eq!(input.folder, source);
            let path = service_store.write_path(&input.mission_id).unwrap();
            assert!(!path.exists());
            let launch_count = launch_count.clone();
            let store_launch = store_launch.clone();
            let source = source.clone();
            let scenario = scenario.clone();
            let ready_file = ready_to_launch.clone();
            let interrupt_file = interrupt_to_launch.clone();
            let id = input.mission_id.clone();
            let (moved, stopping) = (scenario == "moved-copy", (scenario == "stop-preparing").then(|| stop.clone()));
            if scenario == "carry-warning" {
                // The checked placement has already finished; the file disappears before the cloud's own read.
                assert!(input.files.contains(&".locust/attachments/NOTES.md".to_owned()));
                fs::remove_file(source.join(".locust/attachments/NOTES.md")).unwrap();
            }
            let prepared = crate::cloud_service::test_begin_native_codex(&service, input, stop, say, Arc::new(move |_, target, _, _, _| {
                assert_eq!(target.dir, "/workspaces/.locust/t_abcdef");
                let ledger = store_launch.write_path(&id).unwrap();
                assert!(fs::read_to_string(ledger).unwrap().contains("mission.created"));
                launch_count.fetch_add(1, Ordering::SeqCst);
                let mut command = Command::new("python3");
                command.args(["-u", "-c", r#"
import json,sys,time
from pathlib import Path
source,scenario,ready,interrupt=sys.argv[1:]
if scenario=="carry-warning": scenario="run"
def emit(v): print(json.dumps(v),flush=True)
for line in sys.stdin:
    v=json.loads(line); m=v.get('method'); p=v.get('params',{})
    if m=='initialized': continue
    if m is None and v.get('id')==900:
        assert v['result']['decision']=='decline'
        emit({'jsonrpc':'2.0','id':901,'method':'item/commandExecution/requestApproval','params':{'threadId':'prior-thread','turnId':'new-turn','itemId':'own-item','command':'echo fixture','cwd':'/workspaces/.locust/t_abcdef'}})
        continue
    if m is None and v.get('id')==901:
        assert v['result']['decision']=='accept'
        emit({'method':'turn/completed','params':{'threadId':'prior-thread','turn':{'id':'new-turn','status':'completed'}}})
        continue
    if m=='initialize': emit({'id':v['id'],'result':{}})
    elif m=='config/read': emit({'id':v['id'],'result':{'config':{}}})
    elif m=='thread/resume':
        assert p['cwd']=='/workspaces/.locust/t_abcdef' and p['threadId']=='prior-thread'
        assert scenario!='approval'
        assert 'locust_browser' not in json.dumps(p) and source not in json.dumps(p)
        emit({'id':v['id'],'result':{'thread':{'id':'prior-thread'}}})
    elif m=='thread/start':
        assert scenario=='approval' and p['cwd']=='/workspaces/.locust/t_abcdef'
        assert 'locust_browser' not in json.dumps(p) and source not in json.dumps(p)
        emit({'id':v['id'],'result':{'thread':{'id':'prior-thread'}}})
    elif m=='thread/goal/get': emit({'id':v['id'],'result':{'goal':None}})
    elif m=='turn/start':
        prompt=p['input'][0]['text']; assert 'Do work on the cloud computer' in prompt and source not in prompt
        # A new remote session has none of the conversation, so it is told what was said; a resumed one already knows.
        assert ('previous words' in prompt)==(scenario=='approval')
        # A project file this run's folder lacks is named where its copy is, in a resumed session and a new one alike.
        assert ('- .locust/attachments/NOTES.md' in prompt)==(scenario in ('run','approval')) and '- NOTES.md' not in prompt
        if scenario=='stop':
            # The admission answer is held until the person has asked to stop.
            Path(ready).write_text('ready')
            deadline=time.monotonic()+30
            while not Path(ready+'.ack').is_file():
                assert time.monotonic()<deadline
                time.sleep(.01)
            # One more receive pass after Stop, before the held answer: an unrelated answer cannot stand for it.
            emit({'id':99999,'result':{}})
        emit({'id':v['id'],'result':{'turn':{'id':'new-turn'}}})
        emit({'method':'turn/started','params':{'threadId':'prior-thread','turn':{'id':'new-turn'}}})
        emit({'method':'item/completed','params':{'threadId':'prior-thread','turnId':'new-turn','item':{'id':'reply','type':'agentMessage','text':'fixture answered on cloud'}}})
        Path(ready).write_text('ready')
        if scenario=='run':
            emit({'method':'turn/completed','params':{'threadId':'prior-thread','turn':{'id':'new-turn','status':'completed'}}})
        elif scenario=='approval':
            emit({'jsonrpc':'2.0','id':900,'method':'item/commandExecution/requestApproval','params':{'threadId':'prior-thread','turnId':'old-turn','itemId':'stale-item','command':'echo stale','cwd':'/workspaces/.locust/t_abcdef'}})
    elif m=='turn/interrupt':
        assert p=={'threadId':'prior-thread','turnId':'new-turn'}
        with Path(interrupt).open('a') as out: out.write('once\n')
        emit({'id':v['id'],'result':{}})
        emit({'method':'turn/completed','params':{'threadId':'prior-thread','turn':{'id':'new-turn','status':'interrupted'}}})
    else: raise RuntimeError(m)
"#]).arg(&source).arg(&scenario).arg(&ready_file).arg(&interrupt_file);
                Codex::spawn_cloud(&mut command, target.dir.clone().into()).map_err(|_| "fake driver could not start".into())
            }));
            // Stop lands, or another computer answers, after the copy was made ready and before anything is recorded.
            if let Some(stop) = stopping { stop.store(true, Ordering::Release); }
            prepared.map(|mut prepared| { if moved { prepared.target.codespace = "another-computer".into(); } prepared })
        })));
        let mut job = f.send();
        if !missing { job.conversation = Some("mission_prior".into()); }
        if which == "origins" {
            // Work this road cannot carry yet is refused before a copy is made ready, never sent without its extra part.
            for origin in [
                Origin { relay: Some(json!({"kind":"relay"})), ..Default::default() },
                Origin { room_history: Some(crate::room_history::RoomHistory { room_name: "Fixture".into(), posts: vec![] }), ..Default::default() },
                Origin { reference_ids: Some(vec!["mission_other".into()]), ..Default::default() },
            ] {
                let mut job = f.send();
                job.conversation = Some("mission_prior".into());
                assert_eq!(refusal(send_cloud(job, Origin { mode: Some(Mode::Ask), ..origin })), "Cloud is not available in this window.");
            }
            assert_eq!(begun.load(Ordering::SeqCst), 0, "a copy was made ready for work that cannot go there");
            assert_eq!(launches.load(Ordering::SeqCst), 0);
            cloud_native::BEGIN.with(|begin| begin.borrow_mut().take());
            return;
        }
        if which == "files" {
            // What the person picked outside the project is copied in, placed where this run reads it and named to the
            // carry; a copy that was never made ready takes the pick's copy away again.
            let project = f.root.join("open-project");
            fs::create_dir(&project).unwrap();
            set_open_folder(&store, &project).unwrap();
            let picked = f.root.join("figure.bin").to_string_lossy().into_owned();
            fs::write(&picked, b"picked").unwrap();
            let seen = Arc::new(Mutex::new(Vec::new()));
            let uncertain = Arc::new(AtomicBool::new(false));
            let (sees, unsure) = (seen.clone(), uncertain.clone());
            cloud_native::BEGIN.with(|begin| *begin.borrow_mut() = Some(Box::new(move |input, _, _| {
                sees.lock().unwrap().push((input.prompt, input.files));
                let message = "reached the copy".into();
                Err(if unsure.load(Ordering::SeqCst) { CloudDispatchError::AdmissionUncertain { message } } else { CloudDispatchError::RuntimeStartFailed { message } })
            })));
            let words = |file: &str| crate::attachments::with_attachments("Read it", &[file.to_owned()]);
            let go = |files: Vec<String>| {
                let mut job = f.send();
                job.prompt = words(&picked);
                job.conversation = Some("mission_prior".into());
                crate::engine_process::cloud_send_loopback(job, Origin { mode: Some(Mode::Ask), picked_files: files, ..Default::default() })
            };
            assert!(refusal(go(vec![])).contains("Attach it again with Cloud computer chosen."));
            assert!(seen.lock().unwrap().is_empty(), "a name nobody picked reached the copy");
            let copy = ".locust/attachments/figure.bin";
            assert_eq!(refusal(go(vec![picked.clone()])), "reached the copy");
            assert_eq!(*seen.lock().unwrap(), [(words(copy), vec![copy.to_owned()])]);
            assert_eq!(fs::read(root.join(copy)).unwrap(), b"picked", "the run's own folder has it");
            assert!(!project.join(copy).exists(), "a refused start leaves no copy in the project");
            uncertain.store(true, Ordering::SeqCst);
            assert!(matches!(go(vec![picked.clone()]), Err(CloudDispatchError::AdmissionUncertain { .. })));
            assert_eq!(fs::read(project.join(copy)).unwrap(), b"picked", "one that may have started keeps what it names");
            fs::remove_file(&picked).unwrap();
            assert!(refusal(go(vec![picked.clone()])).ends_with("Nothing was started."));
            assert_eq!(seen.lock().unwrap().len(), 2);
            cloud_native::BEGIN.with(|begin| begin.borrow_mut().take());
            return;
        }
        if which == "settling" {
            // The earlier turn's receipt still says Working. Only its own known ending, still being counted, lets a reply through.
            let receipts = store.root().join("cloud-turns.json");
            let working = fs::read_to_string(&receipts).unwrap().replace(r#""state":"none""#, r#""state":"working""#);
            fs::write(&receipts, working).unwrap();
            assert_eq!(crate::cloud_turns::recorded_state(&receipts, "mission_prior"), Some(crate::cloud_turns::CloudTurnState::Working));
            let again = || { let mut job = f.send(); job.conversation = Some("mission_prior".into()); refusal(send_cloud(job, Origin { mode: Some(Mode::Ask), ..Default::default() })) };
            assert_eq!(again(), "The preceding cloud turn's ending has not been confirmed.");
            assert_eq!(begun.load(Ordering::SeqCst), 0);
            let ending = cloud_native::Settling::begin("mission_prior");
            assert_eq!(again(), "reached the copy");
            drop(ending);
            assert_eq!(again(), "The preceding cloud turn's ending has not been confirmed.");
            assert_eq!(begun.load(Ordering::SeqCst), 1);
            cloud_native::BEGIN.with(|begin| begin.borrow_mut().take());
            return;
        }
        if which == "busy-elsewhere" {
            // The newest turn is still going in the other app, which holds no slot here.
            fs::write(f.root.join("electron/mission-ledger/mission_elsewhere.jsonl"), format!("{}\n", json!({"schemaVersion":27,"recordType":"mission.created",
                "metadata":{"missionId":"mission_elsewhere","prompt":"still going","runtime":"codex","model":"synthetic-model","mode":"ask","createdAt":chrono::Utc::now().to_rfc3339()}}))).unwrap();
            job.conversation = Some("mission_elsewhere".into());
            assert_eq!(refusal(send_cloud(job, Origin { mode: Some(Mode::Ask), ..Default::default() })), "A turn is still running in that conversation. Wait for it or stop it first.");
            assert_eq!(begun.load(Ordering::SeqCst), 0);
            cloud_native::BEGIN.with(|begin| begin.borrow_mut().take());
            return;
        }
        if which == "run" || which == "approval" || which == "carry-warning" {
            let project = f.root.join("open-project");
            fs::create_dir(&project).unwrap();
            fs::write(project.join("NOTES.md"), "notes").unwrap();
            set_open_folder(&store, &project).unwrap();
            job.prompt = crate::attachments::with_attachments(&job.prompt, &["NOTES.md".into()]);
        }
        let answer = crate::engine_process::cloud_send_loopback(job, Origin { mode: Some(if which=="approval" { Mode::ApproveEach } else { Mode::Ask }), window_send_id: Some("fixture-send".into()), ..Default::default() });
        if missing || which == "sign-in" {
            if missing { assert!(matches!(answer, Err(CloudDispatchError::CloudSetupNeeded { .. }))); }
            else { assert!(matches!(answer, Err(CloudDispatchError::CloudSignInNeeded { .. }))); }
            assert_eq!(launches.load(Ordering::SeqCst),0);
            assert_eq!(fs::read_dir(store.ledger_dir().unwrap()).map(|dir| dir.count()).unwrap_or(0),usize::from(!missing));
            assert!(running_ids().is_empty());
            cloud_native::BEGIN.with(|begin| begin.borrow_mut().take());
            return;
        }
        if which == "moved-copy" || which == "stop-preparing" {
            assert!(matches!(answer, Err(CloudDispatchError::AdmissionUncertain { .. })), "a prepared copy is a receipt: never called unsent");
            assert_eq!(launches.load(Ordering::SeqCst), 0, "no agent starts on it");
            assert_eq!(fs::read_dir(store.ledger_dir().unwrap()).unwrap().count(), 1, "only the earlier turn is recorded");
            assert!(running_ids().is_empty());
            cloud_native::BEGIN.with(|begin| begin.borrow_mut().take());
            return;
        }
        let started = answer.unwrap();
        let id = started.turn.unwrap();
        assert_eq!(started.conversation_id, "mission_prior");
        let deadline = Instant::now() + Duration::from_secs(30);
        if which == "stop" || which == "quit" {
            while !ready_file.is_file() {
                assert!(Instant::now() < deadline,"the remote stand-in did not receive the turn");
                std::thread::yield_now();
            }
            if which == "stop" {
                stop("mission_prior").unwrap();
                fs::write(format!("{}.ack", ready_file.display()), "stop requested").unwrap();
            }
            else { shutdown_in_background_for(Duration::from_secs(8)); wait_for_shutdown(); assert!(shutdown_receipt().is_ok()); }
        }
        if which == "approval" {
            let card = loop {
                let waiting = waiting_approvals_for(&id);
                if !waiting.is_empty() {
                    assert_eq!(waiting.len(),1);
                    break waiting.into_iter().next().unwrap();
                }
                assert!(Instant::now() < deadline,"the real cloud approval never reached the channel");
                std::thread::yield_now();
            };
            assert_eq!(card.mission_id,id);
            assert_eq!(card.cwd.as_deref(),Some("/workspaces/.locust/t_abcdef"));
            assert!(card.summary.contains("echo fixture") || card.detail.contains("echo fixture"));
            decide_approval(&card.approval_id,Decision::ApproveOnce,None).unwrap();
        }
        while TURN_THREADS.load(Ordering::SeqCst) > 0 {
            assert!(Instant::now() < deadline, "The fake native cloud turn never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        if which == "run" {
            let mut duplicate = f.send();
            duplicate.conversation = Some("mission_prior".into());
            assert!(matches!(crate::engine_process::cloud_send_loopback(duplicate, Origin {
                mode:Some(Mode::Ask), window_send_id:Some("fixture-send".into()), ..Default::default()
            }),Err(CloudDispatchError::AdmissionUncertain{..})), "the exact send marker must never mint a second mission");
            // Its record alone says the same, should the cloud receipt be lost.
            fs::copy(store.electron().join("cloud-turns.json"), store.root().join("cloud-turns.json")).unwrap();
            let before = begun.load(Ordering::SeqCst);
            let mut duplicate = f.send();
            duplicate.conversation = Some("mission_prior".into());
            assert!(matches!(send_cloud(duplicate, Origin { mode:Some(Mode::Ask), window_send_id:Some("fixture-send".into()), ..Default::default() }),
                Err(CloudDispatchError::AdmissionUncertain{..})));
            assert_eq!(begun.load(Ordering::SeqCst), before);
        }
        cloud_native::BEGIN.with(|begin| begin.borrow_mut().take());
        assert_eq!(launches.load(Ordering::SeqCst), 1);
        let record = fs::read_to_string(store.write_path(&id).unwrap()).unwrap();
        assert!(record.contains("fixture-send"));
        if which == "carry-warning" {
            let warning = "1 file did not reach the cloud computer: NOTES.md could not be read.";
            assert_eq!(record.matches(warning).count(), 1, "{record}");
            let visible = crate::ledger::read_transcript(store.write_path(&id).unwrap());
            assert_eq!(visible.items.iter().filter(|item| matches!(item, crate::ledger::Item::Note { level, text } if level=="warning" && text==warning)).count(), 1);

        }
        assert!(!record.contains("codespace ssh"));
        let state = crate::cloud_turns::recorded_state(&store.root().join("cloud-turns.json"), &id);
        if which == "quit" {
            assert!(!interrupt_file.exists(),"quitting must not send the remote Stop");
            assert!(!record.contains("run.cancelled") && !record.contains("run.completed") && !record.contains("run.failed"));
            assert_eq!(state,Some(crate::cloud_turns::CloudTurnState::Working));
        } else if which == "stop" {
            assert_eq!(fs::read_to_string(interrupt_file).unwrap(),"once\n");
            assert!(record.contains("run.cancelled"));
            assert_ne!(state,Some(crate::cloud_turns::CloudTurnState::Working));
        } else {
            assert!(record.contains("fixture answered on cloud") && record.contains("run.completed") && record.contains("fixture-send"));
            assert_ne!(state,Some(crate::cloud_turns::CloudTurnState::Working));
        }
        assert!(!owns(&id));
        return;
    }
    let (_, module) = module_path!().split_once("::").unwrap();
    let test = format!("{module}::the_native_cloud_send_prepares_then_records_and_runs_the_ordinary_driver_once");
    for which in ["setup","sign-in","origins","files","settling","busy-elsewhere","moved-copy","stop-preparing","run","carry-warning","stop","quit","approval"] {
        let output = Command::new(std::env::current_exe().unwrap()).args(["--exact", &test]).env(CHILD,which).env("LOCUST_NATIVE_CLOUD","1").output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"), "{which}: {}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    }
}

#[cfg(unix)]
#[path = "cloud_claude_tests.rs"]
mod cloud_claude_tests;
