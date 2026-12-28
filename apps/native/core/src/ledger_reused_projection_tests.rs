// The conversation projection is the same as an independent cold reader, even
// when a later or rewritten record changes the facts an earlier turn supplied.
// No clock sleeps: use a fixed replay minute and explicit file order.
use super::*;
use std::io::Write;

fn row(id: &str, parent: Option<(&str, &str)>, words: &str) -> Value {
    let mut head = created(id, words);
    if let Some((parent, reason)) = parent {
        head["metadata"]["continuesFrom"] = json!({"missionId":parent,"reason":reason});
    }
    head
}
fn append(temp: &Temp, id: &str, event: Value) {
    writeln!(OpenOptions::new().append(true).open(temp.path(id)).unwrap(), "{event}").unwrap();
}
fn peer(message: &str) -> Value {
    json!({"schemaVersion":27,"recordType":"mission.peer","ledgerSequence":9,
        "occurredAt":"2026-01-01T00:00:01Z","link":{
        "direction":"received","messageId":message,"peerTeammateId":"tm_peer","occurredAt":"2026-01-01T00:00:01Z"
    }})
}
fn read(temp: &Temp) -> Session {
    Session::new(temp.0.clone(), "root".into())
        .with_headless_replay(Some("2026-01-01T00:03:00Z".parse().unwrap()), true)
}
fn equivalent(temp: &Temp, kept: &mut Session) -> Snapshot {
    let actual = kept.poll().unwrap();
    let cold = read(temp).poll().unwrap();
    assert_eq!(actual, cold, "every visible snapshot field must match a new reader");
    actual
}

#[test]
fn the_retained_live_conversation_does_not_reproject_settled_turns() {
    let temp = Temp::new();
    write(&temp.path("root"), &[row("root",None,"first"), delta(1,"First answer","replace",true), event(2,"run.completed",json!({}))]);
    write(&temp.path("middle"), &[row("middle",Some(("root","follow-up")),"second"), delta(1,"Second answer","replace",true), event(2,"run.completed",json!({}))]);
    write(&temp.path("tip"), &[row("tip",Some(("middle","follow-up")),"third"), delta(1,"Working","replace",false)]);
    let mut kept = read(&temp);
    let first = equivalent(&temp, &mut kept);
    assert!(first.running);
    let before = kept.projected_turns;
    let (builds, reads) = (kept.builds, kept.tip_reads);
    assert_eq!(equivalent(&temp, &mut kept), first);
    assert_eq!(kept.builds,builds,"no assembly");
    assert_eq!(kept.tip_reads,reads+1,"tip still checked");
    assert_eq!(kept.projected_turns, before, "unchanged live look must not project a turn again");
    append(&temp,"tip",delta(2," onward","append",false));
    let next = equivalent(&temp,&mut kept);
    assert_ne!(next,first);
    assert_eq!(kept.projected_turns,before+1,"new tip event projects only that turn");
}

#[test]
fn reused_projection_rechecks_carry_on_handoff_and_plan_dependencies() {
    let temp = Temp::new();
    let plan = |status| json!({"itemId":"plan","plan":[{"content":"Review result","status":status}]});
    write(&temp.path("root"), &[
        row("root",None,"first"),
        event(1,"plan.updated",plan("in_progress")),
        delta(2,"First answer","replace",true),
        event(3,"run.failed",json!({"kind":"authentication-failed","message":"Provider needs sign-in"})),
        peer("wm_root"),
    ]);
    let mut kept = read(&temp);
    equivalent(&temp,&mut kept);
    let mut handoff = row("switch",Some(("root","route-switch")),"Carry on");
    handoff["metadata"]["runtime"] = json!("claude");
    handoff["metadata"]["startedBy"] = json!({"kind":"carry-on","from":"codex"});
    write(&temp.path("switch"), &[handoff,event(1,"plan.updated",plan("completed")),delta(2,"Second answer","replace",true),event(3,"run.completed",json!({})),peer("wm_switch")]);
    let stitched = equivalent(&temp,&mut kept);
    assert!(stitched.items.iter().any(|i|matches!(i,Item::Handoff{..})));
    assert_eq!(stitched.turn_metas.last().unwrap().mission_id,"switch");
    assert!(stitched.items.iter().any(|i| matches!(i,Item::Handoff{to,..} if to.carried_on_for.is_some())));
    append(&temp,"switch",delta(4,"A further reply","replace",true));
    let next = equivalent(&temp,&mut kept);
    assert!(next.items.iter().any(|i| matches!(i,Item::Handoff{from,..} if from.mission_id=="root")));
    assert_eq!(next.peer_link_index.as_ref().unwrap()["root"],[0]);
    assert_eq!(next.peer_link_index.as_ref().unwrap()["switch"],[1]);
    // A new receipt on the already drained ancestor changes the carried plan
    // for the handoff. The prefix and its dependent handoff must both refresh.
    append(&temp,"root",event(4,"plan.updated",plan("completed")));
    append(&temp,"root",event(5,"run.completed",json!({})));
    let revised = equivalent(&temp,&mut kept);
    assert_ne!(next,revised, "the late ancestor receipt changes the stitched projection");
}

#[test]
fn reused_projection_rechecks_late_compaction_and_receipt_on_an_ancestor() {
    let temp = Temp::new();
    write(&temp.path("root"), &[
        row("root",None,"first"),
        event(1,"run.completed",json!({"usage":{"contextTokens":100,"contextWindow":200,"inputTokens":9,"costUsd":0.25}})),
        delta(2,"First answer","replace",true),
        event(3,"run.completed",json!({})),
    ]);
    write(&temp.path("tip"), &[row("tip",Some(("root","follow-up")),"next")]);
    let mut kept = read(&temp);
    let first = equivalent(&temp,&mut kept);
    assert!(first.context.is_some(),"{first:?}");
    append(&temp,"root",event(4,"adapter.diagnostic",json!({"code":"codex.context_compacted","message":"Compacted","severity":"info"})));
    let compact = equivalent(&temp,&mut kept);
    assert!(compact.context.is_none(),"{compact:?}");
    append(&temp,"root",event(5,"run.completed",json!({"usage":{"contextTokens":50,"contextWindow":200,"inputTokens":7,"costUsd":0.5}})));
    let receipt = equivalent(&temp,&mut kept);
    assert_ne!(receipt,compact);
    assert!(receipt.context.is_some());
    append(&temp,"root",json!({"schemaVersion":27,"recordType":"mission.peer","ledgerSequence":8,"occurredAt":"2026-01-01T00:00:01Z","link":{
        "direction":"received","messageId":"wm_late","peerTeammateId":"tm_peer","occurredAt":"2026-01-01T00:00:01Z"
    }}));
    let linked = equivalent(&temp,&mut kept);
    assert_eq!(linked.peer_links.len(),1);
    assert_eq!(linked.peer_link_index.as_ref().unwrap()["root"],[0]);
    append(&temp,"tip",json!({"schemaVersion":27,"recordType":"mission.peer","ledgerSequence":1,"occurredAt":"2026-01-01T00:00:01Z","link":{
        "direction":"received","messageId":"wm_tip","peerTeammateId":"tm_peer","occurredAt":"2026-01-01T00:00:01Z"
    }}));
    let tip_link = equivalent(&temp,&mut kept);
    assert_eq!(tip_link.peer_link_index.as_ref().unwrap()["root"],[0]);
    assert_eq!(tip_link.peer_link_index.as_ref().unwrap()["tip"],[1]);
    append(&temp,"tip",delta(2,"A fresh reply","replace",false));
    assert_eq!(equivalent(&temp,&mut kept).peer_link_index,tip_link.peer_link_index);
}

#[test]
fn reused_projection_rechecks_a_replaced_ledger_and_a_new_branch() {
    let temp = Temp::new();
    write(&temp.path("root"), &[row("root",None,"Original prompt"),delta(1,"Original answer","replace",true),event(2,"run.completed",json!({}))]);
    write(&temp.path("tip"), &[row("tip",Some(("root","follow-up")),"Old branch"),delta(1,"Existing answer","replace",true),event(2,"run.completed",json!({}))]);
    let mut kept = read(&temp);
    kept.set_rescan(Duration::ZERO);
    let first = equivalent(&temp,&mut kept);
    let replacement = temp.0.join("replacement");
    write(&replacement, &[row("root",None,"New prompt"),delta(1,"New answer","replace",true),event(2,"run.completed",json!({}))]);
    fs::rename(replacement,temp.path("root")).unwrap();
    let rewritten = equivalent(&temp,&mut kept);
    assert_ne!(rewritten,first);
    assert!(rewritten.items.iter().any(|i|matches!(i,Item::User(s) if s=="New prompt")));
    write(&temp.path("branch"), &[row("branch",Some(("root","follow-up")),"New branch"), delta(1,"Branch answer","replace",true)]);
    // The branch is chosen by mtime, irrespective of directory listing order.
    OpenOptions::new().write(true).open(temp.path("branch")).unwrap().set_modified(SystemTime::now()+Duration::from_secs(20)).unwrap();
    let branch = equivalent(&temp,&mut kept);
    assert_eq!(branch.tip,"branch");
    assert!(!branch.items.iter().any(|i|matches!(i,Item::User(s) if s=="Old branch")));
}

#[test]
fn reused_projection_notices_a_checkpoint_for_an_already_settled_ancestor() {
    let temp = Temp::new();
    let workspace = temp.0.join("workspace");
    fs::create_dir_all(&workspace).unwrap();
    fs::write(workspace.join("notes.txt"), "first\n").unwrap();
    let store = crate::store::Store::new(temp.0.join("native"),temp.0.join("electron")).unwrap();
    let checkpoint = crate::checkpoints::Turn::begin(&store,&workspace);
    fs::write(workspace.join("notes.txt"), "changed\n").unwrap();
    write(&temp.path("root"), &[row("root",None,"first"),event(1,"run.completed",json!({}))]);
    write(&temp.path("tip"), &[row("tip",Some(("root","follow-up")),"second")]);
    let make = || read(&temp).with_folder(workspace.to_str()).with_checkpoints(store.clone(),workspace.clone());
    let mut kept = make();
    let first = kept.poll().unwrap();
    assert_eq!(first,make().poll().unwrap());
    assert_eq!(first.turn_edits.get("root"),Some(&None));
    checkpoint.finish(&store,"root").unwrap();
    let after = kept.poll().unwrap();
    assert_eq!(after,make().poll().unwrap());
    assert_eq!(after.turn_edits["root"].as_ref().unwrap().iter().map(|f|f.path.as_str()).collect::<Vec<_>>(),["notes.txt"]);
}

#[test]
fn reused_projection_rechecks_running_status_and_the_minute_without_new_records() {
    let temp = Temp::new();
    write(&temp.path("root"), &[row("root",None,"first"),event(1,"run.completed",json!({}))]);
    write(&temp.path("tip"), &[row("tip",Some(("root","follow-up")),"second")]);
    set_modified(&temp.path("tip"), ACTIVE_WINDOW + Duration::from_secs(60));
    let mut kept = read(&temp);
    assert!(kept.poll().unwrap().running);
    // A live-owner assumption can vanish while the file is untouched.
    kept.assume_live = false;
    let after = kept.poll().unwrap();
    let cold = read(&temp).with_headless_replay(kept.replay_now,false).poll().unwrap();
    assert_eq!(after,cold);
    assert!(!after.running);
    assert!(after.interrupted);
    let later = "2026-01-01T00:04:00Z".parse().unwrap();
    kept.replay_now = Some(later);
    let revised = kept.poll().unwrap();
    let cold = read(&temp).with_headless_replay(Some(later),false).poll().unwrap();
    assert_eq!(revised,cold);
    assert_ne!(revised.started_label_minute,after.started_label_minute);
}

#[test]
fn reused_projection_changes_reader_when_the_same_id_moves_to_another_store() {
    let temp = Temp::new();
    let other = Temp::new();
    write(&temp.path("root"), &[row("root",None,"original"),event(1,"run.completed",json!({}))]);
    write(&temp.path("tip"), &[row("tip",Some(("root","follow-up")),"second")]);
    let make = || read(&temp).also_read(other.0.clone());
    let mut kept = make();
    kept.set_rescan(Duration::ZERO);
    assert_eq!(kept.poll().unwrap(),make().poll().unwrap());
    // The second store's duplicate takes precedence, the same mission id
    // is now backed by different bytes at a different path.
    write(&other.path("root"), &[row("root",None,"replacement"),event(1,"run.completed",json!({}))]);
    let after = kept.poll().unwrap();
    assert_eq!(after,make().poll().unwrap());
    assert!(after.items.iter().any(|item|matches!(item,Item::User(s) if s=="replacement")));
}

#[test]
fn reused_projection_reads_a_same_size_rewrite_before_the_tail_marker() {
    let temp = Temp::new();
    let root = |word| vec![row("root",None,word),delta(1,"Same ending","replace",true),event(2,"run.completed",json!({}))];
    write(&temp.path("root"), &root("Old prompt"));
    write(&temp.path("tip"), &[row("tip",Some(("root","follow-up")),"next")]);
    let original = fs::read(temp.path("root")).unwrap();
    let mut kept = read(&temp);
    kept.set_rescan(Duration::from_secs(3600));
    let first = equivalent(&temp,&mut kept);
    write(&temp.path("root"), &root("New prompt"));
    let revised = fs::read(temp.path("root")).unwrap();
    assert_eq!(original.len(),revised.len());
    assert_eq!(original[original.len()-64..],revised[revised.len()-64..]);
    set_modified(&temp.path("root"),Duration::from_secs(10));
    let next = equivalent(&temp,&mut kept);
    assert_ne!(next,first);
    assert!(next.items.iter().any(|item|matches!(item,Item::User(s) if s=="New prompt")));
}

// The worker's real receipt path retains the immutable drawing projection.
// Compare each reader answer to an independent freshly folded transcript,
// including a changed old receipt and a stitched continuation.
#[test]
fn job207_session_history_projection_follows_receipts_not_only_tip_identity() {
    use crate::steps_fold::thread_pieces;
    let temp = Temp::new();
    let plan = |status| json!({"itemId":"plan","plan":[{"content":"Review result","status":status}]});
    let tool = |n,id| event(n,"tool.started",json!({"itemId":id,"name":"read_file","arguments":{"path":"fixture.txt"}}));
    write(&temp.path("root"), &[row("root",None,"first"), tool(1,"one"), delta(2,"First answer","replace",true), event(3,"run.completed",json!({})), peer("wm_root")]);
    write(&temp.path("middle"), &[row("middle",Some(("root","follow-up")),"second"), event(1,"plan.updated",plan("in_progress")), delta(2,"Second answer","replace",true), event(3,"run.completed",json!({}))]);
    write(&temp.path("tip"), &[row("tip",Some(("middle","follow-up")),"third"), tool(1,"two"), delta(2,"Working","replace",false)]);
    let mut kept = read(&temp).with_history_projection();
    let verify = |kept: &mut Session| {
        let actual = equivalent(&temp, kept);
        let projection = kept.history_projection().expect("the real Session prepared its receipt");
        for running in [false,true] {
            assert_eq!(projection.view(running).pieces().cloned().collect::<Vec<_>>(), thread_pieces(&actual.items,running));
        }
        projection
    };
    let first = verify(&mut kept);
    assert!(std::sync::Arc::ptr_eq(&first,&verify(&mut kept)), "unchanged receipt reuses the index itself");
    append(&temp,"tip",delta(3," onward","append",false));
    let next = verify(&mut kept);
    assert!(!std::sync::Arc::ptr_eq(&first,&next));
    append(&temp,"root",event(4,"adapter.diagnostic",json!({"code":"codex.context_compacted","message":"Compacted","severity":"info"})));
    append(&temp,"root",peer("wm_late"));
    verify(&mut kept);
    append(&temp,"tip",event(4,"run.failed",json!({"kind":"authentication-failed","message":"Provider needs sign-in"})));
    verify(&mut kept);
    let mut handoff = row("switch",Some(("tip","route-switch")),"Carry on");
    handoff["metadata"]["runtime"] = json!("claude");
    handoff["metadata"]["startedBy"] = json!({"kind":"carry-on","from":"codex"});
    write(&temp.path("switch"), &[handoff,tool(1,"three"),event(2,"plan.updated",plan("completed")),delta(3,"New answer","replace",true),peer("wm_switch")]);
    verify(&mut kept);
    assert!(kept.last.as_ref().unwrap().items.iter().any(|item| matches!(item,Item::Handoff{..})));
    // A later completion changes the historical groups in the running and
    // settled projections even though the newest receipt is unchanged.
    append(&temp,"tip",event(5,"run.completed",json!({})));
    verify(&mut kept);
}
