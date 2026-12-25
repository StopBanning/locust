use super::*;
use crate::{approval::{Request, Decision}, approval_rules::RuleEffect,
    desk_host::{DeskAsk, DeskHandler, DeskHost, DeskHostDeps, DeskHelloInfo, DeskTell, DeskSender, DeskWindow,
        desk_encode_args, desk_decode}, room_tasks::RoomNotice};
use std::{collections::HashMap, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}};

struct Temp(PathBuf);
impl Temp {
    fn make() -> Self {
        let path = std::env::temp_dir().join(format!("locust-desk-action-{}", crate::invariants::unique_nanos()));
        std::fs::create_dir_all(path.join("electron")).unwrap();
        std::fs::create_dir_all(path.join("work")).unwrap();
        Self(path)
    }
    fn store(&self) -> Store { Store::with_codex(self.0.join("native"), self.0.join("electron"), vec![]).unwrap() }
    fn work(&self) -> PathBuf { self.0.join("work").canonicalize().unwrap() }
    fn team(&self) {
        self.store().save_json("teammates.json", &json!({"schemaVersion":1,"teammates":[{
            "teammateId":"tm_codec","name":"Codec","hue":"lime","role":"Code & Migrations","createdAt":"2025-01-01T00:00:00Z",
            "route":{"runtime":"codex","model":"saved-route","mode":"accept-edits","effort":"high"}
        }],"missionOwners":{},"settings":{}})).unwrap();
    }
}
impl Drop for Temp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

#[derive(Debug, PartialEq)]
enum Asked {
    Send { who: String, prompt: String, model: Option<String>, runtime: Option<String>,
        mode: Option<Mode>, folder: Option<PathBuf>, refs: Option<Vec<String>>, account: Option<Option<String>> },
    Stop(String), Decide(String, Decision, Option<String>), Answer(String, Vec<(String, Vec<String>)>),
}
struct Fake {
    store: Store,
    asked: Mutex<Vec<Asked>>,
    unknown: AtomicBool,
    damaged: AtomicBool,
    omit_peer: AtomicBool,
    bad_tail: AtomicBool,
    peer_failed: AtomicBool,
    peer: Mutex<Option<crate::workroom::Message>>,
}
impl Fake {
    fn new(store: Store) -> Arc<Self> { Arc::new(Self { store, asked: Mutex::default(), unknown: AtomicBool::new(false),
        damaged: AtomicBool::new(false), omit_peer: AtomicBool::new(false), bad_tail: AtomicBool::new(false),
        peer_failed: AtomicBool::new(false), peer: Mutex::default() }) }
    fn got(&self) -> std::sync::MutexGuard<'_, Vec<Asked>> { self.asked.lock().unwrap() }
}
impl EngineApi for Fake {
    fn send(&self, job: native::Send, origin: native::Origin) -> Result<Started,String> {
        assert_eq!(job.conversation, None);
        assert!(origin.as_runtime_command);
        assert!(origin.started_by.is_none());
        self.got().push(Asked::Send { who:job.teammate.id, prompt:job.prompt.clone(), model:job.model,
            runtime:origin.runtime, mode:origin.mode, folder:origin.folder, refs:origin.reference_ids, account:origin.account });
        if self.unknown.load(Ordering::Acquire) { return Err("Locust's engine did not answer: fake lost reply".into()); }
        let mission = "m_admitted";
        if !self.damaged.load(Ordering::Acquire) {
            // The fake engine admits exactly once and writes the real ledger
            // format. Its actual model differs deliberately from the request.
            let mode = origin.mode.unwrap_or_default();
            let mut writer = crate::ledger_write::LedgerWriter::create_runtime_with(&self.store, mission, &job.prompt,
                "actual-model", "fixture", "codex", &[], None,
                &json!({"mode":mode.as_str(),"sandbox":mode.sandbox(),"peerDeliveryFailed":self.peer_failed.load(Ordering::Acquire),
                    "receivedPeerCount":usize::from(self.peer.lock().unwrap().is_some())})).unwrap();
            if let Some(peer) = self.peer.lock().unwrap().as_ref().filter(|_| !self.omit_peer.load(Ordering::Acquire)) {
                writer.write_peer_link("received", &peer.message_id, &peer.from.teammate_id, &peer.posted_at).unwrap();
            }
            if self.bad_tail.load(Ordering::Acquire) {
                use std::io::Write;
                drop(writer);
                let path=self.store.ledger_dir().unwrap().join(format!("{mission}.jsonl"));
                writeln!(std::fs::OpenOptions::new().append(true).open(path).unwrap(),"not a ledger record").unwrap();
            }
        }
        Ok(Started {conversation_id:mission.into(), mode:origin.mode.unwrap_or_default().as_str().into(), turn:Some(mission.into())})
    }
    fn stop(&self, _: &str) -> Result<String,String> { panic!("A browser must not stop a conversation alias") }
    fn stop_mission(&self, mission: &str) -> Result<String,String> {
        self.got().push(Asked::Stop(mission.into()));
        if self.unknown.load(Ordering::Acquire) { return Err("Locust's engine did not answer: fake lost reply".into()); }
        if mission == "m_exact" { Ok("Stop requested".into()) } else { Err(native::STOP_MISSION_NOT_ACTIVE.into()) }
    }
    fn owns(&self, _: &str) -> bool { false }
    fn running(&self) -> Vec<String> { vec![] }
    fn waiting(&self) -> Vec<Request> { vec![] }
    fn decide(&self, id: &str, decision: Decision, reason: Option<String>) -> Result<(),String> {
        self.got().push(Asked::Decide(id.into(),decision,reason));
        if self.unknown.load(Ordering::Acquire) { return Err("Locust's engine did not answer: fake lost reply".into()); }
        if id == "ap_gone" { Err("That card is no longer waiting.".into()) } else { Ok(()) }
    }
    fn answer(&self, id: &str, answers: Vec<(String,Vec<String>)>) -> Result<(),String> {
        self.got().push(Asked::Answer(id.into(),answers)); Ok(())
    }
    fn save_rule_and_decide(&self, _: &Request, _: RuleEffect) -> Result<(),String> { panic!("A browser cannot save an approval rule") }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String,Option<String>,String),String> { unreachable!() }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<RoomNotice> { vec![] }
}

struct Harness {
    host: Arc<DeskHost>, told: Arc<Mutex<Vec<DeskTell>>>, drop_answer: Arc<AtomicBool>,
}
impl Harness {
    fn new(store: Store, chosen: Option<PathBuf>, engine: Arc<dyn EngineApi>) -> Self {
        let mut handlers: HashMap<String, DeskHandler> = HashMap::new();
        for &channel in CHANNELS {
            let store = store.clone(); let folder = chosen.clone(); let engine = engine.clone();
            handlers.insert(channel.into(), Arc::new(move |_,args| answer(&store, folder.as_deref(), engine.as_ref(), channel, args)));
        }
        let told: Arc<Mutex<Vec<DeskTell>>> = Arc::default(); let capture = told.clone();
        let drop_answer = Arc::new(AtomicBool::new(false)); let drop_it = drop_answer.clone();
        let window = DeskWindow { destroyed:false, web_contents:DeskSender{id:1,main_frame_id:1,process_id:3,destroyed:false} };
        let host = Arc::new(DeskHost::new(DeskHostDeps {
            handlers:Arc::new(Mutex::new(handlers)), window:Arc::new(move || Some(window.clone())),
            tell:Arc::new(move |_, items| {
                if drop_it.load(Ordering::Acquire) { return false; }
                capture.lock().unwrap().extend_from_slice(items); true
            }), cover:Arc::new(|_|{}),
            hello:Arc::new(|| Ok(DeskHelloInfo{version:"fixture".into(),computer:"Desk".into(),theme:"dark".into()})),
            waiting:Arc::new(Vec::new), changed:None,
        }));
        Self {host,told,drop_answer}
    }
    fn take(&self, device:&str) { self.host.handle(device,&[DeskAsk::Take{id:"take".into()}]); self.host.flush(); }
    fn send(&self, device:&str, id:&str, channel:&str, request:Value) -> Option<DeskTell> {
        self.told.lock().unwrap().clear();
        self.host.handle(device, &[DeskAsk::Call{id:id.into(),channel:channel.into(),args:desk_encode_args(&[DeskValue::Json(request)])}]);
        self.host.flush();
        self.told.lock().unwrap().iter().find(|tell| matches!(tell,DeskTell::ResOk{id:i,..}|DeskTell::ResErr{id:i,..} if i==id)).cloned()
    }
    fn result(&self,id:&str,channel:&str,request:Value)->Value {
        match self.send("browser",id,channel,request).unwrap() {
            DeskTell::ResOk{value,..} => desk_decode(&value).unwrap().to_json_lossy(),
            other => panic!("expected Electron's own response, got {other:?}"),
        }
    }
}

#[test]
fn job219_browser_send_reaches_the_shared_engine_once_and_uses_the_admitted_route() {
    let t=Temp::make();t.team();let store=t.store();let port=Fake::new(store.clone());
    let message=crate::workroom::Workroom::for_store(&store).post(
        &crate::workroom::Party{teammate_id:"tm_other".into(),name:"Other".into()},"m_prior",
        &crate::workroom::Party{teammate_id:"tm_codec".into(),name:"Codec".into()},"Shared note",None).unwrap();
    *port.peer.lock().unwrap()=Some(message.clone());
    let h=Harness::new(store,Some(t.work()),port.clone());
    let request=json!({"teammateId":"tm_codec","prompt":"Check the plan","mode":"unknown-mode","runtime":"claude","model":"not-picked"});
    // No paired renderer may act merely because it knows the channel name.
    assert!(matches!(h.send("browser","before",START,request.clone()),Some(DeskTell::ResErr{refused:true,..})));
    assert!(port.got().is_empty());h.take("browser");
    let response=h.result("start",START,request.clone());
    assert_eq!(response,json!({"ok":true,"data":{"runId":"run_m_admitted","missionId":"m_admitted","runtime":"codex","model":"actual-model",
        "resolvedRouteId":"codex:actual-model-account:default","cliVersion":null,"sandbox":"read-only","mode":"ask",
        "peerMessages":[{"messageId":message.message_id,"direction":"received","from":{"teammateId":"tm_other","name":"Other","missionId":"m_prior"},
            "to":{"teammateId":"tm_codec","name":"Codec"},"text":"Shared note","at":message.posted_at}],"peerDeliveryFailed":false}}));
    assert_eq!(*port.got(),vec![Asked::Send{who:"tm_codec".into(),prompt:"Check the plan".into(),model:Some("saved-route".into()),
        runtime:Some("codex".into()),mode:Some(Mode::Ask),folder:Some(t.work()),refs:None,account:None}]);
    assert!(matches!(h.send("browser","start",START,request),Some(DeskTell::ResErr{refused:true,..})));
    assert_eq!(port.got().len(),1);
}

#[test]
fn job219_browser_start_refuses_unknown_store_and_unavailable_sender_workflows_before_engine() {
    let t=Temp::make();t.team();let port=Fake::new(t.store());
    let h=Harness::new(t.store(),None,port.clone());h.take("browser");
    assert_eq!(h.result("no",START,json!({"prompt":"Task"}))["error"]["code"],"NO_WORKSPACE");
    let h=Harness::new(t.store(),Some(t.work()),port.clone());h.take("browser");
    assert_eq!(h.result("blank",START,json!({"prompt":" "}))["error"]["code"],"INVALID_PROMPT");
    assert_eq!(h.result("long",START,json!({"prompt":"a".repeat(native::MAX_PROMPT_LENGTH+1)}))["error"]["code"],"INVALID_PROMPT");
    assert_eq!(h.result("nul",START,json!({"prompt":"a\u{0}b"}))["error"]["code"],"INVALID_PROMPT");
    for (id,extra) in [("cloud",json!({"cloud":true})),("setup",json!({"cloudSetUp":true})),("follow",json!({"followUpOf":"m_old"})),("rewind",json!({"rewind":{"tip":"m_old"}})),("issue",json!({"issue":{"number":7}})),("scout",json!({"scoutCardId":"scout_1"})),("route-only",json!({"keepSavedRoute":true})),("leave-out",json!({"leaveOut":["tool"]}))] {
        let mut request=extra;request["prompt"]=json!("Task");
        assert_eq!(h.result(id,START,request)["error"]["code"],"RUNTIME_START_FAILED");
    }
    assert!(matches!(h.send("browser","bad-owner",START,json!({"teammateId":{},"prompt":"Task"})),Some(DeskTell::ResErr{message,..}) if message.contains("teammate could not be read")));
    assert!(matches!(h.send("browser","no-owner",START,json!({"teammateId":"tm_missing","prompt":"Task"})),Some(DeskTell::ResErr{message,..}) if message.contains("no longer in the team")));
    assert!(matches!(h.send("browser","ref",START,json!({"prompt":"Task","referenceIds":["../secret"]})),Some(DeskTell::ResErr{message,..}) if message.contains("reference IDs")));
    std::fs::write(t.store().root().join("teammates.json"),"not a team").unwrap();
    assert!(matches!(h.send("browser","damaged",START,json!({"prompt":"Task"})),Some(DeskTell::ResErr{message,..}) if message.contains("teammates file")));
    assert!(port.got().is_empty());
}

#[test]
fn job219_browser_start_keeps_a_cautioned_folder_unconfirmed_including_damaged_answers() {
    let t=Temp::make();t.team();let port=Fake::new(t.store());
    // Use this test's isolated HOME, not a parent's real profile or files.
    let home=PathBuf::from(std::env::var_os("HOME").expect("isolated HOME")).canonicalize().unwrap();
    let h=Harness::new(t.store(),Some(home.clone()),port.clone());h.take("browser");
    assert_eq!(h.result("caution",START,json!({"prompt":"Task"})),json!({"ok":false,"error":{"code":"FOLDER_NOT_CONFIRMED","message":"Not started: this is your home folder.","folderCaution":"your home folder"}}));
    assert!(port.got().is_empty());
    std::fs::write(t.store().root().join("folder-cautions.json"),"not a confirmation").unwrap();
    assert!(matches!(h.send("browser","corrupt",START,json!({"prompt":"Task"})),Some(DeskTell::ResErr{message,..}) if message.contains("confirmation could not be read")));
    assert!(port.got().is_empty());
    t.store().save_json("folder-cautions.json",&json!({"schemaVersion":1,"confirmed":[home]})).unwrap();
    assert_eq!(h.result("confirmed",START,json!({"prompt":"Task"}))["ok"],true);
    assert_eq!(port.got().len(),1);
}

#[test]
fn job219_browser_lost_action_reply_is_not_resent_and_unknown_is_not_refusal() {
    let t=Temp::make();t.team();let port=Fake::new(t.store());port.unknown.store(true,Ordering::Release);
    let h=Harness::new(t.store(),Some(t.work()),port.clone());h.take("browser");
    let request=json!({"prompt":"Task"});
    assert!(matches!(h.send("browser","unknown",START,request.clone()),Some(DeskTell::ResErr{refused:false,message,..}) if message==UNKNOWN_START));
    h.drop_answer.store(true,Ordering::Release);
    assert!(h.send("browser","lost",START,request.clone()).is_none());
    h.drop_answer.store(false,Ordering::Release);
    h.take("other");h.take("browser");
    assert!(matches!(h.send("browser","lost",START,request),Some(DeskTell::ResErr{refused:true,..})));
    assert_eq!(port.got().len(),2,"two deliberate requests; no third start after the lost answer");
}

#[test]
fn job219_browser_start_with_missing_receipt_is_unknown_not_an_invented_answer() {
    let t=Temp::make();t.team();let port=Fake::new(t.store());port.damaged.store(true,Ordering::Release);
    let h=Harness::new(t.store(),Some(t.work()),port.clone());h.take("browser");
    assert!(matches!(h.send("browser","start",START,json!({"prompt":"Task"})),Some(DeskTell::ResErr{refused:false,message,..}) if message==UNKNOWN_START));
    assert_eq!(port.got().len(),1);
}

#[test]
fn job219_browser_peer_failure_receipt_says_actual_preparation_failure() {
    let t=Temp::make();t.team();let port=Fake::new(t.store());port.peer_failed.store(true,Ordering::Release);
    let h=Harness::new(t.store(),Some(t.work()),port.clone());h.take("browser");
    let response=h.result("start",START,json!({"prompt":"Task"}));
    assert_eq!(response["data"]["peerDeliveryFailed"],true);
    assert_eq!(response["data"]["peerMessages"],json!([]));
}

#[test]
fn job219_browser_stop_names_the_exact_run_and_never_an_anchor() {
    let t=Temp::make();let port=Fake::new(t.store());let h=Harness::new(t.store(),None,port.clone());h.take("browser");
    assert_eq!(h.result("malformed",STOP,json!({"runId":"run_../something"}))["error"]["code"],"RUN_NOT_ACTIVE");
    assert!(port.got().is_empty());
    assert_eq!(h.result("old",STOP,json!({"runId":"run_m_old"})),json!({"ok":false,"error":{"code":"RUN_NOT_ACTIVE","message":NOT_ACTIVE}}));
    assert_eq!(h.result("current",STOP,json!({"runId":"run_m_exact"})),json!({"ok":true,"data":{"runId":"run_m_exact","state":"cancellation-requested"}}));
    assert!(matches!(h.send("browser","current",STOP,json!({"runId":"run_m_exact"})),Some(DeskTell::ResErr{refused:true,..})));
    assert_eq!(*port.got(),vec![Asked::Stop("m_old".into()),Asked::Stop("m_exact".into())]);
}

#[test]
fn job219_browser_approval_uses_own_card_answer_and_never_grants_always() {
    let t=Temp::make();let port=Fake::new(t.store());let h=Harness::new(t.store(),None,port.clone());h.take("browser");
    assert!(matches!(h.send("browser","always",DECIDE,json!({"approvalId":"ap1","decision":"approve-always"})),Some(DeskTell::ResErr{refused:true,message,..}) if message == crate::desk::WINDOW_ONLY_SAYS));
    assert!(matches!(h.send("browser","window-only","workspace:confirm",json!({})),Some(DeskTell::ResErr{refused:true,..})));
    assert_eq!(h.result("bad",DECIDE,json!({"approvalId":"ap_q","answers":{"q":[3]}})),json!({"ok":false}));
    assert_eq!(h.result("missing-id",DECIDE,json!({"decision":"deny"})),json!({"ok":false}));
    assert_eq!(h.result("bad-map",DECIDE,json!({"approvalId":"ap_q","answers":[]})),json!({"ok":false}));
    assert!(port.got().is_empty());
    assert_eq!(h.result("yes",DECIDE,json!({"approvalId":"ap1","decision":"approve-once","reason":"ignored"})),json!({"ok":true}));
    assert_eq!(h.result("no",DECIDE,json!({"approvalId":"ap2","decision":"unexpected","reason":" Not    now\nplease "})),json!({"ok":true}));
    let words="a".repeat(4001);
    let values=vec![words;65];
    assert_eq!(h.result("answers",DECIDE,json!({"approvalId":"ap_q","answers":{"q":values}})),json!({"ok":true}));
    assert_eq!(h.result("gone",DECIDE,json!({"approvalId":"ap_gone","decision":"deny"})),json!({"ok":false}));
    assert_eq!(h.result("reason-bound",DECIDE,json!({"approvalId":"ap3","decision":"deny","reason":"a".repeat(501)})),json!({"ok":true}));
    assert_eq!(*port.got(),vec![Asked::Decide("ap1".into(),Decision::ApproveOnce,None),Asked::Decide("ap2".into(),Decision::Deny,Some("Not now please".into())),
        Asked::Answer("ap_q".into(),vec![("q".into(),vec!["a".repeat(4000);64])]),Asked::Decide("ap_gone".into(),Decision::Deny,None),Asked::Decide("ap3".into(),Decision::Deny,Some("a".repeat(500)))]);
}

#[test]
fn job219_browser_named_project_or_install_folder_never_starts_here_in_its_place() {
    let t=Temp::make();t.team();let port=Fake::new(t.store());
    let here=t.work();let common=here.join(".git");std::fs::create_dir_all(common.join("worktrees/next")).unwrap();
    let other=t.0.join("next");std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join(".git"),format!("gitdir: {}\n",common.join("worktrees/next").display())).unwrap();
    std::fs::write(other.join("file.txt"),"fictional").unwrap();
    let h=Harness::new(t.store(),Some(here),port.clone());h.take("browser");
    let response=h.result("other",START,json!({"prompt":format!("Read {}",other.join("file.txt").display())}));
    assert!(response["error"]["message"].as_str().unwrap().contains("names another project"));
    assert!(port.got().is_empty());
    let install=t.0.join("installation");std::fs::create_dir_all(install.join("resources")).unwrap();
    std::fs::write(install.join("resources/app.asar"),"fake app").unwrap();
    // The chosen install folder is not a project even when the teammate
    // has another folder; conversely a valid current project does not
    // authorize starting a teammate in the install folder.
    let store=t.store();let mut team=crate::people::team(&store).unwrap();team["teammates"][0]["folder"]=json!(t.work());
    store.save_json("teammates.json",&team).unwrap();
    let h=Harness::new(store.clone(),Some(install.clone()),port.clone());h.take("browser");
    assert_eq!(h.result("install",START,json!({"prompt":"Task","teammateId":"tm_codec"}))["error"]["code"],"NO_WORKSPACE");
    team["teammates"][0]["folder"]=json!(install);store.save_json("teammates.json",&team).unwrap();
    let h=Harness::new(store,Some(t.work()),port.clone());h.take("browser");
    assert_eq!(h.result("teammate-install",START,json!({"prompt":"Task","teammateId":"tm_codec"}))["error"]["code"],"NO_WORKSPACE");
    assert!(port.got().is_empty());
}

#[test]
fn job219_browser_takeover_during_acceptance_does_not_admit_the_old_browser() {
    let slot:Arc<Mutex<std::sync::Weak<DeskHost>>>=Arc::new(Mutex::new(std::sync::Weak::new()));let host_slot=slot.clone();
    let ran=Arc::new(AtomicBool::new(false));let did_run=ran.clone();
    let mut handlers:HashMap<String,DeskHandler>=HashMap::new();
    handlers.insert(START.into(),Arc::new(move |_,_| {did_run.store(true,Ordering::Release);Ok(DeskValue::Json(json!({"ok":true})))}));
    let told:Arc<Mutex<Vec<DeskTell>>>=Arc::default();let capture=told.clone();
    let host=Arc::new(DeskHost::new(DeskHostDeps {
        handlers:Arc::new(Mutex::new(handlers)),
        // The original access check passed; the window was taken back while
        // resolving its own sender. The admission edge must ask again.
        window:Arc::new(move || {host_slot.lock().unwrap().upgrade().unwrap().take_back();
            Some(DeskWindow{destroyed:false,web_contents:DeskSender{id:1,main_frame_id:1,process_id:3,destroyed:false}})}),
        tell:Arc::new(move |_,items| {capture.lock().unwrap().extend_from_slice(items);true}), cover:Arc::new(|_|{}),
        hello:Arc::new(|| Ok(DeskHelloInfo{version:"fixture".into(),computer:"Desk".into(),theme:"dark".into()})),
        waiting:Arc::new(Vec::new),changed:None,
    }));
    *slot.lock().unwrap()=Arc::downgrade(&host);
    host.handle("browser",&[DeskAsk::Take{id:"take".into()},DeskAsk::Call{id:"start".into(),channel:START.into(),args:"[]".into()}]);host.flush();
    assert!(!ran.load(Ordering::Acquire));
    assert!(told.lock().unwrap().iter().any(|tell| matches!(tell,DeskTell::ResErr{id,refused:true,..} if id=="start")));
}

#[test]
fn job219_browser_a_held_send_does_not_reenter_after_a_duplicate_call() {
    let (entered_tx,entered_rx)=std::sync::mpsc::channel();let (release_tx,release_rx)=std::sync::mpsc::channel();
    let release=Arc::new(Mutex::new(Some(release_rx)));let received=Arc::new(std::sync::atomic::AtomicUsize::new(0));let count=received.clone();
    let mut handlers:HashMap<String,DeskHandler>=HashMap::new();
    handlers.insert(START.into(),Arc::new(move |_,_| {
        let index=count.fetch_add(1,Ordering::AcqRel);
        if index==0 {entered_tx.send(()).unwrap();let _=release.lock().unwrap().take().unwrap().recv_timeout(crate::load_waits::UNDER_LOAD);}
        Ok(DeskValue::Json(json!({"ok":true})))
    }));
    let window=DeskWindow{destroyed:false,web_contents:DeskSender{id:1,main_frame_id:1,process_id:3,destroyed:false}};
    let host=Arc::new(DeskHost::new(DeskHostDeps {
        handlers:Arc::new(Mutex::new(handlers)),window:Arc::new(move || Some(window.clone())),
        tell:Arc::new(|_,_|false),cover:Arc::new(|_|{}),hello:Arc::new(||Ok(DeskHelloInfo{version:"fixture".into(),computer:"Desk".into(),theme:"dark".into()})),waiting:Arc::new(Vec::new),changed:None,
    }));
    let begin=DeskAsk::Call{id:"start".into(),channel:START.into(),args:"[]".into()};
    host.handle("browser",&[DeskAsk::Take{id:"take".into()}]);
    let first=host.clone();let copied=begin.clone();
    let worker=std::thread::spawn(move || {first.handle("browser",&[copied]);first.flush();});
    entered_rx.recv_timeout(crate::load_waits::UNDER_LOAD).unwrap();
    host.handle("browser",&[begin]);host.flush();
    release_tx.send(()).unwrap();worker.join().unwrap();
    assert_eq!(received.load(Ordering::Acquire),1,"one admitted action even before its lost reply");
}

#[test]
fn job219_browser_action_memory_refuses_full_instead_of_evicting_an_old_request() {
    let t=Temp::make();let port=Fake::new(t.store());let h=Harness::new(t.store(),None,port.clone());h.take("browser");
    // No engine action is run by these malformed IDs, but every admitted
    // ask must remain known: an older evicted ID could have done real work.
    for n in 0..16_384 {
        assert_eq!(h.result(&format!("id{n}"),STOP,json!({}))["error"]["code"],"RUN_NOT_ACTIVE");
    }
    assert!(matches!(h.send("browser","new",STOP,json!({"runId":"run_m_exact"})),Some(DeskTell::ResErr{refused:true,..})));
    assert!(matches!(h.send("browser","id0",STOP,json!({"runId":"run_m_exact"})),Some(DeskTell::ResErr{refused:true,..})));
    assert!(port.got().is_empty());
    h.host.forget("browser");h.take("browser");
    assert_eq!(h.result("new",STOP,json!({"runId":"run_m_exact"}))["ok"],true);
    assert_eq!(*port.got(),vec![Asked::Stop("m_exact".into())]);
}

#[test]
fn job219_browser_receipt_never_guesses_empty_peer_messages_from_missing_or_broken_record() {
    for missing_link in [true,false] {
        let t=Temp::make();t.team();let store=t.store();let port=Fake::new(store.clone());
        if missing_link {
            let message=crate::workroom::Workroom::for_store(&store).post(
                &crate::workroom::Party{teammate_id:"tm_other".into(),name:"Other".into()},"m_prior",
                &crate::workroom::Party{teammate_id:"tm_codec".into(),name:"Codec".into()},"Do not lose me",None).unwrap();
            *port.peer.lock().unwrap()=Some(message);
            port.omit_peer.store(true,Ordering::Release);
        } else { port.bad_tail.store(true,Ordering::Release); }
        let h=Harness::new(store,Some(t.work()),port.clone());h.take("browser");
        assert!(matches!(h.send("browser","start",START,json!({"prompt":"Task","teammateId":"tm_codec"})),
            Some(DeskTell::ResErr{refused:false,message,..}) if message==UNKNOWN_START));
        assert_eq!(port.got().len(),1);
    }
}

#[test]
fn job219_browser_explicit_picker_cannot_inherit_the_saved_account_or_grant_something() {
    let t=Temp::make();t.team();let store=t.store();
    let mut team=crate::people::team(&store).unwrap();team["teammates"][0]["route"]["account"]=json!("acct_saved");
    store.save_json("teammates.json",&team).unwrap();
    let port=Fake::new(store.clone());let h=Harness::new(store.clone(),Some(t.work()),port.clone());h.take("browser");
    let response=h.result("start",START,json!({"prompt":"Task","teammateId":"tm_codec","routeOverrideFor":"tm_codec","runtime":"codex","model":"picked","mode":"ask"}));
    assert_eq!(response["ok"],true);
    assert!(matches!(&port.got()[0],Asked::Send{account:Some(None),model:Some(model),..} if model=="picked"));
    // The adapter did not enable Auto, change connector/relay settings, or
    // change the saved account just to start a different picked route.
    assert_eq!(crate::people::team(&store).unwrap(),team);
}

#[test]
fn job219_browser_stop_and_answer_unknown_results_are_not_false_receipts_or_retried() {
    let t=Temp::make();let port=Fake::new(t.store());port.unknown.store(true,Ordering::Release);
    let h=Harness::new(t.store(),None,port.clone());h.take("browser");
    let stop=json!({"runId":"run_m_exact"});let decision=json!({"approvalId":"ap1","decision":"deny"});
    assert!(matches!(h.send("browser","stop",STOP,stop.clone()),Some(DeskTell::ResErr{refused:false,message,..}) if message.contains("Stop could not be confirmed")));
    assert!(matches!(h.send("browser","decide",DECIDE,decision.clone()),Some(DeskTell::ResErr{refused:false,message,..}) if message.contains("answer could not be confirmed")));
    assert!(matches!(h.send("browser","stop",STOP,stop),Some(DeskTell::ResErr{refused:true,..})));
    assert!(matches!(h.send("browser","decide",DECIDE,decision),Some(DeskTell::ResErr{refused:true,..})));
    assert_eq!(port.got().len(),2);
}

#[test]
fn job219_browser_current_project_does_not_answer_a_teammates_different_folder_caution() {
    let t=Temp::make();t.team();let store=t.store();let port=Fake::new(store.clone());
    let home=PathBuf::from(std::env::var_os("HOME").expect("isolated HOME")).canonicalize().unwrap();
    let mut team=crate::people::team(&store).unwrap();team["teammates"][0]["folder"]=json!(home);
    store.save_json("teammates.json",&team).unwrap();
    let h=Harness::new(store,Some(t.work()),port.clone());h.take("browser");
    assert_eq!(h.result("different",START,json!({"prompt":"Task","teammateId":"tm_codec"}))["error"]["code"],"FOLDER_NOT_CONFIRMED");
    assert!(port.got().is_empty());
}
