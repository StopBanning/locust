// Included by phone_section's mounted tests. Real paired/encrypted browser
// calls; only relay and the routine runner's runtime host are stand-ins.
fn job220_routine_call(relay: &FakeRelay, browser: &DeskBrowser, seq: u64, id: &str, channel: &str, args: serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    desk_frame(relay, browser, seq, json!([{"kind":"call","id":id,"channel":channel,"args":args.to_string()}]));
    let end = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(answer) = job219_desk_answer(relay,browser,id) { return answer; }
        assert!(std::time::Instant::now() < end, "the paired routine answer {id}");
        std::thread::yield_now();
    }
}

fn job220_routine_window(tag: &str) -> (TempRoot, locust_core::store::Store, std::path::PathBuf, FakeRelay, Box<rune::Runtime<State>>, DeskBrowser) {
    use serde_json::json;
    let (root,store) = temp_store(tag);
    let project = root.0.join("project");
    std::fs::create_dir(&project).unwrap();
    let project = project.canonicalize().unwrap();
    store.save_json("teammates.json", &json!({"schemaVersion":1,"teammates":[{
        "teammateId":"t_fixture","name":"Fixture","hue":"lime","role":"Code & Migrations",
        "createdAt":"2026-01-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}
    }],"missionOwners":{},"settings":{}})).unwrap();
    let relay = FakeRelay::new();
    let mut rt = Box::new(headless_phone_window(store.clone(), &relay));
    rt.state.home.folder_path = Some(project.to_string_lossy().into_owned());
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected and single routine owner",|s|
        s.phone_anywhere.as_ref().is_some_and(|a|a.enabled&&a.connected) && s.routines.engine.is_some());
    let browser = pair_desk_browser(&mut rt,&relay);
    rt.update(|s,_| mirror_desk(s));
    (root,store,project,relay,rt,browser)
}

// index.ts:9010–9011, routine-io.ts previewOf/templates/previewTemplate.
// Both are actual reads known to desk_access; they never take the window.
#[test]
fn job220_d3_routines_templates_and_previews_are_real_shipped_public_receipts() {
    use serde_json::json;
    let (_root,_store,_project,relay,rt,browser) = job220_routine_window("desk-routine-templates");
    let read = |seq,id,channel,args| {
        let wire = job220_routine_call(&relay,&browser,seq,id,channel,args);
        assert_eq!(wire["ok"],true,"{wire}");
        job219_read_value(&relay,&browser,id)
    };
    let list = read(1,"templates","routines:templates",json!([]));
    let templates = list["data"]["templates"].as_array().unwrap();
    assert_eq!(templates.iter().map(|t|t["id"].as_str().unwrap()).collect::<Vec<_>>(), locust_core::routine_templates::TEMPLATE_ORDER);
    assert!(templates[0].get("chain").is_none());
    assert_eq!(templates.iter().find(|t|t["id"]=="council-review").unwrap()["chain"], true);

    let council = read(2,"council","routines:templatePreview",json!(["council-review"]));
    let p = &council["data"]["preview"];
    assert!(p["token"].as_str().is_some_and(|s|!s.is_empty()));
    assert_eq!(p["name"],"Council review: three AIs check a change");
    assert_eq!(p["handOffChecks"],json!([false,false,true]));
    assert_eq!(p["handOffOnAnotherAgent"],json!([false,true,true]));
    assert_eq!(p["handOffRoles"],json!([null,null,null]));
    assert!(p.get("changesFiles").is_none()&&p.get("handOffAsks").is_none()&&p.get("runtime").is_none());
    assert_eq!(p["connectors"],json!([]));
    let fixing = read(3,"fix","routines:templatePreview",json!(["fix-a-bug"]));
    assert_eq!(fixing["data"]["preview"]["changesFiles"],true);
    assert_eq!(fixing["data"]["preview"]["inputs"][0],json!({"key":"bug","label":"What is going wrong?","kind":"long-text","required":true}));
    assert_ne!(p["token"],fixing["data"]["preview"]["token"]);
    let bad = read(4,"bad","routines:templatePreview",json!(["../../not-a-template"]));
    assert_eq!(bad,json!({"ok":false,"error":{"code":"ROUTINE_REJECTED","message":"That template is not one Locust ships."}}));
    assert!(!rt.state.elsewhere_cover.covered,"reads never take the window");
}

// The ordinary checked native mutation writer, not another routine store:
// index.ts:9030–9104. A newly created id is returned from that write, and
// the same owner reports RecoveryChanged for tray/shelf.
#[test]
fn job220_d3_routines_create_edit_pause_resume_and_remove_use_the_one_owner() {
    use serde_json::json;
    let (_root,store,project,relay,mut rt,browser) = job220_routine_window("desk-routine-edit");
    let create = json!({"name":"Fixture routine","teammateId":"t_fixture",
        "route":{"runtime":"codex","model":"account-default","mode":"ask"},"steps":["Read the project"],
        "learnedFrom":[],"schedule":{"kind":"every","hours":24},
        "routineId":"rt_forged","workspaceId":"ws_fake","runs":99,"execution":{"status":"running"}});
    let denied = job220_routine_call(&relay,&browser,1,"not-active","routines:create",json!([create.clone()]));
    assert_eq!(denied["ok"],false);
    assert!(locust_core::routines::progress::all(&store).unwrap().is_empty());
    desk_frame(&relay,&browser,2,json!([{"kind":"take","id":"routine-take"}]));
    pump_until(&mut rt,"browser takes routine window",|s| s.elsewhere_cover.covered);
    // Set the actual window waker after the link is open; the old fake
    // relay callbacks do not have this sender, and no poll follows the
    // browser's create before we hear its own completion wake.
    let (wake_send,wake) = std::sync::mpsc::channel();
    rt.update(|s,_| {
        setup(s,Arc::new(move||{let _=wake_send.send(());}));
        mirror_desk(s);
    });
    while wake.try_recv().is_ok() {}
    let call = |seq,id,channel,args| {
        let wire = job220_routine_call(&relay,&browser,seq,id,channel,args);
        assert_eq!(wire["ok"],true,"{wire}");
        job219_read_value(&relay,&browser,id)
    };
    let made = call(3,"create","routines:create",json!([create.clone()]));
    assert_eq!(made["ok"],true,"{made}");
    wake.try_recv().expect("the routine action wakes the actual mounted window before answering");
    let row = &made["data"]["routine"];
    let id = row["routineId"].as_str().unwrap().to_owned();
    assert_ne!(id,"rt_forged");
    assert_eq!(row["workspaceId"],locust_core::people::workspace_id(&project));
    assert_eq!(row["runs"],0);
    assert!(row.get("execution").is_none());
    // A different sealed sequence with the same admitted request id is
    // not another create, even if its first answer was lost.
    desk_frame(&relay,&browser,4,json!([{"kind":"call","id":"create","channel":"routines:create","args":json!([create]).to_string()}]));
    let end = std::time::Instant::now()+Duration::from_secs(30);
    while !told_desk(&relay,&browser,0).iter().flat_map(|f|f["items"].as_array().into_iter().flatten()).any(|v|v["id"]=="create"&&v["ok"]==false) {
        assert!(std::time::Instant::now()<end,"duplicate create is explicitly refused"); std::thread::yield_now();
    }
    assert_eq!(locust_core::routines::progress::all(&store).unwrap().len(),1);

    let auto = call(5,"auto","routines:update",json!([{"routineId":id,"name":"Never auto","steps":["Read"],"mode":"auto"}]));
    assert_eq!(auto["ok"],false);
    assert_eq!(locust_core::routines::progress::get(&store,&id).unwrap().unwrap()["route"]["mode"],"ask");

    let edited = call(6,"edit","routines:update",json!([{"routineId":id,"name":"Renamed","steps":["Read safely"],
        "workspaceId":"ws_fake","route":{"runtime":"claude"},"runs":40}]));
    assert_eq!(edited["data"]["routine"]["name"],"Renamed");
    assert_eq!(edited["data"]["routine"]["route"]["runtime"],"codex");
    assert_eq!(edited["data"]["routine"]["runs"],0);
    assert_eq!(edited["data"]["routine"]["workspaceId"],locust_core::people::workspace_id(&project));

    let paused = call(7,"pause","routines:pause",json!([id,true]));
    assert_eq!(paused["data"]["routine"]["paused"],true);
    let resumed = call(8,"resume","routines:pause",json!([id,false]));
    assert!(resumed["data"]["routine"].get("paused").is_none());
    assert!(resumed["data"]["routine"]["resumedAt"].is_string());

    let removed = call(9,"remove","routines:remove",json!([id]));
    assert_eq!(removed,json!({"ok":true,"data":{}}));
    assert!(locust_core::routines::progress::all(&store).unwrap().is_empty());
    pump_until(&mut rt,"the shared routine owner refreshes its shelf",|s|
        s.routines.file["routines"].as_array().is_some_and(Vec::is_empty));
    std::fs::write(store.root().join("routines.json"),"{damaged").unwrap();
    let unknown = call(10,"damaged-pause","routines:pause",json!([id,true]));
    assert_eq!(unknown,json!({"ok":false,"error":{"code":"ROUTINE_REJECTED","message":"That routine could not be changed."}}));
    assert_eq!(std::fs::read_to_string(store.root().join("routines.json")).unwrap(),"{damaged");
}

struct Job220RoutineDriver {
    workspace: String,
    starts: Mutex<Vec<locust_core::routine_runner::StartRequest>>,
}
impl locust_core::routine_runner::Host for Job220RoutineDriver {
    fn workspace_id(&self,_:&str)->String { self.workspace.clone() }
    fn peer(&self,id:&str)->Option<locust_core::routine_runner::Peer> {
        Some(locust_core::routine_runner::Peer { teammate_id:id.into(),name:"Fixture".into() })
    }
    fn start(&self,request:locust_core::routine_runner::StartRequest)->Result<locust_core::routine_runner::Begun,locust_core::routine_runner::StartError> {
        self.starts.lock().unwrap().push(request);
        Ok(locust_core::routine_runner::Begun { mission_id:"m_window_routine".into(),run_id:"run_m_window_routine".into() })
    }
    fn is_live(&self,mission:&str)->bool { mission=="m_window_routine" }
    fn phase_of(&self,_:&str)->Option<locust_core::routine_runner::Phase>{None}
    fn notify(&self,_:locust_core::routine_runner::Update){}
}

// Browser Run and recovery use the same RoutineRunner object mounted in
// State. The fake only replaces Host.start; the actual checked writer
// holds dispatch intent and start receipt.
#[test]
fn job220_d3_routines_run_requires_a_real_folder_receipt_and_uses_mounted_runner_once() {
    use serde_json::json;
    let (_root,store,project,relay,mut rt,browser) = job220_routine_window("desk-routine-run");
    let workspace = locust_core::people::workspace_id(&project);
    let driver = Arc::new(Job220RoutineDriver { workspace:workspace.clone(), starts:Mutex::default() });
    let runner = Arc::new(locust_core::routine_runner::RoutineRunner::new(
        Arc::new(locust_core::routines::progress::StoreRoutines(store.clone())),driver.clone()));
    let needs_folder = locust_core::routines::save_with_receipt(&store,json!({"name":"Folder input","teammateId":"t_fixture",
        "route":{"runtime":"codex","model":"account-default","mode":"ask"},"workspaceId":workspace,
        "steps":["Read {{folder}}"],"inputs":[{"key":"folder","label":"Folder","kind":"folder","required":true}]})).unwrap();
    let plain = locust_core::routines::save_with_receipt(&store,json!({"name":"Plain","teammateId":"t_fixture",
        "route":{"runtime":"codex","model":"account-default","mode":"ask"},"workspaceId":workspace,
        "steps":["Read this project"]})).unwrap();
    rt.update(|s,_| { s.routines.engine.as_mut().unwrap().runner=runner.clone(); mirror_desk(s); });
    take_window(&mut rt,&relay,&browser);
    let read = |seq,id,channel,args| {
        let wire = job220_routine_call(&relay,&browser,seq,id,channel,args);
        assert_eq!(wire["ok"],true,"{wire}");
        job219_read_value(&relay,&browser,id)
    };
    let denied = read(2,"folder","routines:run",json!([needs_folder["routineId"],{"folder":project}]));
    assert_eq!(denied,json!({"ok":false,"error":{"code":"ROUTINE_REJECTED","message":"Choose \"Folder\" with the folder picker before running."}}));
    assert!(driver.starts.lock().unwrap().is_empty());

    let started = read(3,"run","routines:run",json!([plain["routineId"]]));
    assert_eq!(started,json!({"ok":true,"data":{"missionId":"m_window_routine","runId":"run_m_window_routine"}}));
    let id = plain["routineId"].as_str().unwrap();
    let receipt = locust_core::routines::progress::get(&store,id).unwrap().unwrap();
    assert_eq!(receipt["execution"]["missionId"],"m_window_routine");
    assert_eq!(runner.running().len(),1,"the mounted runner follows this browser's start");
    let blocked = read(4,"again","routines:run",json!([id]));
    assert_eq!(blocked["ok"],false);
    assert_eq!(driver.starts.lock().unwrap().len(),1);
    let invalid = read(5,"bad-recovery","routine:recovery",json!([{"routineId":id,"attemptId":receipt["execution"]["attemptId"],"step":1,"decision":"replay"}]));
    assert_eq!(invalid,json!({"ok":false,"error":{"message":"Invalid routine recovery request."}}));
    let held = locust_core::routines::save_with_receipt(&store,json!({"name":"Held","teammateId":"t_fixture",
        "route":{"runtime":"codex","model":"account-default","mode":"ask"},"workspaceId":workspace,
        "steps":["Read"],"schedule":{"kind":"every","hours":24}})).unwrap();
    let held_id = held["routineId"].as_str().unwrap();
    locust_core::routines::progress::save_progress(&store,held_id,&json!({
        "attemptId":"held_attempt","status":"held","step":1,"of":1,
        "startedAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z",
        "steps":held["steps"],"route":held["route"],"workspaceId":workspace,
        "reason":"A definite refusal","settledAtDispatch":true,"canContinue":false
    }),None).unwrap();
    let recovered = read(6,"abandon","routine:recovery",json!([{"routineId":held_id,"attemptId":"held_attempt","step":1,"decision":"abandon"}]));
    assert_eq!(recovered,json!({"ok":true}));
    let held = locust_core::routines::progress::get(&store,held_id).unwrap().unwrap();
    assert_eq!(held["execution"]["status"],"abandoned");
    assert!(held.get("schedule").is_none());
    assert_eq!(driver.starts.lock().unwrap().len(),1);
}

// index.ts:9118–9151; native uses exactly the copy manager the window's
// own Keep/Discard buttons use. Remote Open remains WINDOW_ONLY.
#[test]
fn job220_d3_routines_settle_keeps_and_discards_only_the_staged_copy() {
    use serde_json::json;
    let (_root,store,project,mut_relay,mut rt,browser) = job220_routine_window("desk-routine-settle");
    let relay = mut_relay;
    let host = rt.state.routines.engine.as_ref().unwrap().host.clone();
    let workspace = locust_core::people::workspace_id(&project);
    let source = project.join("file.txt");
    std::fs::write(&source,"original").unwrap();
    let stage = |name:&str, words:&str| {
        let r = locust_core::routines::save_with_receipt(&store,json!({"name":name,"teammateId":"t_fixture",
            "route":{"runtime":"codex","model":"account-default","mode":"ask"},"workspaceId":workspace,
            "steps":["Change file"],"inCopy":true})).unwrap();
        let id = r["routineId"].as_str().unwrap().to_owned();
        let copy = host.routine_copies().make(&id,&project).unwrap();
        std::fs::write(copy.join("file.txt"),words).unwrap();
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true);
        locust_core::routines::progress::save_progress(&store,&id,&json!({
            "attemptId":"copy_attempt","status":"running","step":1,"of":1,
            "startedAt":now,"updatedAt":now,"steps":r["steps"],"route":r["route"],
            "workspaceId":workspace,"inCopy":true,"missionId":"m_copy","runId":"run_m_copy"
        }),None).unwrap();
        locust_core::routines::progress::record_run(&store,&id,"copy_attempt",Some(json!({
            "attemptId":"copy_attempt","finishedAt":now,"folder":project,"changed":["file.txt"],"deleted":[]
        })),None).unwrap();
        (id,copy)
    };
    let (kept,kept_copy) = stage("Keep fixture","kept words");
    take_window(&mut rt,&relay,&browser);
    let read = |seq,id,request| {
        let wire = job220_routine_call(&relay,&browser,seq,id,"routines:settle",json!([request]));
        assert_eq!(wire["ok"],true,"{wire}");
        job219_read_value(&relay,&browser,id)
    };
    let opened = job220_routine_call(&relay,&browser,2,"open","routines:settle",json!([{"routineId":kept,"decision":"open"}]));
    assert_eq!(opened["ok"],false);
    assert_eq!(std::fs::read_to_string(&source).unwrap(),"original");
    let answer = read(3,"keep",json!({"routineId":kept,"decision":"keep"}));
    assert_eq!(answer,json!({"ok":true,"message":"Kept: 1 file written into the folder."}));
    assert_eq!(std::fs::read_to_string(&source).unwrap(),"kept words");
    assert!(!kept_copy.exists());
    assert!(locust_core::routines::progress::get(&store,&kept).unwrap().unwrap().get("staged").is_none());
    let (discarded,copy) = stage("Discard fixture","never copied back");
    let answer = read(4,"discard",json!({"routineId":discarded,"decision":"discard"}));
    assert_eq!(answer,json!({"ok":true,"message":"Discarded. Nothing from that run of \"Discard fixture\" reached the folder."}));
    assert_eq!(std::fs::read_to_string(source).unwrap(),"kept words");
    assert!(!copy.exists());
    assert!(locust_core::routines::progress::get(&store,&discarded).unwrap().unwrap().get("staged").is_none());
}

#[test]
fn job220_d3_routines_wait_for_the_same_project_receipt_before_admitting() {
    use serde_json::json;
    let (root,store,_project,relay,mut rt,browser) = job220_routine_window("desk-routine-owner-scope");
    let other = root.0.join("other");
    std::fs::create_dir(&other).unwrap();
    let other = other.canonicalize().unwrap();
    take_window(&mut rt,&relay,&browser);
    rt.update(|s,_| {
        s.home.folder_path = Some(other.to_string_lossy().into_owned());
        // Hold the routine owner's receipt, while the new general view
        // has already arrived. The worker may call exactly in this gap.
        crate::desk_reads::publish(s,&s.phone_anywhere_link.desk_reads);
    });
    let create = json!([{"name":"New place","teammateId":"t_fixture",
        "route":{"runtime":"codex","model":"account-default","mode":"ask"},"steps":["Read"],"learnedFrom":[]}]);
    let denied = job220_routine_call(&relay,&browser,2,"old-owner","routines:create",create.clone());
    assert_eq!(denied["ok"],false,"{denied}");
    assert!(locust_core::routines::progress::all(&store).unwrap().is_empty());
    rt.update(|s,_| mirror_desk(s));
    let answer = job220_routine_call(&relay,&browser,3,"current-owner","routines:create",create);
    assert_eq!(answer["ok"],true,"{answer}");
    let receipt = job219_read_value(&relay,&browser,"current-owner");
    assert_eq!(receipt["data"]["routine"]["workspaceId"],locust_core::people::workspace_id(&other));
}
