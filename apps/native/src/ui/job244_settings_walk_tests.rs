//! Actual settings categories and local preferences through one mounted
//! window. Never start an account, connector, provider, update or backup.
use super::*;
use crate::settings_pages::SettingsPageId;
use std::{path::PathBuf,sync::atomic::{AtomicUsize,Ordering}};
use rune::{Runtime,Env};

struct Profile {root:PathBuf,store:crate::store::Store}
impl Profile{
    fn new()->Self{
        static NEXT:AtomicUsize=AtomicUsize::new(0);
        let root=std::env::temp_dir().join(format!("locust-job244-settings-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        let store=crate::store::Store::new(root.join("native"),root.join("electron")).unwrap();
        let folder=root.join("work");
        store.save_json("teammates.json",&serde_json::json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_settings","name":"Sample teammate","role":"Code & Migrations","hue":"teal","createdAt":"2026-11-01T00:00:00Z","route":{"runtime":"codex","model":"synthetic-model","mode":"ask"},"folder":folder}],"missionOwners":{},"settings":{}})).unwrap();
        workspace_settings::save_theme(&store,ThemeChoice::Dark).unwrap();
        Self{root,store}
    }
}
impl Drop for Profile{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}
#[inline(never)]
fn loaded(profile:&Profile,page:SettingsPageId)->State{
    let mut s=State::default();
    s.data=Some(profile.store.clone());
    s.demo=true;
    s.browser.initialized=true;
    s.home.folder_path=Some(profile.root.join("work").to_string_lossy().into_owned());
    // As at startup: the saved local preferences are read, not patched to
    // the test's desired values.
    crate::composer_wiring::load_startup_appearance(&mut s,&profile.store,"darwin");
    s.settings_panel.settings=workspace_settings::load(&profile.store).unwrap();
    s.layout_pref=s.settings_panel.settings.layout.clone();
    crate::pages::show(&mut s,crate::pages::Page::Settings);
    s.settings_panel.page=Some(page);
    s.settings_panel.landed=(Some(page),None);
    s
}
#[inline(never)]
fn window(profile:&Profile,page:SettingsPageId)->Box<Runtime<State>>{
    let mut rt=Box::new(Runtime::with_text(loaded(profile,page),crate::view,(1400.,3300.),Env::new(true,1.),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(0.0);
    rt
}
fn settle(rt:&mut Runtime<State>){for _ in 0..12{rt.frame(0.05);}}
fn node(rt:&Runtime<State>,key:&str)->rune::ElementInfo{
    rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap_or_else(||panic!("not drawn: {key}"))
}
fn press(rt:&mut Runtime<State>,key:&str){
    settle(rt);
    let (x,y)=rt.find(key).unwrap_or_else(||panic!("not drawn: {key}"));
    rt.pointer_down(x,y);rt.pointer_up(x,y);settle(rt);
    // The existing ordered writer: no fabricated success and no sleeps.
    finish_io_test(&mut rt.state);
    rt.invalidate();settle(rt);
}
fn pane_has(rt:&Runtime<State>,words:&str)->bool{
    let path=node(rt,"settings-pane").path;
    rt.elements().iter().any(|e|!e.exiting&&e.path.starts_with(&(path.clone()+"/"))&&e.text.as_deref()==Some(words))
}
fn chosen(rt:&Runtime<State>,key:&str){
    fn find<'a>(root:&'a serde_json::Value,key:&str)->Option<&'a serde_json::Value>{
        if root["key"]==key{return Some(root)}
        root["children"].as_array()?.iter().find_map(|item|find(item,key))
    }
    let tree=rt.accessibility_json();
    let e=find(&tree,key).unwrap_or_else(||panic!("not announced: {key}"));
    assert!(e["states"].as_array().is_some_and(|states|states.iter().any(|s|s=="checked")),"{key} isn't shown chosen: {e}");
}
fn page(rt:&mut Runtime<State>,id:&str){
    press(rt,&format!("settings-nav-{id}"));
    assert_eq!(rt.state.settings_panel.page,SettingsPageId::from_str(id));
}

// Electron settingsPages.ts lists every actual nav entry; Screens.tsx:
// 2004–2065 opens the selected page. Cloud off is the recorded native
// difference. Every entry has real pane content, not only a selected flag.
#[test]
fn job244_b_settings_each_category_opens_its_actual_pane(){
    let p=Profile::new();
    let mut rt=window(&p,SettingsPageId::App);
    let expected=[
        ("app","General","Startup"),
        ("chat","Chat","Your commands"),
        ("appearance","Appearance","Reply text size"),
        ("privacy","Privacy & data","Privacy & local data"),
        ("teammates","Teammates","Auto mode"),
        ("memory","Memory","What your team remembers"),
        ("relay","Between teammates","Between teammates"),
        ("runtimes","AI agents","AI agents & accounts"),
        ("models","Your own models","Your own models"),
        ("connectors","Connectors","GitHub"),
        ("cloud","Cloud computers","Cloud computers"),
        ("workspace","Project folder","Project folder"),
        ("whatsnew","What's new","Changelog"),
    ];
    let all=rt.elements();
    let nav=all.iter().filter(|e|!e.exiting&&e.role=="button"&&e.key.as_deref().is_some_and(|k|k.starts_with("settings-nav-")))
        .map(|e|e.label.as_deref().unwrap_or("")).collect::<Vec<_>>();
    assert_eq!(nav,expected.iter().map(|(_,label,_)|*label).collect::<Vec<_>>());
    for (id,label,heading) in expected{
        page(&mut rt,id);
        let nav=node(&rt,&format!("settings-nav-{id}"));
        assert_eq!(nav.label.as_deref(),Some(label));
        assert_eq!(nav.fill,crate::look::controls::Look::new(true).c("bg-selected"));
        assert!(pane_has(&rt,heading),"category {id} lacks its actual pane heading {heading}");
    }
}

// Cross-category settings receipts. The selected values are pressed, kept
// on disk, survive a brand-new window and are used by the ordinary brief.
#[test]
fn job244_b_settings_local_preferences_survive_categories_and_reopen(){
    let p=Profile::new();
    let mut rt=window(&p,SettingsPageId::Teammates);
    let brief=||locust_core::people::turn_brief(&p.store,"tm_settings",&p.root.join("work"),"Read the sample.",None,Some("codex"),&[],0).unwrap().0;
    assert!(brief().contains("KEEP A TODO LIST"),"default plan reaches real briefing");
    press(&mut rt,"settings-plans");
    assert!(pane_has(&rt,PLANS_OFF));
    assert!(!workspace_settings::load(&p.store).unwrap().keep_a_todo_list);
    assert!(!brief().contains("KEEP A TODO LIST"),"the actual brief stops asking");
    press(&mut rt,"settings-auto-mode");
    assert!(pane_has(&rt,AUTO_ON));
    press(&mut rt,"settings-own-skills");
    assert!(pane_has(&rt,OWN_SKILLS_ON));
    let saved=workspace_settings::load(&p.store).unwrap();
    assert!(saved.auto_mode&&saved.claude_own_skills&&!saved.keep_a_todo_list);

    page(&mut rt,"memory");
    press(&mut rt,"settings-memory-mode-off");chosen(&rt,"settings-memory-mode-off");
    assert_eq!(workspace_settings::load(&p.store).unwrap().memory_mode,"off");
    page(&mut rt,"relay");
    press(&mut rt,"settings-relay-interrupt");
    press(&mut rt,"settings-relay-cap-4");chosen(&rt,"settings-relay-cap-4");
    let saved=workspace_settings::load(&p.store).unwrap();
    assert!(saved.relay&&saved.interrupt);assert_eq!(saved.relay_hop_cap,4);
    press(&mut rt,"settings-relay-auto");
    assert!(!node(&rt,"settings-relay-interrupt").focusable&&!node(&rt,"settings-relay-cap-8").focusable);
    press(&mut rt,"settings-relay-cap-8");
    let saved=workspace_settings::load(&p.store).unwrap();
    assert!(!saved.relay&&saved.interrupt&&saved.relay_hop_cap==4,"disabled press writes nothing");
    press(&mut rt,"settings-relay-auto");

    page(&mut rt,"appearance");
    for control in ["settings-reply-size-largest","settings-reply-font-atkinson","settings-code-font-jetbrains",
        "settings-terminal-faces-off","settings-plush-on","settings-send-metal-gold","settings-send-strength-subtle",
        "settings-send-motion-always","settings-send-bend-on","settings-boot-screen-subtle"]{
        press(&mut rt,control);chosen(&rt,control);
    }
    // Layout is last in the wide window; it really changes the next view.
    press(&mut rt,"settings-sidebar-compact");chosen(&rt,"settings-sidebar-compact");
    press(&mut rt,"settings-theme-light");chosen(&rt,"settings-theme-light");
    let saved=workspace_settings::load(&p.store).unwrap();
    assert_eq!(saved.reply_size,"largest");assert_eq!(saved.reply_font,"atkinson");assert_eq!(saved.code_font,"jetbrains");
    assert!(!saved.terminal_faces&&saved.plush&&saved.metal_bend);
    assert_eq!(saved.layout,"compact");assert_eq!(saved.tube,"subtle");
    assert_eq!((saved.metal.as_str(),saved.metal_strength.as_str(),saved.metal_motion.as_str()),("gold","subtle","always"));
    assert_eq!(workspace_settings::load_theme(&p.store),ThemeChoice::Light);
    assert!(saved.relay&&saved.interrupt&&saved.relay_hop_cap==4&&saved.auto_mode&&saved.claude_own_skills&&!saved.keep_a_todo_list&&saved.memory_mode=="off");
    drop(rt);
    let mut fresh=window(&p,SettingsPageId::Appearance);
    for key in ["settings-reply-size-largest","settings-reply-font-atkinson","settings-code-font-jetbrains",
        "settings-terminal-faces-off","settings-plush-on","settings-sidebar-compact","settings-send-metal-gold",
        "settings-send-strength-subtle","settings-send-motion-always","settings-send-bend-on","settings-boot-screen-subtle","settings-theme-light"]{
        chosen(&fresh,key);
    }
    assert_eq!(fresh.state.appearance,Some(false));
    assert_eq!(fresh.state.layout_pref,"compact");
    page(&mut fresh,"memory");chosen(&fresh,"settings-memory-mode-off");
    page(&mut fresh,"relay");chosen(&fresh,"settings-relay-cap-4");
    chosen(&fresh,"settings-relay-auto");chosen(&fresh,"settings-relay-interrupt");
    page(&mut fresh,"teammates");
    assert!(pane_has(&fresh,PLANS_OFF)&&pane_has(&fresh,AUTO_ON)&&pane_has(&fresh,OWN_SKILLS_ON));
    assert!(!brief().contains("KEEP A TODO LIST"));
}

// Electron CheckAfterEditsRow on Screens.tsx:2185–2194: the editor saves
// the folder's command and its optional fix limit. A fresh native window
// must read the saved entry, while the next real turn reads the same key.
#[test]
fn job246_project_check_and_fix_receipt_reopen_and_reach_the_turn_reader(){
    let p=Profile::new();
    let ws=workspace_settings::workspace_id_for(&p.root.join("work"));
    let other=p.root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let other_ws=workspace_settings::workspace_id_for(&other);
    workspace_settings::write_settings(&p.store,&serde_json::json!({
        "checkCommands":{(other_ws.clone()):"make check"},"checkFixes":{(other_ws.clone()):1},
        "memoryMode":"off","replySize":"large"
    })).unwrap();
    let mut rt=window(&p,SettingsPageId::Workspace);
    // The actual input's paste and actual Save, not direct draft assignment.
    press(&mut rt,"settings-check-command");
    rt.paste("cargo test");
    settle(&mut rt);
    press(&mut rt,"settings-check-save");
    assert_eq!(locust_core::edit_check::check_command_for(&p.store,Some(&ws)).as_deref(),Some("cargo test"));
    press(&mut rt,"settings-check-fix-on");
    press(&mut rt,"settings-check-fix-3");
    assert_eq!(locust_core::edit_check::most_fixes_for(&p.store,Some(&ws)),Some(3));
    assert_eq!(locust_core::edit_check::check_command_for(&p.store,Some(&other_ws)).as_deref(),Some("make check"));
    assert_eq!(locust_core::edit_check::most_fixes_for(&p.store,Some(&other_ws)),Some(1));
    drop(rt);
    let mut fresh=window(&p,SettingsPageId::Workspace);
    // The ordinary ordered Settings read fills the editor from disk.
    fresh.update(|s,_|settings_io::reload(s));
    finish_io_test(&mut fresh.state);fresh.invalidate();settle(&mut fresh);
    assert!(!node(&fresh,"settings-check-save").focusable,"the kept command is already in the fresh editor");
    assert_eq!(node(&fresh,"settings-check-fix-3").label.as_deref(),Some("3 fixes, chosen"));
    fn field<'a>(tree:&'a serde_json::Value)->Option<&'a serde_json::Value>{
        if tree["key"]=="settings-check-command"{return Some(tree)}
        tree["children"].as_array()?.iter().find_map(field)
    }
    assert_eq!(field(&fresh.accessibility_json()).unwrap()["value"],"cargo test");
    press(&mut fresh,"settings-check-fix-off");
    assert_eq!(locust_core::edit_check::most_fixes_for(&p.store,Some(&ws)),None);
    assert_eq!(locust_core::edit_check::most_fixes_for(&p.store,Some(&other_ws)),Some(1));
    let saved=workspace_settings::load(&p.store).unwrap();
    assert_eq!(saved.memory_mode,"off");assert_eq!(saved.reply_size,"large");
}

// A hand-edited older settings bag and another window's more recent write
// must survive a stale window's one-field preference press. The parser
// defaults malformed values, not the whole bag. Electron teammate-store.ts
// parsedSettings/writeSettings is the matching persisted authority.
#[test]
fn job246_an_older_hand_edited_profile_and_a_second_window_keep_unrelated_choices(){
    let p=Profile::new();
    let mut team=locust_core::people::team(&p.store).unwrap();
    team["settings"]=serde_json::json!({
        "relay":false,"relayHopCap":99,"keepATodoList":false,"replySize":"made-up-size",
        "memoryMode":"off","codeFont":"paper","futurePreference":{"kept":17}
    });
    p.store.save_json("teammates.json",&team).unwrap();
    let mut stale=window(&p,SettingsPageId::Teammates);
    assert!(pane_has(&stale,PLANS_OFF));
    page(&mut stale,"appearance");chosen(&stale,"settings-reply-size-standard");chosen(&stale,"settings-code-font-paper");
    page(&mut stale,"teammates");
    let mut other=window(&p,SettingsPageId::Memory);
    chosen(&other,"settings-memory-mode-off");
    press(&mut other,"settings-memory-mode-ask");
    assert_eq!(workspace_settings::load(&p.store).unwrap().memory_mode,"ask");
    drop(other);
    // This is still the first window's old printed choice. Its press may
    // not copy back Off from the first read and lose the second window's Ask.
    press(&mut stale,"settings-plans");
    assert!(pane_has(&stale,PLANS_ON));
    let saved=workspace_settings::load(&p.store).unwrap();
    assert_eq!(saved.memory_mode,"ask");assert!(saved.keep_a_todo_list);
    assert!(!saved.relay);assert_eq!(saved.reply_size,"standard");assert_eq!(saved.code_font,"paper");
    assert_eq!(locust_core::people::team(&p.store).unwrap()["settings"]["futurePreference"]["kept"],17);
    drop(stale);
    let mut fresh=window(&p,SettingsPageId::Memory);
    chosen(&fresh,"settings-memory-mode-ask");
    page(&mut fresh,"appearance");chosen(&fresh,"settings-reply-size-standard");chosen(&fresh,"settings-code-font-paper");
    page(&mut fresh,"teammates");assert!(pane_has(&fresh,PLANS_ON));
    let brief=locust_core::people::turn_brief(&p.store,"tm_settings",&p.root.join("work"),"Read the sample.",None,Some("codex"),&[],0).unwrap().0;
    assert!(brief.contains("KEEP A TODO LIST"));
}

// A damaged per-folder settings map is not permission to replace it with
// the newly typed command. Keep both the person's draft and other choices.
#[test]
fn job246_a_damaged_check_map_refuses_save_without_losing_the_draft_or_other_preferences(){
    let p=Profile::new();
    let mut team=locust_core::people::team(&p.store).unwrap();
    team["settings"]=serde_json::json!({"checkCommands":"not a map","memoryMode":"off","replySize":"largest"});
    p.store.save_json("teammates.json",&team).unwrap();
    let mut rt=window(&p,SettingsPageId::Workspace);
    press(&mut rt,"settings-check-command");
    rt.paste("cargo test");
    settle(&mut rt);
    press(&mut rt,"settings-check-save");
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some("The folder’s check settings could not be read.")));
    assert!(node(&rt,"settings-check-save").focusable,"the typed but unsaved command stays available");
    let saved=locust_core::people::team(&p.store).unwrap();
    assert_eq!(saved["settings"]["checkCommands"],"not a map");
    assert_eq!(saved["settings"]["memoryMode"],"off");
    assert_eq!(saved["settings"]["replySize"],"largest");
    let ws=workspace_settings::workspace_id_for(&p.root.join("work"));
    assert_eq!(locust_core::edit_check::check_command_for(&p.store,Some(&ws)),None);
}

// The two Startup switches deliberately differ on failure. Electron
// App.tsx:9754–9756 reverses a refused background write, while
// main/index.ts:3215–3224 retains Stay awake for this run only.
#[test]
fn job246_startup_refused_background_and_session_awake_have_different_receipts(){
    use locust_core::keep_awake;
    let p=Profile::new();
    let background=p.store.root().join(keep_awake::BACKGROUND_FILE);
    let awake=p.store.root().join(keep_awake::AWAKE_FILE);
    // Directories at the receipt names deterministically refuse rename,
    // even under a privileged test runner; no real OS setting is touched.
    std::fs::create_dir_all(&background).unwrap();
    std::fs::create_dir_all(&awake).unwrap();
    let mut rt=window(&p,SettingsPageId::App);
    press(&mut rt,"settings-keep-running");
    fn checked(tree:&serde_json::Value,key:&str)->Option<bool>{
        if tree["key"]==key{
            return Some(tree["states"].as_array().is_some_and(|states|states.iter().any(|state|state=="checked")))
        }
        tree["children"].as_array()?.iter().find_map(|child|checked(child,key))
    }
    assert_eq!(checked(&rt.accessibility_json(),"settings-keep-running"),Some(false));
    assert!(!keep_awake::read_keep_running(&background));
    press(&mut rt,"settings-stay-awake");
    assert_eq!(checked(&rt.accessibility_json(),"settings-stay-awake"),Some(true));
    assert!(pane_has(&rt,crate::quit_guard_dialog::STAY_AWAKE_LEAVES));
    assert!(!keep_awake::read_stay_awake(&awake));
    drop(rt);
    std::fs::remove_dir(&background).unwrap();
    std::fs::remove_dir(&awake).unwrap();
    let mut fresh=window(&p,SettingsPageId::App);
    fresh.update(|s,_|settings_io::reload(s));
    finish_io_test(&mut fresh.state);fresh.invalidate();settle(&mut fresh);
    assert_eq!(checked(&fresh.accessibility_json(),"settings-keep-running"),Some(false));
    assert_eq!(checked(&fresh.accessibility_json(),"settings-stay-awake"),Some(false));
    press(&mut fresh,"settings-keep-running");
    press(&mut fresh,"settings-stay-awake");
    assert!(keep_awake::read_keep_running(&background));
    assert!(keep_awake::read_stay_awake(&awake));
    drop(fresh);
    let mut again=window(&p,SettingsPageId::App);
    again.update(|s,_|settings_io::reload(s));
    finish_io_test(&mut again.state);again.invalidate();settle(&mut again);
    assert_eq!(checked(&again.accessibility_json(),"settings-keep-running"),Some(true));
    assert_eq!(checked(&again.accessibility_json(),"settings-stay-awake"),Some(true));
    assert!(pane_has(&again,crate::quit_guard_dialog::STAY_AWAKE_LEAVES));
}

// App.tsx:1841–1861 reads workspace settings again when the app is looked at.
// The existing native Settings read must land on both the chosen row and
// the actual sidebar, not merely on a second Settings-only string.
#[test]
fn job246_another_windows_sidebar_choice_lands_in_the_open_window(){
    let p=Profile::new();
    workspace_settings::write_settings(&p.store,&serde_json::json!({"layout":"wide","memoryMode":"off"})).unwrap();
    let mut rt=window(&p,SettingsPageId::Appearance);
    chosen(&rt,"settings-sidebar-wide");
    assert!(rt.find("sidebar").is_some()&&rt.find("rail").is_none());
    let mut another=window(&p,SettingsPageId::Appearance);
    press(&mut another,"settings-sidebar-compact");
    chosen(&another,"settings-sidebar-compact");
    assert!(another.find("rail").is_some()&&another.find("sidebar").is_none());
    assert_eq!(workspace_settings::load(&p.store).unwrap().layout,"compact");
    drop(another);
    // The ordered read is the real worker used when Settings opens.
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    let held=std::sync::Mutex::new(held);
    rt.state.settings_panel.io.before_io=Some(std::sync::Arc::new(move|write|{
        assert!(!write);
        let _=entered.send(());
        let _=held.lock().unwrap().recv();
    }));
    rt.update(|s,_|settings_io::reload(s));
    seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    rt.invalidate();settle(&mut rt);
    chosen(&rt,"settings-sidebar-wide");
    assert!(rt.find("sidebar").is_some()&&rt.find("rail").is_none(),"held read keeps last known sidebar");
    release.send(()).unwrap();
    finish_io_test(&mut rt.state);rt.invalidate();settle(&mut rt);
    chosen(&rt,"settings-sidebar-compact");
    assert!(rt.find("rail").is_some()&&rt.find("sidebar").is_none(),"the real window uses the accepted layout");
    assert_eq!(workspace_settings::load(&p.store).unwrap().memory_mode,"off");
}

// Electron App.tsx:1764–1780 only updates the saved check command/fix
// limit from its own receipt. The native synchronous project writer
// may answer while another field's ordered settings worker is held.
fn held_plans_during_project_edit(fixes:bool){
    let p=Profile::new();
    let ws=workspace_settings::workspace_id_for(&p.root.join("work"));
    workspace_settings::write_settings(&p.store,&serde_json::json!({
        "keepATodoList":false,"checkCommands":{(ws.clone()):"npm test"}
    })).unwrap();
    let mut rt=window(&p,SettingsPageId::Teammates);
    assert!(pane_has(&rt,PLANS_OFF));
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    let held=std::sync::Mutex::new(held);
    let first=std::sync::atomic::AtomicBool::new(true);
    rt.state.settings_panel.io.before_io=Some(std::sync::Arc::new(move|write|{
        if write&&first.swap(false,Ordering::SeqCst){
            let _=entered.send(());
            // A panic in the witness drops the release sender too.
            let _=held.lock().unwrap().recv();
        }
    }));
    // The existing press helper deliberately waits for the whole write;
    // here a real click must leave that write held until both pages draw.
    let click=|rt:&mut Runtime<State>,key:&str|{
        settle(rt);
        let (x,y)=rt.find(key).unwrap_or_else(||panic!("not drawn: {key}"));
        rt.pointer_down(x,y);rt.pointer_up(x,y);settle(rt);
    };
    click(&mut rt,"settings-plans");
    seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    assert!(pane_has(&rt,PLANS_ON));
    assert!(!workspace_settings::load(&p.store).unwrap().keep_a_todo_list);
    click(&mut rt,"settings-nav-workspace");
    if fixes{
        // The project row reads the saved map, so the checkbox is
        // available before the unrelated Plans request reaches disk.
        click(&mut rt,"settings-check-fix-on");
        assert_eq!(locust_core::edit_check::most_fixes_for(&p.store,Some(&ws)),Some(2));
    }else{
        click(&mut rt,"settings-check-command");
        rt.paste("cargo test");
        settle(&mut rt);
        click(&mut rt,"settings-check-save");
        assert_eq!(locust_core::edit_check::check_command_for(&p.store,Some(&ws)).as_deref(),Some("cargo test"));
    }
    click(&mut rt,"settings-nav-teammates");
    assert!(pane_has(&rt,PLANS_ON),"the actual Plans row must keep its pending choice across the other receipt");
    assert!(!workspace_settings::load(&p.store).unwrap().keep_a_todo_list,"the held request has not written yet");
    release.send(()).unwrap();
    finish_io_test(&mut rt.state);rt.invalidate();settle(&mut rt);
    assert!(pane_has(&rt,PLANS_ON));
    assert!(workspace_settings::load(&p.store).unwrap().keep_a_todo_list);
    if fixes{
        assert_eq!(locust_core::edit_check::most_fixes_for(&p.store,Some(&ws)),Some(2));
    }else{
        assert_eq!(locust_core::edit_check::check_command_for(&p.store,Some(&ws)).as_deref(),Some("cargo test"));
    }
}

#[test]
fn job246_a_check_save_does_not_retract_the_held_plans_press(){
    held_plans_during_project_edit(false);
}

#[test]
fn job246_a_check_fix_receipt_does_not_retract_the_held_plans_press(){
    held_plans_during_project_edit(true);
}

// Window focus is the actual Rune entry, not a private read helper.
fn focus_turn(rt:&mut Runtime<State>){
    rt.window_focus(false);rt.frame(0.0);
    rt.window_focus(true);rt.frame(0.0);
}
fn finish_focus(rt:&mut Runtime<State>){
    finish_io_test(&mut rt.state);rt.invalidate();settle(rt);
}

#[test]
fn job247_focus_costs_no_json_read_when_the_stamp_and_local_write_are_known(){
    let p=Profile::new();
    workspace_settings::write_settings(&p.store,&serde_json::json!({"layout":"wide","replySize":"standard"})).unwrap();
    let mut rt=window(&p,SettingsPageId::Appearance);
    let (sent,answers)=std::sync::mpsc::channel();
    rt.state.settings_panel.io.after_focus=Some(std::sync::Arc::new(move|parsed|{let _=sent.send(parsed);}));
    focus_turn(&mut rt);finish_focus(&mut rt);
    assert!(answers.recv_timeout(std::time::Duration::from_secs(30)).unwrap(),"cold focus reads once");
    chosen(&rt,"settings-sidebar-wide");
    for _ in 0..8{
        focus_turn(&mut rt);finish_focus(&mut rt);
        assert!(!answers.recv_timeout(std::time::Duration::from_secs(30)).unwrap(),"unchanged focus only checks the stamp");
    }
    press(&mut rt,"settings-reply-size-large");
    chosen(&rt,"settings-reply-size-large");
    focus_turn(&mut rt);finish_focus(&mut rt);
    assert!(!answers.recv_timeout(std::time::Duration::from_secs(30)).unwrap(),"a confirmed local write with a matching complete projection also supplies a stamp");
    // A second owner changed both a presentation field and one that
    // App.tsx:1841–1861 deliberately does not reread on focus.
    workspace_settings::write_settings(&p.store,&serde_json::json!({"layout":"compact","replySize":"largest","relay":false})).unwrap();
    focus_turn(&mut rt);finish_focus(&mut rt);
    assert!(answers.recv_timeout(std::time::Duration::from_secs(30)).unwrap());
    chosen(&rt,"settings-sidebar-compact");chosen(&rt,"settings-reply-size-largest");
    assert!(rt.find("rail").is_some()&&rt.find("sidebar").is_none());
    page(&mut rt,"relay");
    assert!(node(&rt,"settings-relay-interrupt").focusable,"relay was not part of Electron's focus projection");
    assert!(!workspace_settings::load(&p.store).unwrap().relay,"the newer file remains as written");
}

#[test]
fn job247_focus_refusal_is_not_the_default_and_a_later_focus_recovers(){
    let p=Profile::new();
    workspace_settings::write_settings(&p.store,&serde_json::json!({"layout":"compact","replySize":"largest"})).unwrap();
    let mut rt=window(&p,SettingsPageId::Appearance);
    focus_turn(&mut rt);finish_focus(&mut rt);chosen(&rt,"settings-reply-size-largest");
    let path=p.store.root().join("teammates.json");
    let saved=std::fs::read(&path).unwrap();
    std::fs::write(&path,b"{bad").unwrap();
    focus_turn(&mut rt);finish_focus(&mut rt);
    chosen(&rt,"settings-reply-size-largest");chosen(&rt,"settings-sidebar-compact");
    assert!(rt.find("rail").is_some(),"unknown cannot replace the held picture");
    std::fs::write(&path,saved).unwrap();
    workspace_settings::write_settings(&p.store,&serde_json::json!({"replySize":"large"})).unwrap();
    focus_turn(&mut rt);finish_focus(&mut rt);
    chosen(&rt,"settings-reply-size-large");
}

#[test]
fn job247_a_held_focus_receipt_cannot_retract_newer_layout_or_check_draft(){
    let p=Profile::new();
    let ws=workspace_settings::workspace_id_for(&p.root.join("work"));
    workspace_settings::write_settings(&p.store,&serde_json::json!({"layout":"wide","keepATodoList":true})).unwrap();
    let mut rt=window(&p,SettingsPageId::Workspace);
    press(&mut rt,"settings-check-command");
    rt.paste("unsaved local check");settle(&mut rt);
    workspace_settings::write_settings(&p.store,&serde_json::json!({
        "layout":"compact","checkCommands":{(ws.clone()):"other window command"},"replySize":"largest"
    })).unwrap();
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();let held=std::sync::Mutex::new(held);
    let first=std::sync::atomic::AtomicBool::new(true);
    rt.state.settings_panel.io.after_focus=Some(std::sync::Arc::new(move|parsed|{
        if first.swap(false,Ordering::SeqCst){
            assert!(parsed);
            let _=entered.send(());let _=held.lock().unwrap().recv();
        }
    }));
    focus_turn(&mut rt);
    seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    // Two real choices leave the live layout exactly equal to its value
    // when the read began; comparing only values cannot detect this ABA.
    let click=|rt:&mut Runtime<State>,key:&str|{
        settle(rt);let (x,y)=rt.find(key).unwrap();
        rt.pointer_down(x,y);rt.pointer_up(x,y);settle(rt);
    };
    click(&mut rt,"settings-nav-appearance");
    click(&mut rt,"settings-sidebar-compact");
    click(&mut rt,"settings-sidebar-wide");
    chosen(&rt,"settings-sidebar-wide");
    assert!(rt.find("sidebar").is_some());
    release.send(()).unwrap();
    finish_focus(&mut rt);
    chosen(&rt,"settings-sidebar-wide");chosen(&rt,"settings-reply-size-largest");
    assert!(rt.find("sidebar").is_some()&&rt.find("rail").is_none());
    page(&mut rt,"workspace");
    fn field(tree:&serde_json::Value)->Option<&serde_json::Value>{
        if tree["key"]=="settings-check-command"{return Some(tree);}
        tree["children"].as_array()?.iter().find_map(field)
    }
    assert_eq!(field(&rt.accessibility_json()).unwrap()["value"],"unsaved local check");
    assert_eq!(locust_core::edit_check::check_command_for(&p.store,Some(&ws)).as_deref(),Some("other window command"));
}

#[test]
fn job247_a_held_focus_read_rebases_queued_local_choices_without_erasing_them(){
    let p=Profile::new();
    workspace_settings::write_settings(&p.store,&serde_json::json!({"keepATodoList":true})).unwrap();
    let mut rt=window(&p,SettingsPageId::Teammates);
    assert!(pane_has(&rt,PLANS_ON));
    workspace_settings::write_settings(&p.store,&serde_json::json!({"keepATodoList":false,"replySize":"largest"})).unwrap();
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();let held=std::sync::Mutex::new(held);
    rt.state.settings_panel.io.after_focus=Some(std::sync::Arc::new(move|parsed|{
        assert!(parsed);let _=entered.send(());let _=held.lock().unwrap().recv();
    }));
    focus_turn(&mut rt);seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    let (write_entered,write_seen)=std::sync::mpsc::channel();
    let (write_release,write_held)=std::sync::mpsc::channel();let write_held=std::sync::Mutex::new(write_held);
    let first=std::sync::atomic::AtomicBool::new(true);
    rt.state.settings_panel.io.before_io=Some(std::sync::Arc::new(move|write|{
        if write&&first.swap(false,Ordering::SeqCst){let _=write_entered.send(());let _=write_held.lock().unwrap().recv();}
    }));
    // Local choices: Off, then On again. Both are queued, not yet on disk.
    for _ in 0..2{
        let (x,y)=rt.find("settings-plans").unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);settle(&mut rt);
    }
    assert!(pane_has(&rt,PLANS_ON));assert!(!workspace_settings::load(&p.store).unwrap().keep_a_todo_list);
    release.send(()).unwrap();
    let limit=std::time::Instant::now()+std::time::Duration::from_secs(30);
    loop{
        rt.update(|s,_|{settings_io::poll(s);});rt.frame(0.0);
        if write_seen.try_recv().is_ok(){break}
        assert!(std::time::Instant::now()<limit,"focus receipt has not let the first write enter");std::thread::yield_now();
    }
    assert!(pane_has(&rt,PLANS_ON),"the queued On beats the earlier read");
    write_release.send(()).unwrap();finish_focus(&mut rt);
    assert!(pane_has(&rt,PLANS_ON));assert!(workspace_settings::load(&p.store).unwrap().keep_a_todo_list);
    page(&mut rt,"appearance");chosen(&rt,"settings-reply-size-largest");
}

#[test]
fn job247_a_focus_taken_after_the_account_chip_press_waits_for_its_own_receipt(){
    use locust_core::agent_accounts::{Account,AccountState,Agent,Accounts,Cancel};
    let p=Profile::new();
    let _accounts=crate::agent_accounts_card::test_guard();
    crate::agent_accounts_card::use_accounts(Accounts::new(&p.root.join("accounts"),
        std::sync::Arc::new(|_,_,_,_|Ok(Box::new(||{}) as Cancel)),Box::new(||None),Box::new(|_,_|false)));
    let mut rt=window(&p,SettingsPageId::Runtimes);
    // The ordinary added-account card, with a stand-in ready account;
    // this preference does not start an agent or sign in.
    rt.update(|s,_|{
        let mut scene=State::default();
        crate::agents_section::scene(&mut scene);
        s.settings_panel.agents=scene.settings_panel.agents.take();
        s.agent_accounts.accounts.push(Account{
            id:"account_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),agent:Agent::Claude,
            name:"Fixture".into(),state:AccountState::Ready});
    });
    settle(&mut rt);
    fn chip(tree:&serde_json::Value)->Option<bool>{
        if tree["key"]=="account-on-chip-claude"{
            return Some(tree["states"].as_array().is_some_and(|states|states.iter().any(|state|state=="checked")))
        }
        tree["children"].as_array()?.iter().find_map(chip)
    }
    assert_eq!(chip(&rt.accessibility_json()),Some(false));
    // Another window wrote On but this window still offers the old Off switch.
    workspace_settings::write_settings(&p.store,&serde_json::json!({"accountOnChip":true})).unwrap();
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();
    rt.state.agent_accounts.hold_chip=Some(Box::new(move||{
        let _=entered.send(());let _=held.recv();
    }));
    let (x,y)=rt.find("account-on-chip-claude").unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);settle(&mut rt);
    seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    assert_eq!(chip(&rt.accessibility_json()),Some(false));
    focus_turn(&mut rt);finish_focus(&mut rt);
    assert_eq!(chip(&rt.accessibility_json()),Some(false),"a read is not the held chip request's acknowledgement");
    release.send(()).unwrap();
    let limit=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while crate::agent_accounts_card::chip_write_pending(&rt.state){
        rt.update(|s,_|{crate::agent_accounts_card::poll(s);});rt.frame(0.0);
        assert!(std::time::Instant::now()<limit,"chip receipt did not arrive");std::thread::yield_now();
    }
    rt.invalidate();settle(&mut rt);
    assert_eq!(chip(&rt.accessibility_json()),Some(true));
    assert!(workspace_settings::load(&p.store).unwrap().account_on_chip);
}

#[test]
fn job247_a_newer_browser_workspace_receipt_supersedes_a_held_focus_read(){
    let p=Profile::new();
    workspace_settings::write_settings(&p.store,&serde_json::json!({"layout":"wide"})).unwrap();
    let mut rt=window(&p,SettingsPageId::Appearance);
    workspace_settings::write_settings(&p.store,&serde_json::json!({"layout":"compact"})).unwrap();
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();let held=std::sync::Mutex::new(held);
    rt.state.settings_panel.io.after_focus=Some(std::sync::Arc::new(move|parsed|{
        assert!(parsed);let _=entered.send(());let _=held.lock().unwrap().recv();
    }));
    focus_turn(&mut rt);seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    // The existing browser receipt road accepts its checked write.
    // The newer value equals the original one; value comparison alone
    // would let the older Compact receipt replace it.
    let fresh=workspace_settings::write_settings(&p.store,&serde_json::json!({"layout":"wide"})).unwrap();
    rt.update(|s,_|settings_io::external_settings(s,fresh));rt.frame(0.0);
    release.send(()).unwrap();finish_focus(&mut rt);
    chosen(&rt,"settings-sidebar-wide");
    assert!(rt.find("sidebar").is_some()&&rt.find("rail").is_none());
}

#[test]
fn job247_focus_updates_memory_s_saved_note_without_erasing_the_person_s_edit(){
    let p=Profile::new();
    locust_core::people::settings(&p.store,"Old saved note",None).unwrap();
    let mut rt=window(&p,SettingsPageId::Memory);
    press(&mut rt,"open-memory-from-settings");
    crate::people_panel::wait_for_profile_test(&mut rt.state);
    rt.invalidate();settle(&mut rt);
    let (x,y)=rt.find("about-you").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);settle(&mut rt);
    rt.key(rune::Key::Command('a').into());rt.paste("Half typed local note");settle(&mut rt);
    fn value(tree:&serde_json::Value)->Option<&serde_json::Value>{
        if tree["key"]=="about-you"{return Some(&tree["value"]);}
        tree["children"].as_array()?.iter().find_map(value)
    }
    assert_eq!(value(&rt.accessibility_json()).unwrap(),"Half typed local note");
    locust_core::people::settings(&p.store,"New saved note",Some(vec![serde_json::json!({
        "id":"ays_fixture","text":"Keep the change small","by":"Fixture","at":"2026-11-01T00:00:00Z"
    })])).unwrap();
    workspace_settings::write_settings(&p.store,&serde_json::json!({"memoryMode":"off"})).unwrap();
    focus_turn(&mut rt);finish_focus(&mut rt);
    assert_eq!(value(&rt.accessibility_json()).unwrap(),"Half typed local note");
    assert!(rt.find("memory-suggestion-ays_fixture").is_some(),"fresh suggestion is drawn in Memory itself");
    assert!(node(&rt,"about-you-save").focusable,"the unfinished words still need Save");
    assert_eq!(workspace_settings::load(&p.store).unwrap().about_you.as_deref(),Some("New saved note"));
}

#[test]
fn job247_a_focus_receipt_for_a_replaced_profile_does_not_move_the_new_sidebar(){
    let p=Profile::new();let replacement=Profile::new();
    workspace_settings::write_settings(&p.store,&serde_json::json!({"layout":"wide"})).unwrap();
    workspace_settings::write_settings(&replacement.store,&serde_json::json!({"layout":"wide"})).unwrap();
    let mut rt=window(&p,SettingsPageId::Appearance);
    workspace_settings::write_settings(&p.store,&serde_json::json!({"layout":"compact"})).unwrap();
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();let held=std::sync::Mutex::new(held);
    rt.state.settings_panel.io.after_focus=Some(std::sync::Arc::new(move|parsed|{
        assert!(parsed);let _=entered.send(());let _=held.lock().unwrap().recv();
    }));
    focus_turn(&mut rt);seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    // Replace the fixture's profile as startup/restore can. The new
    // window's saved choice equals the old one before its held read.
    rt.update(|s,_|s.data=Some(replacement.store.clone()));
    release.send(()).unwrap();finish_focus(&mut rt);
    chosen(&rt,"settings-sidebar-wide");
    assert!(rt.find("sidebar").is_some()&&rt.find("rail").is_none());
}

#[test]
fn job247_focus_never_publishes_a_file_replaced_during_the_read(){
    let p=Profile::new();
    workspace_settings::write_settings(&p.store,&serde_json::json!({"replySize":"standard"})).unwrap();
    let mut rt=window(&p,SettingsPageId::Appearance);
    workspace_settings::write_settings(&p.store,&serde_json::json!({"replySize":"large"})).unwrap();
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();let held=std::sync::Mutex::new(held);
    rt.state.settings_panel.io.before_focus_stamp=Some(std::sync::Arc::new(move||{
        let _=entered.send(());let _=held.lock().unwrap().recv();
    }));
    focus_turn(&mut rt);seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
    // The body was read, but a second writer replaced it before the worker
    // could attest the final stamp. The obsolete intermediate choice must
    // never be displayed in this actual window.
    workspace_settings::write_settings(&p.store,&serde_json::json!({"replySize":"largest"})).unwrap();
    release.send(()).unwrap();finish_focus(&mut rt);
    chosen(&rt,"settings-reply-size-standard");
    rt.state.settings_panel.io.before_focus_stamp=None;
    focus_turn(&mut rt);finish_focus(&mut rt);
    chosen(&rt,"settings-reply-size-largest");
}

#[test]
fn job247_repeated_focus_while_a_read_is_held_keeps_only_one_following_read(){
    let p=Profile::new();
    workspace_settings::write_settings(&p.store,&serde_json::json!({"replySize":"standard"})).unwrap();
    let mut rt=window(&p,SettingsPageId::Appearance);
    workspace_settings::write_settings(&p.store,&serde_json::json!({"replySize":"large"})).unwrap();
    let (entered,seen)=std::sync::mpsc::channel();
    let (release,held)=std::sync::mpsc::channel();let held=std::sync::Mutex::new(held);
    let first=std::sync::atomic::AtomicBool::new(true);
    rt.state.settings_panel.io.after_focus=Some(std::sync::Arc::new(move|parsed|{
        let _=entered.send(parsed);
        if first.swap(false,Ordering::SeqCst){let _=held.lock().unwrap().recv();}
    }));
    focus_turn(&mut rt);assert!(seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap());
    workspace_settings::write_settings(&p.store,&serde_json::json!({"replySize":"largest"})).unwrap();
    for _ in 0..8 {focus_turn(&mut rt);}
    chosen(&rt,"settings-reply-size-standard");
    release.send(()).unwrap();finish_focus(&mut rt);
    assert!(seen.recv_timeout(std::time::Duration::from_secs(30)).unwrap());
    assert!(seen.try_recv().is_err(),"eight real focus events during one read require only the last following read");
    chosen(&rt,"settings-reply-size-largest");
}
