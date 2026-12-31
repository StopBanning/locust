// Actual paired browser, ordinary desk registration, fake engine only.
struct CConversationEngine {
    store:locust_core::store::Store,
    calls:Mutex<Vec<serde_json::Value>>,
    lost:AtomicBool,
}
impl locust_core::engine_api::EngineApi for CConversationEngine {
    fn send(&self,job:locust_core::native::Send,origin:locust_core::native::Origin)->Result<locust_core::engine::Started,String>{
        use serde_json::json;
        self.calls.lock().unwrap().push(json!({"kind":"send","teammate":job.teammate.id,"prompt":job.prompt,
            "origin":origin.started_by,"mode":origin.mode.map(|m|m.as_str()),"folder":origin.folder,"effort":job.effort}));
        if self.lost.load(Ordering::Acquire){return Err("Locust's engine did not answer: fixture".into());}
        let mission=format!("m_c_received_{}",self.calls.lock().unwrap().len());
        let mode=origin.mode.unwrap_or_default().as_str();
        let extra=json!({"mode":mode,"sandbox":origin.mode.unwrap_or_default().sandbox(),
            "startedBy":origin.started_by,"peerDeliveryFailed":false,"receivedPeerCount":0,
            "workspaceId":locust_core::people::workspace_id(origin.folder.as_deref().unwrap())});
        let writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&self.store,&mission,&job.prompt,
            "actual-model","fixture","codex",&[],None,&extra).unwrap();
        drop(writer);
        Ok(locust_core::engine::Started{conversation_id:mission.clone(),mode:mode.into(),turn:Some(mission)})
    }
    fn handoff(&self,r:locust_core::native::live_handoff::Request)->Result<locust_core::native::live_handoff::Accepted,String>{
        use serde_json::json;
        self.calls.lock().unwrap().push(json!({"kind":"handoff","anchor":r.anchor,"mission":r.mission,"run":r.run,"runtime":r.runtime,"mode":r.mode}));
        if self.lost.load(Ordering::Acquire){return Err("Locust's engine did not answer: fixture".into());}
        let path=self.store.ledger_dir().unwrap().join(format!("{}.jsonl",r.mission));
        assert!(!locust_core::ledger::read_ledger(&path).unwrap().records.iter().any(|r|r["event"]["type"]=="run.completed"));
        locust_core::ledger_write::append_events(&path, |run,mission,adapter,seq,at|vec![json!({
            "id":"fixture-handoff-ended","runId":run,"missionId":mission,"sourceAdapter":adapter,"sequence":seq,
            "occurredAt":at,"type":"run.cancelled","payload":{"runtimeThreadId":"fixture-session","process":{"exitCode":0}}})]).unwrap();
        let read=locust_core::ledger::read_ledger(&path).unwrap();
        let metadata=read.records[0]["metadata"].clone();
        let events=read.records.iter().filter_map(|r|r.get("event").cloned()).collect::<Vec<_>>();
        let checkpoint=locust_core::carry_on::reconcile(&metadata,&events,false,"route-switch",1,&locust_core::ledger_write::now());
        locust_core::ledger_write::append_checkpoint(&path,&checkpoint).unwrap();
        let mission="m_c_handed";
        let extra=json!({"mode":r.mode,"sandbox":locust_core::approval::Mode::parse(&r.mode).unwrap().sandbox(),"peerDeliveryFailed":false,"receivedPeerCount":0,
            "continuesFrom":{"missionId":r.mission,"checkpointEpoch":1,"reason":"route-switch"},"switchUnsettledCount":checkpoint["unsettledActions"].as_array().unwrap().len(),
            "workspaceId":metadata["workspaceId"]});
        let writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&self.store,mission,"Continued","fixture","fixture",&r.runtime,&[],None,&extra).unwrap();
        drop(writer);
        Ok(locust_core::native::live_handoff::Accepted{mission:mission.into(),started:locust_core::engine::Started{
            conversation_id:r.anchor,mode:r.mode,turn:Some(mission.into())}})
    }
    fn stop(&self,_:&str)->Result<String,String>{panic!("not a second stop")}
    fn owns(&self,_:&str)->bool{false}
    fn running(&self)->Vec<String>{vec![]}
    fn waiting(&self)->Vec<locust_core::approval::Request>{vec![]}
    fn decide(&self,_:&str,_:locust_core::approval::Decision,_:Option<String>)->Result<(),String>{panic!("not decide")}
    fn answer(&self,_:&str,_:Vec<(String,Vec<String>)>)->Result<(),String>{panic!("not answer")}
    fn save_rule_and_decide(&self,_:&locust_core::approval::Request,_:locust_core::approval_rules::RuleEffect)->Result<(),String>{panic!("not a rule")}
    fn carry(&self,_:&str,_:&str,_:Option<&str>)->Result<(String,Option<String>,String),String>{panic!("not carry")}
    fn shut_down(&self){}
    fn wait_for_shutdown(&self){}
    fn room_notices(&self)->Vec<locust_core::room_tasks::RoomNotice>{vec![]}
}

fn job221_c_window(store:locust_core::store::Store,relay:&FakeRelay,project:&std::path::Path,engine:Arc<CConversationEngine>,running:bool)->Box<rune::Runtime<State>>{
    use serde_json::json;
    store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[
        {"teammateId":"t_source","name":"Source","role":"Code & Migrations","hue":"lime","createdAt":"2026-01-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}},
        {"teammateId":"t_target","name":"Target","role":"Code & Migrations","hue":"lime","createdAt":"2026-01-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}},
        {"teammateId":"t_auto","name":"Automatic","role":"Code & Migrations","hue":"lime","createdAt":"2026-01-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"auto"}}
    ],"missionOwners":{"m_c_source":"t_source"},"settings":{}})).unwrap();
    let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,"m_c_source","Original question",
        "actual-model","fixture","codex",&[],None,&json!({"mode":"ask","sandbox":"read-only",
            "workspaceId":locust_core::people::workspace_id(project),"effort":"medium"})).unwrap();
    writer.append("run.started",json!({"runtimeThreadId":"fixture-session"}),None).unwrap();
    writer.append("message.delta",json!({"itemId":"reply","operation":"replace","text":"The source final words","final":true}),None).unwrap();
    if !running { writer.append("run.completed",json!({"runtimeThreadId":"fixture-session","process":{"exitCode":0}}),None).unwrap(); }
    drop(writer);
    let mut rt=Box::new(headless_phone_window(store,relay));
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());
        s.phone_anywhere_link.desk_reads.lock().unwrap().action_engine=Some(engine);});
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));
    rt
}

// index.ts:8798–8849, 5592–5595. Tag and side calls go through the
// actual mounted handler; both carry the checked source and route.
#[test]
fn job221_c_tags_and_side_questions_keep_the_recorded_scope_and_unknown_is_not_retried(){
    use serde_json::json;
    let(root,store)=temp_store("c-tags-side");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let relay=FakeRelay::new();
    let engine=Arc::new(CConversationEngine{store:store.clone(),calls:Mutex::default(),lost:AtomicBool::new(false)});
    let mut rt=job221_c_window(store.clone(),&relay,&project,engine.clone(),false);
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take-c-tags"}]));
    pump_until(&mut rt,"active",|s|s.elsewhere_cover.covered);
    let tag=job219_request("tag","teammates:tag",json!({"message":"Read this","teammateIds":["t_target","t_target","t_auto","t_absent"],"fromMissionId":"m_c_source","fromTeammateId":"t_source"}));
    desk_frame(&relay,&browser,2,json!([tag]));
    pump_until(&mut rt,"tag",|_|job219_desk_answer(&relay,&browser,"tag").is_some());
    let answer=job219_read_value(&relay,&browser,"tag");
    assert_eq!(answer["started"],json!(["Target"]));
    assert_eq!(answer["refused"][0]["name"],"Automatic");
    assert_eq!(answer["refused"][1]["name"],"t_absent");
    {
        let calls=engine.calls.lock().unwrap();
        assert_eq!(calls.len(),1);
        assert_eq!(calls[0]["teammate"],"t_target");
        assert_eq!(calls[0]["mode"],"ask");
        assert_eq!(calls[0]["origin"]["kind"],"tag");
        assert!(calls[0]["prompt"].as_str().unwrap().contains("The source final words"));
        assert_eq!(calls[0]["folder"],json!(project));
    }
    let mismatch=job219_request("mismatch","teammates:tag",json!({"message":"Read this","teammateIds":["t_target"],"fromMissionId":"m_c_source","fromTeammateId":"t_target"}));
    desk_frame(&relay,&browser,3,json!([mismatch]));
    pump_until(&mut rt,"mismatch",|_|job219_desk_answer(&relay,&browser,"mismatch").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"mismatch")["ok"],false);
    assert_eq!(engine.calls.lock().unwrap().len(),1);
    let side=|id:&str,of:&str|json!({"kind":"call","id":id,"channel":"side:ask","args":json!([of,"  A side question  ",0]).to_string()});
    desk_frame(&relay,&browser,4,json!([side("side","m_c_source")]));
    pump_until(&mut rt,"side",|_|job219_desk_answer(&relay,&browser,"side").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"side"),json!({"ok":true,"data":{"missionId":"m_c_received_2","runId":"run_m_c_received_2"}}));
    {
        let calls=engine.calls.lock().unwrap();
        assert_eq!(calls[1]["origin"],json!({"kind":"side","of":"m_c_source","question":1}));
        assert_eq!(calls[1]["mode"],"ask");
        assert_eq!(calls[1]["teammate"],"t_source");
        assert_eq!(calls[1]["prompt"],"A side question");
        assert_eq!(calls[1]["effort"],"medium");
    }
    engine.lost.store(true,Ordering::Release);
    let lost=side("lost","m_c_source");
    desk_frame(&relay,&browser,5,json!([lost.clone()]));
    pump_until(&mut rt,"lost",|_|job219_desk_answer(&relay,&browser,"lost").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"lost").unwrap()["ok"],false);
    desk_frame(&relay,&browser,6,json!([lost]));
    pump_until(&mut rt,"duplicate side question refused",|_|told_desk(&relay,&browser,0).iter()
        .flat_map(|f|f["items"].as_array().into_iter().flatten())
        .any(|v|v["kind"]=="res"&&v["id"]=="lost"&&v["refused"]==true));
    rt.update(|s,_|{poll_desk(s);});
    assert_eq!(engine.calls.lock().unwrap().len(),3);
    let unknown_tag=job219_request("unknown-tag","teammates:tag",json!({"message":"May have gone","teammateIds":["t_target","t_source"]}));
    desk_frame(&relay,&browser,7,json!([unknown_tag]));
    pump_until(&mut rt,"unknown tag",|_|job219_desk_answer(&relay,&browser,"unknown-tag").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"unknown-tag").unwrap()["ok"],false);
    assert_eq!(engine.calls.lock().unwrap().len(),4,"a lost first tag does not start the remaining tag");
    // Damaged source is not an empty context or a new side conversation.
    std::fs::write(store.ledger_dir().unwrap().join("m_c_source.jsonl"),b"damaged").unwrap();
    desk_frame(&relay,&browser,8,json!([side("damaged","m_c_source")]));
    pump_until(&mut rt,"damaged",|_|job219_desk_answer(&relay,&browser,"damaged").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"damaged").unwrap()["ok"],false);
    assert_eq!(engine.calls.lock().unwrap().len(),4);
}

// index.ts:6417–6422 and 11065–11113. Preview and typed live handoff
// operate on the same exact recorded turn; no second stop/start.
#[test]
fn job221_c_handoff_preview_and_live_handoff_use_the_exact_source_and_complete_answer(){
    use serde_json::json;
    let(root,store)=temp_store("c-handoff");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let relay=FakeRelay::new();
    let engine=Arc::new(CConversationEngine{store:store.clone(),calls:Mutex::default(),lost:AtomicBool::new(false)});
    let mut rt=job221_c_window(store.clone(),&relay,&project,engine.clone(),true);
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take-c-handoff"}]));
    pump_until(&mut rt,"active",|s|s.elsewhere_cover.covered);
    let preview=|id:&str,runtime:&str|job219_request(id,"mission:handoff-preview",json!({"followUpOf":"m_c_source","runtime":runtime,"prompt":"A reply"}));
    desk_frame(&relay,&browser,2,json!([preview("same","codex"),preview("switch","claude")]));
    pump_until(&mut rt,"preview",|_|job219_desk_answer(&relay,&browser,"same").is_some()&&job219_desk_answer(&relay,&browser,"switch").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"same"),json!({"kind":"same"}));
    let p=job219_read_value(&relay,&browser,"switch");
    assert_eq!(p["kind"],"switch");
    assert_eq!(p["fromRuntime"],"codex");
    assert!(p["kept"].as_array().unwrap().contains(&json!("task")));
    assert_eq!(engine.calls.lock().unwrap().len(),0);
    let handoff=|id:&str,run:&str|job219_request(id,"mission:hand-off",json!({"runId":run,"runtime":"claude","mode":"ask"}));
    desk_frame(&relay,&browser,3,json!([handoff("bad","m_c_source")]));
    pump_until(&mut rt,"bad target",|_|job219_desk_answer(&relay,&browser,"bad").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"bad")["ok"],false);
    assert_eq!(engine.calls.lock().unwrap().len(),0);
    desk_frame(&relay,&browser,4,json!([job219_request("auto","mission:hand-off",json!({"runId":"run_m_c_source","runtime":"claude","mode":"auto"}))]));
    pump_until(&mut rt,"Auto refused",|_|job219_desk_answer(&relay,&browser,"auto").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"auto").unwrap()["ok"],false);
    assert_eq!(engine.calls.lock().unwrap().len(),0);
    desk_frame(&relay,&browser,5,json!([handoff("live","run_m_c_source")]));
    pump_until(&mut rt,"handoff answered",|_|job219_desk_answer(&relay,&browser,"live").is_some());
    let answer=job219_read_value(&relay,&browser,"live");
    assert_eq!(answer["ok"],true,"{answer}");
    assert_eq!(answer["data"]["missionId"],"m_c_handed");
    assert_eq!(answer["data"]["runId"],"run_m_c_handed");
    assert_eq!(answer["data"]["continuesFrom"],json!({"missionId":"m_c_source","checkpointEpoch":1}));
    assert_eq!(answer["data"]["resumeSafety"],"safe");
    assert_eq!(answer["data"]["unsettledCount"],0);
    assert_eq!(engine.calls.lock().unwrap().as_slice(), &[json!({"kind":"handoff","anchor":"m_c_source","mission":"m_c_source","run":"run_m_c_source","runtime":"claude","mode":"ask"})]);
}
