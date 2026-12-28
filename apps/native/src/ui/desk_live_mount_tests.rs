// App.tsx:3241–3582 / 3178–3192, main/desk-host.ts:153–160.
// Real paired-browser frames and the same writer a native runtime uses.
// The browser goes away, then opens from history as a newly mounted page;
// this does NOT claim that Electron's same-page reconnect has an ACK/replay.
#[test]
fn job220_browser_sees_a_live_turn_and_fresh_reopen_has_the_whole_reply_once() {
    use serde_json::json;
    let (root,store)=temp_store("desk-live-turn");
    let project=root.0.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let project=std::fs::canonicalize(project).unwrap();
    let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(
        &store,"m_live_browser","A fixture question","account-default","codex","codex",&[],None,
        &json!({"workspaceId":locust_core::people::workspace_id(&project)})).unwrap();
    let write=|writer:&mut locust_core::ledger_write::LedgerWriter,text:&str,done:bool|{
        writer.append("message.delta",json!({"itemId":"reply","operation":"append","text":text,"final":done,
            "evidence":{"redacted":true,"raw":{"private":"not a public field"}}}),None).unwrap();
    };
    write(&mut writer,"Before ",false);
    let relay=FakeRelay::new();
    let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"the fake relay connects",|s|s.phone_anywhere.as_ref().is_some_and(|a|a.enabled&&a.connected));
    let browser=pair_desk_browser(&mut rt,&relay);
    rt.update(|s,_|{
        s.home.folder_path=Some(project.to_string_lossy().into_owned());
        let mut known=locust_core::engine_api::PresentationReads::default();
        known.live_mission_ids=Some(vec!["m_live_browser".into()]);
        s.engine_presentation=Some(Arc::new(known));
        s.engine_presentation_known=true;s.engine_presentation_poll=true;
        mirror_desk(s);
    });
    let events=||told_events(&relay,&browser,0).into_iter().filter_map(|(channel,args)| {
        (channel=="codex-mission:update"&&args[0]["kind"]=="event"&&args[0]["missionId"]=="m_live_browser")
            .then(||args[0].clone())
    }).collect::<Vec<_>>();
    let history_text=|id:&str|{
        let answer=job219_read_value(&relay,&browser,id);
        assert_eq!(answer["ok"],true,"{answer}");
        answer["data"]["missions"].as_array().unwrap().iter().find(|m|m["missionId"]=="m_live_browser")
            .unwrap()["events"].as_array().unwrap().iter().filter(|e|e["type"]=="message.delta")
            .filter_map(|e|e["payload"]["text"].as_str()).collect::<String>()
    };
    assert_eq!(locust_core::desk_live::subscribers_for_test(store.root()),0);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"live-take"}]));
    pump_until(&mut rt,"the holding browser takes the live feed",|_|job219_desk_answer(&relay,&browser,"live-take").is_some());
    assert_eq!(locust_core::desk_live::subscribers_for_test(store.root()),1);
    // This fragment may reach the feed before the history answer, or just
    // after it. The cut covers it in either order, never a second append.
    write(&mut writer,"the cut ",false);
    desk_frame(&relay,&browser,2,json!([{"kind":"call","channel":"mission-history:list","id":"first-history","args":"[]"}]));
    pump_until(&mut rt,"the history answer",|_|job219_desk_answer(&relay,&browser,"first-history").is_some());
    assert_eq!(history_text("first-history"),"Before the cut ");
    write(&mut writer,"while ",false);
    writer.append("tool.started",json!({"itemId":"tool","toolKind":"command","name":"Read"}),None).unwrap();
    writer.append("tool.completed",json!({"itemId":"tool","toolKind":"command","name":"Read","output":"result"}),None).unwrap();
    write(&mut writer,"reading ",false);
    pump_until(&mut rt,"four live updates before the turn ends",|_|events().len()>=4);
    let got=events();
    assert_eq!(got.iter().map(|e|e["event"]["sequence"].as_u64().unwrap()).collect::<Vec<_>>(),[3,4,5,6]);
    assert_eq!(got[0]["event"]["payload"]["text"],"while ");
    assert_eq!(got[1]["event"]["type"],"tool.started");
    assert_eq!(got[2]["event"]["type"],"tool.completed");
    assert_eq!(got[3]["event"]["payload"]["text"],"reading ");
    assert!(!got[3].to_string().contains("not a public field"));
    // Lose the active window. While away, the writer continues, not the
    // transient stream. Opening it again takes a fresh history receipt.
    let host=rt.state.phone_anywhere_link.desk.clone().unwrap();
    host.take_back();host.flush();
    assert_eq!(locust_core::desk_live::subscribers_for_test(store.root()),0);
    write(&mut writer,"while away ",false);
    desk_frame(&relay,&browser,3,json!([{"kind":"take","id":"fresh-take"}]));
    pump_until(&mut rt,"the browser opens again",|_|job219_desk_answer(&relay,&browser,"fresh-take").is_some());
    write(&mut writer,"after opening ",false);
    desk_frame(&relay,&browser,4,json!([{"kind":"call","channel":"mission-history:list","id":"fresh-history","args":"[]"}]));
    pump_until(&mut rt,"the new page's history",|_|job219_desk_answer(&relay,&browser,"fresh-history").is_some());
    let full=history_text("fresh-history");
    assert_eq!(full,"Before the cut while reading while away after opening ");
    write(&mut writer,"complete.",true);
    writer.append("run.completed",json!({"usage":{},"process":{"exitCode":0}}),None).unwrap();
    pump_until(&mut rt,"the last words and terminal event",|_|events().iter().any(|e|e["event"]["type"]=="run.completed"));
    let all=events();
    assert_eq!(all.iter().map(|e|e["event"]["sequence"].as_u64().unwrap()).collect::<Vec<_>>(),[3,4,5,6,9,10]);
    assert_eq!(format!("{}{}",full,all[4]["event"]["payload"]["text"].as_str().unwrap()),
        "Before the cut while reading while away after opening complete.");
    assert_eq!(all[5]["event"]["type"],"run.completed");
}
