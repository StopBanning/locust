//! The renderer asks for its existing comparison list once, and keeps it
//! mounted while the main process reads it (App.tsx:2070–2072).
use super::*;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

fn compare_fixture(store: &store::Store) -> Compare {
    let cs = locust_core::compare::CompareStore::from_store(store).unwrap();
    let mut a = CompareRoute::new("codex", "local-a");
    a.label = Some("First choice".into());
    let mut b = CompareRoute::new("codex", "local-b");
    b.label = Some("Second choice".into());
    let cmp = cs.create(CreateCompareInput {
        teammate_id: None, prompt:"Compare the alternatives".into(), routes:vec![a,b],
        changes:false, changes_in:None, blind:false, base:None, rerun_of:None,
    }).unwrap();
    cs.add_turn(&cmp.compare_id, CompareSlotId::A, "m_answer_a").unwrap();
    cs.add_turn(&cmp.compare_id, CompareSlotId::B, "m_answer_b").unwrap()
}

fn window(store: store::Store, cmp: &Compare) -> Box<rune::Runtime<State>> {
    let mut s = State::default();
    s.data = Some(store);
    s.demo = true;
    s.browser.initialized = true;
    s.reduced_motion.set(true);
    pages::show(&mut s, pages::Page::Compare);
    s.compare.compares = vec![cmp.clone()];
    s.compare.loaded = true;
    s.compare.active_id = Some(cmp.compare_id.clone());
    for (id, text) in [("m_answer_a", "First answer"), ("m_answer_b", "Second answer")] {
        s.compare.snapshots.insert(id.into(), ledger::Snapshot {
            tip:id.into(), items:vec![ledger::Item::Assistant { item_id:"final".into(),text:text.into(),r#final:true }],
            ..Default::default()
        });
    }
    let mut rt = Box::new(rune::Runtime::new(s, |s,_| view(s, &Palette::new(true)), (1219.0,800.0), rune::Env::new(true,1.0)));
    frames(&mut rt);
    rt
}

fn frames(rt: &mut rune::Runtime<State>) {
    for _ in 0..12 { rt.frame(0.05); }
}

fn shown(rt: &rune::Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref()==Some(key))
}

fn add(store: &store::Store, cmp: &Compare, model: &str) -> Compare {
    let mut route = CompareRoute::new("codex", model);
    route.label = Some(model.into());
    locust_core::compare::CompareStore::from_store(store).unwrap().add_column(&cmp.compare_id, route).unwrap()
}

#[test]
fn job216_a_held_comparison_list_keeps_the_columns_and_criteria_live_then_wakes() {
    let (_dir, store) = crate::org::tests::temp_store();
    let old = compare_fixture(&store);
    let mut rt = window(store.clone(), &old);
    assert!(shown(&rt,"compare-name-text-a") || shown(&rt,"compare-name-text-A"));
    let cs = add(&store,&old,"Third choice");
    let (entered, entry)=mpsc::channel();
    let (release, held)=mpsc::channel();
    let (wake, woke)=mpsc::channel();
    set_file_work_waker(&rt.state, Arc::new(move || { let _=wake.send(()); }));
    rt.state.compare.list_test_gate=Some(Box::new(move || {
        entered.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    rt.update(|s,_| reload_compares(s));
    entry.recv_timeout(Duration::from_secs(30)).unwrap();
    frames(&mut rt);
    assert_eq!(on_screen(&rt.state).unwrap().slots.len(),2);
    assert!(!shown(&rt,"compare-name-text-c") && !shown(&rt,"compare-name-text-C"));
    rt.update(|_,tx| tx.scroll_into_view("compare-judge-criteria"));
    frames(&mut rt);
    let (x,y)=rt.find("compare-judge-criteria").expect("the real criteria box remains");
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.paste("Do not lose these words."); frames(&mut rt);
    let field=rt.elements().into_iter().find(|e|e.key.as_deref()==Some("compare-judge-criteria")&&!e.exiting).unwrap();
    assert_eq!(field.text.as_deref(),Some("Do not lose these words."));
    release.send(()).unwrap();
    if rt.state.compare.list_job.is_pending() { woke.recv_timeout(Duration::from_secs(30)).expect("the list answers without input"); }
    let deadline=Instant::now()+Duration::from_secs(30);
    while rt.state.compare.list_reading.is_some() {
        rt.update_if(|s,_| poll_compare_list(s)); frames(&mut rt);
        assert!(Instant::now()<deadline);
        std::thread::yield_now();
    }
    assert_eq!(on_screen(&rt.state).unwrap(),&cs);
    assert!(shown(&rt,"compare-name-text-c") || shown(&rt,"compare-name-text-C"),"the third column is actually drawn");
    assert_eq!(rt.state.compare.criteria[&old.compare_id].text,"Do not lose these words.");
}

#[test]
fn job216_a_refused_or_older_list_cannot_erase_a_newer_comparison_receipt() {
    let (_dir, store)=crate::org::tests::temp_store();
    let old=compare_fixture(&store);
    let mut rt=window(store.clone(),&old);
    let _third=add(&store,&old,"Third choice");
    let (entered,entry)=mpsc::channel();
    let (release,held)=mpsc::channel();
    rt.state.compare.list_test_gate=Some(Box::new(move||{
        entered.send(()).unwrap(); held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    rt.update(|s,_|reload_compares(s));
    entry.recv_timeout(Duration::from_secs(30)).unwrap();
    // A comparison has at most three models. Record another turn in
    // the first column rather than invent an inadmissible fourth one.
    let latest=locust_core::compare::CompareStore::from_store(&store).unwrap()
        .add_turn(&old.compare_id,CompareSlotId::A,"m_newer_answer").unwrap();
    rt.update(|s,_|{
        s.compare.snapshots.insert("m_newer_answer".into(),ledger::Snapshot{
            tip:"m_newer_answer".into(),items:vec![ledger::Item::Assistant{item_id:"final".into(),text:"The newer answer".into(),r#final:true}],
            ..Default::default()
        });
        merge_admission(s,latest.clone());
    });
    let newer = |rt:&rune::Runtime<State>|rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t.contains("The newer answer")));
    frames(&mut rt);
    assert!(newer(&rt));
    release.send(()).unwrap();
    let deadline=Instant::now()+Duration::from_secs(30);
    while rt.state.compare.list_job.is_pending() {
        assert!(Instant::now()<deadline); std::thread::yield_now();
    }
    rt.update_if(|s,_|poll_compare_list(s)); frames(&mut rt);
    assert!(newer(&rt),"a late old list does not undo the new receipt");
    rt.update(|s,_|wait_for_compares(s));
    std::fs::write(store.root().join("compares.json"),b"{bad comparison file").unwrap();
    rt.update(|s,_|{ reload_compares(s); wait_for_compares(s); });
    frames(&mut rt);
    assert!(newer(&rt),"unknown is not empty");
    assert_eq!(on_screen(&rt.state).unwrap(),&latest);
}

#[test]
fn job216_the_compare_poll_asks_once_and_leaves_a_cold_refusal_unknown() {
    let (_dir,store)=crate::org::tests::temp_store();
    let old=compare_fixture(&store);
    let mut rt=window(store.clone(),&old);
    rt.update(|s,_| {s.compare.loaded=false; s.compare.compares.clear();});
    let (entered,entry)=mpsc::channel();
    let (release,held)=mpsc::channel();
    let (wake,woke)=mpsc::channel();
    let caller=std::thread::current().id();
    set_file_work_waker(&rt.state,Arc::new(move || {let _=wake.send(());}));
    rt.state.compare.list_test_gate=Some(Box::new(move||{
        assert_ne!(std::thread::current().id(),caller,"the real poll must not read the list on its thread");
        entered.send(()).unwrap();held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    // The window's production Compare poll, not a direct invocation of its reader.
    rt.update_if(|s,_|poll(s));
    entry.recv_timeout(Duration::from_secs(30)).expect("poll asked on its worker");
    frames(&mut rt);
    assert!(!shown(&rt,"compare-heads"));
    rt.update_if(|s,_|poll(s));
    assert!(rt.state.compare.list_reading.is_some());
    assert!(!rt.state.compare.list_again,"an idle look does not ask a second reader");
    release.send(()).unwrap();
    if rt.state.compare.list_job.is_pending(){woke.recv_timeout(Duration::from_secs(30)).unwrap();}
    let deadline=Instant::now()+Duration::from_secs(30);
    while rt.state.compare.list_reading.is_some(){
        rt.update_if(|s,_|poll(s));frames(&mut rt);assert!(Instant::now()<deadline);std::thread::yield_now();
    }
    assert!(shown(&rt,"compare-heads"));
    // A cold refusal is explicitly unknown and an idle poll does not
    // keep reopening the failed file for an answer.
    std::fs::write(store.root().join("compares.json"),b"{bad comparisons").unwrap();
    rt.update(|s,_| {
        s.compare.loaded=false;
        s.compare.compares.clear();
        s.compare.list_asked=None;
    });
    rt.update_if(|s,_|poll(s));
    rt.update(|s,_|wait_for_compares(s));
    frames(&mut rt);
    assert!(!shown(&rt,"compare-heads"));
    assert!(!rt.state.compare.loaded);
    rt.update_if(|s,_|poll(s));
    assert!(rt.state.compare.list_reading.is_none(),"idle refusal must not start a new read");
}

#[test]
fn job216_a_list_from_the_previous_profile_is_not_a_receipt_for_the_new_one() {
    let (_old_dir,old_store)=crate::org::tests::temp_store();
    let (_new_dir,new_store)=crate::org::tests::temp_store();
    let old=compare_fixture(&old_store);
    let new=compare_fixture(&new_store);
    let mut rt=window(old_store.clone(),&old);
    let (entered,entry)=mpsc::channel();
    let (release,held)=mpsc::channel();
    rt.state.compare.list_test_gate=Some(Box::new(move||{
        entered.send(()).unwrap();held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    let updated_old=add(&old_store,&old,"Old third choice");
    rt.update(|s,_|reload_compares(s));entry.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.update(|s,_|{
        s.data=Some(new_store.clone());
        s.compare.active_id=Some(new.compare_id.clone());
        // The new profile's already displayed answer must not be replaced
        // by the old profile's late list.
        s.compare.compares=vec![new.clone()];
    });
    frames(&mut rt);assert!(shown(&rt,"compare-heads"));
    release.send(()).unwrap();
    let deadline=Instant::now()+Duration::from_secs(30);
    while rt.state.compare.list_job.is_pending(){assert!(Instant::now()<deadline);std::thread::yield_now();}
    rt.update_if(|s,_|poll_compare_list(s));frames(&mut rt);
    assert!(shown(&rt,"compare-heads"),"late answer never replaces the new profile");
    assert!(!rt.state.compare.compares.iter().any(|c|c.compare_id==updated_old.compare_id));
    rt.update(|s,_|wait_for_compares(s));
    assert_eq!(on_screen(&rt.state).unwrap(),&new);
}

// App.tsx:2070–2072 and 8388: a list refresh requested while the startup
// read is held still has to arrive. The new comparison columns are the
// receipt, not just the presence of a queued reader.
#[test]
fn job218_rerun_notice_during_startup_list_read_draws_the_fresh_columns() {
    let (_dir, store) = crate::org::tests::temp_store();
    let old = compare_fixture(&store);
    let mut rt = window(store.clone(), &old);
    rt.state.compare.startup_live_read = Some(Box::new(|| Err("Fixture owner not available".into())));
    let (entered, entry) = mpsc::channel();
    let (release, held) = mpsc::channel();
    rt.state.compare.list_test_gate = Some(Box::new(move || {
        entered.send(()).unwrap();
        held.recv_timeout(Duration::from_secs(30)).unwrap();
    }));
    // The same one-time continuation the joined engine gives the window.
    rt.update(|s,_| {
        recover_once_joined(s);
        recover_after_join(s);
    });
    entry.recv_timeout(Duration::from_secs(30)).unwrap();
    // The window's first look makes the one owner whose workers raise this flag; none can raise it before that.
    rt.update_if(|s,_| poll(s));
    let latest = add(&store, &old, "Third choice");
    // A fake reruns worker writes and signals the ordinary dirty receipt.
    rt.state.compare.rerun_dirty.store(true, std::sync::atomic::Ordering::Release);
    rt.update_if(|s,_| poll(s));
    frames(&mut rt);
    assert!(!shown(&rt,"compare-name-text-c") && !shown(&rt,"compare-name-text-C"));
    release.send(()).unwrap();
    rt.update(|s,_| wait_for_compares(s));
    frames(&mut rt);
    assert_eq!(on_screen(&rt.state).unwrap(), &latest);
    assert!(shown(&rt,"compare-name-text-c") || shown(&rt,"compare-name-text-C"),
        "the refresh that arrived during the first read was lost");
}
