// The real mounted phone/DeskHost, only the paired relay is a fake.
#[test]
fn job221_c_appearance_set_uses_the_window_and_resolves_system_from_its_environment(){
    use serde_json::json;
    let(_root,store)=temp_store("c-appearance");
    let relay=FakeRelay::new();
    let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    rt.set_system_dark(false);
    rt.frame(0.0);
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));
    let browser=pair_desk_browser(&mut rt,&relay);
    let action=|id:&str,mode:&str|job219_request(id,"appearance:set",json!(mode));
    desk_frame(&relay,&browser,1,json!([action("before","light")]));
    pump_until(&mut rt,"before active",|_|job219_desk_answer(&relay,&browser,"before").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"before").unwrap()["ok"],false);
    desk_frame(&relay,&browser,2,json!([{"kind":"take","id":"take-c-theme"}]));
    pump_until(&mut rt,"active",|s|s.elsewhere_cover.covered);
    desk_frame(&relay,&browser,3,json!([action("dark","dark")]));
    pump_until(&mut rt,"dark answer",|_|job219_desk_answer(&relay,&browser,"dark").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"dark")["resolved"],"dark");
    assert_eq!(rt.state.appearance,Some(true));
    desk_frame(&relay,&browser,4,json!([action("system","system")]));
    pump_until(&mut rt,"system answer",|_|job219_desk_answer(&relay,&browser,"system").is_some());
    let answer=job219_read_value(&relay,&browser,"system");
    assert_eq!(answer["theme"],"system");
    assert_eq!(answer["resolved"],"light");
    assert_eq!(rt.state.appearance,None);
    assert_eq!(locust_core::workspace_settings::load_theme(&store),locust_core::workspace_settings::ThemeChoice::System);
    // A real system change updates the completed window receipt without
    // asking the browser what its own theme is.
    rt.set_system_dark(true);rt.frame(0.05);
    rt.update(|s,_|mirror_desk(s));
    desk_frame(&relay,&browser,5,json!([{"kind":"call","id":"get-system","channel":"appearance:get","args":"[]"}]));
    pump_until(&mut rt,"get system",|_|job219_desk_answer(&relay,&browser,"get-system").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"get-system")["resolved"],"dark");
    desk_frame(&relay,&browser,6,json!([action("invalid","sepia")]));
    pump_until(&mut rt,"invalid unchanged",|_|job219_desk_answer(&relay,&browser,"invalid").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"invalid")["theme"],"system");
}

/// Settings are saved off the window's thread, so the browser's answer waits for the save: a theme that did not
/// land is refused in words and taken back on screen, never answered as set.
#[test]
fn a_browser_hears_that_its_theme_was_not_saved(){
    use serde_json::json;
    let(_root,store)=temp_store("theme-refused");
    let relay=FakeRelay::new();
    let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
    rt.set_system_dark(false);
    rt.frame(0.0);
    click_key(&mut rt,"phone-switch");
    pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.enabled&&p.connected));
    rt.update(|s,_|mirror_desk(s));
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take-theme-refused"}]));
    pump_until(&mut rt,"active",|s|s.elsewhere_cover.covered);
    let action=|id:&str,mode:&str|job219_request(id,"appearance:set",json!(mode));
    desk_frame(&relay,&browser,2,json!([action("light","light")]));
    pump_until(&mut rt,"light answer",|_|job219_desk_answer(&relay,&browser,"light").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"light")["theme"],"light");
    let file=store.root().join("appearance.json");
    std::fs::remove_file(&file).unwrap();std::fs::create_dir(&file).unwrap();
    desk_frame(&relay,&browser,3,json!([action("dark","dark")]));
    pump_until(&mut rt,"dark answer",|_|job219_desk_answer(&relay,&browser,"dark").is_some());
    assert_eq!(job219_desk_answer(&relay,&browser,"dark").unwrap()["ok"],false);
    assert_eq!(rt.state.appearance,Some(false),"the theme that was not saved is taken back");
}

// index.ts:7601–7610 and conversationQueue.ts:43–63. The old row array
// cannot identify a Send versus Edit/Delete. We only allow exact append,
// through the existing QueueIo, held for the desktop, never a repeat.
#[test]
fn job221_c_queue_append_is_owned_once_and_never_replaces_a_reserved_send(){
    use serde_json::json;
    use std::sync::mpsc;
    let(root,store)=temp_store("c-queue");let project=root.0.join("project");
    std::fs::create_dir(&project).unwrap();let project=project.canonicalize().unwrap();
    let relay=FakeRelay::new();
    let engine=Arc::new(CConversationEngine{store:store.clone(),calls:Mutex::default(),lost:AtomicBool::new(false)});
    let mut rt=job221_c_window(store.clone(),&relay,&project,engine.clone(),false);
    rt.update(|s,_|crate::composer_wiring::begin_queue_for_test(s));
    pump_until(&mut rt,"ordinary queue read",|s|!s.queue_io.reading());
    let browser=pair_desk_browser(&mut rt,&relay);
    desk_frame(&relay,&browser,1,json!([{"kind":"take","id":"take-c-queue"}]));
    pump_until(&mut rt,"active",|s|s.elsewhere_cover.covered);
    let write=|id:&str,rows:serde_json::Value|job219_request(id,"queued-messages:write",rows);
    let one=json!({"id":"q_c_one","key":"m_c_source","text":"Saved one"});
    let two=json!({"id":"q_c_two","key":"m_c_source","text":"Saved two"});
    let queue_path=crate::composer::queue_store::queue_path(&store).unwrap();
    std::fs::create_dir_all(queue_path.parent().unwrap()).unwrap();
    std::fs::write(&queue_path,b"damaged original queue").unwrap();
    desk_frame(&relay,&browser,2,json!([write("bad-before",json!([one]))]));
    pump_until(&mut rt,"bad-before",|_|job219_desk_answer(&relay,&browser,"bad-before").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"bad-before")["ok"],false);
    assert_eq!(std::fs::read(&queue_path).unwrap(),b"damaged original queue");
    std::fs::remove_file(&queue_path).unwrap();
    let(entered,arrived)=mpsc::channel();let(release,held)=mpsc::channel();let held=Mutex::new(held);
    let caller=std::thread::current().id();
    rt.update(|s,_|crate::composer_wiring::hold_desk_queue_write_for_test(s,Some(Arc::new(move||{
        assert_ne!(caller,std::thread::current().id());entered.send(()).unwrap();
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
    }))));
    let first=write("first",json!([one]));
    desk_frame(&relay,&browser,3,json!([first.clone()]));
    pump_until(&mut rt,"ordinary queue worker began",|_|arrived.try_recv().is_ok());
    assert!(rt.state.queue_io.writing());
    assert!(rt.state.queue_rows.is_empty());
    assert!(crate::composer::read_queue(&store).unwrap().is_empty());
    desk_frame(&relay,&browser,4,json!([first]));
    release.send(()).unwrap();
    pump_until(&mut rt,"saved one",|s|!s.queue_io.writing()&&s.queue_rows.len()==1&&job219_desk_answer(&relay,&browser,"first").is_some());
    rt.update(|s,_|crate::composer_wiring::hold_desk_queue_write_for_test(s,None));
    assert_eq!(rt.state.queue_rows[0].id,"q_c_one");
    assert!(rt.state.queue_rows[0].restored,"the desktop must not auto-send the browser's saved follow-up");
    assert_eq!(crate::composer::read_queue(&store).unwrap().len(),1);
    assert!(engine.calls.lock().unwrap().is_empty());
    // A destructive replacement and a fabricated attachment are ambiguous:
    // the old protocol cannot say whether this removes a row for Send or Edit.
    for(seq,id,rows)in [(5,"remove",json!([])),(6,"change",json!([{"id":"q_c_one","key":"m_c_source","text":"changed"}])),
        (7,"forged",json!([one,{"id":"q_bad","key":"m_c_source","text":"bad","attachments":["/outside"]}]))]{
        desk_frame(&relay,&browser,seq,json!([write(id,rows)]));
        pump_until(&mut rt,id,|_|job219_desk_answer(&relay,&browser,id).is_some());
        assert_eq!(job219_read_value(&relay,&browser,id)["ok"],false);
        assert_eq!(crate::composer::read_queue(&store).unwrap()[0].text,"Saved one");
    }
    // A durable dispatch receipt not yet acknowledged belongs to a possibly
    // already-sent message. Neither an append nor replacement may erase it.
    let before=crate::composer::read_queue(&store).unwrap();
    for(seq,id,rows)in [(8,"duplicate",json!([one,one])),(9,"unrecorded",json!([one,{"id":"q_other","key":"m_nonexistent","text":"Do not send"}]))]{
        desk_frame(&relay,&browser,seq,json!([write(id,rows)]));
        pump_until(&mut rt,id,|_|job219_desk_answer(&relay,&browser,id).is_some());
        assert_eq!(job219_read_value(&relay,&browser,id)["ok"],false);
    }
    // A concurrent completed ordinary write may change the durable words
    // while the browser still holds its old list: compare the actual file.
    let mut changed=before.clone();changed[0].text="A newer saved word".into();
    crate::composer::write_queue(&store,&changed).unwrap();
    desk_frame(&relay,&browser,10,json!([write("stale",json!([one,two]))]));
    pump_until(&mut rt,"stale",|_|job219_desk_answer(&relay,&browser,"stale").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"stale")["ok"],false);
    assert_eq!(crate::composer::read_queue(&store).unwrap()[0].text,"A newer saved word");
    crate::composer::write_queue(&store,&before).unwrap();
    crate::composer::queue_store::write_dispatch(&store,&[],&before).unwrap();
    // The ordinary Send removal's visible acknowledgement has landed;
    // its original words still belong to the durable dispatch receipt.
    rt.state.queue_rows.clear();
    desk_frame(&relay,&browser,11,json!([write("reserved",json!([one,two]))]));
    pump_until(&mut rt,"reserved",|_|job219_desk_answer(&relay,&browser,"reserved").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"reserved")["ok"],false);
    let recovered=crate::composer::queue_store::recover_queue(&store).unwrap();
    assert_eq!(recovered.len(),1);
    assert_eq!(recovered[0].text,"Saved one");
    assert_eq!(recovered[0].held.as_deref(),Some(crate::composer::queue::QUEUE_UNCERTAIN_NOTE));
    let queue_path=crate::composer::queue_store::queue_path(&store).unwrap();
    std::fs::write(&queue_path,b"damaged queue").unwrap();
    desk_frame(&relay,&browser,12,json!([write("unreadable",json!([one,two]))]));
    pump_until(&mut rt,"unreadable",|_|job219_desk_answer(&relay,&browser,"unreadable").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"unreadable")["ok"],false);
    assert_eq!(std::fs::read(&queue_path).unwrap(),b"damaged queue");
    // A comparison column has a valid mission record but is not a
    // conversation queue. Its own folder and runner retain authority.
    std::fs::remove_file(&queue_path).unwrap();
    use locust_core::compare::{CompareStore,CreateCompareInput,CompareRoute,CompareSlotId};
    let compares=CompareStore::from_store(&store).unwrap();
    let c=compares.create(CreateCompareInput{teammate_id:None,prompt:"Compare this".into(),
        routes:vec![CompareRoute::new("codex","a"),CompareRoute::new("claude","b")],
        changes:false,changes_in:None,blind:false,base:None,rerun_of:None}).unwrap();
    compares.add_turn(&c.compare_id,CompareSlotId::A,"m_c_source").unwrap();
    desk_frame(&relay,&browser,13,json!([write("column",json!([one]))]));
    pump_until(&mut rt,"column",|_|job219_desk_answer(&relay,&browser,"column").is_some());
    assert_eq!(job219_read_value(&relay,&browser,"column")["ok"],false);
    assert!(crate::composer::read_queue(&store).unwrap().is_empty());
    assert!(engine.calls.lock().unwrap().is_empty());
}
