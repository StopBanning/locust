//! Job232 D, from FirstLaunch.tsx:269–297, 517–548,702–704 and
//! App.tsx:8905–8906,9954–9964,10107–10110. One mounted first hour,
//! on a fresh profile, only fake discovery/sign-in/agent transport.
use super::*;
use locust_core::agents::{Auth, Found, Probe};
use locust_core::discovery_service::{DiscoveryService, Seams};
use std::sync::{Arc, Mutex};

fn agent(id: &str, display: &str, probe: Probe) -> Found {
    Found {
        id: id.into(), display_name: display.into(), installed: probe != Probe::Missing,
        version: (probe != Probe::Missing).then(|| "1.0.0".into()),
        ready: probe == Probe::Ready,
        auth: match probe {
            Probe::Ready => Auth::Authenticated, Probe::AuthRequired => Auth::Unauthenticated, _ => Auth::Unknown
        },
        status: probe, unsupported_note: None, through_cli: false, checking: false,
    }
}

fn words(rt: &Runtime<State>, key: &str) -> String {
    rt.elements().into_iter().find(|e|!e.exiting && e.key.as_deref()==Some(key))
        .and_then(|e|e.text).unwrap_or_else(||panic!("missing words {key}"))
}
fn placeholder(rt: &Runtime<State>, expected: &str) {
    let tree=rt.accessibility_tree();
    let input=tree.nodes.iter().find(|(_, n)| n.author_id()==Some("composer")).map(|(_,n)|n).expect("real composer");
    assert_eq!(input.placeholder(),Some(expected));
}
fn standin_discovery(found: Arc<Mutex<Vec<Found>>>) -> &'static DiscoveryService {
    crate::agents_section::use_discovery(DiscoveryService::new(Seams {
        probe: Box::new(move || found.lock().unwrap().clone()),
        now: Box::new(||0), ttl_ms: 10_000, held: Box::new(||None),
    }))
}
fn ask(rt: &mut Runtime<State>, service: &'static DiscoveryService) {
    service.invalidate();
    rt.update(|s,_| crate::agents_section::request(s));
    let until=std::time::Instant::now()+Duration::from_secs(30);
    loop {
        rt.update(|s,_| { crate::agents_section::poll(s); });
        rt.frame(0.016);
        if !rt.state.settings_panel.agents_job.is_pending() { break; }
        assert!(std::time::Instant::now()<until,"discovery had no answer");
        std::thread::yield_now();
    }
    // Latest can settle between the poll and is_pending. The answer is
    // still in its slot until the next actual poll takes it.
    rt.update(|s,_| { crate::agents_section::poll(s); });
    settle(rt);
}

// Probe order is intentionally different from the Settings alphabetical bands;
// a planned runtime cannot be installed from the Home panel.
#[test]
fn job232_d_home_and_settings_have_their_own_agent_order() {
    let mut s=State::default();
    s.settings_panel.agents=Some(vec![
        agent("codex","Codex CLI",Probe::Ready),
        agent("gemini","Gemini CLI",Probe::Missing),
        agent("claude","Claude Code",Probe::Ready),
        agent("cursor","Cursor Agent",Probe::AuthRequired),
        agent("opencode","OpenCode",Probe::Missing),
    ]);
    let mut rt=Box::new(Runtime::new(s,|s,_| crate::agents_section::home_section(s,&Palette::new(true)),
        (1000.0,1200.0),Env::new(true,1.0)));
    settle(&mut rt);
    assert_eq!(words(&rt,"home-agents-expanded-title"),"Connected accounts");
    assert_eq!(words(&rt,"agents-head-note"),"2 ready");
    let row=|id:&str|rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(&format!("agents-row-{id}"))).unwrap().target;
    let codex=row("codex");let claude=row("claude");let cursor=row("cursor");
    assert!(codex[0]<claude[0] && (codex[1]-claude[1]).abs()<0.5);
    assert!(cursor[1]>codex[1]);
    assert!(rt.find("agents-row-gemini").is_none());

    // Signed-out still counts as installed, but none connected: free start leads
    // on Home. Settings leaves the signed-out runtime ahead of missing ones.
    rt.update(|s,_|s.settings_panel.agents=Some(vec![agent("codex","Codex CLI",Probe::AuthRequired), agent("opencode","OpenCode",Probe::Missing)]));
    settle(&mut rt);
    let row=|id:&str|rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(&format!("agents-row-{id}"))).unwrap().target;
    assert!(row("opencode")[0]<row("codex")[0]);

    let mut state=State::default();
    state.settings_panel.agents=rt.state.settings_panel.agents.clone();
    drop(rt);
    let mut settings=Box::new(Runtime::new(state,|s,_| crate::agents_section::section(s,&Palette::new(true)),
        (1000.0,1200.0),Env::new(true,1.0)));
    settle(&mut settings);
    let order=|id:&str|settings.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(&format!("agents-row-{id}"))).unwrap().target[1];
    assert!(order("codex")<order("opencode"));
    assert!(settings.find("agents-lede").is_some());
}

fn first_hour_models(s:&mut State,id:String) {
    s.models.insert(id.clone(),vec![engine::Models {
        teammate: Some(id), runtime:"codex".into(),model:Some("synthetic-model".into()),effort:None,
        models:vec![engine::Model{id:"synthetic-model".into(),name:"Synthetic".into(),efforts:vec![]}],
    }]);
}

fn new_state(store: &Store, work: &Path) -> State {
    let mut s=State::default();
    s.engine=Some(Kind::Native);s.browser.initialized=true;s.data=Some(store.clone());
    s.home.folder_path=Some(work.to_string_lossy().into_owned());s.layout_pref="wide".into();
    // No model probe from opening the create dialog; the provided model is synthetic.
    s.models.insert(LEDGER_TARGET.into(),vec![engine::Models {
        teammate: None, runtime: "codex".into(), model: Some("synthetic-model".into()), effort: None,
        models: vec![engine::Model {id:"synthetic-model".into(),name:"Synthetic".into(),efforts:vec![]}],
    }]);
    crate::pages::show(&mut s,crate::pages::Page::Home);
    s
}

#[test]
fn job232_d_first_hour_survives_each_discovery_and_the_same_conversation_reopens() {
    // The engine hooks plus discovery fixture are process-owned. Keep the
    // actual witness in one separate process, even under cargo test.
    const CHILD: &str="LOCUST_TEST_JOB232_FIRST_HOUR_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name=concat!(module_path!(),"::job232_d_first_hour_survives_each_discovery_and_the_same_conversation_reopens");
        let name=name.split_once("::").map_or(name,|(_,rest)|rest);
        let out=std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact",name,"--nocapture"])
            .env(CHILD,"1").output().unwrap();
        assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
            "{}\n{}",String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr));
        return;
    }
    let root=std::env::temp_dir().join(format!("locust-first-hour-{}-{}",std::process::id(),TEMP_ID.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
    let _dirs=Dirs(root.clone());
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    let work=root.join("work");std::fs::create_dir_all(&work).unwrap();
    let store=Store::new(root.join("native"),root.join("electron")).unwrap();
    store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[],"missionOwners":{},"settings":{}})).unwrap();
    native::set_open_folder(&store,&work).unwrap();
    let guard=native::hooks::install(store.clone(),fake("m1-app-server.py","first-hour"));
    MODEL_REQUEST.with(|request| request.set(Some(first_hour_models)));
    let found=Arc::new(Mutex::new(vec![agent("opencode","OpenCode",Probe::Missing),agent("codex","Codex CLI",Probe::Missing)]));
    let service=standin_discovery(found.clone());
    crate::agents_section::set_npm_stand_in(Some(true));
    let mut rt=Box::new(Runtime::new(new_state(&store,&work),view,(1215.0,1400.0),Env::new(true,1.0)));
    settle(&mut rt);
    assert!(rt.state.teammates.is_empty());
    assert_eq!(words(&rt,"home-discovery-claim"),"looking for the AI agents on this machine");
    assert!(rt.find("agents-head-note").is_none());
    ask(&mut rt, service);
    assert_eq!(words(&rt,"agents-head-note"),"2 known · none installed yet");
    assert!(rt.find("agents-row-opencode").is_some() && rt.find("agents-row-codex").is_none());
    assert!(rt.find("home-agents-others").is_some());

    // The first teammate is created by the real Home chip and form, not by seeding a roster.
    click_into_view(&mut rt,"home-templates-new-teammate");
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    settle(&mut rt);
    assert!(rt.find("team-form").is_some());
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Home));
    click(&mut rt,"person-field-0");rt.paste("Made-up teammate");rt.frame(0.016);
    click(&mut rt,"team-save");
    crate::people_panel::wait_form_write_test(&mut rt);
    assert!(rt.find("team-form").is_none(), "Create must close its actual dialog");
    assert_eq!(rt.state.teammates.len(),1);
    let mate=rt.state.teammates[0].id.clone();
    placeholder(&rt,"Install an AI agent to start…");
    // New teammate in the populated Team card opens the same form over Home.
    click_into_view(&mut rt,"home-new-teammate");
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    settle(&mut rt);
    assert!(rt.find("team-form").is_some() && crate::pages::is(&rt.state,crate::pages::Page::Home));
    click(&mut rt,"team-cancel");
    click_into_view(&mut rt,&format!("home-card-{mate}"));
    assert!(rt.find("home-cover").is_some() && rt.find("idle-name").is_none());
    placeholder(&rt,"Install an AI agent to start…");
    // The derived Home still owns the New teammate modal, even though the
    // selected recipient and its draft remain the conversation's own.
    click_into_view(&mut rt,"home-new-teammate");
    rt.update(|s,_| crate::people_panel::wait_for_form_test(s));
    settle(&mut rt);
    assert!(rt.find("team-form").is_some());
    assert_eq!(rt.state.teammates[rt.state.selected].id,mate);
    click(&mut rt,"team-cancel");

    *found.lock().unwrap()=vec![agent("opencode","OpenCode",Probe::Missing),agent("codex","Codex CLI",Probe::AuthRequired)];
    ask(&mut rt,service);
    assert!(rt.find("agents-sign-in-codex").is_some());
    placeholder(&rt,"Install an AI agent and sign in to start…");
    click_into_view(&mut rt,"agents-sign-in-codex");
    assert!(rt.find("agents-sign-in-opened-codex").is_some(),"the real Sign in button offers its opened receipt (fake opener)");
    *found.lock().unwrap()=vec![agent("opencode","OpenCode",Probe::Missing),agent("codex","Codex CLI",Probe::Ready)];
    let now=std::time::Instant::now()+Duration::from_secs(2);
    rt.update(|s,_| crate::agents_section::window_focused(s,now));
    ask(&mut rt,service);
    assert_eq!(words(&rt,"idle-name"),"Made-up teammate");
    placeholder(&rt,"Message Made-up teammate…");

    // Pick the fake model through the real picker, never ask the machine for one.
    click(&mut rt,"model-chip");
    click(&mut rt,"model-search"); rt.paste("Synthetic"); rt.frame(0.016);
    click(&mut rt,"model-codex-synthetic-model");

    // The actual fake Codex records an ordinary answer and a resume.
    type_and_send(&mut rt,"Synthetic prompt");
    pump(&mut rt,"first-hour first answer",answered);
    settle(&mut rt);
    let drawn=|rt:&Runtime<State>,text:&str|rt.elements().into_iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t.contains(text)));
    assert!(drawn(&rt,"Synthetic prompt") && drawn(&rt,"Hello world"));
    let first_meta=&rt.state.ledger.as_ref().unwrap().snapshot.turn_metas[0];
    assert_eq!(first_meta.mode.as_deref(),Some("accept-edits"));
    assert_eq!(first_meta.sandbox,"workspace-write");
    let first=first_meta.mission_id.clone();
    let _guard=scenario(&store,guard,"resume-first-hour");
    type_and_send(&mut rt,"Synthetic follow-up");
    pump(&mut rt,"first-hour second answer",|s|s.flight.is_none()&&s.ledger.as_ref().is_some_and(|p|!p.loading&&!p.snapshot.running&&p.snapshot.turn_metas.len()==2));
    settle(&mut rt);
    assert!(drawn(&rt,"Synthetic follow-up"));
    assert_eq!(rt.state.ledger.as_ref().unwrap().snapshot.turn_metas[0].mission_id,first);

    // Drop the headless window and open a new one on the same profile.
    // This is a window reopen, not an OS relaunch or a second provider.
    drop(rt);
    let mut state=new_state(&store,&work);
    let raw=people::team(&store).unwrap();
    let team=native::parse_roster(&raw.to_string()).unwrap();
    apply_team_loaded(&mut state,team,raw);
    refresh_recent(&mut state);
    let mut reopened=Box::new(Runtime::new(state,view,(1215.0,1400.0),Env::new(true,1.0)));
    pump(&mut reopened,"first-hour history on reopening",|s|!s.recent.is_empty());
    let row=reopened.state.recent.iter().find(|r|r.teammate=="Made-up teammate").unwrap().id.clone();
    click(&mut reopened,&format!("recent-{row}"));
    pump(&mut reopened,"first-hour reopened two turns",|s|s.ledger.as_ref().is_some_and(|p|!p.loading&&p.snapshot.turn_metas.len()==2));
    settle(&mut reopened);
    assert!(drawn(&reopened,"Synthetic prompt") && drawn(&reopened,"Synthetic follow-up") && drawn(&reopened,"Hello world"));
    assert_eq!(reopened.state.ledger.as_ref().unwrap().snapshot.turn_metas[0].mission_id,first);
}

// A first unanswered discovery with an existing recipient must not be
// confused with a confirmed absent agent; a later failure keeps the last
// honest words. Presses from another test never reach a real provider.
#[test]
fn job232_d_pending_and_failed_discovery_are_not_confirmed_absence() {
    let mut s=State::default();
    crate::home_panel::home_reference_scene(&mut s);
    s.browser.initialized=true;
    s.settings_panel.agents=None;
    s.nothing_installed=false;
    s.selected_ready=true;
    let (release, held)=std::sync::mpsc::channel::<()>();
    s.settings_panel.agents_job.request(held,|held| {
        held.recv().unwrap();
        Err(locust_core::discovery_service::DISCOVERY_FAILED)
    });
    let mut rt=Box::new(Runtime::new(s,view,(1215.0,1000.0),Env::new(true,1.0)));
    settle(&mut rt);
    placeholder(&rt,"Looking for the AI agents on this machine…");
    assert!(!rt.state.nothing_installed);
    release.send(()).unwrap();
    let land=|rt:&mut Runtime<State>| {
        let deadline=std::time::Instant::now()+Duration::from_secs(30);
        while rt.state.settings_panel.agents_job.is_pending() {
            rt.update(|s,_| { crate::agents_section::poll(s); });
            assert!(std::time::Instant::now()<deadline);
            std::thread::yield_now();
        }
        // Landing on the worker is not the same as taking the answer.
        rt.update(|s,_| { crate::agents_section::poll(s); });
        settle(rt);
    };
    land(&mut rt);
    placeholder(&rt,"Locust could not look for AI agents on this machine…");
    assert!(rt.state.settings_panel.agents.is_none() && !rt.state.nothing_installed);
    rt.update(|s,_| s.settings_panel.agents_job.request((),|()|Ok(vec![
        agent("codex","Codex CLI",Probe::Missing),
        agent("opencode","OpenCode",Probe::Missing),
    ])));
    land(&mut rt);
    placeholder(&rt,"Install an AI agent to start…");
    assert!(rt.state.nothing_installed);
    rt.update(|s,_| s.settings_panel.agents_job.request((),|()|Err(locust_core::discovery_service::DISCOVERY_FAILED)));
    land(&mut rt);
    placeholder(&rt,"Install an AI agent to start…");
    assert!(rt.state.nothing_installed && rt.state.settings_panel.agents.is_some());
}

#[test]
fn job234_home_has_no_global_check_again_but_settings_keeps_it() {
    let mut s=State::default();
    s.settings_panel.agents=Some(vec![agent("codex","Codex CLI",Probe::Ready)]);
    let mut rt=Box::new(Runtime::new(s,|s,_|crate::agents_section::home_section(s,&Palette::new(true)),
        (1120.0,720.0),Env::new(true,1.0)));
    settle(&mut rt);
    assert!(rt.find("agents-row-codex").is_some());
    assert!(rt.find("agents-check-again").is_none(),"FirstLaunch has no global discovery footer");
    drop(rt);
    job234_settings_retains_recheck();
}

#[inline(never)]
fn job234_settings_retains_recheck() {
    let mut s=State::default();
    s.settings_panel.agents=Some(vec![agent("codex","Codex CLI",Probe::Ready)]);
    let mut rt=Box::new(Runtime::new(s,|s,_|crate::agents_section::section(s,&Palette::new(true)),
        (1120.0,720.0),Env::new(true,1.0)));
    settle(&mut rt);
    assert!(rt.find("agents-check-again").is_some());
}
