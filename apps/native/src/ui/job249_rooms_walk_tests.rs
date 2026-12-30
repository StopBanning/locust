//! RoomScreen.tsx at 3f8b2e0b2: the actual mounted Rooms screen and
//! an isolated store with stand-in agent processes. No actual provider.
use super::*;
use locust_core::room_store::{self, PublicRoom};

const NAME:&str="Sample release review";
const RENAMED:&str="Sample release after review";
const FIRST:&str="Review the made-up release notes.";
const HAND:&str="Hand that sample review to Pip.";

#[inline(never)]
fn room_setup()->(Dirs,Store,native::hooks::Guard){
    let root=std::env::temp_dir().join(format!("locust-job249-rooms-{}-{}",std::process::id(),
        TEMP_ID.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    std::fs::create_dir_all(root.join("work")).unwrap();
    let store=Store::new(root.join("native"),root.join("electron")).unwrap();
    std::fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
    let entry=|id:&str,name:&str,role:&str|json!({"teammateId":id,"name":name,"role":"Custom","roleTitle":role,
        "hue":"blue","createdAt":"2026-11-01T00:00:00Z",
        "route":{"runtime":"codex","model":"synthetic-model","mode":"ask"},
        "folder":root.join("work").to_string_lossy()});
    store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[
        entry("tm_codec","Codec","Build"),entry("tm_pip","Pip","Check"),entry("tm_observer","Observer","Review")],
        "missionOwners":{},"settings":{}})).unwrap();
    native::set_open_folder(&store,&root.join("work")).unwrap();
    let hook=native::hooks::install(store.clone(),fake("m1-app-server.py","room-job249-journey"));
    (Dirs(root),store,hook)
}
#[inline(never)]
fn room_state(store:&Store,root:&Path)->State{
    let mut s=State::default();
    s.engine=Some(Kind::Native);s.data=Some(store.clone());s.browser.initialized=true;
    s.layout_pref="wide".into();
    s.home.folder_path=Some(root.join("work").to_string_lossy().into_owned());
    apply_team(&mut s,native::parse_roster(&people::team(store).unwrap().to_string()).unwrap());
    crate::pages::show(&mut s,crate::pages::Page::Home);
    s
}
#[inline(never)]
fn mounted(store:&Store,root:&Path)->Box<Runtime<State>>{
    let mut rt=Box::new(Runtime::new(room_state(store,root),view,(1400.,1000.),Env::new(true,1.)));
    rt.on_key=Some(crate::on_key);rt.frame(0.0);
    rt
}
fn node(rt:&Runtime<State>,key:&str)->rune::ElementInfo{
    rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key))
        .unwrap_or_else(||panic!("no mounted room control {key}"))
}
fn words(rt:&Runtime<State>,text:&str)->bool{
    rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t.contains(text)))
}
fn has_in(rt:&Runtime<State>,key:&str,text:&str)->bool{
    let root=node(rt,key);
    rt.elements().iter().any(|e|!e.exiting&&(e.path==root.path||e.path.starts_with(&(root.path.clone()+"/")))
        &&e.text.as_deref().is_some_and(|t|t.contains(text)))
}
fn type_key(rt:&mut Runtime<State>,key:Key){rt.key(key.into());settle(rt);}
fn replace_focused(rt:&mut Runtime<State>,key:&str,value:&str){
    assert!(node(rt,key).focused,"{key} really holds the keyboard");
    rt.key(KeyEvent{key:Key::Command('a'),mods:rune::Mods{cmd:true,..Default::default()}});
    rt.paste(value);settle(rt);
}
fn room_read(store:&Store)->PublicRoom{
    let mut rooms=room_store::list(store).unwrap();
    assert_eq!(rooms.len(),1);
    rooms.remove(0)
}
fn create(rt:&mut Runtime<State>,store:&Store)->String{
    // :736–835, choose two of three on the actual creation form.
    click(rt,"sidebar-add-button");
    click(rt,"row-menu-item-new-room");
    click(rt,"room-create-name");
    replace_focused(rt,"room-create-name",NAME);
    click(rt,"room-create-pick-tm_codec");
    click(rt,"room-create-pick-tm_pip");
    assert!(has_in(rt,"room-create-summary","2 of 3 teammates · each answers on its own model"));
    click(rt,"room-create-submit");
    pump(rt,"room created through the real form",|s|matches!(&s.rooms.active,crate::room_screen::RoomView::Room(_))
        &&room_store::list(store).is_ok_and(|r|r.len()==1));
    settle(rt);
    let room=room_read(store);
    assert_eq!(room.name,NAME);
    assert_eq!(room.teammate_ids,["tm_codec","tm_pip"]);
    assert!(room.posts.is_empty());
    assert!(has_in(rt,"room-header",NAME));
    assert!(has_in(rt,"room-header","Codec · Pip"));
    assert!(has_in(rt,"room-empty-posts","Nothing posted yet."));
    assert_eq!(node(rt,"room-composer").label.as_deref(),Some(format!("Post to {NAME}").as_str()));
    room.room_id
}
fn opened_rename(rt:&mut Runtime<State>){
    click(rt,"room-menu-btn");
    assert_eq!(node(rt,"room-rename-open").label.as_deref(),Some("Rename this room"));
    click(rt,"room-rename-open");
    assert!(node(rt,"room-rename-input").focused);
}
fn read_after(rt:&mut Runtime<State>,store:&Store,name:&str){
    pump(rt,"renamed room on disk and in real loaded screen",|s|
        s.rooms.rooms.iter().any(|r|r.name==name) && !s.rooms.change_job.is_pending()
        && room_store::list(store).is_ok_and(|r|r.len()==1&&r[0].name==name));
    settle(rt);
    assert!(has_in(rt,"room-header",name));
    assert!(rt.find("room-rename-input").is_none());
}
fn loaded_answer(s:&State,id:&str)->bool{
    s.rooms.transcripts.get(id).is_some_and(|t|t.phase=="completed"&&!t.answer_text.is_empty())
}

#[test]
fn job249_rooms_create_broadcast_mention_handoff_rename_leave_and_reopen(){
    let (dirs,store,_hook)=room_setup();
    let mut rt=mounted(&store,&dirs.0);
    let room_id=create(&mut rt,&store);

    // :548–577,1633–1645 broadcast to both picked members, not Observer.
    click(&mut rt,"room-composer");
    assert!(node(&rt,"room-composer").focused);
    rt.paste(FIRST);settle(&mut rt);
    click(&mut rt,"room-send");
    assert!(rt.state.rooms.draft.text.is_empty(),"the sent box empties immediately");
    pump(&mut rt,"the selected two actual answers and claimed task",|s|
        room_store::list(&store).is_ok_and(|r|{
            let room=&r[0];
            room.posts.first().is_some_and(|p|p.missions.len()==2&&p.queued.is_empty()&&p.starting.is_empty()
                &&p.missions.values().all(|id|loaded_answer(s,id))) &&
            room.tasks.first().is_some_and(|t|t.owner_id.as_deref()==Some("tm_codec")) &&
            s.rooms.rooms.iter().any(|loaded|loaded.tasks.first().is_some_and(|t|t.owner_id.as_deref()==Some("tm_codec")))
        }));
    settle(&mut rt);
    let room=room_read(&store);
    let first=&room.posts[0];
    assert_eq!(first.text,FIRST);assert!(first.to.is_empty());
    assert_eq!(first.missions.keys().map(String::as_str).collect::<Vec<_>>(),["tm_codec","tm_pip"]);
    for (mid,answer) in [("tm_codec","Codec room answer."),("tm_pip","Pip room answer.")]{
        assert!(has_in(&rt,&format!("room-answer-{}-{mid}",first.post_id),answer));
        let id=&first.missions[mid];assert!(kinds(&store,id).iter().any(|k|k=="run.completed"));
    }
    let task=room.tasks[0].clone();
    assert_eq!(task.text,"Review release notes");assert_eq!(task.state,"in-hand");
    assert_eq!(task.mission_id.as_deref(),Some(first.missions["tm_codec"].as_str()));
    assert!(has_in(&rt,&format!("room-task-{}",task.task_id),"Codec"));

    // :605–682,1575–1644, select just Codec using actual @ menu Enter.
    click(&mut rt,"room-composer");
    rt.paste("@Cod");settle(&mut rt);
    assert!(rt.find("room-mention-choice-tm_codec").is_some());
    type_key(&mut rt,Key::Enter);
    assert!(node(&rt,"room-composer").focused);
    assert_eq!(node(&rt,"room-ask-to").label.as_deref(),Some("Asking Codec only"));
    assert_eq!(node(&rt,"room-composer").label.as_deref(),Some(format!("Ask Codec in {NAME}").as_str()));
    rt.paste(HAND);settle(&mut rt);
    type_key(&mut rt,Key::Enter);
    pump(&mut rt,"one actual answer and durable board handoff",|s|
        room_store::list(&store).is_ok_and(|r|{
            let room=&r[0];
            room.posts.get(1).is_some_and(|p|p.missions.len()==1&&p.missions.values().all(|id|loaded_answer(s,id))
                &&p.queued.is_empty()&&p.starting.is_empty()) &&
            room.tasks.first().is_some_and(|t|t.owner_id.as_deref()==Some("tm_pip")) &&
            s.rooms.rooms.iter().any(|loaded|loaded.tasks.first().is_some_and(|t|t.owner_id.as_deref()==Some("tm_pip")))
        }));
    settle(&mut rt);
    let room=room_read(&store);
    assert_eq!(room.posts.len(),2);
    let second=&room.posts[1];
    assert_eq!(second.text,HAND);
    assert_eq!(second.to,["tm_codec"]);
    assert_eq!(second.missions.keys().map(String::as_str).collect::<Vec<_>>(),["tm_codec"]);
    assert!(has_in(&rt,&format!("room-answer-{}-tm_codec",second.post_id),"I handed the sample review to Pip."));
    assert!(!words(&rt,"<locust-task>"),"the protocol moves the board, it isn't reply prose");
    assert_eq!(room.tasks.len(),1);
    assert_eq!(room.tasks[0].task_id,task.task_id);
    assert_eq!(room.tasks[0].owner_id.as_deref(),Some("tm_pip"));
    assert_eq!(room.tasks[0].handed_by.as_deref(),Some("tm_codec"));
    assert!(room.tasks[0].handed_without_note,"the fixture handed off the task without sending a separate teammate message");
    assert_eq!(room.tasks[0].state,"open");
    assert_eq!(room.tasks[0].mission_id.as_deref(),Some(second.missions["tm_codec"].as_str()));
    assert!(has_in(&rt,&format!("room-task-{}",task.task_id),"Pip"));
    assert!(rt.find("room-ask-to").is_none(),"successful post clears recipient chips");
    let log=std::fs::read_to_string(dirs.0.join("room-prompts.jsonl")).unwrap();
    assert_eq!(log.lines().count(),3,"two ordinary recipients and one targeted, no second launch");
    assert!(log.lines().all(|l|!l.contains("You are Observer, answering")));

    // :878–909,942–968 rename via the existing action and Return.
    opened_rename(&mut rt);
    replace_focused(&mut rt,"room-rename-input",RENAMED);
    type_key(&mut rt,Key::Enter);
    read_after(&mut rt,&store,RENAMED);
    let saved=room_read(&store);
    assert_eq!(saved.room_id,room_id);
    assert_eq!(saved.posts,room.posts);assert_eq!(saved.tasks,room.tasks);

    // :955–956 All rooms is leaving the view, not deleting membership/history.
    click(&mut rt,"room-menu-btn");
    click(&mut rt,"room-menu-all");
    pump(&mut rt,"All rooms shows the renamed room",|s|matches!(s.rooms.active,crate::room_screen::RoomView::List)
        &&!s.rooms.load_job.is_pending());
    settle(&mut rt);
    let card_key=format!("room-list-card-{room_id}");
    assert_eq!(node(&rt,&card_key).label.as_deref(),Some(RENAMED));
    assert!(has_in(&rt,&card_key,"Codec · Pip · 2 posts"));
    assert_eq!(room_read(&store),saved);
    drop(rt);

    // A fresh mounted window reads, lists, and opens the same room by its actual controls.
    let mut fresh=mounted(&store,&dirs.0);
    click(&mut fresh,"sidebar-place-rooms");
    pump(&mut fresh,"fresh window read the saved room",|s|
        s.rooms.rooms.iter().any(|r|r.room_id==room_id)&&!s.rooms.load_job.is_pending());
    settle(&mut fresh);
    assert_eq!(node(&fresh,&card_key).label.as_deref(),Some(RENAMED));
    assert!(has_in(&fresh,&card_key,"Codec · Pip · 2 posts"));
    click(&mut fresh,&card_key);
    pump(&mut fresh,"fresh window opened persisted posts",|s|
        matches!(&s.rooms.active,crate::room_screen::RoomView::Room(id) if id==&room_id)
        &&saved.posts.iter().flat_map(|p|p.missions.values()).all(|id|loaded_answer(s,id)));
    settle(&mut fresh);
    assert!(has_in(&fresh,"room-header",RENAMED));
    assert!(has_in(&fresh,&format!("room-task-{}",task.task_id),"Pip"));
    assert!(words(&fresh,"I handed the sample review to Pip."));
    assert_eq!(room_read(&store),saved);
    assert_eq!(std::fs::read_to_string(dirs.0.join("room-prompts.jsonl")).unwrap().lines().count(),3);
}

// Electron RoomScreen.tsx:901–909: clicking the actual room name is
// a second road to the same focused editor. No callback invocation here.
#[test]
fn job249_room_name_itself_opens_the_focused_rename_editor(){
    let (dirs,store,_hook)=room_setup();
    let mut rt=mounted(&store,&dirs.0);
    create(&mut rt,&store);
    let header=node(&rt,"room-header");
    let title=rt.elements().into_iter().find(|e|!e.exiting
        &&e.path.starts_with(&(header.path.clone()+"/"))&&e.text.as_deref()==Some(NAME)).unwrap();
    let [x,y,w,h]=title.rect;
    rt.pointer_down(x+w/2.,y+h/2.);rt.pointer_up(x+w/2.,y+h/2.);settle(&mut rt);
    assert!(node(&rt,"room-rename-input").focused,"actual title press opened the focused name editor");
    replace_focused(&mut rt,"room-rename-input","Do not save this draft");
    type_key(&mut rt,Key::Escape);
    assert!(rt.find("room-rename-input").is_none());
    assert!(!rt.state.rooms.change_job.is_pending(), "Escape retires the editor without a rename job");
    click(&mut rt,"room-composer");
    assert!(node(&rt,"room-composer").focused);
    assert!(!rt.state.rooms.change_job.is_pending(), "later focus cannot save the abandoned edit");
    assert_eq!(room_read(&store).name,NAME);
}

// Electron RoomScreen.tsx:894–898: moving focus out of an edited
// name commits its nonempty changed text. The room composer is a real target.
#[test]
fn job249_room_rename_blur_commits_the_changed_name(){
    let (dirs,store,_hook)=room_setup();
    let mut rt=mounted(&store,&dirs.0);
    create(&mut rt,&store);opened_rename(&mut rt);
    replace_focused(&mut rt,"room-rename-input",RENAMED);
    click(&mut rt,"room-composer");
    assert!(node(&rt,"room-composer").focused);
    assert!(rt.state.rooms.change_job.is_pending() || room_read(&store).name==RENAMED,
        "leaving the edited name should start the ordinary rename write or already have recorded it");
    read_after(&mut rt,&store,RENAMED);
}

// RoomScreen.tsx:886–898: Return ends the actual editing visit BEFORE
// its host saves; blur from the retiring field must not remain a second
// route to a pending write. Hold the real profile's room-file gate.
#[test]
fn job249_room_enter_retires_the_editor_before_the_held_save_answers(){
    let (dirs,store,_hook)=room_setup();
    let mut rt=mounted(&store,&dirs.0);
    create(&mut rt,&store);opened_rename(&mut rt);
    replace_focused(&mut rt,"room-rename-input",RENAMED);
    rt.set_system_reduced_motion(true);
    let gate=std::fs::OpenOptions::new().read(true).write(true)
        .open(store.root().join("rooms.json.lock")).unwrap();
    gate.lock().unwrap();
    rt.key(Key::Enter.into());rt.frame(0.016);
    assert!(rt.state.rooms.change_job.is_pending(),"the actual name writer is held");
    assert!(!rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref()==Some("room-rename-input")),
        "Return retires the real editor even while the file gate is held");
    assert_eq!(room_read(&store).name,NAME);
    assert!(has_in(&rt,"room-header",NAME));
    // Focus another control while that same write is still pending.
    // Use the ordinary mounted pointer helper, which lets the replacement
    // header's layout and input focus land before/after the press.
    click(&mut rt,"room-composer");
    assert!(node(&rt,"room-composer").focused);
    assert!(rt.state.rooms.change_job.is_pending(),"the composer is usable while the same writer is still held");
    assert_eq!(room_read(&store).name,NAME);
    drop(gate);
    read_after(&mut rt,&store,RENAMED);
}

#[test]
fn job249_room_enter_on_blank_or_unchanged_name_closes_without_a_write(){
    let (dirs,store,_hook)=room_setup();
    let mut rt=mounted(&store,&dirs.0);
    create(&mut rt,&store);
    for name in ["   ",NAME] {
        opened_rename(&mut rt);
        replace_focused(&mut rt,"room-rename-input",name);
        type_key(&mut rt,Key::Enter);
        assert!(rt.find("room-rename-input").is_none());
        assert!(!rt.state.rooms.change_job.is_pending());
        assert_eq!(room_read(&store).name,NAME);
        assert!(has_in(&rt,"room-header",NAME));
        assert!(rt.find("room-error").is_none(),"blank or unchanged name is an abandoned edit, not a refusal");
    }
}

// While the first real rename write is held, the name button and the
// existing More actions route cannot start a second visit with stale words.
#[test]
fn job249_room_does_not_open_another_rename_while_the_previous_write_is_held(){
    let (dirs,store,_hook)=room_setup();
    let mut rt=mounted(&store,&dirs.0);
    // Keep the layout still before entering the visit, so the held
    // section needs no long animation-settling loop.
    rt.set_system_reduced_motion(true);
    create(&mut rt,&store);
    opened_rename(&mut rt);
    replace_focused(&mut rt,"room-rename-input",RENAMED);
    let gate=std::fs::OpenOptions::new().read(true).write(true)
        .open(store.root().join("rooms.json.lock")).unwrap();
    gate.lock().unwrap();
    rt.key(Key::Enter.into());rt.frame(0.016);
    assert!(rt.state.rooms.change_job.is_pending());
    assert!(rt.find("room-rename-input").is_none());
    // The actual OS lock has a two-second refusal budget. Use only
    // enough frames to present each control, then prove its actual hit.
    fn held_press(rt:&mut Runtime<State>,key:&str){
        let path=node(rt,key).path;
        let (x,y)=rt.find(key).unwrap();
        let hit=rt.element_at(x,y).expect("the held control is visible");
        assert!(hit.path()==path || hit.path().starts_with(&(path.clone()+"/")),
            "the actual press for {key} would land at {}",hit.path());
        rt.pointer_down(x,y);rt.pointer_up(x,y);
        rt.frame(0.016);rt.frame(0.016);
    }
    held_press(&mut rt,"room-name");
    assert!(rt.find("room-rename-input").is_none(),"the old visible name cannot reopen an editor while its write is held");
    held_press(&mut rt,"room-menu-btn");
    held_press(&mut rt,"room-rename-open");
    assert!(rt.find("room-rename-input").is_none(),"the menu uses the same held-rename guard");
    assert!(rt.state.rooms.change_job.is_pending());
    assert_eq!(room_read(&store).name,NAME);
    drop(gate);
    pump(&mut rt,"held rename worker answered",|s|!s.rooms.change_job.is_pending());
    assert!(rt.state.rooms.error.is_none(),"the held rename was refused: {:?}",rt.state.rooms.error);
    read_after(&mut rt,&store,RENAMED);
    if rt.find("room-menu").is_some() { type_key(&mut rt,Key::Escape); }
    click(&mut rt,"room-name");
    assert!(node(&rt,"room-rename-input").focused);
    assert_eq!(rt.state.rooms.rename_draft.text,RENAMED,"a new visit after the saved answer uses the new name");
    type_key(&mut rt,Key::Escape);
    assert!(!rt.state.rooms.change_job.is_pending());
    assert_eq!(room_read(&store).name,RENAMED);
}

#[test]
fn job253_switching_rooms_resets_the_audience_the_submit_button_promises() {
    let (dirs,store,_hook)=room_setup();
    let mut rt=mounted(&store,&dirs.0);
    let first=create(&mut rt,&store);
    let second=room_store::create(&store,"Other room",&["tm_observer".into()]).unwrap();
    rt.update(|s,_| crate::room_screen::refresh(s));
    pump(&mut rt,"second room in the shared list",|s|s.rooms.rooms.iter().any(|r|r.room_id==second.room_id));
    settle(&mut rt);
    click(&mut rt,"room-composer");
    rt.paste("@Cod");settle(&mut rt);
    type_key(&mut rt,Key::Enter);
    assert_eq!(node(&rt,"room-ask-to").label.as_deref(),Some("Asking Codec only"));
    click(&mut rt,"room-menu-btn");
    click(&mut rt,"room-menu-all");
    pump(&mut rt,"All rooms shows both rooms",|s|matches!(s.rooms.active,crate::room_screen::RoomView::List)
        &&s.rooms.rooms.iter().any(|r|r.room_id==second.room_id)&&!s.rooms.load_job.is_pending());
    settle(&mut rt);
    click(&mut rt,&format!("room-list-card-{}",second.room_id));
    pump(&mut rt,"Other room selected",|s|matches!(&s.rooms.active,crate::room_screen::RoomView::Room(id) if id==&second.room_id)
        &&!s.rooms.load_job.is_pending());
    settle(&mut rt);
    assert_ne!(first,second.room_id);
    assert!(has_in(&rt,"room-header","Other room"));
    assert_eq!(node(&rt,"room-send").label.as_deref(),Some("Post to Other room"),
        "the submit control must not promise a private message to someone outside the new room");
    assert!(rt.find("room-ask-to").is_none());
}

#[test]
fn job253_unreadable_room_list_does_not_mean_the_open_room_was_removed() {
    let (dirs,store,_hook)=room_setup();
    let mut rt=mounted(&store,&dirs.0);
    let room=create(&mut rt,&store);
    click(&mut rt,"room-composer");
    rt.paste("Unsent review note"); settle(&mut rt);
    std::fs::write(store.rooms_json_path().unwrap(), b"{").unwrap();
    crate::room_screen::refresh(&mut rt.state);
    pump(&mut rt,"the failed read landed",|s| !s.rooms.readable);
    settle(&mut rt);
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Rooms),
        "a failed read did not remove the room");
    assert!(matches!(&rt.state.rooms.active,crate::room_screen::RoomView::Room(id) if id==&room));
    assert!(has_in(&rt,"room-header",NAME));
    assert!(words(&rt,room_store::UNREADABLE));
    assert_eq!(rt.state.rooms.draft.text,"Unsent review note");
}

#[test]
fn job253_a_room_task_receipt_does_not_erase_words_accepted_while_saving() {
    let (dirs,store,_hook)=room_setup();
    let mut rt=mounted(&store,&dirs.0);
    rt.set_system_reduced_motion(true);
    create(&mut rt,&store);
    click(&mut rt,"room-task-add-open");
    replace_focused(&mut rt,"room-task-add-input","First sample task");
    // The real room writer cannot acquire its file lock until we release
    // this gate. Enter uses the mounted task editor's ordinary submit.
    let gate=std::fs::OpenOptions::new().read(true).write(true)
        .open(store.root().join("rooms.json.lock")).unwrap();
    gate.lock().unwrap();
    rt.key(Key::Enter.into());rt.frame(0.016);
    assert!(rt.state.rooms.change_job.is_pending());
    assert!(room_read(&store).tasks.is_empty());
    // If the app lets the person continue typing in the mounted editor,
    // those accepted words belong to the next task, not the old receipt.
    assert!(node(&rt,"room-task-add-input").focused);
    rt.key(KeyEvent{key:Key::Command('a'),mods:rune::Mods{cmd:true,..Default::default()}});
    rt.paste("Second sample task");rt.frame(0.016);
    assert_eq!(rt.state.rooms.new_task_draft.text,"Second sample task");
    assert!(rt.state.rooms.change_job.is_pending());
    drop(gate);
    pump(&mut rt,"first room task saved and received",|s|
        !s.rooms.change_job.is_pending()&&s.rooms.rooms.iter().any(|room|
            room.tasks.iter().any(|task|task.text=="First sample task")));
    assert!(rt.state.rooms.error.is_none(),"the real task write must succeed");
    let saved=room_read(&store);
    assert_eq!(saved.tasks.len(),1);
    assert_eq!(saved.tasks[0].text,"First sample task");
    assert_eq!(rt.state.rooms.new_task_draft.text,"Second sample task",
        "the first write's receipt must not erase the newer accepted task draft");
    assert!(rt.find("room-task-add-input").is_some());
}

// RoomScreen.tsx:1361–1365,1438–1485,1514–1553. Walk the task's
// ordinary controls, including the destructive confirmation's cancellation.
fn job259_task_wait(rt:&mut Runtime<State>,store:&Store,tid:&str,state:&str,owner:Option<&str>){
    pump(rt,"task mutation saved and received",|s|
        !s.rooms.change_job.is_pending() && s.rooms.rooms.iter().any(|r|
            r.tasks.iter().any(|t|t.task_id==tid&&t.state==state&&t.owner_id.as_deref()==owner)));
    settle(rt);
    let saved=room_read(store);
    assert_eq!(saved.tasks.len(),1);
    assert_eq!(saved.tasks[0].task_id,tid);
    assert_eq!(saved.tasks[0].state,state);
    assert_eq!(saved.tasks[0].owner_id.as_deref(),owner);
    assert_eq!(saved.tasks[0].text,"Check the made-up changes");
    assert_eq!(node(rt,&format!("room-task-marker-{tid}")).label.as_deref(),
        Some(if state=="in-hand"{"in hand"}else{state}));
}
#[test]
fn job259_room_task_lifecycle_uses_the_board_menu_and_survives_reopen(){
    let (dirs,store,_hook)=room_setup();
    let mut rt=mounted(&store,&dirs.0);
    rt.set_system_reduced_motion(true);
    let room=create(&mut rt,&store);
    click(&mut rt,"room-task-add-open");
    replace_focused(&mut rt,"room-task-add-input","Discard this draft");
    type_key(&mut rt,Key::Escape);
    assert!(rt.find("room-task-add-input").is_none());
    assert!(room_read(&store).tasks.is_empty());
    click(&mut rt,"room-task-add-open");
    replace_focused(&mut rt,"room-task-add-input","Check the made-up changes");
    click(&mut rt,"room-task-add-submit");
    pump(&mut rt,"new task saved and read",|s|!s.rooms.change_job.is_pending()
        &&s.rooms.rooms.iter().any(|r|r.tasks.len()==1));
    settle(&mut rt);
    let tid=room_read(&store).tasks[0].task_id.clone();
    job259_task_wait(&mut rt,&store,&tid,"open",None);
    let menu=format!("room-task-actions-{tid}");
    click(&mut rt,&menu);
    assert!(has_in(&rt,"room-task-assign-tm_codec","Assign to Codec"));
    click(&mut rt,"room-task-assign-tm_codec");
    job259_task_wait(&mut rt,&store,&tid,"in-hand",Some("tm_codec"));
    assert!(has_in(&rt,&format!("room-task-{tid}"),"Codec"));
    click(&mut rt,&menu);
    assert!(has_in(&rt,"room-task-toggle","Mark done"));
    click(&mut rt,"room-task-toggle");
    job259_task_wait(&mut rt,&store,&tid,"done",Some("tm_codec"));
    assert!(has_in(&rt,"room-tasks","TASKS"));
    assert!(has_in(&rt,"room-tasks","1 of 1 done"));
    drop(rt);

    let mut rt=mounted(&store,&dirs.0);
    rt.set_system_reduced_motion(true);
    click(&mut rt,"sidebar-place-rooms");
    pump(&mut rt,"fresh window lists task's room",|s|!s.rooms.load_job.is_pending()
        &&s.rooms.rooms.iter().any(|r|r.room_id==room));
    click(&mut rt,&format!("room-list-card-{room}"));
    job259_task_wait(&mut rt,&store,&tid,"done",Some("tm_codec"));
    click(&mut rt,&menu);
    assert!(has_in(&rt,"room-task-toggle","Reopen"));
    click(&mut rt,"room-task-toggle");
    job259_task_wait(&mut rt,&store,&tid,"in-hand",Some("tm_codec"));
    click(&mut rt,&menu);
    assert!(has_in(&rt,"room-task-unassign","Leave it unassigned"));
    click(&mut rt,"room-task-unassign");
    job259_task_wait(&mut rt,&store,&tid,"open",None);
    assert!(has_in(&rt,&format!("room-task-{tid}"),"unassigned"));
    click(&mut rt,&menu);
    assert!(has_in(&rt,"room-task-remove","Take it off the board"));
    click(&mut rt,"room-task-remove");
    assert!(has_in(&rt,"room-task-remove","Remove for good?"));
    assert_eq!(room_read(&store).tasks.len(),1,"first press is only a confirmation");
    type_key(&mut rt,Key::Escape);
    assert!(rt.find("room-task-remove").is_none());
    click(&mut rt,&menu);
    assert!(has_in(&rt,"room-task-remove","Take it off the board"));
    click(&mut rt,"room-task-remove");
    assert!(has_in(&rt,"room-task-remove","Remove for good?"));
    click(&mut rt,"room-task-remove");
    pump(&mut rt,"confirmed removal saved and received",|s|!s.rooms.change_job.is_pending()
        &&s.rooms.rooms.iter().any(|r|r.room_id==room&&r.tasks.is_empty()));
    settle(&mut rt);
    assert!(room_read(&store).tasks.is_empty());
    assert!(rt.find(&menu).is_none());
}

// A stored room still names the mission, but there is no recoverable
// history row. App.tsx:4597–4608; RoomScreen.tsx:314,1044–1046,1278–1290.
#[test]
fn job259_room_with_a_broken_answer_record_never_calls_it_completed() {
    let (dirs,store,_hook)=room_setup();
    let room=room_store::create(&store,NAME,&["tm_codec".into()]).unwrap();
    let mid="m_room_damaged";
    let post=room_store::add_post(&store,&room.room_id,room_store::NewPostInput{
        text:FIRST.into(), missions:[("tm_codec".to_owned(),mid.to_owned())].into_iter().collect(),
        queued:vec![], refused:Default::default(), to:vec![],
    }).unwrap();
    std::fs::write(store.ledger_dir().unwrap().join(format!("{mid}.jsonl")),b"{broken\n").unwrap();

    let mut rt=mounted(&store,&dirs.0);
    click(&mut rt,"sidebar-place-rooms");
    pump(&mut rt,"saved room listed",|s|s.rooms.rooms.iter().any(|r|r.room_id==room.room_id)
        && !s.rooms.load_job.is_pending());
    settle(&mut rt);
    click(&mut rt,&format!("room-list-card-{}",room.room_id));
    pump(&mut rt,"broken record read for the opened room",|s|
        matches!(&s.rooms.active,crate::room_screen::RoomView::Room(id) if id==&room.room_id)
        && s.rooms.transcripts.contains_key(mid) && !s.rooms.load_job.is_pending());
    settle(&mut rt);
    let id=&post.post_id;
    assert_eq!(node(&rt,&format!("room-answer-phase-{id}-tm_codec")).text.as_deref(),Some("unknown"));
    assert!(!has_in(&rt,&format!("room-post-time-{id}"),"answered"));
    assert!(rt.find(&format!("room-answer-build-{id}-tm_codec")).is_none());
    assert!(rt.find(&format!("room-answer-reply-{id}-tm_codec")).is_some());
    assert!(rt.find(&format!("room-answer-open-{id}-tm_codec")).is_some());
}

// RoomScreen.tsx:1038,1067–1074,1260–1290: read a real stopped
// mission and a finished sibling through the room's ordinary open road.
#[test]
fn job259_a_reopened_room_does_not_tell_you_a_stopped_answer_finished(){
    let (dirs,store,_hook)=room_setup();
    let room=room_store::create(&store,NAME,&["tm_codec".into(),"tm_pip".into()]).unwrap();
    let stopped="m_room_stopped";
    let finished="m_room_finished";
    let post=room_store::add_post(&store,&room.room_id,room_store::NewPostInput{
        text:FIRST.into(), missions:[("tm_codec".to_owned(),stopped.to_owned()),
            ("tm_pip".to_owned(),finished.to_owned())].into_iter().collect(),
        queued:vec![],refused:Default::default(),to:vec![],
    }).unwrap();
    for (mid,answer,end) in [(stopped,"Partial sample answer.","run.cancelled"),
        (finished,"Finished sample answer.","run.completed")] {
        let mut writer=locust_core::ledger_write::LedgerWriter::create(
            &store,mid,FIRST,"synthetic-model","codex").unwrap();
        writer.append("run.started",json!({"runtimeThreadId":mid}),Some(mid)).unwrap();
        writer.append("message.delta",json!({"itemId":"msg_1","text":answer,
            "operation":"replace","final":true}),Some(mid)).unwrap();
        writer.append(end,json!({}),Some(mid)).unwrap();
    }
    let mut rt=mounted(&store,&dirs.0);
    click(&mut rt,"sidebar-place-rooms");
    pump(&mut rt,"saved room listed",|s|s.rooms.rooms.iter().any(|r|r.room_id==room.room_id)
        &&!s.rooms.load_job.is_pending());
    settle(&mut rt);
    click(&mut rt,&format!("room-list-card-{}",room.room_id));
    pump(&mut rt,"both stored answers read",|s|
        matches!(&s.rooms.active,crate::room_screen::RoomView::Room(id) if id==&room.room_id)
        &&[stopped,finished].iter().all(|id|s.rooms.transcripts.contains_key(*id))
        &&!s.rooms.load_job.is_pending());
    settle(&mut rt);
    let id=&post.post_id;
    assert_eq!(node(&rt,&format!("room-answer-phase-{id}-tm_codec")).text.as_deref(),Some("cancelled"));
    assert_eq!(node(&rt,&format!("room-answer-phase-{id}-tm_pip")).text.as_deref(),Some("completed"));
    assert!(has_in(&rt,&format!("room-post-time-{id}"),"Codec failed"));
    assert!(!has_in(&rt,&format!("room-post-time-{id}"),"all answered"));
    assert_eq!(node(&rt,&format!("room-posthead-face-{id}-tm_codec")).label.as_deref(),Some("Codec, failed"));
    assert!(rt.find(&format!("room-answer-build-{id}-tm_codec")).is_none());
    assert!(rt.find(&format!("room-answer-build-{id}-tm_pip")).is_some());
    assert!(rt.find(&format!("room-answer-merge-{id}-tm_pip")).is_none());
    assert!(rt.find(&format!("room-answer-reply-{id}-tm_codec")).is_some());
    assert!(rt.find(&format!("room-answer-open-{id}-tm_codec")).is_some());
    assert!(has_in(&rt,&format!("room-answer-{id}-tm_codec"),"Partial sample answer."));
    assert!(has_in(&rt,&format!("room-answer-{id}-tm_pip"),"Finished sample answer."));
}

// The fake checked owner is bound to this mounted window's room worker.
// It may write the final ledger event while answering its exact live query.
struct RoomCheckedOwner {
    answer: std::sync::Mutex<Result<Vec<String>,String>>,
    during_read: std::sync::Mutex<Option<Box<dyn FnOnce()+Send>>>,
    calls: std::sync::atomic::AtomicUsize,
    window: std::thread::ThreadId,
}
impl RoomCheckedOwner {
    fn new(answer:Result<Vec<String>,String>)->std::sync::Arc<Self>{
        std::sync::Arc::new(Self{answer:std::sync::Mutex::new(answer),during_read:Default::default(),calls:Default::default(),window:std::thread::current().id()})
    }
}
impl locust_core::engine_api::EngineApi for RoomCheckedOwner {
    fn send(&self,_:locust_core::native::Send,_:locust_core::native::Origin)->Result<locust_core::engine::Started,String>{unreachable!()}
    fn stop(&self,_:&str)->Result<String,String>{unreachable!()}
    fn owns(&self,_:&str)->bool{false}
    fn running(&self)->Vec<String>{vec!["m_unrelated_alias".into()]}
    fn running_missions_now(&self)->Result<Vec<String>,String>{
        assert_ne!(self.window,std::thread::current().id(),"the room checked owner is asked on its worker, not the window");
        self.calls.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
        let write=self.during_read.lock().unwrap().take();
        if let Some(write)=write{write();}
        self.answer.lock().unwrap().clone()
    }
    fn waiting(&self)->Vec<locust_core::approval::Request>{vec![]}
    fn decide(&self,_:&str,_:locust_core::approval::Decision,_:Option<String>)->Result<(),String>{unreachable!()}
    fn answer(&self,_:&str,_:Vec<(String,Vec<String>)>)->Result<(),String>{unreachable!()}
    fn save_rule_and_decide(&self,_:&locust_core::approval::Request,_:locust_core::approval_rules::RuleEffect)->Result<(),String>{unreachable!()}
    fn carry(&self,_:&str,_:&str,_:Option<&str>)->Result<(String,Option<String>,String),String>{unreachable!()}
    fn shut_down(&self){}
    fn wait_for_shutdown(&self){}
    fn room_notices(&self)->Vec<locust_core::room_tasks::RoomNotice>{vec![]}
}
fn room_checked_record(store:&Store,mid:&str,answer:Option<&str>)->(String,String,locust_core::ledger_write::LedgerWriter){
    let room=room_store::create(store,NAME,&["tm_codec".into()]).unwrap();
    let post=room_store::add_post(store,&room.room_id,room_store::NewPostInput{
        text:FIRST.into(),missions:[("tm_codec".to_owned(),mid.to_owned())].into_iter().collect(),
        queued:vec![],refused:Default::default(),to:vec![],
    }).unwrap();
    let mut writer=locust_core::ledger_write::LedgerWriter::create(store,mid,FIRST,"synthetic-model","codex").unwrap();
    writer.append("run.started",json!({"runtimeThreadId":mid}),Some(mid)).unwrap();
    if let Some(answer)=answer {writer.append("message.delta",json!({"itemId":"msg_1","text":answer,
        "operation":"replace","final":true}),Some(mid)).unwrap();}
    (room.room_id,post.post_id,writer)
}
#[inline(never)]
fn open_checked_room(store:&Store,root:&Path,id:&str,mid:&str,owner:std::sync::Arc<RoomCheckedOwner>)->Box<Runtime<State>>{
    let mut rt=mounted(store,root);
    rt.update(|s,_|s.phone_anywhere_link.set_room_test_engine(owner));
    click(&mut rt,"sidebar-place-rooms");
    pump(&mut rt,"saved room listed",|s|s.rooms.rooms.iter().any(|r|r.room_id==id)&&!s.rooms.load_job.is_pending());
    click(&mut rt,&format!("room-list-card-{id}"));
    pump(&mut rt,"record read for opened room",|s|matches!(&s.rooms.active,crate::room_screen::RoomView::Room(open) if open==id)
        &&s.rooms.transcripts.contains_key(mid)&&!s.rooms.load_job.is_pending());
    settle(&mut rt);
    rt
}
fn refresh_checked_room(rt:&mut Runtime<State>){
    // A worker is free before the window has taken its receipt. Wait for
    // this request's actual publication, then take it in the real room poll.
    let (sent,ready)=std::sync::mpsc::channel();
    rt.update(|s,tx|{
        s.rooms.last_refresh=Some(std::time::Instant::now());
        crate::room_screen::poll(s,tx);
        assert!(!s.rooms.load_job.is_pending());
        s.rooms.load_job.set_waker(std::sync::Arc::new(move||{let _=sent.send(());}));
        crate::room_screen::refresh(s);
    });
    ready.recv_timeout(Duration::from_secs(8)).expect("the next room worker receipt was published");
    rt.update(|s,tx|{s.rooms.last_refresh=Some(std::time::Instant::now());crate::room_screen::poll(s,tx);});
    settle(rt);
}
#[test]
fn job259_room_open_header_without_a_live_owner_is_interrupted_not_running(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_absent";
    let(id,post,mut writer)=room_checked_record(&store,mid,Some("The first sample words were recorded."));
    writer.append("message.delta",json!({"itemId":"draft","text":"The unfinished sample.\n\n<locust-file>\nsample.txt :: unfinished\n</locust-file>",
        "operation":"replace","final":false}),Some(mid)).unwrap();
    // The step after it ends the message on screen, though the agent never did.
    writer.append("tool.started",json!({"itemId":"step","name":"Read","input":{}}),Some(mid)).unwrap();
    let owner=RoomCheckedOwner::new(Ok(vec!["m_unrelated_exact".into()]));
    let mut rt=open_checked_room(&store,&dirs.0,&id,mid,owner.clone());
    assert_eq!(node(&rt,&format!("room-answer-phase-{post}-tm_codec")).text.as_deref(),Some("interrupted"));
    // A stale presentation/Stop alias is not the exact checked live ID.
    rt.update(|s,_|s.seen_live.push(mid.into()));rt.frame(0.016);
    assert_eq!(node(&rt,&format!("room-answer-phase-{post}-tm_codec")).text.as_deref(),Some("interrupted"));
    assert_eq!(node(&rt,&format!("room-posthead-face-{post}-tm_codec")).label.as_deref(),Some("Codec, failed"));
    assert!(has_in(&rt,&format!("room-answer-{post}-tm_codec"),"The first sample words were recorded."));
    assert!(has_in(&rt,&format!("room-answer-{post}-tm_codec"),"The unfinished sample."));
    assert!(rt.elements().iter().all(|e|!e.key.as_deref().is_some_and(|k|k.starts_with("handed-file-room/"))),
        "an unfinished message's file tag must not become a completed-only control");
    assert!(!has_in(&rt,&format!("room-post-time-{post}"),"working"));
    assert!(!has_in(&rt,&format!("room-post-time-{post}"),"running"));
    assert!(rt.find(&format!("room-answer-build-{post}-tm_codec")).is_none());
    assert!(rt.find(&format!("room-answer-merge-{post}-tm_codec")).is_none());
    assert!(owner.calls.load(std::sync::atomic::Ordering::SeqCst)>0);
}
#[test]
fn job259_room_ending_during_the_owner_read_wins_over_the_open_header(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_race";
    let(id,post,mut writer)=room_checked_record(&store,mid,Some("Before the answer."));
    let owner=RoomCheckedOwner::new(Ok(vec![mid.into()]));
    let mut rt=open_checked_room(&store,&dirs.0,&id,mid,owner.clone());
    assert!(has_in(&rt,&format!("room-answer-phase-{post}-tm_codec"),"running"));
    *owner.during_read.lock().unwrap()=Some(Box::new(move||{
        writer.append("message.delta",json!({"itemId":"last","text":"The terminal words.","operation":"replace","final":true}),Some(mid)).unwrap();
        writer.append("run.completed",json!({}),Some(mid)).unwrap();
    }));
    refresh_checked_room(&mut rt);
    assert_eq!(node(&rt,&format!("room-answer-phase-{post}-tm_codec")).text.as_deref(),Some("completed"));
    assert!(has_in(&rt,&format!("room-answer-{post}-tm_codec"),"The terminal words."));
    assert!(rt.find(&format!("room-answer-build-{post}-tm_codec")).is_some());
    assert!(owner.calls.load(std::sync::atomic::Ordering::SeqCst)>0);
}
#[test]
fn job259_room_refused_owner_read_holds_the_shown_answer_until_checked_again(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_refusal";
    let(id,post,mut writer)=room_checked_record(&store,mid,Some("The words already seen."));
    let owner=RoomCheckedOwner::new(Ok(vec![mid.into()]));
    let mut rt=open_checked_room(&store,&dirs.0,&id,mid,owner.clone());
    assert!(has_in(&rt,&format!("room-answer-phase-{post}-tm_codec"),"running"));
    *owner.answer.lock().unwrap()=Err("Fixture: owner read refused".into());
    writer.append("message.delta",json!({"itemId":"msg_2","text":"Later words.","operation":"replace","final":true}),Some(mid)).unwrap();
    refresh_checked_room(&mut rt);
    assert!(has_in(&rt,&format!("room-answer-phase-{post}-tm_codec"),"running"));
    assert!(has_in(&rt,&format!("room-answer-{post}-tm_codec"),"The words already seen."));
    assert!(!has_in(&rt,&format!("room-answer-{post}-tm_codec"),"Later words."));
    *owner.answer.lock().unwrap()=Ok(vec![]);
    refresh_checked_room(&mut rt);
    assert_eq!(node(&rt,&format!("room-answer-phase-{post}-tm_codec")).text.as_deref(),Some("interrupted"));
    assert!(has_in(&rt,&format!("room-answer-{post}-tm_codec"),"Later words."));
}
/// A room first opened while the engine gives no answer: nothing is known yet, so it is asked again by itself.
#[test]
fn a_room_opened_while_the_engine_gives_no_answer_asks_again_by_itself(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_late_owner";
    let(id,post,_writer)=room_checked_record(&store,mid,Some("Some words."));
    let owner=RoomCheckedOwner::new(Err("Fixture: owner read refused".into()));
    let mut rt=open_checked_room(&store,&dirs.0,&id,mid,owner.clone());
    let phase=|rt:&Runtime<State>|node(rt,&format!("room-answer-phase-{post}-tm_codec")).text;
    assert_eq!(phase(&rt).as_deref(),Some("unknown"));
    let asked=owner.calls.load(std::sync::atomic::Ordering::SeqCst);
    *owner.answer.lock().unwrap()=Ok(vec![mid.into()]);
    rt.state.rooms.last_refresh=std::time::Instant::now().checked_sub(std::time::Duration::from_secs(60));
    for _ in 0..200 {
        rt.update(|s,tx|{crate::room_screen::poll(s,tx);});
        rt.frame(0.016);
        if has_in(&rt,&format!("room-answer-phase-{post}-tm_codec"),"running"){break;}
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(owner.calls.load(std::sync::atomic::Ordering::SeqCst)>asked,"asked again");
    assert!(has_in(&rt,&format!("room-answer-phase-{post}-tm_codec"),"running"));
    // The engine answers that nothing runs, and the record is sound without an end: the word the conversation itself says.
    *owner.answer.lock().unwrap()=Ok(vec![]);
    refresh_checked_room(&mut rt);
    assert_eq!(phase(&rt).as_deref(),Some("interrupted"));
}
#[test]
fn job259_room_checked_live_silent_turn_does_not_become_unknown_with_age(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_silent";
    let(id,post,_writer)=room_checked_record(&store,mid,None);
    let owner=RoomCheckedOwner::new(Ok(vec![mid.into()]));
    let mut rt=open_checked_room(&store,&dirs.0,&id,mid,owner.clone());
    // Advance the room's actual clock observation, not the ledger's facts.
    let later=chrono::Utc::now().timestamp_millis()+3_600_000;
    rt.update(|s,tx|crate::room_screen::poll_room_clock_for_test(s,tx,later));
    rt.frame(0.016);
    assert!(has_in(&rt,&format!("room-answer-phase-{post}-tm_codec"),"asked"));
    assert!(has_in(&rt,&format!("room-answer-phase-{post}-tm_codec"),"no word back yet"));
    assert!(rt.find(&format!("room-answer-build-{post}-tm_codec")).is_none());
    assert!(owner.calls.load(std::sync::atomic::Ordering::SeqCst)>0);
}

#[test]
fn job259_room_legacy_limit_without_a_terminal_receipt_is_not_completed(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_legacy_limit";
    let(id,post,mut writer)=room_checked_record(&store,mid,Some("Words before the limit."));
    writer.append("route.limit_detected",json!({"message":"The made-up limit."}),Some(mid)).unwrap();
    let owner=RoomCheckedOwner::new(Ok(vec![]));
    let rt=open_checked_room(&store,&dirs.0,&id,mid,owner);
    assert_eq!(node(&rt,&format!("room-answer-phase-{post}-tm_codec")).text.as_deref(),Some("interrupted"));
    assert!(has_in(&rt,&format!("room-answer-{post}-tm_codec"),"Words before the limit."));
    assert!(rt.find(&format!("room-answer-build-{post}-tm_codec")).is_none());
}

#[test]
fn job259_room_refused_owner_read_cannot_keep_a_replaced_headers_file_grant(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_old_header";
    let(id,post,writer)=room_checked_record(&store,mid,Some("Previously verified sample words."));
    drop(writer);
    let owner=RoomCheckedOwner::new(Ok(vec![mid.into()]));
    let mut rt=open_checked_room(&store,&dirs.0,&id,mid,owner.clone());
    assert!(rt.state.rooms.records[mid].meta.is_some());
    assert!(has_in(&rt,&format!("room-answer-phase-{post}-tm_codec"),"running"));
    *owner.answer.lock().unwrap()=Err("Fixture: checked owner refused".into());
    std::fs::write(store.ledger_dir().unwrap().join(format!("{mid}.jsonl")),b"{broken\n").unwrap();
    refresh_checked_room(&mut rt);
    assert!(has_in(&rt,&format!("room-answer-{post}-tm_codec"),"Previously verified sample words."));
    assert!(has_in(&rt,&format!("room-answer-phase-{post}-tm_codec"),"running"));
    assert!(rt.state.rooms.records[mid].meta.is_none(),"the prior header cannot grant a root after its replacement");
    *owner.answer.lock().unwrap()=Ok(vec![]);
    refresh_checked_room(&mut rt);
    assert_eq!(node(&rt,&format!("room-answer-phase-{post}-tm_codec")).text.as_deref(),Some("unknown"));
    assert!(has_in(&rt,&format!("room-answer-{post}-tm_codec"),"Previously verified sample words."));
    assert!(rt.state.rooms.records[mid].meta.is_none());
}

#[test]
fn job259_room_host_failure_receipt_without_terminal_event_is_still_failed(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_host_failure";
    let(id,post,writer)=room_checked_record(&store,mid,None);
    let path=writer.path.clone();drop(writer);
    locust_core::ledger_write::append_host_failure(&path,"runtime-transport-failed","The sample connection closed.","2026-11-01T00:00:00Z").unwrap();
    let owner=RoomCheckedOwner::new(Ok(vec![]));
    let rt=open_checked_room(&store,&dirs.0,&id,mid,owner);
    assert_eq!(node(&rt,&format!("room-answer-phase-{post}-tm_codec")).text.as_deref(),Some("failed"));
    assert!(has_in(&rt,&format!("room-answer-{post}-tm_codec"),"The sample connection closed."));
    assert!(rt.find(&format!("room-answer-build-{post}-tm_codec")).is_none());
}
#[test]
fn job259_room_missing_ledger_uses_checked_owner_and_stops_polling_when_absent(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_missing";
    let(id,post,writer)=room_checked_record(&store,mid,None);
    let path=writer.path.clone();drop(writer);std::fs::remove_file(&path).unwrap();
    let owner=RoomCheckedOwner::new(Ok(vec![mid.into()]));
    let mut rt=open_checked_room(&store,&dirs.0,&id,mid,owner.clone());
    assert_eq!(rt.state.rooms.transcripts[mid].phase,"running");
    assert!(node(&rt,&format!("room-answer-phase-{post}-tm_codec")).text.as_deref().is_some_and(|words|words.starts_with("asked · ")),
        "a silent but exactly live answer is shown as asked with its running clock");
    assert!(!path.exists());
    *owner.answer.lock().unwrap()=Ok(vec![]);
    refresh_checked_room(&mut rt);
    assert_eq!(node(&rt,&format!("room-answer-phase-{post}-tm_codec")).text.as_deref(),Some("unknown"));
    assert!(rt.find(&format!("room-answer-build-{post}-tm_codec")).is_none());
    assert!(rt.find(&format!("room-answer-merge-{post}-tm_codec")).is_none());
    assert_eq!(node(&rt,&format!("room-posthead-face-{post}-tm_codec")).label.as_deref(),Some("Codec, unknown"));
    assert!(rt.state.rooms.records[mid].meta.is_none());
    // Make the next usual refresh due and let the actual window poll decide.
    let before=owner.calls.load(std::sync::atomic::Ordering::SeqCst);
    rt.update(|s,tx|{
        s.rooms.last_refresh=std::time::Instant::now().checked_sub(Duration::from_secs(2));
        crate::room_screen::poll(s,tx);
        assert!(!s.rooms.load_job.is_pending(),"a missing ledger with no live owner must not keep polling");
    });
    assert_eq!(owner.calls.load(std::sync::atomic::Ordering::SeqCst),before);
    assert!(!path.exists(),"checking a missing record does not create a new one");
}

#[test]
fn job259_room_a_foreign_ledger_cannot_supply_words_or_an_ending(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_foreign";
    let(id,post,writer)=room_checked_record(&store,mid,None);
    let path=writer.path.clone();drop(writer);
    let foreign="m_another_sample";
    let mut other=locust_core::ledger_write::LedgerWriter::create(&store,foreign,FIRST,"synthetic-model","codex").unwrap();
    other.append("message.delta",json!({"itemId":"other","text":"Another mission's words.","operation":"replace","final":true}),Some(foreign)).unwrap();
    other.append("run.completed",json!({}),Some(foreign)).unwrap();
    let other_path=other.path.clone();drop(other);std::fs::copy(other_path,path).unwrap();
    let owner=RoomCheckedOwner::new(Ok(vec![]));
    let rt=open_checked_room(&store,&dirs.0,&id,mid,owner);
    assert_eq!(node(&rt,&format!("room-answer-phase-{post}-tm_codec")).text.as_deref(),Some("unknown"));
    assert!(!has_in(&rt,&format!("room-answer-{post}-tm_codec"),"Another mission's words."));
    assert!(rt.state.rooms.records[mid].meta.is_none());
    assert!(rt.find(&format!("room-answer-build-{post}-tm_codec")).is_none());
}

#[test]
fn job259_room_a_damaged_tail_cannot_establish_that_its_earlier_end_is_final(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_damaged_tail";
    let(id,post,mut writer)=room_checked_record(&store,mid,Some("The valid prefix's words."));
    writer.append("run.completed",json!({}),Some(mid)).unwrap();
    let path=writer.path.clone();drop(writer);
    std::io::Write::write_all(&mut std::fs::OpenOptions::new().append(true).open(path).unwrap(),b"{broken\n").unwrap();
    let owner=RoomCheckedOwner::new(Ok(vec![]));
    let rt=open_checked_room(&store,&dirs.0,&id,mid,owner);
    assert_eq!(node(&rt,&format!("room-answer-phase-{post}-tm_codec")).text.as_deref(),Some("unknown"));
    assert!(has_in(&rt,&format!("room-answer-{post}-tm_codec"),"The valid prefix's words."));
    assert!(rt.state.rooms.records[mid].meta.is_none());
    assert!(rt.find(&format!("room-answer-build-{post}-tm_codec")).is_none());
}

#[test]
fn job259_room_checked_read_held_before_rename_cannot_put_the_old_name_back(){
    let(dirs,store,_hook)=room_setup();let mid="m_room_checked_old_snapshot";
    let(id,_post,_writer)=room_checked_record(&store,mid,Some("Running sample."));
    let owner=RoomCheckedOwner::new(Ok(vec![mid.into()]));
    let mut rt=open_checked_room(&store,&dirs.0,&id,mid,owner.clone());
    assert!(has_in(&rt,"room-header",NAME));
    let (entered,see_entered)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    let (done,see_done)=std::sync::mpsc::channel();
    *owner.during_read.lock().unwrap()=Some(Box::new(move||{
        entered.send(()).unwrap();held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    rt.update(|s,_|{
        s.rooms.last_refresh=Some(std::time::Instant::now());
        s.rooms.load_job.set_waker(std::sync::Arc::new(move||{let _=done.send(());}));
        crate::room_screen::refresh(s);
    });
    see_entered.recv_timeout(Duration::from_secs(8)).expect("the old room-file read is held at its checked owner query");
    opened_rename(&mut rt);
    replace_focused(&mut rt,"room-rename-input",RENAMED);
    type_key(&mut rt,Key::Enter);
    read_after(&mut rt,&store,RENAMED);
    assert!(rt.state.rooms.load_job.is_pending(),"the later rename landed while the older query was held");
    release.send(()).unwrap();
    see_done.recv_timeout(Duration::from_secs(8)).expect("the old checked receipt landed");
    rt.update(|s,tx|{s.rooms.last_refresh=Some(std::time::Instant::now());crate::room_screen::poll(s,tx);});
    settle(&mut rt);
    assert_eq!(room_read(&store).name,RENAMED);
    assert!(has_in(&rt,"room-header",RENAMED),"an older snapshot cannot put the old name back after a deliberate rename");
}
