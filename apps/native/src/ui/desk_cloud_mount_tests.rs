#[derive(Default)]
struct CloudReadEngine {
    reads:Mutex<Vec<locust_core::cloud_service::DeskRead>>,
    hold:Mutex<Option<(std::sync::mpsc::Sender<()>,std::sync::mpsc::Receiver<()>)>>,
}
impl locust_core::engine_api::EngineApi for CloudReadEngine {
    fn cloud_request(&self,request:locust_core::cloud_service::Request)->Result<locust_core::cloud_service::Ticket,String>{
        use locust_core::cloud_service::{DeskRead,Reply,Request,Ticket};
        use locust_core::cloud_turns::*;
        let Request::DeskRead(read)=request else{panic!("only scoped cloud reads");};
        self.reads.lock().unwrap().push(read.clone());
        if let Some((entered,release))=self.hold.lock().unwrap().take(){
            entered.send(()).unwrap();release.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        }
        let computer=CloudComputerReading{computer:Codespace{name:"owned-space".into(),display_name:"not public".into(),
            state:"Available".into(),repository:"example/fixture".into(),last_used_at:Some("2026-01-01T00:00:00Z".into())},
            agents:[("codex".into(),CloudAgentState::SignedIn)].into_iter().collect(),hours_this_month:Some(1.25)};
        let answer=match read{
            DeskRead::Folder(_)=>Reply::Folder(CloudFolder{repo:"example/fixture".into(),branch:Some("main".into()),computer:Some(computer)}),
            DeskRead::Computers=>Reply::Computers(CloudComputerListing{computers:vec![computer],usage:Some(CloudUsage{
                hours:1.25,words:"one hour".into(),by_computer:Default::default(),since:None})}),
            DeskRead::Turns{ids,..}=>Reply::Turns(ids.into_iter().map(|mission_id|PublicCloudTurn{
                mission_id,codespace:"owned-space".into(),repo:"example/fixture".into(),branch:Some("main".into()),task_id:"t_abcdef".into(),
                state:CloudTurnState::There,files:Some(vec![CloudChangeFile{path:"hello.txt".into(),added:1,removed:0,binary:false}]),
                applied_at:None,problem:None,pull_request:None,open_pull_request:None,outcome:None}).collect()),
            DeskRead::Patch{..}=>Reply::Patch(Some("A patch\n+password=invented-secret-fixture\n".into())), // public-guard: allow
        };
        Ok(Ticket::completed_for_test(Ok(answer)))
    }
    fn send(&self,_:locust_core::native::Send,_:locust_core::native::Origin)->Result<locust_core::engine::Started,String>{panic!("read only")}
    fn running(&self)->Vec<String>{vec![]}
    fn stop(&self,_:&str)->Result<String,String>{unreachable!()}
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

#[test]
fn job223_f_paired_cloud_reads_are_off_first_then_use_only_the_exact_project(){
    use serde_json::json;
    use locust_core::cloud_service::DeskRead;
    let(root,store)=temp_store("desk-cloud-reads");
    let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();let folder=folder.canonicalize().unwrap();
    let id="mission_fixture_cloud";let other="mission_outside_cloud";
    // Both actual ledger headers are valid; only the first belongs here.
    for (mission,workspace) in [(id,locust_core::people::workspace_id(&folder)),(other,"other".into())]{
        let _=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,mission,"Fixture","model","fixture","codex",&[],None,
            &json!({"workspaceId":workspace,"cwd":folder,"cloudComputer":true,"mode":"ask"})).unwrap();
    }
    let fake=Arc::new(CloudReadEngine::default());
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    rt.update(|s,_|{
        s.home.folder_path=Some(folder.to_string_lossy().into_owned());s.home.folder_invented=false;
        let mut view=s.phone_anywhere_link.desk_reads.lock().unwrap();view.action_engine=Some(fake.clone());view.cloud_read_enabled=Some(false);
    });
    click_key(&mut rt,"phone-switch");pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));let browser=pair_desk_browser(&mut rt,&relay);
    let call=|id:&str,channel:&str,args:serde_json::Value|json!({"kind":"call","id":id,"channel":channel,"args":args.to_string()});
    desk_frame(&relay,&browser,1,json!([call("off","cloud-computer:list",json!([])),
        call("off-turns","cloud-turn:list",json!([[id]]))]));
    pump_until(&mut rt,"off answers",|_|job219_desk_answer(&relay,&browser,"off").is_some()&&job219_desk_answer(&relay,&browser,"off-turns").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"off")["ok"],false);
    assert_eq!(job219_desk_answer(&relay,&browser,"off-turns").unwrap()["ok"],false);
    assert!(fake.reads.lock().unwrap().is_empty());
    rt.update(|s,_|s.phone_anywhere_link.desk_reads.lock().unwrap().cloud_read_enabled=Some(true));
    desk_frame(&relay,&browser,2,json!([
        call("folder","cloud-computer:folder",json!([])),call("list","cloud-computer:list",json!([])),
        call("turns","cloud-turn:list",json!([[id]])),call("patch","cloud-turn:patch",json!([id])),
        call("outside","cloud-turn:patch",json!([other])),
        call("invalid-id","cloud-turn:patch",json!(["m_not_a_cloud_id"]))
    ]));
    pump_until(&mut rt,"scoped cloud reads",|_|["folder","list","turns","patch","outside","invalid-id"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    let shown=json!({"name":"owned-space","repo":"example/fixture","state":"available","lastUsedAt":"2026-01-01T00:00:00Z","agents":{"codex":"signed-in"},"hoursThisMonth":1.25});
    assert_eq!(job219_read_value(&relay,&browser,"folder"),json!({"ok":true,"repo":"example/fixture","branch":"main","computer":shown}));
    assert_eq!(job219_read_value(&relay,&browser,"list"),json!({"ok":true,"computers":[shown],"use":{"hours":1.25}}));
    assert_eq!(job219_read_value(&relay,&browser,"turns"),json!([{"missionId":id,"codespace":"owned-space","repo":"example/fixture","taskId":"t_abcdef","branch":"main","state":"there","files":[{"path":"hello.txt","added":1,"removed":0}]}]));
    let patch=job219_read_value(&relay,&browser,"patch");
    assert!(patch.as_str().unwrap().contains("A patch"));
    assert!(!patch.as_str().unwrap().contains("invented-secret-fixture"));
    assert_eq!(job219_desk_answer(&relay,&browser,"outside").unwrap()["ok"],false);
    assert_eq!(job219_read_value(&relay,&browser,"invalid-id"),json!({"$undefined":true}));
    let reads=fake.reads.lock().unwrap();
    assert_eq!(reads.len(),4);
    assert!(reads.iter().any(|r|r==&DeskRead::Folder(folder.clone())));
    assert!(reads.iter().any(|r|r==&DeskRead::Turns{folder:folder.clone(),ids:vec![id.into()]}));
    assert!(reads.iter().any(|r|r==&DeskRead::Patch{folder:folder.clone(),id:id.into()}));
    drop(reads);

    let (entered,waiting)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    *fake.hold.lock().unwrap()=Some((entered,held));
    desk_frame(&relay,&browser,3,json!([call("stale","cloud-computer:folder",json!([]))]));
    let mut started=false;
    pump_until(&mut rt,"cloud read held",|_|{started|=waiting.try_recv().is_ok();started});
    rt.update(|s,_|{s.home.folder_path=None;mirror_desk(s);});
    release.send(()).unwrap();
    pump_until(&mut rt,"stale cloud read refused",|_|job219_desk_answer(&relay,&browser,"stale").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"stale").unwrap()["ok"],false);
}
