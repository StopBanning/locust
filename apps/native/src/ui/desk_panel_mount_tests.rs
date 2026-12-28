// The real paired browser calls the registered commit-draft handler on its
// action worker. The fake engine stands at the same port as the native owner.
struct PanelWire {
    calls: Mutex<Vec<(String,PathBuf,String,String)>>,
    hold: Mutex<Option<(std::sync::mpsc::Sender<()>,std::sync::mpsc::Receiver<()>)>>,
}
impl locust_core::engine_api::EngineApi for PanelWire {
    fn run_panel(&self, mission:&str, folder:&Path, prompt:&str, kind:&str)->Result<String,String>{
        self.calls.lock().unwrap().push((mission.into(),folder.to_owned(),prompt.into(),kind.into()));
        if let Some((seen,release))=self.hold.lock().unwrap().take(){
            seen.send(()).unwrap();release.recv_timeout(Duration::from_secs(30)).unwrap();
        }
        Ok("SUBJECT: Keep the new note\nBODY:\nEND".into())
    }
    fn send(&self,_:locust_core::native::Send,_:locust_core::native::Origin)->Result<locust_core::engine::Started,String>{panic!("panel must use its engine request")}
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
fn job222_browser_commit_draft_uses_the_registered_panel_owner_and_keeps_the_project(){
    use serde_json::json;
    let (root,store)=temp_store("desk-panel-draft");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();
    let project=project.canonicalize().unwrap();
    assert!(std::process::Command::new("git").current_dir(&project).args(["init","-q"]).output().unwrap().status.success());
    std::fs::write(project.join("note.txt"),"a new local note\n").unwrap();
    for (mission,workspace) in [("m_panel_source",locust_core::people::workspace_id(&project)),("m_panel_other","other".into())]{
        let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,mission,"Question","a","fixture","codex",&[],None,
            &json!({"workspaceId":workspace,"mode":"ask"})).unwrap();
        writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();
    }
    let relay=FakeRelay::new();
    let (seen,heard)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel();
    let engine=Arc::new(PanelWire{calls:Mutex::default(),hold:Mutex::new(Some((seen,wait)))});
    let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());s.phone_anywhere_link.desk_reads.lock().unwrap().action_engine=Some(engine.clone());});
    click_key(&mut rt,"phone-switch");pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|a|a.enabled&&a.connected));
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take"}]));
    pump_until(&mut rt,"browser owned",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take").is_some());
    let wrong=compare_call(&mut rt,&relay,&browser,2,"folder:commit-draft",json!(["m_panel_other",["Write it"]]));
    assert_eq!(wrong,json!({"ok":false,"message":"That conversation is not in the record. The message you had is still in the box."}));
    assert!(engine.calls.lock().unwrap().is_empty());
    desk_frame(&relay,&browser,3,json!([{"kind":"call","id":"draft","channel":"folder:commit-draft","args":json!(["m_panel_source",["Write it"]]).to_string()}]));
    // The request is held by the fake engine, yet the native window can
    // still frame/poll the rest of its state.
    let mut arrived=false;
    pump_until(&mut rt,"panel request started",|_|{arrived|=heard.try_recv().is_ok();arrived});
    assert!(job219_desk_answer(&relay,&browser,"draft").is_none());
    {
        let calls=engine.calls.lock().unwrap();assert_eq!(calls.len(),1);
        assert_eq!(calls[0].0,"m_panel_source");assert_eq!(calls[0].1,project);
        assert_eq!(calls[0].3,"commit-draft");
        assert!(calls[0].2.contains("a new local note")&&calls[0].2.contains("- Write it"));
    }
    rt.frame(0.016);
    release.send(()).unwrap();
    pump_until(&mut rt,"panel answer",|_|job219_desk_answer(&relay,&browser,"draft").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"draft"),json!({"ok":true,"message":"Keep the new note"}));
    assert_eq!(engine.calls.lock().unwrap().len(),1);
    assert_eq!(std::fs::read_to_string(project.join("note.txt")).unwrap(),"a new local note\n");
}
