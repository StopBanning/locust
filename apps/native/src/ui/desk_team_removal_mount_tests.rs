// The paired browser's actual Team action uses the desktop worker, not a
// second implementation of its cascade. Fake engine only.
struct DRemoveEngine {
    calls:Mutex<Vec<String>>,
}
impl locust_core::engine_api::EngineApi for DRemoveEngine {
    fn send(&self,_:locust_core::native::Send,_:locust_core::native::Origin)->Result<locust_core::engine::Started,String>{panic!("not a send")}
    fn stop(&self,id:&str)->Result<String,String>{
        self.calls.lock().unwrap().push(id.to_owned());
        Err("fixture refused Stop".into())
    }
    fn owns(&self,_:&str)->bool{false}
    fn running(&self)->Vec<String>{vec!["m_d_removed".into(),"m_d_other".into()]}
    fn waiting(&self)->Vec<locust_core::approval::Request>{vec![]}
    fn decide(&self,_:&str,_:locust_core::approval::Decision,_:Option<String>)->Result<(),String>{panic!("not Decide")}
    fn answer(&self,_:&str,_:Vec<(String,Vec<String>)>)->Result<(),String>{panic!("not Answer")}
    fn save_rule_and_decide(&self,_:&locust_core::approval::Request,_:locust_core::approval_rules::RuleEffect)->Result<(),String>{panic!("not a rule")}
    fn carry(&self,_:&str,_:&str,_:Option<&str>)->Result<(String,Option<String>,String),String>{panic!("not carry")}
    fn shut_down(&self){}
    fn wait_for_shutdown(&self){}
    fn room_notices(&self)->Vec<locust_core::room_tasks::RoomNotice>{vec![]}
}

// App.tsx:7134–7163; main/index.ts:7432–7450.
#[test]
fn job221_d_browser_remove_stops_only_its_runs_and_uses_the_real_cascade() {
    use serde_json::json;
    let(root,store)=temp_store("desk-d-removal");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let team=json!({"schemaVersion":1,"teammates":[
        {"teammateId":"t_first","name":"First","hue":"lime","role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}},
        {"teammateId":"t_second","name":"Second","hue":"lime","role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}}],
        "missionOwners":{"m_d_removed":"t_first","m_d_other":"t_second"},"settings":{}});
    store.save_json("teammates.json",&team).unwrap();
    let room=locust_core::room_store::create(&store,"Fixture",&["t_first".into(),"t_second".into()]).unwrap();
    locust_core::routines::save(&store,json!({"name":"Read","teammateId":"t_first","steps":["Read"]})).unwrap();
    locust_core::tune_lesson_store::add(&store,locust_core::tune_lesson_store::NewTuneLesson{
        teammate_id:"t_first",compare_id:"cmp_fixture",lesson:&locust_core::tune::TuneLessonDraft{when:"Reading".into(),r#do:"Check it".into(),because:"Fixture".into(),confidence:locust_core::tune::TuneLessonConfidence::Low}}).unwrap();
    locust_core::teammate_skills::add(&store,"t_first",&locust_core::tune::TuneSkill{
        name:"fixture-skill".into(),description:"When reading".into(),body:"Check.".into()},Some("cmp_fixture")).unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    let engine=Arc::new(DRemoveEngine{calls:Mutex::default()});
    rt.update(|s,_|{
        s.home.folder_path=Some(project.to_string_lossy().into_owned());
        s.teammates=crate::native::parse_roster(&team.to_string()).unwrap();
        s.mission_owners.insert("m_d_removed".into(),"t_first".into());
        s.mission_owners.insert("m_d_other".into(),"t_second".into());
        s.phone_anywhere_link.desk_reads.lock().unwrap().action_engine=Some(engine.clone());
    });
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|{poll_desk(s);});
    let browser=pair_desk_browser(&mut rt,&relay);let call=job219_request;
    desk_frame(&relay,&browser,1,json!([call("inactive","teammates:remove",json!("t_first"))]));
    pump_until(&mut rt,"inactive removal refused",|_|job219_desk_answer(&relay,&browser,"inactive").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"inactive").unwrap()["refused"],true);
    assert!(engine.calls.lock().unwrap().is_empty());
    desk_frame(&relay,&browser,2,json!([{"kind":"take","id":"take-removal"}]));
    pump_until(&mut rt,"active",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-removal").is_some());
    desk_frame(&relay,&browser,3,json!([call("remove","teammates:remove",json!("t_first"))]));
    pump_until(&mut rt,"removal lands and Stop issued",|s|
        job219_desk_answer(&relay,&browser,"remove").is_some()&&
        !engine.calls.lock().unwrap().is_empty()&&!s.teammates.iter().any(|t|t.id=="t_first"));
    assert_eq!(job219_read_value(&relay,&browser,"remove"),json!({"ok":true,"data":{}}));
    assert_eq!(&*engine.calls.lock().unwrap(),&["m_d_removed".to_owned()]);
    let kept=locust_core::people::team(&store).unwrap();
    assert_eq!(kept["missionOwners"],json!({"m_d_other":"t_second"}));
    assert_eq!(kept["teammates"][0]["teammateId"],"t_second");
    assert_eq!(locust_core::room_store::get(&store,&room.room_id).unwrap().unwrap().teammate_ids,vec!["t_second".to_owned()]);
    assert!(locust_core::routines::list(&store).unwrap()["routines"].as_array().unwrap().is_empty());
    assert!(locust_core::tune_lesson_store::list_checked(&store,Some("t_first")).unwrap().is_empty());
    assert!(locust_core::teammate_skills::list_checked(&store,Some("t_first")).unwrap().is_empty());
    desk_frame(&relay,&browser,4,json!([call("again","teammates:remove",json!("t_first"))]));
    pump_until(&mut rt,"duplicate refused",|_|job219_desk_answer(&relay,&browser,"again").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"again")["ok"],false);
    assert_eq!(engine.calls.lock().unwrap().len(),1);
    let path=store.root().join("teammates.json");
    std::fs::write(&path,b"damaged").unwrap();
    desk_frame(&relay,&browser,5,json!([call("damaged","teammates:remove",json!("t_second"))]));
    pump_until(&mut rt,"damaged roster refused",|_|job219_desk_answer(&relay,&browser,"damaged").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"damaged")["ok"],false);
    assert_eq!(std::fs::read(path).unwrap(),b"damaged");
    assert_eq!(engine.calls.lock().unwrap().len(),1);
}
