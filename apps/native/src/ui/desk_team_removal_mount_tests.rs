// The paired browser's actual Team action uses the desktop worker, not a
// second implementation of its cascade. Fake engine only.
struct DRemoveEngine {
    calls:Mutex<Vec<String>>,
    store:locust_core::store::Store,
    unknown_running:std::sync::atomic::AtomicBool,
}
impl locust_core::engine_api::EngineApi for DRemoveEngine {
    fn send(&self,_:locust_core::native::Send,_:locust_core::native::Origin)->Result<locust_core::engine::Started,String>{panic!("not a send")}
    fn stop(&self,id:&str)->Result<String,String>{
        let roster=locust_core::people::team(&self.store).unwrap();
        assert!(roster["teammates"].as_array().unwrap().iter().any(|row|row["teammateId"]=="t_first"),
            "Stop must reach the engine before the taken-off-roster write");
        self.calls.lock().unwrap().push(id.to_owned());
        Err("fixture refused Stop".into())
    }
    fn owns(&self,_:&str)->bool{false}
    fn running(&self)->Vec<String>{vec!["m_d_removed".into(),"m_d_other".into()]}
    fn running_now(&self)->Result<Vec<String>,String>{
        if self.unknown_running.load(Ordering::Acquire){Err("The fixture's fresh list did not answer.".into())}
        else{Ok(vec!["m_d_removed".into(),"m_d_other".into()])}
    }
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
    locust_core::routines::save(&store,json!({"name":"Read","teammateId":"t_first","steps":["Read"],"workspaceId":locust_core::people::workspace_id(&project)})).unwrap();
    locust_core::tune_lesson_store::add(&store,locust_core::tune_lesson_store::NewTuneLesson{
        teammate_id:"t_first",compare_id:"cmp_fixture",lesson:&locust_core::tune::TuneLessonDraft{when:"Reading".into(),r#do:"Check it".into(),because:"Fixture".into(),confidence:locust_core::tune::TuneLessonConfidence::Low}}).unwrap();
    locust_core::teammate_skills::add(&store,"t_first",&locust_core::tune::TuneSkill{
        name:"fixture-skill".into(),description:"When reading".into(),body:"Check.".into()},Some("cmp_fixture")).unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    let engine=Arc::new(DRemoveEngine{calls:Mutex::default(),store:store.clone(),unknown_running:std::sync::atomic::AtomicBool::new(false)});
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
    let team_path=store.root().join("teammates.json");
    let original=std::fs::read(&team_path).unwrap();
    engine.unknown_running.store(true,Ordering::Release);
    desk_frame(&relay,&browser,3,json!([call("unknown-running","teammates:remove",json!("t_first"))]));
    pump_until(&mut rt,"unknown live list refused",|_|job219_desk_answer(&relay,&browser,"unknown-running").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"unknown-running")["ok"],false);
    assert_eq!(std::fs::read(&team_path).unwrap(),original,"unknown is not a known empty running list");
    assert!(engine.calls.lock().unwrap().is_empty());
    assert_eq!(locust_core::room_store::get(&store,&room.room_id).unwrap().unwrap().teammate_ids,vec!["t_first".to_owned(),"t_second".to_owned()]);
    engine.unknown_running.store(false,Ordering::Release);
    desk_frame(&relay,&browser,4,json!([call("remove","teammates:remove",json!("t_first"))]));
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
    desk_frame(&relay,&browser,5,json!([call("again","teammates:remove",json!("t_first"))]));
    pump_until(&mut rt,"duplicate refused",|_|job219_desk_answer(&relay,&browser,"again").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"again")["ok"],false);
    assert_eq!(engine.calls.lock().unwrap().len(),1);
    let path=store.root().join("teammates.json");
    std::fs::write(&path,b"damaged").unwrap();
    desk_frame(&relay,&browser,6,json!([call("damaged","teammates:remove",json!("t_second"))]));
    pump_until(&mut rt,"damaged roster refused",|_|job219_desk_answer(&relay,&browser,"damaged").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"damaged")["ok"],false);
    assert_eq!(std::fs::read(path).unwrap(),b"damaged");
    assert_eq!(engine.calls.lock().unwrap().len(),1);
}

// index.ts:8787,8789. Shared Scout host, only its local notes and unposted
// comment edit. A fake GitHub runner fails if either edit attempts a look
// or a post. Corrupting a saved record must not turn it into empty Scout.
#[test]
fn job221_d_browser_scout_edits_the_existing_local_host_without_a_look() {
    use serde_json::json;
    let(root,store)=temp_store("desk-d-scout");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let seed=json!({"settings":{"on":false},"notes":["old note"],"cards":[
        {"cardId":"card-local","at":"2026-09-16T10:00:00Z","key":"comment-answer:fixture/project:30","urgency":"now","said":"A draft",
            "post":{"repository":"fixture/project","number":212,"message":"old draft"}},
        {"cardId":"card-locked","at":"2026-09-16T10:00:00Z","key":"comment-answer:fixture/project:31","urgency":"now","said":"A tried draft",
            "post":{"repository":"fixture/project","number":213,"message":"tried draft","attempted":true}}
    ]});
    store.save_json("scout.json",&seed).unwrap();
    let relay=FakeRelay::new();let engine=BrowserEngine::new(store.clone());
    let mut rt=job219_browser_action_window(store.clone(),&relay,engine,&project);
    pump_until(&mut rt,"the ordinary Scout host exists",|s|s.scout.host.is_some()&&s.scout.state.is_some());
    let host=rt.state.scout.host.as_ref().unwrap().clone();
    host.deps.set_gh_hook(Some(Arc::new(|_,_|panic!("notes and draft edits may not call GitHub"))));
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take-scout"}]));
    pump_until(&mut rt,"active",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-scout").is_some());
    let call=|id:&str,channel:&str,args:serde_json::Value|json!({"kind":"call","id":id,"channel":channel,"args":args.to_string()});
    desk_frame(&relay,&browser,2,json!([call("notes","scout:notes",json!(["- new note\n- another"]))]));
    pump_until(&mut rt,"new notes on the existing host",|s|job219_desk_answer(&relay,&browser,"notes").is_some()&&
        s.scout.state.as_ref().is_some_and(|state|state.notes==["new note","another"]));
    assert_eq!(job219_read_value(&relay,&browser,"notes")["notes"],json!(["new note","another"]));
    assert!(Arc::ptr_eq(rt.state.scout.host.as_ref().unwrap(),&host));
    desk_frame(&relay,&browser,3,json!([call("edit","scout:edit-post",json!(["card-local","new draft"]))]));
    pump_until(&mut rt,"post draft on the existing host",|s|job219_desk_answer(&relay,&browser,"edit").is_some()&&
        s.scout.state.as_ref().is_some_and(|state|state.cards.iter().any(|card|card.card_id=="card-local"&&card.fact.post.as_ref().is_some_and(|post|post.message=="new draft"))));
    let reply=job219_read_value(&relay,&browser,"edit");
    assert_eq!(reply["cards"][0]["post"]["message"],"new draft");
    desk_frame(&relay,&browser,4,json!([call("already-tried","scout:edit-post",json!(["card-locked","cannot replace"]))]));
    pump_until(&mut rt,"tried draft refused",|_|job219_desk_answer(&relay,&browser,"already-tried").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"already-tried").unwrap()["ok"],false);
    assert_eq!(host.scout.state().cards[1].fact.post.as_ref().unwrap().message,"tried draft");
    let path=store.root().join("scout.json");let saved:serde_json::Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["notes"],json!(["new note","another"]));
    assert_eq!(saved["cards"][0]["post"]["message"],"new draft");
    std::fs::write(&path,b"damaged").unwrap();
    desk_frame(&relay,&browser,5,json!([call("bad-note","scout:notes",json!(["cannot replace"]))]));
    pump_until(&mut rt,"bad note refused",|_|job219_desk_answer(&relay,&browser,"bad-note").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"bad-note").unwrap()["ok"],false);
    assert_eq!(std::fs::read(&path).unwrap(),b"damaged");
    desk_frame(&relay,&browser,6,json!([call("bad-edit","scout:edit-post",json!(["card-local","cannot replace"]))]));
    pump_until(&mut rt,"bad edit refused",|_|job219_desk_answer(&relay,&browser,"bad-edit").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"bad-edit").unwrap()["ok"],false);
    assert_eq!(std::fs::read(&path).unwrap(),b"damaged");
    assert_eq!(host.scout.state().notes,["new note","another"]);
}

struct Job222DeskRoomEngine{
    store:locust_core::store::Store,
    posts:Mutex<Vec<String>>,
    sends:Mutex<Vec<String>>,
}
impl locust_core::engine_api::EngineApi for Job222DeskRoomEngine{
    fn send(&self,job:locust_core::native::Send,origin:locust_core::native::Origin)->Result<locust_core::engine::Started,String>{
        let origin=origin.started_by.unwrap();
        let room=origin["roomId"].as_str().unwrap();let post=origin["postId"].as_str().unwrap();
        let held=locust_core::room_store::get(&self.store,room).unwrap().unwrap().posts.into_iter().find(|row|row.post_id==post).unwrap();
        assert!(held.starting.contains(&job.teammate.id));
        assert!(!held.queued.contains(&job.teammate.id));
        self.sends.lock().unwrap().push(job.teammate.id);
        Err("Locust's engine did not answer: fixture".into())
    }
    fn room_post(&self,store:&locust_core::store::Store,room:&str,text:&str,to:Option<&[String]>,workspace:Option<&std::path::Path>)->Result<locust_core::rooms::RoomPostOutcome,String>{
        self.posts.lock().unwrap().push(text.into());
        locust_core::rooms::post_to_room_for_test(self,store,room,text,to,workspace)
    }
    fn stop(&self,_:&str)->Result<String,String>{panic!("not a Stop")}
    fn owns(&self,_:&str)->bool{false}
    fn running(&self)->Vec<String>{vec![]}
    fn waiting(&self)->Vec<locust_core::approval::Request>{vec![]}
    fn decide(&self,_:&str,_:locust_core::approval::Decision,_:Option<String>)->Result<(),String>{panic!("not Decide")}
    fn answer(&self,_:&str,_:Vec<(String,Vec<String>)>)->Result<(),String>{panic!("not Answer")}
    fn save_rule_and_decide(&self,_:&locust_core::approval::Request,_:locust_core::approval_rules::RuleEffect)->Result<(),String>{panic!("not a rule")}
    fn carry(&self,_:&str,_:&str,_:Option<&str>)->Result<(String,Option<String>,String),String>{panic!("not carry")}
    fn shut_down(&self){}
    fn wait_for_shutdown(&self){}
    fn room_notices(&self)->Vec<locust_core::room_tasks::RoomNotice>{vec![]}
}
#[test]
fn job222_browser_and_desktop_room_post_share_the_engine_road(){
    use serde_json::json;
    let(root,store)=temp_store("desk-room-post");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let team=json!({"schemaVersion":1,"teammates":[
        {"teammateId":"t_first","name":"First","hue":"lime","role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z",
         "route":{"runtime":"codex","model":"account-default","mode":"ask"}}],"missionOwners":{},"settings":{}});
    store.save_json("teammates.json",&team).unwrap();
    locust_core::native::set_open_folder(&store,&project).unwrap();
    let room=locust_core::room_store::create(&store,"Fixture",&["t_first".into()]).unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    let engine=Arc::new(Job222DeskRoomEngine{store:store.clone(),posts:Mutex::default(),sends:Mutex::default()});
    rt.update(|s,_|{
        s.home.folder_path=Some(project.to_string_lossy().into_owned());
        s.teammates=crate::native::parse_roster(&team.to_string()).unwrap();
        s.phone_anywhere_link.desk_reads.lock().unwrap().action_engine=Some(engine.clone());
    });
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|{poll_desk(s);});
    let browser=pair_desk_browser(&mut rt,&relay);let call=job219_request;
    let request=json!({"roomId":room.room_id,"text":"Browser question"});
    desk_frame(&relay,&browser,1,json!([call("inactive","rooms:post",request.clone())]));
    pump_until(&mut rt,"inactive post refused",|_|job219_desk_answer(&relay,&browser,"inactive").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"inactive").unwrap()["refused"],true);
    assert!(engine.posts.lock().unwrap().is_empty());
    desk_frame(&relay,&browser,2,json!([{"kind":"take","id":"take-room"}]));
    pump_until(&mut rt,"active",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-room").is_some());
    desk_frame(&relay,&browser,3,json!([call("post","rooms:post",request)]));
    pump_until(&mut rt,"room receipt",|_|job219_desk_answer(&relay,&browser,"post").is_some());
    let answer=job219_read_value(&relay,&browser,"post");
    assert_eq!(answer["ok"],true);
    assert_eq!(answer["data"]["post"]["refused"]["t_first"],locust_core::room_store::START_UNCONFIRMED);
    assert_eq!(answer["data"]["refused"],json!([]));
    assert_eq!(&*engine.posts.lock().unwrap(),&["Browser question"]);
    drop(rt);
    // Second mounted window, actual desktop room button and same engine.
    let mut state=State::default();
    state.data=Some(store.clone());state.browser.initialized=true;
    state.teammates=crate::native::parse_roster(&team.to_string()).unwrap();
    state.rooms.active=crate::room_screen::RoomView::Room(room.room_id.clone());
    state.rooms.rooms=locust_core::room_store::list(&store).unwrap();
    state.rooms.draft.replace_text("Desktop question");
    crate::pages::show(&mut state,crate::pages::Page::Rooms);
    state.phone_anywhere_link.desk_reads.lock().unwrap().action_engine=Some(engine.clone());
    let mut rt=Box::new(rune::Runtime::new(state,|s,_|crate::room_screen::view(s,&Palette::new(true)),(1100.0,820.0),rune::Env::new(true,1.0)));
    rt.frame(0.05);press_key(&mut rt,"room-send");
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    loop{
        rt.update(|s,tx|{crate::room_screen::poll(s,tx);});rt.frame(0.05);
        if !rt.state.rooms.action_job.is_pending()&&rt.state.rooms.rooms[0].posts.len()==2{break;}
        assert!(std::time::Instant::now()<until,"desktop post did not arrive");
        std::thread::yield_now();
    }
    assert_eq!(&*engine.posts.lock().unwrap(),&["Browser question","Desktop question"]);
    assert_eq!(&*engine.sends.lock().unwrap(),&["t_first","t_first"]);
    assert!(locust_core::room_store::get(&store,&room.room_id).unwrap().unwrap().posts.iter().all(|post|post.starting==["t_first"]&&post.queued.is_empty()));
}

// Electron main/index.ts:8775–8794. Every browser action enters the same
// Scout host that Settings and Home already use. The fake gh input port
// sees the attempted receipt on disk before an unconfirmed post.
#[test]
fn job223_browser_scout_uses_one_checked_owner_and_never_retries_an_uncertain_post(){
    use serde_json::json;
    let(root,store)=temp_store("desk-scout-checked");
    let project=root.0.join("project");let other=root.0.join("other");
    std::fs::create_dir(&project).unwrap();std::fs::create_dir(&other).unwrap();
    let project=project.canonicalize().unwrap();let other=other.canonicalize().unwrap();
    std::fs::write(project.join("answer.txt"),"old").unwrap();std::fs::write(other.join("answer.txt"),"old").unwrap();
    let fixes=root.0.join("fixes");let copies=locust_core::routine_copy::RoutineCopies::new(&fixes);
    let fix=locust_core::scout::fix::new_fix_id();let wrong=locust_core::scout::fix::new_fix_id();
    std::fs::write(copies.make(&fix,&project).unwrap().join("answer.txt"),"new").unwrap();
    std::fs::write(copies.make(&wrong,&other).unwrap().join("answer.txt"),"wrong").unwrap();
    let card=|id:&str,key:&str|json!({"cardId":id,"at":"2026-09-16T10:00:00Z","key":key,"urgency":"now","said":"Fixture"});
    let mut post=card("card-post","comment-answer:fixture/project:3");
    post["post"]=json!({"repository":"fixture/project","number":3,"message":"fixture words"});
    let mut tune=card("card-tune","week:fixture");tune["tune"]=json!({"label":"Look less","everyMinutes":30});
    let mut ready=card("card-apply","check:fixture:fails");ready["fix"]=json!({"state":"ready","fixId":fix,"name":"Fixture","files":["answer.txt"],"missionId":"m_fix"});
    let mut elsewhere=card("card-wrong","check:wrong:fails");elsewhere["fix"]=json!({"state":"ready","fixId":wrong,"name":"Fixture","files":["answer.txt"],"missionId":"m_other"});
    let mut skip=card("card-skip","check:skip:fails");skip["fix"]=json!({"state":"held","why":"fixture"});
    let mut again=card("card-again","check:again:fails");again["fix"]=json!({"state":"unfixed","name":"Fixture","why":"fixture"});
    let seed=json!({"settings":{"on":false},"cards":[post,tune,ready,elsewhere,skip,again,card("card-dismiss","fixture")],"notes":["kept"]});
    store.save_json("scout.json",&seed).unwrap();
    store.save_json("scout-looks.json",&json!([])).unwrap();
    let relay=FakeRelay::new();let engine=BrowserEngine::new(store.clone());
    let mut rt=job219_browser_action_window(store.clone(),&relay,engine,&project);
    pump_until(&mut rt,"Scout loaded",|s|s.scout.host.is_some()&&s.scout.state.is_some());
    let host=rt.state.scout.host.as_ref().unwrap().clone();
    host.deps.set_fix_root(Some(fixes));
    host.deps.set_gh_hook(Some(Arc::new(|_,_|panic!("the off Scout must not look at GitHub"))));
    let held_ok=Arc::new(std::sync::atomic::AtomicBool::new(true));let known=held_ok.clone();
    host.deps.set_held_hook(Arc::new(move|_|if known.load(Ordering::Acquire){Ok(vec![])}else{Err("Held alerts unknown".into())}));
    let saved=store.root().join("scout.json");let disk=saved.clone();
    let posts=Arc::new(AtomicU64::new(0));let count=posts.clone();
    let here=std::thread::current().id();let expected=project.clone();
    host.deps.set_gh_input_hook(Some(Arc::new(move|args,folder,input|{
        assert_ne!(std::thread::current().id(),here);
        assert_eq!(folder,expected);assert_eq!(args,["api","repos/fixture/project/issues/3/comments","--method","POST","--input","-"]);
        assert_eq!(serde_json::from_str::<serde_json::Value>(input).unwrap(),json!({"body":"fixture words"}));
        let record:serde_json::Value=serde_json::from_slice(&std::fs::read(&disk).unwrap()).unwrap();
        assert_eq!(record["cards"][0]["post"]["attempted"],true);
        count.fetch_add(1,Ordering::SeqCst);
        Err(locust_core::scout::github::GhError::Failed("The comment could not be confirmed.".into()))
    })));
    let browser=pair_desk_browser(&mut rt,&relay);
    let call=|id:&str,channel:&str,args:serde_json::Value|json!({"kind":"call","id":id,"channel":channel,"args":args.to_string()});
    let mut q=1;
    let mut ask=|rt:&mut rune::Runtime<State>,id:&str,channel:&str,args:serde_json::Value|{
        desk_frame(&relay,&browser,q,json!([call(id,channel,args)]));q+=1;
        pump_until(rt,id,|_|job219_desk_answer(&relay,&browser,id).is_some());
        job219_desk_answer(&relay,&browser,id).unwrap()
    };
    assert_eq!(ask(&mut rt,"inactive","scout:post",json!(["card-post"]))["ok"],false);
    assert_eq!(posts.load(Ordering::SeqCst),0);
    // Read-only browser can read log.
    assert_eq!(ask(&mut rt,"log","scout:log",json!([]))["ok"],true);
    assert_eq!(job219_read_value(&relay,&browser,"log"),json!({"entries":[],"held":[]}));
    held_ok.store(false,Ordering::Release);
    assert_eq!(ask(&mut rt,"unknown-held","scout:log",json!([]))["ok"],false);
    held_ok.store(true,Ordering::Release);
    // Avoid borrowing the frame counter through the helper when taking.
    drop(ask);
    desk_frame(&relay,&browser,q,json!([{"kind":"take","id":"take-scout"}]));q+=1;
    pump_until(&mut rt,"browser active",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-scout").is_some());
    let mut ask=|rt:&mut rune::Runtime<State>,id:&str,channel:&str,args:serde_json::Value|{
        desk_frame(&relay,&browser,q,json!([call(id,channel,args)]));q+=1;
        pump_until(rt,id,|_|job219_desk_answer(&relay,&browser,id).is_some());
        job219_desk_answer(&relay,&browser,id).unwrap()
    };
    assert_eq!(ask(&mut rt,"set","scout:set",json!([{"goal":"Watch fixture","everyMinutes":60,"notify":false}]))["ok"],true);
    assert_eq!(job219_read_value(&relay,&browser,"set")["settings"]["everyMinutes"],60);
    for (i,bad) in [json!({"fixes":{"on":true}}),json!({"teammateId":"t_not_scout"}),json!({"quiet":{"from":8,"to":8}}),json!({"everyMinutes":1}),json!({"watches":{"unknown":true}}),json!({"notify":"yes"}),json!({"goal":123}),json!({"quiet":{"from":99,"to":4}}),json!({"briefAt":23}),json!({"watches":{"github":"yes"}})].into_iter().enumerate(){
        assert_eq!(ask(&mut rt,&format!("invalid-{i}"),"scout:set",json!([bad]))["ok"],false);
    }
    assert_eq!(ask(&mut rt,"bad-look-args","scout:look",json!([{"folder":other}]))["ok"],false);
    assert_eq!(ask(&mut rt,"bad-card-id","scout:dismiss",json!(["../outside"]))["ok"],false);
    assert_eq!(ask(&mut rt,"look","scout:look",json!([]))["ok"],true);
    assert_eq!(job219_read_value(&relay,&browser,"look")["settings"]["goal"],"Watch fixture");
    assert_eq!(ask(&mut rt,"tune","scout:tune",json!(["card-tune"]))["ok"],true);
    assert_eq!(job219_read_value(&relay,&browser,"tune")["settings"]["everyMinutes"],30);
    assert_eq!(ask(&mut rt,"wrong-fix","scout:fix-apply",json!(["card-wrong"]))["ok"],false);
    assert_eq!(std::fs::read_to_string(other.join("answer.txt")).unwrap(),"old");
    assert_eq!(ask(&mut rt,"apply","scout:fix-apply",json!(["card-apply"]))["ok"],true);
    assert_eq!(std::fs::read_to_string(project.join("answer.txt")).unwrap(),"new");
    for (id,channel,card_id) in [("skip","scout:fix-skip","card-skip"),("again","scout:fix-again","card-again"),("dismiss","scout:dismiss","card-dismiss")]{
        assert_eq!(ask(&mut rt,id,channel,json!([card_id]))["ok"],true);
    }
    assert_eq!(ask(&mut rt,"post","scout:post",json!(["card-post"]))["ok"],true);
    let state=job219_read_value(&relay,&browser,"post");
    assert_eq!(state["cards"][0]["post"]["attempted"],true);
    assert!(state["cards"][0]["post"]["failed"].is_string());
    assert_eq!(ask(&mut rt,"post-again","scout:post",json!(["card-post"]))["ok"],true);
    assert_eq!(posts.load(Ordering::SeqCst),1);
    assert!(Arc::ptr_eq(rt.state.scout.host.as_ref().unwrap(),&host));
    assert_eq!(ask(&mut rt,"bad-away-arg","scout:away-status",json!([{"check":true}]))["ok"],false);
    assert_eq!(ask(&mut rt,"away","scout:away-status",json!([false]))["ok"],true);
    let away=job219_read_value(&relay,&browser,"away");
    assert_eq!(away["state"],"off");assert!(away.get("key").is_none());assert!(away.get("token").is_none());
    std::fs::write(store.root().join("scout-away.json"),b"damaged").unwrap();
    assert_eq!(ask(&mut rt,"bad-away","scout:away-status",json!([]))["ok"],false);
    std::fs::write(store.root().join("scout-looks.json"),b"damaged").unwrap();
    assert_eq!(ask(&mut rt,"bad-log","scout:log",json!([]))["ok"],false);
    std::fs::write(&saved,b"damaged").unwrap();
    assert_eq!(ask(&mut rt,"bad-look","scout:look",json!([]))["ok"],false);
    assert_eq!(ask(&mut rt,"bad-post","scout:post",json!(["card-post"]))["ok"],false);
    assert_eq!(posts.load(Ordering::SeqCst),1);
    assert_eq!(std::fs::read(&saved).unwrap(),b"damaged");
}

#[test]
fn job223_window_scout_refuses_an_unreadable_record_before_legacy_recovery(){
    let(_root,store)=temp_store("scout-checked-window");
    let file=store.root().join("scout.json");std::fs::write(&file,b"damaged").unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store,&relay));
    pump_until(&mut rt,"checked Scout state refusal",|s|s.scout.host.is_some()&&!s.scout.state_job.is_pending()&&s.scout.setting_message.is_some());
    assert!(rt.state.scout.state.is_none());
    assert_eq!(std::fs::read(&file).unwrap(),b"damaged");
    assert!(!std::fs::read_dir(file.parent().unwrap()).unwrap().any(|entry|entry.unwrap().file_name().to_string_lossy().starts_with("scout.json.unreadable")));
    assert!(rt.state.scout.setting_message.as_deref().unwrap().contains("could not be read"));
}
