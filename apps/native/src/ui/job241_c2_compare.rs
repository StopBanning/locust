use super::*;

// CompareView.tsx:349–401,418–466,597–626; App.tsx:5183–5202.
// The actual answer-pick path must write its receipt in the same window
// that sent both turns, not merely paint a pre-made comparison.
#[test]
fn job241_c2_task11_send_two_answers_and_keep_one_with_the_durable_receipt(){
    let (_dirs,store,mut rt)=boxed_window();
    let _g=native::hooks::install(store.clone(),fake("m1-app-server.py","success"));
    launch_fixture_comparison(&mut rt);
    pump(&mut rt,"both real comparison columns answered",all_slots_answered);
    settle(&mut rt);
    assert!(text_in(&rt,"compare-col-a").join(" ").contains("Hello world"));
    assert!(text_in(&rt,"compare-col-b").join(" ").contains("Hello world"));
    let id=rt.state.compare.active_id.clone().expect("the new comparison");
    let cmp=locust_core::compare::CompareStore::from_store(&store).unwrap();
    let saved=cmp.get(&id).unwrap().unwrap();
    assert!(saved.kept.is_none());
    assert_eq!(saved.slots.len(),2);
    assert!(saved.slots.iter().all(|s|s.mission_ids.len()==1));
    let path=store.ledger_dir().unwrap();
    for slot in &saved.slots{
        let bytes=std::fs::read_to_string(path.join(format!("{}.jsonl",slot.mission_ids[0]))).unwrap();
        assert!(bytes.contains("Hello world")&&bytes.contains("run.completed"));
    }
    click(&mut rt,"compare-keep-a");
    wait_for_compare_file_work(&mut rt);
    assert_eq!(cmp.get(&id).unwrap().unwrap().kept.unwrap().slot,locust_core::compare::CompareSlotId::A);
    assert!(text_in(&rt,"compare-foot-a").join(" ").contains("Kept"));
}
