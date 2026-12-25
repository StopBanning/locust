// Electron main/index.ts:6385–6392: the real browser switch returns the
// host's folder receipt; the desktop chooser's state lands before the reply.
#[test]
fn job221_desk_switch_names_only_a_known_project_and_lands_before_reply(){
    use serde_json::json;
    let(root,store)=temp_store("desk-folder-switch");
    let a=root.0.join("a");let b=root.0.join("b");
    for p in [&a,&b]{std::fs::create_dir(p).unwrap();}
    let stamp="2026-12-24T00:00:00Z";
    locust_core::folders::use_folder(&store,&a,stamp).unwrap();
    let target=locust_core::folders::use_folder(&store,&b,stamp).unwrap();
    let install=root.0.join("install");std::fs::create_dir_all(install.join("resources")).unwrap();
    std::fs::write(install.join("resources/app.asar"),b"fixture").unwrap();
    let installed=locust_core::folders::use_folder(&store,&install,stamp).unwrap();
    let gone=root.0.join("gone");std::fs::create_dir(&gone).unwrap();
    let missing=locust_core::folders::use_folder(&store,&gone,stamp).unwrap();std::fs::remove_dir(&gone).unwrap();
    locust_core::native::set_open_folder(&store,&a).unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    rt.update(|s,_|{s.home.folder_path=Some(a.to_string_lossy().into_owned());});
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));
    let browser=pair_desk_browser(&mut rt,&relay);
    let (entered,seen)=std::sync::mpsc::sync_channel(1);let (release,go)=std::sync::mpsc::sync_channel(1);
    let hold=Arc::new(Mutex::new(go));let started=Arc::new(AtomicBool::new(false));
    rt.update(|s,_|{let hold=hold.clone();let started=started.clone();s.phone_anywhere_link.desk_folder_switch.lock().unwrap().before_save=Some(Arc::new(move||{if !started.swap(true,Ordering::AcqRel){entered.send(()).unwrap();hold.lock().unwrap().recv_timeout(std::time::Duration::from_secs(30)).unwrap();}}));});
    desk_frame(&relay,&browser,1,json!([{ "kind":"call","id":"unknown","channel":"folder:switch","args":json!([b.to_string_lossy()]).to_string() }]));
    // Paired but not holding: an action is refused even for a real path.
    pump_until(&mut rt,"inactive refusal",|_|job219_desk_answer(&relay,&browser,"unknown").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"unknown").unwrap()["ok"],false);
    desk_frame(&relay,&browser,2,json!([{ "kind":"take","id":"take" }]));
    pump_until(&mut rt,"browser holds window",|s|s.phone_anywhere_link.desk.as_ref().is_some_and(|d|d.active().is_some()));
    desk_frame(&relay,&browser,3,json!([{ "kind":"call","id":"wrong","channel":"folder:switch","args":json!([b.to_string_lossy()]).to_string() },{ "kind":"call","id":"open","channel":"folder:switch","args":json!([target.id]).to_string() }]));
    pump_until(&mut rt,"switch holds",|_|started.load(Ordering::Acquire)&&job219_desk_answer(&relay,&browser,"wrong").is_some());
    seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    assert!(job219_desk_answer(&relay,&browser,"open").is_none());
    assert_eq!(rt.state.home.folder_path.as_deref(),a.to_str());
    assert_eq!(job219_read_value(&relay,&browser,"wrong")["ok"],false);
    release.send(()).unwrap();
    pump_until(&mut rt,"switch reply",|_|job219_desk_answer(&relay,&browser,"open").is_some());
    assert_eq!(rt.state.home.folder_path.as_deref(),b.to_str());
    let got=job219_read_value(&relay,&browser,"open");
    assert_eq!(got,json!({"ok":true,"folder":{"id":target.id,"path":target.path,"name":target.name}}));
    desk_frame(&relay,&browser,4,json!([{ "kind":"call","id":"folder-list","channel":"folder:list","args":"[]" }]));
    pump_until(&mut rt,"new folder read",|_|job219_desk_answer(&relay,&browser,"folder-list").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"folder-list")["currentId"],target.id);
    desk_frame(&relay,&browser,5,json!([
        {"kind":"call","id":"installed","channel":"folder:switch","args":json!([installed.id]).to_string()},
        {"kind":"call","id":"gone","channel":"folder:switch","args":json!([missing.id]).to_string()},
        {"kind":"call","id":"bad","channel":"folder:switch","args":"[7]"}
    ]));
    pump_until(&mut rt,"refused folders",|_|["installed","gone","bad"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    assert_eq!(job219_read_value(&relay,&browser,"installed")["message"],"That is where Locust itself is installed. Pick a project folder instead.");
    assert!(job219_read_value(&relay,&browser,"gone")["message"].as_str().unwrap().contains("is not there any more."));
    assert_eq!(job219_read_value(&relay,&browser,"bad")["message"],"That folder could not be opened.");
    let known=locust_core::folders::load(&store).unwrap();let mut duplicated=known.clone();duplicated.push(target.clone());
    locust_core::folders::save(&store,&duplicated).unwrap();
    desk_frame(&relay,&browser,6,json!([{"kind":"call","id":"duplicate","channel":"folder:switch","args":json!([target.id]).to_string()}]));
    pump_until(&mut rt,"duplicate record refusal",|_|job219_desk_answer(&relay,&browser,"duplicate").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"duplicate")["ok"],false);
    std::fs::write(store.root().join(locust_core::folders::FOLDERS_FILE),b"{").unwrap();
    desk_frame(&relay,&browser,7,json!([{"kind":"call","id":"damaged","channel":"folder:switch","args":json!([target.id]).to_string()}]));
    pump_until(&mut rt,"damaged record refusal",|_|job219_desk_answer(&relay,&browser,"damaged").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"damaged")["message"],"The saved record could not be read.");
    assert_eq!(rt.state.home.folder_path.as_deref(),b.to_str());
}

#[test]
fn job221_desk_switch_does_not_overwrite_a_newer_folder_receipt(){
    use serde_json::json;
    let(root,store)=temp_store("desk-folder-race");
    let a=root.0.join("a");let b=root.0.join("b");let c=root.0.join("c");
    for p in [&a,&b,&c]{std::fs::create_dir(p).unwrap();}
    let stamp="2026-12-24T00:00:00Z";
    locust_core::folders::use_folder(&store,&a,stamp).unwrap();
    let target=locust_core::folders::use_folder(&store,&b,stamp).unwrap();
    locust_core::native::set_open_folder(&store,&a).unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    rt.update(|s,_|{s.home.folder_path=Some(a.to_string_lossy().into_owned());});
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{ "kind":"take","id":"take" }]));
    pump_until(&mut rt,"browser holds window",|s|s.phone_anywhere_link.desk.as_ref().is_some_and(|d|d.active().is_some()));
    let (release,go)=std::sync::mpsc::sync_channel(1);let hold=Arc::new(Mutex::new(go));let started=Arc::new(AtomicBool::new(false));
    rt.update(|s,_|{let started=started.clone();let hold=hold.clone();s.phone_anywhere_link.desk_folder_switch.lock().unwrap().before_save=Some(Arc::new(move||{started.store(true,Ordering::Release);hold.lock().unwrap().recv_timeout(std::time::Duration::from_secs(30)).unwrap();}));});
    desk_frame(&relay,&browser,2,json!([{ "kind":"call","id":"old-open","channel":"folder:switch","args":json!([target.id]).to_string() }]));
    pump_until(&mut rt,"old switch holds",|_|started.load(Ordering::Acquire));
    // Another Native window (not this one's held presentation) uses the ordinary durable chooser.
    locust_core::native::set_open_folder(&store,&c).unwrap();
    let newer=locust_core::native::open_folder_receipt(&store).unwrap();
    release.send(()).unwrap();
    pump_until(&mut rt,"stale switch refusal",|_|job219_desk_answer(&relay,&browser,"old-open").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"old-open")["ok"],false);
    assert!(locust_core::native::open_folder_receipt(&store).unwrap()==newer);
    assert_eq!(rt.state.home.folder_path.as_deref(),a.to_str());
}
