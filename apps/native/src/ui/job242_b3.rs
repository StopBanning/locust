//! Job242 whole mounted tasks 15, 17, 18, 19. Only local fixtures.
use super::*;

struct Profile { dirs: Dirs, store: Store }
impl Profile {
    fn new() -> Self {
        let root=std::env::temp_dir().join(format!("locust-job242-b3-{}-{}",std::process::id(),TEMP_ID.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        let store=Store::new(root.join("native"),root.join("electron")).unwrap();
        let row=json!({"teammateId":"tm_codec","name":"Codec","hue":"teal","role":"Code & Migrations","createdAt":"2026-10-01T00:00:00Z","folder":root.join("work"),"route":{"runtime":"codex","model":"synthetic-model","mode":"ask"}});
        assert!(locust_core::people::parsed_teammate(&row).is_some());
        store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[row],"missionOwners":{},"settings":{}})).unwrap();
        Self{dirs:Dirs(root),store}
    }
}
fn words(rt:&Runtime<State>,want:&str)->bool {rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some(want))}
fn field(rt:&Runtime<State>,key:&str)->bool{rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref()==Some(key)&&e.focused)}
fn key(rt:&mut Runtime<State>,key:Key,mods:rune::Mods){rt.key(KeyEvent{key,mods});rt.frame(0.05);}
fn command(rt:&mut Runtime<State>,c:char){key(rt,Key::Command(c),rune::Mods{cmd:true,logo:true,..Default::default()});settle(rt);}
fn keyboard_press(rt:&mut Runtime<State>,target:&str){
    rt.set_tab_visits_controls(true);
    for _ in 0..120{
        if field(rt,target){key(rt,Key::Text(" ".into()),Default::default());settle(rt);return;}
        key(rt,Key::Tab,Default::default());
    }
    panic!("keyboard could not reach {target}");
}
fn act(rt:&mut Runtime<State>,target:&str,keyboard:bool){if keyboard{keyboard_press(rt,target)}else{click_into_view(rt,target)}}
fn settings_page(rt:&mut Runtime<State>,page:&str,keyboard:bool){
    if keyboard{command(rt,'3')}else{click(rt,"sidebar-footer-settings")};
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Settings));
    act(rt,&format!("settings-nav-{page}"),keyboard);
    assert_eq!(rt.state.settings_panel.page,crate::settings_pages::SettingsPageId::from_str(page));
}
#[inline(never)]
fn state(p:&Profile, demo:bool)->State{
    let mut s=State::default();s.data=Some(p.store.clone());s.demo=demo;s.browser.initialized=true;s.engine=Some(Kind::Native);s.layout_pref="wide".into();
    s.org=crate::org::load_org(&p.store);s.home.folder_path=Some(p.dirs.0.join("work").to_string_lossy().into_owned());
    crate::composer_wiring::load_startup_appearance(&mut s,&p.store,"darwin");s.settings_panel.settings=locust_core::workspace_settings::load(&p.store).unwrap();
    // A fresh window reads the saved owner and user preferences before drawing.
    apply_team(&mut s,vec![teammate(&p.dirs.0,"ask")]);
    crate::pages::show(&mut s,crate::pages::Page::Home);s
}
#[inline(never)]
fn mounted(p:&Profile,demo:bool,size:(f32,f32),still:bool)->Box<Runtime<State>>{
    let mut rt=Box::new(Runtime::new(state(p,demo),crate::view,size,Env::new(true,1.)));rt.on_key=Some(crate::on_key);rt.set_system_reduced_motion(still);rt.frame(0.0);rt
}

// A real Scout look runs the installed local stand-in against one failed
// check, then its resulting card's Change it first puts the draft in the
// right person's composer and removes the card from disk.
#[test]
fn job242_b3_task15_look_now_then_use_the_generated_scout_card(){
    for keyboard in [false,true]{
        let p=Profile::new();let _host=native::hooks::install(p.store.clone(),fake("m1-app-server.py","cards-scout-fix"));
        let folder=p.dirs.0.join("work");std::fs::write(folder.join("answer.txt"),"41\n").unwrap();
        let roster=json!({"schemaVersion":1,"teammates":[
            {"teammateId":"tm_scout","name":"Scout","hue":"teal","role":"Custom","roleTitle":"Keeps watch","createdAt":"2026-10-01T00:00:00Z","folder":folder,"route":{"runtime":"codex","model":"synthetic-model","mode":"ask"}},
            {"teammateId":"tm_wren","name":"Wren","hue":"lime","role":"Code & Migrations","createdAt":"2026-10-01T00:00:00Z","folder":folder,"route":{"runtime":"codex","model":"synthetic-model","mode":"accept-edits"}}],"missionOwners":{},"settings":{}});
        assert!(roster["teammates"].as_array().unwrap().iter().all(|x|locust_core::people::parsed_teammate(x).is_some()));
        p.store.save_json("teammates.json",&roster).unwrap();
        p.store.save_json("scout.json",&json!({"settings":{"on":true,"teammateId":"tm_scout","watches":{"comments":false,"github":false,"teammates":false,"check":true},"fixes":{"on":false}},"cards":[]})).unwrap();
        let mut prefs=locust_core::workspace_settings::load(&p.store).unwrap();prefs.check_commands.insert(locust_core::workspace_settings::workspace_id_for(&folder),"grep -q 42 answer.txt".into());locust_core::workspace_settings::save(&p.store,&prefs).unwrap();
        let mut rt=mounted(&p,false,(1400.,900.),false);
        rt.update(|s,_|{let mut scout=teammate(&p.dirs.0,"ask");scout.id="tm_scout".into();scout.name="Scout".into();let mut wren=teammate(&p.dirs.0,"accept-edits");wren.id="tm_wren".into();wren.name="Wren".into();apply_team(s,vec![scout,wren]);});
        pump(&mut rt,"Scout's reading",|s|s.scout.host.is_some()&&s.scout.state.as_ref().is_some_and(|st|st.settings.on));
        rt.state.scout.host.as_ref().unwrap().deps.set_folder(Some(folder.clone()));settle(&mut rt);
        act(&mut rt,"scout-look-now",keyboard);
        pump(&mut rt,"generated Scout draft card",|s|s.scout.state.as_ref().is_some_and(|st|st.cards.iter().any(|c|c.fact.draft.is_some())));
        let card=rt.state.scout.state.as_ref().unwrap().cards.iter().find(|c|c.fact.draft.is_some()).unwrap();
        let id=card.card_id.clone();let message=card.fact.draft.as_ref().unwrap().message.clone();assert_eq!(message,"Fix answer.txt so grep passes.");
        settle(&mut rt);assert!(rt.find(&format!("scout-card-{id}")).is_some());
        let key=format!("scout-draft-{id}");act(&mut rt,&key,keyboard);
        pump(&mut rt,"card handed to the actual composer",|s|s.draft.text==message && s.scout.state.as_ref().is_some_and(|st|!st.cards.iter().any(|c|c.card_id==id)));
        settle(&mut rt);assert!(field(&rt,"composer"));assert_eq!(rt.state.teammates[rt.state.selected].id,"tm_wren");
        let saved:Value=serde_json::from_str(&std::fs::read_to_string(p.store.root().join("scout.json")).unwrap()).unwrap();
        assert!(!saved["cards"].as_array().unwrap().iter().any(|c|c["cardId"]==id));assert_eq!(std::fs::read_to_string(folder.join("answer.txt")).unwrap(),"41\n");
    }
}

#[test]
fn job242_b3_task17_backup_restore_from_mounted_settings_then_read_back(){
    for keyboard in [false,true]{
        let p=Profile::new();let _hook=native::hooks::install(p.store.clone(),None);let parent=p.dirs.0.join("backups");std::fs::create_dir_all(&parent).unwrap();
        let original=std::fs::read_to_string(p.store.root().join("teammates.json")).unwrap();
        let id=if keyboard{"mission_backup_keys"}else{"mission_backup_pointer"};
        write_synthetic_turn(&p.store.ledger_dir().unwrap(),id,None,"Made-up backup prompt","Made-up backup reply",None,"2026-10-02T09:00:00.000Z");
        let mut rt=mounted(&p,false,(1400.,900.),false);settings_page(&mut rt,"privacy",keyboard);
        pump(&mut rt,"privacy receipts",|s|s.settings_panel.privacy.trash.held.is_some());
        act(&mut rt,"backup-choose",keyboard);assert_eq!(rt.file_dialog().unwrap().0,rune::FileDialogKind::Folder);rt.resolve_file_dialog(Some(parent.clone())).unwrap();rt.frame(0.0);crate::backup_section::finish_privacy_test_work(&mut rt.state);rt.invalidate();settle(&mut rt);
        assert!(text_in(&rt,"backup-done").join(" ").contains("Backed up 1 teammate and 1 conversation"));
        let backup=std::fs::read_dir(&parent).unwrap().flatten().map(|e|e.path()).find(|p|p.is_dir()).unwrap();
        let mut changed:Value=serde_json::from_str(&original).unwrap();changed["teammates"][0]["name"]=json!("Replacement fixture");p.store.save_json("teammates.json",&changed).unwrap();
        act(&mut rt,"backup-restore-choose",keyboard);assert_eq!(rt.file_dialog().unwrap().0,rune::FileDialogKind::Folder);rt.resolve_file_dialog(Some(backup)).unwrap();rt.frame(0.0);crate::backup_section::finish_privacy_test_work(&mut rt.state);rt.invalidate();settle(&mut rt);
        assert!(text_in(&rt,"backup-preview").join(" ").contains("1 teammate and 1 conversation"));
        act(&mut rt,"backup-restore-confirm",keyboard);crate::backup_section::finish_privacy_test_work(&mut rt.state);rt.invalidate();settle(&mut rt);
        assert!(rt.find("backup-restarting").is_some());assert!(p.store.root().join(locust_core::profile_backup::PENDING_RESTORE_FILE).exists());drop(rt);
        let outcome=locust_core::profile_backup::apply_pending_restore(p.store.root(),env!("CARGO_PKG_VERSION"),chrono::Local::now()).unwrap();assert!(outcome.ok);
        let restored:Value=serde_json::from_str(&std::fs::read_to_string(p.store.root().join("teammates.json")).unwrap()).unwrap();assert_eq!(restored,serde_json::from_str::<Value>(&original).unwrap());
        let aside=PathBuf::from(outcome.aside.unwrap());let held:Value=serde_json::from_str(&std::fs::read_to_string(aside.join("teammates.json")).unwrap()).unwrap();assert_eq!(held,changed);
        assert!(std::fs::read_to_string(p.store.ledger_dir().unwrap().join(format!("{id}.jsonl"))).unwrap().contains("Made-up backup reply"));
    }
}

#[test]
fn job242_b3_task19_a_damaged_group_file_is_said_and_the_healthy_thread_is_usable(){
    for keyboard in [false,true]{
        let p=Profile::new();let _hook=native::hooks::install(p.store.clone(),fake("m1-app-server.py","success"));let id=if keyboard{"mission_damage_keys"}else{"mission_damage_pointer"};
        write_synthetic_turn(&p.store.ledger_dir().unwrap(),id,None,"Healthy prompt","Healthy reply",None,"2026-10-02T09:00:00.000Z");locust_core::people::record_owner(&p.store,id,"tm_codec").unwrap();
        let damaged=p.store.root().join("groups.json");std::fs::write(&damaged,b"{broken").unwrap();
        let mut rt=mounted(&p,false,(1120.,720.),true);rt.update(|s,_|refresh_recent(s));
        pump(&mut rt,"healthy row still loads",|s|s.recent.iter().any(|r|r.id==id));settle(&mut rt);
        assert!(words(&rt,"Groups could not be read — everything is listed ungrouped."));assert!(words(&rt,"Nothing is saved over the file until it reads again."));
        act(&mut rt,&format!("conversation-open-{id}"),keyboard);pump(&mut rt,"healthy conversation",|s|s.ledger.as_ref().is_some_and(|p|!p.loading&&p.snapshot.tip==id));settle(&mut rt);
        assert!(words(&rt,"Healthy reply"));if keyboard{rt.set_tab_visits_controls(true);for _ in 0..120 {if field(&rt,"composer"){break;}key(&mut rt,Key::Tab,Default::default());}}else{click(&mut rt,"composer")}
        assert!(field(&rt,"composer"));rt.paste("New unsent words");settle(&mut rt);assert_eq!(rt.state.draft.text,"New unsent words");assert_eq!(std::fs::read(&damaged).unwrap(),b"{broken");
    }
}
