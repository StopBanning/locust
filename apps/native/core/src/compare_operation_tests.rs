use super::*;
struct Fixture{root:PathBuf,store:Store}
impl Fixture {
    fn new()->Self{
        let root=std::env::temp_dir().join(format!("compare-operation-{}",crate::invariants::unique_nanos()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
        Self{root,store}
    }
}
impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}
fn input()->CreateCompareInput{
    CreateCompareInput{teammate_id:None,prompt:"Compare".into(),routes:vec![CompareRoute::new("codex","a"),CompareRoute::new("claude","b")],
        changes:false,changes_in:None,blind:false,base:None,rerun_of:None}
}

// Electron main/index.ts:8004–8015,8068,8104–8109. A visible new
// comparison must already be owned until its admitted columns are recorded.
#[test]
fn job221_new_comparison_is_owned_before_it_can_be_read(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let profile=f.store.clone();
    ON_COMPARE_VISIBLE.with(|hook|*hook.borrow_mut()=Some(Box::new(move|row|{
        let reopened=CompareStore::from_store(&profile).unwrap();
        assert_eq!(reopened.get(&row.compare_id).unwrap().unwrap().compare_id,row.compare_id);
        assert!(matches!(begin_operation(&profile,&row.compare_id),Err(e) if e==OPERATION_BUSY));
    })));
    let (first,guard)=store.create_guarded(input()).unwrap();
    let (second,other)=store.create_guarded(input()).unwrap();
    assert_ne!(first.compare_id,second.compare_id);
    assert!(begin_operation(&f.store,&first.compare_id).is_err());
    drop(guard);
    assert!(begin_operation(&f.store,&first.compare_id).is_ok());
    assert!(begin_operation(&f.store,&second.compare_id).is_err());
    drop(other);
}

#[test]
fn job221_compare_operation_releases_after_panic_and_never_holds_other_comparisons(){
    let f=Fixture::new();
    let panicked=std::panic::catch_unwind(||{
        let _guard=begin_operation(&f.store,"cmp_first").unwrap();
        assert!(begin_operation(&f.store,"cmp_first").is_err());
        let _other=begin_operation(&f.store,"cmp_second").unwrap();
        panic!("fixture operation panicked");
    });
    assert!(panicked.is_err());
    let payload=panicked.unwrap_err();
    assert_eq!(payload.downcast_ref::<&str>().copied(),Some("fixture operation panicked"));
    assert!(begin_operation(&f.store,"cmp_first").is_ok());
    assert!(begin_operation(&f.store,"cmp_second").is_ok());
    assert!(begin_operation(&f.store,"../not-a-comparison").is_err());
}

#[test]
fn job221_unknown_send_marker_survives_lost_worker_and_never_grants_an_empty_receipt(){
    let f=Fixture::new();
    std::fs::create_dir_all(f.store.ledger_dir().unwrap()).unwrap();
    {
        let mut op=begin_operation(&f.store,"cmp_unknown").unwrap();
        op.begin_send("start-a").unwrap();
        op.begin_send("start-b").unwrap();
        op.finish_send("start-b").unwrap();
        assert!(op.has_uncertain());
        // a lost response leaves start-a pending even after a known reply
        // for another column, and the worker/process releases its lock.
    }
    assert!(matches!(begin_operation(&f.store,"cmp_unknown"),Err(e) if e==UNKNOWN_COMPARISON));
    let marker=f.store.root().join("compare-operations").join("cmp_unknown.lock");
    let words=std::fs::read_to_string(&marker).unwrap();
    assert!(words.starts_with("begin start-a compare_send_"),"{words}");
    assert!(words.contains("\nbegin start-b compare_send_"),"{words}");
    assert!(words.ends_with("\ndone start-b\n"),"{words}");
    std::fs::write(&marker,"not a complete marker").unwrap();
    assert!(matches!(begin_operation(&f.store,"cmp_unknown"),Err(e) if e==UNKNOWN_COMPARISON));
    let mut known=begin_operation(&f.store,"cmp_known").unwrap();
    known.begin_send("retry-a").unwrap();known.finish_send("retry-a").unwrap();
    assert!(!known.has_uncertain());drop(known);
    assert!(begin_operation(&f.store,"cmp_known").is_ok());
}

#[test]
fn job221_late_exact_column_marker_reconciles_once_and_unrelated_marker_never_clears_it(){
    let f=Fixture::new();
    let store=CompareStore::from_store(&f.store).unwrap();
    let (compare,mut operation)=store.create_guarded(input()).unwrap();
    let marker=operation.begin_send("start-a").unwrap();
    drop(operation);
    let record=|id:&str,marker:&str|{
        crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,id,"First","model","fixture","codex",&[],None,
            &json!({"windowSendId":marker})).unwrap();
    };
    record("m_unrelated",&format!("{marker}-wrong"));
    assert!(matches!(begin_operation(&f.store,&compare.compare_id),Err(e) if e==UNKNOWN_COMPARISON));
    assert!(store.get(&compare.compare_id).unwrap().unwrap().slots[0].mission_ids.is_empty());
    record("m_exact",&marker);
    assert!(matches!(begin_operation(&f.store,&compare.compare_id),Err(e) if e.contains("earlier send was found")));
    drop(begin_operation(&f.store,&compare.compare_id).unwrap());
    let saved=store.get(&compare.compare_id).unwrap().unwrap();
    assert_eq!(saved.slots[0].mission_ids,vec!["m_exact".to_owned()]);
    assert!(saved.slots[1].mission_ids.is_empty());
}

/// Leaves `key` pending as a send made `minutes` ago would, and says its marker.
fn pending(f:&Fixture,id:&str,key:&str,minutes:u128)->String{
    let made=crate::invariants::unique_nanos()-minutes*60*1_000_000_000;
    let marker=format!("compare_send_1_{made:x}");
    drop(begin_operation(&f.store,id).unwrap());
    std::fs::write(f.store.root().join(OPERATIONS).join(format!("{id}.lock")),format!("begin {key} {marker}\n")).unwrap();
    marker
}

// The engine was down when the ask was made. Nothing was sent, so the comparison must open again, Keep included.
#[test]
fn a_send_no_ledger_ever_carried_is_let_go_after_ten_minutes_and_not_before(){
    let f=Fixture::new();
    std::fs::create_dir_all(f.store.ledger_dir().unwrap()).unwrap();
    let store=CompareStore::from_store(&f.store).unwrap();
    let compare=store.create(input()).unwrap();
    let id=compare.compare_id.as_str();
    let says=|key:&str,minutes:u128|{pending(&f,id,key,minutes);begin_operation(&f.store,id).err()};
    assert_eq!(says("start-a",9).as_deref(),Some(UNKNOWN_COMPARISON));
    assert_eq!(store.get(id).unwrap().unwrap().slots[0].refused,None);
    std::fs::write(f.store.root().join(OPERATIONS).join(format!("{id}.lock")),"").unwrap();
    for key in ["start-a","draft","judge-1","judge-2"]{
        assert_eq!(says(key,11).as_deref(),Some(NEVER_STARTED),"{key}");
        assert!(begin_operation(&f.store,id).is_ok(),"{key}: the next press goes through");
    }
    let saved=store.get(id).unwrap().unwrap();
    assert_eq!(saved.slots[0].refused.as_deref(),Some(NEVER_STARTED));
    assert_eq!(saved.slots[1].refused,None);
}

// A judge or a draft that did start is never put in the comparison by guesswork, and never keeps it closed.
#[test]
fn a_judge_that_did_start_is_said_to_have_started(){
    let f=Fixture::new();
    let store=CompareStore::from_store(&f.store).unwrap();
    let compare=store.create(input()).unwrap();
    let id=compare.compare_id.as_str();
    let marker=pending(&f,id,"judge-1",11);
    crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,"m_judge","First","model","fixture","codex",&[],None,
        &json!({"windowSendId":marker})).unwrap();
    assert!(matches!(begin_operation(&f.store,id),Err(e) if e.contains("did start")));
    assert!(begin_operation(&f.store,id).is_ok());
    let saved=store.get(id).unwrap().unwrap();
    assert!(saved.slots.iter().all(|col|col.mission_ids.is_empty()&&col.refused.is_none()));
}

#[test]
fn a_marker_line_cut_short_by_a_crash_does_not_close_the_comparison(){
    let f=Fixture::new();
    std::fs::create_dir_all(f.store.ledger_dir().unwrap()).unwrap();
    drop(begin_operation(&f.store,"cmp_torn").unwrap());
    let file=f.store.root().join(OPERATIONS).join("cmp_torn.lock");
    for torn in ["b","begin start-a compare_se","begin start-a compare_send_1_2\ndone start-a\ndone"]{
        std::fs::write(&file,torn).unwrap();
        let mut again=begin_operation(&f.store,"cmp_torn").unwrap_or_else(|e|panic!("{torn}: {e}"));
        again.begin_send("start-a").unwrap();again.finish_send("start-a").unwrap();
        drop(again);
        assert!(begin_operation(&f.store,"cmp_torn").is_ok(),"{torn}");
    }
}
