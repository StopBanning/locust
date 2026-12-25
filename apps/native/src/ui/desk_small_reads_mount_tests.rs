// main/index.ts:3744–3750, 6566–6572; own-command-ipc.ts:54–62.
#[test]
fn job221_desk_small_reads_answer_the_paired_browser_without_exposing_hidden_keys() {
    use serde_json::json;
    let(root,store)=temp_store("small-reads");
    let project=root.0.join("project");std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let command=locust_core::own_commands::project_dir(&project);
    std::fs::create_dir_all(&command).unwrap();
    std::fs::write(command.join("brief.md"),"Read $ARGUMENTS").unwrap();
    std::fs::write(command.join("run.md"),"!`echo fixture`").unwrap();
    let log=locust_core::diagnostic_log::log_path(store.root());
    std::fs::write(&log,"fixture log").unwrap();
    let models=store.root().join(locust_core::own_models::FILE);
    std::fs::write(&models,json!({"schemaVersion":1,"models":[{"ownId":"01234567","name":"Fixture",
        "baseUrl":"https://example.invalid/v1","model":"model","createdAt":"2026-01-01T00:00:00Z","key":"opaque-fixture"}]}).to_string()).unwrap();
    let relay=FakeRelay::new();let engine=BrowserEngine::new(store.clone());
    let mut rt=job219_browser_action_window(store.clone(),&relay,engine,&project);
    let browser=pair_desk_browser(&mut rt,&relay);
    let input=|name:&str|json!({"name":name,"source":"project","arguments":"fixture"});
    desk_frame(&relay,&browser,1,json!([
        {"kind":"call","id":"models","channel":"ownModels:list","args":"[]"},
        {"kind":"call","id":"diagnostics","channel":"diagnostics:report","args":"[]"},
        job219_request("plain","own-commands:expand",input("brief")),
        job219_request("shell","own-commands:expand",input("run"))
    ]));
    pump_until(&mut rt,"small reads",|_|["models","diagnostics","plain","shell"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    let listed=job219_read_value(&relay,&browser,"models");
    assert_eq!(listed["data"]["models"][0]["model"],"model");
    assert_eq!(listed["data"]["models"][0]["hasKey"],true);
    assert!(!listed.to_string().contains("opaque-fixture"));
    assert_eq!(job219_read_value(&relay,&browser,"diagnostics"),json!({"path":log,"exists":true,"byteTotal":11}));
    assert_eq!(job219_read_value(&relay,&browser,"plain"),json!({"ok":true,"text":"Read fixture"}));
    assert_eq!(job219_read_value(&relay,&browser,"shell"),json!({"ok":false,"message":locust_core::desk::WINDOW_ONLY_SAYS}));
    std::fs::write(models,"bad").unwrap();
    desk_frame(&relay,&browser,2,json!([{"kind":"call","id":"unknown","channel":"ownModels:list","args":"[]"}]));
    pump_until(&mut rt,"bad model store",|_|job219_desk_answer(&relay,&browser,"unknown").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"unknown")["ok"],false);
}
