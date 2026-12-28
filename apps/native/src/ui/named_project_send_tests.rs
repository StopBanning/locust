//! Mounted Send and its ordinary engine admission. Only disposable repositories
//! and the existing test app server; no provider or real profile.
use super::*;
use rune::{Runtime,Env};
use std::{sync::{mpsc,atomic::{AtomicUsize,Ordering}},time::{Duration,Instant}};

struct World {root:PathBuf,store:store::Store,repo:PathBuf,tree:PathBuf,brief:PathBuf,other:PathBuf,settings:PathBuf}
impl Drop for World {fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}
fn world()->World {
    let root=std::env::temp_dir().join(format!("locust-named-project-{}",locust_core::invariants::unique_nanos()));
    let repo=root.join("project");
    let tree=root.join("checkout");
    let settings=root.join("home/.claude");
    let other=root.join("other-project");
    for p in [repo.join(".git/worktrees/checkout"),tree.join("docs"),settings.clone(),other.join(".git")]{
        std::fs::create_dir_all(p).unwrap();
    }
    let root=root.canonicalize().unwrap();
    let (repo,tree,settings,other)=(root.join("project"),root.join("checkout"),root.join("home/.claude"),root.join("other-project"));
    std::fs::write(tree.join(".git"),format!("gitdir: {}\n",repo.join(".git/worktrees/checkout").display())).unwrap();
    let brief=tree.join("docs/brief.md");
    std::fs::write(&brief,"Read this fixture").unwrap();
    let store=store::Store::new(root.join("native"),root.join("electron")).unwrap();
    store.save_json("teammates.json",&serde_json::json!({"schemaVersion":1,"teammates":[{"teammateId":"codec","name":"Fixture","route":{"runtime":"codex","model":"synthetic-model","mode":"ask"}}],"missionOwners":{},"settings":{}})).unwrap();
    World{root,store,repo,tree,brief,other,settings}
}
fn window(w:&World,current:&Path)->Box<Runtime<State>> {
    native::set_open_folder(&w.store,current).unwrap();
    let mut s=State::default();
    crate::scenes::empty_scene(&mut s);
    crate::scenes::seed_picture_agents(&mut s);
    s.teammates[0].folder=None;
    s.teammates[0].runtime=Some("codex".into());
    s.teammates[0].model=Some("synthetic-model".into());
    for c in s.conversations.values_mut(){c.conversation_id=None;}
    s.ledger=None;
    s.data=Some(w.store.clone());
    s.home.folder_path=Some(current.to_string_lossy().into_owned());
    s.home.folder_invented=false;
    s.named_project.home=Some(w.root.join("home").to_string_lossy().into_owned());
    s.engine=Some(Kind::Native);
    s.demo=false;
    s.browser.initialized=true;
    s.selected_ready=true;
    s.route_can_run=true;
    s.nothing_installed=false;
    s.reduced_motion.set(true);
    pages::show(&mut s,pages::Page::Home);
    crate::sync_draft_key(&mut s);
    let mut rt=Box::new(Runtime::new(s,crate::view,(1219.,900.),Env::new(true,1.)));
    frames(&mut rt);
    rt
}
fn frames(rt:&mut Runtime<State>){for _ in 0..8{rt.frame(0.05);}}
fn press(rt:&mut Runtime<State>,key:&str){
    frames(rt);let (x,y)=rt.find(key).unwrap_or_else(||panic!("missing {key}"));rt.pointer_down(x,y);rt.pointer_up(x,y);frames(rt);
}
fn shown(rt:&Runtime<State>,words:&str)->bool{
    rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|text|text.contains(words)))
}
fn pump(rt:&mut Runtime<State>,mut done:impl FnMut(&Runtime<State>)->bool){
    let end=Instant::now()+Duration::from_secs(30);let mut now=0.0;
    while !done(rt){
        assert!(Instant::now()<end,"{} / {:?}",rt.state.status,rt.state.composer_note);
        rt.update_if(|s,tx|crate::poll_data(s,now,tx));frames(rt);now+=0.25;
        std::thread::yield_now();
    }
}
fn look(rt:&mut Runtime<State>){
    rt.update_if(|s,tx|super::poll(s,tx));frames(rt);
}
fn read_until(rt:&mut Runtime<State>){
    let end=Instant::now()+Duration::from_secs(30);
    while rt.state.named_project.waiting.is_some(){look(rt);assert!(Instant::now()<end);std::thread::yield_now();}
}
fn words(w:&World)->String {format!("Read `{}` and do what it says.",w.brief.display())}
fn enter(rt:&mut Runtime<State>,words:&str){
    press(rt,"composer");rt.paste(words);frames(rt);press(rt,"send");
}
fn child(test:&str)->bool{
    const FLAG:&str="LOCUST_NAMED_PROJECT_CHILD";
    if std::env::var_os(FLAG).is_some(){return false;}
    let name=format!("{}::{test}",module_path!());
    let name=name.split_once("::").unwrap().1;
    let output=std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact",name,"--nocapture","--test-threads=1"])
        .env(FLAG,"1").output().unwrap();
    assert!(output.status.success()&&String::from_utf8_lossy(&output.stdout).contains("1 passed"),"{}\n{}",String::from_utf8_lossy(&output.stdout),String::from_utf8_lossy(&output.stderr));
    true
}
fn real_hook(w:&World)->native::hooks::Guard{
    native::hooks::install(w.store.clone(),Some((PathBuf::from("python3"),
        vec![format!("{}/scripts/fixtures/m1-app-server.py",env!("CARGO_MANIFEST_DIR")),"success".into()])))
}
fn rows(w:&World)->Vec<serde_json::Value>{
    std::fs::read_dir(w.store.ledger_dir().unwrap()).unwrap().flatten()
        .filter_map(|e|std::fs::read_to_string(e.path()).ok())
        .flat_map(|text|text.lines().filter_map(|line|serde_json::from_str(line).ok()).collect::<Vec<_>>()).collect()
}
fn assert_named(w:&World,rt:&mut Runtime<State>,from:&Path){
    let expected=format!("Working in {}, the project your message names, instead of {}.",
        locust_core::folders::folder_name(&w.tree.to_string_lossy()),
        locust_core::folders::folder_name(&from.to_string_lossy()));
    pump(rt,|rt|shown(rt,&expected)&&rt.state.home.folder_path.as_deref()==w.tree.to_str());
    let records=rows(w);
    let made:Vec<_>=records.iter().filter(|r|r["recordType"]=="mission.created").collect();
    assert_eq!(made.len(),1);
    assert_eq!(made[0]["metadata"]["workspaceId"],locust_core::workspace_settings::workspace_id_for(&w.tree));
    assert_eq!(records.iter().filter(|r|r["event"]["payload"]["message"]==expected).count(),1);
    assert!(rt.state.folder_question.is_none());
    assert_eq!(locust_core::workspace_launch::read_remembered_workspace(&w.store.root().join("workspace.json")).as_deref(),w.tree.to_str());
}
// case: from a folder like .claude, a brief inside a worktree starts the conversation in that worktree
#[test]
fn job218_named_project_uses_the_real_send_before_caution_and_says_its_admitted_folder(){
    if child("job218_named_project_uses_the_real_send_before_caution_and_says_its_admitted_folder"){return;}
    let w=world();let _g=real_hook(&w);let mut rt=window(&w,&w.settings);
    enter(&mut rt,&words(&w));assert_named(&w,&mut rt,&w.settings);
}
// case: from one checkout, a brief inside another worktree of the same repository starts there
#[test]
fn job218_named_project_another_worktree_of_the_same_repository_is_the_actual_run(){
    if child("job218_named_project_another_worktree_of_the_same_repository_is_the_actual_run"){return;}
    let w=world();
    std::fs::write(w.tree.join(".git"),"gitdir: ../project/.git/worktrees/checkout\n").unwrap();
    let _g=real_hook(&w);let mut rt=window(&w,&w.repo);
    enter(&mut rt,&words(&w));assert_named(&w,&mut rt,&w.repo);
}
// case: stays where it is for another repository, its own checkout, a loose file or a path that is not there
#[test]
fn job218_named_project_a_reference_to_another_repository_does_not_move(){
    if child("job218_named_project_a_reference_to_another_repository_does_not_move"){return;}
    let w=world();let _g=real_hook(&w);let mut rt=window(&w,&w.repo);
    let loose=w.root.join("loose.txt");std::fs::write(&loose,"fixture").unwrap();
    let note=format!("Compare {} with {}, {}, and {}.",w.other.display(),w.repo.display(),loose.display(),w.tree.join("missing.md").display());
    enter(&mut rt,&note);
    pump(&mut rt,|rt|rt.state.ledger.as_ref().is_some_and(|p|!p.loading&&!p.snapshot.running)&&rt.state.flight.is_none());
    assert_eq!(rt.state.home.folder_path.as_deref(),w.repo.to_str());
    let records=rows(&w);
    assert_eq!(records.iter().find(|r|r["recordType"]=="mission.created").unwrap()["metadata"]["workspaceId"],locust_core::workspace_settings::workspace_id_for(&w.repo));
    assert!(!records.iter().any(|r|r["event"]["payload"]["code"]=="host.named_project"));
}
// case: never moves into a folder that is itself no place for a project
#[test]
fn job218_named_project_never_selects_a_settings_checkout(){
    if child("job218_named_project_never_selects_a_settings_checkout"){return;}
    let w=world();let _g=real_hook(&w);let mut rt=window(&w,&w.settings);
    let forbidden=w.root.join("home/.config");
    std::fs::create_dir_all(forbidden.join(".git")).unwrap();
    let note=format!("Read {}",forbidden.display());
    enter(&mut rt,&note);
    read_until(&mut rt);
    assert!(shown(&rt,"Start this conversation in .claude?"),"cautioned candidate never replaces the original folder question");
    assert!(!shown(&rt,"Start this conversation in .config?"));
    assert_eq!(rt.state.home.folder_path.as_deref(),w.settings.to_str());
    assert!(rt.state.flight.is_none());
    assert_eq!(rt.state.draft.text,note);
}
fn held(rt:&mut Runtime<State>)->(mpsc::Receiver<()>,mpsc::Sender<()>,Arc<AtomicUsize>){
    let (entered,seen)=mpsc::channel();let (release,wait)=mpsc::channel();
    let wait=Mutex::new(wait);
    let count=Arc::new(AtomicUsize::new(0));let copied=count.clone();let window=std::thread::current().id();
    rt.state.named_project.gate=Some(Arc::new(move||{
        assert_ne!(window,std::thread::current().id());
        if copied.fetch_add(1,Ordering::SeqCst)==0 {entered.send(()).unwrap();wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();}
    }));
    (seen,release,count)
}
#[test]
fn job218_named_project_double_press_while_held_and_a_changed_box_do_not_admit(){
    let w=world();let mut rt=window(&w,&w.settings);
    let calls=Arc::new(AtomicUsize::new(0));let copy=calls.clone();
    rt.state.test_send=Some(Arc::new(move|_,_|{copy.fetch_add(1,Ordering::SeqCst);Err("Fixture refusal".into())}));
    let (seen,release,reads)=held(&mut rt);
    enter(&mut rt,&words(&w));seen.recv_timeout(Duration::from_secs(30)).unwrap();
    press(&mut rt,"send");
    press(&mut rt,"composer");rt.paste(" New words");frames(&mut rt);
    release.send(()).unwrap();read_until(&mut rt);
    assert_eq!(reads.load(Ordering::SeqCst),1);
    assert_eq!(calls.load(Ordering::SeqCst),0);
    assert!(rt.state.draft.text.contains("New words"));
    assert_eq!(rt.state.composer_note.as_deref(),Some(CHANGED_WHILE_LOOKING),"a press that sent nothing says so");
    assert_eq!(rt.state.home.folder_path.as_deref(),w.settings.to_str());
}
#[test]
fn job218_named_project_unknown_answer_holds_the_packet_until_explicit_restore(){
    let w=world();let mut rt=window(&w,&w.settings);
    let (sent,seen)=mpsc::channel();let calls=Arc::new(AtomicUsize::new(0));let copies=calls.clone();
    rt.state.test_send=Some(Arc::new(move|_,prompt|{
        copies.fetch_add(1,Ordering::SeqCst);sent.send(prompt).unwrap();Err("Locust's engine did not answer: test fixture".into())
    }));
    rt.state.attached=vec![w.brief.to_string_lossy().into_owned()];
    let text="Please read the attached brief.";
    enter(&mut rt,text);read_until(&mut rt);
    seen.recv_timeout(Duration::from_secs(30)).expect("the prepared attachment path selects the project before caution");
    pump(&mut rt,|rt|rt.find("named-project-send-restore").is_some());
    assert!(shown(&rt,"may already have been sent"));
    assert_eq!(calls.load(Ordering::SeqCst),1);
    // Electron index.ts:10273 and :10304–05: the switch happened, but
    // only a definite response.ok=false switches back, not a lost answer.
    assert_eq!(rt.state.home.folder_path.as_deref(),w.tree.to_str());
    assert_eq!(locust_core::workspace_launch::read_remembered_workspace(&w.store.root().join("workspace.json")).as_deref(),w.tree.to_str());
    // While that answer is unknown, nothing else leaves this box, message or command: it stays typed, and nothing is sent.
    for next in ["One more thing.","/tune"] {
        rt.update(|s,tx|{s.draft.replace_text(next);crate::composer_wiring::submit_composer(s,tx,false);});
        frames(&mut rt);
        assert_eq!(rt.state.draft.text,next);
        assert!(rt.state.named_project.waiting.is_none()&&rt.state.flight.is_none()&&rt.state.tune_card.is_none());
        assert_eq!(calls.load(Ordering::SeqCst),1);
    }
    rt.update(|s,_|s.draft.clear());
    // A press drawn for an earlier message must not take back the one waiting here now.
    let here=unknown_here(&rt.state).unwrap().1;
    rt.update(|s,tx|restore(s,tx,here.wrapping_add(1)));
    assert_eq!(unknown_here(&rt.state).unwrap().1,here,"the waiting message is still held");
    assert_eq!(rt.state.draft.text,"");
    press(&mut rt,"named-project-send-restore");
    assert_eq!(rt.state.draft.text,text);
    assert_eq!(rt.state.attached,[w.brief.to_string_lossy().into_owned()]);
    assert_eq!(calls.load(Ordering::SeqCst),1);
}
#[test]
fn job218_named_project_a_definite_refusal_restores_the_original_box_without_moving(){
    let w=world();let mut rt=window(&w,&w.settings);
    let (sent,seen)=mpsc::channel();
    rt.state.test_send=Some(Arc::new(move|_,prompt|{sent.send(prompt).unwrap();Err("Fixture: the turn was refused.".into())}));
    let text=words(&w);
    rt.state.attached=vec!["notes.txt".into()];
    enter(&mut rt,&text);read_until(&mut rt);
    seen.recv_timeout(Duration::from_secs(30)).unwrap();
    pump(&mut rt,|rt|rt.state.flight.is_none()&&rt.state.draft.text==text);
    assert_eq!(rt.state.attached,["notes.txt"]);
    assert_eq!(rt.state.home.folder_path.as_deref(),w.settings.to_str());
    assert_eq!(locust_core::workspace_launch::read_remembered_workspace(&w.store.root().join("workspace.json")).as_deref(),w.settings.to_str());
    assert!(rt.find("named-project-send-restore").is_none());
}
#[test]
fn job218_named_project_a_newer_real_folder_choice_cannot_be_overwritten_by_its_receipt(){
    let w=world();let mut rt=window(&w,&w.settings);
    let (entered,seen)=mpsc::channel();let (release,wait)=mpsc::channel();let wait=Mutex::new(wait);
    // A successful fake admission still crosses the ordinary Send worker.
    rt.state.test_send=Some(Arc::new(move|_,_|{
        entered.send(()).unwrap();wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        Ok(Started{conversation_id:"m_named_fixture".into(),mode:"ask".into(),turn:Some("m_named_fixture".into())})
    }));
    enter(&mut rt,&words(&w));read_until(&mut rt);
    seen.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s,tx|pages::open_project_folder(s,&w.other,"2026-01-01T00:00:00Z",tx).unwrap());
    release.send(()).unwrap();
    let end=Instant::now()+Duration::from_secs(30);
    while !rt.state.detached_sends.is_empty(){rt.update(|s,_|{crate::send_away::poll(s);});assert!(Instant::now()<end);std::thread::yield_now();}
    assert_eq!(rt.state.home.folder_path.as_deref(),w.other.to_str());
    assert_eq!(locust_core::workspace_launch::read_remembered_workspace(&w.store.root().join("workspace.json")).as_deref(),w.other.to_str());
}


// A first worker's real wake may arrive before the next look gets its
// receipt. Valid words proceed once without another press or a timer.
#[test]
fn job218_named_project_a_held_valid_send_wakes_and_admits_once(){
    let w=world();let mut rt=window(&w,&w.settings);
    let (sent,seen)=mpsc::channel();let count=Arc::new(AtomicUsize::new(0));let copies=count.clone();
    rt.state.test_send=Some(Arc::new(move|_,prompt|{
        copies.fetch_add(1,Ordering::SeqCst);sent.send(prompt).unwrap();Err("Fixture refusal.".into())
    }));
    let (wake,woken)=mpsc::channel();
    super::set_waker(&rt.state,Arc::new(move||{let _=wake.send(());}));
    let (entered,release,reads)=held(&mut rt);
    let text=words(&w);
    enter(&mut rt,&text);entered.recv_timeout(Duration::from_secs(30)).unwrap();
    press(&mut rt,"send");
    assert!(seen.try_recv().is_err());
    assert!(woken.try_recv().is_err());
    release.send(()).unwrap();
    if rt.state.named_project.job.is_pending(){woken.recv_timeout(Duration::from_secs(30)).expect("the named project reader wakes");}
    read_until(&mut rt);
    assert_eq!(seen.recv_timeout(Duration::from_secs(30)).unwrap(),text);
    pump(&mut rt,|rt|rt.state.flight.is_none());
    assert_eq!(reads.load(Ordering::SeqCst),1);
    assert_eq!(count.load(Ordering::SeqCst),1);
}


// index.ts:10270–76 and :10304–05: the named switch precedes admission,
// with no need to wait for its response; a definite refusal rolls it back.
#[test]
fn job218_named_project_switch_is_visible_and_durable_while_admission_waits_then_refuses(){
    let w=world();let mut rt=window(&w,&w.settings);
    let (entered,seen)=mpsc::channel();let (release,wait)=mpsc::channel();let wait=Mutex::new(wait);
    let (wake,woken)=mpsc::channel();
    rt.state.send_waker=Some(Arc::new(move||{let _=wake.send(());}));
    rt.state.test_send=Some(Arc::new(move|_,_|{
        entered.send(()).unwrap();wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        Err("Fixture: definitely refused.".into())
    }));
    let text=words(&w);
    enter(&mut rt,&text);read_until(&mut rt);
    seen.recv_timeout(Duration::from_secs(30)).expect("the admission is held, after the folder switch");
    woken.recv_timeout(Duration::from_secs(30)).expect("the switch phase wakes the window before the send has answered");
    look(&mut rt);
    let durable=locust_core::workspace_launch::read_remembered_workspace(&w.store.root().join("workspace.json"));
    let visible=rt.state.home.folder_path.clone();
    let chip=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some("folder-chip"))
        .and_then(|e|e.help);
    let still_waiting=rt.state.sending.is_pending();
    release.send(()).unwrap();
    pump(&mut rt,|rt|rt.state.flight.is_none()&&rt.state.draft.text==text);
    assert!(still_waiting,"the next folder is shown before the admission answer");
    assert_eq!(durable.as_deref(),w.tree.to_str());
    assert_eq!(visible.as_deref(),w.tree.to_str());
    assert!(chip.as_deref().is_some_and(|h|h.contains(w.tree.to_str().unwrap())),"the drawn chip names the new project: {chip:?}");
    assert_eq!(rt.state.home.folder_path.as_deref(),w.settings.to_str());
    assert_eq!(locust_core::workspace_launch::read_remembered_workspace(&w.store.root().join("workspace.json")).as_deref(),w.settings.to_str());
}

fn choose_folder(rt:&mut Runtime<State>,folder:PathBuf){
    frames(rt);
    let home=if rt.find("sidebar-home-button").is_some(){"sidebar-home-button"}else{"rail-home-button"};
    press(rt,home);
    press(rt,"plus");
    press(rt,"plus-folder");
    assert_eq!(rt.file_dialog().expect("the real Choose a folder control asks the chooser").0,rune::FileDialogKind::Folder);
    rt.resolve_file_dialog(Some(folder)).unwrap();
    frames(rt);
}

// The same folder bytes are not the same choice. A newer ordinary chooser
// receipt supersedes an older Send's rollback, even if it reselected the
// candidate before the refusal arrived.
#[test]
fn job218_named_project_newer_same_folder_choice_survives_the_older_refusal(){
    let w=world();let mut rt=window(&w,&w.settings);
    let (entered,seen)=mpsc::channel();let(release,wait)=mpsc::channel();let wait=Mutex::new(wait);
    rt.state.test_send=Some(Arc::new(move|_,_|{
        entered.send(()).unwrap();wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        Err("Fixture: definitely refused.".into())
    }));
    enter(&mut rt,&words(&w));read_until(&mut rt);
    seen.recv_timeout(Duration::from_secs(30)).unwrap();look(&mut rt);
    assert_eq!(rt.state.home.folder_path.as_deref(),w.tree.to_str());
    choose_folder(&mut rt,w.tree.clone());
    let visible=rt.state.home.folder_path.clone();
    release.send(()).unwrap();
    let end=Instant::now()+Duration::from_secs(30);
    while !rt.state.detached_sends.is_empty(){
        rt.update(|s,_|{crate::send_away::poll(s);});assert!(Instant::now()<end);std::thread::yield_now();
    }
    assert_eq!(visible.as_deref(),w.tree.to_str());
    assert_eq!(rt.state.home.folder_path.as_deref(),w.tree.to_str());
    assert_eq!(locust_core::workspace_launch::read_remembered_workspace(&w.store.root().join("workspace.json")).as_deref(),w.tree.to_str());
}

// Another chooser can get to the shared receipt before the Send's worker
// does. The named turn still has its own explicit destination, but it
// must not replace the newer workspace choice.
#[test]
fn job218_named_project_newer_choice_before_switch_keeps_its_durable_folder(){
    // The old project is an ordinary checkout, not .claude: a second
    // fresh Send would be enabled without the pending-switch guard, and
    // no folder caution can accidentally stop that press instead.
    let w=world();let mut rt=window(&w,&w.repo);
    let (entered,seen)=mpsc::channel();let(release,wait)=mpsc::channel();let wait=Mutex::new(wait);
    rt.state.named_project.switch_gate=Some(Arc::new(move||{
        entered.send(()).unwrap();wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    let (sent,arrived)=mpsc::channel();
    rt.state.test_send=Some(Arc::new(move|_,prompt|{
        let id=if prompt=="Another independent draft"{"m_independent_fixture"}else{"m_named_fixture"};
        sent.send(prompt).unwrap();
        Ok(Started{conversation_id:id.into(),mode:"ask".into(),turn:Some(id.into())})
    }));
    let named=words(&w);
    enter(&mut rt,&named);read_until(&mut rt);
    seen.recv_timeout(Duration::from_secs(30)).unwrap();
    // A second fresh Send would read the old disk choice while the new
    // named-project switch is still held. Keep its words unsent instead.
    let home=if rt.find("sidebar-home-button").is_some(){"sidebar-home-button"}else{"rail-home-button"};
    press(&mut rt,home);
    press(&mut rt,"composer");rt.paste("Another independent draft");frames(&mut rt);
    assert!(rt.state.flight.is_none(),"Home left the first start in its own slot");
    assert!(crate::composer_wiring::selected_ready_now(&rt.state)&&rt.state.route_can_run
        && !rt.state.team.is_pending()&&!crate::composer_wiring::composer_queue_waiting(&rt.state),
        "the fresh Home route has no other gate");
    let send_button=|rt:&Runtime<State>|rt.elements().into_iter()
        .find(|e|!e.exiting&&e.key.as_deref()==Some("send")).expect("the mounted Send control");
    let disabled=send_button(&rt);
    assert_eq!(disabled.label.as_deref(),Some("Send"));
    press(&mut rt,"send");
    assert!(!disabled.focusable,"the mounted second Send is disabled while the project switch waits");
    assert_eq!(rt.state.draft.text,"Another independent draft","the actual press did not consume the words");
    assert!(arrived.try_recv().is_err(),"the second Send must not escape while the workspace switch is held");
    choose_folder(&mut rt,w.other.clone());
    assert_eq!(rt.state.draft.text,"Another independent draft");
    // Prove the real button and worker are otherwise available now: the
    // deliberate newer folder choice lifts that one held gate, even
    // though the first named Send is still stuck on its own worker.
    assert!(send_button(&rt).focusable,"choosing the other folder enables Send");
    press(&mut rt,"send");
    assert_eq!(arrived.recv_timeout(Duration::from_secs(30)).unwrap(),"Another independent draft");
    release.send(()).unwrap();
    assert_eq!(arrived.recv_timeout(Duration::from_secs(30)).unwrap(),named);
    let end=Instant::now()+Duration::from_secs(30);
    while !rt.state.detached_sends.is_empty(){
        rt.update(|s,_|{crate::send_away::poll(s);});assert!(Instant::now()<end);std::thread::yield_now();
    }
    assert_eq!(rt.state.home.folder_path.as_deref(),w.other.to_str());
    assert_eq!(locust_core::workspace_launch::read_remembered_workspace(&w.store.root().join("workspace.json")).as_deref(),w.other.to_str());
}

// Even picking the same original folder while the named read is held is
// a newer chooser action. The old draft is not submitted automatically.
#[test]
fn job218_named_project_same_path_choose_during_read_invalidates_the_preflight(){
    let w=world();let mut rt=window(&w,&w.settings);
    let (entered,release,_)=held(&mut rt);
    let calls=Arc::new(AtomicUsize::new(0));let copy=calls.clone();
    rt.state.test_send=Some(Arc::new(move|_,_|{copy.fetch_add(1,Ordering::SeqCst);Err("Fixture refusal.".into())}));
    let text=words(&w);
    enter(&mut rt,&text);entered.recv_timeout(Duration::from_secs(30)).unwrap();
    choose_folder(&mut rt,w.settings.clone());
    release.send(()).unwrap();read_until(&mut rt);
    assert_eq!(calls.load(Ordering::SeqCst),0);
    assert_eq!(rt.state.draft.text,text);
    assert_eq!(rt.state.home.folder_path.as_deref(),w.settings.to_str());
}


// A chooser of the original folder can win before the named request
// answers. While that answer is still held, an older switch phase must
// not paint the candidate over the person's new selection.
#[test]
fn job218_named_project_newer_original_folder_choice_invalidates_the_visible_switch(){
    let w=world();let mut rt=window(&w,&w.settings);
    let (entered,seen)=mpsc::channel();let(release,wait)=mpsc::channel();let wait=Mutex::new(wait);
    rt.state.test_send=Some(Arc::new(move|_,_|{
        entered.send(()).unwrap();wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        Err("Fixture refusal.".into())
    }));
    enter(&mut rt,&words(&w));read_until(&mut rt);
    seen.recv_timeout(Duration::from_secs(30)).unwrap();look(&mut rt);
    assert_eq!(rt.state.home.folder_path.as_deref(),w.tree.to_str());
    choose_folder(&mut rt,w.settings.clone());
    look(&mut rt);
    let visible=rt.state.home.folder_path.clone();
    release.send(()).unwrap();
    let end=Instant::now()+Duration::from_secs(30);
    while !rt.state.detached_sends.is_empty(){
        rt.update(|s,_|{crate::send_away::poll(s);});assert!(Instant::now()<end);std::thread::yield_now();
    }
    assert_eq!(visible.as_deref(),w.settings.to_str(),"a late switch phase must not undo the chooser");
    assert_eq!(rt.state.home.folder_path.as_deref(),w.settings.to_str());
    assert_eq!(locust_core::workspace_launch::read_remembered_workspace(&w.store.root().join("workspace.json")).as_deref(),w.settings.to_str());
}

// index.ts:10304–05 compensates a definite refusal. If the local write
// cannot complete, say both the refusal and what could not be restored
// in that original box, instead of hiding the second answer.
#[test]
fn job218_named_project_failed_rollback_says_both_reasons_in_the_original_box(){
    let w=world();let mut rt=window(&w,&w.settings);
    let (entered,seen)=mpsc::channel();let(release,wait)=mpsc::channel();let wait=Mutex::new(wait);
    rt.state.test_send=Some(Arc::new(move|_,_|{
        entered.send(()).unwrap();wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        Err("Fixture: definitely refused.".into())
    }));
    let text=words(&w);
    enter(&mut rt,&text);read_until(&mut rt);
    seen.recv_timeout(Duration::from_secs(30)).unwrap();look(&mut rt);
    // A failed/interrupted other writer left no usable revision; don't
    // risk replacing that folder. This is entirely our local fixture.
    std::fs::write(w.store.root().join("workspace.json.lock"),b"unfinished").unwrap();
    release.send(()).unwrap();
    pump(&mut rt,|rt|rt.state.flight.is_none()&&rt.state.draft.text==text);
    assert!(shown(&rt,"Fixture: definitely refused."));
    assert!(shown(&rt,"Locust could not restore its previous folder."));
    assert_eq!(rt.state.home.folder_path.as_deref(),w.tree.to_str());
}

fn stays_with(w:&World,rt:&mut Runtime<State>,note:&str)->Vec<PathBuf>{
    let seen=Arc::new(Mutex::new(Vec::new()));let kept=seen.clone();let store=w.store.clone();
    rt.state.test_send=Some(Arc::new(move|_,_|{
        kept.lock().unwrap().push(PathBuf::from(locust_core::workspace_launch::read_remembered_workspace(&store.root().join("workspace.json")).unwrap()));
        Err("Fixture refusal".into())
    }));
    enter(rt,note);
    pump(rt,|rt|rt.state.flight.is_none()&&!rt.state.sending.is_pending()&&!seen.lock().unwrap().is_empty());
    assert!(rt.state.named_project.waiting.is_none()&&rt.state.named_project.active.is_none());
    let folders=seen.lock().unwrap().clone();
    folders
}
// COLIN-ASKS 74: the folder a brief names on its first line stands, whatever worktree its words mention.
#[test]
fn a_briefs_folder_line_wins_over_a_worktree_its_words_mention(){
    let w=world();let mut rt=window(&w,&w.settings);
    let note=format!("Folder: {}\n\n{}",w.repo.display(),words(&w));
    assert_eq!(stays_with(&w,&mut rt,&note),[w.repo.clone()]);
    assert_eq!(rt.state.home.folder_path.as_deref(),w.repo.to_str());
}
#[test]
fn a_teammate_with_a_folder_of_its_own_is_not_moved_by_a_path_in_the_words(){
    let w=world();let mut rt=window(&w,&w.repo);
    rt.state.teammates[0].folder=Some(w.other.to_string_lossy().into_owned());
    // On their own page: Home is nobody's, so no teammate's folder holds it.
    rt.update(|s,_|{s.selected=0;pages::show(s,pages::Page::Conversation);});
    assert_eq!(stays_with(&w,&mut rt,&words(&w)),[w.repo.clone()]);
    assert_eq!(rt.state.home.folder_path.as_deref(),w.repo.to_str());
}
/// The notes left on a diff travel with the message, so a checkout one of them names counts as named by the message.
#[test]
fn a_waiting_note_on_a_diff_names_the_project_as_the_words_would(){
    let w=world();let mut rt=window(&w,&w.repo);
    rt.state.diff_notes.waiting=vec![locust_core::diff_notes::DiffNote{key:"src/main.rs:1".into(),path:"src/main.rs".into(),
        line:Some(1),kind:'+',code:"fn main() {}".into(),text:words(&w)}];
    assert_eq!(stays_with(&w,&mut rt,"Please do what the note says."),[w.tree.clone()]);
}
