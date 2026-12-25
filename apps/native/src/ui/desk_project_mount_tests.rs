#[test]
fn job220_d2_mounted_workspace_reads_name_only_the_hosts_project(){
    use serde_json::json;
    let(root,store)=temp_store("desk-project");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("inside.txt"),"project file").unwrap();
    std::fs::write(root.0.join("outside.txt"),"outside file").unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store,&relay));
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());});
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([
        {"kind":"call","id":"files","channel":"workspace:files","args":"[]"},
        {"kind":"call","id":"wrong","channel":"workspace:files","args":json!([root.0.to_string_lossy()]).to_string()}
    ]));
    pump_until(&mut rt,"project files queried",|_|["files","wrong"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    let listed=job219_read_value(&relay,&browser,"files");
    assert_eq!(listed["ok"],true,"{listed}");
    assert!(listed["paths"].as_array().unwrap().iter().any(|v|v=="inside.txt"),"{listed}");
    assert!(!listed["paths"].as_array().unwrap().iter().any(|v|v=="outside.txt"));
    assert_eq!(job219_desk_answer(&relay,&browser,"wrong").unwrap()["ok"],false);
}

#[cfg(any(target_os="macos",target_os="linux"))]
#[test]
fn job221_desk_mounted_file_reads_use_the_host_proof_not_browser_folder(){
    use serde_json::json;
    let(root,store)=temp_store("desk-file-authority");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();
    let note=project.join("inside.txt");std::fs::write(&note,"project file").unwrap();
    let outside=root.0.join("outside.png");std::fs::write(&outside,"secret").unwrap();
    std::os::unix::fs::symlink(&outside,project.join("linked.png")).unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store,&relay));
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());});
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([
        {"kind":"call","id":"note","channel":"workspace:text","args":json!([note]).to_string()},
        {"kind":"call","id":"link","channel":"workspace:image","args":json!(["linked.png",project]).to_string()},
        {"kind":"call","id":"invented","channel":"workspace:image","args":json!(["outside.png",root.0]).to_string()},
        {"kind":"call","id":"pdf","channel":"pdf:pages","args":json!(["not-pdf.txt",project]).to_string()}
    ]));
    pump_until(&mut rt,"file answers",|_|["note","link","invented","pdf"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    assert_eq!(job219_read_value(&relay,&browser,"note"),json!({"ok":true,"path":note,"text":"project file","mode":"code"}));
    assert_eq!(job219_read_value(&relay,&browser,"link"),json!({"ok":false,"message":"Outside the workspace."}));
    assert_eq!(job219_read_value(&relay,&browser,"invented"),json!({"ok":false,"message":"No workspace."}));
    assert_eq!(job219_read_value(&relay,&browser,"pdf"),json!({"ok":false,"message":"Not a PDF."}));
}

#[cfg(any(target_os="macos",target_os="linux"))]
#[test]
fn job222_browser_paste_needs_the_active_browser_then_downloads_only_the_saved_attachment(){
    use serde_json::json;
    let(root,store)=temp_store("desk-paste");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let outside=root.0.join("outside.bin");std::fs::write(&outside,"private").unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store,&relay));
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());s.home.folder_invented=false;});
    click_key(&mut rt,"phone-switch");pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));let browser=pair_desk_browser(&mut rt,&relay);
    let command=json!({"name":"note.bin","bytes":{"$bytes":"AQID"}});
    desk_frame(&relay,&browser,1,json!([job219_request("inactive","workspace:paste",command.clone())]));
    pump_until(&mut rt,"read-only browser",|_|job219_desk_answer(&relay,&browser,"inactive").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"inactive").unwrap()["ok"],false);
    assert!(!project.join(".locust/attachments/note.bin").exists());
    desk_frame(&relay,&browser,2,json!([{"kind":"take","id":"take-paste"}]));
    pump_until(&mut rt,"active browser",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-paste").is_some());
    desk_frame(&relay,&browser,3,json!([job219_request("paste","workspace:paste",command)]));
    pump_until(&mut rt,"paste lands",|_|job219_desk_answer(&relay,&browser,"paste").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"paste"),json!({"ok":true,"paths":[".locust/attachments/note.bin"],"copied":[".locust/attachments/note.bin"]}));
    let saved=project.join(".locust/attachments/note.bin");
    assert_eq!(std::fs::read(&saved).unwrap(),[1,2,3]);
    desk_frame(&relay,&browser,4,json!([job219_request("download","workspace:download",json!(saved)),
        job219_request("outside","workspace:download",json!(outside))]));
    pump_until(&mut rt,"download",|_|job219_desk_answer(&relay,&browser,"download").is_some()&&job219_desk_answer(&relay,&browser,"outside").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"download"),json!({"ok":true,"name":"note.bin","bytes":{"$bytes":"AQID"}}));
    assert_eq!(job219_read_value(&relay,&browser,"outside")["ok"],false);
    rt.update(|s,_|{s.home.folder_invented=true;mirror_desk(s);});
    desk_frame(&relay,&browser,5,json!([job219_request("invented","workspace:paste",json!({"name":"other.bin","bytes":{"$bytes":"AQID"}}))]));
    pump_until(&mut rt,"invented folder refused",|_|job219_desk_answer(&relay,&browser,"invented").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"invented")["ok"],false);
    assert!(!project.join(".locust/attachments/other.bin").exists());
}
