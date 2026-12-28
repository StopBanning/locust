use std::path::{Path,PathBuf};
// Included in phone_section's real paired-relay witnesses. No engine or
// provider is contacted: the comparison and admitted column are local fixtures.
#[test]
fn job220_desk_comparison_reads_reach_the_registered_worker_and_keep_the_browser_read_only(){
    use locust_core::compare::{ChangesIn,CompareRoute,CompareSlotId,CompareStore,CreateCompareInput};
    use serde_json::json;
    let (root,store)=temp_store("desk-compare-read");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();
    let project=project.canonicalize().unwrap();
    std::fs::write(project.join("before.txt"),"old\n").unwrap();
    let comparisons=CompareStore::from_store(&store).unwrap();
    let compare=comparisons.create(CreateCompareInput{
        teammate_id:None,prompt:"Compare this".into(),routes:vec![CompareRoute::new("codex","a"),CompareRoute::new("claude","b")],
        changes:true,changes_in:Some(ChangesIn::Copy),blind:false,base:None,rerun_of:None,
    }).unwrap();
    let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,"m_column","Question","a","fixture","codex",&[],None,
        &json!({"workspaceId":locust_core::people::workspace_id(&project),"mode":"accept-edits"})).unwrap();
    writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();drop(writer);
    comparisons.add_turn(&compare.compare_id,CompareSlotId::A,"m_column").unwrap();
    let copy=locust_core::compare_copies::make_compare_copy(&project,&compare.compare_id,CompareSlotId::A,
        &locust_core::compare_copies::compare_root(&store),None).unwrap();
    std::fs::write(copy.join("before.txt"),"new\n").unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store,&relay));
    click_key(&mut rt,"phone-switch");pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    let browser=pair_desk_browser(&mut rt,&relay);
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());mirror_desk(s);});
    let id=&compare.compare_id;
    desk_frame(&relay,&browser,1,json!([
        {"kind":"call","id":"changes","channel":"compare:changes","args":json!([id]).to_string()},
        {"kind":"call","id":"refusal","channel":"compare:changes-refusal","args":"[]"},
        {"kind":"call","id":"place","channel":"compare:in-place","args":"[]"},
        {"kind":"call","id":"keep","channel":"compare:keep","args":json!([id,"a"]).to_string()}
    ]));
    pump_until(&mut rt,"comparison read receipts",|_|["changes","refusal","place","keep"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    assert_eq!(job219_read_value(&relay,&browser,"changes"),json!({"ok":true,"data":{"columns":{"a":{"files":1,"added":1,"removed":1}}}}));
    assert_eq!(job219_desk_answer(&relay,&browser,"refusal").unwrap()["ok"],true);
    assert_eq!(job219_read_value(&relay,&browser,"place"),false);
    assert_eq!(job219_desk_answer(&relay,&browser,"keep").unwrap()["refused"],true);
    assert!(!rt.state.elsewhere_cover.covered);
    assert!(comparisons.get(id).unwrap().unwrap().kept.is_none());
    assert_eq!(std::fs::read_to_string(project.join("before.txt")).unwrap(),"old\n");
}

#[derive(Clone,Debug,PartialEq)]
struct CompareWireSend{mission:String,prompt:String,prior:Option<String>,slot:String,project:PathBuf}
struct CompareWireEngine{
    store:locust_core::store::Store,
    sends:Mutex<Vec<CompareWireSend>>,
    stops:Mutex<Vec<String>>,
    live:Mutex<Result<Vec<String>,String>>,
    live_answers:Mutex<std::collections::VecDeque<Result<Vec<String>,String>>>,
    lose_after_stop:std::sync::atomic::AtomicBool,
    checks:Mutex<Result<Vec<(String,String)>,String>>,
    lose_next:std::sync::atomic::AtomicBool,
    draft_unended:std::sync::atomic::AtomicBool,
    hold:Mutex<Option<(std::sync::mpsc::Sender<()>,std::sync::mpsc::Receiver<()>)>>,
}
impl CompareWireEngine{
    fn new(store:locust_core::store::Store)->Arc<Self>{
        Arc::new(Self{store,sends:Mutex::default(),stops:Mutex::default(),live:Mutex::new(Ok(vec![])),live_answers:Mutex::default(),
            lose_after_stop:std::sync::atomic::AtomicBool::new(false),checks:Mutex::new(Ok(vec![])),
            lose_next:std::sync::atomic::AtomicBool::new(false),draft_unended:Default::default(),hold:Mutex::default()})
    }
}
impl CompareWireEngine{
    fn send_admitted(&self,job:locust_core::native::Send,origin:locust_core::native::Origin)->Result<locust_core::engine::Started,String>{
        use serde_json::json;
        let project=origin.folder.expect("recorded project");
        let mode=origin.mode.unwrap();
        let slot=origin.slot.expect("comparison's own slot");
        let runtime=origin.runtime.expect("comparison's own route");
        let mut calls=self.sends.lock().unwrap();
        let mission=format!("m_cmp_wire_{}",calls.len()+1);
        calls.push(CompareWireSend{mission:mission.clone(),prompt:job.prompt.clone(),prior:job.conversation.clone(),slot:slot.key.clone(),project:project.clone()});
        drop(calls);
        let held=self.hold.lock().unwrap().take();
        if let Some((seen,release))=held{
            seen.send(()).unwrap();release.recv_timeout(Duration::from_secs(30)).unwrap();
        }
        if self.lose_next.swap(false,Ordering::AcqRel){return Err("Locust's engine did not answer: fixture lost receipt".into())}
        let mut meta=json!({"workspaceId":locust_core::people::workspace_id(&project),"mode":mode.as_str(),"sandbox":mode.sandbox()});
        if let Some(cwd)=slot.cwd.as_ref(){meta["cwd"]=json!(cwd.to_string_lossy());}
        if let Some(marker)=origin.window_send_id{meta["windowSendId"]=json!(marker);}
        if let Some(prior)=job.conversation{meta["continuesFrom"]=json!({"missionId":prior,"checkpointEpoch":1,"reason":"follow-up"});}
        let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&self.store,&mission,&job.prompt,
            job.model.as_deref().unwrap_or("account-default"),"fixture",&runtime,&[],None,&meta).unwrap();
        let answer=if slot.key.starts_with("draft:"){"POINT 1: Check the answer\nPOINT 2: Name the missing evidence"}else{"The synthetic answer."};
        writer.append("message.delta",json!({"itemId":"reply","operation":"replace","text":answer,"final":true,
            "evidence":{"runtimeEventType":"fixture","redacted":true}}),None).unwrap();
        if !slot.key.starts_with("draft:") || !self.draft_unended.load(Ordering::Acquire) {
            writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();
        }
        Ok(locust_core::engine::Started{conversation_id:mission.clone(),mode:mode.as_str().into(),turn:Some(mission)})
    }
}
impl locust_core::engine_api::EngineApi for CompareWireEngine{
    fn send(&self,job:locust_core::native::Send,origin:locust_core::native::Origin)->Result<locust_core::engine::Started,String>{
        match origin.window_send_id.clone().filter(|marker|marker.starts_with("compare_send_v2_")){
            Some(marker)=>locust_core::compare::test_marked_admission(&self.store,&marker,||self.send_admitted(job,origin)),
            None=>self.send_admitted(job,origin),
        }
    }
    fn running(&self)->Vec<String>{vec!["anchor-alias".into()]}
    fn running_missions_now(&self)->Result<Vec<String>,String>{
        self.live_answers.lock().unwrap().pop_front().unwrap_or_else(||self.live.lock().unwrap().clone())
    }
    fn running_checks_now(&self)->Result<Vec<(String,String)>,String>{self.checks.lock().unwrap().clone()}
    fn stop_mission(&self,id:&str)->Result<String,String>{
        self.stops.lock().unwrap().push(id.into());
        if self.lose_after_stop.swap(false,Ordering::AcqRel){*self.live.lock().unwrap()=Err("Fixture owner reply lost after Stop".into());}
        Ok("Stop requested".into())
    }
    fn stop(&self,_:&str)->Result<String,String>{panic!("Keep must not Stop a conversation alias")}
    fn owns(&self,_:&str)->bool{false}
    fn waiting(&self)->Vec<locust_core::approval::Request>{vec![]}
    fn decide(&self,_:&str,_:locust_core::approval::Decision,_:Option<String>)->Result<(),String>{unreachable!()}
    fn answer(&self,_:&str,_:Vec<(String,Vec<String>)>)->Result<(),String>{unreachable!()}
    fn save_rule_and_decide(&self,_:&locust_core::approval::Request,_:locust_core::approval_rules::RuleEffect)->Result<(),String>{unreachable!()}
    fn carry(&self,_:&str,_:&str,_:Option<&str>)->Result<(String,Option<String>,String),String>{unreachable!()}
    fn shut_down(&self){}
    fn wait_for_shutdown(&self){}
    fn room_notices(&self)->Vec<locust_core::room_tasks::RoomNotice>{vec![]}
}
fn compare_pair(store:locust_core::store::Store,project:&Path,relay:&FakeRelay,engine:Arc<CompareWireEngine>)
    ->(Box<rune::Runtime<State>>,DeskBrowser){
    let mut rt=Box::new(headless_phone_window(store,relay));
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());s.phone_anywhere_link.desk_reads.lock().unwrap().action_engine=Some(engine);});
    click_key(&mut rt,"phone-switch");pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|a|a.enabled&&a.connected));
    let browser=pair_desk_browser(&mut rt,relay);
    desk_frame(relay,&browser,1,serde_json::json!([{"kind":"take","id":"take"}]));
    pump_until(&mut rt,"browser owned",|s|s.elsewhere_cover.covered&&job219_desk_answer(relay,&browser,"take").is_some());
    (rt,browser)
}
fn compare_call(rt:&mut rune::Runtime<State>,relay:&FakeRelay,browser:&DeskBrowser,q:u64,channel:&str,args:serde_json::Value)->serde_json::Value{
    let id=format!("call-{q}");
    desk_frame(relay,browser,q,serde_json::json!([{"kind":"call","id":id,"channel":channel,"args":args.to_string()}]));
    pump_until(rt,channel,|_|job219_desk_answer(relay,browser,&id).is_some());
    job219_read_value(relay,browser,&id)
}
fn compare_start_request(edits:bool)->serde_json::Value{
    serde_json::json!([{"prompt":"Compare first","routes":[{"runtime":"codex","model":"a"},{"runtime":"claude","model":"b"}],"changes":edits}])
}

#[test]
fn job221_browser_compare_start_add_ask_retry_judge_and_draft_share_admissions(){
    use serde_json::json;
    let (root,store)=temp_store("desk-compare-actions");
    let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
    let start=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(false));
    assert_eq!(start["ok"],true,"{start}");
    let id=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
    assert_eq!(engine.sends.lock().unwrap().len(),2);
    let add=compare_call(&mut rt,&relay,&browser,3,"compare:add-model",json!([{"compareId":id,"route":{"runtime":"codex","model":"c"}}]));
    assert_eq!(add["ok"],true,"{add}");
    assert_eq!(add["data"]["compare"]["slots"].as_array().unwrap().len(),3);
    let ask=compare_call(&mut rt,&relay,&browser,4,"compare:ask",json!([id,"Compare again"]));
    assert_eq!(ask["ok"],true,"{ask}");
    let first=ask["data"]["compare"]["slots"][0]["missionIds"].as_array().unwrap().clone();
    let retry=compare_call(&mut rt,&relay,&browser,5,"compare:retry",json!([id,"a"]));
    assert_eq!(retry["ok"],true,"{retry}");
    let retried=&retry["data"]["compare"]["slots"][0];
    assert_eq!(retried["retried"],json!([first[1]]));
    assert_eq!(retried["missionIds"][0],first[0]);
    let calls=engine.sends.lock().unwrap().clone();
    assert_eq!(calls.len(),7);
    assert_eq!(calls[6].prompt,"Compare again","retry repeats its own last question");
    assert_eq!(calls[6].prior.as_deref(),first[0].as_str());
    assert!(calls.iter().all(|c|c.project==folder));
    let judge=compare_call(&mut rt,&relay,&browser,6,"compare:judge",json!([{"compareId":id,"route":{"runtime":"codex","model":"judge"}}]));
    assert_eq!(judge["ok"],true,"{judge}");
    assert!(judge["data"]["compare"]["judge"]["missionIds"].as_array().is_some_and(|a|a.len()==1));
    let draft=compare_call(&mut rt,&relay,&browser,7,"compare:draft-points",json!([{"compareId":id,"route":{"runtime":"codex","model":"judge"}}]));
    assert_eq!(draft,json!({"ok":true,"points":["Check the answer","Name the missing evidence"]}));
    assert_eq!(engine.sends.lock().unwrap().len(),9);
    let saved=locust_core::compare::CompareStore::from_store(&store).unwrap().get(&id).unwrap().unwrap();
    assert_eq!(saved.point_drafts.len(),1);
    assert!(locust_core::compare::begin_operation(&store,&id).is_ok(),"a completed browser draft no longer owns the comparison");
}

#[test]
fn job221_browser_compare_unknown_start_keeps_the_column_and_duplicate_ask_starts_nothing(){
    use serde_json::json;
    let (root,store)=temp_store("desk-compare-unknown");
    let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    engine.lose_next.store(true,Ordering::Release);
    let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
    let answer=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(false));
    assert_eq!(answer["ok"],true,"unknown must not restore the draft: {answer}");
    assert_eq!(answer["data"]["refused"],json!([]));
    assert!(answer["data"]["compare"]["slots"][0]["refused"].as_str().unwrap().contains("not confirmed"));
    let id=answer["data"]["compare"]["compareId"].as_str().unwrap();
    let saved=locust_core::compare::CompareStore::from_store(&store).unwrap().get(id).unwrap().unwrap();
    assert!(saved.slots[0].mission_ids.is_empty()&&saved.slots[0].refused.is_none(),"not a definite refusal");
    let before=engine.sends.lock().unwrap().len();
    let retry=compare_call(&mut rt,&relay,&browser,3,"compare:retry",json!([id,"a"]));
    assert_eq!(retry["ok"],false,"{retry}");
    assert!(retry["error"]["message"].as_str().unwrap().contains("not confirmed"));
    assert_eq!(engine.sends.lock().unwrap().len(),before);
}

fn compare_keep_fixture(conflict:bool){
    use serde_json::json;
    let (root,store)=temp_store(if conflict{"desk-compare-conflict"}else{"desk-compare-keep"});
    let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
    std::fs::write(folder.join("a.txt"),"before a\n").unwrap();std::fs::write(folder.join("b.txt"),"before b\n").unwrap();
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
    let start=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(true));
    assert_eq!(start["ok"],true,"{start}");
    let id=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
    let a=start["data"]["compare"]["slots"][0]["missionIds"][0].as_str().unwrap().to_owned();
    let b=start["data"]["compare"]["slots"][1]["missionIds"][0].as_str().unwrap().to_owned();
    let copies=locust_core::compare_copies::compare_root(&store);
    let a_copy=copies.join(format!("{id}-a"));let b_copy=copies.join(format!("{id}-b"));
    std::fs::write(a_copy.join("a.txt"),"from a\n").unwrap();std::fs::write(a_copy.join("b.txt"),"also a\n").unwrap();
    std::fs::write(b_copy.join("a.txt"),"from b\n").unwrap();
    if conflict{std::fs::write(folder.join("b.txt"),"my change\n").unwrap();}
    let snapshot=|dir:&Path|[std::fs::read(dir.join("a.txt")).unwrap(),std::fs::read(dir.join("b.txt")).unwrap()];
    let original=snapshot(&folder);let first_copy=snapshot(&a_copy);let second_copy=snapshot(&b_copy);
    *engine.live.lock().unwrap()=Ok(vec![a.clone(),b.clone(),"m_unrelated".into()]);
    let kept=compare_call(&mut rt,&relay,&browser,3,"compare:keep",json!([id,"a"]));
    assert_eq!(*engine.stops.lock().unwrap(),vec![b],"only exact losing mission is stopped");
    let saved=locust_core::compare::CompareStore::from_store(&store).unwrap().get(&id).unwrap().unwrap();
    if conflict{
        assert_eq!(kept["ok"],false,"{kept}");
        assert!(kept["error"]["message"].as_str().unwrap().contains("nothing was put into your folder"));
        assert!(saved.kept.is_none());assert_eq!(snapshot(&folder),original);assert_eq!(snapshot(&a_copy),first_copy);assert_eq!(snapshot(&b_copy),second_copy);
    }else{
        assert_eq!(kept["ok"],true,"{kept}");
        assert_eq!(snapshot(&folder),first_copy);assert!(saved.kept.is_some());
        assert!(!a_copy.exists()&&!b_copy.exists());
    }
}
#[test]
fn job221_browser_compare_keep_brings_in_exact_copy_only(){compare_keep_fixture(false);}
#[test]
fn job221_browser_compare_keep_conflict_preserves_every_original_and_copy_byte(){compare_keep_fixture(true);}

#[test]
fn job221_browser_compare_all_existing_writes_wait_for_the_same_window_operation_and_unknown_check_refuses(){
    use serde_json::json;
    let (root,store)=temp_store("desk-compare-shared");
    let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
    let start=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(false));
    let id=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
    let operation=locust_core::compare::begin_operation(&store,&id).unwrap();
    for(q,channel,args) in [
        (3,"compare:ask",json!([id,"Again"])),
        (4,"compare:retry",json!([id,"a"])),
        (5,"compare:add-model",json!([{"compareId":id,"route":{"runtime":"codex","model":"third"}}])),
        (6,"compare:judge",json!([{"compareId":id,"route":{"runtime":"codex","model":"judge"}}])),
        (7,"compare:draft-points",json!([{"compareId":id,"route":{"runtime":"codex","model":"judge"}}])),
        (8,"compare:keep",json!([id,"a"])),
    ]{
        let answer=compare_call(&mut rt,&relay,&browser,q,channel,args);
        assert_eq!(answer["ok"],false,"{channel}: {answer}");
        assert_eq!(answer["message"].as_str().or_else(||answer["error"]["message"].as_str()),Some(locust_core::compare::OPERATION_BUSY),"{channel}: {answer}");
    }
    assert_eq!(engine.sends.lock().unwrap().len(),2);
    assert!(engine.stops.lock().unwrap().is_empty());
    drop(operation);
    *engine.checks.lock().unwrap()=Err("The check list could not be read.".into());
    let judge=compare_call(&mut rt,&relay,&browser,9,"compare:judge",json!([{"compareId":id,"route":{"runtime":"codex","model":"judge"}}]));
    assert_eq!(judge["ok"],false,"{judge}");assert_eq!(judge["error"]["message"],"The check list could not be read.");
    assert_eq!(engine.sends.lock().unwrap().len(),2);
}

#[test]
fn job221_browser_compare_wrong_project_and_unknown_live_keep_never_touch_a_file(){
    use serde_json::json;
    let (root,store)=temp_store("desk-compare-wrong");
    let folder=root.0.join("project");let other=root.0.join("other");std::fs::create_dir(&folder).unwrap();std::fs::create_dir(&other).unwrap();
    for path in [&folder,&other]{std::fs::write(path.join("a.txt"),"original\n").unwrap();}
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
    let start=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(true));
    let id=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
    let copy=locust_core::compare_copies::compare_root(&store).join(format!("{id}-a"));
    std::fs::write(copy.join("a.txt"),"column\n").unwrap();
    rt.update(|s,_|{s.home.folder_path=Some(other.to_string_lossy().into_owned());mirror_desk(s);});
    let wrong=compare_call(&mut rt,&relay,&browser,3,"compare:keep",json!([id,"a"]));
    assert_eq!(wrong["ok"],false,"{wrong}");
    assert!(wrong["error"]["message"].as_str().unwrap().contains("project could not be read"));
    assert_eq!(std::fs::read(other.join("a.txt")).unwrap(),b"original\n");
    assert!(engine.stops.lock().unwrap().is_empty());
    rt.update(|s,_|{s.home.folder_path=Some(folder.to_string_lossy().into_owned());mirror_desk(s);});
    let mission=start["data"]["compare"]["slots"][0]["missionIds"][0].as_str().unwrap();
    let ledger_path=store.ledger_dir().unwrap().join(format!("{mission}.jsonl"));
    let original_ledger=std::fs::read_to_string(&ledger_path).unwrap();
    let mut rows:Vec<serde_json::Value>=original_ledger.lines().map(|l|serde_json::from_str(l).unwrap()).collect();
    rows[0]["metadata"]["command"]["cwd"]=json!(other.to_string_lossy());
    std::fs::write(&ledger_path,rows.iter().map(|row|format!("{row}\n")).collect::<String>()).unwrap();
    let wrong_copy=compare_call(&mut rt,&relay,&browser,4,"compare:keep",json!([id,"a"]));
    assert_eq!(wrong_copy["ok"],false,"{wrong_copy}");
    assert!(wrong_copy["error"]["message"].as_str().unwrap().contains("copy could not be read"));
    assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(),b"original\n");
    assert!(engine.stops.lock().unwrap().is_empty());
    std::fs::write(&ledger_path,original_ledger).unwrap();
    *engine.live.lock().unwrap()=Err("Unknown live list".into());
    let unknown=compare_call(&mut rt,&relay,&browser,5,"compare:keep",json!([id,"a"]));
    assert_eq!(unknown["ok"],false,"{unknown}");
    assert_eq!(unknown["error"]["message"],"Unknown live list");
    assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(),b"original\n");
    assert_eq!(std::fs::read(copy.join("a.txt")).unwrap(),b"column\n");
    assert!(engine.stops.lock().unwrap().is_empty());
}

// Electron main/index.ts:8389–8403: the encrypted paired browser reaches
// the same benchmark runner as the window's controls.
fn job223_scored_origin(rt:&mut rune::Runtime<State>,relay:&FakeRelay,browser:&DeskBrowser)->String{
    let start=compare_call(rt,relay,browser,2,"compare:start",compare_start_request(false));
    assert_eq!(start["ok"],true,"{start}");
    let id=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
    let judge=compare_call(rt,relay,browser,3,"compare:judge",serde_json::json!([{"compareId":id,"route":{"runtime":"codex","model":"judge"}}]));
    assert_eq!(judge["ok"],true,"{judge}");
    id
}
#[test]
fn job223_browser_rerun_checks_only_its_recorded_child_and_shares_the_operation(){
    use serde_json::json;
    use locust_core::compare::{CompareStore,RerunStep};
    let (root,store)=temp_store("desk-rerun-check");
    let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
    let origin=job223_scored_origin(&mut rt,&relay,&browser);
    let other=root.0.join("other");std::fs::create_dir(&other).unwrap();
    std::fs::write(folder.join("own.txt"),"origin bytes").unwrap();
    std::fs::write(other.join("other.txt"),"other bytes").unwrap();
    // No linked child yet: its own workspace/recovery checks cannot mask
    // a bypass of the scored origin's project admission.
    let index=store.root().join("compares.json");
    let before=std::fs::read(&index).unwrap();
    assert!(CompareStore::from_store(&store).unwrap().get(&origin).unwrap().unwrap().reruns.is_empty());
    rt.update(|s,_|{s.home.folder_path=Some(other.to_string_lossy().into_owned());mirror_desk(s);});
    let wrong=compare_call(&mut rt,&relay,&browser,4,"compare:rerun",json!([origin,1,true]));
    assert_eq!(wrong["ok"],false,"{wrong}");
    assert_eq!(engine.sends.lock().unwrap().len(),3);
    assert_eq!(std::fs::read(&index).unwrap(),before,"a wrong-project Run again must create no comparison");
    assert_eq!(std::fs::read(folder.join("own.txt")).unwrap(),b"origin bytes");
    assert_eq!(std::fs::read(other.join("other.txt")).unwrap(),b"other bytes");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(),1);
    assert_eq!(std::fs::read_dir(&other).unwrap().count(),1);
    rt.update(|s,_|{s.home.folder_path=Some(folder.to_string_lossy().into_owned());mirror_desk(s);});
    let start=compare_call(&mut rt,&relay,&browser,5,"compare:rerun",json!([origin,1,true]));
    assert_eq!(start["ok"],true,"{start}");
    assert_eq!(start["compare"]["compareId"],origin);
    let mut child=None;
    pump_until(&mut rt,"benchmark waiting for exact child check",|s|{
        let rows=s.compare.rerun_progress.lock().unwrap();
        child=rows.iter().find(|p|p.origin_id==origin&&p.step==RerunStep::Checking).and_then(|p|p.compare_id.clone());
        child.is_some()||rows.is_empty()
    });
    let child=child.unwrap();
    let comparisons=CompareStore::from_store(&store).unwrap();
    let row=comparisons.get(&child).unwrap().unwrap();
    assert_eq!(row.rerun_of.as_deref(),Some(origin.as_str()));
    assert_eq!(row.slots.iter().map(|c|c.mission_ids.len()).collect::<Vec<_>>(),vec![1,1]);
    assert_eq!(engine.sends.lock().unwrap().len(),5);
    assert!(locust_core::compare::begin_operation(&store,&origin).is_err(),"the desktop shares the active origin operation");
    let duplicate=compare_call(&mut rt,&relay,&browser,6,"compare:rerun",json!([origin,1,true]));
    assert_eq!(duplicate["ok"],false,"{duplicate}");
    assert_eq!(compare_call(&mut rt,&relay,&browser,7,"compare:rerun-checked",json!([origin,origin])),false);
    assert_eq!(engine.sends.lock().unwrap().len(),5);
    // A stale progress address is not sufficient if the saved row no
    // longer belongs to this origin. No other batch may be checked.
    let path=store.root().join("compares.json");
    let before=std::fs::read(&path).unwrap();
    let mut altered:serde_json::Value=serde_json::from_slice(&before).unwrap();
    altered["compares"].as_array_mut().unwrap().iter_mut().find(|r|r["compareId"]==child).unwrap()["rerunOf"]=json!("cmp_wrong");
    std::fs::write(&path,altered.to_string()).unwrap();
    let refused=compare_call(&mut rt,&relay,&browser,8,"compare:rerun-checked",json!([origin,child]));
    std::fs::write(&path,&before).unwrap();
    assert_eq!(refused,false);
    assert_eq!(compare_call(&mut rt,&relay,&browser,9,"compare:rerun-checked",json!([origin,child])),true);
    assert_eq!(compare_call(&mut rt,&relay,&browser,10,"compare:rerun-checked",json!([origin,child])),false);
    pump_until(&mut rt,"benchmark settled",|s|s.compare.rerun_progress.lock().unwrap().is_empty());
    let row=comparisons.get(&child).unwrap().unwrap();
    assert!(row.settled);
    assert!(row.judge.is_some());
    assert_eq!(engine.sends.lock().unwrap().len(),6);
}
#[test]
fn job223_browser_rerun_stop_names_only_its_admitted_mission_and_waits_for_end(){
    use serde_json::json;
    use locust_core::compare::CompareStore;
    let (root,store)=temp_store("desk-rerun-stop");
    let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
    let origin=job223_scored_origin(&mut rt,&relay,&browser);
    let (seen,heard)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel();
    *engine.hold.lock().unwrap()=Some((seen,wait));
    let start=compare_call(&mut rt,&relay,&browser,4,"compare:rerun",json!([origin,3,false]));
    assert_eq!(start["ok"],true,"{start}");
    let mut held=false;pump_until(&mut rt,"held column admission",|_|{held|=heard.try_recv().is_ok();held});
    let mission=engine.sends.lock().unwrap().last().unwrap().mission.clone();
    *engine.live.lock().unwrap()=Ok(vec![mission.clone(),"other-mission".into()]);
    let comparisons=CompareStore::from_store(&store).unwrap();
    let child=comparisons.get(&origin).unwrap().unwrap().reruns[0].clone();
    desk_frame(&relay,&browser,5,json!([{"kind":"call","id":"stop","channel":"compare:rerun-stop","args":json!([origin]).to_string()}]));
    pump_until(&mut rt,"stop receipt",|_|job219_desk_answer(&relay,&browser,"stop").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"stop").unwrap()["ok"],true);
    release.send(()).unwrap();
    pump_until(&mut rt,"exact stop reached engine",|s|!engine.stops.lock().unwrap().is_empty()||s.compare.rerun_progress.lock().unwrap().is_empty());
    assert_eq!(*engine.stops.lock().unwrap(),vec![mission.clone()]);
    assert!(!comparisons.get(&child).unwrap().unwrap().settled,"a requested Stop is not its ending");
    *engine.live.lock().unwrap()=Ok(vec!["other-mission".into()]);
    pump_until(&mut rt,"stopped benchmark settles",|s|s.compare.rerun_progress.lock().unwrap().is_empty());
    assert!(comparisons.get(&child).unwrap().unwrap().settled);
    assert_eq!(comparisons.get(&origin).unwrap().unwrap().reruns.len(),1);
    assert_eq!(engine.sends.lock().unwrap().len(),4,"no second column or second benchmark starts after Stop");
}
#[test]
fn job223_browser_rerun_unknown_live_or_admission_never_becomes_finished_or_retried(){
    use serde_json::json;
    use locust_core::compare::CompareStore;
    for unknown_send in [false,true]{
        let (root,store)=temp_store("desk-rerun-unknown");
        let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
        let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
        let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
        let origin=job223_scored_origin(&mut rt,&relay,&browser);
        let (seen,heard)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel();
        *engine.hold.lock().unwrap()=Some((seen,wait));
        let answer=compare_call(&mut rt,&relay,&browser,4,"compare:rerun",json!([origin,3,!unknown_send]));
        assert_eq!(answer["ok"],true,"{answer}");
        let mut held=false;pump_until(&mut rt,"held column admission",|_|{held|=heard.try_recv().is_ok();held});
        if unknown_send{engine.lose_next.store(true,Ordering::Release);}else{*engine.live.lock().unwrap()=Err("fixture engine reply lost".into());}
        release.send(()).unwrap();
        pump_until(&mut rt,"unknown benchmark releases its worker",|s|{
            let rows=s.compare.rerun_progress.lock().unwrap();
            rows.is_empty()||rows.iter().any(|r|r.step==locust_core::compare::RerunStep::Checking)
        });
        assert!(rt.state.compare.rerun_progress.lock().unwrap().is_empty(),"unknown live reply must never reach Checking");
        let comparisons=CompareStore::from_store(&store).unwrap();
        let row=comparisons.get(&origin).unwrap().unwrap();
        assert_eq!(row.reruns.len(),1);
        let child=comparisons.get(&row.reruns[0]).unwrap().unwrap();
        assert!(!child.settled);
        assert!(child.judge.is_none());
        // What it had begun is told to stop, and nothing else is.
        let begun:Vec<String>=child.slots.iter().flat_map(|c|c.mission_ids.iter().cloned()).collect();
        let stops=engine.stops.lock().unwrap().clone();
        assert!(stops.iter().all(|id|begun.contains(id)),"{stops:?} of {begun:?}");
        assert_eq!(stops.is_empty(),unknown_send,"{stops:?}");
        if unknown_send{
            assert_eq!(engine.sends.lock().unwrap().len(),4);
            assert!(matches!(locust_core::compare::begin_operation(&store,&child.compare_id),Err(e) if e==locust_core::compare::UNKNOWN_COMPARISON));
        }else{assert_eq!(engine.sends.lock().unwrap().len(),5);}
        // An owner that says nothing is live is not a terminal receipt.
        // Keep this scenario unknown even after the owner answers again.
        // The deliberate recovery witness separately supplies a real end.
        if !unknown_send {
            let mission=child.slots[0].mission_ids.last().unwrap();
            let path=store.write_path(mission).unwrap();
            let mut records:Vec<serde_json::Value>=std::fs::read_to_string(&path).unwrap().lines().map(|l|serde_json::from_str(l).unwrap()).collect();
            let end=records.iter().position(|r|r["event"]["type"]=="run.completed").unwrap();
            records.remove(end);
            std::fs::write(path,records.iter().map(|r|format!("{r}\n")).collect::<String>()).unwrap();
        }
        *engine.live.lock().unwrap()=Ok(vec![]);
        let count=engine.sends.lock().unwrap().len();
        let repeat=compare_call(&mut rt,&relay,&browser,5,"compare:rerun",json!([origin,1,false]));
        assert_eq!(repeat["ok"],false,"an unsettled prior measurement is still held: {repeat}");
        assert_eq!(engine.sends.lock().unwrap().len(),count);
    }
}

// A linked measurement stopped while the owner reply was lost retains
// its worktree; the actual Run again channel must use the same checked
// recovery as startup, but only on this deliberate press.
#[cfg(unix)]
#[test]
fn job225_deliberate_rerun_recovers_only_its_ended_linked_copy_before_a_new_batch(){
    use locust_core::compare::{CompareStore,CompareSlotId,CompareRoute,CreateCompareInput,RerunStep,UNKNOWN_COMPARISON};
    use serde_json::json;
    let (root,store)=temp_store("desk-rerun-deliberate-recovery");
    let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
    let git=|args:&[&str]|assert!(std::process::Command::new("git").current_dir(&folder).args(args).output().unwrap().status.success());
    git(&["init","-q"]);std::fs::write(folder.join("note.txt"),"original\n").unwrap();
    git(&["add","."]);git(&["-c","user.name=Fixture","-c","user.email=fixture@example.invalid","-c","commit.gpgsign=false","commit","-qm","initial"]); // public-guard: allow
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
    let start=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(true));
    assert_eq!(start["ok"],true,"{start}");
    let origin=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
    let judge=compare_call(&mut rt,&relay,&browser,3,"compare:judge",json!([{"compareId":origin,"route":{"runtime":"codex","model":"judge"}}]));
    assert_eq!(judge["ok"],true,"{judge}");

    let (seen,heard)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel();
    *engine.hold.lock().unwrap()=Some((seen,wait));
    assert_eq!(compare_call(&mut rt,&relay,&browser,4,"compare:rerun",json!([origin,3,false]))["ok"],true);
    let mut held=false;pump_until(&mut rt,"first column of old batch held",|_|{held|=heard.try_recv().is_ok();held});
    let mission=engine.sends.lock().unwrap().last().unwrap().mission.clone();
    *engine.live.lock().unwrap()=Ok(vec![mission.clone(),"unrelated-run".into()]);
    engine.lose_after_stop.store(true,Ordering::Release);
    desk_frame(&relay,&browser,5,json!([{"kind":"call","id":"stop-old","channel":"compare:rerun-stop","args":json!([origin]).to_string()}]));
    pump_until(&mut rt,"Stop requested",|_|job219_desk_answer(&relay,&browser,"stop-old").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"stop-old").unwrap()["ok"],true);
    release.send(()).unwrap();
    pump_until(&mut rt,"unconfirmed stop returns the batch's operation",|s|s.compare.rerun_progress.lock().unwrap().is_empty());
    // Its end was never confirmed, so it is told once more as the batch lets go. No other run is.
    assert_eq!(*engine.stops.lock().unwrap(),vec![mission.clone(),mission.clone()]);
    let comparisons=CompareStore::from_store(&store).unwrap();
    let child=comparisons.get(&origin).unwrap().unwrap().reruns[0].clone();
    let copy=locust_core::compare_copies::compare_root(&store).join(locust_core::compare::compare_tree_id(&child,CompareSlotId::A));
    let origin_copy=locust_core::compare_copies::compare_root(&store).join(locust_core::compare::compare_tree_id(&origin,CompareSlotId::A));
    let count=engine.sends.lock().unwrap().len();
    assert_eq!(count,4,"Stop must not start another column or batch");
    let still_held=||{
        assert_eq!(comparisons.get(&origin).unwrap().unwrap().reruns,[child.clone()],"no new batch was admitted");
        let old=comparisons.get(&child).unwrap().unwrap();
        assert!(!old.settled&&copy.is_dir(),"this exact copy is still held");
        assert_eq!(old.slots[0].mission_ids,[mission.clone()]);
        assert_eq!(engine.sends.lock().unwrap().len(),count,"no second admission");
        assert!(origin_copy.is_dir(),"the scored origin must not be tidied");
    };
    still_held();
    let refused=|rt:&mut rune::Runtime<State>,q:u64|{
        let answer=compare_call(rt,&relay,&browser,q,"compare:rerun",json!([origin,1,true]));
        assert_eq!(answer["ok"],false,"{answer}");still_held();answer
    };
    // This is specifically the child's fresh read, not an unknown
    // origin admission: its first fresh owner read is authoritative.
    *engine.live_answers.lock().unwrap()=std::collections::VecDeque::from([Ok(vec![]),Err("Fixture child's reply lost".into())]);
    let unknown=refused(&mut rt,6);
    assert_eq!(unknown["message"],UNKNOWN_COMPARISON);
    // A named live run is not terminal permission to remove a copy.
    *engine.live.lock().unwrap()=Ok(vec![mission.clone(),"unrelated-run".into()]);
    refused(&mut rt,7);
    *engine.live.lock().unwrap()=Ok(vec!["unrelated-run".into()]);
    let ledger=store.write_path(&mission).unwrap();
    let terminal=std::fs::read_to_string(&ledger).unwrap();
    let mut no_end:Vec<serde_json::Value>=terminal.lines().map(|l|serde_json::from_str(l).unwrap()).collect();
    let last=no_end.iter().position(|r|r["event"]["type"]=="run.completed").unwrap();
    no_end.remove(last);
    std::fs::write(&ledger,no_end.iter().map(|r|format!("{r}\n")).collect::<String>()).unwrap();
    refused(&mut rt,8);
    std::fs::write(&ledger,&terminal).unwrap();
    let mut wrong_copy:Vec<serde_json::Value>=terminal.lines().map(|l|serde_json::from_str(l).unwrap()).collect();
    wrong_copy[0]["metadata"]["command"]["cwd"]=json!(folder.to_string_lossy());
    std::fs::write(&ledger,wrong_copy.iter().map(|r|format!("{r}\n")).collect::<String>()).unwrap();
    refused(&mut rt,9);
    std::fs::write(&ledger,&terminal).unwrap();
    // A held child gate or a changed durable link may not be tidied by
    // this parent. Use another real parent row so recovery can read it.
    let held=locust_core::compare::begin_operation(&store,&child).unwrap();
    refused(&mut rt,10);
    drop(held);
    let other_parent=comparisons.create(CreateCompareInput{
        teammate_id:None,prompt:"Another comparison".into(),routes:vec![CompareRoute::new("codex","a"),CompareRoute::new("codex","b")],
        changes:false,changes_in:None,blind:false,base:None,rerun_of:None,
    }).unwrap();
    let path=store.root().join("compares.json");
    let correct=std::fs::read(&path).unwrap();
    let mut altered:serde_json::Value=serde_json::from_slice(&correct).unwrap();
    altered["compares"].as_array_mut().unwrap().iter_mut().find(|r|r["compareId"]==child).unwrap()["rerunOf"]=json!(other_parent.compare_id);
    std::fs::write(&path,altered.to_string()).unwrap();
    refused(&mut rt,11);
    altered["compares"].as_array_mut().unwrap().iter_mut().find(|r|r["compareId"]==child).unwrap()["settled"]=json!(true);
    std::fs::write(&path,altered.to_string()).unwrap();
    let wrong_parent=compare_call(&mut rt,&relay,&browser,12,"compare:rerun",json!([origin,1,true]));
    assert_eq!(wrong_parent["ok"],false,"a settled row still needs its own parent: {wrong_parent}");
    assert_eq!(engine.sends.lock().unwrap().len(),count);
    assert!(copy.is_dir());
    std::fs::write(&path,&correct).unwrap();
    let other=root.0.join("another-project");std::fs::create_dir(&other).unwrap();
    rt.update(|s,_|{s.home.folder_path=Some(other.to_string_lossy().into_owned());mirror_desk(s);});
    refused(&mut rt,13);
    rt.update(|s,_|{s.home.folder_path=Some(folder.to_string_lossy().into_owned());mirror_desk(s);});
    // No background retry, cleanup, or new timer: the old batch remains
    // unchanged through ordinary window looks until the explicit press.
    for _ in 0..10{rt.frame(0.016);}
    still_held();
    let invalid=compare_call(&mut rt,&relay,&browser,14,"compare:rerun",json!([origin,2,true]));
    assert_eq!(invalid,json!({"ok":false,"message":"Run it again once, or three times."}));
    still_held();
    let next=compare_call(&mut rt,&relay,&browser,15,"compare:rerun",json!([origin,1,true]));
    assert_eq!(next["ok"],true,"the later deliberate press recovers its settled copy: {next}");
    let old=comparisons.get(&child).unwrap().unwrap();
    assert!(old.settled&&!copy.exists(),"the checked end permits cleanup of the old copy");
    assert_eq!(old.slots[0].mission_ids,[mission]);
    assert!(origin_copy.is_dir(),"the scored origin remains");
    let mut next_child=None;
    pump_until(&mut rt,"new measurement waits for checks",|s|{
        next_child=s.compare.rerun_progress.lock().unwrap().iter().find(|p|p.origin_id==origin&&p.step==RerunStep::Checking).and_then(|p|p.compare_id.clone());next_child.is_some()
    });
    let next_child=next_child.unwrap();
    assert_ne!(child,next_child);
    assert_eq!(comparisons.get(&origin).unwrap().unwrap().reruns,[child,next_child.clone()]);
    assert_eq!(engine.sends.lock().unwrap().len(),count+2,"only the two new columns were asked");
    // Keep this second measurement on a lost owner answer too; a
    // deliberate recovery must not mistake git's refused removal as tidy.
    *engine.live.lock().unwrap()=Err("Fixture owner reply lost after the checks".into());
    desk_frame(&relay,&browser,16,json!([{"kind":"call","id":"stop-next","channel":"compare:rerun-stop","args":json!([origin]).to_string()}]));
    pump_until(&mut rt,"new Stop answered",|_|job219_desk_answer(&relay,&browser,"stop-next").is_some());
    pump_until(&mut rt,"new measurement released",|s|s.compare.rerun_progress.lock().unwrap().is_empty());
    assert!(!comparisons.get(&next_child).unwrap().unwrap().settled);
    let locked=locust_core::compare_copies::compare_root(&store).join(locust_core::compare::compare_tree_id(&next_child,CompareSlotId::A));
    assert!(locked.is_dir());
    git(&["worktree","lock",locked.to_str().unwrap()]);
    *engine.live.lock().unwrap()=Ok(vec!["unrelated-run".into()]);
    let incomplete=compare_call(&mut rt,&relay,&browser,17,"compare:rerun",json!([origin,1,true]));
    assert_eq!(incomplete["ok"],false,"git's refused worktree cleanup is not a settlement: {incomplete}");
    assert!(!comparisons.get(&next_child).unwrap().unwrap().settled);
    assert_eq!(engine.sends.lock().unwrap().len(),count+2,"no extra start after the failed cleanup");
    git(&["worktree","unlock",locked.to_str().unwrap()]);
    git(&["worktree","prune","--expire","now"]);
    let repaired=compare_call(&mut rt,&relay,&browser,18,"compare:rerun",json!([origin,1,true]));
    assert_eq!(repaired["ok"],true,"{repaired}");
    assert!(comparisons.get(&next_child).unwrap().unwrap().settled);
    pump_until(&mut rt,"third measurement waits for checks",|s|s.compare.rerun_progress.lock().unwrap().iter().any(|p|p.origin_id==origin&&p.step==RerunStep::Checking));
    desk_frame(&relay,&browser,19,json!([{"kind":"call","id":"stop-final","channel":"compare:rerun-stop","args":json!([origin]).to_string()}]));
    pump_until(&mut rt,"final Stop answered",|_|job219_desk_answer(&relay,&browser,"stop-final").is_some());
    pump_until(&mut rt,"final measurement released",|s|s.compare.rerun_progress.lock().unwrap().is_empty());
    assert_eq!(engine.sends.lock().unwrap().len(),count+4,"no extra start on cleanup");
}

#[cfg(unix)]
#[test]
fn job225_rerun_recovers_a_lost_settlement_only_when_its_exact_cleanup_is_complete(){
    use locust_core::compare::{CompareStore,CompareSlotId,RerunStep};
    use serde_json::json;
    let (root,store)=temp_store("desk-rerun-settlement-lost");
    let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
    let git=|args:&[&str]|assert!(std::process::Command::new("git").current_dir(&folder).args(args).output().unwrap().status.success());
    git(&["init","-q"]);std::fs::write(folder.join("note.txt"),"original\n").unwrap();
    git(&["add","."]);git(&["-c","user.name=Fixture","-c","user.email=fixture@example.invalid","-c","commit.gpgsign=false","commit","-qm","initial"]); // public-guard: allow
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
    let start=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(true));
    assert_eq!(start["ok"],true,"{start}");
    let origin=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
    assert_eq!(compare_call(&mut rt,&relay,&browser,3,"compare:judge",json!([{"compareId":origin,"route":{"runtime":"codex","model":"judge"}}]))["ok"],true);
    assert_eq!(compare_call(&mut rt,&relay,&browser,4,"compare:rerun",json!([origin,1,true]))["ok"],true);
    let mut child=None;pump_until(&mut rt,"previous benchmark waits for checks",|s|{
        child=s.compare.rerun_progress.lock().unwrap().iter().find(|p|p.origin_id==origin&&p.step==RerunStep::Checking).and_then(|p|p.compare_id.clone());child.is_some()
    });
    let child=child.unwrap();
    let comparisons=CompareStore::from_store(&store).unwrap();
    let copy_root=locust_core::compare_copies::compare_root(&store);
    let copy=copy_root.join(locust_core::compare::compare_tree_id(&child,CompareSlotId::A));
    let other_copy=copy_root.join(locust_core::compare::compare_tree_id(&child,CompareSlotId::B));
    let origin_copy=copy_root.join(locust_core::compare::compare_tree_id(&origin,CompareSlotId::A));
    assert!(copy.is_dir()&&other_copy.is_dir());
    desk_frame(&relay,&browser,5,json!([{"kind":"call","id":"stop-to-tidy","channel":"compare:rerun-stop","args":json!([origin]).to_string()}]));
    pump_until(&mut rt,"Stop answered",|_|job219_desk_answer(&relay,&browser,"stop-to-tidy").is_some());
    pump_until(&mut rt,"cleanup completed",|s|s.compare.rerun_progress.lock().unwrap().is_empty());
    let old=comparisons.get(&child).unwrap().unwrap();
    assert!(old.settled&&!copy.exists()&&!other_copy.exists());
    // Precisely the durable state if tidy succeeded but its final
    // CompareStore::settle write failed. No new admission is fabricated.
    let index=store.root().join("compares.json");
    let mut unfinished:serde_json::Value=serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
    unfinished["compares"].as_array_mut().unwrap().iter_mut().find(|r|r["compareId"]==child).unwrap()["settled"]=json!(false);
    std::fs::write(&index,unfinished.to_string()).unwrap();
    let count=engine.sends.lock().unwrap().len();
    let refused=|rt:&mut rune::Runtime<State>,q:u64|{
        let reply=compare_call(rt,&relay,&browser,q,"compare:rerun",json!([origin,1,true]));
        assert_eq!(reply["ok"],false,"{reply}");
        assert!(!comparisons.get(&child).unwrap().unwrap().settled);
        assert_eq!(comparisons.get(&origin).unwrap().unwrap().reruns,[child.clone()]);
        assert_eq!(engine.sends.lock().unwrap().len(),count);
    };
    let absent=copy_root.with_extension("held");
    std::fs::rename(&copy_root,&absent).unwrap();
    std::fs::write(&copy_root,"not a readable directory").unwrap();
    refused(&mut rt,6);
    std::fs::remove_file(&copy_root).unwrap();
    std::fs::rename(&absent,&copy_root).unwrap();
    let outside=root.0.join("unrelated");std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("keep.txt"),"keep").unwrap();
    std::os::unix::fs::symlink(&outside,&copy).unwrap();
    refused(&mut rt,7);
    assert!(std::fs::symlink_metadata(&copy).unwrap().is_symlink()&&outside.join("keep.txt").is_file());
    std::fs::remove_file(&copy).unwrap();
    // A copy from a partially finished cleanup must not be treated as
    // completely absent; even its manifest is evidence to keep.
    let manifest=copy_root.join(format!("{}.manifest.json",locust_core::compare::compare_tree_id(&child,CompareSlotId::A)));
    std::fs::write(&manifest,"{}").unwrap();
    refused(&mut rt,8);assert!(manifest.exists());std::fs::remove_file(&manifest).unwrap();
    let ledger=store.write_path(old.slots[0].mission_ids.last().unwrap()).unwrap();
    let correct=std::fs::read_to_string(&ledger).unwrap();
    let mut wrong:Vec<serde_json::Value>=correct.lines().map(|l|serde_json::from_str(l).unwrap()).collect();
    wrong[0]["metadata"]["command"]["cwd"]=json!(outside.join(copy.file_name().unwrap()).to_string_lossy());
    std::fs::write(&ledger,wrong.iter().map(|r|format!("{r}\n")).collect::<String>()).unwrap();
    refused(&mut rt,9);
    std::fs::write(&ledger,&correct).unwrap();
    let mut wrong_project:Vec<serde_json::Value>=correct.lines().map(|l|serde_json::from_str(l).unwrap()).collect();
    wrong_project[0]["metadata"]["workspaceId"]=json!(locust_core::people::workspace_id(&outside));
    std::fs::write(&ledger,wrong_project.iter().map(|r|format!("{r}\n")).collect::<String>()).unwrap();
    refused(&mut rt,10);
    std::fs::write(&ledger,&correct).unwrap();
    let branch=format!("locust/{}",locust_core::compare::compare_tree_id(&child,CompareSlotId::A));
    git(&["branch",&branch]);
    refused(&mut rt,11);
    git(&["branch","-D",&branch]);
    // A deleted directory alone is not proof that git removed the
    // worktree record. The shortcut must not run git's mutating actions.
    git(&["worktree","add","--detach",copy.to_str().unwrap()]);
    std::fs::remove_dir_all(&copy).unwrap();
    refused(&mut rt,12);
    git(&["worktree","prune","--expire","now"]);
    assert!(!copy.exists()&&!other_copy.exists());
    let next=compare_call(&mut rt,&relay,&browser,13,"compare:rerun",json!([origin,1,true]));
    assert_eq!(next["ok"],true,"a deliberate press may mark an already-cleaned exact child settled: {next}");
    assert!(comparisons.get(&child).unwrap().unwrap().settled);
    assert!(!copy.exists()&&!other_copy.exists()&&origin_copy.is_dir());
    pump_until(&mut rt,"new benchmark safely waits",|s|s.compare.rerun_progress.lock().unwrap().iter().any(|p|p.origin_id==origin&&p.step==RerunStep::Checking));
    assert_eq!(engine.sends.lock().unwrap().len(),count+2);
    desk_frame(&relay,&browser,14,json!([{"kind":"call","id":"stop-new","channel":"compare:rerun-stop","args":json!([origin]).to_string()}]));
    pump_until(&mut rt,"new Stop answered",|_|job219_desk_answer(&relay,&browser,"stop-new").is_some());
    pump_until(&mut rt,"new benchmark settled",|s|s.compare.rerun_progress.lock().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn job223_browser_rerun_never_admits_a_replaced_column_copy(){
    use serde_json::json;
    use locust_core::compare::{CompareStore,CompareSlotId};
    let (root,store)=temp_store("desk-rerun-copy-authority");
    let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
    let git=|args:&[&str]|assert!(std::process::Command::new("git").current_dir(&folder).args(args).output().unwrap().status.success());
    git(&["init","-q"]);std::fs::write(folder.join("note.txt"),"project\n").unwrap();
    git(&["add","."]);git(&["-c","user.name=Fixture","-c","user.email=fixture@example.invalid","-c","commit.gpgsign=false","commit","-qm","initial"]);
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
    let start=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(true));
    assert_eq!(start["ok"],true,"{start}");
    let origin=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
    let judge=compare_call(&mut rt,&relay,&browser,3,"compare:judge",json!([{"compareId":origin,"route":{"runtime":"codex","model":"judge"}}]));
    assert_eq!(judge["ok"],true,"{judge}");
    let (seen,heard)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel();
    *engine.hold.lock().unwrap()=Some((seen,wait));
    let start=compare_call(&mut rt,&relay,&browser,4,"compare:rerun",json!([origin,1,false]));
    assert_eq!(start["ok"],true,"{start}");
    let mut held=false;pump_until(&mut rt,"held first column",|_|{held|=heard.try_recv().is_ok();held});
    let comparisons=CompareStore::from_store(&store).unwrap();
    let child=comparisons.get(&origin).unwrap().unwrap().reruns[0].clone();
    let outside=root.0.join("unrelated");std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("note.txt"),"outside\n").unwrap();
    let copy=locust_core::compare_copies::compare_root(&store).join(locust_core::compare::compare_tree_id(&child,CompareSlotId::B));
    std::os::unix::fs::symlink(&outside,&copy).unwrap();
    release.send(()).unwrap();
    pump_until(&mut rt,"refused copy releases worker",|s|s.compare.rerun_progress.lock().unwrap().is_empty());
    assert_eq!(engine.sends.lock().unwrap().len(),4,"the replaced B copy never reaches the engine");
    let row=comparisons.get(&child).unwrap().unwrap();
    assert!(!row.settled);
    assert!(row.slots[1].mission_ids.is_empty());
    assert_eq!(std::fs::read_to_string(outside.join("note.txt")).unwrap(),"outside\n");
}

#[cfg(unix)]
#[test]
fn job223_browser_rerun_keeps_copy_when_column_receipt_changes_before_judge_or_cleanup(){
    use serde_json::json;
    use locust_core::compare::{CompareStore,RerunStep};
    for during_judge in [false,true] {
        let (root,store)=temp_store("desk-rerun-receipt");
        let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
        let git=|args:&[&str]|assert!(std::process::Command::new("git").current_dir(&folder).args(args).output().unwrap().status.success());
        git(&["init","-q"]);std::fs::write(folder.join("note.txt"),"original\n").unwrap();
        git(&["add","."]);git(&["-c","user.name=Fixture","-c","user.email=fixture@example.invalid","-c","commit.gpgsign=false","commit","-qm","initial"]);
        let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
        let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
        let start=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(true));
        assert_eq!(start["ok"],true,"{start}");
        let origin=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
        let judge=compare_call(&mut rt,&relay,&browser,3,"compare:judge",json!([{"compareId":origin,"route":{"runtime":"codex","model":"judge"}}]));
        assert_eq!(judge["ok"],true,"{judge}");
        let start=compare_call(&mut rt,&relay,&browser,4,"compare:rerun",json!([origin,1,true]));
        assert_eq!(start["ok"],true,"{start}");
        let mut child=None;pump_until(&mut rt,"waiting for checks",|s|{
            child=s.compare.rerun_progress.lock().unwrap().iter().find(|p|p.step==RerunStep::Checking).and_then(|p|p.compare_id.clone());child.is_some()
        });
        let child=child.unwrap();
        let comparisons=CompareStore::from_store(&store).unwrap();
        let row=comparisons.get(&child).unwrap().unwrap();
        let copy=locust_core::compare_copies::compare_root(&store).join(locust_core::compare::compare_tree_id(&child,locust_core::compare::CompareSlotId::B));
        assert!(copy.is_dir());
        let (seen,heard)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel();
        if during_judge{
            *engine.hold.lock().unwrap()=Some((seen,wait));
            assert_eq!(compare_call(&mut rt,&relay,&browser,5,"compare:rerun-checked",json!([origin,child])),true);
            let mut held=false;pump_until(&mut rt,"judge's answer held",|_|{held|=heard.try_recv().is_ok();held});
        }
        // Keep the physical copy intact; change just the recorded command
        // cwd. A copy of the correct name is not authority by itself.
        let file=store.write_path(row.slots[1].mission_ids.last().unwrap()).unwrap();
        let text=std::fs::read_to_string(&file).unwrap();
        let mut records:Vec<serde_json::Value>=text.lines().map(|l|serde_json::from_str(l).unwrap()).collect();
        records[0]["metadata"]["command"]["cwd"]=json!(folder.to_string_lossy());
        std::fs::write(&file,records.iter().map(|r|format!("{r}\n")).collect::<String>()).unwrap();
        if during_judge{release.send(()).unwrap();}else{
            assert_eq!(compare_call(&mut rt,&relay,&browser,5,"compare:rerun-checked",json!([origin,child])),true);
        }
        pump_until(&mut rt,"wrong receipt refuses completion",|s|s.compare.rerun_progress.lock().unwrap().is_empty());
        let row=comparisons.get(&child).unwrap().unwrap();
        assert!(!row.settled,"unproved copy must not be removed");
        assert!(copy.is_dir());
        assert_eq!(engine.sends.lock().unwrap().len(),if during_judge{6}else{5},"a wrong receipt before Judge must not send a judge");
    }
}

#[cfg(unix)]
#[test]
fn job223_browser_rerun_never_retries_an_unproved_failed_column_or_treats_missing_end_as_done(){
    use serde_json::json;
    use locust_core::compare::{CompareStore,CompareSlotId};
    for missing_end in [false,true]{
        let (root,store)=temp_store("desk-rerun-retry-receipt");
        let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
        let git=|args:&[&str]|assert!(std::process::Command::new("git").current_dir(&folder).args(args).output().unwrap().status.success());
        git(&["init","-q"]);std::fs::write(folder.join("note.txt"),"original\n").unwrap();
        git(&["add","."]);git(&["-c","user.name=Fixture","-c","user.email=fixture@example.invalid","-c","commit.gpgsign=false","commit","-qm","initial"]);
        let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
        let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
        let start=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(true));
        assert_eq!(start["ok"],true,"{start}");
        let origin=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
        let judge=compare_call(&mut rt,&relay,&browser,3,"compare:judge",json!([{"compareId":origin,"route":{"runtime":"codex","model":"judge"}}]));
        assert_eq!(judge["ok"],true,"{judge}");
        let (seen_a,heard_a)=std::sync::mpsc::channel();let (release_a,wait_a)=std::sync::mpsc::channel();
        *engine.hold.lock().unwrap()=Some((seen_a,wait_a));
        let start=compare_call(&mut rt,&relay,&browser,4,"compare:rerun",json!([origin,1,false]));
        assert_eq!(start["ok"],true,"{start}");
        let mut held=false;pump_until(&mut rt,"first held",|_|{held|=heard_a.try_recv().is_ok();held});
        let (seen_b,heard_b)=std::sync::mpsc::channel();let (release_b,wait_b)=std::sync::mpsc::channel();
        *engine.hold.lock().unwrap()=Some((seen_b,wait_b));
        release_a.send(()).unwrap();
        let mut held=false;pump_until(&mut rt,"second held",|_|{held|=heard_b.try_recv().is_ok();held});
        let comparisons=CompareStore::from_store(&store).unwrap();
        let child=comparisons.get(&origin).unwrap().unwrap().reruns[0].clone();
        let row=comparisons.get(&child).unwrap().unwrap();
        let file=store.write_path(row.slots[0].mission_ids.last().unwrap()).unwrap();
        let mut records:Vec<serde_json::Value>=std::fs::read_to_string(&file).unwrap().lines().map(|l|serde_json::from_str(l).unwrap()).collect();
        let end=records.iter().position(|r|r["event"]["type"]=="run.completed").unwrap();
        if missing_end{records.remove(end);}else{
            records[0]["metadata"]["command"]["cwd"]=json!(folder.to_string_lossy());
            records[end]["event"]["type"]=json!("run.failed");
            records[end]["event"]["payload"]=json!({"message":"Fixture failed"});
        }
        std::fs::write(file,records.iter().map(|r|format!("{r}\n")).collect::<String>()).unwrap();
        release_b.send(()).unwrap();
        pump_until(&mut rt,"unproved record releases worker",|s|s.compare.rerun_progress.lock().unwrap().is_empty());
        let row=comparisons.get(&child).unwrap().unwrap();
        assert!(!row.settled);
        assert!(row.judge.is_none());
        assert_eq!(engine.sends.lock().unwrap().len(),5);
        assert!(locust_core::compare_copies::compare_root(&store).join(locust_core::compare::compare_tree_id(&child,CompareSlotId::A)).is_dir());
    }
}

#[test]
fn job226_browser_ask_skips_refused_and_never_admitted_columns() {
    use serde_json::json;
    use locust_core::compare::{CompareStore,CompareSlotId,CompareRoute};
    let (root,store)=temp_store("desk-compare-eligible");
    let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();
    let folder=folder.canonicalize().unwrap();
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    let (mut rt,browser)=compare_pair(store.clone(),&folder,&relay,engine.clone());
    let start=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(false));
    assert_eq!(start["ok"],true,"{start}");
    let id=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
    let comparisons=CompareStore::from_store(&store).unwrap();
    comparisons.refuse(&id,CompareSlotId::A,"The fixture refused this column.").unwrap();
    let before=comparisons.add_column(&id,CompareRoute::new("codex","c")).unwrap();
    assert_eq!(before.slots.len(),3);
    assert!(before.slots[0].refused.is_some()&&!before.slots[0].mission_ids.is_empty());
    assert!(before.slots[2].mission_ids.is_empty()&&before.slots[2].refused.is_none());
    let ask=compare_call(&mut rt,&relay,&browser,3,"compare:ask",json!([id,"Only admitted answers"]));
    assert_eq!(ask["ok"],true,"{ask}");
    let calls=engine.sends.lock().unwrap();
    assert_eq!(calls.len(),3,"one further send, only to the eligible column");
    assert_eq!(calls[2].prior.as_deref(),before.slots[1].mission_ids.last().map(String::as_str));
    assert_eq!(calls[2].prompt,"Only admitted answers");
    let after=comparisons.get(&id).unwrap().unwrap();
    assert_eq!(after.slots[0].mission_ids,before.slots[0].mission_ids);
    assert_eq!(after.slots[0].refused,before.slots[0].refused);
    assert_eq!(after.slots[1].mission_ids.len(),2);
    assert!(after.slots[2].mission_ids.is_empty());
}

#[test]
fn job228_browser_draft_does_not_accept_points_from_an_unended_record(){
    use serde_json::json;
    let (root,store)=temp_store("desk-draft-unended");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let relay=FakeRelay::new();let engine=CompareWireEngine::new(store.clone());
    let (mut rt,browser)=compare_pair(store.clone(),&project,&relay,engine.clone());
    let start=compare_call(&mut rt,&relay,&browser,2,"compare:start",compare_start_request(false));
    assert_eq!(start["ok"],true,"{start}");
    let id=start["data"]["compare"]["compareId"].as_str().unwrap().to_owned();
    engine.draft_unended.store(true,Ordering::Release);
    let draft=compare_call(&mut rt,&relay,&browser,3,"compare:draft-points",json!([{"compareId":id,"route":{"runtime":"codex","model":"judge"}}]));
    let calls=engine.sends.lock().unwrap();
    assert_eq!(calls.len(),3);
    let mission=&calls[2].mission;
    let recorded=locust_core::desk_compare::snapshot(&store,mission).unwrap();
    assert!(recorded.run_end.is_none());
    assert_eq!(draft["ok"],false,"an absent process does not make its unended draft a valid answer: {draft}");
    assert_eq!(draft["message"],"The recorded points could not be read. Write them yourself, or pick another model.");
    assert!(draft.get("points").is_none());
}
