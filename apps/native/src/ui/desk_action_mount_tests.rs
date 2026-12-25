// Included in phone_section's mounted tests. These requests go through the
// actual paired browser, encrypted relay frame and registered DeskHost,
// replacing only the engine port; no process-wide engine install.

#[derive(Debug, PartialEq, Eq)]
enum BrowserAction {
    Start(String, String, std::path::PathBuf),
    Follow(String,String,String,std::path::PathBuf),
    Stop(String),
    Decide(String, locust_core::approval::Decision),
    Undo(String),
    Resume(String,String,String,Option<String>,std::path::PathBuf),
}

struct BrowserEngine {
    store: locust_core::store::Store,
    calls: Mutex<Vec<BrowserAction>>,
    send_gate: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
    lost_stop: std::sync::atomic::AtomicBool,
    accept_follow: std::sync::atomic::AtomicBool,
}

impl BrowserEngine {
    fn new(store: locust_core::store::Store) -> Arc<Self> {
        Arc::new(Self {
            store, calls: Mutex::default(), send_gate: Mutex::default(),
            lost_stop: std::sync::atomic::AtomicBool::new(false),
            accept_follow: std::sync::atomic::AtomicBool::new(false),
        })
    }
}

impl locust_core::engine_api::EngineApi for BrowserEngine {
    fn send(&self, send: locust_core::native::Send, origin: locust_core::native::Origin)
        -> Result<locust_core::engine::Started, String>
    {
        use serde_json::json;
        if !self.accept_follow.load(std::sync::atomic::Ordering::Acquire) {
            assert!(send.conversation.is_none());
        }
        let conversation=send.conversation.clone();
        let folder = origin.folder.clone().expect("the window's chosen project");
        let mode = origin.mode.expect("the browser's requested mode");
        let action=if let Some(id)=&conversation {
            BrowserAction::Follow(id.clone(),send.teammate.id,send.prompt.clone(),folder)
        } else { BrowserAction::Start(send.teammate.id,send.prompt.clone(),folder) };
        self.calls.lock().unwrap().push(action);
        if let Some((entered, release)) = self.send_gate.lock().unwrap().take() {
            entered.send(()).unwrap();
            release.recv_timeout(Duration::from_secs(30)).expect("release the held engine");
        }
        let mission = "m_paired_desk_turn";
        let mut extra=json!({"mode":mode.as_str(), "sandbox":mode.sandbox(),
            "peerDeliveryFailed":false, "receivedPeerCount":0});
        if let Some(previous)=&conversation {
            extra["continuesFrom"]=json!({"missionId":previous,"checkpointEpoch":1,"reason":"follow-up","runtimeThreadId":"fixture-session"});
        }
        let mut writer = locust_core::ledger_write::LedgerWriter::create_runtime_with(
            &self.store, mission, &send.prompt, "actual-model", "fixture", "codex", &[], None,
            &extra,
        ).unwrap();
        writer.append("message.delta",json!({"itemId":"reply","operation":"replace",
            "text":"The paired answer","final":true,"evidence":{"runtimeEventType":"fixture","redacted":true}}),None).unwrap();
        Ok(locust_core::engine::Started {
            conversation_id: conversation.unwrap_or_else(||mission.into()), mode: mode.as_str().into(), turn: Some(mission.into()),
        })
    }

    fn stop(&self, _: &str) -> Result<String, String> {
        panic!("the browser's exact run is not a conversation alias")
    }
    fn stop_mission(&self, mission: &str) -> Result<String, String> {
        self.calls.lock().unwrap().push(BrowserAction::Stop(mission.into()));
        if self.lost_stop.load(std::sync::atomic::Ordering::Acquire) {
            return Err("Locust's engine did not answer: fixture lost the receipt".into());
        }
        Ok("Stop requested".into())
    }
    fn decide(&self, id: &str, decision: locust_core::approval::Decision, reason: Option<String>) -> Result<(),String> {
        assert!(reason.is_none());
        self.calls.lock().unwrap().push(BrowserAction::Decide(id.into(),decision));
        Ok(())
    }
    fn answer(&self, _: &str, _: Vec<(String,Vec<String>)>) -> Result<(),String> { panic!("not a question-card answer") }
    fn save_rule_and_decide(&self, _: &locust_core::approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(),String> {
        panic!("a browser cannot save an approval rule")
    }
    fn owns(&self, _: &str) -> bool { false }
    fn running(&self) -> Vec<String> { vec![] }
    fn waiting(&self) -> Vec<locust_core::approval::Request> { vec![] }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String,Option<String>,String),String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { vec![] }
    fn undo_recorded_turn(&self,run:&str)->Result<serde_json::Value,String>{
        self.calls.lock().unwrap().push(BrowserAction::Undo(run.into()));
        Ok(serde_json::json!({"kind":"undone","at":"2026-01-01T00:00:00Z","restored":["note.txt"],"leftAlone":[]}))
    }
    fn resume_recorded(&self,r:locust_core::native::ResumeRequest)->Result<serde_json::Value,String>{
        self.calls.lock().unwrap().push(BrowserAction::Resume(r.mission,r.runtime,r.mode,r.effort,r.folder));
        Ok(serde_json::json!({"ok":false,"error":{"code":"HANDOFF_REFUSED","message":"Fixture refused Resume"}}))
    }
}

fn job219_browser_action_window(store: locust_core::store::Store, relay: &FakeRelay,
    engine: Arc<BrowserEngine>, project: &std::path::Path) -> Box<rune::Runtime<State>>
{
    let mut rt = Box::new(headless_phone_window(store, relay));
    rt.update(|s,_| {
        s.home.folder_path = Some(project.to_string_lossy().into_owned());
        s.phone_anywhere_link.desk_reads.lock().unwrap().action_engine = Some(engine);
    });
    click_key(&mut rt, "phone-switch");
    pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_| {mirror_desk(s);});
    rt
}

fn job219_request(id: &str, channel: &str, body: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"kind":"call","id":id,"channel":channel,
        "args":serde_json::json!([body]).to_string()})
}

// main/index.ts:10244–10308, 10991–11014, 3887–3919; desk-host.ts:106–122.
// No action before taking the window; after a real browser takes it, the
// same registered engine roads admit, stop and decide once, by exact id.
#[test]
fn job219_desk_actions_mount_send_stop_and_approval_from_the_paired_browser() {
    use serde_json::json;
    let (root, store) = temp_store("desk-paired-actions");
    let project = root.0.join("project");
    std::fs::create_dir(&project).unwrap();
    let project = project.canonicalize().unwrap();
    store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[{
        "teammateId":"t_fixture","name":"Fixture teammate","hue":"lime",
        "role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z",
        "route":{"runtime":"codex","model":"account-default","mode":"ask"}}],
        "missionOwners":{},"settings":{}})).unwrap();
    let relay=FakeRelay::new();
    let engine=BrowserEngine::new(store.clone());
    let mut rt=job219_browser_action_window(store,&relay,engine.clone(),&project);
    let browser=pair_desk_browser(&mut rt,&relay);
    let start=json!({"teammateId":"t_fixture","prompt":"Check the plan","mode":"ask"});
    let stop=json!({"runId":"run_m_paired_desk_turn"});
    let decide=json!({"approvalId":"ap_paired","decision":"approve-once"});
    let request=job219_request;
    desk_frame(&relay,&browser,1,json!([
        request("untaken-start","codex-mission:start",start.clone()),
        request("untaken-stop","codex-mission:cancel",stop.clone()),
        request("untaken-decide","mission-approval:decide",decide.clone())
    ]));
    pump_until(&mut rt,"refused inactive browser",|_|job219_desk_answer(&relay,&browser,"untaken-decide").is_some());
    for id in ["untaken-start","untaken-stop","untaken-decide"] {
        assert_eq!(job219_desk_answer(&relay,&browser,id).unwrap()["refused"],true);
    }
    assert!(engine.calls.lock().unwrap().is_empty());
    desk_frame(&relay,&browser,2,json!([{"kind":"take","id":"take-actions"}]));
    pump_until(&mut rt,"active paired browser",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-actions").is_some());

    let (entered,heard)=std::sync::mpsc::channel();
    let (release,wait)=std::sync::mpsc::channel();
    *engine.send_gate.lock().unwrap()=Some((entered,wait));
    std::thread::scope(|scope|{
        let held=scope.spawn(||desk_frame(&relay,&browser,3,json!([
            request("start","codex-mission:start",start.clone())
        ])));
        heard.recv_timeout(Duration::from_secs(30)).expect("registered send reached its engine");
        assert!(job219_desk_answer(&relay,&browser,"start").is_none());
        // The browser owns the window; its ordinary mounted frame/key road
        // stays responsive while the browser's worker waits for admission.
        rt.key(rune::Key::Tab.into());
        rt.frame(0.05);
        assert!(rt.state.elsewhere_cover.covered);
        release.send(()).unwrap();
        held.join().unwrap();
    });
    pump_until(&mut rt,"admitted browser send",|_|job219_desk_answer(&relay,&browser,"start").is_some());
    let answer=job219_read_value(&relay,&browser,"start");
    assert_eq!(answer["ok"],true,"{answer}");
    assert_eq!(answer["data"]["runId"],"run_m_paired_desk_turn");
    assert_eq!(answer["data"]["missionId"],"m_paired_desk_turn");
    assert_eq!(answer["data"]["model"],"actual-model");
    desk_frame(&relay,&browser,4,json!([
        request("stop","codex-mission:cancel",stop),
        request("always","mission-approval:decide",json!({"approvalId":"ap_paired","decision":"approve-always"})),
        request("decide","mission-approval:decide",decide)
    ]));
    pump_until(&mut rt,"stop and approval answers",|_|job219_desk_answer(&relay,&browser,"decide").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"stop"),json!({"ok":true,"data":{"runId":"run_m_paired_desk_turn","state":"cancellation-requested"}}));
    assert_eq!(job219_desk_answer(&relay,&browser,"always").unwrap()["refused"],true);
    assert_eq!(job219_read_value(&relay,&browser,"decide"),json!({"ok":true}));
    assert_eq!(*engine.calls.lock().unwrap(),vec![
        BrowserAction::Start("t_fixture".into(),"Check the plan".into(),project),
        BrowserAction::Stop("m_paired_desk_turn".into()),
        BrowserAction::Decide("ap_paired".into(),locust_core::approval::Decision::ApproveOnce)
    ]);
}

// renderer/src/desk-remote.ts:188–203 (a sent call whose answer went away
// is not queued again). A different sealed frame carrying the same call
// id must not execute the unknown Stop a second time.
#[test]
fn job219_desk_actions_mount_unknown_stop_is_not_replayed_in_a_new_frame() {
    use serde_json::json;
    let (root,store)=temp_store("desk-paired-unknown");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();
    let relay=FakeRelay::new();let engine=BrowserEngine::new(store.clone());
    engine.lost_stop.store(true,std::sync::atomic::Ordering::Release);
    let mut rt=job219_browser_action_window(store,&relay,engine.clone(),&project);
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take-unknown"}]));
    pump_until(&mut rt,"active paired browser",|s|s.elsewhere_cover.covered);
    let stop=job219_request("lost-stop","codex-mission:cancel",json!({"runId":"run_m_paired_desk_turn"}));
    desk_frame(&relay,&browser,2,json!([stop.clone()]));
    pump_until(&mut rt,"unknown stop receipt",|_|job219_desk_answer(&relay,&browser,"lost-stop").is_some());
    let answer=job219_desk_answer(&relay,&browser,"lost-stop").unwrap();
    assert_eq!(answer["ok"],false,"{answer}");
    assert_ne!(answer["refused"],true,"a lost answer is not a definite refusal");
    assert!(answer["message"].as_str().unwrap().contains("could not be confirmed"),"{answer}");
    // A distinct q value rules out the relay's existing frame replay guard.
    // This request is held by its own call id, not by that sequence number.
    desk_frame(&relay,&browser,3,json!([stop]));
    pump_until(&mut rt,"duplicate call refusal",|_|told_desk(&relay,&browser,0).iter().flat_map(|f|f["items"].as_array().into_iter().flatten()).any(|v|v["kind"]=="res"&&v["id"]=="lost-stop"&&v["refused"]==true));
    assert_eq!(*engine.calls.lock().unwrap(),vec![BrowserAction::Stop("m_paired_desk_turn".into())]);
}

#[test]
fn job219_desk_actions_mount_old_profile_cannot_act() {
    use serde_json::json;
    let (root,store)=temp_store("desk-actions-old-profile");let (_other,new_store)=temp_store("desk-actions-new-profile");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();
    let relay=FakeRelay::new();let engine=BrowserEngine::new(store.clone());
    let mut rt=job219_browser_action_window(store,&relay,engine.clone(),&project);
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take"}]));
    pump_until(&mut rt,"active old link",|s|s.elsewhere_cover.covered);
    rt.update(|s,_|{s.data=Some(new_store);mirror_desk(s);});
    desk_frame(&relay,&browser,2,json!([job219_request("wrong-profile-stop","codex-mission:cancel",json!({"runId":"run_m_paired_desk_turn"}))]));
    pump_until(&mut rt,"refused old link action",|_|job219_desk_answer(&relay,&browser,"wrong-profile-stop").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"wrong-profile-stop").unwrap()["ok"],false);
    assert!(engine.calls.lock().unwrap().is_empty(),"the old profile must not reach the engine");
}

// main/index.ts:10195–10219 and codex-mission.ts:3523–3529. The real paired
// browser's reply is addressed to a saved conversation, not the computer's
// selected project. One admission, with the actual predecessor in its receipt.
#[test]
fn job220_desk_actions_mounted_followup_uses_the_threads_recorded_project() {
    use serde_json::json;
    let (root, store) = temp_store("desk-paired-followup");
    let shown=root.0.join("shown");let previous=root.0.join("previous");
    std::fs::create_dir(&shown).unwrap();std::fs::create_dir(&previous).unwrap();
    let previous=previous.canonicalize().unwrap();
    let workspace=locust_core::people::workspace_id(&previous);
    locust_core::folders::learn(&store,&[(workspace.clone(),previous.to_string_lossy().into_owned())]).unwrap();
    store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[{
        "teammateId":"t_fixture","name":"Fixture teammate","hue":"lime",
        "role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z",
        "route":{"runtime":"codex","model":"account-default","mode":"ask"}}],
        "missionOwners":{"m_earlier":"t_fixture"},"settings":{}})).unwrap();
    let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,"m_earlier","Earlier words",
        "account-default","fixture","codex",&[],None,&json!({"workspaceId":workspace,"mode":"ask"})).unwrap();
    writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();
    drop(writer);
    let relay=FakeRelay::new();let engine=BrowserEngine::new(store.clone());
    engine.accept_follow.store(true,std::sync::atomic::Ordering::Release);
    let mut rt=job219_browser_action_window(store,&relay,engine.clone(),&shown);
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take-follow-up"}]));
    pump_until(&mut rt,"active paired browser",|s|s.elsewhere_cover.covered);
    let request=job219_request("follow","codex-mission:start",json!({"prompt":"Follow up","followUpOf":"m_earlier","mode":"ask"}));
    desk_frame(&relay,&browser,2,json!([request.clone()]));
    pump_until(&mut rt,"admitted follow-up",|_|job219_desk_answer(&relay,&browser,"follow").is_some());
    let answer=job219_read_value(&relay,&browser,"follow");
    assert_eq!(answer["ok"],true,"{answer}");
    assert_eq!(answer["data"]["missionId"],"m_paired_desk_turn");
    assert_eq!(answer["data"]["followsUp"],json!({"missionId":"m_earlier","runtimeThreadId":"fixture-session"}));
    desk_frame(&relay,&browser,3,json!([request]));
    pump_until(&mut rt,"duplicate follow-up refused",|_|told_desk(&relay,&browser,0).iter().flat_map(|f|f["items"].as_array().into_iter().flatten()).any(|v|v["kind"]=="res"&&v["id"]=="follow"&&v["refused"]==true));
    assert_eq!(*engine.calls.lock().unwrap(),vec![BrowserAction::Follow("m_earlier".into(),"t_fixture".into(),"Follow up".into(),previous)]);
}


#[test]
fn job222_desk_mounted_undo_state_undo_and_typed_resume_reach_their_registered_roads(){
    use serde_json::json;
    let(root,store)=temp_store("desk-recovery");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();
    let project=project.canonicalize().unwrap();
    let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,"m_recovery","Question","model","fixture","codex",&[],None,
        &json!({"workspaceId":locust_core::people::workspace_id(&project),"cwd":project,"mode":"accept-edits","sandbox":"workspace-write"})).unwrap();
    std::fs::write(project.join("note.txt"),"before").unwrap();
    let checkpoint=locust_core::checkpoints::Turn::begin(&store,&project);
    std::fs::write(project.join("note.txt"),"after").unwrap();
    writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();
    checkpoint.finish(&store,"m_recovery").unwrap();
    let relay=FakeRelay::new();let engine=BrowserEngine::new(store.clone());
    let mut rt=job219_browser_action_window(store,&relay,engine.clone(),&project);
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([
        job219_request("state","turn-undo:state",json!(["run_m_recovery","m_recovery"])),
        job219_request("untaken","turn-undo:undo",json!("run_m_recovery"))
    ]));
    pump_until(&mut rt,"Undo state and inactive press",|_|["state","untaken"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    assert_eq!(job219_read_value(&relay,&browser,"state"),json!({"run_m_recovery":{"kind":"ready","files":1,"notKept":[]},"m_recovery":{"kind":"none"}}));
    assert_eq!(job219_desk_answer(&relay,&browser,"untaken").unwrap()["refused"],true);
    assert!(engine.calls.lock().unwrap().is_empty());
    desk_frame(&relay,&browser,2,json!([{"kind":"take","id":"take-recovery"}]));
    pump_until(&mut rt,"active browser",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-recovery").is_some());
    desk_frame(&relay,&browser,3,json!([
        job219_request("undo","turn-undo:undo",json!("run_m_recovery")),
        job219_request("resume","mission:resume",json!({"missionId":"m_recovery","runtime":"codex","mode":"plan","effort":"high","folder":"/wrong"}))
    ]));
    pump_until(&mut rt,"typed recovery replies",|_|["undo","resume"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    assert_eq!(job219_read_value(&relay,&browser,"undo")["at"],"2026-01-01T00:00:00Z");
    assert_eq!(job219_read_value(&relay,&browser,"resume")["error"]["message"],"Fixture refused Resume");
    assert_eq!(*engine.calls.lock().unwrap(),[BrowserAction::Undo("run_m_recovery".into()),
        BrowserAction::Resume("m_recovery".into(),"codex".into(),"plan".into(),Some("high".into()),project)]);
}
