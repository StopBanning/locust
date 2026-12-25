// Through the existing paired browser fixture, covered by the actual
// DeskHost's access check and own registered worker. No cloud or provider.
#[test]
fn job220_d1_browser_conversation_writes_and_trash_use_the_saved_profile() {
    use serde_json::json;
    let (root,store)=temp_store("d1-saved-profile");
    let project=root.0.join("project");
    std::fs::create_dir(&project).unwrap();
    let project=project.canonicalize().unwrap();
    let team=json!({"schemaVersion":1,"teammates":[
        {"teammateId":"t_first","name":"First","hue":"lime","role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}},
        {"teammateId":"t_second","name":"Second","hue":"lime","role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}}],
        "missionOwners":{"m_d1":"t_first"},"missionTitles":{"m_d1":"Old title"},"settings":{}});
    store.save_json("teammates.json",&team).unwrap();
    let writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,"m_d1","A saved question","account-default","codex","codex",&[],None,
        &json!({"workspaceId":locust_core::people::workspace_id(&project),"mode":"ask"})).unwrap();
    drop(writer);
    let relay=FakeRelay::new();
    let engine=BrowserEngine::new(store.clone());
    let mut rt=job219_browser_action_window(store.clone(),&relay,engine,&project);
    let browser=pair_desk_browser(&mut rt,&relay);
    let request=job219_request;
    let rename=json!({"missionId":"m_d1","title":"New title"});
    desk_frame(&relay,&browser,1,json!([request("inactive","teammates:renameMission",rename.clone())]));
    pump_until(&mut rt,"inactive refused",|_|job219_desk_answer(&relay,&browser,"inactive").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"inactive").unwrap()["refused"],true);
    desk_frame(&relay,&browser,2,json!([{"kind":"take","id":"take-d1"}]));
    pump_until(&mut rt,"active browser",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-d1").is_some());
    let mut q=3;
    for (rid,channel,body) in [
        ("rename","teammates:renameMission",rename),
        ("pin","teammates:pinMission",json!({"missionId":"m_d1","pinned":true})),
        ("settle","teammates:settleMission",json!({"missionId":"m_d1"})),
        ("assign","teammates:assign",json!({"missionId":"m_d1","teammateId":"t_second"})),
    ] {
        desk_frame(&relay,&browser,q,json!([request(rid,channel,body)])); q+=1;
        pump_until(&mut rt,rid,|_|job219_desk_answer(&relay,&browser,rid).is_some());
        assert_eq!(job219_read_value(&relay,&browser,rid),json!({"ok":true,"data":{}}));
    }
    pump_until(&mut rt,"organization receipt landed",|s|s.org.titles.get("m_d1").is_some_and(|title|title=="New title")&&s.org.pins.contains(&"m_d1".to_owned())&&s.org.settled.contains_key("m_d1"));
    let saved=locust_core::desk_reads::profile_json(&store,"teammates.json").unwrap().unwrap();
    assert_eq!(saved["missionTitles"]["m_d1"],"New title");
    assert!(saved["missionPins"].as_array().unwrap().contains(&json!("m_d1")));
    assert!(saved["missionSettled"].as_object().unwrap().contains_key("m_d1"));
    assert_eq!(saved["missionOwners"]["m_d1"],"t_second");

    let path=store.root().join("teammates.json");
    std::fs::write(&path,b"not json").unwrap();
    desk_frame(&relay,&browser,q,json!([request("damaged","teammates:renameMission",json!({"missionId":"m_d1","title":"must not replace"}))]));q+=1;
    pump_until(&mut rt,"damaged store refused",|_|job219_desk_answer(&relay,&browser,"damaged").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"damaged")["ok"],false);
    assert_eq!(std::fs::read(&path).unwrap(),b"not json");
    // The legacy organization reader accepts a wrong-shaped optional
    // field as empty; this checked writer must not overwrite it.
    let mut malformed=saved.clone();
    malformed["missionPins"]=json!({"wrong-shape":"keep me"});
    store.save_json("teammates.json",&malformed).unwrap();
    desk_frame(&relay,&browser,q,json!([request("bad-field","teammates:renameMission",json!({"missionId":"m_d1","title":"cannot replace"}))]));q+=1;
    pump_until(&mut rt,"malformed organization field refused",|_|job219_desk_answer(&relay,&browser,"bad-field").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"bad-field")["ok"],false);
    assert_eq!(locust_core::desk_reads::profile_json(&store,"teammates.json").unwrap().unwrap(),malformed);
    store.save_json("teammates.json",&saved).unwrap();

    for (rid,channel,body) in [
        ("deleted","mission:delete",json!("m_d1")),
        ("duplicate","mission:delete",json!("m_d1")),
        ("listed","mission:trash:list",json!(null)),
        ("restored","mission:restore",json!("m_d1")),
        ("listed-after","mission:trash:list",json!(null))
    ] {
        desk_frame(&relay,&browser,q,json!([request(rid,channel,body)]));q+=1;
        pump_until(&mut rt,rid,|_|job219_desk_answer(&relay,&browser,rid).is_some());
        let answer=job219_read_value(&relay,&browser,rid);
        match rid {
            "duplicate"=>assert_eq!(answer["error"]["code"],"NOT_FOUND"),
            "listed"=>assert_eq!(answer["data"]["missions"][0]["missionId"],"m_d1"),
            "listed-after"=>assert_eq!(answer["data"]["missions"],json!([])),
            "restored"=>assert_eq!(answer,json!({"ok":true,"data":{"count":1}})),
            _=>assert_eq!(answer,json!({"ok":true})),
        }
    }
    assert!(store.ledger_dir().unwrap().join("m_d1.jsonl").is_file());
    let trash=store.ledger_dir().unwrap().join(locust_core::trash::TRASH_DIR);
    std::fs::remove_dir(&trash).unwrap();
    std::fs::write(&trash,b"damaged trash").unwrap();
    desk_frame(&relay,&browser,q,json!([request("bad-trash","mission:trash:list",json!(null))]));
    pump_until(&mut rt,"bad trash read refused",|_|job219_desk_answer(&relay,&browser,"bad-trash").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"bad-trash")["error"]["code"],"STORAGE_UNAVAILABLE");
    assert_eq!(std::fs::read(&trash).unwrap(),b"damaged trash");
}

struct D1CarryEngine {
    store:locust_core::store::Store,
    calls: Mutex<Vec<(String,String,Option<String>,Option<String>)>>,
    lost: std::sync::atomic::AtomicBool,
    missing_receipt: std::sync::atomic::AtomicBool,
    live: Mutex<Result<Vec<String>,String>>,
}
impl locust_core::engine_api::EngineApi for D1CarryEngine {
    fn send(&self,_:locust_core::native::Send,_:locust_core::native::Origin)->Result<locust_core::engine::Started,String>{panic!("not a new send")}
    fn stop(&self,_:&str)->Result<String,String>{panic!("not Stop")}
    fn owns(&self,_:&str)->bool{false}
    fn running(&self)->Vec<String>{vec![]}
    fn running_now(&self)->Result<Vec<String>,String>{self.live.lock().unwrap().clone()}
    fn waiting(&self)->Vec<locust_core::approval::Request>{vec![]}
    fn decide(&self,_:&str,_:locust_core::approval::Decision,_:Option<String>)->Result<(),String>{panic!("not Decide")}
    fn answer(&self,_:&str,_:Vec<(String,Vec<String>)>)->Result<(),String>{panic!("not Answer")}
    fn save_rule_and_decide(&self,_:&locust_core::approval::Request,_:locust_core::approval_rules::RuleEffect)->Result<(),String>{panic!("not a rule")}
    fn carry(&self,_:&str,_:&str,_:Option<&str>)->Result<(String,Option<String>,String),String>{panic!("carry with its recorded account")}
    fn carry_with(&self,mission:&str,runtime:&str,model:Option<&str>,also:&locust_core::carry_on::CarryOnAlso)->Result<(String,Option<String>,String),String>{
        self.calls.lock().unwrap().push((mission.into(),runtime.into(),model.map(str::to_owned),also.account.clone()));
        if self.lost.load(Ordering::Acquire){return Err("Locust's engine did not answer: held fixture".into())}
        if self.missing_receipt.load(Ordering::Acquire){return Ok(("m_without_receipt".into(),None,"ask".into()))}
        let writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&self.store,"m_carried_d1","Carried","fixture-model","claude","claude",&[],None,&serde_json::json!({"mode":"ask"})).unwrap();
        drop(writer);
        Ok(("m_carried_d1".into(),None,"ask".into()))
    }
    fn shut_down(&self){}
    fn wait_for_shutdown(&self){}
    fn room_notices(&self)->Vec<locust_core::room_tasks::RoomNotice>{vec![]}
}

// main/index.ts:4377–4382: the button's actual IPC takes the original turn
// and the new route, and hands back the engine's admitted mission id.
#[test]
fn job220_d1_browser_carry_replies_with_ledger_receipt_and_does_not_retry_unknown() {
    use serde_json::json;
    let(root,store)=temp_store("d1-carry");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,"m_old_d1","Original","fixture","codex","codex",&[],None,&json!({"mode":"ask"})).unwrap();
    drop(writer);
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    let engine=Arc::new(D1CarryEngine{store:store.clone(),calls:Mutex::default(),lost:std::sync::atomic::AtomicBool::new(false),missing_receipt:std::sync::atomic::AtomicBool::new(false),live:Mutex::new(Ok(vec![]))});
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());s.phone_anywhere_link.desk_reads.lock().unwrap().action_engine=Some(engine.clone());});
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|{poll_desk(s);});
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take-carry"}]));
    pump_until(&mut rt,"active",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-carry").is_some());
    let request=|rid:&str|json!({"kind":"call","id":rid,"channel":"mission:carry-on","args":json!(["m_old_d1",{"runtime":"claude","model":"fixture-model"}]).to_string()});
    desk_frame(&relay,&browser,2,json!([request("carry")]));
    pump_until(&mut rt,"carry answered",|_|job219_desk_answer(&relay,&browser,"carry").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"carry"),json!({"ok":true,"missionId":"m_carried_d1"}));
    assert_eq!(&*engine.calls.lock().unwrap(),&[("m_old_d1".into(),"claude".into(),Some("fixture-model".into()),None)]);
    assert!(store.ledger_dir().unwrap().join("m_carried_d1.jsonl").is_file());
    engine.lost.store(true,Ordering::Release);
    desk_frame(&relay,&browser,3,json!([request("uncertain")]));
    pump_until(&mut rt,"unknown answer",|_|job219_desk_answer(&relay,&browser,"uncertain").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"uncertain").unwrap()["ok"],false);
    assert_eq!(engine.calls.lock().unwrap().len(),2);
    rt.update(|s,_|{poll_desk(s);});
    assert_eq!(engine.calls.lock().unwrap().len(),2);
    engine.lost.store(false,Ordering::Release);
    engine.missing_receipt.store(true,Ordering::Release);
    desk_frame(&relay,&browser,4,json!([request("missing-receipt")]));
    pump_until(&mut rt,"accepted receipt is absent",|_|job219_desk_answer(&relay,&browser,"missing-receipt").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"missing-receipt").unwrap()["ok"],false);
    assert_eq!(engine.calls.lock().unwrap().len(),3);

    // No destructive write from a held/unknown or live engine answer.
    let path=store.ledger_dir().unwrap().join("m_old_d1.jsonl");
    let request=job219_request;
    *engine.live.lock().unwrap()=Err("The engine did not answer.".into());
    desk_frame(&relay,&browser,5,json!([request("unknown-delete","mission:delete",json!("m_old_d1"))]));
    pump_until(&mut rt,"unknown engine",|_|job219_desk_answer(&relay,&browser,"unknown-delete").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"unknown-delete")["ok"],false);
    assert!(path.is_file());
    *engine.live.lock().unwrap()=Ok(vec!["m_old_d1".into()]);
    desk_frame(&relay,&browser,6,json!([request("live-delete","mission:delete",json!("m_old_d1"))]));
    pump_until(&mut rt,"live engine",|_|job219_desk_answer(&relay,&browser,"live-delete").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"live-delete")["error"]["code"],"LIVE");
    assert!(path.is_file());
}

// main/index.ts:9448–9455: seen remembers the app's own version, never a
// browser-supplied version. The next mounted view receives that receipt.
#[test]
fn job220_d1_browser_changelog_seen_writes_the_installed_version() {
    use serde_json::json;
    let(root,store)=temp_store("d1-changelog");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let relay=FakeRelay::new();let engine=BrowserEngine::new(store.clone());
    let mut rt=job219_browser_action_window(store.clone(),&relay,engine,&project);
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take-seen"}]));
    pump_until(&mut rt,"active",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-seen").is_some());
    rt.update(|s,_|s.home.changelog_marked=false);
    let request=|rid:&str,args:serde_json::Value|json!({"kind":"call","id":rid,"channel":"app:changelog-seen","args":args.to_string()});
    desk_frame(&relay,&browser,2,json!([request("seen",json!([]))]));
    pump_until(&mut rt,"seen receipt lands",|s|s.home.changelog_marked&&job219_desk_answer(&relay,&browser,"seen").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"seen"),json!({"$undefined":true}));
    let path=store.root().join("seen-version.json");
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap(),json!({"version":env!("CARGO_PKG_VERSION")}));
    std::fs::write(&path,b"damaged").unwrap();
    desk_frame(&relay,&browser,3,json!([request("bad-seen",json!([]))]));
    pump_until(&mut rt,"bad seen receipt refused",|_|job219_desk_answer(&relay,&browser,"bad-seen").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"bad-seen").unwrap()["ok"],false);
    assert_eq!(std::fs::read(&path).unwrap(),b"damaged");
}
