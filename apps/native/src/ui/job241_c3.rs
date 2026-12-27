//! Job241 continuous mounted tasks 15–20. These fixtures use only made-up
//! text and local stand-ins. No provider, account or browser is contacted.
use super::*;
use rune::{Env, Runtime, Mods};
use std::{path::{Path, PathBuf}, sync::atomic::{AtomicUsize, Ordering}, time::{Duration, Instant}};

const FRAME:f64=0.05;
struct Profile(PathBuf, store::Store);
impl Profile {
    fn new() -> Self {
        static NEXT:AtomicUsize=AtomicUsize::new(0);
        let root=std::env::temp_dir().join(format!("locust-job241-c3-{}-{}", std::process::id(), NEXT.fetch_add(1,Ordering::Relaxed)));
        std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        let store=store::Store::new(root.join("native"),root.join("electron")).unwrap();
        Self(root,store)
    }
}
impl Drop for Profile { fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);} }
fn words(rt:&Runtime<State>,want:&str)->bool {
    rt.elements().iter().any(|e|!e.exiting && e.text.as_deref()==Some(want))
}
fn focused(rt:&Runtime<State>,key:&str)->bool {
    rt.elements().iter().any(|e|!e.exiting && e.key.as_deref()==Some(key) && e.focused)
}
fn settled(rt:&mut Runtime<State>){for _ in 0..12{rt.frame(FRAME);}}
fn press(rt:&mut Runtime<State>, key:&str){
    settled(rt); let (x,y)=rt.find(key).unwrap_or_else(||panic!("no control {key}"));
    rt.pointer_down(x,y);rt.pointer_up(x,y);settled(rt);
}
fn key(rt:&mut Runtime<State>,k:Key,mods:Mods){rt.key(KeyEvent{key:k,mods});settled(rt);}
fn command(rt:&mut Runtime<State>,c:char){key(rt,Key::Command(c),Mods{cmd:true,logo:true,..Default::default()});}
fn tab_to(rt:&mut Runtime<State>, target:&str){
    rt.set_tab_visits_controls(true);
    for _ in 0..80 {
        if focused(rt,target){return;}
        key(rt,Key::Tab,Mods::default());
    }
    panic!("keyboard did not reach {target}");
}
fn activate(rt:&mut Runtime<State>,target:&str,keyboard:bool){
    // Native standard buttons are activated with Space (Rune focus.rs:
    // 668–679); HTML buttons allow Space too. Return is reserved for a
    // focused list-row or default button, not a generic Stop/radio/nav.
    if keyboard{tab_to(rt,target);key(rt,Key::Text(" ".into()),Mods::default());}else{press(rt,target);}
}
fn pump(rt:&mut Runtime<State>, why:&str, mut done:impl FnMut(&Runtime<State>)->bool){
    let until=Instant::now()+Duration::from_secs(60);let mut now=0.;
    while !done(rt){assert!(Instant::now()<until,"waiting for {why}: {}",rt.state.status);rt.update(|s,tx|{crate::poll(s,now,tx);});rt.frame(FRAME);now+=FRAME;std::thread::sleep(Duration::from_millis(10));}
}

#[inline(never)]
fn find_state()->State {
    let mut s=State::default();crate::ledger_scene(&mut s,false,false);
    s.browser.initialized=true;
    let pane=s.ledger.as_mut().unwrap();
    pane.items=vec![ledger::Item::User("Check the text".into()),ledger::Item::Assistant{item_id:"made-up-answer".into(),text:"Find the needle, then needle again.".into(),r#final:true}];
    pane.snapshot.items=pane.items.clone();pane.snapshot.running=false;s
}
#[inline(never)]
fn find_window()->Box<Runtime<State>> {
    let mut rt=Box::new(Runtime::new(find_state(),crate::view,(1240.,860.),Env::new(true,1.)));
    rt.on_key=Some(crate::on_key);rt.poll=Some(crate::poll);rt
}
fn mark(rt:&Runtime<State>)->[f32;4]{
    let colour=crate::look::controls::Look::new(true).c("find-now").premul(1.);
    let marks:Vec<_>=rt.instances.iter().filter(|i|i.params[1]==rune::render::KIND_RECT && i.fill.iter().zip(colour).all(|(a,b)|(a-b).abs()<0.006)).map(|i|i.rect).collect();
    assert_eq!(marks.len(),1,"the current match is visibly marked");marks[0]
}
// ThreadFind.tsx:101–138,165–178. No pointer entry in the Electron thread:
// the Find request is keyboard/menu-command only, pointer controls thereafter.
#[test]
fn task15_find_navigates_actual_marks_and_restores_the_composer() {
    for keyboard in [false,true]{
        let mut rt=find_window();settled(&mut rt);
        if keyboard{tab_to(&mut rt,"composer")}else{press(&mut rt,"composer")}
        assert!(focused(&rt,"composer"));
        command(&mut rt,'f');assert!(focused(&rt,"find-query"));
        rt.paste("needle");settled(&mut rt);assert!(words(&rt,"1 of 2"));let first=mark(&rt);
        if keyboard{key(&mut rt,Key::Enter,Mods::default())}else{press(&mut rt,"find-next")}
        assert!(words(&rt,"2 of 2"));let second=mark(&rt);assert!(second[0]>first[0]+first[2]);
        if keyboard{key(&mut rt,Key::Enter,Mods{shift:true,..Default::default()})}else{press(&mut rt,"find-prev")}
        assert!(words(&rt,"1 of 2"));assert_eq!(mark(&rt),first);
        if keyboard{key(&mut rt,Key::Escape,Mods::default())}else{press(&mut rt,"find-close")}
        assert!(rt.find("find-query").is_none()&&focused(&rt,"composer"));
        rt.paste("my unsent draft");settled(&mut rt);assert_eq!(rt.state.draft.text,"my unsent draft");
        assert_eq!(rt.state.ledger.as_ref().unwrap().items.len(),2,"search changed no conversation words");
    }
}

#[cfg(unix)]
#[inline(never)]
fn terminal_state()->State{
    let mut s=State::default();s.demo=true;s.browser.initialized=true;s.page=crate::pages::Page::Home;s.layout_pref="wide".into();
    s.terminal.test_open=Some(std::sync::Arc::new(|_,_|terminal::Terminal::open(&std::env::temp_dir(),Path::new("/bin/sh"),&["-c","stty -echo; printf 'ready for fixture '; read a; printf 'local task complete'; read b"])));
    s
}
#[cfg(unix)]
#[inline(never)]
fn terminal_window()->Box<Runtime<State>>{
    let mut rt=Box::new(Runtime::new(terminal_state(),crate::view,(1400.,860.),Env::new(true,1.)));rt.on_key=Some(crate::on_key);rt
}
fn terminal_words(rt:&Runtime<State>,want:&str)->bool{rt.accessibility_json().to_string().contains(want)}
// TerminalPanel.tsx:55–82,115–129,145–166: create, write, hide. The
// keyboard shortcut is hide (leaves shell running), not close shell.
#[test]
#[cfg(unix)]
fn task16_open_type_hide_restore_and_close_the_real_terminal() {
    for keyboard in [false,true]{
        let mut rt=terminal_window();settled(&mut rt);
        assert!(rt.find("terminal-screen").is_none());
        if keyboard{key(&mut rt,Key::Command('`'),Mods{ctrl:true,..Default::default()})}else{press(&mut rt,"terminal-toggle")}
        pump(&mut rt,"local terminal prompt",|rt|terminal_words(rt,"ready for fixture"));
        assert!(focused(&rt,"terminal-screen"));
        let screen=rt.state.terminal.tabs[0].screen.clone();
        key(&mut rt,Key::Text("made up command".into()),Mods::default());key(&mut rt,Key::Enter,Mods::default());
        pump(&mut rt,"local command answer",|rt|terminal_words(rt,"local task complete"));
        if keyboard{key(&mut rt,Key::Command('`'),Mods{ctrl:true,..Default::default()})}else{press(&mut rt,"terminal-hide")}
        assert!(rt.find("terminal-screen").is_none());assert_eq!(rt.state.terminal.tabs.len(),1,"hide is not end a shell");
        if keyboard{key(&mut rt,Key::Command('`'),Mods{ctrl:true,..Default::default()})}else{press(&mut rt,"terminal-toggle")}
        assert!(terminal_words(&rt,"local task complete"));assert!(std::sync::Arc::ptr_eq(&screen,&rt.state.terminal.tabs[0].screen));
        // The actual close-tab button ends the shell. xterm owns Tab in the
        // prompt; the shortcut alone is just hide/reopen, not shell Close.
        press(&mut rt,"terminal-close-0");
        pump(&mut rt,"the shell close receipt",|rt|rt.state.terminal.tabs.is_empty());
        assert!(!terminal_words(&rt,"local task complete"));
    }
}

#[inline(never)]
fn settings_state(store:&store::Store)->State{
    let mut s=State::default();s.demo=true;s.browser.initialized=true;s.data=Some(store.clone());s.layout_pref="wide".into();s.page=crate::pages::Page::Home;
    crate::composer_wiring::load_startup_appearance(&mut s,store,"darwin");s
}
#[inline(never)]
fn settings_window(store:&store::Store)->Box<Runtime<State>>{
    let mut rt=Box::new(Runtime::new(settings_state(store),crate::view,(1400.,900.),Env::new(true,1.)));rt.on_key=Some(crate::on_key);rt
}
// Settings navigation/pane are independently scrollable. The element
// dump includes below-fold rows; a pointer press must land on the row,
// not whichever other page occupies the same clipped coordinates.
fn press_in_pane(rt:&mut Runtime<State>,target:&str,pane:&str){
    for _ in 0..40 {
        settled(rt);
        let (x,y)=rt.find(target).unwrap_or_else(||panic!("no {target} drawn"));
        if rt.element_at(x,y).is_some_and(|hit|hit.key()==Some(target)||hit.path().contains(&format!("/{target}"))){
            rt.pointer_down(x,y);rt.pointer_up(x,y);settled(rt);return;
        }
        let (px,py)=rt.find(pane).unwrap_or_else(||panic!("no scroll pane {pane}"));
        rt.wheel(px,py,if y>py {120.}else{-120.});rt.frame(0.3);
    }
    panic!("{target} never came into view in {pane}");
}
fn appearance(rt:&mut Runtime<State>,keyboard:bool){
    if keyboard{command(rt,'3')}else{press(rt,"sidebar-footer-settings")}
    assert!(words(rt,"General"));
    if keyboard {activate(rt,"settings-nav-appearance",true)}else{press_in_pane(rt,"settings-nav-appearance","settings-nav")}
    assert_eq!(rt.state.settings_panel.page,Some(crate::settings_pages::SettingsPageId::Appearance),"the actual Appearance navigation activated (keyboard {keyboard})");
    assert!(words(rt,"Theme"),"Appearance's theme row is drawn after navigation (keyboard {keyboard})");
}
// Screens.tsx:1943, Main app's Ctrl+3/Settings, appearance choice; persist
// then create a completely fresh window using the production startup reader.
#[test]
fn task17_settings_theme_survives_a_fresh_window_from_disk(){
    for keyboard in [false,true]{
        let p=Profile::new();crate::workspace_settings::save_theme(&p.1,crate::workspace_settings::ThemeChoice::Dark).unwrap();
        let mut rt=settings_window(&p.1);settled(&mut rt);appearance(&mut rt,keyboard);
        assert!(words(&rt,"Dark. Locust as it was first drawn."));
        if keyboard{activate(&mut rt,"settings-theme-light",true)}else{press_in_pane(&mut rt,"settings-theme-light","settings-pane")}
        assert!(words(&rt,"Light. For a bright room, or a desktop that is light."));
        crate::settings_panel::finish_io_test(&mut rt.state);drop(rt);
        assert_eq!(crate::workspace_settings::load_theme(&p.1),crate::workspace_settings::ThemeChoice::Light);
        let mut reopened=settings_window(&p.1);settled(&mut reopened);appearance(&mut reopened,keyboard);
        assert!(words(&reopened,"Light. For a bright room, or a desktop that is light."));
        let checked=reopened.accessibility_tree().nodes.into_iter().find(|(_,n)|n.author_id()==Some("settings-theme-light")).unwrap().1;
        assert_eq!(checked.toggled(),Some(rune::accesskit::Toggled::True));
    }
}

fn teammate(p:&Profile,index:usize)->Teammate{
    Teammate{id:format!("tm_job241_{index}"),name:format!("Fixture {index}"),role:"Code & Migrations".into(),runtime:Some("codex".into()),model:Some("synthetic-model".into()),account:None,busy:false,runs_in:"ask".into(),folder:Some(p.0.join("work").to_string_lossy().into_owned())}
}
fn save_team(p:&Profile){
    let team:Vec<_>=(0..2).map(|n|serde_json::json!({"teammateId":format!("tm_job241_{n}"),"name":format!("Fixture {n}"),"role":"Code & Migrations","hue":"teal","createdAt":"2026-12-01T00:00:00Z","folder":p.0.join("work"),"route":{"runtime":"codex","model":"synthetic-model","mode":"ask"}})).collect();
    assert!(team.iter().all(|row|locust_core::people::parsed_teammate(row).is_some()),"fixtures must satisfy the real roster parser");
    p.1.save_json("teammates.json",&serde_json::json!({"schemaVersion":1,"teammates":team,"missionOwners":{},"settings":{}})).unwrap();
}
#[inline(never)]
fn engine_state(p:&Profile,index:usize)->State{
    let mut s=State::default();s.data=Some(p.1.clone());s.engine=Some(Kind::Native);s.browser.initialized=true;s.layout_pref="wide".into();
    crate::apply_team(&mut s,vec![teammate(p,index)]);s
}
#[inline(never)]
fn engine_window(p:&Profile,index:usize)->Box<Runtime<State>>{
    let mut rt=Box::new(Runtime::new(engine_state(p,index),crate::view,(1240.,860.),Env::new(true,1.)));rt.on_key=Some(crate::on_key);rt
}
fn record(p:&Profile,id:&str)->String{std::fs::read_to_string(p.1.ledger_dir().unwrap().join(format!("{id}.jsonl"))).unwrap()}
fn mission(rt:&Runtime<State>)->String{rt.state.ledger.as_ref().unwrap().snapshot.tip.clone()}
fn start_from_composer(rt:&mut Runtime<State>,keyboard:bool,text:&str){
    if keyboard{tab_to(rt,"composer")}else{press(rt,"composer")}
    assert!(focused(rt,"composer"));rt.paste(text);settled(rt);
    if keyboard{key(rt,Key::Enter,Mods::default())}else{press(rt,"send")}
}
// App.tsx startMission and Thread.tsx's live Stop address the exact mission.
// Two independent whole windows, one real native engine with two local,
// held fixture runtimes. Other window's active-turn presentation is an
// allowed differences.tsv decision; stopping one must not stop the other.
#[test]
fn task20_two_mounted_windows_start_hold_and_stop_only_their_own_turn(){
    let p=Profile::new();save_team(&p);
    let _host=native::hooks::install(p.1.clone(),Some((PathBuf::from("python3"),vec![format!("{}/scripts/fixtures/m1-app-server.py",env!("CARGO_MANIFEST_DIR")),"interrupt".into(),"--compare-models".into()])));
    let mut a=engine_window(&p,0);settled(&mut a);
    // Another process may hold the durable team receipt gate. Starting a
    // turn deliberately does not wait for that gate (people.rs:1101–1157).
    // Prove the mount's old ready predicate before that later write, then
    // release the actual writer; no time-based assumption about repair.
    let owner_gate=std::fs::OpenOptions::new().read(true).write(true).create(true)
        .truncate(false).open(p.1.root().join("teammates.json.lock")).unwrap();
    // Let go by name below, before the file closes.
    assert!(owner_gate.try_lock().is_ok(), "nobody else holds it yet");
    start_from_composer(&mut a,false,"Synthetic prompt");
    pump(&mut a,"window one's held run",|rt|crate::can_stop(&rt.state)&&rt.state.ledger.as_ref().is_some_and(|p|p.snapshot.running&&!p.snapshot.tip.is_empty()));
    let first=mission(&a);assert!(record(&p,&first).contains("Synthetic prompt"));
    assert_eq!(locust_core::people::owner_of(&p.1,&first),None,
        "a mounted running turn is not yet a durable owner receipt");
    owner_gate.unlock().unwrap();
    drop(owner_gate);
    pump(&mut a,"the first turn's durable owner",|_|locust_core::people::owner_of(&p.1,&first).as_deref()==Some("tm_job241_0"));
    let mut b=engine_window(&p,1);settled(&mut b);
    start_from_composer(&mut b,true,"Synthetic prompt");
    pump(&mut b,"window two's held run",|rt|crate::can_stop(&rt.state)&&rt.state.ledger.as_ref().is_some_and(|p|p.snapshot.running&&!p.snapshot.tip.is_empty()));
    let second=mission(&b);assert_ne!(first,second);
    assert!(record(&p,&second).contains("Synthetic prompt"));
    let live=locust_core::engine_api::api().running();assert!(live.contains(&first)&&live.contains(&second),"two real engine turns overlap");
    pump(&mut b,"the second turn's durable owner",|_|locust_core::people::owner_of(&p.1,&second).as_deref()==Some("tm_job241_1"));
    assert_eq!(locust_core::people::owner_of(&p.1,&first).as_deref(),Some("tm_job241_0"));
    assert_eq!(locust_core::people::owner_of(&p.1,&second).as_deref(),Some("tm_job241_1"));
    press(&mut a,"send");pump(&mut a,"first stop receipt",|rt|words(rt,"Stopped") && !crate::can_stop(&rt.state));
    assert!(record(&p,&first).contains("run.cancelled"));
    assert!(!record(&p,&second).contains("run.cancelled"));
    assert!(locust_core::engine_api::api().running().contains(&second));
    assert!(crate::can_stop(&b.state),"the second window still owns its live turn");
    // Actual focused Stop control by keyboard. The control remains drawn
    // beside the live conversation and ends only that mission.
    activate(&mut b,"send",true);pump(&mut b,"second stop receipt",|rt|words(rt,"Stopped") && !crate::can_stop(&rt.state));
    assert!(record(&p,&second).contains("run.cancelled"));
    // The receipt is drawn before the engine's own worker has left its running list.
    pump(&mut b,"both turns to leave the engine's running list",|_|!locust_core::engine_api::api().running().iter().any(|id|id==&first||id==&second));
}

fn seed_turn(p:&Profile,id:&str,runtime:&str,workspace:&str,limit:bool){
    use locust_core::ledger_write::LedgerWriter;
    let mut w=LedgerWriter::create_runtime_with(&p.1,id,"Earlier prompt","synthetic-model",runtime,runtime,&[],None,
        &serde_json::json!({"mode":"accept-edits","sandbox":"workspace-write","workspaceId":workspace})).unwrap();
    if limit {
        w.append("run.failed",serde_json::json!({"kind":"quota-exhausted","message":"You've hit your usage limit.","runtimeTerminal":"failed","process":{"exitCode":1,"signal":null,"stderr":"","stderrTruncated":false,"recordCount":1,"inputDeliveryFailed":false,"outputLimitExceeded":false,"oversizedRecordsDropped":0,"forcedTerminationAttempted":false,"terminationUnconfirmed":false,"startedAt":locust_core::ledger_write::now(),"finishedAt":locust_core::ledger_write::now()}}),None).unwrap();
    } else {
        w.append("message.delta",serde_json::json!({"itemId":"first-answer","operation":"append","text":"Earlier reply.","final":true}),None).unwrap();
        w.append("run.completed",serde_json::json!({}),None).unwrap();
    }
    drop(w);locust_core::people::record_owner(&p.1,id,"tm_job241_0").unwrap();
}
fn open_record(rt:&mut Runtime<State>,id:&str,keyboard:bool){
    let old=format!("recent-{id}");let new=format!("conversation-open-{id}");
    rt.update(|s,_|crate::refresh_recent(s));
    pump(rt,"record in actual sidebar",|rt|rt.find(&old).is_some()||rt.find(&new).is_some());
    // `recent-*` is the row's painted wrapper; `conversation-open-*`
    // is its real focusable title button (sidebar.rs:847–884).
    let key=if rt.find(&new).is_some(){new}else{old};activate(rt,&key,keyboard);
    pump(rt,"record opened",|rt|rt.state.ledger.as_ref().is_some_and(|p|!p.loading&&p.snapshot.tip==id));
}
fn ready_codex()->locust_core::agents::Found{
    use locust_core::agents::{Auth,Probe,Found};
    Found{id:"codex".into(),display_name:"Codex CLI".into(),installed:true,version:None,auth:Auth::Authenticated,ready:true,status:Probe::Ready,unsupported_note:None,through_cli:true,checking:false}
}
fn carried_metas(p:&Profile,from:&str)->Vec<serde_json::Value>{
    std::fs::read_dir(p.1.ledger_dir().unwrap()).unwrap().flatten().filter_map(|e|std::fs::read_to_string(e.path()).ok()).filter_map(|s|serde_json::from_str::<serde_json::Value>(s.lines().next()?).ok()).map(|v|v["metadata"].clone()).filter(|m|m["continuesFrom"]["missionId"]==from).collect()
}
// App.tsx:6543–6568 chooses the ready other agent; Thread.tsx:548–564,
// 2120–2132 the limit card and its Carry on; the real stopped ledger is
// the source of truth, not a synthetic carry directive bolted onto the UI.
#[test]
fn task18_a_recorded_limit_can_be_carried_on_by_the_offered_other_agent(){
    for keyboard in [false,true]{
        let p=Profile::new();save_team(&p);
        let _host=native::hooks::install(p.1.clone(),Some((PathBuf::from("python3"),vec![format!("{}/scripts/fixtures/m1-app-server.py",env!("CARGO_MANIFEST_DIR")),"cards-carry-default".into()])));
        // The engine's once-carried receipts live by globally unique mission
        // id, not the test profile directory. Each synthetic conversation
        // must therefore have its own id too (native.rs CARRIED).
        let id=if keyboard{"mission_job241_spent_keys"}else{"mission_job241_spent_pointer"};
        seed_turn(&p,id,"claude","native",true);
        let mut rt=engine_window(&p,0);rt.update(|s,_|s.settings_panel.agents=Some(vec![ready_codex()]));settled(&mut rt);
        open_record(&mut rt,id,keyboard);
        pump(&mut rt,"offered carry card",|rt|rt.find("carry-on-button").is_some());
        assert!(words(&rt,"Carry on with Codex CLI")||rt.elements().iter().any(|e|e.text.as_deref().is_some_and(|s|s.starts_with("Carry on with Codex"))));
        assert!(record(&p,id).contains("quota-exhausted"));
        assert!(carried_metas(&p,id).is_empty());
        activate(&mut rt,"carry-on-button",keyboard);
        pump(&mut rt,"other agent's answer",|rt|words(rt,"Hello world") && carried_metas(&p,id).len()==1);
        let metas=carried_metas(&p,id);assert_eq!(metas.len(),1);assert_eq!(metas[0]["runtime"],"codex");assert_eq!(metas[0]["startedBy"]["kind"],"carry-on");
        assert_eq!(metas[0]["mode"],"accept-edits");
        assert_eq!(metas[0]["model"],"account-default","the default offer did not invent a model");
        assert!(record(&p,id).contains("quota-exhausted"),"the previous limit remains recorded");
    }
}

// codex-mission.ts:1733 refuses the recorded folder, never silently runs
// in the current project. Composer.tsx:2700–2702 keeps folder chip grey.
#[test]
fn task19_missing_recorded_folder_refuses_the_send_and_keeps_words(){
    for keyboard in [false,true]{
        let p=Profile::new();save_team(&p);let gone=p.0.join("gone");std::fs::create_dir_all(&gone).unwrap();
        let known=locust_core::folders::use_folder(&p.1,&gone,"2026-12-01T00:00:00Z").unwrap();
        // Even if the refusal is broken, admission can reach only a local
        // stand-in, never a provider installed on this machine.
        let _host=native::hooks::install(p.1.clone(),Some((PathBuf::from("python3"),vec![format!("{}/scripts/fixtures/m1-app-server.py",env!("CARGO_MANIFEST_DIR")),"cards-review-notes".into()])));
        let id="mission_job241_gone";seed_turn(&p,id,"codex",&known.id,false);
        let mut rt=engine_window(&p,0);settled(&mut rt);open_record(&mut rt,id,keyboard);
        assert!(words(&rt,"Earlier reply."));
        assert!(words(&rt,"gone"));
        rt.window_focus(false);rt.frame(0.);
        std::fs::remove_dir_all(&gone).unwrap();
        rt.window_focus(true);settled(&mut rt);
        assert!(words(&rt,"gone"),"recorded folder name stays, not the current project");
        start_from_composer(&mut rt,keyboard,"Do not lose these words.");
        pump(&mut rt,"folder refusal and returned draft",|rt|rt.state.draft.text=="Do not lose these words." && rt.state.status.contains("that folder is not there any more"));
        assert!(rt.accessibility_json().to_string().contains("that folder is not there any more"));
        assert!(carried_metas(&p,id).is_empty(),"no turn was started elsewhere");
        assert_eq!(std::fs::read_dir(p.1.ledger_dir().unwrap()).unwrap().flatten().filter(|e|e.path().extension().is_some_and(|s|s=="jsonl")).count(),1);
    }
}
