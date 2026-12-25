// Included by phone_section's mounted fake paired browser tests.
#[test]
fn job220_desk_team_actions_are_registered_and_use_the_actual_profile_once() {
    use serde_json::json;
    let (root,store)=temp_store("desk-team-actions");
    let project=root.0.join("work");
    std::fs::create_dir(&project).unwrap();
    store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_one","name":"One","hue":"lime","role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z"}],"missionOwners":{},"settings":{}})).unwrap();
    let relay=FakeRelay::new();
    let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    rt.update(|s,_|{s.home.folder_path=Some(project.to_string_lossy().into_owned());});
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|{mirror_desk(s);});
    let browser=pair_desk_browser(&mut rt,&relay);
    let call=|id:&str,channel:&str,input:serde_json::Value| json!({"kind":"call","id":id,"channel":channel,"args":json!([input]).to_string()});
    desk_frame(&relay,&browser,1,json!([call("inactive-create","groups:create",json!("Project"))]));
    pump_until(&mut rt,"inactive create refused",|_|job219_desk_answer(&relay,&browser,"inactive-create").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"inactive-create").unwrap()["refused"],true);
    assert!(locust_core::groups::load_groups(&store).unwrap().groups.is_empty());
    desk_frame(&relay,&browser,2,json!([{"kind":"take","id":"take-team"}]));
    pump_until(&mut rt,"active paired browser",|s|s.elsewhere_cover.covered);
    let (release,wait)=std::sync::mpsc::channel();
    rt.update(|s,_|{
        s.rooms.load_job.request((),move|()|{
            wait.recv_timeout(Duration::from_secs(30)).expect("release old room read");
            Ok(crate::room_screen::RoomsSnapshot{readable:true,..Default::default()})
        });
    });
    desk_frame(&relay,&browser,3,json!([
        call("create","groups:create",json!("Project")),
        call("room","rooms:create",json!({"name":"A room","teammateIds":["tm_one"]})),
        call("memory","memory:add",json!({"text":"Check the plan.","scope":"workspace"}))
    ]));
    pump_until(&mut rt,"all writes answered",|_|["create","room","memory"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    assert_eq!(job219_read_value(&relay,&browser,"create"),json!({"ok":true,"data":{}}));
    assert_eq!(job219_read_value(&relay,&browser,"room")["data"]["room"]["name"],"A room");
    assert_eq!(job219_read_value(&relay,&browser,"memory")["data"]["memories"][0]["workspaceId"],locust_core::people::workspace_id(&project));
    assert_eq!(locust_core::groups::load_groups(&store).unwrap().groups.len(),1);
    pump_until(&mut rt,"group receipt lands without new press",|s|s.org.groups.iter().any(|g|g.name=="Project"));
    release.send(()).unwrap();
    pump_until(&mut rt,"room receipt reloads after old read",|s|s.rooms.rooms.iter().any(|r|r.name=="A room"));
    desk_frame(&relay,&browser,4,json!([call("create","groups:create",json!("Project"))]));
    pump_until(&mut rt,"duplicate action refused",|_|told_desk(&relay,&browser,0).iter()
        .flat_map(|f|f["items"].as_array().into_iter().flatten())
        .any(|v|v["kind"]=="res"&&v["id"]=="create"&&v["refused"]==true));
    assert_eq!(locust_core::groups::load_groups(&store).unwrap().groups.len(),1);
}

#[test]
fn job220_d3_extra_team_registration_reaches_the_checked_writer(){
    use serde_json::json;
    let(root,store)=temp_store("desk-team-extra");let project=root.0.join("project");
    std::fs::create_dir(&project).unwrap();
    let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    rt.update(|s,_|s.home.folder_path=Some(project.to_string_lossy().into_owned()));
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take-team"}]));
    pump_until(&mut rt,"cover",|s|s.elsewhere_cover.covered);
    let create=json!({"name":"Fixture","hue":locust_core::native::HUES[0],"role":locust_core::native::ROLES[0]});
    desk_frame(&relay,&browser,2,json!([{"kind":"call","id":"create-extra","channel":"teammates:create","args":json!([create]).to_string()}]));
    pump_until(&mut rt,"checked create answered",|_|job219_desk_answer(&relay,&browser,"create-extra").is_some());
    let answer=job219_read_value(&relay,&browser,"create-extra");
    assert_eq!(answer["ok"],true,"{answer}");
    assert_eq!(answer["data"]["teammate"]["name"],"Fixture");
    assert_eq!(locust_core::people::team(&store).unwrap()["teammates"][0]["name"],"Fixture");
}
