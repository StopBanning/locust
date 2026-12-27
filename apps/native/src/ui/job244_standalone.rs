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
    s.org=crate::org::load_org(&f.store);
    let mut mate=teammate(&f.dirs.0,"ask");mate.runtime=Some(f.runtime.into());mate.model=Some(f.model.into());
    apply_team(&mut s,vec![mate]);
    s.home.folder_path=Some(f.dirs.0.join("work").to_string_lossy().into_owned());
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
    send(&mut rt,"Made-up first standalone question.");
    pump(&mut rt,"first standalone completion",|s|turn_done(&f,s,"Made-up first standalone question.","run.completed"));
    let first=f.id_of("Made-up first standalone question.").unwrap();assert_eq!(f.meta(&first)["runtime"],runtime);
    settle(&mut rt);
    assert!(shown(&rt,reply),"actual first reply is drawn for {runtime}");
    let conversation=rt.state.ledger.as_ref().unwrap().conversation.conversation_id.clone();

    f.phase("follow");
    send(&mut rt,"Made-up standalone follow-up.");
    pump(&mut rt,"standalone follow-up completion",|s|turn_done(&f,s,"Made-up standalone follow-up.","run.completed"));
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
    pump(&mut rt,"stand-in waiting while the actual Stop is available",|s|f.dirs.0.join("held").exists()&&can_stop(s)&&f.id_of("Made-up standalone turn to stop.").is_some()
        && (driver!="opencode1" || std::fs::read_to_string(f.dirs.0.join("work/opencode-requests.jsonl")).unwrap_or_default().matches("prompt_async").count()>=3));
    click(&mut rt,"send");
    pump(&mut rt,"standalone Stop receipt",|s|turn_done(&f,s,"Made-up standalone turn to stop.","run.cancelled"));
    let stopped=f.id_of("Made-up standalone turn to stop.").unwrap();assert_eq!(f.meta(&stopped)["continuesFrom"]["missionId"],follow);
    assert!(rt.state.ledger.as_ref().unwrap().items.iter().any(|i|matches!(i,ledger::Item::Note{text,..} if text=="Stopped")));
    settle(&mut rt);
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t.contains("Stopped")||t.contains("You stopped"))));

    f.phase("fail");
    send(&mut rt,"Made-up standalone failure question.");
    pump(&mut rt,"standalone failure receipt",|s|turn_done(&f,s,"Made-up standalone failure question.","run.failed"));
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

#[test] fn job244_standalone_opencode2(){run_path("opencode","opencode/beam-free","opencode2","Standalone answer");}
#[test] fn job244_standalone_opencode1(){run_path("opencode","opencode/beam-free","opencode1","Served hello.");}
