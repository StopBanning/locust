use super::*;

// CompareView.tsx:349–401,418–466,597–626; App.tsx:5183–5202.
// The actual answer-pick path must write its receipt in the same window
// that sent both turns, not merely paint a pre-made comparison.
#[test]
fn job241_c2_task11_send_two_answers_and_keep_one_with_the_durable_receipt(){
    let (_dirs,store,mut rt)=boxed_window();
    let _g=native::hooks::install(store.clone(),fake("m1-app-server.py","success"));
    launch_fixture_comparison(&mut rt);
    pump(&mut rt,"both real comparison columns answered",all_slots_answered);
    settle(&mut rt);
    assert!(text_in(&rt,"compare-col-a").join(" ").contains("Hello world"));
    assert!(text_in(&rt,"compare-col-b").join(" ").contains("Hello world"));
    let id=rt.state.compare.active_id.clone().expect("the new comparison");
    let cmp=locust_core::compare::CompareStore::from_store(&store).unwrap();
    let saved=cmp.get(&id).unwrap().unwrap();
    assert!(saved.kept.is_none());
    assert_eq!(saved.slots.len(),2);
    assert!(saved.slots.iter().all(|s|s.mission_ids.len()==1));
    let path=store.ledger_dir().unwrap();
    for slot in &saved.slots{
        let bytes=std::fs::read_to_string(path.join(format!("{}.jsonl",slot.mission_ids[0]))).unwrap();
        assert!(bytes.contains("Hello world")&&bytes.contains("run.completed"));
    }
    click(&mut rt,"compare-keep-a");
    wait_for_compare_file_work(&mut rt);
    assert_eq!(cmp.get(&id).unwrap().unwrap().kept.unwrap().slot,locust_core::compare::CompareSlotId::A);
    assert!(text_in(&rt,"compare-foot-a").join(" ").contains("Kept"));
}

// App.tsx:5172,5183–5202, CompareView.tsx:418–466.
// Both agents make their own pages in the two real copies, then the actual
// Keep press brings only the chosen copy home and retires the other stage.
#[test]
fn job242_b2_task12_compare_two_made_pages_and_keep_one(){walk_task12(false);}
#[test]
fn job243_c2_task12_keyboard(){walk_task12(true);}

fn compare_tab(rt:&mut Runtime<State>,key:&str){
    for _ in 0..180{
        if rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.key.as_deref()==Some(key)){return;}
        rt.key(Key::Tab.into());rt.frame(0.016);
    }
    panic!("Tab could not reach {key}: {:?}",rt.elements().into_iter().filter(|e|e.focused&&!e.exiting).map(|e|e.key).collect::<Vec<_>>());
}
fn compare_activate(rt:&mut Runtime<State>,key:&str,keyboard:bool){
    if keyboard{compare_tab(rt,key);rt.key(Key::Text(" ".into()).into());settle(rt);}
    else{click(rt,key);}
}
fn walk_task12(keyboard:bool){
    use locust_core::compare::{CompareSlotId,CompareStore,ChangesIn};
    let (dirs,store,mut rt)=boxed_window();
    let _g=native::hooks::install(store.clone(),fake("m1-app-server.py","cards-job242-page"));
    let project=dirs.0.join("work").canonicalize().unwrap();
    if keyboard {rt.on_key=Some(crate::on_key);}
    rt.state.page_cards.here=true; // stand-in for Mac web view, real confined preview host
    compare_activate(&mut rt,"compare-mode-chip",keyboard);
    compare_activate(&mut rt,"compare-mode-compare",keyboard);
    compare_activate(&mut rt,"mode-chip",keyboard);
    compare_activate(&mut rt,"comparison-mode-auto",keyboard);
    if keyboard{
        compare_tab(&mut rt,"composer");
        rt.paste("Build a sample page");rt.frame(0.016);
        assert_eq!(rt.state.draft.text,"Build a sample page");
        rt.key(Key::Enter.into());rt.frame(0.016);
    }else{type_and_send(&mut rt,"Build a sample page");}
    pump(&mut rt,"two completed page-making turns",all_slots_answered);
    settle(&mut rt);
    let id=rt.state.compare.active_id.clone().unwrap();
    let cmp=CompareStore::from_store(&store).unwrap();
    let saved=cmp.get(&id).unwrap().unwrap();
    assert_eq!(saved.changes_in,Some(ChangesIn::Copy));
    assert_eq!(saved.slots.len(),2);
    let copies=locust_core::compare_copies::compare_root(&store);
    let want_a=std::fs::read_to_string(copies.join(format!("{id}-a/index.html"))).unwrap();
    let want_b=std::fs::read_to_string(copies.join(format!("{id}-b/index.html"))).unwrap();
    assert_eq!(want_a,"<h1>Made by synthetic-model</h1>\n");
    assert_eq!(want_b,"<h1>Made by synthetic-model-beta</h1>\n");
    for slot in &saved.slots {
        let wire=std::fs::read_to_string(store.ledger_dir().unwrap().join(format!("{}.jsonl",slot.mission_ids[0]))).unwrap();
        assert!(wire.contains("index.html")&&wire.contains("run.completed"));
    }
    assert!(!project.join("index.html").exists(),"copies have not touched the project");
    let bodies=|s:&State|{
        let Some(host)=s.page_cards.host()else{return Vec::new();};
        let host=crate::invariants::lock(host);
        host.tabs.iter().filter_map(|tab|{
            let addr=tab.commands.iter().find_map(|cmd|if let crate::browser::Command::Load(url)=cmd {Some(url)}else{None})?;
            let read=host.read_preview(tab.id,addr,addr);
            assert_eq!(read.status,200);
            Some(String::from_utf8(read.body).unwrap())
        }).collect::<Vec<_>>()
    };
    pump(&mut rt,"both actual compare stage pages owned",|s|bodies(s).len()==2);
    assert!(bodies(&rt.state).contains(&want_a)&&bodies(&rt.state).contains(&want_b));
    compare_activate(&mut rt,"compare-keep-a",keyboard);
    wait_for_compare_file_work(&mut rt);
    assert_eq!(cmp.get(&id).unwrap().unwrap().kept.unwrap().slot,CompareSlotId::A);
    assert_eq!(std::fs::read_to_string(project.join("index.html")).unwrap(),want_a);
    assert!(!copies.join(format!("{id}-b")).exists());
    pump(&mut rt,"only the kept page remains",|s|bodies(s)==[want_a.clone()]);
    // App.tsx:5205–5208,5237 opens the kept mission and closes Compare.
    // A real pair of runs is already in history, so the final view is the
    // chosen thread, not either of Compare's two captions.
    let newest=saved.slots.iter().find(|s|s.slot==CompareSlotId::A).unwrap().mission_ids.last().unwrap();
    pump(&mut rt,"the kept conversation opens",|s|crate::pages::is(s,crate::pages::Page::Conversation)&&s.ledger.as_ref().is_some_and(|p|!p.loading&&p.snapshot.tip==newest.as_str()));
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some("I made a sample page in index.html.")));
    assert!(rt.find("compare-keep-a").is_none()&&rt.find("compare-keep-b").is_none());
}
