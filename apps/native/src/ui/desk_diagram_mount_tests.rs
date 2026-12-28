#[test]
fn job224_c_paired_diagram_returns_the_real_picture_and_refusals(){
    use serde_json::json;
    let(_root,store)=temp_store("desk-diagram");
    let relay=FakeRelay::new();
    let mut rt=Box::new(headless_phone_window(store,&relay));
    rt.update(|s,_|{s.appearance=Some(true);mirror_desk(s);});
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));let browser=pair_desk_browser(&mut rt,&relay);
    let source="flowchart TD\nA[Start &amp; &lt;finish&gt;] --> B[Done]";
    let ask=|id:&str,args:serde_json::Value|json!({"kind":"call","id":id,"channel":"reply:diagram","args":args.to_string()});
    desk_frame(&relay,&browser,1,json!([
        ask("dark",json!([source])),ask("bad",json!([false])),ask("unsupported",json!(["architecture-beta\nservice todo(server)[Todo]"])),
        ask("empty",json!([" "])),ask("huge",json!(["x".repeat(40_001)]))
    ]));
    pump_until(&mut rt,"diagram answers",|_|["dark","bad","unsupported","empty","huge"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    let dark=job219_read_value(&relay,&browser,"dark");
    assert_eq!(dark["ok"],true,"{dark}");
    assert_eq!(dark["kind"],"flowchart-v2");
    assert!(dark["width"].as_u64().is_some_and(|w|w>0&&w<=20_000));
    assert!(dark["height"].as_u64().is_some_and(|h|h>0&&h<=20_000));
    let svg=dark["svg"].as_str().unwrap();
    assert!(svg.starts_with("<svg ")&&svg.contains("<text ")&&svg.contains("Start &amp; &lt;finish&gt;")&&svg.contains("Done"));
    assert!(svg.contains(&crate::look::tokens(true).color("bg-raised").hex()));
    assert!(!svg.contains("href=")&&!svg.contains("<script"));
    assert_eq!(job219_read_value(&relay,&browser,"bad"),json!({"ok":false,"message":"there was no diagram to draw"}));
    assert_eq!(job219_read_value(&relay,&browser,"empty"),json!({"ok":false,"message":"it is not a diagram Locust draws"}));
    assert_eq!(job219_read_value(&relay,&browser,"huge"),json!({"ok":false,"message":"it is not a diagram Locust draws"}));
    assert_eq!(job219_read_value(&relay,&browser,"unsupported")["ok"],false);
    rt.update(|s,_|{s.appearance=Some(false);mirror_desk(s);});
    desk_frame(&relay,&browser,2,json!([ask("light",json!([source]))]));
    pump_until(&mut rt,"light SVG",|_|job219_desk_answer(&relay,&browser,"light").is_some());
    let light=job219_read_value(&relay,&browser,"light");
    assert_eq!(light["ok"],true);
    let light=light["svg"].as_str().unwrap();
    assert!(light.contains(&crate::look::tokens(false).color("bg-raised").hex()));
    assert_ne!(svg,light);
}

#[test]
fn job224_c_diagram_does_not_guess_an_unknown_theme(){
    use serde_json::json;
    let args=[locust_core::desk_host::DeskValue::Json(json!("flowchart TD\nA-->B"))];
    assert_eq!(crate::diagram::browser_picture(&args,None).to_json_lossy(),
        json!({"ok":false,"message":"Locust could not draw it","again":true}));
}

#[test]
fn job228_paired_diagram_returns_authored_title_only_when_present(){
    use serde_json::json;
    let (_root,store)=temp_store("desk-diagram-title");
    let relay=FakeRelay::new();
    let mut rt=Box::new(headless_phone_window(store,&relay));
    rt.update(|s,_| {s.appearance=Some(true);mirror_desk(s);});
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));let browser=pair_desk_browser(&mut rt,&relay);
    let call=|id:&str,source:&str|json!({"kind":"call","id":id,"channel":"reply:diagram","args":json!([source]).to_string()});
    desk_frame(&relay,&browser,1,json!([
        call("titled","---\ntitle: A reader's diagram\n---\nflowchart TD\nA-->B"),
        call("plain","flowchart TD\nA-->B")
    ]));
    pump_until(&mut rt,"diagram titles",|_|["titled","plain"].iter().all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
    let titled=job219_read_value(&relay,&browser,"titled");
    assert_eq!(titled["ok"],true,"{titled}");
    assert_eq!(titled["title"],"A reader's diagram");
    let plain=job219_read_value(&relay,&browser,"plain");
    assert_eq!(plain["ok"],true,"{plain}");
    assert!(plain.get("title").is_none(),"no invented title");
}
