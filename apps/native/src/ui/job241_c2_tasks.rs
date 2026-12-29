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
    pump(&mut rt,"the create form opens",|s|s.people_panel.form_open);
    settle(&mut rt);
    assert!(focused(&rt,"person-field-0"),"the real create form puts the keyboard in Name");
    rt.paste("Juniper");
    settle(&mut rt);
    click(&mut rt,"team-save");
    pump(&mut rt,"new teammate saved",|s|s.teammates.iter().any(|t|t.name=="Juniper")&&!s.people_panel.form_open);
    let team=people::team(&store).unwrap();
    let id=team["teammates"].as_array().unwrap().iter().find(|p|p["name"]=="Juniper").unwrap()["teammateId"].as_str().unwrap().to_owned();
    assert!(rt.elements().iter().any(|e|e.text.as_deref()==Some("Juniper")));
    click_into_view(&mut rt,&format!("team-edit-{id}"));
    pump(&mut rt,"the edit form opens",|s|s.people_panel.form_open);
    settle(&mut rt);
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

#[inline(never)]
fn job249_reopen_routines(store:&Store,root:&Path)->Box<Runtime<State>> {
    let mut rt=Box::new(Runtime::new(state_on(store,root),view,(1400.0,1000.0),Env::new(true,1.0)));
    rt.on_key=Some(crate::on_key);
    rt.frame(0.0);
    click(&mut rt,"sidebar-place-routines");
    settle(&mut rt);
    rt
}

fn job249_wait_routine(rt:&mut Runtime<State>,id:&str,want:impl Fn(&Value)->bool) {
    pump(rt,"the routine write and shelf read landed",|s|
        s.routines.file["routines"].as_array().is_some_and(|rows|
            rows.iter().any(|r|r["routineId"]==id&&want(r))));
    settle(rt);
}

fn job249_routine_el(rt:&Runtime<State>,key:&str)->rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref()==Some(key))
        .unwrap_or_else(||panic!("no routine control {key}"))
}

// RoutineDialog.tsx:562–608 chooses the seven start kinds; :610 onward edits
// their own value. Save is a write, not a start. Press each kind in a real
// editor, save it, read its disk row, and read that row again in a fresh window.
// The time-based ones remain paused after the first deliberately paused routine:
// this test exercises their settings, not unattended runs on the wall clock.
#[test]
fn job249_routines_all_seven_start_kinds_save_and_reopen() {
    let (dirs,store,hook,mut rt)=task_window();
    drop(hook);
    let _fake=native::hooks::install(store.clone(),fake("m1-app-server.py","cards-routine"));
    rt.frame(0.0);
    click(&mut rt,"sidebar-place-routines");
    click(&mut rt,"routine-new");
    fill_field(&mut rt,"routine-editor-name","Seven starts");
    fill_field(&mut rt,"routine-step-0","Read the sample.");
    click_into_view(&mut rt,"routine-schedule-kind-off");
    click(&mut rt,"routine-save");
    pump(&mut rt,"the new manual routine",|s|s.routines.file["routines"].as_array().is_some_and(|a|a.len()==1));
    settle(&mut rt);
    let first=locust_core::routines::list(&store).unwrap()["routines"][0].clone();
    let id=first["routineId"].as_str().unwrap().to_owned();
    assert!(first.get("schedule").is_none()||first["schedule"].is_null());
    assert_eq!(drawn_words(&rt,&format!("routine-when-{id}")),"no schedule");
    assert!(rt.find(&format!("routine-pause-{id}")).is_none());

    for (kind,word,param,expected,summary) in [
        ("every","Every few hours",Some("8"),json!({"kind":"every","hours":8}),"every 8 hours"),
        ("daily","Daily",Some("18:25"),json!({"kind":"daily","at":"18:25"}),"daily at 6:25 PM"),
        ("weekly","On set days",Some("17:40"),json!({"kind":"weekly","days":[1,2,3,4,5,6],"at":"17:40"}),"at 5:40 PM"),
        ("once","Once",Some("2099-01-15T09:30"),json!({"kind":"once","on":"2099-01-15T09:30"}),"at 9:30 AM"),
        ("files","On a new file",Some("incoming"),json!({"kind":"files","folder":"incoming"}),"when a new file arrives in incoming"),
        ("hook","When a link is called",None,json!({"kind":"hook"}),"when a link is called"),
        ("off","When I press Run",None,Value::Null,"no schedule"),
    ] {
        click(&mut rt,&format!("routine-edit-{id}"));
        let choice=format!("routine-schedule-kind-{kind}");
        let option=job249_routine_el(&rt,&choice);
        assert!(option.focusable);
        assert_eq!(option.label.as_deref(),Some(word));
        click_into_view(&mut rt,&choice);
        if let Some(val)=param {
            let field=format!("routine-schedule-value-{kind}");
            match kind {
                // RoutineDialog.tsx:610–620 uses a Select, not an hours textbox.
                "every" => {
                    click_into_view(&mut rt,&field);
                    click_into_view(&mut rt,&format!("routine-schedule-hours-{val}"));
                }
                // RoutineDialog.tsx:708–720 edits a local date and time.
                // Native's two named keyboard seats produce the same ISO value.
                "once" => {
                    let (date,time)=val.split_once('T').unwrap();
                    fill_field(&mut rt,&field,date);
                    fill_field(&mut rt,"routine-schedule-once-time",time);
                }
                _ => fill_field(&mut rt,&field,val),
            }
            // A second press on the selected radio must keep the parameter,
            // not restore its default (RoutineDialog.tsx:587–590).
            click_into_view(&mut rt,&choice);
        }
        if kind=="weekly" {
            click_into_view(&mut rt,"routine-schedule-day-6");
        }
        if kind=="hook" {
            assert!(rt.find("routine-hook-section").is_some());
        }
        click(&mut rt,"routine-save");
        job249_wait_routine(&mut rt,&id,|r|r["schedule"]==expected);
        let saved=routine_now(&store,&id);
        assert_eq!(saved["schedule"],expected,"{kind}");
        assert_eq!(saved["name"],"Seven starts");
        assert_eq!(saved["steps"],json!(["Read the sample."]));
        assert_eq!(saved["runs"],0,"changing a start kind is not Run");
        let shown=drawn_words(&rt,&format!("routine-when-{id}"));
        assert!(shown.contains(summary),"{kind}: {shown}");
        if kind=="every" {
            click(&mut rt,&format!("routine-pause-{id}"));
            job249_wait_routine(&mut rt,&id,|r|r["paused"]==true);
            assert_eq!(routine_now(&store,&id)["paused"],true);
        }
        // Reconstruct State, not the old shelf cache, then navigate normally.
        drop(rt);
        rt=job249_reopen_routines(&store,&dirs.0);
        job249_wait_routine(&mut rt,&id,|r|r["schedule"]==expected);
        assert!(drawn_words(&rt,&format!("routine-when-{id}")).contains(summary));
        assert_eq!(drawn_words(&rt,&format!("routine-title-{id}")),"Seven starts");
        if kind!="off" {
            assert_eq!(job249_routine_el(&rt,&format!("routine-pause-{id}")).label.as_deref(),Some("Resume Seven starts"));
        } else {
            assert!(rt.find(&format!("routine-pause-{id}")).is_none());
        }
    }
    assert!(routine_turns(&store).is_empty(),"saving a routine must start no turn");
}

// AutomationsScreen.tsx:376–408: Pause and Resume are named actions; Edit
// preserves the routine, and Remove needs its second deliberate press.
#[test]
fn job249_routines_pause_resume_edit_and_confirm_remove_survive_reopen() {
    let (dirs,store,hook,mut rt)=task_window();
    drop(hook);
    let _fake=native::hooks::install(store.clone(),fake("m1-app-server.py","cards-routine"));
    let id=seed_routine(&store,json!({
        "routineId":"rt_job249_lifecycle","name":"Daily sample","steps":["Read the sample."],
        "schedule":{"kind":"once","on":"2099-01-15T09:30"}
    }));
    rt.frame(0.0);
    click(&mut rt,"sidebar-place-routines");
    job249_wait_routine(&mut rt,&id,|_|true);
    let pause=format!("routine-pause-{id}");
    assert_eq!(job249_routine_el(&rt,&pause).label.as_deref(),Some("Pause Daily sample"));
    click(&mut rt,&pause);
    job249_wait_routine(&mut rt,&id,|r|r["paused"]==true);
    assert_eq!(routine_now(&store,&id)["paused"],true);
    drop(rt);
    rt=job249_reopen_routines(&store,&dirs.0);
    job249_wait_routine(&mut rt,&id,|r|r["paused"]==true);
    assert_eq!(job249_routine_el(&rt,&pause).label.as_deref(),Some("Resume Daily sample"));
    assert!(drawn_words(&rt,&format!("routine-when-{id}")).contains("paused"));
    assert!(job249_routine_el(&rt,&format!("routine-run-{id}")).focusable,"Pause never disables Run");
    click(&mut rt,&pause);
    job249_wait_routine(&mut rt,&id,|r|r.get("paused").is_none()&&r["resumedAt"].is_string());
    assert!(routine_now(&store,&id).get("paused").is_none());
    assert!(routine_now(&store,&id)["resumedAt"].is_string());
    assert_eq!(job249_routine_el(&rt,&pause).label.as_deref(),Some("Pause Daily sample"));
    click(&mut rt,&format!("routine-edit-{id}"));
    assert_eq!(drawn_words(&rt,"routine-editor-title"),"Edit routine");
    fill_field(&mut rt,"routine-editor-name","Edited sample");
    fill_field(&mut rt,"routine-step-0","Read the edited sample.");
    click(&mut rt,"routine-save");
    job249_wait_routine(&mut rt,&id,|r|r["name"]=="Edited sample");
    let saved=routine_now(&store,&id);
    assert_eq!(saved["steps"],json!(["Read the edited sample."]));
    assert_eq!(saved["schedule"],json!({"kind":"once","on":"2099-01-15T09:30"}));
    drop(rt);
    rt=job249_reopen_routines(&store,&dirs.0);
    job249_wait_routine(&mut rt,&id,|r|r["name"]=="Edited sample");
    assert_eq!(drawn_words(&rt,&format!("routine-title-{id}")),"Edited sample");
    let remove=format!("routine-remove-{id}");
    click(&mut rt,&remove);
    assert_eq!(job249_routine_el(&rt,&remove).label.as_deref(),Some("Remove for good?"));
    assert_eq!(routine_now(&store,&id)["name"],"Edited sample");
    // The armed question uses monotonic time; age the deliberate second press
    // exactly as the older mounted Remove witnesses do (no wall-clock sleep).
    rt.update(|s,_| {
        let (_,at)=s.routines.armed_remove.as_mut().expect("the first press armed Remove");
        *at=at.checked_sub(Duration::from_secs(1)).unwrap();
    });
    click(&mut rt,&remove);
    pump(&mut rt,"the deliberate Remove landed",|s|s.routines.file["routines"].as_array().is_some_and(|r|r.is_empty()));
    settle(&mut rt);
    assert!(locust_core::routines::progress::get(&store,&id).unwrap().is_none());
    assert!(rt.find(&format!("routine-title-{id}")).is_none());
    drop(rt);
    rt=job249_reopen_routines(&store,&dirs.0);
    pump(&mut rt,"the empty shelf from disk",|s|s.routines.file["routines"].as_array().is_some_and(|r|r.is_empty()));
    settle(&mut rt);
    assert!(rt.find("routines-empty").is_some());
    assert_eq!(drawn_words(&rt,"routines-meta"),"none saved");
    assert!(routine_turns(&store).is_empty());
}

// RoutineDialog.tsx:648–652: the last selected weekday stays on. It is
// still an ordinary focusable button, not a disabled control that cannot be
// reached. Save must not refuse an otherwise valid edit after this press.
#[test]
fn job249_routines_last_weekday_stays_chosen_and_saves() {
    let (_dirs,store,hook,mut rt)=task_window();
    drop(hook);
    let _fake=native::hooks::install(store.clone(),fake("m1-app-server.py","cards-routine"));
    let id=seed_routine(&store,json!({
        "routineId":"rt_job249_weekday","name":"One day","steps":["Read."],"paused":true,
        "schedule":{"kind":"weekly","days":[1],"at":"09:00"}
    }));
    rt.frame(0.0);
    click(&mut rt,"sidebar-place-routines");
    job249_wait_routine(&mut rt,&id,|_|true);
    click(&mut rt,&format!("routine-edit-{id}"));
    let key="routine-schedule-day-1";
    let chosen=job249_routine_el(&rt,key);
    assert!(chosen.focusable);
    assert_eq!(chosen.fill,crate::look::controls::Look::new(true).c("segment-thumb"));
    click_into_view(&mut rt,key);
    assert_eq!(job249_routine_el(&rt,key).fill,chosen.fill,"the last selected day must remain raised");
    fill_field(&mut rt,"routine-editor-name","Still one day");
    click(&mut rt,"routine-save");
    job249_wait_routine(&mut rt,&id,|r|r["name"]=="Still one day");
    let saved=routine_now(&store,&id);
    assert_eq!(saved["schedule"],json!({"kind":"weekly","days":[1],"at":"09:00"}));
    assert_eq!(saved["paused"],true);
}

// AutomationsScreen.tsx:350–362: Run now is the manual action on a
// missed row. Pause gates unattended runs, not the person's explicit Run.
#[test]
fn job249_routines_missed_run_now_starts_exactly_one_fake_turn() {
    let (dirs,store,hook,mut rt)=task_window();
    drop(hook);
    let _fake=native::hooks::install(store.clone(),fake("m1-app-server.py","cards-routine"));
    let id=seed_routine(&store,json!({
        "routineId":"rt_job249_run_now","name":"Missed sample","steps":["Read the missed sample."],
        "schedule":{"kind":"every","hours":4},"paused":true,
        "missedAt":"2026-11-02T00:00:00Z"
    }));
    rt.state.routines.cadence=crate::routines_panel::Cadence{tick:Duration::ZERO,watch:Duration::ZERO,ended:Duration::ZERO};
    rt.frame(0.0);
    click(&mut rt,"sidebar-place-routines");
    job249_wait_routine(&mut rt,&id,|r|r["missedAt"].is_string());
    let run=format!("routine-run-{id}");
    assert!(job249_routine_el(&rt,&run).focusable);
    assert_eq!(drawn_words(&rt,&run),"Run now");
    assert!(routine_turns(&store).is_empty());
    click(&mut rt,&run);
    job249_wait_routine(&mut rt,&id,|r|r["runs"]==1&&r.get("missedAt").is_none());
    let turns=routine_turns(&store);
    assert_eq!(turns.len(),1);
    assert!(turns[0].to_string().contains("Read the missed sample."));
    assert_eq!(routine_now(&store,&id)["runs"],1);
    assert_eq!(drawn_words(&rt,&run),"Run");
    drop(rt);
    rt=job249_reopen_routines(&store,&dirs.0);
    job249_wait_routine(&mut rt,&id,|r|r["runs"]==1&&r.get("missedAt").is_none());
    assert!(drawn_words(&rt,&format!("routine-chain-{id}")).contains("run 1 time"));
    assert_eq!(routine_turns(&store).len(),1);
}

// The desktop's name/when/Run/actions are on one row (AutomationsScreen.tsx:289–409).
// Our decided full "Remove for good?" label must not put the second real press
// outside the shelf at small logical width.
#[inline(never)]
fn job259_narrow_routine_window(store:&Store,root:&Path)->Box<Runtime<State>>{
    let mut s=state_on(store,root);
    s.layout_pref="auto".into();
    s.appearance=Some(false);
    let mut rt=Box::new(Runtime::new(s,view,(1120.0,720.0),Env::new(false,1.0)));
    rt.on_key=Some(crate::on_key);
    rt.frame(0.0);
    for _ in 0..4 {
        let before=rt.view_zoom();
        rt.key(rune::KeyEvent{key:Key::Command('='),mods:rune::Mods{cmd:true,ctrl:!cfg!(target_os="macos"),logo:cfg!(target_os="macos"),..Default::default()}});
        settle(&mut rt);
        assert!(rt.view_zoom()>before);
    }
    let key=if rt.find("sidebar-place-routines").is_some(){"sidebar-place-routines"}else{"rail-place-routines"};
    click(&mut rt,key);
    rt
}

#[test]
fn job259_armed_routine_remove_stays_inside_narrow_zoomed_shelf() {
    let (dirs,store,hook,old)=task_window();
    drop(old);
    drop(hook);
    let _fake=native::hooks::install(store.clone(),fake("m1-app-server.py","cards-routine"));
    let id=seed_routine(&store,json!({
        "routineId":"rt_job259_narrow_remove","name":"Edited sample","steps":["Read the sample."],
        "schedule":{"kind":"once","on":"2099-01-15T09:30"}
    }));
    let original=routine_now(&store,&id);
    let other=seed_routine(&store,json!({
        "routineId":"rt_job259_other","name":"Other sample","steps":["Read another sample."]
    }));
    let other_record=routine_now(&store,&other);
    store.save_json("routines.json",&json!({"schemaVersion":1,"routines":[original,other_record]})).unwrap();
    let mut rt=job259_narrow_routine_window(&store,&dirs.0);
    job249_wait_routine(&mut rt,&id,|_|true);
    job249_wait_routine(&mut rt,&other,|_|true);
    let remove=format!("routine-remove-{id}");
    assert_eq!(job249_routine_el(&rt,&remove).role,"button");
    let (x,y)=rt.find(&remove).expect("the actual Remove exists");
    assert!(rt.element_at(x,y).is_some_and(|hit|hit.path().split('/').any(|k|k==remove)));
    click(&mut rt,&remove);
    let armed=job249_routine_el(&rt,&remove);
    assert_eq!(armed.label.as_deref(),Some("Remove for good?"));
    assert_eq!(routine_now(&store,&id)["name"],"Edited sample");
    let shelf=job249_routine_el(&rt,"routines-scroll");
    assert!(armed.rect[0]>=shelf.rect[0]&&armed.rect[0]+armed.rect[2]<=shelf.rect[0]+shelf.rect[2]+0.5,
        "the whole confirmation must remain in the shelf: {:?} in {:?}",armed.rect,shelf.rect);
    assert!((armed.rect[2]-armed.visible[2]).abs()<0.5,"the confirmation is not clipped");
    let title=job249_routine_el(&rt,&format!("routine-title-{id}"));
    let schedule=job249_routine_el(&rt,&format!("routine-when-{id}"));
    assert!(title.visible[2]>0.0 && schedule.visible[2]>0.0,"the name and schedule still have their own seats");
    let layout=rt.layout_audit();
    let when=layout.iter().find(|e|e.path==schedule.path).expect("the mounted schedule's text layout");
    assert!(when.cuts_text,"a schedule that gives width back must cut its words, not paint over its neighbour");
    assert_eq!(schedule.help.as_deref(),schedule.text.as_deref(),"the uncut schedule remains available");
    let (x,y)=rt.find(&remove).expect("the armed control remains mounted");
    assert!(rt.element_at(x,y).is_some_and(|hit|hit.path().split('/').any(|k|k==remove)));
    // Same deliberate-second-press clock seam as the existing Remove walk.
    rt.update(|s,_|{
        let (_,at)=s.routines.armed_remove.as_mut().expect("first press arms");
        *at=at.checked_sub(Duration::from_secs(1)).unwrap();
    });
    click(&mut rt,&remove);
    pump(&mut rt,"the selected routine is removed",|s|s.routines.file["routines"].as_array().is_some_and(|rs|rs.len()==1&&rs[0]["routineId"]==other));
    assert_eq!(routine_now(&store,&other)["name"],"Other sample");
    let mut fresh=job259_narrow_routine_window(&store,&dirs.0);
    job249_wait_routine(&mut fresh,&other,|_|true);
    let rows=fresh.state.routines.file["routines"].as_array().unwrap();
    assert_eq!(rows.len(),1);
    assert_eq!(rows[0]["routineId"],other);
    assert!(fresh.find(&format!("routine-title-{id}")).is_none());
    assert!(fresh.find(&format!("routine-title-{other}")).is_some());
    assert!(routine_turns(&store).is_empty(),"no routine was started");
}
