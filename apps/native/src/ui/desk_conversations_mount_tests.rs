// Through the existing paired browser fixture, covered by the actual
// DeskHost's access check and own registered worker. No cloud or provider.
#[test]
fn job220_d1_browser_conversation_writes_and_trash_use_the_saved_profile() {
    use serde_json::json;
    let (root,store)=temp_store("d1-saved-profile");
    let project=root.0.join("project");
    std::fs::create_dir(&project).unwrap();
    let project=project.canonicalize().unwrap();
    let team=json!({"schemaVersion":1,"teammates":[
        {"teammateId":"t_first","name":"First","hue":"lime","role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}},
        {"teammateId":"t_second","name":"Second","hue":"lime","role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z","route":{"runtime":"codex","model":"account-default","mode":"ask"}}],
        "missionOwners":{"m_d1":"t_first"},"missionTitles":{"m_d1":"Old title"},"settings":{}});
    store.save_json("teammates.json",&team).unwrap();
    let writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,"m_d1","A saved question","account-default","codex","codex",&[],None,
        &json!({"workspaceId":locust_core::people::workspace_id(&project),"mode":"ask"})).unwrap();
    drop(writer);
    let relay=FakeRelay::new();
    let engine=BrowserEngine::new(store.clone());
    let mut rt=job219_browser_action_window(store.clone(),&relay,engine,&project);
    let browser=pair_desk_browser(&mut rt,&relay);
    let request=job219_request;
    let rename=json!({"missionId":"m_d1","title":"New title"});
    desk_frame(&relay,&browser,1,json!([request("inactive","teammates:renameMission",rename.clone())]));
    pump_until(&mut rt,"inactive refused",|_|job219_desk_answer(&relay,&browser,"inactive").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"inactive").unwrap()["refused"],true);
    desk_frame(&relay,&browser,2,json!([{"kind":"take","id":"take-d1"}]));
    pump_until(&mut rt,"active browser",|s|s.elsewhere_cover.covered&&job219_desk_answer(&relay,&browser,"take-d1").is_some());
    let mut q=3;
    for (rid,channel,body) in [
        ("rename","teammates:renameMission",rename),
        ("pin","teammates:pinMission",json!({"missionId":"m_d1","pinned":true})),
        ("settle","teammates:settleMission",json!({"missionId":"m_d1"})),
        ("assign","teammates:assign",json!({"missionId":"m_d1","teammateId":"t_second"})),
    ] {
        desk_frame(&relay,&browser,q,json!([request(rid,channel,body)])); q+=1;
        pump_until(&mut rt,rid,|_|job219_desk_answer(&relay,&browser,rid).is_some());
        assert_eq!(job219_read_value(&relay,&browser,rid),json!({"ok":true,"data":{}}));
    }
    let saved=locust_core::desk_reads::profile_json(&store,"teammates.json").unwrap().unwrap();
    assert_eq!(saved["missionTitles"]["m_d1"],"New title");
    assert!(saved["missionPins"].as_array().unwrap().contains(&json!("m_d1")));
    assert!(saved["missionSettled"].as_object().unwrap().contains_key("m_d1"));
    assert_eq!(saved["missionOwners"]["m_d1"],"t_second");

    let path=store.root().join("teammates.json");
    std::fs::write(&path,b"not json").unwrap();
    desk_frame(&relay,&browser,q,json!([request("damaged","teammates:renameMission",json!({"missionId":"m_d1","title":"must not replace"}))]));q+=1;
    pump_until(&mut rt,"damaged store refused",|_|job219_desk_answer(&relay,&browser,"damaged").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"damaged")["ok"],false);
    assert_eq!(std::fs::read(&path).unwrap(),b"not json");
    store.save_json("teammates.json",&saved).unwrap();

    for (rid,channel,body) in [
        ("deleted","mission:delete",json!("m_d1")),
        ("duplicate","mission:delete",json!("m_d1")),
        ("listed","mission:trash:list",json!(null)),
        ("restored","mission:restore",json!("m_d1")),
        ("listed-after","mission:trash:list",json!(null))
    ] {
        desk_frame(&relay,&browser,q,json!([request(rid,channel,body)]));q+=1;
        pump_until(&mut rt,rid,|_|job219_desk_answer(&relay,&browser,rid).is_some());
        let answer=job219_read_value(&relay,&browser,rid);
        match rid {
            "duplicate"=>assert_eq!(answer["error"]["code"],"NOT_FOUND"),
            "listed"=>assert_eq!(answer["data"]["missions"][0]["missionId"],"m_d1"),
            "listed-after"=>assert_eq!(answer["data"]["missions"],json!([])),
            "restored"=>assert_eq!(answer,json!({"ok":true,"data":{"count":1}})),
            _=>assert_eq!(answer,json!({"ok":true})),
        }
    }
    assert!(store.ledger_dir().unwrap().join("m_d1.jsonl").is_file());
}
