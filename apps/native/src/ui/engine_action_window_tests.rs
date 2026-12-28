//! The picture can offer a control. Only the worker's real engine answer may
//! stop, steer, delete or close; an unknown must not become permission.
use super::*;
use locust_core::engine_api::{EngineApi, PresentationReads};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const ID: &str = "m_fixture";
const LIMIT: Duration = Duration::from_secs(30);

#[derive(Debug)]
enum Call { Read(std::thread::ThreadId), Stop(String), Steer(String, String, std::thread::ThreadId) }
enum Reply { Read(Result<Vec<String>, String>), Steer(locust_core::mid_turn::Given) }
struct EngineStandIn {
    known: Arc<PresentationReads>,
    calls: mpsc::Sender<Call>,
    answers: Mutex<mpsc::Receiver<Reply>>,
    window: std::thread::ThreadId,
}
impl EngineApi for EngineStandIn {
    fn presentation_snapshot(&self) -> Option<Arc<PresentationReads>> { Some(self.known.clone()) }
    fn running_now(&self) -> Result<Vec<String>, String> {
        let here = std::thread::current().id();
        self.calls.send(Call::Read(here)).unwrap();
        if here == self.window { return Err("The window must not wait for this answer.".into()); }
        match self.answers.lock().unwrap().recv_timeout(LIMIT).expect("release the read") {
            Reply::Read(result) => result,
            _ => panic!("not a read answer"),
        }
    }
    fn steer_message(&self, id: &str, words: &str, _: &str, _: &str) -> locust_core::mid_turn::Given {
        let here = std::thread::current().id();
        self.calls.send(Call::Steer(id.into(), words.into(), here)).unwrap();
        if here == self.window { return locust_core::mid_turn::Given::Refused; }
        match self.answers.lock().unwrap().recv_timeout(LIMIT).expect("release the steer") {
            Reply::Steer(result) => result,
            _ => panic!("not a steer answer"),
        }
    }
    fn stop(&self, id: &str) -> Result<String, String> { self.calls.send(Call::Stop(id.into())).unwrap(); Ok("Stop requested".into()) }
    fn send(&self, _: native::Send, _: native::Origin) -> Result<engine::Started, String> { panic!("no unrequested send") }
    fn running(&self) -> Vec<String> { panic!("legacy running read is not the action authority") }
    fn owns(&self, _: &str) -> bool { panic!("legacy owns read is not the action authority") }
    fn waiting(&self) -> Vec<approval::Request> { panic!("no synchronous cards") }
    fn taking_mid_turn(&self) -> Vec<String> { panic!("no synchronous steer read") }
    fn decide(&self, _: &str, _: approval::Decision, _: Option<String>) -> Result<(), String> { panic!("no decision") }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { panic!("no answer") }
    fn save_rule_and_decide(&self, _: &approval::Request, _: locust_core::approval_rules::RuleEffect) -> Result<(), String> { panic!("no rule") }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { panic!("no carry") }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn room_notices(&self) -> Vec<locust_core::room_tasks::RoomNotice> { panic!("no synchronous notice read") }
}
struct Rig {
    calls: mpsc::Receiver<Call>,
    answers: mpsc::Sender<Reply>,
    waker: Waker,
    wakes: mpsc::Receiver<()>,
}
impl Rig {
    fn new(live: bool) -> Self {
        let (sent, calls) = mpsc::channel();
        let (answers, held) = mpsc::channel();
        let (wake, wakes) = mpsc::channel();
        let waker: Waker = Arc::new(move || { let _ = wake.send(()); });
        let mut known = PresentationReads::default();
        if live { known.running.push(ID.into()); known.mid_turn.push(ID.into()); }
        known.end_attention = Some((vec![], vec![]));
        locust_core::engine_api::install(Arc::new(EngineStandIn {
            known: Arc::new(known), calls: sent, answers: Mutex::new(held), window: std::thread::current().id(),
        })).unwrap();
        Self { calls, answers, waker, wakes }
    }
    fn setup(&self, s: &mut State) {
        s.browser.initialized = true;
        s.settings_panel.agents = Some(vec![]);
        crate::read_engine_presentation(s);
        // Use the application's real waker setup without starting unrelated
        // discovery or profile loads in this isolated stand-in fixture.
        let demo = s.demo;
        s.demo = true;
        crate::setup_presentation(s, self.waker.clone(), false);
        s.demo = demo;
    }
    fn read(&self) {
        match self.calls.recv_timeout(LIMIT).expect("the actual press asks the real engine") {
            Call::Read(here) => assert_ne!(here, std::thread::current().id(), "the query must wait on a worker"),
            other => panic!("expected a read, got {other:?}"),
        }
    }
    fn drain(&self) { while self.wakes.try_recv().is_ok() {} }
    fn land(&self, rt: &mut rune::Runtime<State>, mut pending: impl FnMut(&State) -> bool, mut poll: impl FnMut(&mut State, &mut Tx) -> bool) {
        let until = Instant::now() + LIMIT;
        while pending(&rt.state) {
            self.wakes.recv_timeout(until.saturating_duration_since(Instant::now())).expect("the receipt wakes its window");
            rt.update_if(|s, tx| poll(s, tx));
            settle(rt);
        }
    }
}

fn child(name: &str) -> bool {
    const CHILD: &str = "LOCUST_ENGINE_ACTION_CHILD";
    if std::env::var_os(CHILD).is_some() { return true; }
    let name = format!("{}::{name}", module_path!());
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
        .env(CHILD, "1").output().unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(result.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&result.stderr));
    false
}
fn settle(rt: &mut rune::Runtime<State>) { for _ in 0..8 { rt.frame(0.05); } }
fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x,y); rt.pointer_up(x,y); settle(rt);
}
fn words(rt: &rune::Runtime<State>, said: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|s| s.contains(said)))
}
fn type_while_held(rt: &mut rune::Runtime<State>, key: &str) {
    press(rt, key);
    rt.key(rune::Key::Text("Still typing".into()).into());
    settle(rt);
    assert!(words(rt, "Still typing"), "a held authority query cannot freeze the real input");
}
fn thread_scene() -> State {
    let mut s = crate::messages::tests_live_state();
    s.engine = Some(Kind::Native);
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.tip = ID.into();
    pane.conversation.conversation_id = Some(ID.into());
    pane.items = vec![ledger::Item::User("Earlier words".into())];
    s.teammates = vec![pane.header.clone()];
    s.flight = Some(Flight { teammate_id: pane.header.id.clone(), conversation_id: Some(ID.into()), header: None, after_tip: None, message: None });
    s
}

// App.tsx:6343–6352, Composer.tsx:2315–2333: Stop asks the real owner once,
// and the window can still draw and type while the answer is in flight.
#[test]
fn job211_stop_asks_the_fresh_owner_on_a_worker_once() {
    if !child("job211_stop_asks_the_fresh_owner_on_a_worker_once") { return; }
    let rig = Rig::new(true);
    let mut s = thread_scene();
    let (_temp, store) = crate::org::tests::temp_store();
    let _hooks = native::hooks::install(store.clone(), None);
    s.data = Some(store);
    rig.setup(&mut s);
    let mut rt = rune::Runtime::new(s, crate::view, (1440., 1000.), rune::Env::new(true, 1.));
    settle(&mut rt);
    press(&mut rt, "send");
    rig.read();
    assert!(words(&rt, "Stopping…"));
    press(&mut rt, "send");
    assert!(rig.calls.try_recv().is_err(), "second Stop not sent");
    type_while_held(&mut rt, "composer");
    rig.drain();
    rig.answers.send(Reply::Read(Ok(vec![ID.into(), "m_elsewhere".into()]))).unwrap();
    match rig.calls.recv_timeout(LIMIT).unwrap() {
        Call::Stop(id) => assert_eq!(id, ID),
        other => panic!("wrong action: {other:?}"),
    }
    rig.land(&mut rt, |s| s.stop_acknowledged.is_none(), |s,tx| crate::poll_data(s, 1., tx));
    assert!(rig.calls.try_recv().is_err());
    assert!(words(&rt, "Still typing"));
}

// Composer.tsx:1951; App.tsx:7383–7405,11202–11216: only the exact live
// run can take these words; a refusal returns the same queued row.
#[test]
fn job211_send_now_waits_for_the_actual_runs_answer_and_restores_a_refusal() {
    if !child("job211_send_now_waits_for_the_actual_runs_answer_and_restores_a_refusal") { return; }
    let rig = Rig::new(true);
    let (_temp, store) = crate::org::tests::temp_store();
    let _hooks = native::hooks::install(store.clone(), None);
    let mut s = thread_scene();
    s.data = Some(store);
    rig.setup(&mut s);
    s.queue_rows.push(composer::QueuedRow { id:"queue_fixture".into(), key:ID.into(), wait_for:None, text:"Queued words".into(),
        origin:composer::Origin::Person, attachments:vec![], issue:None, restored:false, held:None, retry_at:None, tries: None, cloud_runtime: None, cloud_after: None });
    let mut rt = rune::Runtime::new(s, crate::view,(1440., 1000.), rune::Env::new(true, 1.));
    settle(&mut rt);
    press(&mut rt, "queued-steer-now");
    match rig.calls.recv_timeout(LIMIT).unwrap() {
        Call::Steer(id, text, here) => { assert_eq!((id.as_str(), text.as_str()), (ID, "Queued words")); assert_ne!(here, std::thread::current().id()); }
        other => panic!("{other:?}"),
    }
    type_while_held(&mut rt, "composer");
    assert!(rig.calls.try_recv().is_err());
    rig.drain();
    rig.answers.send(Reply::Steer(locust_core::mid_turn::Given::Refused)).unwrap();
    rig.land(&mut rt, |s| !s.queue_rows.iter().any(|row| row.id=="queue_fixture"), |s,_| composer_wiring::settle_steer(s));
    assert!(words(&rt, "Queued words"));
    assert!(words(&rt, "Still typing"));
}

fn field(s: &State) -> El {
    rune::text_input(&s.draft, type_::BODY).key("held-action-field").w(320.0).on_edit(|s: &mut State| &mut s.draft)
}

#[test]
fn job211_delete_keeps_the_conversation_when_the_worker_knows_nothing() {
    if !child("job211_delete_keeps_the_conversation_when_the_worker_knows_nothing") { return; }
    let rig = Rig::new(false);
    let (_temp, store) = crate::org::tests::temp_store();
    let ledger = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger).unwrap();
    let live = ledger.join(format!("{ID}.jsonl"));
    std::fs::write(&live, "{}\n").unwrap();
    let mut s = State::default();
    s.data = Some(store);
    s.demo = true;
    s.recent.push(ConversationRow { id:ID.into(), teammate:"Wren".into(), title:"Keep this conversation".into(), started_by:"native".into(), state:"completed".into(), updated:"2026-01-01T00:00:00Z".into() });
    s.ledger_summaries.insert(ID.into(), ledger::Summary { mission_id:ID.into(), title:"Keep this conversation".into(), runtime:"codex".into(), ..Default::default() });
    rig.setup(&mut s);
    let mut rt = rune::Runtime::new(s, |s,_| col().child(field(s)).children(sidebar::delete_error_view(s,&Palette::new(true))).child(missions_screen::view(s, &Palette::new(true), false)),(1200., 1000.),rune::Env::new(true,1.));
    settle(&mut rt);
    press(&mut rt, &format!("missions-pick-{ID}"));
    press(&mut rt, "missions-delete");
    rt.state.missions.armed_at = None; // a second decision, not a double click
    press(&mut rt, "missions-delete");
    rig.read();
    type_while_held(&mut rt, "held-action-field");
    assert!(live.exists());
    press(&mut rt, "missions-delete");
    assert!(rig.calls.try_recv().is_err());
    rig.drain();
    rig.answers.send(Reply::Read(Err("No fresh engine answer".into()))).unwrap();
    rig.land(&mut rt, |s| s.conversation_delete_waiting, |s,_| sidebar::poll_deleting(s));
    assert!(live.exists(), "unknown never deletes work");
    assert!(words(&rt, "Keep this conversation"));
    assert_eq!(rt.state.status, "No fresh engine answer");
    assert!(words(&rt,"No fresh engine answer"));
}

// quit-guard.ts and index.ts:11497–11499: do not mistake an unanswered
// fresh read for idle; the person's request can still be cancelled.
#[test]
fn job211_quit_question_waits_off_the_window_and_does_not_quit_on_an_unknown() {
    if !child("job211_quit_question_waits_off_the_window_and_does_not_quit_on_an_unknown") { return; }
    let rig = Rig::new(false);
    let mut s = State::default();
    s.demo = true;
    rig.setup(&mut s);
    let mut rt = rune::Runtime::new(s, |s,_| col().child(field(s)).children(s.quit_guard.open.then(|| quit_guard_dialog::view(s, &Palette::new(true)))),(900., 600.),rune::Env::new(true,1.));
    rt.on_key = Some(crate::on_key);
    let quit = rune::KeyEvent { key:rune::Key::Command('q'), mods:rune::Mods{cmd:true,..Default::default()} };
    settle(&mut rt);
    rt.key(quit.clone());
    settle(&mut rt);
    rig.read();
    type_while_held(&mut rt, "held-action-field");
    rt.key(quit.clone());
    settle(&mut rt);
    assert!(rig.calls.try_recv().is_err());
    rig.drain();
    rig.answers.send(Reply::Read(Err("No fresh engine answer".into()))).unwrap();
    rig.land(&mut rt, |s| s.quit_guard.close_waiting, quit_guard_dialog::poll_close);
    assert!(!rt.state.quit_guard.quit_requested);
    assert!(words(&rt,"No fresh engine answer"));
    press(&mut rt,"quit-guard-cancel");
    rt.key(quit);
    settle(&mut rt);
    rig.read();
    rig.drain();
    rig.answers.send(Reply::Read(Ok(vec![ID.into()]))).unwrap();
    rig.land(&mut rt, |s| s.quit_guard.close_waiting, quit_guard_dialog::poll_close);
    assert!(words(&rt, "A teammate is still working."));
    assert!(rt.find("quit-guard-cancel").is_some());
}

#[test]
fn job211_own_copy_remove_waits_for_its_row_and_refuses_an_unknown() {
    if !child("job211_own_copy_remove_waits_for_its_row_and_refuses_an_unknown") { return; }
    let rig=Rig::new(false);
    let (_temp,store)=crate::org::tests::temp_store();
    let mut s=State::default();
    s.demo=true; s.data=Some(store.clone());
    let folder=store.root().to_string_lossy().into_owned();
    let mut copies=own_copies::OwnCopies::default();
    copies.folder=folder.clone();
    copies.list.push(locust_core::worktrees::WorktreeInfo { teammate_id:"tm_fixture".into(), path: folder, branch:"locust/fixture".into() });
    s.settings_panel.own_copies=Some(copies);
    rig.setup(&mut s);
    let mut rt=rune::Runtime::new(s, |s,_| col().child(field(s)).child(own_copies::section(s,&Palette::new(true))),(1000.,600.),rune::Env::new(true,1.));
    settle(&mut rt);
    press(&mut rt,"own-copy-remove-tm_fixture");
    rig.read();
    type_while_held(&mut rt,"held-action-field");
    assert!(!rt.elements().iter().find(|e| !e.exiting && e.key.as_deref()==Some("own-copy-remove-tm_fixture")).unwrap().focusable);
    press(&mut rt,"own-copy-remove-tm_fixture");
    assert!(rig.calls.try_recv().is_err());
    rig.drain();
    rig.answers.send(Reply::Read(Err("No fresh engine answer".into()))).unwrap();
    rig.land(&mut rt, |s| !s.own_copy_removals.is_empty(), |s,_| own_copies::poll_remove(s));
    assert!(words(&rt,"That worktree could not be removed."));
    assert!(rt.find("own-copy-tm_fixture").is_some());
}

#[test]
fn job211_restored_folders_wait_for_the_engine_and_keep_the_offer_on_an_unknown() {
    if !child("job211_restored_folders_wait_for_the_engine_and_keep_the_offer_on_an_unknown") { return; }
    let rig=Rig::new(false);
    let (_temp,store)=crate::org::tests::temp_store();
    let home=store.root().parent().unwrap().join("home");
    let local=home.join("work").join("demo");
    std::fs::create_dir_all(&local).unwrap();
    let old="C:\\work\\demo";
    let id=locust_core::people::workspace_id(std::path::Path::new(old));
    locust_core::folders::learn(&store,&[(id.clone(),old.into())]).unwrap();
    let mut s=State::default(); s.data=Some(store.clone()); s.demo=true;
    assert!(restored_folders_card::show_in(&mut s,&home));
    rig.setup(&mut s);
    let mut rt=rune::Runtime::new(s,|s,_| col().child(field(s)).children(restored_folders_card::card(s,&Palette::new(true))),(1000.,700.),rune::Env::new(true,1.));
    settle(&mut rt);
    press(&mut rt,"restore-folders-apply");
    rig.read();
    type_while_held(&mut rt,"held-action-field");
    assert!(!rt.elements().iter().find(|e| !e.exiting && e.key.as_deref()==Some("restore-folders-apply")).unwrap().focusable);
    press(&mut rt,"restore-folders-apply");
    assert!(rig.calls.try_recv().is_err());
    rig.drain();
    rig.answers.send(Reply::Read(Err("No fresh engine answer".into()))).unwrap();
    rig.land(&mut rt,|s| s.restore_applying,|s,_| restored_folders_card::poll_apply(s));
    assert!(words(&rt,"No fresh engine answer"));
    assert_eq!(locust_core::folders::path_of(&store,&id).unwrap().as_deref(),Some(old));
    assert!(rt.find("restore-folders").is_some());
}

// The managed, real Send now control uses the same durable reserve as a
// queued Send. App.tsx:7383–7405,11202–11216 hands the row to the live run;
// Native preserves an unknown receipt, rather than losing or repeating it.
#[test]
fn job222_b_managed_send_now_preserves_unknown_but_not_confirmed_steering() {
    if !child("job222_b_managed_send_now_preserves_unknown_but_not_confirmed_steering") { return; }
    use locust_core::mid_turn::Given;
    let rig=Rig::new(true);
    for given in [Given::Unknown,Given::Refused,Given::Steered,Given::Already] {
        let (_temp,store)=crate::org::tests::temp_store();
        let _hooks=native::hooks::install(store.clone(),None);
        let mut s=thread_scene();
        s.data=Some(store.clone());
        rig.setup(&mut s);
        let rows=composer::queue_store::saved_queued_messages(&serde_json::json!([
            {"id":"steer_words","key":ID,"text":"Queued words"}
        ])).unwrap();
        composer::write_queue(&store,&rows).unwrap();
        composer_wiring::begin_queue_for_test(&mut s);
        let mut rt=Box::new(rune::Runtime::new(s,crate::view,(1440.,1000.),rune::Env::new(true,1.)));
        let deadline=Instant::now()+LIMIT;
        let land=|rt:&mut rune::Runtime<State>|{
            loop {
                rt.update(|s,tx|{ composer_wiring::poll_queue_io(s,tx); });
                settle(rt);
                if !rt.state.queue_io.blocked(){break;}
                rig.wakes.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("queue receipt wakes");
            }
        };
        land(&mut rt);
        press(&mut rt,"queued-steer-now");
        land(&mut rt);
        match rig.calls.recv_timeout(LIMIT).unwrap(){
            Call::Steer(id,text,thread)=>{assert_eq!((id.as_str(),text.as_str()),(ID,"Queued words"));assert_ne!(thread,std::thread::current().id());}
            other=>panic!("{other:?}"),
        }
        assert!(composer::read_queue(&store).unwrap().is_empty());
        assert!(composer::queue_store::read_for_desk(&store).is_err(),"the actual words are reserved before the host call");
        assert!(composer::queue_store::recover_queue(&store).unwrap().is_empty(),"a live steering receipt cannot be offered by an opening window");
        type_while_held(&mut rt,"composer");
        assert!(rig.calls.try_recv().is_err());
        rig.answers.send(Reply::Steer(given)).unwrap();
        let until=Instant::now()+LIMIT;
        loop {
            let mut answered=false;
            rt.update(|s,_|answered=composer_wiring::settle_steer(s));
            if answered {break;}
            rig.wakes.recv_timeout(until.saturating_duration_since(Instant::now())).expect("steering wakes");
        }
        land(&mut rt);
        let stored=composer::read_queue(&store).unwrap();
        match given {
            Given::Unknown=>{
                assert_eq!(stored[0].text,"Queued words");
                assert_eq!(stored[0].held.as_deref(),Some(composer::queue::QUEUE_UNCERTAIN_NOTE));
                assert!(rt.find("queued-steer-now").is_none(),"an unknown word cannot be steered again");
            }
            Given::Refused=>{
                assert_eq!(stored[0].text,"Queued words");
                assert!(stored[0].held.is_none(),"the proved refusal keeps the prior queue state");
            }
            Given::Steered|Given::Already=>assert!(stored.is_empty()),
        }
        assert!(composer::queue_store::read_for_desk(&store).is_ok(),"the matched reply clears only its own journal");
        assert!(words(&rt,"Still typing"));
        assert!(rig.calls.try_recv().is_err());
    }
}

#[test]
fn job226_failed_managed_steer_holds_exact_rows_without_asking_the_engine() {
    if !child("job226_failed_managed_steer_holds_exact_rows_without_asking_the_engine") { return; }
    let rig=Rig::new(true);
    let (_temp,store)=crate::org::tests::temp_store();
    let _hooks=native::hooks::install(store.clone(),None);
    let mut s=thread_scene();
    s.data=Some(store.clone());
    rig.setup(&mut s);
    let rows=composer::queue_store::saved_queued_messages(&serde_json::json!([
        {"id":"one","key":ID,"text":"First words"},
        {"id":"two","key":ID,"text":"Second words"},
        {"id":"elsewhere","key":"m_elsewhere","text":"Other words"}
    ])).unwrap();
    composer::write_queue(&store,&rows).unwrap();
    composer_wiring::begin_queue_for_test(&mut s);
    let mut rt=Box::new(rune::Runtime::new(s,crate::view,(1440.,1000.),rune::Env::new(true,1.)));
    let land=|rt:&mut rune::Runtime<State>|{
        let deadline=Instant::now()+LIMIT;
        loop {
            rt.update(|s,tx|{ composer_wiring::poll_queue_io(s,tx); });
            settle(rt);
            if !rt.state.queue_io.blocked(){break;}
            rig.wakes.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("queue receipt wakes");
        }
    };
    land(&mut rt);
    let lease=store.hold_queue_dispatch(ID).unwrap();
    press(&mut rt,"queued-steer-now");
    land(&mut rt);
    assert!(rig.calls.try_recv().is_err(),"no words go to the engine without a durable reservation");
    assert!(rt.state.queue_error.as_ref().is_some_and(|why| why.contains("This queue change was not saved.")));
    assert_eq!(rt.state.queue_rows.len(),3);
    for id in ["one","two"] {
        let row=rt.state.queue_rows.iter().find(|r|r.id==id).unwrap();
        assert_eq!(row.held.as_deref(),Some("not sent — press Send to try again"),"{id}");
    }
    assert!(rt.state.queue_rows.iter().find(|r|r.id=="elsewhere").unwrap().held.is_none());
    assert!(words(&rt,"Not sent — press Send to try again"));
    drop(lease);
    let stored=composer::queue_store::read_for_desk(&store).unwrap();
    assert_eq!(composer::queue_store::serialize_queued(&stored).unwrap(),composer::queue_store::serialize_queued(&rows).unwrap());
}
