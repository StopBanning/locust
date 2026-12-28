use super::*;
use std::sync::{Arc, Mutex, mpsc, atomic::{AtomicUsize, Ordering}};
use std::time::Duration;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}
fn scratch() -> (Scratch, crate::store::Store) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!("locust-profile-read-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    (Scratch(root), store)
}
fn saved_team(name: &str) -> Value {
    json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_one","name":name,"role":"Research & Briefs","route":{"runtime":"codex"}}],"missionOwners":{},"settings":{"aboutYou":"Saved note"}})
}
fn memory(words: &str) -> Value {
    json!({"schemaVersion":1,"memories":[{"memoryId":"mem_one","text":words,"status":"kept","scope":"global","by":{"name":"Wren"}}],"forgotten":[]})
}
fn fixture(store: &crate::store::Store, cold: bool) -> Box<rune::Runtime<State>> {
    let mut s = State::default();
    crate::scenes::people_scene(&mut s);
    s.data = Some(store.clone());
    s.demo = true;
    s.browser.initialized = true;
    s.people_panel.team = if cold { Value::Null } else { saved_team("Previous teammate") };
    s.people_panel.memories = if cold { Value::Null } else { memory("Previous memory") };
    s.people_panel.note.replace_text("Saved note");
    crate::pages::show(&mut s, crate::pages::Page::Home);
    let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1219.0,800.0), rune::Env::new(true,1.0)));
    rt.on_key = Some(crate::on_key);
    rt
}
fn settle(rt: &mut rune::Runtime<State>) {
    for _ in 0..8 { rt.frame(0.05); }
}
fn command(rt: &mut rune::Runtime<State>, n: char) {
    rt.key(rune::KeyEvent { key: rune::Key::Command(n), mods: rune::Mods { cmd:true,..Default::default() } });
    settle(rt);
}
fn shown(rt: &rune::Runtime<State>, text: &str) -> bool {
    rt.elements().into_iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|s|s.contains(text)))
}
fn held(rt: &mut rune::Runtime<State>) -> (mpsc::Receiver<()>,mpsc::Sender<()>,mpsc::Receiver<()>,Arc<AtomicUsize>) {
    let (entered, wait) = mpsc::channel();
    let (release, blocked) = mpsc::channel();
    let (wake, answer) = mpsc::channel();
    let blocked = Arc::new(Mutex::new(blocked));
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let window = std::thread::current().id();
    rt.state.people_panel.read_gate = Some(Arc::new(move || {
        assert_ne!(std::thread::current().id(), window, "the profile read ran on the window");
        if count.fetch_add(1, Ordering::SeqCst) == 0 {
            let _ = entered.send(());
            blocked.lock().unwrap().recv_timeout(Duration::from_secs(30)).expect("profile release");
        }
    }));
    rt.state.people_panel.month_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    (wait,release,answer,calls)
}
fn landed(rt: &mut rune::Runtime<State>, wake: &mpsc::Receiver<()>) {
    // A worker can land in the frame that requested it; do not wait for a
    // second wake if the actual receipt was already consumed.
    let until = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        rt.update(|s, _| { poll_profile(s); });
        if rt.state.people_panel.read_kind.is_none() { break; }
        wake.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).expect("profile wake");
    }
    settle(rt);
}

// App.tsx:3915–3941,3958–3968 and Screens.tsx:850–895: the renderer
// keeps the list it drew while a new roster answer and routine cards arrive.
#[test]
fn job216_team_key_keeps_the_old_cards_while_its_one_reader_is_held() {
    let (_dir, store) = scratch();
    store.save_json("teammates.json", &saved_team("Latest teammate")).unwrap();
    store.save_json("memories.json", &memory("Latest memory")).unwrap();
    let mut rt = fixture(&store, false);
    let (wait,release,wake,calls) = held(&mut rt);
    command(&mut rt, '2');
    wait.recv_timeout(Duration::from_secs(30)).expect("the real Team key asked its profile");
    assert!(shown(&rt,"Previous teammate"),"old team stays drawn");
    assert!(!shown(&rt,"Latest teammate"));
    // A data look while held must not start the month reader as a second job.
    for _ in 0..3 { rt.update(|s,_| { request_month(s); poll_profile(s); }); settle(&mut rt); }
    assert_eq!(calls.load(Ordering::SeqCst),1);
    release.send(()).unwrap();
    landed(&mut rt,&wake);
    assert!(shown(&rt,"Latest teammate"));
    assert!(!shown(&rt,"Previous teammate"));
    assert_eq!(calls.load(Ordering::SeqCst),1,"no second roster/history scan when Full answers");
}

// App.tsx:4657–4695: failed memory reads retain the last successful answer.
// MemoryScreen.tsx:604–606: the saved text, not the pending request, owns the note.
#[test]
fn job216_memory_key_stays_editable_while_the_worker_is_held_and_failure_keeps_memory() {
    let (_dir, store) = scratch();
    store.save_json("teammates.json", &saved_team("Latest teammate")).unwrap();
    store.save_json("memories.json", &memory("Latest memory")).unwrap();
    let mut rt = fixture(&store, false);
    let (wait,release,wake,_) = held(&mut rt);
    command(&mut rt,'5');
    wait.recv_timeout(Duration::from_secs(30)).expect("the actual Memory key asked its profile");
    assert!(shown(&rt,"Previous memory"));
    let (x,y)=rt.find("about-you").expect("memory editor remains mounted");
    rt.pointer_down(x,y); rt.pointer_up(x,y);
    rt.paste("Typed while waiting");
    settle(&mut rt);
    assert!(rt.state.people_panel.note.text.contains("Typed while waiting"));
    release.send(()).unwrap();
    landed(&mut rt,&wake);
    assert!(shown(&rt,"Latest memory"));
    assert!(!shown(&rt,"Previous memory"));
    assert!(rt.state.people_panel.note.text.contains("Typed while waiting"));
    // The thread's own memory refresh is the other call site. It must keep
    // the receipt that was already drawn when the next read is unparseable.
    std::fs::write(store.root().join("memories.json"), b"not json").unwrap();
    rt.update(|s,_| refresh_memories(s));
    landed(&mut rt,&wake);
    assert!(shown(&rt,"Latest memory"),"unknown is not an empty list");
}

// App.tsx:4658 adopts only ok replies. A never-read list must not claim no memory.
#[test]
fn job216_cold_memory_read_has_no_empty_verdict_until_its_real_answer() {
    let (_dir,store)=scratch();
    store.save_json("teammates.json",&saved_team("Latest teammate")).unwrap();
    store.save_json("memories.json",&json!({"schemaVersion":1,"memories":[],"forgotten":[]})).unwrap();
    let mut rt=fixture(&store,true);
    let (wait,release,wake,_)=held(&mut rt);
    command(&mut rt,'5');
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(rt.find("memory-title").is_some());
    assert!(rt.find("memory-meta").is_none());
    assert!(!shown(&rt,"Nothing remembered"));
    release.send(()).unwrap();
    landed(&mut rt,&wake);
    assert!(shown(&rt,"nothing remembered yet"));
}

// App.tsx:3915–3920 and 4657–4664: a stale store/folder result cannot replace the current selection.
#[test]
fn job216_a_held_profile_cannot_overwrite_the_newly_opened_folders_read() {
    let (_old,old)=scratch(); let (_new,new)=scratch();
    old.save_json("teammates.json",&saved_team("Old folder teammate")).unwrap();
    old.save_json("memories.json",&memory("Old folder memory")).unwrap();
    new.save_json("teammates.json",&saved_team("New folder teammate")).unwrap();
    new.save_json("memories.json",&memory("New folder memory")).unwrap();
    let mut rt=fixture(&old,false);
    let (wait,release,wake,calls)=held(&mut rt);
    command(&mut rt,'5');
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s,_| { s.data=Some(new.clone()); s.home.folder_path=Some("another-folder".into()); });
    release.send(()).unwrap();
    landed(&mut rt,&wake);
    assert!(shown(&rt,"New folder memory"));
    assert!(!shown(&rt,"Old folder memory"));
    assert_eq!(calls.load(Ordering::SeqCst),2);
}

// App.tsx:3920–3921: missing roster answer is not a true zero.
#[test]
fn job216_cold_team_read_does_not_offer_an_empty_roster_while_held() {
    let (_dir,store)=scratch();
    store.save_json("teammates.json",&saved_team("Latest teammate")).unwrap();
    store.save_json("memories.json",&memory("Latest memory")).unwrap();
    let mut rt=fixture(&store,true);
    let (wait,release,wake,_)=held(&mut rt);
    command(&mut rt,'2');
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(rt.find("team-heading").is_some());
    assert!(!shown(&rt,"0 teammates"));
    assert!(rt.find("team-grid").is_none());
    release.send(()).unwrap();
    landed(&mut rt,&wake);
    assert!(shown(&rt,"Latest teammate"));
    assert!(rt.find("team-grid").is_some());
}

// App.tsx:3409,4657–4695: a memory update arriving during Team refresh
// keeps the newer whole read; a memory-only answer cannot strand Team.
#[test]
fn job216_memory_notice_during_held_team_read_does_not_supersede_the_whole_roster() {
    let (_dir,store)=scratch();
    store.save_json("teammates.json",&saved_team("Older incoming teammate")).unwrap();
    store.save_json("memories.json",&memory("Older incoming memory")).unwrap();
    let mut rt=fixture(&store,false);
    let (wait,release,wake,calls)=held(&mut rt);
    command(&mut rt,'2');
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    store.save_json("teammates.json",&saved_team("Latest teammate")).unwrap();
    store.save_json("memories.json",&memory("Latest memory")).unwrap();
    rt.update(|s,_| refresh_memories(s));
    release.send(()).unwrap();
    landed(&mut rt,&wake);
    assert!(shown(&rt,"Latest teammate"));
    assert!(!shown(&rt,"Older incoming teammate"));
    assert_eq!(calls.load(Ordering::SeqCst),2);
}

// App.tsx:3921,6660,6722: a teammate edit/list response is newer than
// an older profile read that was still in flight.
#[test]
fn job216_held_team_read_cannot_replace_a_newer_roster_receipt() {
    let (_dir,store)=scratch();
    store.save_json("teammates.json",&saved_team("Older incoming teammate")).unwrap();
    store.save_json("memories.json",&memory("Older incoming memory")).unwrap();
    let mut rt=fixture(&store,false);
    let (wait,release,wake,_)=held(&mut rt);
    command(&mut rt,'2');
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    store.save_json("teammates.json",&saved_team("Latest teammate")).unwrap();
    let roster=people::team(&store).unwrap();
    rt.update(|s,_| crate::apply_team_loaded(s, native::parse_roster(&roster.to_string()).unwrap(), roster));
    release.send(()).unwrap();
    landed(&mut rt,&wake);
    assert!(shown(&rt,"Latest teammate"),"newer roster receipt kept");
    assert!(!shown(&rt,"Older incoming teammate"));
}

// App.tsx:3958–3968 and Screens.tsx:850–895: routines are read with
// the profile but a more recent routine-file read owns its own cards.
#[test]
fn job216_a_held_team_receipt_does_not_bring_back_a_removed_routine() {
    let (_dir,store)=scratch();
    store.save_json("teammates.json",&saved_team("Latest teammate")).unwrap();
    store.save_json("memories.json",&memory("Latest memory")).unwrap();
    let old=json!({"schemaVersion":1,"routines":[{"routineId":"rt_one","name":"Earlier routine","teammateId":"tm_one","steps":["Read"],"route":{"runtime":"codex","model":"account-default","mode":"ask"},"createdAt":"2026-01-01T00:00:00Z","runs":0,"paused":true}]});
    store.save_json("routines.json",&old).unwrap();
    assert_eq!(crate::routines::list(&store).unwrap()["routines"].as_array().unwrap().len(),1);
    let mut rt=fixture(&store,false);
    let (wait,release,wake,_)=held(&mut rt);
    command(&mut rt,'2');
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    store.save_json("routines.json",&json!({"schemaVersion":1,"routines":[]})).unwrap();
    rt.update(|s,_| crate::routines_panel::reload_file(s));
    release.send(()).unwrap();
    landed(&mut rt,&wake);
    assert!(!shown(&rt,"Earlier routine"));
    assert_eq!(rt.state.routines.file["routines"],json!([]));
}

// App.tsx:3920 and SavedApprovalRules.tsx:26: a more recent successful
// rules read owns the list even if an earlier Team profile now answers.
#[test]
fn job216_a_held_team_receipt_cannot_restore_a_rule_removed_after_its_read() {
    let (_dir,store)=scratch();
    store.save_json("teammates.json",&saved_team("Latest teammate")).unwrap();
    store.save_json("memories.json",&memory("Latest memory")).unwrap();
    store.save_json("approval-rules.json",&json!({"schemaVersion":1,"rules":[
        {"ruleId":"a","effect":"allow","kind":"command","pattern":"echo old","createdAt":"2026-01-01T00:00:00Z"}
    ]})).unwrap();
    assert_eq!(crate::approval_rule_store::list(&store).unwrap().len(),1);
    let mut rt=fixture(&store,false);
    let (wait,release,wake,_)=held(&mut rt);
    command(&mut rt,'2');
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    store.save_json("approval-rules.json",&json!({"schemaVersion":1,"rules":[]})).unwrap();
    rt.update(|s,_| reload_rules(s));
    finish_rule_read_test(&mut rt.state);
    release.send(()).unwrap();
    landed(&mut rt,&wake);
    assert!(rt.state.people_panel.rules.is_empty());
}

// Screens.tsx:820–826 and App.tsx:4657–4695: a memory refresh must not
// strand a pending spending/roster read. The next opening keeps its last
// actual spending answer while the new Team request is still held.
#[test]
fn job218_memory_notice_during_a_month_read_keeps_the_new_spending_answer() {
    let (_dir, store) = scratch();
    let mut team = saved_team("Fixture teammate");
    team["missionOwners"] = json!({"m_month":"tm_one"});
    team["teammates"][0]["monthlyLimitUsd"] = json!(10.0);
    store.save_json("teammates.json", &team).unwrap();
    store.save_json("memories.json", &memory("First memory")).unwrap();
    let ledger_dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&ledger_dir).unwrap();
    let write_spend = |usd: f64| {
        let at = chrono::Local::now().to_rfc3339();
        let rows = [
            json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
                "missionId":"m_month","runtime":"codex","model":"fixture-model","createdAt":at,"prompt":"Fixture"}}),
            json!({"schemaVersion":27,"recordType":"mission.event","event":{
                "sequence":1,"occurredAt":at,"type":"run.completed","payload":{"usage":{"usd":usd}}}}),
        ];
        std::fs::write(ledger_dir.join("m_month.jsonl"),
            rows.iter().map(|row|format!("{row}\n")).collect::<String>()).unwrap();
    };
    write_spend(1.25);
    let mut rt = fixture(&store, true);
    command(&mut rt, '2');
    rt.update(|s,_| wait_for_profile_test(s));
    settle(&mut rt);
    assert!(shown(&rt, "$1.25 of $10.00"), "the first month answer is drawn");
    write_spend(2.75);
    let (entered, release, wake, _) = held(&mut rt);
    // Let the real periodic Team look reach the next month deadline without sleeping.
    rt.update(|s,_| {
        s.people_panel.month_read = Some(std::time::Instant::now() - Duration::from_secs(31));
        poll(s);
    });
    entered.recv_timeout(Duration::from_secs(30)).expect("the month look reached its worker");
    let (x,y) = rt.find("sidebar-home-button").or_else(|| rt.find("rail-home-button")).expect("the real Home button");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    settle(&mut rt);
    assert!(pages::is(&rt.state, pages::Page::Home));
    store.save_json("memories.json", &memory("New memory from a run")).unwrap();
    rt.update(|s,_| heard_memory_changed(s, &locust_core::people::MemoryChanged {
        by:"Fixture teammate".into(), kept:vec!["New memory from a run".into()], ..Default::default()
    }));
    release.send(()).unwrap();
    landed(&mut rt, &wake);
    // Return while the new opening read is held: whether the earlier
    // Memory answer displaced the month is visible on the real card now.
    let (entered, release, wake, _) = held(&mut rt);
    command(&mut rt, '2');
    entered.recv_timeout(Duration::from_secs(30)).unwrap();
    let new_spending = shown(&rt, "$2.75 of $10.00");
    let old_spending = shown(&rt, "$1.25 of $10.00");
    release.send(()).unwrap();
    landed(&mut rt, &wake);
    assert!(new_spending && !old_spending, "the pending month was lost behind the memory notice");
}

// Thread.tsx:1872–1878, InstructionsCard.tsx:27–50 and App.tsx:6622–6640:
// the confirmed interview Save supplies the new teammate prop; an older
// profile answer cannot undo it. The next mounted interview uses that prop.
#[test]
fn job218_interview_save_outdates_a_profile_read_already_held() {
    const PRIOR: &str = "The earlier saved instructions.";
    const NEW: &str = "The instructions just saved from this interview.";
    let (_dir, store) = scratch();
    let mut team = saved_team("Ada");
    // This is an editable complete route, not just the roster-read fixture
    // used by the surrounding tests: people.rs:699–703 requires a mode.
    team["teammates"][0]["route"] = json!({"runtime":"codex","model":"account-default","mode":"ask"});
    team["teammates"][0]["instructions"] = json!(PRIOR);
    store.save_json("teammates.json",&team).unwrap();
    store.save_json("memories.json",&memory("Fixture memory")).unwrap();
    // Use the plain workroom fixture and viewport of the existing mounted
    // InstructionsCard tests, not the Team reference scene and its overlays.
    let mut state=State::default();
    state.browser.initialized=true;
    state.data=Some(store.clone());
    state.people_panel.team=people::team(&store).unwrap();
    state.teammates=vec![Teammate {
        id:"tm_one".into(),name:"Ada".into(),role:"Research & Briefs".into(),runtime:None,
        model:None,account:None,busy:false,runs_in:"ask".into(),folder:None,
    }];
    state.selected=0;
    state.conversations.insert("tm_one".into(),Conversation {
        turns:vec![("You".into(),"Interview me so you can write your own standing instructions.".into()),
            ("Ada".into(),format!("Thanks.\n\n<locust-instructions>\n{NEW}\n</locust-instructions>"))],
        ..Default::default()
    });
    crate::pages::show(&mut state,crate::pages::Page::Conversation);
    crate::instructions_card::sync_state(&mut state);
    let mut rt=Box::new(rune::Runtime::new(state,crate::view,(1280.0,1200.0),rune::Env::new(true,1.0)));
    rt.on_key=Some(crate::on_key);
    settle(&mut rt);
    let (wait,release,wake,_) = held(&mut rt);
    command(&mut rt,'2');
    wait.recv_timeout(Duration::from_secs(30)).expect("the real Team key has already read the old instructions");
    rt.update(|s,_| crate::pages::show(s,crate::pages::Page::Conversation));
    settle(&mut rt);
    assert!(shown(&rt,"They take the place of the instructions Ada has now."));
    rt.update(|_,tx|tx.scroll_into_view("instructions-card-save"));
    settle(&mut rt);
    let button=rt.elements().into_iter().find(|e|!e.exiting && e.key.as_deref()==Some("instructions-card-save")).unwrap();
    let [x,y,w,h]=button.visible;
    assert!(w>1.0 && h>1.0,"the actual Save is reachable");
    let (x,y)=(x+w/2.0,y+h/2.0);
    let hit=rt.element_at(x,y).expect("the mounted Save hit target");
    assert!(hit.path()==button.path || hit.path().starts_with(&format!("{}/",button.path)),
        "the Save target is covered by {}",hit.path());
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    settle(&mut rt);
    // Save itself writes synchronously. Verify the true receipt before
    // checking its painted status, not a flag alone or a single old frame.
    assert_eq!(people::team(&store).unwrap()["teammates"][0]["instructions"],NEW,
        "real Save returned {:?}",rt.state.instructions_card.problem);
    let until=std::time::Instant::now()+Duration::from_secs(30);
    while rt.find("instructions-card-saved").is_none() {
        rt.frame(0.05);
        assert!(std::time::Instant::now()<until,"the saved receipt must become a mounted diagnostic");
        std::thread::yield_now();
    }
    release.send(()).unwrap();
    landed(&mut rt,&wake);

    // A second conversation, with the same proposed instructions, mounts
    // from the roster receipt rather than the first card's local Saved bit.
    rt.update(|s,_| {
        s.conversations.get_mut("tm_one").unwrap().conversation_id=Some("interview-two".into());
    });
    settle(&mut rt);
    assert!(rt.find("instructions-card-saved").is_some(),"the newer saved instructions still own the next interview's real card");
    assert!(rt.find("instructions-card-save").is_none());
    assert_eq!(people::team(&store).unwrap()["teammates"][0]["instructions"],NEW);
}

// MemoryScreen.tsx:604–606: words typed before a read began are a draft too.
#[test]
fn a_note_half_written_before_the_read_is_not_replaced_by_it() {
    let (_dir, store) = scratch();
    store.save_json("teammates.json", &saved_team("Latest teammate")).unwrap();
    store.save_json("memories.json", &memory("Latest memory")).unwrap();
    let mut rt = fixture(&store, false);
    rt.update(|s,_| s.people_panel.note.replace_text("Half written"));
    command(&mut rt,'5');
    rt.update(|s,_| wait_for_profile_test(s));
    settle(&mut rt);
    assert!(shown(&rt,"Latest memory"),"the read landed");
    assert_eq!(rt.state.people_panel.note.text,"Half written");
}
