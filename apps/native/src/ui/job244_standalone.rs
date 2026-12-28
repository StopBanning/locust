//! Job244 row 59: real mounted composer → native admission → stand-in driver,
//! followed by another turn, Stop and a failed launch/stream in that same thread.
use super::*;

struct Fixture {
    dirs: Dirs,
    store: Store,
    runtime: &'static str,
    model: &'static str,
}
impl Fixture {
    fn make(runtime:&'static str,model:&'static str)->Self {
        let root=std::env::temp_dir().join(format!("locust-job244-standalone-{}-{}",std::process::id(),TEMP_ID.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        let store=Store::new(root.join("native"),root.join("electron")).unwrap();
        std::fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
        store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[
            {"teammateId":"tm_codec","name":"Codec","role":"Code & Migrations","hue":"teal","createdAt":"2026-12-01T00:00:00Z","folder":root.join("work"),
            "route":{"runtime":runtime,"model":model,"mode":"ask"}}],
            "missionOwners":{},"settings":{}})).unwrap();
        native::set_open_folder(&store,&root.join("work")).unwrap();
        Self{dirs:Dirs(root),store,runtime,model}
    }
    fn phase(&self,phase:&str){std::fs::write(self.dirs.0.join("phase"),phase).unwrap();}
    fn id_of(&self,name:&str)->Option<String>{
        first_records(&self.store).iter().find_map(|r|r["metadata"]["prompt"].as_str()
            .filter(|s|s.ends_with(name)).and_then(|_|r["metadata"]["missionId"].as_str()).map(str::to_owned))
    }
    fn meta(&self,id:&str)->Value{
        first_records(&self.store).into_iter().find(|r|r["metadata"]["missionId"]==id).unwrap()["metadata"].clone()
    }
}
#[inline(never)]
fn state(f:&Fixture)->State {
    let mut s=State::default();s.engine=Some(Kind::Native);s.data=Some(f.store.clone());s.browser.initialized=true;
    if matches!(f.runtime,"cursor"|"copilot"|"muse"|"antigravity") {
        use locust_core::agents::{Found,Auth,Probe};
        // A completed local fake discovery, just as a signed-in installed
        // agent would be advertised. No real executable discovery needed.
        s.settings_panel.agents=Some(vec![Found{
            id:f.runtime.into(),display_name:locust_core::failure_words::runtime_display_name(f.runtime).into(),
            installed:true,version:Some("1.0.0".into()),auth:Auth::Authenticated,ready:true,status:Probe::Ready,
            unsupported_note:None,through_cli:f.runtime=="antigravity",checking:false,
        }]);
    }
    s.org=crate::org::load_org(&f.store);
    let mut mate=teammate(&f.dirs.0,"ask");mate.runtime=Some(f.runtime.into());mate.model=Some(f.model.into());
    apply_team(&mut s,vec![mate]);
    s.home.folder_path=Some(f.dirs.0.join("work").to_string_lossy().into_owned());
    // Home addresses nobody (App.tsx:735–744). Its unchosen route follows
    // actual discovery, not the first teammate's saved route (App.tsx:2605–
    // 2619; status.ts:99–115). Give this stand-in a ready discovery receipt.
    if f.runtime == "kilo" {
        use locust_core::agents::{Auth, Found, Probe};
        s.settings_panel.agents = Some(vec![Found {
            id: "kilo".into(), display_name: "Kilo".into(), installed: true,
            version: Some("7.8.18".into()), auth: Auth::NotApplicable, ready: true,
            status: Probe::Ready, unsupported_note: None, through_cli: false, checking: false,
        }]);
    }
    crate::pages::show(&mut s,crate::pages::Page::Home);s
}
#[inline(never)]
fn mounted(f:&Fixture)->Box<Runtime<State>> {
    let mut rt=Box::new(Runtime::new(state(f),view,(1240.,860.),Env::new(true,1.)));
    rt.on_key=Some(crate::on_key);rt.frame(0.0);rt
}
fn turn_done(f:&Fixture,s:&State,prompt:&str,terminal:&str)->bool{
    f.id_of(prompt).is_some_and(|id|s.flight.is_none()&&s.ledger.as_ref().is_some_and(|p|
        !p.loading&&!p.snapshot.running&&p.snapshot.tip==id)&&kinds(&f.store,&id).iter().any(|k|k==terminal))
}
// A timeout must distinguish an actual engine refusal/ending from a
// presentation wait that chose the wrong tip. Only synthetic record facts,
// not captured provider text or filesystem paths, enter the test log.
fn witness(f:&Fixture,s:&State)->String {
    let records=first_records(&f.store).into_iter().map(|r|{
        let m=&r["metadata"];
        let id=m["missionId"].as_str().unwrap_or("");
        let phase=["Made-up first standalone question.","Made-up standalone follow-up.",
            "Made-up standalone turn to stop.","Made-up standalone failure question."]
            .into_iter().find(|p|m["prompt"].as_str().is_some_and(|text|text.ends_with(p)));
        (id.to_owned(),m["runtime"].as_str().map(str::to_owned),phase,kinds(&f.store,id))
    }).collect::<Vec<_>>();
    let launches=std::fs::read_to_string(f.dirs.0.join("launches")).unwrap_or_default();
    format!("launches={launches:?}; durable records={records:?}; mounted tip={:?}; mounted assistant/error items={:?}; flight={}",
        s.ledger.as_ref().map(|p|(&p.snapshot.tip,p.loading,p.snapshot.running,p.snapshot.failed)),
        s.ledger.as_ref().map(|p|p.items.iter().map(|i|match i {
            ledger::Item::Assistant{text,..}=>format!("assistant: {} characters",text.chars().count()),
            ledger::Item::Note{level,..}=>format!("note: {level}"),
            _=>"other".into(),
        }).collect::<Vec<_>>()),s.flight.is_some())
}
fn wait(f:&Fixture,rt:&mut Runtime<State>,words:&str,done:impl FnMut(&State)->bool){
    pump_saying(rt,words,done,|s|witness(f,s));
}
fn send(rt:&mut Runtime<State>,words:&str){
    // A real typed/pasted composer prompt, Return, then wait on the mounted
    // ledger; no direct native::send call in this test.
    type_and_send(rt,words);
}
fn shown(rt:&Runtime<State>,words:&str)->bool{
    rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|s|s.contains(words)))
}

fn run_path(runtime:&'static str,model:&'static str,driver:&str,reply:&str) {
    let f=Fixture::make(runtime,model);
    let mut args=vec![format!("{}/scripts/fixtures/job244-standalone.py",env!("CARGO_MANIFEST_DIR")),driver.into(),f.dirs.0.to_string_lossy().into_owned()];
    if driver=="opencode1"{args.push("serve".into());}
    if driver=="opencode2"||driver=="kilo"{args.push("acp".into());}
    let _hook=native::hooks::install(f.store.clone(),Some((PathBuf::from("python3"),args)));
    f.phase("first");
    let mut rt=mounted(&f);settle(&mut rt);
    // Home's composer is intentionally unaddressed (App.tsx onHome).
    // These print agents are selected by their real teammate row, not by
    // merely creating a teammate in the fixture and assuming Home uses it.
    if matches!(driver,"cursor"|"copilot"|"muse"|"antigravity") {
        let control=if rt.find("teammate-tm_codec").is_some(){"teammate-tm_codec"}else{"rail-tm_codec"};
        click(&mut rt,control);
        assert!(crate::pages::is(&rt.state,crate::pages::Page::Conversation));
        let target=composer_target(&rt.state).expect("selected teammate composer");
        assert_eq!(target.teammate.id,"tm_codec");
        assert_eq!(crate::thread_view::route_on_the_chip(&rt.state,&target).0,runtime);
        let chip=text_in(&rt,"model-chip").join(" ");
        assert!(chip.contains(locust_core::teammate_tooltip::short_runtime_name(runtime)),
            "chosen print-agent route is visibly named, got {chip:?}");
    } else if driver == "kilo" {
        let chip = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("model-chip"))
            .and_then(|e| e.label).expect("the Home composer has its agent chip");
        assert!(chip.contains("Kilo") && !chip.contains("OpenCode"), "the real Home route is Kilo: {chip}");
    }
    send(&mut rt,"Made-up first standalone question.");
    // Admission itself has one complete mission.created header. Check the
    // exact selected runtime before asking for its separate terminal receipt.
    wait(&f,&mut rt,"first standalone admitted address",|_|f.id_of("Made-up first standalone question.").is_some());
    let admitted=f.id_of("Made-up first standalone question.").unwrap();
    assert_eq!(f.meta(&admitted)["runtime"],runtime,"the selected route is the actual admitted ledger runtime");
    wait(&f,&mut rt,"first standalone completion",|s|turn_done(&f,s,"Made-up first standalone question.","run.completed"));
    let first=f.id_of("Made-up first standalone question.").unwrap();assert_eq!(f.meta(&first)["runtime"],runtime);
    if driver == "kilo" {
        assert_eq!(f.meta(&first)["model"], locust_core::runtime::kilo::AUTO_FREE_MODEL);
    }
    settle(&mut rt);
    assert!(shown(&rt,reply),"actual first reply is drawn for {runtime}");
    let conversation=rt.state.ledger.as_ref().unwrap().conversation.conversation_id.clone();

    f.phase("follow");
    send(&mut rt,"Made-up standalone follow-up.");
    wait(&f,&mut rt,"standalone follow-up completion",|s|turn_done(&f,s,"Made-up standalone follow-up.","run.completed"));
    let follow=f.id_of("Made-up standalone follow-up.").unwrap();
    assert_ne!(first,follow);assert_eq!(f.meta(&follow)["runtime"],runtime);
    assert_eq!(f.meta(&follow)["continuesFrom"]["missionId"],first);
    assert_eq!(rt.state.ledger.as_ref().unwrap().conversation.conversation_id,conversation);
    settle(&mut rt);
    let pane=rt.state.ledger.as_ref().unwrap();
    assert!(pane.items.iter().filter(|i|matches!(i,ledger::Item::Assistant{text,..} if text.contains(reply))).count()>=2,
        "both words are read through the same conversation, not a new thread");
    assert!(shown(&rt,reply));

    f.phase("hold");
    send(&mut rt,"Made-up standalone turn to stop.");
    wait(&f,&mut rt,"stand-in waiting while the actual Stop is available",|s|f.dirs.0.join("held").exists()&&can_stop(s)&&f.id_of("Made-up standalone turn to stop.").is_some()
        && (driver!="opencode1" || std::fs::read_to_string(f.dirs.0.join("work/opencode-requests.jsonl")).unwrap_or_default().matches("prompt_async").count()>=3));
    click(&mut rt,"send");
    wait(&f,&mut rt,"standalone Stop receipt",|s|turn_done(&f,s,"Made-up standalone turn to stop.","run.cancelled"));
    let stopped=f.id_of("Made-up standalone turn to stop.").unwrap();assert_eq!(f.meta(&stopped)["continuesFrom"]["missionId"],follow);
    if driver == "kilo" { assert_eq!(f.meta(&stopped)["runtime"],"kilo"); }
    assert!(rt.state.ledger.as_ref().unwrap().items.iter().any(|i|matches!(i,ledger::Item::Note{text,..} if text=="Stopped")));
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t.contains("Stopped")||t.contains("You stopped"))));

    f.phase("fail");
    send(&mut rt,"Made-up standalone failure question.");
    wait(&f,&mut rt,"standalone failure receipt",|s|turn_done(&f,s,"Made-up standalone failure question.","run.failed"));
    let failed=f.id_of("Made-up standalone failure question.").unwrap();
    assert_eq!(f.meta(&failed)["runtime"],runtime);
    assert_eq!(f.meta(&failed)["continuesFrom"]["missionId"],stopped);
    assert!(rt.state.ledger.as_ref().unwrap().snapshot.failed);
    settle(&mut rt);
    assert!(rt.state.ledger.as_ref().unwrap().items.iter().any(|i|matches!(i,ledger::Item::Note{level,..} if level=="error")));
    assert!(!rt.state.ledger.as_ref().unwrap().snapshot.running);
    assert_eq!(std::fs::read_to_string(f.dirs.0.join("launches")).unwrap(),"first\nfollow\nhold\nfail\n","no hidden repeat launch");
    if driver=="kilo"||driver=="opencode2"{
        let methods=std::fs::read_to_string(f.dirs.0.join("methods")).unwrap();
        let rows:Vec<Value>=methods.lines().map(|l|serde_json::from_str(l).unwrap()).collect();
        assert!(rows.iter().any(|r|r["phase"]=="first"&&r["method"]=="session/new"));
        assert!(rows.iter().any(|r|r["phase"]=="follow"&&r["method"]=="session/load"&&r["params"]["sessionId"]=="fixture-session"));
    }
}

// Job245: Kilo's whole real-window journey, with only its own synthetic discovery ready.
#[test] fn job245_standalone_kilo(){run_path("kilo","kilo/kilo-auto/free","kilo","Standalone answer");}

#[test] fn job244_standalone_opencode2(){run_path("opencode","opencode/beam-free","opencode2","Standalone answer");}
#[test] fn job244_standalone_opencode1(){run_path("opencode","opencode/beam-free","opencode1","Served hello.");}


#[test] fn job245_standalone_cursor(){run_path("cursor","account-default","cursor","Pebble");}
#[test] fn job245_standalone_copilot(){run_path("copilot","account-default","copilot","OK");}
#[test] fn job245_standalone_muse(){run_path("muse","account-default","muse","echo: Reply with exactly PING");}
#[test] fn job245_standalone_antigravity(){run_path("antigravity","account-default","antigravity","hello from a file");}
