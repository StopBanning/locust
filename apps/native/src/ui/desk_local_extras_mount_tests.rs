#[test]
fn job220_d3_local_usage_and_room_task_reach_the_registered_worker() {
    use serde_json::json;
    let(root,store)=temp_store("d3-local-extras");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let room=locust_core::room_store::create(&store,"Fixture",&["t_fixture".into()]).unwrap();
    let room_id=room.room_id;
    let relay=FakeRelay::new();let engine=BrowserEngine::new(store.clone());
    let mut rt=job219_browser_action_window(store.clone(),&relay,engine,&project);
    let browser=pair_desk_browser(&mut rt,&relay);
    let request=job219_request;
    let add=json!({"roomId":room_id,"op":"add","text":"Fixture task"});
    // A read does not need to have taken the window; a board press does.
    desk_frame(&relay,&browser,1,json!([request("usage","usage:read",json!("all")),request("inactive-task","rooms:task",add.clone())]));
    pump_until(&mut rt,"usage and inactive task receipts",|_|job219_desk_answer(&relay,&browser,"usage").is_some()&&job219_desk_answer(&relay,&browser,"inactive-task").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"usage")["summary"]["turns"],0);
    assert_eq!(job219_desk_answer(&relay,&browser,"inactive-task").unwrap()["refused"],true);
    assert!(locust_core::room_store::get(&store,&room_id).unwrap().unwrap().tasks.is_empty());
    let ledger=store.ledger_dir().unwrap();std::fs::create_dir_all(&ledger).unwrap();
    std::fs::write(ledger.join("m_damaged.jsonl"),b"damaged").unwrap();
    desk_frame(&relay,&browser,2,json!([request("bad-usage","usage:read",json!("all"))]));
    pump_until(&mut rt,"bad usage",|_|job219_desk_answer(&relay,&browser,"bad-usage").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"bad-usage"),json!({"ok":false,"message":"Usage could not be read from the record on this machine."}));
    std::fs::remove_file(ledger.join("m_damaged.jsonl")).unwrap();
    desk_frame(&relay,&browser,3,json!([{"kind":"take","id":"take-task"}]));
    pump_until(&mut rt,"active",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-task").is_some());
    desk_frame(&relay,&browser,4,json!([request("task","rooms:task",add.clone())]));
    pump_until(&mut rt,"task lands in the same room",|s|
        job219_desk_answer(&relay,&browser,"task").is_some()&&
        s.rooms.rooms.iter().any(|r|r.room_id==room_id&&r.tasks.iter().any(|task|task.text=="Fixture task")));
    let answer=job219_read_value(&relay,&browser,"task");
    assert_eq!(answer["data"]["room"]["tasks"][0]["text"],"Fixture task");
    // A duplicate press is refused by the shared task board, not silently
    // added to another record, and no other engine or room was created.
    desk_frame(&relay,&browser,5,json!([request("second","rooms:task",add)]));
    pump_until(&mut rt,"duplicate task refused",|_|job219_desk_answer(&relay,&browser,"second").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"second")["ok"],false);
    assert_eq!(locust_core::room_store::get(&store,&room_id).unwrap().unwrap().tasks.len(),1);
}
