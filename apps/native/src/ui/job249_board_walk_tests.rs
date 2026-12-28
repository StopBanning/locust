//! Whole Board routes, with the window's real poll and native ledger writer.
//! Fixtures contain only local made-up data and the installed test stand-in.
use super::*;

struct Profile { dirs:Dirs, store:Store }
impl Profile {
    fn new(mode:&str)->Self {
        let root=std::env::temp_dir().join(format!("locust-job249-board-{}-{}",std::process::id(),TEMP_ID.fetch_add(1,std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
        std::fs::create_dir_all(root.join("work")).unwrap();
        let store=Store::new(root.join("native"),root.join("electron")).unwrap();
        std::fs::create_dir_all(store.ledger_dir().unwrap()).unwrap();
        store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[
            {"teammateId":"tm_codec","name":"Codec","role":"Code & Migrations","hue":"teal","createdAt":"2026-10-01T00:00:00Z","folder":root.join("work"),"route":{"runtime":"codex","model":"synthetic-model","mode":mode}},
            {"teammateId":"tm_wren","name":"Wren","role":"Docs & QA","hue":"lime","createdAt":"2026-10-01T00:00:00Z","folder":root.join("work"),"route":{"runtime":"codex","model":"synthetic-model","mode":"ask"}}],
            "missionOwners":{},"settings":{}})).unwrap();
        native::set_open_folder(&store,&root.join("work")).unwrap();
        Self{dirs:Dirs(root),store}
    }
    fn seed(&self,id:&str,owner:&str,prompt:&str,reply:&str){
        write_synthetic_turn(&self.store.ledger_dir().unwrap(),id,None,prompt,reply,None,"2026-10-02T09:00:00.000Z");
        locust_core::people::record_owner(&self.store,id,owner).unwrap();
    }
}
#[inline(never)]
fn state(p:&Profile)->State{
    let mut s=State::default();s.engine=Some(Kind::Native);s.data=Some(p.store.clone());s.browser.initialized=true;s.layout_pref="wide".into();
    s.org=crate::org::load_org(&p.store);
    s.home.folder_path=Some(p.dirs.0.join("work").to_string_lossy().into_owned());
    let raw=std::fs::read_to_string(p.store.root().join("teammates.json")).unwrap();
    apply_team(&mut s,native::parse_roster(&raw).unwrap());
    crate::pages::show(&mut s,crate::pages::Page::Home);
    s
}
#[inline(never)]
fn mounted(p:&Profile)->Box<Runtime<State>>{
    let mut rt=Box::new(Runtime::new(state(p),crate::view,(1440.,1000.),Env::new(true,1.)));
    rt.on_key=Some(crate::on_key);rt.frame(0.0);rt
}
fn key_text(rt:&Runtime<State>,key:&str)->String{
    rt.elements().iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key))
        .and_then(|e|e.text.clone()).unwrap_or_else(||panic!("no drawn words for {key}"))
}
fn has(rt:&Runtime<State>,key:&str)->bool{
    rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref()==Some(key))
}
fn words(rt:&Runtime<State>,text:&str)->bool{
    rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some(text))
}
fn board(rt:&mut Runtime<State>){
    click(rt,"sidebar-footer-board");
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Board));
    assert_eq!(key_text(rt,"board-title"),"Board");
}
fn opened(rt:&mut Runtime<State>,id:&str){
    pump(rt,"the pressed Board card's real ledger",|s|crate::pages::is(s,crate::pages::Page::Conversation)
        && s.ledger.as_ref().is_some_and(|p|!p.loading&&p.conversation.conversation_id.as_deref()==Some(id)));
    settle(rt);
}
fn listed(rt:&mut Runtime<State>,ids:&[&str]){
    rt.update(|s,_|refresh_recent(s));
    pump(rt,"saved rows and their owners",|s|ids.iter().all(|id|s.recent.iter().any(|r|r.id==*id&&!r.teammate.is_empty())));
    settle(rt);
}
fn card(rt:&Runtime<State>,mission:&str,column:&str){
    let key=format!("board-card-{mission}");
    let info=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key.as_str())).expect("drawn card");
    assert!(info.path.contains(&format!("board-column/{column}")),"wrong column: {}",info.path);
    assert!(has(rt,&format!("board-column/{column}")));
}
fn unseen(p:&Profile)->Vec<String>{
    serde_json::from_slice(&std::fs::read(p.store.root().join("unseen_finishes.json")).unwrap()).unwrap()
}

#[test]
fn job249_board_ready_done_and_teammate_filter_survive_a_fresh_window(){
    let p=Profile::new("ask");
    let ready="board_fixture_ready";let done="board_fixture_done";
    p.seed(ready,"tm_codec","A ready fixture prompt","Ready receipt words.");
    p.seed(done,"tm_wren","A done fixture prompt","Done receipt words.");
    p.store.save_json("unseen_finishes.json",&json!([ready])).unwrap();
    let _guard=native::hooks::install(p.store.clone(),fake("m1-app-server.py","success"));
    let mut rt=mounted(&p);
    listed(&mut rt,&[ready,done]);board(&mut rt);
    card(&rt,ready,"to-look-at");card(&rt,done,"done");
    assert_eq!(key_text(&rt,"board-to-look-at-count"),"1");
    assert_eq!(key_text(&rt,"board-done-count"),"1");
    assert!(key_text(&rt,&format!("board-card-meta-state-{ready}")).starts_with("finished"));
    assert!(key_text(&rt,&format!("board-card-meta-state-{done}")).starts_with("done"));
    click(&mut rt,&format!("board-card-{ready}"));opened(&mut rt,ready);
    assert!(words(&rt,"Ready receipt words."));
    assert!(unseen(&p).is_empty(),"reading this actual card clears its durable unseen receipt");
    board(&mut rt);card(&rt,ready,"done");card(&rt,done,"done");
    assert!(!has(&rt,"board-column/to-look-at"));
    click(&mut rt,&format!("board-card-{done}"));opened(&mut rt,done);
    assert!(words(&rt,"Done receipt words."));
    // The fixture is deliberately wide: its actual face is in the sidebar
    // strip, where pointing opens the common flyout. The compact-only
    // rail-tm_codec key is not mounted here.
    let (x,y)=rt.find("teammate-tm_codec").expect("Codec's wide sidebar face");
    rt.pointer_move(x,y);rt.frame(0.0);
    pump(&mut rt,"Codec's hover flyout",|s|s.rail_open.as_deref()==Some("tm_codec"));
    settle(&mut rt);
    click(&mut rt,"rail-all-theirs");
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Board));
    assert!(words(&rt,"Only Codec's conversations"));card(&rt,ready,"done");
    assert!(!has(&rt,&format!("board-card-{done}")));
    click(&mut rt,"board-everyone");
    assert!(!has(&rt,"board-narrowed"));card(&rt,ready,"done");card(&rt,done,"done");
    drop(rt);
    let mut fresh=mounted(&p);listed(&mut fresh,&[ready,done]);board(&mut fresh);
    assert!(!has(&fresh,"board-column/to-look-at"));
    card(&fresh,ready,"done");card(&fresh,done,"done");
    click(&mut fresh,&format!("board-card-{ready}"));opened(&mut fresh,ready);
    assert!(words(&fresh,"Ready receipt words."));
    assert_eq!(unseen(&p),Vec::<String>::new());
}

fn external(p:&Profile,rt:&Runtime<State>)->String{
    let codec=rt.state.teammates.iter().find(|m|m.id=="tm_codec").unwrap().clone();
    let started=locust_core::engine_api::api().send(native::Send{
        teammate:codec,conversation:None,prompt:"Synthetic prompt".into(),model:None,effort:None
    },native::Origin{started_by:Some(json!({"kind":"mcp"})),folder:Some(p.dirs.0.join("work")),..Default::default()}).unwrap();
    started.conversation_id
}

#[test]
fn job249_board_working_card_opens_the_exact_run_and_stop_readback(){
    let p=Profile::new("ask");
    let _guard=native::hooks::install(p.store.clone(),fake("m1-app-server.py","interrupt"));
    let mut rt=mounted(&p);let id=external(&p,&rt);
    pump(&mut rt,"outside turn listed while held",|s|s.recent.iter().any(|r|r.id==id&&r.state=="running"));
    board(&mut rt);card(&rt,&id,"working");
    assert_eq!(key_text(&rt,&format!("board-card-meta-state-{id}")),"working");
    click(&mut rt,&format!("board-card-{id}"));opened(&mut rt,&id);
    pump(&mut rt,"the run's own Stop",can_stop);
    click(&mut rt,"send");
    pump(&mut rt,"cancelled receipt and thread",|s|s.ledger.as_ref().is_some_and(|p|!p.snapshot.running)&&kinds(&p.store,&id).iter().any(|k|k=="run.cancelled"));
    settle(&mut rt);assert!(rt.state.ledger.as_ref().unwrap().items.iter().any(|i|matches!(i,ledger::Item::Note{text,..} if text=="Stopped")));
    pump(&mut rt,"the stopped row",|s|s.recent.iter().any(|r|r.id==id&&r.state!="running"));
    board(&mut rt);card(&rt,&id,"done");assert!(key_text(&rt,&format!("board-card-meta-state-{id}")).starts_with("stopped"));
}

#[test]
fn job249_board_needs_you_real_allow_and_deny_then_open_its_answer(){
    for (scenario,allow) in [("approve-allow",true),("approve-deny",false)] {
        let p=Profile::new("approve-each");
        let _guard=native::hooks::install(p.store.clone(),fake("m1-app-server.py",scenario));
        let mut rt=mounted(&p);let id=external(&p,&rt);
        pump(&mut rt,"actual approval and running row",|s|s.home.asks.contains_key(&id)&&s.recent.iter().any(|r|r.id==id));
        board(&mut rt);card(&rt,&id,"needs-you");
        assert!(words(&rt,"Allow once"));assert!(words(&rt,"Deny"));
        assert!(key_text(&rt,&format!("board-card-meta-state-{id}")).contains("wants to run"));
        assert!(rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t.contains("touch forbidden"))),"the exact requested command is drawn");
        // Native's existing accidental-allow guard is based on real elapsed
        // time; wait for that guard rather than assert a precise duration.
        pump(&mut rt,"the displayed approval is old enough to answer",|s|s.home.asks.get(&id).is_some_and(|a|a.shown.elapsed().as_millis()>=500));
        click(&mut rt,&format!("board-{}-{id}",if allow{"allow"}else{"deny"}));
        // The child fixture asserts the exact decision itself, before it
        // writes any terminal event. A mismatched decision fails that run.
        pump(&mut rt,"one accepted decision and actual completed run",|s|!s.home.asks.contains_key(&id)&&kinds(&p.store,&id).iter().any(|k|k=="run.completed"));
        let body=std::fs::read_to_string(p.store.ledger_dir().unwrap().join(format!("{id}.jsonl"))).unwrap();
        assert!(body.contains("Hello world"),"the stand-in's exact reply is present in the saved run before opening");
        let decisions=body.lines().filter_map(|l|serde_json::from_str::<Value>(l).ok())
            .filter(|r|r["recordType"]=="mission.approval").collect::<Vec<_>>();
        assert_eq!(decisions.len(),1,"one actual card answer written");
        assert_eq!(decisions[0]["approval"]["answer"],if allow{"allowed"}else{"denied"});
        assert_eq!(decisions[0]["approval"]["by"],"card");
        assert!(decisions[0]["approval"]["asked"].as_str().unwrap().contains("touch forbidden"));
        pump(&mut rt,"ready receipt shown after unseen ending",|s|s.home.to_look_at.contains(&id)&&s.recent.iter().any(|r|r.id==id&&r.state=="completed"));
        settle(&mut rt);card(&rt,&id,"to-look-at");assert!(!has(&rt,&format!("board-allow-{id}")));
        click(&mut rt,&format!("board-card-{id}"));opened(&mut rt,&id);
        // Opening the pane answers before its held receipt has caught up
        // with the last write. Await the very same saved answer and the
        // ordinary pane's own read, not a second send.
        answered_in_thread(&mut rt,&p,&id,"Hello world");
        assert!(words(&rt,"Hello world"));
        assert!(!unseen(&p).contains(&id));
    }
}

// BoardScreen.tsx:175–178 opens a question or file-change card;
// neither can be answered by the Board's command-only buttons.
fn open_noncommand(rt:&mut Runtime<State>,id:&str,label:&str){
    pump(rt,"the actual non-command card and its listed turn",|s|
        s.home.asks.get(id).is_some_and(|a|a.command.is_none())&&s.recent.iter().any(|r|r.id==id));
    board(rt);card(rt,id,"needs-you");assert!(words(rt,label));
    assert!(!has(rt,&format!("board-allow-{id}")));
    assert!(!has(rt,&format!("board-deny-{id}")));
    click(rt,&format!("board-review-{id}"));opened(rt,id);
}
fn approvals(p:&Profile,id:&str)->Vec<Value>{
    std::fs::read_to_string(p.store.ledger_dir().unwrap().join(format!("{id}.jsonl"))).unwrap()
        .lines().filter_map(|line|serde_json::from_str::<Value>(line).ok())
        .filter(|event|event["recordType"]=="mission.approval").collect()
}
fn answered_in_thread(rt:&mut Runtime<State>,p:&Profile,id:&str,reply:&str){
    pump(rt,"the precise answer ended in the admitted turn",|s|
        !s.pending_approvals.iter().any(|a|a.mission_id==id)
        && s.ledger.as_ref().is_some_and(|pane|!pane.snapshot.running&&pane.items.iter()
            .any(|i|matches!(i,ledger::Item::Assistant{text,..} if text==reply)))
        && kinds(&p.store,id).iter().any(|k|k=="run.completed")
        && s.recent.iter().any(|r|r.id==id&&r.state=="completed"));
    settle(rt);assert!(words(rt,reply));
}
fn fresh_answer(p:&Profile,id:&str,reply:&str){
    let mut fresh=mounted(p);listed(&mut fresh,&[id]);board(&mut fresh);
    assert!(!has(&fresh,&format!("board-review-{id}")),"answered questions must not look live on reopening");
    click(&mut fresh,&format!("board-card-{id}"));opened(&mut fresh,id);
    assert!(words(&fresh,reply));assert!(fresh.find("send-answers").is_none()&&fresh.find("approve-once").is_none());
}

#[test]
fn job249_board_answer_opens_question_then_answers_and_reopens_the_kept_reply(){
    let p=Profile::new("ask");
    let _guard=native::hooks::install(p.store.clone(),fake("m1-app-server.py","cards-question"));
    let mut rt=mounted(&p);let id=external(&p,&rt);
    open_noncommand(&mut rt,&id,"Answer");
    pump(&mut rt,"the actual two question form",|s|s.pending_approvals.iter().any(|a|a.mission_id==id&&a.questions.len()==2));
    settle(&mut rt);
    assert!(words(&rt,"Which database should the fixture use?"));assert!(words(&rt,"Anything to keep?"));
    assert!(approvals(&p,&id).is_empty(),"opening is not answering the question");
    assert!(rt.find("approve-once").is_none());
    let approval=rt.state.pending_approvals.iter().find(|a|a.mission_id==id).unwrap().approval_id.clone();
    click(&mut rt,"question-database-option-0");
    click(&mut rt,"question-notes-free");
    rt.paste("Keep the migration names.");settle(&mut rt);
    click(&mut rt,"send-answers");
    let reply="Using SQLite, keeping the migration names.";
    answered_in_thread(&mut rt,&p,&id,reply);
    let saved=approvals(&p,&id);
    assert_eq!(saved.len(),1);assert_eq!(saved[0]["approval"]["approvalId"],approval);
    assert_eq!(saved[0]["approval"]["answer"],"answered");assert_eq!(saved[0]["approval"]["words"],"SQLite; Keep the migration names.");
    drop(rt);fresh_answer(&p,&id,reply);
    assert_eq!(approvals(&p,&id),saved,"reopening does not answer a second time");
}

#[test]
fn job249_board_review_opens_file_permission_then_keeps_or_refuses_and_reopens(){
    for (scenario,allow) in [("approve-edit-allow",true),("approve-edit-deny",false)]{
        let p=Profile::new("approve-each");
        let file=p.dirs.0.join("work/walk-edit.txt");
        std::fs::write(&file,"before\n").unwrap();
        let _guard=native::hooks::install(p.store.clone(),fake("m1-app-server.py",scenario));
        let mut rt=mounted(&p);let id=external(&p,&rt);
        open_noncommand(&mut rt,&id,"Review");
        pump(&mut rt,"the actual file permission",|s|s.pending_approvals.iter()
            .any(|a|a.mission_id==id&&a.kind==approval::Kind::FileChange));
        settle(&mut rt);
        assert!(words(&rt,"Change 1 file"));assert!(words(&rt,"walk-edit.txt"));
        assert!(approvals(&p,&id).is_empty(),"Review opened but did not decide");
        assert_eq!(std::fs::read_to_string(&file).unwrap(),"before\n");
        let approval=rt.state.pending_approvals.iter().find(|a|a.mission_id==id).unwrap().approval_id.clone();
        if allow{
            pump(&mut rt,"the actual fresh-card click guard",|s|s.approval_forms.get(&approval)
                .is_some_and(|form|form.shown.elapsed().as_millis()>=500));
            click(&mut rt,"approve-once");
        }else{
            click(&mut rt,"deny");assert!(rt.find("approval-reason").is_some());
            assert!(approvals(&p,&id).is_empty());assert_eq!(std::fs::read_to_string(&file).unwrap(),"before\n");
            click(&mut rt,"approval-confirm-denial");
        }
        let reply=if allow{"Edited the fixture."}else{"Left the fixture unchanged."};
        answered_in_thread(&mut rt,&p,&id,reply);
        let saved=approvals(&p,&id);
        assert_eq!(saved.len(),1);assert_eq!(saved[0]["approval"]["approvalId"],approval);
        assert_eq!(saved[0]["approval"]["answer"],if allow{"allowed"}else{"denied"});
        assert_eq!(std::fs::read_to_string(&file).unwrap(),if allow{"after\n"}else{"before\n"});
        drop(rt);fresh_answer(&p,&id,reply);
        assert_eq!(approvals(&p,&id),saved);assert_eq!(std::fs::read_to_string(&file).unwrap(),if allow{"after\n"}else{"before\n"});
    }
}

// BoardScreen.tsx:218–229. The earlier mounted Scout fixture proved
// Home Send and Board Change it first; this walks the Board's distinct
// Send/Dismiss buttons, with the durable card and mission receipts.
#[test]
fn job249_board_scout_dismiss_and_send_each_keep_the_exact_receipt_on_reopening(){
    use locust_core::scout::types::{ScoutCard,ScoutDraft,ScoutFact,ScoutUrgency};
    let p=Profile::new("ask");
    let make=|id:&str,said:&str,draft:Option<ScoutDraft>|ScoutCard{
        card_id:id.into(),at:"2026-10-12T10:00:00Z".into(),reading:false,take:None,fix:None,
        fact:ScoutFact{draft,..ScoutFact::simple(id,ScoutUrgency::Now,said)}
    };
    let dismiss=make("board_scout_dismiss","A fixture notice to dismiss",None);
    let send=make("board_scout_send","A fixture draft to send",Some(ScoutDraft{
        teammate_id:"tm_codec".into(),name:"Codec".into(),message:"Synthetic prompt".into()}));
    p.store.save_json("scout.json",&json!({"settings":{"on":true},"cards":[dismiss.to_json(true),send.to_json(true)]})).unwrap();
    let _guard=native::hooks::install(p.store.clone(),fake("m1-app-server.py","success"));
    let mut rt=mounted(&p);
    board(&mut rt);
    pump(&mut rt,"both durable Scout cards",|s|s.scout.state.as_ref().is_some_and(|st|st.cards.len()==2));
    settle(&mut rt);
    assert!(has(&rt,"board-scout-board_scout_dismiss"));assert!(has(&rt,"board-scout-send-board_scout_send"));
    click(&mut rt,"board-scout-dismiss-board_scout_dismiss");
    pump(&mut rt,"only the dismissed card retired",|s|s.scout.state.as_ref().is_some_and(|st|
        st.cards.len()==1&&st.cards[0].card_id=="board_scout_send"));
    settle(&mut rt);assert!(!has(&rt,"board-scout-board_scout_dismiss"));
    assert!(first_records(&p.store).is_empty(),"Dismiss sends nothing");
    click(&mut rt,"board-scout-send-board_scout_send");
    pump(&mut rt,"sent one real drafted turn and dismissed its card",|s|
        s.scout.state.as_ref().is_some_and(|st|st.cards.is_empty())
        && s.ledger.as_ref().is_some_and(|pane|!pane.snapshot.running&&pane.items.iter()
            .any(|i|matches!(i,ledger::Item::Assistant{text,..} if text=="Hello world"))));
    settle(&mut rt);assert!(words(&rt,"Hello world"));
    let id=rt.state.ledger.as_ref().unwrap().conversation.conversation_id.clone().unwrap();
    let records=first_records(&p.store);
    assert_eq!(records.len(),1);assert_eq!(records[0]["metadata"]["missionId"],id);
    assert!(records[0]["metadata"]["prompt"].as_str().unwrap().contains("Synthetic prompt"));
    let saved:Value=serde_json::from_str(&std::fs::read_to_string(p.store.root().join("scout.json")).unwrap()).unwrap();
    assert_eq!(saved["cards"],json!([]));
    drop(rt);
    let mut fresh=mounted(&p);listed(&mut fresh,&[&id]);board(&mut fresh);
    pump(&mut fresh,"the saved empty Scout cards",|s|s.scout.state.as_ref().is_some_and(|st|st.cards.is_empty()));
    settle(&mut fresh);
    assert!(!has(&fresh,"board-scout-board_scout_dismiss")&&!has(&fresh,"board-scout-board_scout_send"));
    click(&mut fresh,&format!("board-card-{id}"));opened(&mut fresh,&id);
    assert!(words(&fresh,"Hello world"));assert_eq!(first_records(&p.store),records);
}

// BoardScreen.tsx:234–259 uses the same routine settle road as
// RoutineChanges.tsx:45–59. The card and its copy are produced by a real
// routine run, not a hand-built staged JSON row.
#[inline(never)]
fn job249_board_staged_routine(id:&str)->(Profile,native::hooks::Guard,Box<Runtime<State>>,PathBuf,PathBuf) {
    let p=Profile::new("accept-edits");
    let work=p.dirs.0.join("work").canonicalize().unwrap();
    // A canonical folder also makes the saved workspace address portable
    // when the Mac's temporary root passes through a symlink.
    seed_routine_team(&p.store,&work,"accept-edits");
    native::set_open_folder(&p.store,&work).unwrap();
    let saved=seed_routine(&p.store,json!({
        "routineId":id,"name":"Board notes","steps":["Write notes.txt."],"inCopy":true,
        "route":{"runtime":"codex","model":"synthetic-model","mode":"accept-edits"}
    }));
    assert_eq!(saved,id);
    std::fs::write(work.join("notes.txt"),"mine\n").unwrap();
    std::fs::write(work.join("untouched.txt"),"leave me\n").unwrap();
    let copy=locust_core::routine_copy::RoutineCopies::in_store(&p.store).path(id).unwrap();
    let guard=native::hooks::install(p.store.clone(),fake("m1-app-server.py","cards-edit-check"));
    let mut rt=mounted(&p);
    rt.state.routines.cadence=crate::routines_panel::Cadence{tick:Duration::ZERO,watch:Duration::ZERO,ended:Duration::ZERO};
    click(&mut rt,"sidebar-place-routines");
    pump(&mut rt,"the exact routine's saved row",|s|s.routines.file["routines"].as_array().is_some_and(|rows|rows.iter().any(|r|r["routineId"]==id)));
    settle(&mut rt);
    click(&mut rt,&format!("routine-run-{id}"));
    pump(&mut rt,"the real copy's staged changes and Board receipt",|s|
        s.routines.file["routines"].as_array().is_some_and(|rows|rows.iter().any(|r|r["routineId"]==id&&r["staged"].is_object()))
        &&s.org.routines.iter().any(|r|r.id==id&&r.staged_files==Some(1)));
    settle(&mut rt);
    let held=routine_now(&p.store,id);
    assert_eq!(held["staged"]["changed"],json!(["notes.txt"]));
    assert_eq!(held["staged"]["deleted"],json!([]));
    assert!(held["staged"]["attemptId"].is_string());
    assert_eq!(std::fs::read_to_string(copy.join("notes.txt")).unwrap(),"BROKEN\n");
    assert_eq!(std::fs::read_to_string(work.join("notes.txt")).unwrap(),"mine\n","the run has not reached the original folder");
    assert_eq!(std::fs::read_to_string(work.join("untouched.txt")).unwrap(),"leave me\n");
    let turns=routine_turns(&p.store);
    assert_eq!(turns.len(),1);
    assert_eq!(turns[0]["metadata"]["startedBy"]["routineId"],id);
    board(&mut rt);
    let card_key=format!("board-routine-{id}");
    let card=rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(card_key.as_str())).expect("staged routine card drawn");
    assert!(card.path.contains("board-column/needs-you"),"{}",card.path);
    let drawn=text_in(&rt,&card_key).join("\n");
    for word in ["Board notes","Waiting for you","Keep","Discard","Open the copy"] {
        assert!(drawn.contains(word),"{word} is missing from {drawn}");
    }
    (p,guard,rt,work,copy)
}

fn job249_board_wait_for_settle(rt:&mut Runtime<State>,p:&Profile,id:&str,said:&str) {
    pump(rt,"the settled routine's durable answer and updated Board",|s|
        s.routines.said==said
        &&s.routines.file["routines"].as_array().is_some_and(|rows|rows.iter().any(|r|r["routineId"]==id&&r.get("staged").is_none()))
        &&s.org.routines.iter().any(|r|r.id==id&&r.staged_files.is_none()));
    settle(rt);
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Board));
    assert!(!has(rt,&format!("board-routine-{id}")));
    let row=routine_now(&p.store,id);
    assert!(row.get("staged").is_none());
    assert_eq!(row["runs"],1);
    let turns=routine_turns(&p.store);
    assert_eq!(turns.len(),1,"settling never starts another turn");
    // Electron's App.tsx:7032–7034 retains a routineNotice; BoardScreen
    // receives no notice prop (9568–9571). Routines draws it (9653).
    click(rt,"sidebar-place-routines");
    assert_eq!(key_text(rt,"routines-said"),said);
    assert!(!has(rt,&format!("routine-changes-{id}")));
}

fn job249_board_read_settled_again(p:&Profile,id:&str,value:&str,copy:&Path) {
    let mut fresh=mounted(p);
    board(&mut fresh);
    assert!(!has(&fresh,&format!("board-routine-{id}")),"no staged card after reopening from disk");
    click(&mut fresh,"sidebar-place-routines");
    pump(&mut fresh,"the fresh shelf's saved settled routine",|s|s.routines.file["routines"].as_array().is_some_and(|rows|
        rows.iter().any(|r|r["routineId"]==id&&r["runs"]==1&&r.get("staged").is_none())));
    settle(&mut fresh);
    assert!(key_text(&fresh,&format!("routine-chain-{id}")).contains("run 1 time"));
    assert!(!has(&fresh,&format!("routine-changes-{id}")));
    assert_eq!(std::fs::read_to_string(p.dirs.0.join("work/notes.txt")).unwrap(),value);
    assert_eq!(std::fs::read_to_string(p.dirs.0.join("work/untouched.txt")).unwrap(),"leave me\n");
    assert!(!copy.exists());
    assert_eq!(routine_turns(&p.store).len(),1);
}

#[test]
fn job249_board_staged_routine_keep_writes_its_own_copy_and_reopens_settled() {
    let id="rt_job249boardkeep";
    let (p,_guard,mut rt,work,copy)=job249_board_staged_routine(id);
    // The Board title is the real way to inspect its exact staged files.
    click(&mut rt,&format!("board-routine-open-{id}"));
    assert!(crate::pages::is(&rt.state,crate::pages::Page::Routines));
    let drawn=text_in(&rt,&format!("routine-changes-{id}")).join("\n");
    assert!(drawn.contains("Waiting for you · its last run changed 1 file in its copy"));
    assert!(drawn.contains("notes.txt")&&drawn.contains("Nothing has reached the folder."));
    assert_eq!(std::fs::read_to_string(work.join("notes.txt")).unwrap(),"mine\n");
    board(&mut rt);
    click(&mut rt,&format!("board-routine-keep-{id}"));
    job249_board_wait_for_settle(&mut rt,&p,id,"Kept: 1 file written into the folder.");
    assert_eq!(std::fs::read_to_string(work.join("notes.txt")).unwrap(),"BROKEN\n");
    assert_eq!(std::fs::read_to_string(work.join("untouched.txt")).unwrap(),"leave me\n");
    assert!(!copy.exists());
    drop(rt);
    job249_board_read_settled_again(&p,id,"BROKEN\n",&copy);
}

#[test]
fn job249_board_staged_routine_discard_asks_then_preserves_original_and_reopens() {
    let id="rt_job249boarddiscard";
    let (p,_guard,mut rt,work,copy)=job249_board_staged_routine(id);
    let before=routine_now(&p.store,id)["staged"].clone();
    let key=format!("board-routine-discard-{id}");
    let label=|rt:&Runtime<State>|rt.elements().into_iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key.as_str())).expect("Board Discard").label.unwrap();
    assert_eq!(label(&rt),"Discard the changes from Board notes");
    rt.state.routines.discard_test_ms=10;
    click(&mut rt,&key);
    assert_eq!(label(&rt),"Discard for good?");
    assert_eq!(routine_now(&p.store,id)["staged"],before,"one press does not discard");
    assert_eq!(std::fs::read_to_string(copy.join("notes.txt")).unwrap(),"BROKEN\n");
    // ArmedButton.tsx:17,61–69. The existing deterministic input-clock
    // seam is the same one older mounted routine tests use, not a sleep.
    rt.state.routines.discard_test_ms=409;
    click(&mut rt,&key);
    assert_eq!(label(&rt),"Discard for good?");
    assert_eq!(routine_now(&p.store,id)["staged"],before,"a quick press is not consent");
    assert_eq!(std::fs::read_to_string(work.join("notes.txt")).unwrap(),"mine\n");
    rt.state.routines.discard_test_ms=410;
    click(&mut rt,&key);
    job249_board_wait_for_settle(&mut rt,&p,id,"Discarded. Nothing from that run of \"Board notes\" reached the folder.");
    assert_eq!(std::fs::read_to_string(work.join("notes.txt")).unwrap(),"mine\n");
    assert_eq!(std::fs::read_to_string(work.join("untouched.txt")).unwrap(),"leave me\n");
    assert!(!copy.exists());
    drop(rt);
    job249_board_read_settled_again(&p,id,"mine\n",&copy);
}

#[test]
fn job253_board_discard_confirms_only_the_run_drawn_when_armed() {
    let id="rt_job253stale";
    let (p,_guard,mut rt,work,copy)=job249_board_staged_routine(id);
    let old=routine_now(&p.store,id)["staged"].clone();
    let key=format!("board-routine-discard-{id}");
    rt.state.routines.discard_test_ms=10;
    click(&mut rt,&key);
    assert_eq!(routine_now(&p.store,id)["staged"],old);
    // Another owner discards the first run, and the same routine runs again
    // before this Board gets another presentation. Use its real copy and
    // real durable staged-receipt shape, not a replacement in window state.
    let copies=locust_core::routine_copy::RoutineCopies::in_store(&p.store);
    locust_core::routine_recovery::settle(&p.store,&copies,id,locust_core::routine_recovery::Settle::Discard).unwrap();
    let nextcopy=copies.make(id,&work).unwrap();
    assert_eq!(copy,nextcopy);
    std::fs::write(nextcopy.join("second.txt"),"only in the second run").unwrap();
    let mut next=old.clone();
    next["attemptId"]=json!("attempt_next253");
    next["changed"]=json!(["second.txt"]);
    assert!(locust_core::routines::progress::valid_staged(&next));
    let mut file:Value=serde_json::from_slice(&std::fs::read(p.store.root().join("routines.json")).unwrap()).unwrap();
    let row=file["routines"].as_array_mut().unwrap().iter_mut().find(|r|r["routineId"]==id).unwrap();
    row["staged"]=next.clone();
    p.store.save_json("routines.json",&file).unwrap();
    assert_eq!(routine_now(&p.store,id)["staged"],next);
    rt.state.routines.discard_test_ms=410;
    click(&mut rt,&key);
    pump(&mut rt,"a final receipt or the replacement card from disk",|s|
        !s.routines.said.is_empty() || !s.routines.error.is_empty() ||
        s.routines.file["routines"].as_array().is_some_and(|rows|rows.iter().any(|r|r["routineId"]==id&&r["staged"]==next)));
    assert_eq!(routine_now(&p.store,id)["staged"],next,"the old Discard destroyed another run's receipt");
    assert_eq!(std::fs::read_to_string(nextcopy.join("second.txt")).unwrap(),"only in the second run");
}
