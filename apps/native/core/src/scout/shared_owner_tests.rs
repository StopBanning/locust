//! Two independent Scout owners of the same real Store. All transport
//! boundaries are local stand-ins. Admission and publication use the same
//! checked entry points as the desktop and paired browser.
use super::*;
use crate::scout_away::{AwayFinding,AwayLetter,AwayLetterKind,AWAY_LETTER_VERSION};
use crate::store::Store;
use serde_json::json;
use std::path::{Path,PathBuf};
use std::sync::atomic::{AtomicUsize,Ordering};
use std::sync::mpsc;

type Hook=Box<dyn FnOnce()+Send>;
struct Temp(PathBuf);
impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
struct Deps{
    store:Store,
    posts:AtomicUsize,
    applies:AtomicUsize,
    discards:AtomicUsize,
    looks:AtomicUsize,
    check:Mutex<Option<FolderCheckResult>>,
    stops:AtomicUsize,
    answer:Mutex<Option<String>>,
    comment_answer:Mutex<Option<CommentAnswer>>,
    stop_hook:Mutex<Option<Hook>>,
    post_hook:Mutex<Option<Hook>>,
    apply_hook:Mutex<Option<Hook>>,
    look_hook:Mutex<Option<Hook>>,
    prepare_hook:Mutex<Option<Hook>>,
}
impl Deps{
    fn new(store:Store)->Arc<Self>{Arc::new(Self{store,posts:AtomicUsize::new(0),applies:AtomicUsize::new(0),discards:AtomicUsize::new(0),looks:AtomicUsize::new(0),check:Mutex::new(None),stops:AtomicUsize::new(0),answer:Mutex::new(None),comment_answer:Mutex::new(None),stop_hook:Mutex::new(None),post_hook:Mutex::new(None),apply_hook:Mutex::new(None),look_hook:Mutex::new(None),prepare_hook:Mutex::new(None)})}
    fn call(hook:&Mutex<Option<Hook>>){let held=hook.lock().unwrap().take();if let Some(h)=held{h();}}
}
impl ScoutDeps for Deps{
    fn files(&self)->ScoutFiles{ScoutFiles::Store(self.store.clone())}
    fn now(&self)->DateTime<FixedOffset>{DateTime::parse_from_rfc3339("2026-12-20T12:00:00Z").unwrap()}
    fn github(&self)->Result<Option<ScoutGithub>,ScoutGithubUnread>{
        self.looks.fetch_add(1,Ordering::SeqCst);Self::call(&self.look_hook);Ok(Some(ScoutGithub::default()))
    }
    fn waiting(&self)->Result<Vec<WaitingCard>,String>{Ok(Vec::new())}
    fn has_check_support(&self)->bool{self.check.lock().unwrap().is_some()}
    fn folder_mark(&self)->Option<String>{self.has_check_support().then(||"fixture-mark".into())}
    fn run_check(&self)->Option<FolderCheckResult>{self.check.lock().unwrap().clone()}
    fn failed_turn(&self,_:&str)->Result<Option<FailedTurn>,String>{Ok(None)}
    fn team(&self)->Result<Vec<ScoutTeammate>,String>{Ok(vec![ScoutTeammate{teammate_id:"tm_fix".into(),name:"Fixture".into(),role:"Fixes".into()}])}
    fn ask(&self,_:&str,_:&str,_:Option<&str>)->AskResult{AskResult::Refused("No provider in fixture.".into())}
    fn stop(&self,_:&str){self.stops.fetch_add(1,Ordering::SeqCst);Self::call(&self.stop_hook);}
    fn look_status(&self,_:&str)->LookStatus{
        if self.answer.lock().unwrap().is_some(){LookStatus::Ended}else{LookStatus::Running}
    }
    fn comment_answer(&self,_:&str)->Option<CommentAnswer>{self.comment_answer.lock().unwrap().clone()}
    fn next_free_model(&self,_:&str,_:&[String])->Option<String>{None}
    fn answer_of(&self,_:&str)->AnswerResult{
        match self.answer.lock().unwrap().clone(){
            Some(text)=>AnswerResult::Text(text),
            None=>AnswerResult::Failed("Fixture.".into()),
        }
    }
    fn make_teammate(&self,_:&ScoutRoute)->Result<String,String>{Err("No provider in fixture.".into())}
    fn teammate_exists(&self,_:&str)->Result<bool,String>{Ok(true)}
    fn has_fixes(&self)->bool{true}
    fn fix_check_folder(&self,_:&str,folder:&Path)->Result<(),String>{
        if folder==self.store.root(){Ok(())}else{Err("That fix was prepared for another folder. Nothing was changed.".into())}
    }
    fn fix_apply_in(&self,_:&str,_:&Path)->Result<FixApplyResult,String>{
        self.applies.fetch_add(1,Ordering::SeqCst);Self::call(&self.apply_hook);Ok(FixApplyResult::Brought(vec!["fixture.txt".into()]))
    }
    fn fix_discard(&self,_:&str){self.discards.fetch_add(1,Ordering::SeqCst);}
    fn fix_prepare(&self,_:&FixPrepareReq)->ScoutFixOutcome{
        Self::call(&self.prepare_hook);
        ScoutFixOutcome::Ready{files:vec!["fixture.txt".into()],added:None,removed:None,mission_id:"m_fixture_fix".into()}
    }
    fn post_comment(&self,_:&str,_:u64,_:&str)->Result<String,String>{
        self.posts.fetch_add(1,Ordering::SeqCst);Self::call(&self.post_hook);
        Ok("https://github.com/example/fixture/issues/1#issuecomment-1".into())
    }
}
fn owner(deps:Arc<Deps>)->Arc<Scout>{Scout::with_scheduler(deps,scheduler::FakeScheduler::new(0))}
fn fixture()->(Temp,Store,Arc<Deps>,Arc<Scout>,Arc<Deps>,Arc<Scout>){
    let root=std::env::temp_dir().join(format!("scout-shared-owner-{}",crate::invariants::unique_nanos()));
    fs::create_dir_all(root.join("native")).unwrap();fs::create_dir_all(root.join("electron")).unwrap();
    let store=Store::new(root.join("native"),root.join("electron")).unwrap();
    store.save_json(SCOUT_FILE,&json!({"settings":{"on":false},"cards":[
        {"cardId":"post-fixture","at":"2026-12-20T12:00:00Z","key":"comment-answer:fixture","urgency":"now","said":"Fixture",
         "post":{"repository":"example/fixture","number":1,"message":"A made-up comment."}},
        {"cardId":"fix-fixture","at":"2026-12-20T12:00:00Z","key":"check:fixture:fails","urgency":"now","said":"Fixture",
         "fix":{"state":"ready","fixId":new_fix_id(),"name":"Fixture","files":["fixture.txt"],"missionId":"m_fixture_fix"}}
    ]})).unwrap();
    let da=Deps::new(store.clone());let db=Deps::new(store.clone());
    let a=owner(da.clone());let b=owner(db.clone());
    assert_eq!(a.state_checked().unwrap().cards.len(),2);
    assert_eq!(b.state_checked().unwrap().cards.len(),2);
    (Temp(root),store,da,a,db,b)
}
fn letter(key:&str)->AwayLetter{
    AwayLetter{v:AWAY_LETTER_VERSION,kind:AwayLetterKind::Look,at:"2026-12-20T11:00:00Z".into(),
        repo:"example/fixture".into(),read:true,found:vec![AwayFinding{key:key.into(),urgency:ScoutUrgency::Later,said:format!("Made-up finding {key}"),detail:None,lines:None,chips:None,url:None}],prs:vec![],told:vec![],brief_day:None}
}
fn known_fix(s:&ScoutState)->&ScoutFix{s.cards.iter().find(|c|c.card_id=="fix-fixture").unwrap().fix.as_ref().unwrap()}

#[test]
fn job225_two_warm_scout_owners_keep_both_away_cards_and_look_logs(){
    let(_tmp,_store,_da,a,_db,b)=fixture();
    assert!(a.log_checked().unwrap().entries.is_empty());
    assert!(b.log_checked().unwrap().entries.is_empty());
    a.absorb_saved(&[letter("fixture-a")]).unwrap();
    b.absorb_saved(&[letter("fixture-b")]).unwrap();
    for s in [&a,&b]{
        let state=s.state_checked().unwrap();
        assert_eq!(state.cards.len(),4);
        for key in ["fixture-a","fixture-b"]{assert!(state.cards.iter().any(|c|c.fact.key==key),"{key} lost");}
        let log=s.log_checked().unwrap();
        for key in ["fixture-a","fixture-b"]{assert!(log.entries.iter().any(|e|e.raised.iter().any(|f|f.key==key)),"{key} missing from log");}
    }
}

#[test]
fn job225_scout_write_is_held_on_the_real_shared_lock_until_the_replacement(){
    let(_tmp,store,_da,a,_db,b)=fixture();
    let probe=store.clone();
    BEFORE_SHARED_SCOUT_SAVE.with(|h|*h.borrow_mut()=Some(Box::new(move||{
        assert!(crate::shared_write::try_lock(&probe,SCOUT_FILE).is_err(),"the first real writer must still own its shared file");
    })));
    a.save_notes_checked("First fixture note").unwrap();
    b.absorb_saved(&[letter("fixture-b")]).unwrap();
    assert_eq!(b.state_checked().unwrap().notes,["First fixture note"]);
}

#[test]
fn job225_scout_unknown_between_two_writers_is_not_an_empty_receipt(){
    let(_tmp,store,_da,a,_db,b)=fixture();
    let path=store.root().join(SCOUT_FILE);
    fs::write(&path,b"damaged receipt").unwrap();
    assert!(b.absorb_saved(&[letter("fixture-b")]).is_err());
    assert!(a.state_checked().is_err());
    assert_eq!(a.state().cards.len(),2,"the held presentation is still known");
    assert_eq!(fs::read(&path).unwrap(),b"damaged receipt");
}

#[test]
fn job225_two_warm_scout_owners_post_once_and_keep_the_other_owners_card(){
    let(_tmp,_store,da,a,db,b)=fixture();
    let other=b.clone();
    *da.post_hook.lock().unwrap()=Some(Box::new(move||{
        assert!(other.post_checked("post-fixture").is_err(),"the second owner must see the durable attempt");
        assert!(other.edit_post_checked("post-fixture","Different words.").is_err());
        assert!(other.dismiss_checked("post-fixture",None).is_err(),"the in-flight post receipt stays on its exact card");
        other.absorb_saved(&[letter("fixture-b")]).unwrap();
    }));
    let state=a.post_checked("post-fixture").unwrap();
    assert_eq!(da.posts.load(Ordering::SeqCst),1);
    assert_eq!(db.posts.load(Ordering::SeqCst),0);
    assert!(state.cards.iter().any(|c|c.fact.key=="fixture-b"));
    assert!(state.cards.iter().find(|c|c.card_id=="post-fixture").unwrap().fact.post.as_ref().unwrap().posted_url.is_some());
    assert!(b.post_checked("post-fixture").is_err());
}

#[test]
fn job225_shared_apply_keeps_the_copy_and_the_other_owners_card(){
    let(_tmp,store,da,a,db,b)=fixture();
    let other=b.clone();let folder=store.root().to_owned();
    *da.apply_hook.lock().unwrap()=Some(Box::new(move||{
        assert!(other.apply_fix_checked("fix-fixture",&folder).is_err());
        assert!(other.skip_fix_checked("fix-fixture").is_err(),"a second desktop cannot discard an admitted Apply");
        other.absorb_saved(&[letter("fixture-b")]).unwrap();
    }));
    let state=a.apply_fix_checked("fix-fixture",store.root()).unwrap();
    assert!(matches!(known_fix(&state),ScoutFix::Applied{..}));
    assert!(state.cards.iter().any(|c|c.fact.key=="fixture-b"));
    assert_eq!(da.applies.load(Ordering::SeqCst),1);
    assert_eq!(db.applies.load(Ordering::SeqCst),0);
    assert_eq!(db.discards.load(Ordering::SeqCst),0);
    assert!(matches!(known_fix(&b.apply_fix_checked("fix-fixture",store.root()).unwrap()),ScoutFix::Applied{..}));
    assert_eq!(db.applies.load(Ordering::SeqCst),0);
}

#[test]
fn job225_scout_apply_unknown_survives_the_worker_and_new_owner_without_replay(){
    let(_tmp,store,da,a,db,_b)=fixture();
    *da.apply_hook.lock().unwrap()=Some(Box::new(||panic!("fixture apply outcome lost")));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(||a.apply_fix_checked("fix-fixture",store.root()))).is_err());
    drop(a);
    let b=owner(db.clone());
    assert!(matches!(known_fix(&b.state_checked().unwrap()),ScoutFix::Ready{..}));
    assert!(b.apply_fix_checked("fix-fixture",store.root()).unwrap_err().contains("not been confirmed"));
    assert_eq!(da.applies.load(Ordering::SeqCst),1);
    assert_eq!(db.applies.load(Ordering::SeqCst),0);
}

#[test]
fn job225_scout_apply_wrong_folder_does_not_leash_a_later_correct_press(){
    let(tmp,store,da,a,_db,b)=fixture();
    assert!(a.apply_fix_checked("fix-fixture",&tmp.0).is_err());
    assert_eq!(da.applies.load(Ordering::SeqCst),0);
    assert!(matches!(known_fix(&b.apply_fix_checked("fix-fixture",store.root()).unwrap()),ScoutFix::Applied{..}));
}

#[test]
fn job225_scout_two_desktops_do_not_gather_the_same_held_look(){
    let(_tmp,_store,da,a,db,b)=fixture();
    // The chosen teammate is part of the saved owner state, as on a real
    // profile. Both desktops then have that same loaded setting.
    let seed=json!({"settings":{"on":true,"teammateId":"tm_scout","watches":{"github":true,"teammates":false,"check":false,"comments":false}}});
    da.store.save_json(SCOUT_FILE,&seed).unwrap();
    a.state_checked().unwrap();b.state_checked().unwrap();
    *da.look_hook.lock().unwrap()=Some(Box::new(move||{b.look_checked().unwrap();}));
    a.look_checked().unwrap();
    assert_eq!(da.looks.load(Ordering::SeqCst),1);
    assert_eq!(db.looks.load(Ordering::SeqCst),0,"only the current Scout look owner may gather");
}

#[test]
fn job225_a_new_scout_owner_never_discards_the_other_owners_live_preparation(){
    let(_tmp,store,da,a,db,b)=fixture();
    let seed=json!({"settings":{"on":true,"teammateId":"tm_scout","fixes":{"on":true,"teammateId":"tm_fix","perDay":2}},
        "lastCheck":{"passed":false,"command":"fixture-check"},
        "cards":[{"cardId":"fix-fixture","at":"2026-12-20T12:00:00Z","key":"check:fixture:fails","urgency":"now","said":"Fixture"}]});
    store.save_json(SCOUT_FILE,&seed).unwrap();
    a.state_checked().unwrap();
    let (entered,seen)=mpsc::channel();let (release,hold)=mpsc::channel();
    *da.prepare_hook.lock().unwrap()=Some(Box::new(move||{entered.send(()).unwrap();let _=hold.recv_timeout(std::time::Duration::from_secs(30));}));
    a.prepare_fix("fix-fixture");
    seen.recv_timeout(std::time::Duration::from_secs(30)).expect("the live preparation reached its fake provider");
    let started=b.start_checked(15_000);
    let during=b.state_checked().unwrap();
    release.send(()).unwrap();
    started.unwrap();
    assert!(matches!(known_fix(&during),ScoutFix::Preparing{..}));
    assert_eq!(db.discards.load(Ordering::SeqCst),0);
    let until=std::time::Instant::now()+std::time::Duration::from_secs(30);
    while !matches!(known_fix(&a.state_checked().unwrap()),ScoutFix::Ready{..}){
        assert!(std::time::Instant::now()<until,"the same held preparation must become ready");
        std::thread::yield_now();
    }
}

#[test]
fn job225_scout_copy_is_not_discarded_when_the_card_write_cannot_land(){
    // Each control has its own fixture because the held save is made
    // unknowable by replacing its destination with a directory.
    for action in ["skip","dismiss","again"]{
        let(_tmp,store,da,a,_db,_b)=fixture();
        if action=="again"{
            let path=store.root().join(SCOUT_FILE);
            let mut seed:Value=serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            seed["cards"][1]["fix"]["state"]=json!("stale");
            store.save_json(SCOUT_FILE,&seed).unwrap();
        }
        let path=store.root().join(SCOUT_FILE);
        BEFORE_SHARED_SCOUT_SAVE.with(|slot|*slot.borrow_mut()=Some(Box::new(move||{
            fs::remove_file(&path).unwrap();fs::create_dir(&path).unwrap();
        })));
        let result=match action{
            "skip"=>a.skip_fix_checked("fix-fixture"),
            "dismiss"=>a.dismiss_checked("fix-fixture",None),
            _=>a.fix_again_checked("fix-fixture"),
        };
        assert!(result.is_err(),"{action} did not save its changed card");
        assert_eq!(da.discards.load(Ordering::SeqCst),0,"{action} discarded a copy without its receipt");
    }
}

#[test]
fn job225_scout_apply_answer_never_lands_on_a_replaced_copy(){
    let(_tmp,store,da,a,_db,b)=fixture();
    let other_store=store.clone();let replacement=new_fix_id();let next_id=replacement.clone();
    *da.apply_hook.lock().unwrap()=Some(Box::new(move||{
        // A profile repair can replace the card outside the Scout writer.
        // The late Apply's file result must not rewrite this new identity.
        let path=other_store.root().join(SCOUT_FILE);
        let mut value:Value=serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        value["cards"][1]["fix"]["fixId"]=json!(next_id);
        other_store.save_json(SCOUT_FILE,&value).unwrap();
    }));
    assert!(a.apply_fix_checked("fix-fixture",store.root()).is_err());
    assert_eq!(known_fix(&b.state_checked().unwrap()).fix_id(),Some(replacement.as_str()));
}

#[test]
fn job225_scout_end_reads_the_other_desktops_exact_new_comment_turn(){
    let(_tmp,store,da,a,db,b)=fixture();
    // The ask card was raised before the other desktop acquired its
    // conversation receipt. Both owners initially see the old card.
    let seed=json!({"settings":{"on":false},"cards":[
        {"cardId":"ask-fixture","at":"2026-12-20T12:00:00Z","key":"comment-ask:fixture","urgency":"now","said":"Fixture",
         "commentAsk":{"id":"fixture-comment","repository":"example/fixture","number":2,"url":"https://github.com/example/fixture/issues/2","message":"Made-up ask."}}
    ]});
    store.save_json(SCOUT_FILE,&seed).unwrap();
    a.state_checked().unwrap();b.state_checked().unwrap();
    a.sent_comment("ask-fixture","m_fixture_comment","tm_fix").unwrap();
    *db.comment_answer.lock().unwrap()=Some(CommentAnswer::Text("The other owner has the answer.".into()));
    b.on_run_ended("m_fixture_comment");
    let state=b.state_checked().unwrap();
    assert_eq!(state.cards.len(),1);
    assert!(state.cards[0].fact.post.as_ref().unwrap().message.contains("The other owner has the answer."));
    *da.comment_answer.lock().unwrap()=Some(CommentAnswer::Text("A different old answer.".into()));
    a.on_run_ended("m_fixture_comment");
    assert_eq!(a.state_checked().unwrap(),state,"a duplicate end did not replace the first answer");
}

fn seed_pending(store:&Store,retrying:bool){
    store.save_json(SCOUT_FILE,&json!({"settings":{"on":true,"teammateId":"tm_scout"},
        "lookIds":["m_fixture_look"],
        "cards":[{"cardId":"look-fixture","at":"2026-12-20T12:00:00Z","key":"fixture","urgency":"later","said":"Fixture"}],
        "pendingLooks":{"m_fixture_look":{"teammateId":"tm_scout","prompt":"Made-up look","cardIds":["look-fixture"],"team":[],
            "runId":"m_fixture_look","tried":[],"at":"2026-12-20T12:00:00Z","deadlineMs":2000000000000_i64,"stopRequested":false,"retrying":retrying}}
    })).unwrap();
}

#[test]
fn job225_scout_two_ends_contend_for_one_durable_fallback_claim(){
    let(_tmp,store,da,a,db,b)=fixture();
    seed_pending(&store,false);
    a.state_checked().unwrap();b.state_checked().unwrap();
    let (contending,seen)=mpsc::channel();let (finished,done)=mpsc::channel();
    // Hold A after its real read/decision, before saving. B sees the old
    // receipt and reaches the same OS lock. Let it contend until A saves
    // the claim, then keep A's transport held while B checks the new file.
    let other=b.clone();
    BEFORE_SHARED_SCOUT_SAVE.with(|slot|*slot.borrow_mut()=Some(Box::new(move||{
        std::thread::spawn(move||{
            crate::shared_write::on_contention_for_test(move||{contending.send(()).unwrap();});
            other.provider_refused("m_fixture_look","Fixture old answer stopped.");
            finished.send(()).unwrap();
        });
        seen.recv_timeout(std::time::Duration::from_secs(30)).expect("the second real owner waited on the file decision");
    })));
    *da.stop_hook.lock().unwrap()=Some(Box::new(move||{
        done.recv_timeout(std::time::Duration::from_secs(30)).expect("the second owner refused the durably claimed replacement");
    }));
    a.provider_refused("m_fixture_look","Fixture old answer stopped.");
    assert_eq!(da.stops.load(Ordering::SeqCst),1);
    assert_eq!(db.stops.load(Ordering::SeqCst),0,"the second owner never retries or stops an already claimed answer");
}

// A look that ended while Scout's file could not be saved used to leave its card "reading" until Locust was opened again.
#[test]
fn a_look_whose_end_could_not_be_saved_settles_its_card_a_minute_later(){
    for answer in [Some("Nothing to add.".to_owned()),None]{
        let(_tmp,store,da,_a,_db,_b)=fixture();
        seed_pending(&store,false);
        let clock=scheduler::FakeScheduler::new(0);
        let scout=Scout::with_scheduler(da.clone(),clock.clone());
        scout.start_checked(10_000_000).unwrap();
        *da.answer.lock().unwrap()=answer;
        let file=store.root().join(SCOUT_FILE);
        let saved=fs::read(&file).unwrap();
        // A folder in the file's place refuses the save, after the real read and decision.
        let blocked=file.clone();
        BEFORE_SHARED_SCOUT_SAVE.with(|slot|*slot.borrow_mut()=Some(Box::new(move||{
            fs::remove_file(&blocked).unwrap();fs::create_dir(&blocked).unwrap();
        })));
        scout.on_run_ended("m_fixture_look");
        fs::remove_dir(&file).unwrap();fs::write(&file,&saved).unwrap();
        assert!(scout.state_checked().unwrap().cards[0].reading,"the end was not saved");
        clock.advance_ms(60_000);
        assert!(!scout.state_checked().unwrap().cards[0].reading);
        let raw:Value=serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert!(raw["pendingLooks"].get("m_fixture_look").is_none());
    }
}

#[test]
fn job225_scout_reopened_claim_is_unknown_and_never_a_new_fallback_or_stop(){
    let(_tmp,store,da,a,db,b)=fixture();
    seed_pending(&store,true);
    let state=a.state_checked().unwrap();
    assert!(state.model_said.as_deref().unwrap().contains("not been confirmed"));
    a.start_checked(15_000).unwrap();
    b.provider_refused("m_fixture_look","Old failure.");
    a.on_run_ended("m_fixture_look");
    assert_eq!(da.stops.load(Ordering::SeqCst),0);
    assert_eq!(db.stops.load(Ordering::SeqCst),0);
    assert!(b.state_checked().unwrap().model_said.unwrap().contains("not been confirmed"));
}

#[test]
fn an_unconfirmed_answer_is_not_said_once_its_cards_are_gone(){
    let(_tmp,store,_da,a,_db,_b)=fixture();
    seed_pending(&store,true);
    assert!(a.state_checked().unwrap().model_said.unwrap().contains("not been confirmed"));
    a.dismiss_checked("look-fixture",None).unwrap();
    assert_eq!(a.state_checked().unwrap().model_said,None);
}

#[test]
fn job225_closing_a_second_scout_owner_does_not_stop_the_others_saved_look(){
    let(_tmp,store,_da,a,db,b)=fixture();
    seed_pending(&store,false);
    a.state_checked().unwrap();b.start_checked(15_000).unwrap();
    // B recovered the observed receipt but did not send this mission.
    b.dispose();
    let raw:Value=serde_json::from_slice(&fs::read(store.root().join(SCOUT_FILE)).unwrap()).unwrap();
    assert_eq!(raw["pendingLooks"]["m_fixture_look"]["stopRequested"],false);
    assert_eq!(db.stops.load(Ordering::SeqCst),0);
}

#[test]
fn job225_scout_away_receipt_is_fresh_and_unknown_is_never_an_empty_letter(){
    let(_tmp,store,_da,a,_db,b)=fixture();
    a.absorb_saved(&[letter("fixture-away")]).unwrap();
    assert!(b.away_receipt_checked("example/fixture").unwrap().told.contains(&"fixture-away".to_owned()));
    fs::write(store.root().join(SCOUT_FILE),b"damaged latest receipt").unwrap();
    assert!(b.away_receipt_checked("example/fixture").is_err());
}

#[test]
fn job225_scout_log_writer_never_replaces_a_held_shared_log(){
    let(_tmp,store,_da,a,_db,b)=fixture();
    a.absorb_saved(&[letter("fixture-before")]).unwrap();
    let lock=crate::shared_write::try_lock(&store,SCOUT_LOG_FILE).unwrap();
    let path=store.root().join(SCOUT_LOG_FILE);let bytes=fs::read(&path).unwrap();
    // The relay card transaction may land but the distinct log writer must
    // not race the desktop that currently has the log. This is a bounded
    // real wait at the OS file lock, not a timing assumption.
    b.absorb_saved(&[letter("fixture-held")]).unwrap();
    assert_eq!(fs::read(&path).unwrap(),bytes);
    drop(lock);
    b.absorb_saved(&[letter("fixture-after")]).unwrap();
    let log=a.log_checked().unwrap();
    assert!(log.entries.iter().any(|e|e.raised.iter().any(|f|f.key=="fixture-after")));
}

#[test]
fn job225_scout_post_answer_cannot_rewrite_a_replaced_card(){
    let(_tmp,store,da,a,_db,b)=fixture();
    let repair=store.clone();
    *da.post_hook.lock().unwrap()=Some(Box::new(move||{
        let path=repair.root().join(SCOUT_FILE);
        let mut value:Value=serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        value["cards"][0]["post"]["message"]=json!("A different made-up card.");
        value["cards"][0]["post"]["attempted"]=json!(false);
        repair.save_json(SCOUT_FILE,&value).unwrap();
    }));
    assert!(a.post_checked("post-fixture").is_err(),"the old post answer is for a different exact card");
    let state=b.state_checked().unwrap();let post=state.cards[0].fact.post.as_ref().unwrap();
    assert_eq!(post.message,"A different made-up card.");
    assert!(post.posted_url.is_none());
}

#[test]
fn job225_scout_scheduled_look_does_not_call_a_provider_from_unknown_state(){
    let(_tmp,store,da,a,_db,_b)=fixture();
    store.save_json(SCOUT_FILE,&json!({"settings":{"on":true,"teammateId":"tm_scout"}})).unwrap();
    a.state_checked().unwrap();
    fs::write(store.root().join(SCOUT_FILE),b"unknown current state").unwrap();
    a.look_scheduled();
    assert_eq!(da.looks.load(Ordering::SeqCst),0);
}

fn seed_checks(store:&Store,claim:bool){
    let path=store.root().join(SCOUT_FILE);
    let mut value:Value=serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    value["settings"]=json!({"on":true,"teammateId":"tm_scout","watches":{"github":true,"teammates":false,"check":true,"comments":false}});
    value["lastCheck"]=json!({"passed":false,"command":"fixture-check"});
    if claim{value["applyAttempts"]=json!([value["cards"][1]["fix"]["fixId"].clone()]);}
    store.save_json(SCOUT_FILE,&value).unwrap();
}
#[test]
fn job225_scout_a_passing_check_preserves_an_unknown_apply_receipt(){
    let(_tmp,store,da,a,_db,_b)=fixture();
    seed_checks(&store,true);
    *da.check.lock().unwrap()=Some(FolderCheckResult{command:"fixture-check".into(),passed:true,lines:vec![]});
    let state=a.look_checked().unwrap();
    assert!(state.cards.iter().any(|c|c.fact.key=="check:fixture-mark:passes"));
    assert!(matches!(known_fix(&state),ScoutFix::Ready{..}));
    assert_eq!(da.discards.load(Ordering::SeqCst),0,"the unconfirmed copy is not automatically discarded");
}
// The thirty-first card pushes the oldest one out. The copy of the project its fix was made in went on filling the disk.
#[test]
fn a_card_pushed_out_by_newer_ones_takes_its_fixs_copy_with_it(){
    let many=|n:usize|(0..n).map(|i|letter(&format!("fixture-{i}"))).collect::<Vec<_>>();
    // Pushed out by what was found while the computer was off.
    let(_tmp,_store,da,a,_db,_b)=fixture();
    a.absorb_saved(&many(28)).unwrap();
    assert_eq!(da.discards.load(Ordering::SeqCst),0);
    let state=a.absorb_saved(&[letter("fixture-last")]).unwrap();
    assert_eq!(state.cards.len(),30);
    assert!(!state.cards.iter().any(|c|c.card_id=="fix-fixture"));
    assert_eq!(da.discards.load(Ordering::SeqCst),1);

    // Pushed out by a look here.
    let(_tmp,store,da,a,_db,_b)=fixture();
    seed_checks(&store,false);
    let path=store.root().join(SCOUT_FILE);
    let mut value:Value=serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    value["cards"][1]["key"]=json!("waiting:fixture");
    store.save_json(SCOUT_FILE,&value).unwrap();
    a.absorb_saved(&many(28)).unwrap();
    *da.check.lock().unwrap()=Some(FolderCheckResult{command:"fixture-check".into(),passed:true,lines:vec![]});
    let state=a.look_checked().unwrap();
    assert!(state.cards.iter().any(|c|c.fact.key=="check:fixture-mark:passes"));
    assert!(!state.cards.iter().any(|c|c.card_id=="fix-fixture"));
    assert_eq!(da.discards.load(Ordering::SeqCst),1);
}
// A brief written while the computer was off is the last brief: the next one must not count the same turns again.
#[test]
fn a_brief_written_while_away_is_where_the_next_one_counts_from(){
    let(_tmp,store,_da,a,_db,_b)=fixture();
    let mut brief=letter("brief:2026-12-20");
    brief.brief_day=Some("2026-12-20".into());
    a.absorb_saved(&[brief]).unwrap();
    let raw:Value=serde_json::from_slice(&fs::read(store.root().join(SCOUT_FILE)).unwrap()).unwrap();
    assert_eq!(raw["lastBriefDay"],"2026-12-20");
    assert_eq!(raw["lastBriefAt"],"2026-12-20T11:00:00Z");
}
#[test]
fn job225_scout_a_held_look_does_not_remove_or_repeat_the_other_owners_new_check(){
    let(_tmp,store,da,a,_db,b)=fixture();
    seed_checks(&store,false);
    *da.check.lock().unwrap()=Some(FolderCheckResult{command:"fixture-check".into(),passed:true,lines:vec![]});
    *da.look_hook.lock().unwrap()=Some(Box::new(move||{
        b.absorb_saved(&[letter("check:future:fails"),letter("check:fixture-mark:passes")]).unwrap();
    }));
    let state=a.look_checked().unwrap();
    assert!(state.cards.iter().any(|c|c.fact.key=="check:future:fails"),"not an old card the held look saw");
    assert_eq!(state.cards.iter().filter(|c|c.fact.key=="check:fixture-mark:passes").count(),1);
}
