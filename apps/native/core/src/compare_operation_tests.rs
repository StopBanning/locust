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
    let marker_a;
    {
        let mut op=begin_operation(&f.store,"cmp_unknown").unwrap();
        marker_a=op.begin_send("start-a").unwrap();
        // The same start is never begun twice while its first answer is not known.
        assert!(op.begin_send("start-a").is_err());
        op.begin_send("start-b").unwrap();
        op.finish_send("start-b").unwrap();
        assert!(op.has_uncertain());
        // a lost response leaves start-a pending even after a known reply
        // for another column, and the worker/process releases its lock.
    }
    // The worker died but the engine still holds the admission. No
    // timestamp, even one older than the previous cutoff, authorizes reask.
    let engine_gate=AdmissionGate::open(&f.store,"cmp_unknown").unwrap();
    assert!(engine_gate.states.get(&marker_a)==Some(&AdmissionState::Permitted));
    assert!(matches!(begin_operation(&f.store,"cmp_unknown"),Err(e) if e==UNKNOWN_COMPARISON));
    drop(engine_gate);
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
    let gate=AdmissionGate::open(&f.store,&compare.compare_id).unwrap();
    assert!(matches!(begin_operation(&f.store,&compare.compare_id),Err(e) if e==UNKNOWN_COMPARISON));
    assert!(store.get(&compare.compare_id).unwrap().unwrap().slots[0].mission_ids.is_empty());
    record("m_exact",&marker);
    drop(gate);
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

// Correct the former ten-minute assertion: absence of a ledger is proof
// only when the engine cannot still admit that marker. A legacy marker
// can never acquire the new owner-side permission retroactively.
#[test]
fn a_send_no_ledger_ever_carried_is_let_go_only_when_the_engine_cannot_admit_it(){
    let f=Fixture::new();
    std::fs::create_dir_all(f.store.ledger_dir().unwrap()).unwrap();
    let store=CompareStore::from_store(&f.store).unwrap();
    let compare=store.create(input()).unwrap();
    let id=compare.compare_id.as_str();
    let says=|key:&str,minutes:u128|{pending(&f,id,key,minutes);begin_operation(&f.store,id).err()};
    assert_eq!(says("start-a",9).as_deref(),Some(UNKNOWN_COMPARISON));
    assert_eq!(store.get(id).unwrap().unwrap().slots[0].refused,None);
    // Even a legacy marker hours old was never protected by the new gate.
    std::fs::write(f.store.root().join(OPERATIONS).join(format!("{id}.lock")),"").unwrap();
    assert_eq!(says("start-a",600).as_deref(),Some(UNKNOWN_COMPARISON));
    assert_eq!(store.get(id).unwrap().unwrap().slots[0].refused,None);
    std::fs::write(f.store.root().join(OPERATIONS).join(format!("{id}.lock")),"").unwrap();
    for key in ["start-a","draft","judge-1","judge-2"]{
        let mut op=begin_operation(&f.store,id).unwrap();
        let marker=op.begin_send(key).unwrap();drop(op);
        // The same gate the engine consumes is currently idle. This
        // recovery takes it and revokes permission before reopening.
        assert_eq!(begin_operation(&f.store,id).err().as_deref(),Some(NEVER_STARTED),"{key}");
        assert!(begin_operation(&f.store,id).is_ok(),"{key}: the next press goes through");
        let mut entered=false;
        assert!(with_marked_admission(&f.store,&marker,||{entered=true;panic!("revoked request reached the runtime")}).is_err());
        assert!(!entered,"a delayed request cannot start after the reopen");
    }
    let saved=store.get(id).unwrap().unwrap();
    assert_eq!(saved.slots[0].refused.as_deref(),Some(NEVER_STARTED));
    assert_eq!(saved.slots[1].refused,None);
}

#[test]
fn job223_compare_owner_held_after_window_lost_and_dirty_ledger_never_grants_another_send(){
    let f=Fixture::new();
    let store=CompareStore::from_store(&f.store).unwrap();
    let (compare,mut op)=store.create_guarded(input()).unwrap();
    let id=&compare.compare_id;
    let marker=op.begin_send("start-a").unwrap();
    drop(op);
    // Real owner entry consumes the permit and holds its gate across the
    // callback, even after the window's operation lock was released.
    let second_attempt=with_marked_admission(&f.store,&marker,||{
        // Even a ledger header that has landed does not prove the owner
        // finished admission; no Keep or second Ask can cross its live gate.
        crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,"m_held","First","model","fixture","codex",&[],None,
            &json!({"windowSendId":marker})).unwrap();
        assert!(matches!(begin_operation(&f.store,id),Err(e) if e==UNKNOWN_COMPARISON));
        std::fs::remove_file(f.store.ledger_dir().unwrap().join("m_held.jsonl")).unwrap();
        assert!(with_marked_admission(&f.store,&marker,||panic!("the same marker was admitted twice")).is_err());
        Err("The fixture refused before launch.".into())
    });
    assert_eq!(second_attempt.unwrap_err(),"The fixture refused before launch.");
    let dir=f.store.ledger_dir().unwrap();std::fs::create_dir_all(&dir).unwrap();
    let dirty=dir.join("m_unreadable.jsonl");std::fs::write(&dirty,b"damaged header").unwrap();
    assert!(matches!(begin_operation(&f.store,id),Err(e) if e==UNKNOWN_COMPARISON));
    std::fs::remove_file(&dirty).unwrap();
    // No marker in a now-readable ledger and no live admission lock:
    // the owner cannot start it later, even if its reply was lost.
    assert!(matches!(begin_operation(&f.store,id),Err(e) if e==NEVER_STARTED));
    assert!(begin_operation(&f.store,id).is_ok());
    assert!(with_marked_admission(&f.store,&marker,||panic!("a consumed marker was revived")).is_err());
}

#[test]
fn job223_first_compare_never_entered_can_reopen_without_a_ledger_directory(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let (compare,mut op)=store.create_guarded(input()).unwrap();
    let marker=op.begin_send("start-a").unwrap();drop(op);
    let dir=f.store.ledger_dir().unwrap();
    if dir.exists(){std::fs::remove_dir_all(dir).unwrap();}
    assert!(matches!(begin_operation(&f.store,&compare.compare_id),Err(e) if e==NEVER_STARTED));
    assert!(begin_operation(&f.store,&compare.compare_id).is_ok());
    assert!(with_marked_admission(&f.store,&marker,||panic!("an old request entered")).is_err());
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

#[test]
fn job223_an_entered_compare_without_receipt_stays_unknown_even_with_readable_empty_history(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let (compare,mut op)=store.create_guarded(input()).unwrap();
    let marker=op.begin_send("start-a").unwrap();drop(op);
    std::fs::create_dir_all(f.store.ledger_dir().unwrap()).unwrap();
    let lost=std::panic::catch_unwind(||{
        let _=with_marked_admission(&f.store,&marker,||panic!("fixture owner died inside admission"));
    });
    assert!(lost.is_err());
    assert!(matches!(begin_operation(&f.store,&compare.compare_id),Err(e) if e==UNKNOWN_COMPARISON));
    assert!(store.get(&compare.compare_id).unwrap().unwrap().slots[0].refused.is_none());
    assert!(with_marked_admission(&f.store,&marker,||panic!("entered was admitted twice")).is_err());
}

#[test]
fn job223_started_receipt_is_not_never_started_after_the_history_is_erased(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let (compare,mut op)=store.create_guarded(input()).unwrap();
    let marker=op.begin_send("start-a").unwrap();drop(op);
    with_marked_admission(&f.store,&marker,||{
        crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,"m_started","First","model","fixture","codex",&[],None,
            &json!({"windowSendId":marker})).unwrap();
        Ok(crate::engine::Started{conversation_id:"m_started".into(),turn:Some("m_started".into()),mode:"ask".into()})
    }).unwrap();
    std::fs::remove_file(f.store.ledger_dir().unwrap().join("m_started.jsonl")).unwrap();
    assert!(matches!(begin_operation(&f.store,&compare.compare_id),Err(e) if e.contains("did start")&&e.contains("history")));
    assert!(begin_operation(&f.store,&compare.compare_id).is_ok());
    let saved=store.get(&compare.compare_id).unwrap().unwrap();let column=&saved.slots[0];
    assert!(column.refused.is_none()&&column.mission_ids.is_empty(),"do not invent a reattachment or claim never started");
    assert!(with_marked_admission(&f.store,&marker,||panic!("deleted history granted another admission")).is_err());
}

#[test]
fn job223_exact_trashed_marker_says_it_started_without_reattaching_it(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let (compare,mut op)=store.create_guarded(input()).unwrap();
    let marker=op.begin_send("start-a").unwrap();drop(op);
    let lost=std::panic::catch_unwind(||{
        let _=with_marked_admission(&f.store,&marker,||{
            crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,"m_trashed","First","model","fixture","codex",&[],None,
                &json!({"windowSendId":marker})).unwrap();
            panic!("fixture owner died after its ledger");
        });
    });assert!(lost.is_err());
    let dir=f.store.ledger_dir().unwrap();
    let trash=dir.join(".trash");std::fs::create_dir(&trash).unwrap();
    std::fs::rename(dir.join("m_trashed.jsonl"),trash.join("m_trashed.jsonl")).unwrap();
    assert!(matches!(begin_operation(&f.store,&compare.compare_id),Err(e) if e.contains("did start")&&e.contains("history")));
    let saved=store.get(&compare.compare_id).unwrap().unwrap();
    assert!(saved.slots[0].mission_ids.is_empty()&&saved.slots[0].refused.is_none());
}

#[test]
fn job223_person_can_reopen_old_unknown_without_an_automatic_send_but_not_while_owner_is_held(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let (compare,mut op)=store.create_guarded(input()).unwrap();
    let marker=op.begin_send("start-a").unwrap();drop(op);
    std::fs::create_dir_all(f.store.ledger_dir().unwrap()).unwrap();
    let lost=std::panic::catch_unwind(||{
        let _=with_marked_admission(&f.store,&marker,||{
            assert!(acknowledge_unknown(&f.store,&compare.compare_id).is_err(),"the person cannot release an active owner");
            panic!("fixture engine stopped with no outcome");
        });
    });assert!(lost.is_err());
    assert!(matches!(begin_operation(&f.store,&compare.compare_id),Err(e) if e==UNKNOWN_COMPARISON));
    assert!(acknowledge_unknown(&f.store,&compare.compare_id).is_ok());
    assert!(begin_operation(&f.store,&compare.compare_id).is_ok());
    let saved=store.get(&compare.compare_id).unwrap().unwrap();
    assert!(saved.slots[0].mission_ids.is_empty()&&saved.slots[0].refused.is_none());
    assert!(with_marked_admission(&f.store,&marker,||panic!("acknowledgement replayed the old request")).is_err());

    let old=pending(&f,&compare.compare_id,"judge-1",600);
    assert!(matches!(begin_operation(&f.store,&compare.compare_id),Err(e) if e==UNKNOWN_COMPARISON));
    assert!(acknowledge_unknown(&f.store,&compare.compare_id).is_ok());
    assert!(begin_operation(&f.store,&compare.compare_id).is_ok());
    assert!(old.starts_with("compare_send_1_"));
    assert_eq!(store.get(&compare.compare_id).unwrap().unwrap(),saved);
}

#[test]
fn job223_acknowledgement_revokes_before_the_delayed_engine_can_enter(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let (compare,mut op)=store.create_guarded(input()).unwrap();
    let marker=op.begin_send("start-a").unwrap();drop(op);
    let dir=f.store.ledger_dir().unwrap();std::fs::create_dir_all(&dir).unwrap();
    let dirty=dir.join("m_unreadable.jsonl");std::fs::write(&dirty,b"damaged header").unwrap();
    // The first reconciliation sees unreadable evidence; it cannot revoke
    // on that read. The person's explicit worker then sees a repaired file.
    ON_ACK_RECONCILED.with(|hook|*hook.borrow_mut()=Some(Box::new(move||std::fs::remove_file(dirty).unwrap())));
    let profile=f.store.clone();
    ON_ACK_REVOKED.with(|hook|*hook.borrow_mut()=Some(Box::new(move||{
        assert!(with_marked_admission(&profile,&marker,||panic!("delayed admission entered between scan and journal completion")).is_err());
    })));
    assert!(acknowledge_unknown(&f.store,&compare.compare_id).is_ok());
    assert!(begin_operation(&f.store,&compare.compare_id).is_ok());
}

#[test]
fn job223_rerun_reconciles_only_its_linked_exact_column_and_keeps_aggregate_unknown(){
    let f=Fixture::new();
    let store=CompareStore::from_store(&f.store).unwrap();
    let origin=store.create(input()).unwrap();
    let child_input=||CreateCompareInput{rerun_of:Some(origin.compare_id.clone()),..input()};
    let (child,mut op)=store.create_guarded(child_input()).unwrap();
    store.add_rerun(&origin.compare_id,&child.compare_id).unwrap();
    let admitted=|marker:&str,mission:&str|{
        with_marked_admission(&f.store,marker,||{
            let _writer=crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,mission,"First","model","fixture","codex",&[],None,
                &json!({"windowSendId":marker})).unwrap();
            Ok(crate::engine::Started{conversation_id:mission.to_owned(),mode:"ask".into(),turn:Some(mission.to_owned())})
        }).unwrap();
    };
    let marker=op.begin_send("start-a").unwrap();admitted(&marker,"m_rerun_exact");drop(op);
    assert!(matches!(begin_operation(&f.store,&child.compare_id),Err(e) if e.contains("earlier send was found")));
    let mut op=begin_operation(&f.store,&child.compare_id).unwrap();
    assert_eq!(store.get(&child.compare_id).unwrap().unwrap().slots[0].mission_ids,["m_rerun_exact"]);
    let marker=op.begin_send("judge-1").unwrap();admitted(&marker,"m_rerun_judge");drop(op);
    assert!(matches!(begin_operation(&f.store,&child.compare_id),Err(e) if e==UNKNOWN_COMPARISON));
    assert!(store.get(&child.compare_id).unwrap().unwrap().judge.is_none());
    assert!(acknowledge_unknown(&f.store,&child.compare_id).is_err());

    let (unlinked,mut op)=store.create_guarded(child_input()).unwrap();
    let marker=op.begin_send("start-a").unwrap();admitted(&marker,"m_unlinked");drop(op);
    assert!(matches!(begin_operation(&f.store,&unlinked.compare_id),Err(e) if e==UNKNOWN_COMPARISON));
    assert!(store.get(&unlinked.compare_id).unwrap().unwrap().slots[0].mission_ids.is_empty());

    let (conflict,mut op)=store.create_guarded(child_input()).unwrap();
    store.add_rerun(&origin.compare_id,&conflict.compare_id).unwrap();
    let marker=op.begin_send("start-a").unwrap();
    with_marked_admission(&f.store,&marker,||{
        let _writer=crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,"m_recorded","First","model","fixture","codex",&[],None,
            &json!({"windowSendId":marker})).unwrap();
        Ok(crate::engine::Started{conversation_id:"m_other".into(),mode:"ask".into(),turn:Some("m_other".into())})
    }).unwrap();drop(op);
    assert!(matches!(begin_operation(&f.store,&conflict.compare_id),Err(e) if e==UNKNOWN_COMPARISON));
    assert!(store.get(&conflict.compare_id).unwrap().unwrap().slots[0].mission_ids.is_empty());

    // A legacy marker never held the v2 engine admission, and a rerun
    // has no ordinary Ask/Add action even if that marker is v2.
    let (legacy,op)=store.create_guarded(child_input()).unwrap();drop(op);
    store.add_rerun(&origin.compare_id,&legacy.compare_id).unwrap();
    let marker=pending(&f,&legacy.compare_id,"start-a",600);
    let _writer=crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,"m_legacy_child","First","model","fixture","codex",&[],None,
        &json!({"windowSendId":marker})).unwrap();
    assert!(matches!(begin_operation(&f.store,&legacy.compare_id),Err(e) if e==UNKNOWN_COMPARISON));
    let (ask,mut op)=store.create_guarded(child_input()).unwrap();store.add_rerun(&origin.compare_id,&ask.compare_id).unwrap();
    let marker=op.begin_send("ask-a").unwrap();admitted(&marker,"m_unasked_child");drop(op);
    assert!(matches!(begin_operation(&f.store,&ask.compare_id),Err(e) if e==UNKNOWN_COMPARISON));

    let (settled,mut op)=store.create_guarded(child_input()).unwrap();store.add_rerun(&origin.compare_id,&settled.compare_id).unwrap();
    let marker=op.begin_send("start-a").unwrap();admitted(&marker,"m_already_settled");drop(op);
    store.settle(&settled.compare_id).unwrap();
    assert!(matches!(begin_operation(&f.store,&settled.compare_id),Err(e) if e==UNKNOWN_COMPARISON));
}

#[test]
fn job224_closed_window_cannot_reopen_an_admitted_rubric_draft_while_the_owner_is_live_or_unknown(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let (comparison,mut operation)=store.create_guarded(input()).unwrap();
    let marker=operation.begin_send("draft").unwrap();
    let started=with_marked_admission(&f.store,&marker,||{
        crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,"m_rubric","Draft","model","fixture","codex",&[],None,
            &json!({"windowSendId":marker})).unwrap();
        Ok(crate::engine::Started{conversation_id:"m_rubric".into(),turn:Some("m_rubric".into()),mode:"ask".into()})
    }).unwrap();
    store.add_point_draft(&comparison.compare_id,&started.conversation_id).unwrap();
    // The window died while waiting for the draft's answer. Its point
    // ledger is gone, but the owner still says its exact mission runs.
    drop(operation);
    std::fs::remove_file(f.store.ledger_dir().unwrap().join("m_rubric.jsonl")).unwrap();
    DRAFT_LIVE_FOR_TEST.with(|hook|*hook.borrow_mut()=Some(Box::new(|id|{assert_eq!(id,"m_rubric");Ok(true)})));
    let live=begin_operation(&f.store,&comparison.compare_id).err();
    DRAFT_LIVE_FOR_TEST.with(|hook|*hook.borrow_mut()=Some(Box::new(|_|Err("The fixture owner did not answer.".into()))));
    let unknown=begin_operation(&f.store,&comparison.compare_id).err();
    DRAFT_LIVE_FOR_TEST.with(|hook|*hook.borrow_mut()=Some(Box::new(|_|Ok(false))));
    let ended=begin_operation(&f.store,&comparison.compare_id).err();
    DRAFT_LIVE_FOR_TEST.with(|hook|*hook.borrow_mut()=None);
    assert_eq!(live.as_deref(),Some(OPERATION_BUSY));
    assert_eq!(unknown.as_deref(),Some(UNKNOWN_COMPARISON));
    assert!(ended.is_some_and(|why|why.contains("did start")&&why.contains("history")));
    assert!(begin_operation(&f.store,&comparison.compare_id).is_ok());
    assert_eq!(store.get(&comparison.compare_id).unwrap().unwrap().point_drafts,["m_rubric"]);
}

#[test]
fn one_damaged_record_keeps_sending_closed_but_not_the_persons_own_reopen(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let (compare,mut op)=store.create_guarded(input()).unwrap();
    op.begin_send("start-a").unwrap();drop(op);
    let dir=f.store.ledger_dir().unwrap();std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("m_other_conversation.jsonl"),b"{").unwrap();
    assert!(matches!(begin_operation(&f.store,&compare.compare_id),Err(e) if e==UNKNOWN_COMPARISON));
    assert!(acknowledge_unknown(&f.store,&compare.compare_id).is_ok());
    assert!(begin_operation(&f.store,&compare.compare_id).is_ok());
    // One that did start is still found past the damage, and not called unsent.
    let marker=pending(&f,&compare.compare_id,"judge-1",11);
    crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,"m_started_judge","First","model","fixture","codex",&[],None,
        &json!({"windowSendId":marker})).unwrap();
    assert!(acknowledge_unknown(&f.store,&compare.compare_id).is_err());
}

#[test]
fn a_column_that_answers_after_a_refusal_is_no_longer_called_refused(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let compare=store.create(input()).unwrap();
    let refused=store.refuse(&compare.compare_id,CompareSlotId::A,"The plan ran out.").unwrap();
    assert_eq!(refused.slots[0].refused.as_deref(),Some("The plan ran out."));
    let answered=store.add_turn(&compare.compare_id,CompareSlotId::A,"m_follow_up").unwrap();
    assert_eq!(answered.slots[0].refused,None);
}

// Two hundred are kept. The oldest once made way for its own rerun, and changes nobody had decided on went too.
#[test]
fn room_for_one_more_is_never_made_from_the_one_run_again_or_from_undecided_changes(){
    let f=Fixture::new();let store=CompareStore::from_store(&f.store).unwrap();
    let make=|changes:bool,rerun_of:Option<String>|store.create(CreateCompareInput{changes,rerun_of,..input()}).unwrap().compare_id;
    let origin=make(false,None);
    let waiting=make(true,None);
    let next=make(false,None);
    for _ in 3..MAX_COMPARES {make(false,None);}
    let rerun=make(false,Some(origin.clone()));
    let there=|id:&str|store.get(id).unwrap().is_some();
    let count = store.list().unwrap().len();
    assert_eq!(count, MAX_COMPARES);
    assert_eq!(count, 200);
    assert!(there(&origin)&&there(&waiting)&&there(&rerun));
    assert!(!there(&next),"the oldest finished one makes way");
    store.add_rerun(&origin,&rerun).unwrap();
}
