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
