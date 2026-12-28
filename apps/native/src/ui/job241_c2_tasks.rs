//! Continuous day tasks: real window view and poll, synthetic profile;
//! pointer and key events go to mounted controls, not their callbacks.
use super::*;

#[inline(never)]
fn state_on(store:&Store, root:&Path)->State{
    let mut s=State::default();
    s.engine=Some(Kind::Native);
    s.data=Some(store.clone());
    s.browser.initialized=true;
    s.layout_pref="wide".into();
    s.home.folder_path=Some(root.join("work").to_string_lossy().into());
    apply_team(&mut s,native::parse_roster(&people::team(store).unwrap().to_string()).unwrap());
    s
}
#[inline(never)]
fn task_window()->(Dirs,Store,native::hooks::Guard,Box<Runtime<State>>){
    task_window_team(false)
}

#[inline(never)]
fn task_window_team(room:bool)->(Dirs,Store,native::hooks::Guard,Box<Runtime<State>>){
    let path=std::env::temp_dir().join(format!("locust-job241-c2-{}-{}",std::process::id(),TEMP_ID.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(path.join("electron/mission-ledger")).unwrap();
    std::fs::create_dir_all(path.join("work")).unwrap();
    let store=Store::new(path.join("native"),path.join("electron")).unwrap();
    seed_routine_team(&store,&path.join("work"),"ask");
    if room {
        let entry=|id:&str,name:&str,role:&str|json!({"teammateId":id,"name":name,"role":"Custom","roleTitle":role,
            "hue":"blue","createdAt":"2026-11-01T00:00:00Z","route":{"runtime":"codex","model":"synthetic-model","mode":"ask"},
            "folder":path.join("work").to_string_lossy()});
        store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[entry("tm_codec","Codec","Build"),
            entry("tm_pip","Pip","Check"),entry("tm_arbiter","Arbiter","Judge the two answers")],"missionOwners":{},"settings":{}})).unwrap();
    }
    let hook=native::hooks::install(store.clone(),None);
    let mut rt=Box::new(Runtime::new(state_on(&store,&path),view,(1400.0,1000.0),Env::new(true,1.0)));
    rt.on_key=Some(crate::on_key);
    (Dirs(path),store,hook,rt)
}
fn drawn_words(rt:&Runtime<State>,key:&str)->String{
    if let Some(t)=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).and_then(|e|e.text){return t;}
    text_in(rt,key).join(" ")
}
fn focused(rt:&Runtime<State>,key:&str)->bool{
    rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.key.as_deref()==Some(key))
}
fn key(rt:&mut Runtime<State>,which:Key){
    rt.key(which.into());
    settle(rt);
}
fn chord(rt:&mut Runtime<State>,c:char){
    rt.key(KeyEvent{key:Key::Command(c),mods:rune::Mods{cmd:true,..Default::default()}});
    settle(rt);
}
fn fill_field(rt:&mut Runtime<State>,field:&str,words:&str){
    click_into_view(rt,field);
    assert!(focused(rt,field),"real field {field} holds the keyboard");
    chord(rt,'a');
    rt.paste(words);
    settle(rt);
}
fn tab_to(rt:&mut Runtime<State>,target:&str){
    for _ in 0..180{
        if focused(rt,target){return}
        key(rt,Key::Tab);
    }
    panic!("Tab could not reach {target}: {:?}",rt.elements().into_iter().filter(|e|e.focused).map(|e|e.key).collect::<Vec<_>>());
}

fn ledger_one(store:&Store,id:&str,prompt:&str){
    let dir=store.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let start=json!({"schemaVersion":27,"recordType":"mission.created","occurredAt":"2026-11-12T10:00:00Z",
        "metadata":{"missionId":id,"runId":format!("run-{id}"),"prompt":prompt,"runtime":"codex","model":"synthetic-model",
            "createdAt":"2026-11-12T10:00:00Z"}});
    let done=json!({"schemaVersion":27,"recordType":"mission.event","event":{"type":"run.completed","sequence":1,"occurredAt":"2026-11-12T10:00:01Z","payload":{}}});
    std::fs::write(dir.join(format!("{id}.jsonl")),format!("{start}\n{done}\n")).unwrap();
}
fn list_conversation(rt:&mut Runtime<State>,id:&str){
    // The fixture's initial on-disk record enters by the normal list reader.
    // User-visible navigation itself is never faked by state change.
    rt.update(|s,_|refresh_recent(s));
    pump(rt,"synthetic conversation listed",|s|s.recent.iter().any(|r|r.id==id));
    settle(rt);
    assert!(rt.find(&format!("recent-{id}")).is_some());
}
fn context_of(rt:&mut Runtime<State>,id:&str){
    let (x,y)=rt.find(&format!("recent-{id}")).expect("conversation row");
    rt.secondary_down(x,y);
    rt.secondary_up(x,y);
    settle(rt);
    assert!(rt.find("row-menu").is_some());
}

#[test]
fn job241_c2_task8_delete_then_restore_through_the_same_window(){
    let (_dirs,store,_hook,mut rt)=task_window();
    rt.frame(0.0);
    let id="m_job241_restore";
    ledger_one(&store,id,"Check the sample receipt");
    locust_core::people::record_owner(&store,id,"tm_codec").unwrap();
    list_conversation(&mut rt,id);
    let path=store.ledger_dir().unwrap().join(format!("{id}.jsonl"));
    let original=std::fs::read(&path).unwrap();
    context_of(&mut rt,id);
    click(&mut rt,"row-menu-item-delete");
    assert!(path.exists(),"first Delete asks only");
    rt.frame(1.0);
    click(&mut rt,"row-menu-item-delete");
    crate::sidebar::wait_for_delete_test(&mut rt);
    pump(&mut rt,"deleted conversation is absent",|s|!s.recent.iter().any(|r|r.id==id));
    settle(&mut rt);
    assert!(!path.exists()&&path.parent().unwrap().join(format!(".trash/{id}.jsonl")).exists());
    assert!(rt.find(&format!("recent-{id}")).is_none());
    chord(&mut rt,'3');
    click(&mut rt,"settings-nav-privacy");
    pump(&mut rt,"the trash read",|s|s.settings_panel.privacy.trash.held.is_some());
    settle(&mut rt);
    let held=drawn_words(&rt,"trash-section");
    assert!(held.contains("1 deleted conversation, kept until you empty this.")&&held.contains("Check the sample receipt"),"{held}");
    // Electron's ordinary Put back button is keyboard reachable.
    tab_to(&mut rt,&format!("trash-restore-{id}"));
    key(&mut rt,Key::Enter);
    pump(&mut rt,"restored receipt lands",|s|s.settings_panel.privacy.trash.message.as_deref()==Some("Put back."));
    assert_eq!(std::fs::read(&path).unwrap(),original);
    assert!(!path.parent().unwrap().join(format!(".trash/{id}.jsonl")).exists());
    assert_eq!(locust_core::people::owner_of(&store,id).as_deref(),Some("tm_codec"));
    assert_eq!(drawn_words(&rt,"trash-message"),"Put back.");
    pump(&mut rt,"restored conversation on list",|s|s.recent.iter().any(|r|r.id==id));
    click(&mut rt,&format!("recent-{id}"));
    pump(&mut rt,"restored conversation opens",|s|s.ledger.as_ref().is_some_and(|p|!p.loading&&p.snapshot.tip==id));
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Check the sample receipt")));
}

#[test]
fn job241_c2_task9_create_edit_remove_through_the_team_card(){
    let (_dirs,store,_hook,mut rt)=task_window();
    rt.frame(0.0);
    click(&mut rt,"sidebar-add-button");
    click(&mut rt,"row-menu-item-new-teammate");
    assert!(focused(&rt,"person-field-0"),"the real create form puts the keyboard in Name");
    rt.paste("Juniper");
    settle(&mut rt);
    click(&mut rt,"team-save");
    pump(&mut rt,"new teammate saved",|s|s.teammates.iter().any(|t|t.name=="Juniper")&&!s.people_panel.form_open);
    let team=people::team(&store).unwrap();
    let id=team["teammates"].as_array().unwrap().iter().find(|p|p["name"]=="Juniper").unwrap()["teammateId"].as_str().unwrap().to_owned();
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Juniper")));
    click_into_view(&mut rt,&format!("team-edit-{id}"));
    assert!(focused(&rt,"person-field-0"));
    fill_field(&mut rt,"person-field-0","Juniper edited");
    click(&mut rt,"team-save");
    pump(&mut rt,"teammate edited",|s|s.teammates.iter().any(|t|t.id==id&&t.name=="Juniper edited")&&!s.people_panel.form_open);
    assert!(people::team(&store).unwrap()["teammates"].as_array().unwrap().iter().any(|p|p["teammateId"]==id&&p["name"]=="Juniper edited"));
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Juniper edited")));
    rt.update(|s,_|crate::people_panel::set_roster_press_clock_test(s,0));
    click_into_view(&mut rt,&format!("team-remove-{id}"));
    assert_eq!(drawn_words(&rt,&format!("team-remove-yes-{id}")),"Remove Juniper edited?");
    assert_eq!(people::team(&store).unwrap()["teammates"].as_array().unwrap().len(),2);
    rt.update(|s,_|crate::people_panel::set_roster_press_clock_test(s,500));
    click(&mut rt,&format!("team-remove-{id}"));
    pump(&mut rt,"teammate removed",|s|!s.teammates.iter().any(|t|t.id==id));
    assert_eq!(people::team(&store).unwrap()["teammates"].as_array().unwrap().len(),1);
    assert!(rt.find(&format!("team-edit-{id}")).is_none());
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Codec")));
}

#[test]
fn job241_c2_task13_remember_find_remove_and_restore_by_real_controls(){
    let (_dirs,store,_hook,mut rt)=task_window();
    rt.frame(0.0);
    chord(&mut rt,'5');
    pump(&mut rt,"memory profile read",|s|s.people_panel.memories["memories"].is_array());
    settle(&mut rt);
    assert!(rt.find("memory-title").is_some());
    fill_field(&mut rt,"memory-text","Build the sample with make.");
    // Choose Everywhere so it remains visible after another page is opened.
    click_into_view(&mut rt,"memory-scope-global");
    click_into_view(&mut rt,"memory-remember");
    let data=people::memories(&store).unwrap();
    let saved=data["memories"].as_array().unwrap();
    assert_eq!(saved.len(),1);
    assert_eq!(saved[0]["text"],"Build the sample with make.");
    assert_eq!(saved[0]["scope"],"global");
    let id=saved[0]["memoryId"].as_str().unwrap().to_owned();
    pump(&mut rt,"saved memory lands",|s|s.people_panel.memories["memories"].as_array().is_some_and(|a|a.iter().any(|m|m["memoryId"]==id)));
    chord(&mut rt,'2');
    assert!(rt.find("memory-title").is_none());
    chord(&mut rt,'5');
    pump(&mut rt,"kept memory read again",|s|s.people_panel.memories["memories"].as_array().is_some_and(|a|a.iter().any(|m|m["memoryId"]==id)));
    settle(&mut rt);
    assert_eq!(drawn_words(&rt,&format!("memory-words-{id}")),"Build the sample with make.");
    tab_to(&mut rt,&format!("memory-remove-{id}"));
    // Ordinary native buttons activate with Space; Electron's HTML button
    // also supports it. This does not invent a per-screen Return binding.
    key(&mut rt,Key::Text(" ".into()));
    let removed=people::memories(&store).unwrap();
    assert!(removed["memories"].as_array().unwrap().is_empty());
    assert_eq!(removed["forgotten"][0]["memory"]["memoryId"],id);
    pump(&mut rt,"forgotten memory lands",|s|s.people_panel.memories["forgotten"].as_array().is_some_and(|a|!a.is_empty()));
    settle(&mut rt);
    assert!(rt.find(&format!("memory-forgotten-{id}")).is_some());
    assert!(rt.find(&format!("memory-words-{id}")).is_none());
    click_into_view(&mut rt,&format!("memory-restore-{id}"));
    assert_eq!(people::memories(&store).unwrap()["memories"][0]["memoryId"],id);
    assert!(people::memories(&store).unwrap()["forgotten"].as_array().unwrap().is_empty());
}

#[test]
fn job241_c2_task14_group_made_and_emptied_without_deleting_its_conversation(){
    let (_dirs,store,_hook,mut rt)=task_window();
    rt.frame(0.0);
    let id="m_job241_project";
    ledger_one(&store,id,"A sample project discussion");
    list_conversation(&mut rt,id);
    context_of(&mut rt,id);
    click(&mut rt,"row-menu-item-move-to-project");
    click(&mut rt,"row-menu-sub-item-new-project");
    assert!(focused(&rt,"rename-draft"));
    rt.paste("Sample release");
    key(&mut rt,Key::Enter);
    let org=crate::org::load_org(&store);
    let group=org.groups.iter().find(|g|g.name=="Sample release").unwrap().group_id.clone();
    assert_eq!(org.members[id].group_id,group);
    assert_eq!(drawn_words(&rt,&format!("group-name-{group}")),"Sample release");
    assert!(rt.find("rename-draft").is_none());
    context_of(&mut rt,id);
    click(&mut rt,"row-menu-item-move-to-project");
    click(&mut rt,"row-menu-sub-item-ungrouped");
    let org=crate::org::load_org(&store);
    assert!(!org.members.contains_key(id));
    assert!(org.groups.iter().any(|g|g.group_id==group));
    assert!(store.ledger_dir().unwrap().join(format!("{id}.jsonl")).exists());
    assert!(rt.find(&format!("recent-{id}")).is_some());
}

#[test]
fn job241_c2_task10_write_run_and_read_one_routine_in_its_own_shelf(){
    let (_dirs,store,hook,mut rt)=task_window();
    drop(hook);
    let _fake=native::hooks::install(store.clone(),fake("m1-app-server.py","cards-routine"));
    rt.state.routines.cadence=crate::routines_panel::Cadence{tick:Duration::ZERO,watch:Duration::ZERO,ended:Duration::ZERO};
    rt.frame(0.0);
    click(&mut rt,"sidebar-place-routines");
    settle(&mut rt);
    assert_eq!(drawn_words(&rt,"routines-heading"),"Routines");
    click(&mut rt,"routine-new");
    fill_field(&mut rt,"routine-editor-name","Sample daily check");
    fill_field(&mut rt,"routine-step-0","Summarize the sample");
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some("routine-save")&&e.focusable));
    click(&mut rt,"routine-save");
    pump(&mut rt,"routine write landed",|s|s.routines.file["routines"].as_array().is_some_and(|a|a.iter().any(|r|r["name"]=="Sample daily check")));
    let all=locust_core::routines::list(&store).unwrap();
    let saved=all["routines"].as_array().unwrap();
    assert_eq!(saved.len(),1);
    assert_eq!(saved[0]["steps"],json!(["Summarize the sample"]));
    assert_eq!(saved[0]["teammateId"],"tm_codec");
    let id=saved[0]["routineId"].as_str().unwrap().to_owned();
    settle(&mut rt);
    assert_eq!(drawn_words(&rt,&format!("routine-title-{id}")),"Sample daily check");
    assert!(drawn_words(&rt,&format!("routine-chain-{id}")).contains("not run yet"));
    click(&mut rt,&format!("routine-run-{id}"));
    pump(&mut rt,"the real routine's one run ended",|s|
        s.routines.file["routines"].as_array().is_some_and(|a|a.iter().any(|r|r["routineId"]==id&&r["runs"]==1)));
    settle(&mut rt);
    assert_eq!(routine_now(&store,&id)["runs"],1);
    assert!(drawn_words(&rt,&format!("routine-chain-{id}")).contains("run 1 time"));
    let turns=routine_turns(&store);
    assert_eq!(turns.len(),1);
    assert!(turns[0].to_string().contains("Summarize the sample"));
}

#[test]
fn job241_c2_task12_two_room_answers_then_a_third_teammate_asked_to_judge(){
    let (dirs,store,hook,mut rt)=task_window_team(true);
    drop(hook);
    let _fake=native::hooks::install(store.clone(),fake("m1-app-server.py","room-answers"));
    rt.frame(0.0);
    click(&mut rt,"sidebar-add-button");
    click(&mut rt,"row-menu-item-new-room");
    fill_field(&mut rt,"room-create-name","Sample review");
    for id in ["tm_codec","tm_pip","tm_arbiter"]{click(&mut rt,&format!("room-create-pick-{id}"));}
    click(&mut rt,"room-create-submit");
    pump(&mut rt,"created room with three actual members",|s|matches!(&s.rooms.active,crate::room_screen::RoomView::Room(_))&&locust_core::room_store::list(&store).is_ok_and(|r|r.len()==1));
    let room=locust_core::room_store::list(&store).unwrap().remove(0);
    assert_eq!(room.name,"Sample review");
    assert_eq!(room.teammate_ids.len(),3);
    for id in ["tm_codec","tm_pip"]{assert!(room.teammate_ids.contains(&id.to_owned()));}
    assert!(room.teammate_ids.contains(&"tm_arbiter".to_owned()));
    click(&mut rt,"room-composer");
    rt.paste("@Cod");
    settle(&mut rt);
    click(&mut rt,"room-mention-choice-tm_codec");
    assert!(focused(&rt,"room-composer"));
    rt.paste("@Pip");
    settle(&mut rt);
    click(&mut rt,"room-mention-choice-tm_pip");
    assert!(focused(&rt,"room-composer"));
    rt.paste("Give your sample answer.");
    settle(&mut rt);
    click(&mut rt,"room-send");
    pump(&mut rt,"two named members answer",|s|
        locust_core::room_store::list(&store).is_ok_and(|r|r[0].posts.first().is_some_and(|p|p.missions.len()==2&&p.queued.is_empty())) &&
        s.rooms.transcripts.values().filter(|t|t.phase=="completed"&&!t.answer_text.is_empty()).count()==2);
    settle(&mut rt);
    for words in ["Codec room answer.","Pip room answer."]{
        assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t.contains(words))));
    }
    let first=locust_core::room_store::list(&store).unwrap();
    assert!(!first[0].posts[0].missions.contains_key("tm_arbiter"));
    click(&mut rt,"room-composer");
    rt.paste("@Arb");
    settle(&mut rt);
    // Electron's mention picker supports Return; keep the real composer focused.
    key(&mut rt,Key::Enter);
    assert!(focused(&rt,"room-composer"));
    rt.paste("Judge the two answers already in this room.");
    settle(&mut rt);
    key(&mut rt,Key::Enter);
    pump(&mut rt,"the judging teammate answered once",|s|
        locust_core::room_store::list(&store).is_ok_and(|r|r[0].posts.get(1).is_some_and(|p|p.missions.len()==1&&p.missions.contains_key("tm_arbiter")&&p.queued.is_empty())) &&
        s.rooms.transcripts.values().filter(|t|t.phase=="completed"&&!t.answer_text.is_empty()).count()==3);
    settle(&mut rt);
    let logs=std::fs::read_to_string(dirs.0.join("room-prompts.jsonl")).unwrap();
    assert_eq!(logs.lines().count(),3);
    let judge=logs.lines().map(|l|serde_json::from_str::<String>(l).unwrap()).find(|l|l.contains("You are Arbiter, answering")).expect("only the addressed third teammate was asked");
    assert!(judge.contains("Judge the two answers already in this room."));
    assert!(judge.contains("Codec room answer.")&&judge.contains("Pip room answer."),"{judge}");
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t=="Room answer.")));
}

#[path = "job242_b2.rs"]
mod job242_b2;
