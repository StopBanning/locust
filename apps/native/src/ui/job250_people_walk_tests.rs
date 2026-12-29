//! Real Memory and Team control walks, using only a local synthetic profile.
use super::*;

const BEFORE:&str="Sample releases use numbered notes.";
const AFTER:&str="Sample releases use dated notes.";

fn in_child(name:&str)->bool{
    const CHILD:&str="LOCUST_TEST_JOB250_PEOPLE_CHILD";
    if std::env::var(CHILD).as_deref()==Ok(name){return false;}
    let exact=format!("{}::{name}",module_path!());
    let exact=exact.split_once("::").map_or(exact.as_str(),|(_,r)|r);
    let root=std::env::temp_dir().join(format!("locust-job250-people-{}-{}",
        std::process::id(),TEMP_ID.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
    let _cleanup=Dirs(root.clone());
    let output=std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact",exact,"--nocapture"])
        .env(CHILD,name).env("LOCUST_TEST_JOB250_PEOPLE_PROFILE",&root)
        .env("LOCUST_NATIVE_DATA",root.join("native")).env("LOCUST_ELECTRON_DATA",root.join("electron"))
        .output().unwrap();
    assert!(output.status.success()&&String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{}\n{}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));
    true
}
#[inline(never)]
fn setup()->(Dirs,Store,native::hooks::Guard){
    let root=PathBuf::from(std::env::var_os("LOCUST_TEST_JOB250_PEOPLE_PROFILE").unwrap());
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    std::fs::create_dir_all(root.join("work")).unwrap();
    let store=Store::new(root.join("native"),root.join("electron")).unwrap();
    store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[{
        "teammateId":"tm_codec","name":"Codec","hue":"lime","role":"Code & Migrations",
        "createdAt":"2026-01-02T00:00:00Z","route":{"runtime":"codex","model":"synthetic-model","mode":"ask"},
        "folder":root.join("work").to_string_lossy(),
        "avatar":{"bot":{"shape":"circle","face":"eyes","screen":false}}
    }],"missionOwners":{},"settings":{"memoryMode":"ask"}})).unwrap();
    native::set_open_folder(&store,&root.join("work")).unwrap();
    locust_core::workspace_settings::write_settings(&store,&json!({"memoryMode":"ask"})).unwrap();
    let hook=native::hooks::install(store.clone(),fake("m1-app-server.py","cards-job250-memory"));
    (Dirs(root),store,hook)
}
#[inline(never)]
fn initial(root:&Path,store:&Store,compact:bool)->State{
    let mut s=State::default();
    s.engine=Some(Kind::Native);s.data=Some(store.clone());s.browser.initialized=true;
    s.layout_pref=if compact{"compact".into()}else{"wide".into()};
    s.home.folder_path=Some(root.join("work").to_string_lossy().into_owned());
    apply_team(&mut s,native::parse_roster(&people::team(store).unwrap().to_string()).unwrap());
    crate::pages::show(&mut s,crate::pages::Page::Conversation);
    s
}
#[inline(never)]
fn mounted(root:&Path,store:&Store,compact:bool)->Box<Runtime<State>>{
    let mut rt=Box::new(Runtime::new(initial(root,store,compact),view,(1400.,1250.),Env::new(true,1.0)));
    rt.on_key=Some(crate::on_key);rt.set_tab_visits_controls(true);rt.set_system_reduced_motion(true);
    rt.frame(0.0);rt
}
fn focused(rt:&Runtime<State>,key:&str)->bool{
    rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.key.as_deref()==Some(key))
}
fn key(rt:&mut Runtime<State>,key:Key){rt.key(key.into());rt.frame(0.016);}
fn tab_to(rt:&mut Runtime<State>,target:&str){
    for _ in 0..160 {
        if focused(rt,target){return;}
        key(rt,Key::Tab);
    }
    panic!("Tab could not reach {target}; last {:?}",
        rt.elements().iter().find(|e|!e.exiting&&e.focused).map(|e|e.path.clone()));
}
fn press(rt:&mut Runtime<State>,target:&str,keyboard:bool){
    if keyboard {
        tab_to(rt,target);assert!(focused(rt,target));
        key(rt,Key::Text(" ".into()));settle(rt);
    }else{click_into_view(rt,target);}
}
fn fill(rt:&mut Runtime<State>,target:&str,words:&str,keyboard:bool){
    if keyboard{tab_to(rt,target)}else{click_into_view(rt,target)}
    assert!(focused(rt,target),"real input {target} holds focus");
    rt.key(KeyEvent{key:Key::Command('a'),mods:rune::Mods{cmd:true,..Default::default()}});
    rt.paste(words);rt.frame(0.016);
    assert!(focused(rt,target));
}
fn seen(rt:&Runtime<State>,words:&str){
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t.contains(words))),
        "not drawn: {words}");
}
fn memory_page(rt:&mut Runtime<State>,keyboard:bool){
    if keyboard{
        rt.key(KeyEvent{key:Key::Command('5'),mods:rune::Mods{cmd:true,logo:true,..Default::default()}});
        settle(rt);
    }else{
        click(rt,"sidebar-footer-settings");
        click(rt,"settings-nav-memory");
        click_into_view(rt,"open-memory-from-settings");
    }
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Team)&&rt.state.people_panel.memory_tab);
    // An earlier read of the page is an array too, an empty one: wait for the read that has the memory.
    pump(rt,"the memory is on its page",|s|s.people_panel.memories["memories"].as_array().is_some_and(|rows|rows.len()==1));
    settle(rt);
}
fn memory_row(store:&Store)->Value{
    let file=people::memories(store).unwrap();
    let rows=file["memories"].as_array().unwrap();
    assert_eq!(rows.len(),1);
    rows[0].clone()
}
fn memory_walk(keyboard:bool){
    let (dirs,store,_hook)=setup();
    let mut rt=mounted(&dirs.0,&store,keyboard);
    // Actual Send to the stand-in, whose own protocol reply proposes one memory.
    fill(&mut rt,"composer","Synthetic memory suggestion",keyboard);
    key(&mut rt,Key::Enter);
    pump_saying(&mut rt,"real memory proposal from finished turn",|s|
        s.flight.is_none()&&people::memories(&store).is_ok_and(|v|v["memories"].as_array().is_some_and(|r|r.len()==1)),
        |_|records(&store.ledger_dir().unwrap()));
    let proposed=memory_row(&store);
    let id=proposed["memoryId"].as_str().unwrap().to_owned();
    assert_eq!(proposed["text"],BEFORE);
    assert_eq!(proposed["status"],"proposed");
    assert_eq!(proposed["by"]["teammateId"],"tm_codec");
    assert!(proposed["missionId"].is_string());
    settle(&mut rt);
    // MemoryScreen.tsx:298–304, :389–401. Keep the actual proposal.
    memory_page(&mut rt,keyboard);
    seen(&rt,"Waiting for you");seen(&rt,BEFORE);
    press(&mut rt,&format!("memory-keep-{id}"),keyboard);
    let kept=memory_row(&store);
    assert_eq!(kept["memoryId"],id);assert_eq!(kept["status"],"kept");assert_eq!(kept["text"],BEFORE);
    pump(&mut rt,"kept memory read back",|s|s.people_panel.memories["memories"][0]["status"]=="kept");
    settle(&mut rt);assert!(rt.find(&format!("memory-keep-{id}")).is_none());seen(&rt,BEFORE);
    // :193–205 and :308–322: the Edit button changes the memory's words.
    press(&mut rt,&format!("memory-edit-button-{id}"),keyboard);
    fill(&mut rt,&format!("memory-edit-{id}"),AFTER,keyboard);
    if keyboard{key(&mut rt,Key::Enter)}else{press(&mut rt,&format!("memory-save-{id}"),false)}
    let edited=memory_row(&store);
    assert_eq!(edited["memoryId"],id);assert_eq!(edited["text"],AFTER);
    pump(&mut rt,"edited memory read back",|s|s.people_panel.memories["memories"][0]["text"]==AFTER);
    settle(&mut rt);seen(&rt,AFTER);assert!(rt.find(&format!("memory-edit-{id}")).is_none());
    // :320–322, :481–499: remove a kept memory, then bring that same one back.
    press(&mut rt,&format!("memory-remove-{id}"),keyboard);
    let forgotten=people::memories(&store).unwrap();
    assert!(forgotten["memories"].as_array().unwrap().is_empty());
    assert_eq!(forgotten["forgotten"][0]["memory"]["memoryId"],id);
    assert_eq!(forgotten["forgotten"][0]["memory"]["text"],AFTER);
    pump(&mut rt,"held memory shown",|s|s.people_panel.memories["forgotten"].as_array().is_some_and(|r|r.len()==1));
    settle(&mut rt);seen(&rt,"Recently forgotten");seen(&rt,"Kept for 7 days, then gone for good.");
    press(&mut rt,&format!("memory-restore-{id}"),keyboard);
    let restored=memory_row(&store);
    assert_eq!(restored["memoryId"],id);assert_eq!(restored["text"],AFTER);assert_eq!(restored["status"],"kept");
    assert!(people::memories(&store).unwrap()["forgotten"].as_array().unwrap().is_empty());
    pump(&mut rt,"restored memory shown",|s|s.people_panel.memories["memories"][0]["memoryId"]==id);
    settle(&mut rt);seen(&rt,AFTER);assert!(rt.find(&format!("memory-restore-{id}")).is_none());
    drop(rt);
    let mut another=mounted(&dirs.0,&store,keyboard);
    memory_page(&mut another,keyboard);
    seen(&another,AFTER);
    assert!(another.find(&format!("memory-edit-button-{id}")).is_some());
    assert_eq!(memory_row(&store),restored);
}
#[test]fn job250_memory_suggest_keep_edit_forget_restore_pointer(){if !in_child("job250_memory_suggest_keep_edit_forget_restore_pointer"){memory_walk(false);}}
#[test]fn job250_memory_suggest_keep_edit_forget_restore_keyboard(){if !in_child("job250_memory_suggest_keep_edit_forget_restore_keyboard"){memory_walk(true);}}

const MADE:&str="Sample Finch";
const EDITED:&str="Sample Finch revised";
fn synthetic_catalog(s:&mut State,id:String){
    s.models.insert(id,vec![engine::Models{teammate:None,runtime:"codex".into(),model:None,effort:None,
        models:vec![
            engine::Model{id:"synthetic-model".into(),name:"Synthetic".into(),efforts:vec!["low".into(),"medium".into(),"high".into()]},
            engine::Model{id:"synthetic-model-beta".into(),name:"Synthetic Beta".into(),efforts:vec!["low".into(),"medium".into(),"high".into()]}
        ]}]);
}
struct RestoreCatalog(Option<fn(&mut State,String)>);
impl Drop for RestoreCatalog{fn drop(&mut self){crate::MODEL_REQUEST.with(|r|r.set(self.0));}}
fn team_page(rt:&mut Runtime<State>,keyboard:bool,count:usize){
    press(rt,if keyboard{"rail-place-teammates-memory"}else{"sidebar-faces-team"},keyboard);
    pump(rt,"real Team read",|s|s.people_panel.team["teammates"].as_array().is_some_and(|r|r.len()==count));
    settle(rt);
    assert!(rt.find("team-heading").is_some());seen(rt,"Team");
}
fn teammate_named(store:&Store,name:&str)->Value{
    people::team(store).unwrap()["teammates"].as_array().unwrap().iter()
        .find(|r|r["name"]==name).unwrap_or_else(||panic!("{name} not saved")).clone()
}
fn model(rt:&mut Runtime<State>,id:&str,high:bool,keyboard:bool){
    press(rt,"team-model-change",keyboard);
    assert!(rt.find("model-search").is_some());
    assert!(focused(rt,"model-search"));
    press(rt,&format!("model-codex-{id}"),keyboard);
    assert!(rt.find("effort-scale").is_some());
    if keyboard{
        tab_to(rt,"effort-scale");
        key(rt,if high{Key::End}else{Key::Home});
        settle(rt);
    }else{
        // The same actual stop has a different drawn key after it is
        // filled (effort_slider.rs:145–151); the parent track handles
        // the pointer. Read the painted endpoint, not a guessed key.
        let stop=if high{2}else{0};
        let mark=[format!("effort-notch-{stop}"),format!("effort-notch-passed-{stop}")]
            .into_iter().find(|k|rt.find(k).is_some()).expect("drawn effort stop");
        let (x,y)=rt.find(&mark).unwrap();
        let scale=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some("effort-scale")).unwrap().path;
        let hit=rt.element_at(x,y).expect("drawn effort track");
        assert!(hit.path()==scale || hit.path().starts_with(&(scale.clone()+"/")));
        rt.pointer_down(x,y);rt.pointer_up(x,y);settle(rt);
    }
    seen(rt,if high{"High"}else{"Low"});
}
fn check_mate(row:&Value,name:&str,model:&str,effort:&str,hue:&str,shape:&str,face:&str,budget:f64){
    assert_eq!(row["name"],name);
    assert_eq!(row["route"]["runtime"],"codex");
    assert_eq!(row["route"]["model"],model);
    assert_eq!(row["route"]["effort"],effort);
    assert_eq!(row["hue"],hue);
    assert_eq!(row["avatar"]["bot"]["shape"],shape);
    assert_eq!(row["avatar"]["bot"]["face"],face);
    assert_eq!(row["monthlyLimitUsd"],json!(budget));
}
fn teammate_walk(keyboard:bool){
    let (dirs,store,_hook)=setup();
    let _catalog=RestoreCatalog(crate::MODEL_REQUEST.with(|r|r.replace(Some(synthetic_catalog))));
    let mut rt=mounted(&dirs.0,&store,keyboard);
    team_page(&mut rt,keyboard,1);
    // Screens.tsx:900–905, NewTeammateDialog.tsx:497–559, 576–622, 635–664, 952–981, 1105–1115.
    press(&mut rt,"team-new",keyboard);
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    settle(&mut rt);
    seen(&rt,"New teammate");assert!(focused(&rt,"person-field-0"));
    fill(&mut rt,"person-field-0",MADE,keyboard);
    press(&mut rt,"team-look-shape-ghost",keyboard);
    press(&mut rt,"team-look-face-mouth",keyboard);
    press(&mut rt,"team-hue-rose",keyboard);
    assert_eq!(crate::look_picker::tests::checked_in(&rt,"team-look-face"),["Mouth"]);
    model(&mut rt,"synthetic-model-beta",true,keyboard);
    // Invalid limit is refused in the actual form, then corrected.
    fill(&mut rt,"team-monthly-limit","bad",keyboard);
    seen(&rt,"Enter an amount like 5 or 12.50, or leave it empty for no limit.");
    assert!(rt.accessibility_tree().nodes.iter().any(|(_,e)|e.author_id()==Some("team-save")&&e.is_disabled()));
    if !keyboard {click_into_view(&mut rt,"team-save");assert!(rt.find("team-form").is_some());}
    assert_eq!(people::team(&store).unwrap()["teammates"].as_array().unwrap().len(),1);
    fill(&mut rt,"team-monthly-limit","12.50",keyboard);
    press(&mut rt,"team-save",keyboard);
    crate::people_panel::wait_form_write_test(&mut rt);
    let created=teammate_named(&store,MADE);
    check_mate(&created,MADE,"synthetic-model-beta","high","rose","ghost","mouth",12.5);
    let id=created["teammateId"].as_str().unwrap().to_owned();
    assert!(!rt.state.people_panel.form_open,"Create refused: {}",rt.state.people_panel.error);
    pump(&mut rt,"newly created teammate",|s|s.people_panel.team["teammates"].as_array().is_some_and(|r|r.len()==2));
    settle(&mut rt);seen(&rt,MADE);assert!(rt.find(&format!("team-card-{id}")).is_some());
    // A separate fresh window must load the saved look, route, effort and limit.
    drop(rt);
    let mut rt=mounted(&dirs.0,&store,keyboard);
    team_page(&mut rt,keyboard,2);
    press(&mut rt,&format!("team-edit-{id}"),keyboard);
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    settle(&mut rt);
    seen(&rt,"Edit teammate");assert!(focused(&rt,"person-field-0"));
    assert_eq!(rt.state.people_panel.fields[0].text,MADE);
    assert_eq!(rt.state.people_panel.limit.text,"12.50");
    seen(&rt,"Synthetic Beta");seen(&rt,"High");
    assert_eq!(crate::look_picker::tests::checked_in(&rt,"team-look-face"),["Mouth"]);
    fill(&mut rt,"person-field-0",EDITED,keyboard);
    press(&mut rt,"team-look-face-eyes",keyboard);
    press(&mut rt,"team-hue-blue",keyboard);
    model(&mut rt,"synthetic-model",false,keyboard);
    fill(&mut rt,"team-monthly-limit","4.25",keyboard);
    press(&mut rt,"team-save",keyboard);
    crate::people_panel::wait_form_write_test(&mut rt);
    let edited=teammate_named(&store,EDITED);
    assert_eq!(edited["teammateId"],id);
    check_mate(&edited,EDITED,"synthetic-model","low","blue","ghost","eyes",4.25);
    pump(&mut rt,"saved teammate edit",|s|s.people_panel.team["teammates"].as_array().is_some_and(|r|r.iter().any(|m|m["name"]==EDITED)));
    settle(&mut rt);seen(&rt,EDITED);
    // Screens.tsx:744–760: removal first arms, then confirms on the same control.
    // Move the existing input clock, not a worker flag or a wall-clock sleep.
    rt.update(|s,_|crate::people_panel::set_roster_press_clock_test(s,0));
    press(&mut rt,&format!("team-remove-{id}"),keyboard);
    seen(&rt,&format!("Remove {EDITED}?"));
    assert_eq!(teammate_named(&store,EDITED),edited);
    rt.update(|s,_|crate::people_panel::set_roster_press_clock_test(s,400));
    press(&mut rt,&format!("team-remove-{id}"),keyboard);
    pump(&mut rt,"confirmed removal",|s|s.people_panel.team["teammates"].as_array().is_some_and(|r|r.len()==1)
        &&people::team(&store).is_ok_and(|f|f["teammates"].as_array().is_some_and(|r|r.len()==1)));
    settle(&mut rt);assert!(rt.find(&format!("team-card-{id}")).is_none());
    assert_eq!(teammate_named(&store,"Codec")["teammateId"],"tm_codec");
    drop(rt);
    let mut another=mounted(&dirs.0,&store,keyboard);
    team_page(&mut another,keyboard,1);
    assert!(another.find(&format!("team-card-{id}")).is_none());
    assert!(another.find("team-card-tm_codec").is_some());
}
#[test]fn job250_teammate_create_edit_route_look_limit_remove_pointer(){if !in_child("job250_teammate_create_edit_route_look_limit_remove_pointer"){teammate_walk(false);}}
#[test]fn job250_teammate_create_edit_route_look_limit_remove_keyboard(){if !in_child("job250_teammate_create_edit_route_look_limit_remove_keyboard"){teammate_walk(true);}}

#[test]
fn a_teammate_whose_saved_agent_does_not_read_takes_an_edit() {
    if in_child("a_teammate_whose_saved_agent_does_not_read_takes_an_edit"){return;}
    let (dirs,store,_hook)=setup();
    let _catalog=RestoreCatalog(crate::MODEL_REQUEST.with(|r|r.replace(Some(synthetic_catalog))));
    let mut file=people::team(&store).unwrap();
    file["teammates"][0]["route"]=json!({"runtime":"an-agent-of-a-later-locust","model":"later"});
    store.save_json("teammates.json",&file).unwrap();
    let mut rt=mounted(&dirs.0,&store,false);
    team_page(&mut rt,false,1);
    press(&mut rt,"team-edit-tm_codec",false);
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    settle(&mut rt);
    seen(&rt,"Edit teammate");
    fill(&mut rt,"person-field-0","Codec renamed",false);
    press(&mut rt,"team-save",false);
    crate::people_panel::wait_form_write_test(&mut rt);
    assert!(!rt.state.people_panel.form_open,"Save refused: {}",rt.state.people_panel.error);
    let saved=teammate_named(&store,"Codec renamed");
    assert_eq!(saved["teammateId"],"tm_codec");
    assert_eq!(saved["route"]["runtime"],"an-agent-of-a-later-locust","an edit that picks no agent leaves the record's");
    pump(&mut rt,"the renamed teammate",|s|s.people_panel.team["teammates"][0]["name"]=="Codec renamed");
    settle(&mut rt);
    press(&mut rt,"team-edit-tm_codec",false);
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    settle(&mut rt);
    model(&mut rt,"synthetic-model-beta",true,false);
    press(&mut rt,"team-save",false);
    crate::people_panel::wait_form_write_test(&mut rt);
    assert_eq!(teammate_named(&store,"Codec renamed")["route"]["model"],"synthetic-model-beta");
}

// Electron NewTeammateDialog.tsx:967–969 formats a valid decimal at
// the end of a field visit, but never turns invalid typing into a value.
#[test]
fn job250_monthly_limit_formats_on_real_blur_only_when_numeric(){
    if in_child("job250_monthly_limit_formats_on_real_blur_only_when_numeric"){return;}
    let (dirs,store,_hook)=setup();
    let _catalog=RestoreCatalog(crate::MODEL_REQUEST.with(|r|r.replace(Some(synthetic_catalog))));
    let mut rt=mounted(&dirs.0,&store,false);
    team_page(&mut rt,false,1);
    press(&mut rt,"team-new",false);
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    settle(&mut rt);
    fill(&mut rt,"person-field-0",MADE,false);
    let shown=|rt:&Runtime<State>| {
        let tree=rt.accessibility_tree();
        let field=&tree.nodes.iter().find(|(_,n)|n.author_id()==Some("team-monthly-limit")).expect("mounted limit field").1;
        field.value().unwrap_or("").to_owned()
    };
    fill(&mut rt,"team-monthly-limit","12.5",false);
    assert_eq!(shown(&rt),"12.5","while typing the exact text is kept");
    key(&mut rt,Key::Tab);settle(&mut rt);
    assert!(!focused(&rt,"team-monthly-limit"),"Tab actually leaves the limit");
    assert_eq!(shown(&rt),"12.50","a numeric amount receives its decimal places when the focus leaves");
    // Already formatted text must not be replaced just because focus
    // moved: such a replacement discards the actual field's undo history.
    fill(&mut rt,"team-monthly-limit","4.25",false);
    key(&mut rt,Key::Tab);settle(&mut rt);
    assert_eq!(shown(&rt),"4.25");
    click_into_view(&mut rt,"team-monthly-limit");
    assert!(focused(&rt,"team-monthly-limit"));
    rt.key(KeyEvent{key:Key::Command('z'),mods:rune::Mods{cmd:true,..Default::default()}});
    settle(&mut rt);
    assert_eq!(shown(&rt),"12.50","leaving an unchanged spelling kept the field's own Undo");
    fill(&mut rt,"team-monthly-limit","bad",false);
    assert_eq!(shown(&rt),"bad");
    key(&mut rt,Key::Tab);settle(&mut rt);
    assert!(!focused(&rt,"team-monthly-limit"));
    assert_eq!(shown(&rt),"bad","invalid text stays available for correction");
    seen(&rt,"Enter an amount like 5 or 12.50, or leave it empty for no limit.");
    click_into_view(&mut rt,"team-monthly-limit");
    assert!(focused(&rt,"team-monthly-limit"));
    rt.key(KeyEvent{key:Key::Command('a'),mods:rune::Mods{cmd:true,..Default::default()}});
    key(&mut rt,Key::Backspace);
    assert_eq!(shown(&rt),"");
    // A blank number is absence of a cap, not zero.
    key(&mut rt,Key::Tab);settle(&mut rt);
    assert_eq!(shown(&rt),"");
    assert!(!focused(&rt,"team-monthly-limit"));
    assert_eq!(people::team(&store).unwrap()["teammates"].as_array().unwrap().len(),1,"no blur saved the unfinished form");
}

#[test]
fn job253_keeping_a_memory_does_not_discard_the_unsaved_about_you_note() {
    if in_child("job253_keeping_a_memory_does_not_discard_the_unsaved_about_you_note"){return;}
    let (dirs,store,_hook)=setup();
    let mut rt=mounted(&dirs.0,&store,false);
    fill(&mut rt,"composer","Synthetic memory suggestion",false);
    key(&mut rt,Key::Enter);
    pump_saying(&mut rt,"real memory proposal",|s|
        s.flight.is_none()&&people::memories(&store).is_ok_and(|v|v["memories"].as_array().is_some_and(|r|r.len()==1)),
        |_|records(&store.ledger_dir().unwrap()));
    let id=memory_row(&store)["memoryId"].as_str().unwrap().to_owned();
    memory_page(&mut rt,false);
    fill(&mut rt,"about-you","An unsaved sample note",false);
    press(&mut rt,&format!("memory-keep-{id}"),false);
    assert_eq!(memory_row(&store)["status"],"kept");
    assert_eq!(rt.state.people_panel.note.text,"An unsaved sample note",
        "keeping a memory must not clear another form's unsaved text");
}

#[test]
fn job256_f1008_person_edits_only_a_symbol_and_the_new_window_reads_it() {
    if in_child("job256_f1008_person_edits_only_a_symbol_and_the_new_window_reads_it") { return; }
    let (dirs, store, _hook) = setup();
    people::add_memory(&store, "Use C++", None, "global", "", json!({"name":"Codec"}), "kept").unwrap();
    let id = memory_row(&store)["memoryId"].as_str().unwrap().to_owned();
    let mut rt = mounted(&dirs.0, &store, false);
    memory_page(&mut rt, false);
    seen(&rt, "Use C++");
    press(&mut rt, &format!("memory-edit-button-{id}"), false);
    fill(&mut rt, &format!("memory-edit-{id}"), "Use C#", false);
    press(&mut rt, &format!("memory-save-{id}"), false);
    let edited = memory_row(&store);
    assert_eq!(edited["text"], "Use C#");
    assert_eq!(edited["previousText"], "Use C++");
    assert_eq!(edited["updatedBy"]["name"], "you");
    pump(&mut rt, "exact symbol edit is drawn", |s| s.people_panel.memories["memories"][0]["text"] == "Use C#");
    settle(&mut rt);
    seen(&rt, "Use C#");
    drop(rt);
    let mut another = mounted(&dirs.0, &store, false);
    memory_page(&mut another, false);
    seen(&another, "Use C#");
    assert_eq!(memory_row(&store), edited);
}
