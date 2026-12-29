//! A room over a real store: how a member's turn ended is read from its ledger, and an end that comes before the room
//! has written down whose turn it was still counts.
use super::*;

struct Temp(std::path::PathBuf, Store);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp() -> Temp {
    let dir = std::env::temp_dir().join(format!("locust-rooms-end-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    std::fs::create_dir_all(dir.join("root")).unwrap();
    std::fs::create_dir_all(dir.join("electron")).unwrap();
    let store = Store::new(dir.join("root"), dir.join("electron")).unwrap();
    Temp(dir, store)
}

fn ledger(store: &Store, id: &str, said: &str, end: Option<&str>) {
    let mut lines = vec![json!({"type": "message.delta", "payload": {"itemId": "a", "text": said, "final": true}}).to_string()];
    lines.extend(end.map(|kind| json!({"type": kind, "payload": {}}).to_string()));
    let dir = store.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{id}.jsonl")), lines.join("\n")).unwrap();
}

fn ids(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

/// Every phase the room asks about is one its readers know (Electron's room-tasks.ts:197, index.ts roomHistoryOf).
#[test]
fn a_finished_turn_is_read_as_finished_not_as_still_running() {
    let t = temp();
    for (end, phase) in [("run.completed", "completed"), ("run.failed", "failed"), ("run.cancelled", "cancelled")] {
        ledger(&t.1, "m_one", "Done.", Some(end));
        assert_eq!(mission_record(&t.1, "m_one").unwrap().phase, phase);
    }
    ledger(&t.1, "m_one", "Half", None);
    assert_eq!(mission_record(&t.1, "m_one").unwrap().phase, "running");
}

/// The next member is briefed with what the others already answered, and with nothing from a turn still going.
#[test]
fn a_member_is_told_the_answers_that_are_finished() {
    let t = temp();
    let room = room_store::create(&t.1, "Release", &ids(&["tm_wren", "tm_booty"])).unwrap();
    let started = |_: &Store, _: &PublicRoom, who: &str, _: &RoomPost| {
        (StartMemberOutcome::Started { mission_id: format!("m_{who}") }, who.to_owned())
    };
    post_and_start(&t.1, &room.room_id, "Is it ready?", None, started).unwrap();
    ledger(&t.1, "m_tm_wren", "The notes are ready.", Some("run.completed"));
    ledger(&t.1, "m_tm_booty", "I am still", None);
    let room = room_store::get(&t.1, &room.room_id).unwrap().unwrap();
    let history = room_history_of(&t.1, &room, "a later post", &[]);
    let answers: Vec<_> = history.posts[0].answers.iter().map(|a| (a.teammate_id.as_str(), a.text.as_str())).collect();
    assert_eq!(answers, [("tm_wren", "The notes are ready.")]);
}

/// The turn ends before the room knows it is that member's: its task block is applied once the start is written down.
#[test]
fn a_turn_that_ends_inside_its_start_still_moves_the_rooms_task() {
    let t = temp();
    let room = room_store::create(&t.1, "Release", &ids(&["tm_wren"])).unwrap();
    room_store::update_task(&t.1, RoomTaskRequest::Add { room_id: room.room_id.clone(), text: "Release notes".into(), owner_id: None }).unwrap();
    let owner = |store: &Store| room_store::get(store, &room.room_id).unwrap().unwrap().tasks[0].owner_id.clone();
    let outcome = post_and_start(&t.1, &room.room_id, "Anything to pick up?", None, |store, _, who, _| {
        ledger(store, "m_quick", "Mine.\n<locust-task>\nclaim :: Release notes\n</locust-task>", Some("run.completed"));
        on_run_ended(store, "m_quick");
        assert_eq!(owner(store), None, "the room cannot know yet whose turn this was");
        (StartMemberOutcome::Started { mission_id: "m_quick".into() }, who.to_owned())
    }).unwrap();
    assert_eq!(outcome.post.missions.get("tm_wren").map(String::as_str), Some("m_quick"));
    assert_eq!(owner(&t.1).as_deref(), Some("tm_wren"));
}

/// A turn the person stopped, or one that failed, is not told as an answer: Electron tells only a run that completed
/// (index.ts finishedAnswerOf, `tracker.completed`). A stopped run can still hold a finished message from before the stop.
#[test]
fn a_turn_that_was_stopped_or_failed_is_not_told_as_an_answer() {
    let t = temp();
    let room = room_store::create(&t.1, "Release", &ids(&["tm_wren", "tm_booty", "tm_gem"])).unwrap();
    let started = |_: &Store, _: &PublicRoom, who: &str, _: &RoomPost| {
        (StartMemberOutcome::Started { mission_id: format!("m_{who}") }, who.to_owned())
    };
    post_and_start(&t.1, &room.room_id, "Is it ready?", None, started).unwrap();
    ledger(&t.1, "m_tm_wren", "The notes are ready.", Some("run.completed"));
    ledger(&t.1, "m_tm_booty", "Let me look at the files first.", Some("run.cancelled"));
    ledger(&t.1, "m_tm_gem", "Reading the changelog.", Some("run.failed"));
    let room = room_store::get(&t.1, &room.room_id).unwrap().unwrap();
    let history = room_history_of(&t.1, &room, "a later post", &[]);
    let answers: Vec<_> = history.posts[0].answers.iter().map(|a| (a.teammate_id.as_str(), a.text.as_str())).collect();
    assert_eq!(answers, [("tm_wren", "The notes are ready.")]);
}

fn unreadable_team(store: &Store) {
    std::fs::write(store.teammates_json_path().unwrap(), "{\"schemaVersion\": 1, \"teammates\": [").unwrap();
}

/// A team file that cannot be read posts nothing, as Electron's post handler says (index.ts ROOM_POST_CHANNEL).
/// It used to post, and record every member as "No longer on the roster." for good.
#[test]
fn a_post_is_refused_when_the_team_cannot_be_read() {
    let t = temp();
    let room = room_store::create(&t.1, "Release", &ids(&["tm_wren"])).unwrap();
    unreadable_team(&t.1);
    let said = post_to_room(&t.1, &room.room_id, "Is it ready?", None).map(|outcome| outcome.post);
    assert_eq!(said.err().as_deref(), Some("The teammate roster could not be read, so nothing was posted."));
    assert!(room_store::get(&t.1, &room.room_id).unwrap().unwrap().posts.is_empty());
}

/// A member waiting for a slot stays waiting while the team file cannot be read: asked again later, never refused
/// for good (index.ts roomTasks startQueued returns 'busy').
#[test]
fn a_waiting_member_keeps_waiting_while_the_team_cannot_be_read() {
    let t = temp();
    let room = room_store::create(&t.1, "Release", &ids(&["tm_wren"])).unwrap();
    let no_slot = |_: &Store, _: &PublicRoom, who: &str, _: &RoomPost| (StartMemberOutcome::NoSlot, who.to_owned());
    let posted = post_and_start(&t.1, &room.room_id, "Is it ready?", None, no_slot).unwrap();
    assert_eq!(posted.post.queued, ids(&["tm_wren"]));
    unreadable_team(&t.1);
    on_slot_released(&t.1);
    let post = room_store::get(&t.1, &room.room_id).unwrap().unwrap().posts.remove(0);
    assert_eq!(post.queued, ids(&["tm_wren"]));
    assert!(post.refused.is_empty(), "{:?}", post.refused);
}

/// The persisted room queue survives the old owner. The first engine startup
/// is the only wake: no unrelated mission has to finish to release its wait.
/// Electron room-tasks.ts:75-111 and index.ts:4636-4673 use the same slot drain.
#[test]
fn the_restarted_owner_wakes_only_members_that_did_not_already_start() {
    use crate::engine_api::{EngineApi, InProcess};
    use crate::ledger_write::LedgerWriter;
    use std::time::{Duration, Instant};
    const CHILD: &str = "LOCUST_TEST_ROOM_RESTART_OWNER";
    const NAME: &str = "rooms::rooms_run_end_tests::the_restarted_owner_wakes_only_members_that_did_not_already_start";
    if let Some(root) = std::env::var_os(CHILD) {
        let root = std::path::PathBuf::from(root);
        let store = Store::new(root.join("root"), root.join("electron")).unwrap();
        let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("scripts/fixtures/m1-app-server.py");
        let _hooks = native::hooks::install(store.clone(), Some(("python3".into(), vec![fixture.to_string_lossy().into_owned(), "success".into()])));
        native::set_open_folder(&store, &root.join("work")).unwrap();
        // The production owner scheduler must reserve its gate before it can
        // dispatch a run end. Hold the worker itself, not an arbitrary sleep,
        // and deliver a peerless wake during that interval.
        #[cfg(unix)]
        {
            let failed = crate::engine_process::start_owner_worker(store.root(), std::sync::Arc::new(InProcess), |_| {
                Err(std::io::Error::other("synthetic worker refused"))
            });
            assert!(failed.is_err());
            let before = room_store::list(&store).unwrap();
            assert!(startup_receipt(&store, &before[0], &before[0].posts[0], "tm_wren").is_none(),
                "the reservation was released when the worker could not start");
            let (go, held) = std::sync::mpsc::channel();
            let worker = crate::engine_process::start_owner_worker(store.root(), std::sync::Arc::new(InProcess), |work| {
                std::thread::Builder::new().spawn(move || {
                    held.recv_timeout(Duration::from_secs(30)).unwrap();
                    work();
                })
            }).unwrap();
            on_slot_released(&store);
            assert_eq!(room_store::list(&store).unwrap(), before,
                "an end before the owner worker is scheduled is not permission to replay a queued start");
            go.send(()).unwrap();
            worker.join().unwrap();
        }
        #[cfg(not(unix))]
        InProcess.chat_startup();
        let rooms = room_store::list(&store).unwrap();
        let posts = &rooms[0].posts;
        assert!(posts[0].queued.is_empty(), "the new engine left a waiting member asleep: {:?}", posts[0]);
        let new = posts[0].missions.get("tm_wren").expect("the member with no receipt now ran");
        assert_eq!(posts[0].missions.get("tm_booty").map(String::as_str), Some("m_admitted"), "recover an already admitted member, never start it again");
        assert_eq!(posts[0].missions.get("tm_saved").map(String::as_str), Some("m_saved"), "do not touch recorded members");
        assert!(posts[1].queued.is_empty() && posts[1].refused.contains_key("tm_unclear"), "an ambiguous admitted start is not put back into the queue");
        assert!(posts[1].missions.is_empty());
        assert_eq!(std::fs::read_dir(store.ledger_dir().unwrap()).unwrap().filter_map(Result::ok).filter(|entry| entry.path().extension().is_some_and(|ext| ext == "jsonl")).count(), 5,
            "exactly one new conversation was admitted");
        let first_record = std::fs::read_to_string(store.ledger_dir().unwrap().join(format!("{new}.jsonl"))).unwrap();
        let header: Value = serde_json::from_str(first_record.lines().next().unwrap()).unwrap();
        assert_eq!(header["metadata"]["roomMemberId"], "tm_wren", "admission records the member before the separate owner receipt");
        let end = Instant::now() + crate::load_waits::UNDER_LOAD;
        while native::owns(new) {
            assert!(Instant::now() < end, "the fake room turn did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        InProcess.chat_startup();
        assert_eq!(std::fs::read_dir(store.ledger_dir().unwrap()).unwrap().filter_map(Result::ok).filter(|entry| entry.path().extension().is_some_and(|ext| ext == "jsonl")).count(), 5,
            "repeating startup is not another wake or admission");
        // Recreate the still-queued row a failed startup receipt write would
        // leave. The owner's remembered evidence repairs it on the next wake
        // without consulting history again, even if history is now unreadable.
        let mut old: Value = serde_json::from_slice(&std::fs::read(store.root().join("rooms.json")).unwrap()).unwrap();
        let old_post = &mut old["rooms"][0]["posts"][0];
        old_post["missions"].as_object_mut().unwrap().remove("tm_booty");
        old_post["queued"] = json!(["tm_booty"]);
        store.save_json("rooms.json", &old).unwrap();
        std::fs::write(store.ledger_dir().unwrap().join("m_unrelated.jsonl"), b"unreadable").unwrap();
        // The turn that just ended wakes the queue as well: whichever of the two takes the member, she is waited for.
        let settled = |post: &str| {
            let end = Instant::now() + crate::load_waits::UNDER_LOAD;
            loop {
                let room = room_store::get(&store, &rooms[0].room_id).unwrap().unwrap();
                let now = room.posts.iter().find(|p| p.post_id == post).unwrap();
                if now.queued.is_empty() && now.starting.is_empty() { return room; }
                assert!(Instant::now() < end, "nobody took the waiting member: {now:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        on_slot_released(&store);
        let repaired = settled(&posts[0].post_id);
        assert_eq!(repaired.posts[0].missions.get("tm_booty").map(String::as_str), Some("m_admitted"));
        assert!(repaired.posts[0].queued.is_empty());
        // An ordinary subsequent wake has no reason to examine historical
        // ledger headers. An unreadable unrelated header must not prevent it.
        let later = room_store::add_post(&store, &rooms[0].room_id, NewPostInput {
            text: "Check one more fixture.".into(), missions: BTreeMap::new(),
            queued: ids(&["tm_wren"]), refused: BTreeMap::new(), to: ids(&["tm_wren"])
        }).unwrap();
        on_slot_released(&store);
        let after = settled(&later.post_id);
        let later = after.posts.iter().find(|post| post.post_id == later.post_id).unwrap();
        assert!(later.missions.contains_key("tm_wren"), "an ordinary wake must not rescan unrelated history: {later:?}");
        assert!(later.refused.is_empty());
        InProcess.chat_shutdown();
        return;
    }

    let t = temp();
    let work = t.0.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let members = ["tm_wren", "tm_booty", "tm_saved", "tm_unclear"];
    t.1.save_json("teammates.json", &json!({
        "schemaVersion":1,
        "teammates":members.iter().enumerate().map(|(i, id)| json!({
            "teammateId":id,"name":(["Wren","Booty","Saved","Unclear"][i]),"role":"Code & Migrations","hue":"lime",
            "createdAt":"2026-01-01T00:00:00Z","folder":work.to_string_lossy(),"route":{"runtime":"codex","model":"synthetic-model","mode":"ask"}
        })).collect::<Vec<_>>(),
        "missionOwners":{},"settings":{}
    })).unwrap();
    let room = room_store::create(&t.1, "Release", &ids(&members)).unwrap();
    let first = room_store::add_post(&t.1, &room.room_id, NewPostInput {
        text: "Check the fixture.".into(), missions: BTreeMap::from([("tm_saved".into(), "m_saved".into())]),
        queued: ids(&["tm_wren", "tm_booty"]), refused: BTreeMap::new(), to: Vec::new()
    }).unwrap();
    let second = room_store::add_post(&t.1, &room.room_id, NewPostInput {
        text: "Check another fixture.".into(), missions: BTreeMap::new(),
        queued: ids(&["tm_unclear"]), refused: BTreeMap::new(), to: ids(&["tm_unclear"])
    }).unwrap();
    for (id, post) in [("m_admitted",&first), ("m_saved",&first), ("m_unclear",&second)] {
        let mut writer = LedgerWriter::create_runtime_with(&t.1, id, &post.text, "synthetic-model", "codex", "codex", &[], None,
            &json!({"startedBy":{"kind":"room","roomId":room.room_id,"postId":post.post_id}})).unwrap();
        writer.append("run.started", json!({}), None).unwrap();
        writer.append("run.completed", json!({}), None).unwrap();
    }
    crate::people::record_owner(&t.1, "m_admitted", "tm_booty").unwrap();
    crate::people::record_owner(&t.1, "m_saved", "tm_saved").unwrap();
    // A damaged conversation from long before these posts says nothing about them, and refuses nobody.
    let damaged = std::fs::File::create(t.1.ledger_dir().unwrap().join("m_damaged.jsonl")).unwrap();
    damaged.set_modified(std::time::SystemTime::now() - Duration::from_secs(3600)).unwrap();
    drop(damaged);
    // Nor is an old file time proof that a post did not start a conversation: the clock may have gone back, or a
    // backup put the file there. m_admitted is still found, and tm_booty is not started twice.
    std::fs::File::options().append(true).open(t.1.ledger_dir().unwrap().join("m_admitted.jsonl")).unwrap()
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(3600)).unwrap();
    // m_unclear ended between recording its ledger and keeping its owner;
    // a new owner has no evidence that it would be safe to start it again.
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", NAME, "--nocapture"]).env(CHILD, &t.0).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            // A child whose fixture name no longer matches can report success with zero tests.
            assert!(status.success(), "the restarted engine did not recover the waiting members");
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the restarted engine did not finish");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let room = room_store::get(&t.1, &room.room_id).unwrap().unwrap();
    assert!(room.posts[0].missions.contains_key("tm_wren"), "the child actually executed the startup");
}

// A made-up exact first record, with the same origin fields written by
// native.rs before a real room turn's runtime starts.
fn marked_ledger(store:&Store,id:&str,room:&str,post:&str,member:Option<&str>) {
    let mut metadata=json!({"missionId":id,"startedBy":{"kind":"room","roomId":room,"postId":post}});
    if let Some(member)=member{metadata["roomMemberId"]=json!(member);}
    let dir=store.ledger_dir().unwrap();std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{id}.jsonl")),format!("{}\n",json!({"recordType":"mission.created","metadata":metadata}))).unwrap();
}

#[test]
fn job222_post_and_start_keeps_a_lost_answer_out_of_the_drain_and_restart(){
    let t=temp();let room=room_store::create(&t.1,"Room",&ids(&["tm_wren"])).unwrap();
    let posted=post_and_start(&t.1,&room.room_id,"Question",None,|store,room,who,post|{
        let kept=room_store::get(store,&room.room_id).unwrap().unwrap().posts.remove(0);
        assert_eq!(kept.starting,[who]);assert!(kept.queued.is_empty());
        assert_eq!(kept.post_id,post.post_id);
        (classify_send_error("Locust's engine did not answer: fixture"),who.into())
    }).unwrap();
    assert_eq!(posted.post.starting,["tm_wren"]);assert!(posted.post.queued.is_empty());
    assert!(posted.post.refused.is_empty());
    on_slot_released(&t.1);resume_after_restart(&t.1);on_slot_released(&t.1);
    let kept=room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.remove(0);
    assert_eq!(kept.starting,["tm_wren"]);assert!(kept.missions.is_empty());
    // Legacy roster ownership is not enough for a marked member.
    marked_ledger(&t.1,"m_old",&room.room_id,&kept.post_id,None);
    job222_roster(&t.1);
    crate::people::assign_mission(&t.1,"tm_wren","m_old").unwrap();
    assert_eq!(crate::people::mission_owners(&t.1).unwrap().get("m_old").map(String::as_str),Some("tm_wren"));
    // Make sure the old-style receipt is actually a usable roster fallback
    // on this exact room/post: only the marked-member guard can reject it.
    let snapshot=room_store::list(&t.1).unwrap();
    let receipts=room_receipts(&t.1,&snapshot).unwrap();
    assert_eq!(receipts[&(room.room_id.clone(),kept.post_id.clone())],
        vec![("m_old".into(),Some("tm_wren".into()),false)]);
    on_run_ended(&t.1,"m_old");
    assert_eq!(room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts[0].starting,["tm_wren"]);
    // Wrong post/room and wrong member are not receipts for this reservation.
    marked_ledger(&t.1,"m_wrong_member",&room.room_id,&kept.post_id,Some("tm_booty"));
    marked_ledger(&t.1,"m_wrong_room","room_other",&kept.post_id,Some("tm_wren"));
    on_run_ended(&t.1,"m_wrong_member");
    on_run_ended(&t.1,"m_wrong_room");
    assert_eq!(room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts[0].starting,["tm_wren"]);
    marked_ledger(&t.1,"m_exact",&room.room_id,&kept.post_id,Some("tm_wren"));
    // The late receipt now belongs to the actual end event; a peerless
    // slot release cannot identify a new ledger it has never heard of.
    on_run_ended(&t.1,"m_exact");
    let known=room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.remove(0);
    assert!(known.starting.is_empty());assert!(known.queued.is_empty());
    assert_eq!(known.missions["tm_wren"],"m_exact");
}

#[test]
fn job256_f1005_a_late_exact_end_does_not_scan_or_depend_on_other_ledgers() {
    let t=temp();let room=room_store::create(&t.1,"Room",&ids(&["tm_wren"])).unwrap();
    let posted=post_and_start(&t.1,&room.room_id,"Question",None,|_,_,who,_| {
        (StartMemberOutcome::Unknown,who.into())
    }).unwrap();
    assert_eq!(posted.post.starting,["tm_wren"]);
    marked_ledger(&t.1,"m_exact",&room.room_id,&posted.post.post_id,Some("tm_wren"));
    // A peerless slot release, even a repeated one, cannot discover a new
    // unconfirmed ledger. It only wakes waiting members and known receipts.
    on_slot_released(&t.1);
    on_slot_released(&t.1);
    assert_eq!(room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts[0].starting,["tm_wren"]);
    // The unrelated file was created today; the startup scan would refuse
    // it. It cannot keep a later exact owner/end receipt from landing.
    let dir=t.1.ledger_dir().unwrap();
    std::fs::write(dir.join("m_unrelated.jsonl"),b"unreadable").unwrap();
    on_run_ended(&t.1,"m_exact");
    let known=room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.remove(0);
    assert!(known.starting.is_empty());
    assert_eq!(known.missions["tm_wren"],"m_exact");
    on_run_ended(&t.1,"m_exact");
    assert_eq!(room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts[0],known);
}

#[test]
fn job256_f1005_a_held_exact_end_survives_an_unreadable_room_receipt() {
    let t=temp();let room=room_store::create(&t.1,"Room",&ids(&["tm_wren"])).unwrap();
    let posted=post_and_start(&t.1,&room.room_id,"Question",None,|_,_,who,_| {
        (StartMemberOutcome::Unknown,who.into())
    }).unwrap();
    let path=t.1.rooms_json_path().unwrap();
    let kept=std::fs::read(&path).unwrap();
    marked_ledger(&t.1,"m_exact",&room.room_id,&posted.post.post_id,Some("tm_wren"));
    let dir=t.1.ledger_dir().unwrap();
    // An end's filename alone cannot establish its ledger's mission ID.
    std::fs::rename(dir.join("m_exact.jsonl"),dir.join("m_wrong_id.jsonl")).unwrap();
    on_run_ended(&t.1,"m_wrong_id");
    assert_eq!(room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts[0].starting,["tm_wren"]);
    std::fs::rename(dir.join("m_wrong_id.jsonl"),dir.join("m_exact.jsonl")).unwrap();
    std::fs::write(&path,b"unreadable room receipt").unwrap();
    on_run_ended(&t.1,"m_exact");
    std::fs::write(&path,kept).unwrap();
    std::fs::write(dir.join("m_unrelated.jsonl"),b"unreadable unrelated receipt").unwrap();
    on_slot_released(&t.1);
    let known=room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.remove(0);
    assert!(known.starting.is_empty());
    assert_eq!(known.missions["tm_wren"],"m_exact");
}

#[test]
fn job256_f1005_a_receipt_arriving_during_a_room_read_is_not_retired() {
    let t=temp();let room=room_store::create(&t.1,"Room",&ids(&["tm_wren"])).unwrap();
    let room_id=room.room_id.clone();
    F1005_AFTER_ROOM_READ.with(|hook| {
        *hook.borrow_mut()=Some(Box::new(move |store| {
            let post=room_store::add_post(store,&room_id,NewPostInput {
                text:"Question".into(),missions:BTreeMap::new(),queued:ids(&["tm_wren"]),refused:BTreeMap::new(),to:Vec::new()
            }).unwrap();
            assert!(room_store::reserve_starting(store,&room_id,&post.post_id,"tm_wren").unwrap());
            marked_ledger(store,"m_late",&room_id,&post.post_id,Some("tm_wren"));
            remember_exact(store,&room_id,&post.post_id,"tm_wren","m_late",false);
        }));
    });
    on_slot_released(&t.1);
    assert_eq!(room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts[0].starting,["tm_wren"]);
    on_slot_released(&t.1);
    let known=room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.remove(0);
    assert!(known.starting.is_empty());
    assert_eq!(known.missions["tm_wren"],"m_late");
}

#[test]
fn job222_post_receipt_write_failure_never_starts_the_marked_member_again(){
    let t=temp();let room=room_store::create(&t.1,"Room",&ids(&["tm_wren"])).unwrap();
    let path=t.1.rooms_json_path().unwrap();
    let bytes=std::cell::RefCell::new(Vec::new());
    let answer=post_and_start(&t.1,&room.room_id,"Ask once",None,|store,room,who,post|{
        marked_ledger(store,"m_exact",&room.room_id,&post.post_id,Some(who));
        // Fail exactly the post-start save: keep the already-reserved
        // on-disk bytes so a later reader sees what survived.
        *bytes.borrow_mut()=std::fs::read(&path).unwrap();
        std::fs::write(&path,b"damaged before receipt write").unwrap();
        (StartMemberOutcome::Started{mission_id:"m_exact".into()},who.into())
    });
    assert!(answer.is_err());
    std::fs::write(&path,bytes.into_inner()).unwrap();
    let held=room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.remove(0);
    assert_eq!(held.starting,["tm_wren"]);assert!(held.queued.is_empty());
    // The real drain reconciles the exact header rather than asking again.
    on_slot_released(&t.1);
    let ready=room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.remove(0);
    assert_eq!(ready.missions["tm_wren"],"m_exact");
    assert!(ready.starting.is_empty());
}

#[test]
fn job222_restart_recovers_only_an_unambiguous_exact_marked_receipt(){
    let t=temp();let room=room_store::create(&t.1,"Room",&ids(&["tm_wren","tm_booty","tm_unclear"])).unwrap();
    let post=room_store::add_post(&t.1,&room.room_id,NewPostInput{
        text:"One question".into(),missions:BTreeMap::new(),queued:ids(&["tm_wren","tm_booty","tm_unclear"]),
        refused:BTreeMap::new(),to:Vec::new()
    }).unwrap();
    for member in ["tm_wren","tm_booty","tm_unclear"]{
        assert!(room_store::reserve_starting(&t.1,&room.room_id,&post.post_id,member).unwrap());
    }
    marked_ledger(&t.1,"m_exact",&room.room_id,&post.post_id,Some("tm_wren"));
    marked_ledger(&t.1,"m_ambiguous_1",&room.room_id,&post.post_id,Some("tm_booty"));
    marked_ledger(&t.1,"m_ambiguous_2",&room.room_id,&post.post_id,Some("tm_booty"));
    resume_after_restart(&t.1);
    let held=room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.remove(0);
    assert_eq!(held.missions,BTreeMap::from([("tm_wren".into(),"m_exact".into())]));
    assert_eq!(held.starting,["tm_booty","tm_unclear"]);
    assert!(held.queued.is_empty());assert!(held.refused.is_empty());
    on_slot_released(&t.1);
    assert_eq!(room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts[0],held);
    on_run_ended(&t.1,"m_ambiguous_1");
    assert_eq!(room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts[0],held,
        "a later single end cannot choose from two exact startup receipts");
}

pub(crate) struct Job222RoomEngine {
    pub(crate) store:Store,
    pub(crate) calls:std::sync::Mutex<Vec<String>>,
}
impl EngineApi for Job222RoomEngine {
    fn send(&self,job:SendJob,origin:Origin)->Result<crate::engine::Started,String>{
        let origin=origin.started_by.unwrap();
        let room=origin["roomId"].as_str().unwrap();let post=origin["postId"].as_str().unwrap();
        let who=job.teammate.id;
        let held=room_store::get(&self.store,room).unwrap().unwrap().posts.into_iter().find(|row|row.post_id==post).unwrap();
        assert!(held.starting.contains(&who),"the actual drain reserved before admission");
        assert!(!held.queued.contains(&who));
        self.calls.lock().unwrap().push(who.clone());
        match who.as_str(){
            "tm_wren"=>Ok(crate::engine::Started{conversation_id:"m_wren".into(),mode:"ask".into(),turn:Some("m_wren".into())}),
            "tm_booty"=>Err("Fixture refused this member.".into()),
            _=>Err("Locust's engine did not answer: fixture".into()),
        }
    }
    fn room_post(&self,store:&Store,room:&str,text:&str,to:Option<&[String]>,workspace:Option<&std::path::Path>)->Result<RoomPostOutcome,String>{post_to_room_with(self,store,room,text,to,workspace)}
    fn stop(&self,_:&str)->Result<String,String>{panic!("not a Stop")}
    fn owns(&self,_:&str)->bool{false}
    fn running(&self)->Vec<String>{vec![]}
    fn waiting(&self)->Vec<crate::approval::Request>{vec![]}
    fn decide(&self,_:&str,_:crate::approval::Decision,_:Option<String>)->Result<(),String>{panic!("not Decide")}
    fn answer(&self,_:&str,_:Vec<(String,Vec<String>)>)->Result<(),String>{panic!("not Answer")}
    fn save_rule_and_decide(&self,_:&crate::approval::Request,_:crate::approval_rules::RuleEffect)->Result<(),String>{panic!("not a rule")}
    fn carry(&self,_:&str,_:&str,_:Option<&str>)->Result<(String,Option<String>,String),String>{panic!("not carry")}
    fn shut_down(&self){}
    fn wait_for_shutdown(&self){}
    fn room_notices(&self)->Vec<crate::room_tasks::RoomNotice>{vec![]}
}
pub(crate) fn job222_roster(store:&Store){
    let rows=["tm_wren","tm_booty","tm_unclear"].into_iter().map(|id|json!({
        "teammateId":id,"name":id,"hue":"lime","role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z",
        "route":{"runtime":"codex","model":"account-default","mode":"ask"}
    })).collect::<Vec<_>>();
    store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":rows,"missionOwners":{},"settings":{}})).unwrap();
}
#[test]
fn job222_actual_drain_reserves_before_engine_and_never_retries_lost_member(){
    let t=temp();job222_roster(&t.1);
    let room=room_store::create(&t.1,"Room",&ids(&["tm_unclear"])).unwrap();
    let post=room_store::add_post(&t.1,&room.room_id,NewPostInput{
        text:"One question".into(),missions:BTreeMap::new(),queued:ids(&["tm_unclear"]),refused:BTreeMap::new(),to:Vec::new()
    }).unwrap();
    let engine=Job222RoomEngine{store:t.1.clone(),calls:Default::default()};
    let host=NativeRoomHost{store:&t.1,engine:&engine};
    room_tasks::on_slot_released(&host);room_tasks::on_slot_released(&host);
    assert_eq!(&*engine.calls.lock().unwrap(),&["tm_unclear"]);
    let held=room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.remove(0);
    assert_eq!(held.starting,["tm_unclear"]);assert!(held.queued.is_empty());
    marked_ledger(&t.1,"m_exact",&room.room_id,&post.post_id,Some("tm_unclear"));
    resume_after_restart(&t.1);
    let ready=room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.remove(0);
    assert_eq!(ready.missions["tm_unclear"],"m_exact");assert!(ready.starting.is_empty());
}
#[test]
fn job222_desk_room_post_keeps_the_real_owner_and_exact_refusals(){
    use crate::desk_host::DeskValue;
    let t=temp();job222_roster(&t.1);
    let room=room_store::create(&t.1,"Room",&ids(&["tm_wren","tm_booty","tm_unclear"])).unwrap();
    let engine=Job222RoomEngine{store:t.1.clone(),calls:Default::default()};
    let args=|to:Value|[DeskValue::Json(json!({"roomId":room.room_id,"text":"One question","to":to}))];
    let (blocked,refresh)=desk_post(&t.1,None,&engine,&args(Value::Null));
    assert!(!refresh);let DeskValue::Json(blocked)=blocked.unwrap() else{panic!("not a refusal")};assert_eq!(blocked["ok"],false);
    let (blocked,refresh)=desk_post(&t.1,Some(&t.0),&engine,&args(json!([17])));
    assert!(!refresh);let DeskValue::Json(blocked)=blocked.unwrap() else{panic!("not a refusal")};assert_eq!(blocked["ok"],false);
    assert!(engine.calls.lock().unwrap().is_empty());
    // An admitted browser press proves the owner still has the exact
    // host-chosen folder, not a fallback when its own receipt is absent.
    let (blocked,refresh)=desk_post(&t.1,Some(&t.0),&engine,&args(Value::Null));
    assert!(!refresh);let DeskValue::Json(blocked)=blocked.unwrap() else{panic!("not a refusal")};assert_eq!(blocked["ok"],false);
    let other=t.0.join("other");std::fs::create_dir(&other).unwrap();
    crate::native::set_open_folder(&t.1,&other).unwrap();
    let (blocked,refresh)=desk_post(&t.1,Some(&t.0),&engine,&args(Value::Null));
    assert!(!refresh);let DeskValue::Json(blocked)=blocked.unwrap() else{panic!("not a refusal")};assert_eq!(blocked["ok"],false);
    std::fs::write(t.1.root().join("workspace.json"),b"broken").unwrap();
    let (blocked,refresh)=desk_post(&t.1,Some(&t.0),&engine,&args(Value::Null));
    assert!(!refresh);let DeskValue::Json(blocked)=blocked.unwrap() else{panic!("not a refusal")};assert_eq!(blocked["ok"],false);
    assert!(engine.calls.lock().unwrap().is_empty());
    assert!(room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.is_empty());
    crate::native::set_open_folder(&t.1,&t.0).unwrap();
    // The recipient's refusal must hold even when the chosen project has
    // already been proved. A failed workspace check cannot hide this guard.
    let (blocked,refresh)=desk_post(&t.1,Some(&t.0),&engine,&args(json!([17])));
    assert!(!refresh);let DeskValue::Json(blocked)=blocked.unwrap() else{panic!("not a refusal")};assert_eq!(blocked["ok"],false);
    assert!(engine.calls.lock().unwrap().is_empty());
    assert!(room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.is_empty());
    crate::org_policy::use_policy_on_this_thread(Some(crate::org_policy::PolicyState{
        path:"fixture-policy".into(),present:true,policy:Default::default(),error:Some("Fixture policy could not be read.".into())
    }));
    let (blocked,refresh)=desk_post(&t.1,Some(&t.0),&engine,&args(Value::Null));
    crate::org_policy::use_policy_on_this_thread(None);
    assert!(!refresh);let DeskValue::Json(blocked)=blocked.unwrap() else{panic!("not a refusal")};
    assert_eq!(blocked["error"]["message"],"Fixture policy could not be read.");
    assert!(engine.calls.lock().unwrap().is_empty());
    assert!(room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.is_empty());
    let (answer,refresh)=desk_post(&t.1,Some(&t.0),&engine,&args(Value::Null));
    assert!(refresh);let DeskValue::Json(answer)=answer.unwrap() else{panic!("not the post")};
    assert_eq!(answer["ok"],true);
    assert_eq!(answer["data"]["refused"],json!([{"teammateId":"tm_booty","name":"tm_booty","message":"Fixture refused this member."}]));
    assert_eq!(answer["data"]["post"]["missions"]["tm_wren"],"m_wren");
    assert_eq!(&*engine.calls.lock().unwrap(),&["tm_wren","tm_booty","tm_unclear"]);
    let kept=room_store::get(&t.1,&room.room_id).unwrap().unwrap().posts.remove(0);
    assert_eq!(kept.starting,["tm_unclear"]);assert!(kept.queued.is_empty());
}

/// Electron index.ts:7766–7774,7789–7810 recovers the event stream before
/// extracting the last final words from a completed mission. The ordinary
/// on-disk Native writer uses mission.created/mission.event envelopes, unlike
/// the bare-event fixtures above. Both formats must yield the same brief.
#[test]
fn job241_room_remembers_finished_wrapped_mission_events(){
    let t=temp();
    let room=room_store::create(&t.1,"Sample",&ids(&["tm_wren","tm_sage","tm_judge"])).unwrap();
    let started=|_:&Store,_:&PublicRoom,who:&str,_:&RoomPost|
        (StartMemberOutcome::Started{mission_id:format!("m_{who}")},who.to_owned());
    post_and_start(&t.1,&room.room_id,"Read the sample",None,started).unwrap();
    let dir=t.1.ledger_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    for (id,words,end) in [("m_tm_wren","An answer","run.completed"),("m_tm_sage","Unfinished","run.cancelled"),("m_tm_judge","Other answer","run.completed")]{
        let mut rows=vec![json!({"schemaVersion":27,"recordType":"mission.created","metadata":{"missionId":id,"prompt":"Read the sample","runtime":"codex"}})];
        for (seq,kind,payload) in [(1,"message.delta",json!({"itemId":"reply","text":words,"operation":"replace","final":true})),(2,end,json!({}))]{
            rows.push(json!({"schemaVersion":27,"recordType":"mission.event","event":{"missionId":id,"sequence":seq,"type":kind,"payload":payload}}));
        }
        // A non-event envelope with event-looking data is not a receipt.
        rows.push(json!({"recordType":"mission.note","event":{"type":"run.completed","payload":{}}}));
        let text=rows.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")+"\n";
        std::fs::write(dir.join(format!("{id}.jsonl")),text).unwrap();
    }
    let held=room_store::get(&t.1,&room.room_id).unwrap().unwrap();
    let history=room_history_of(&t.1,&held,"later",&[]);
    let answers=history.posts[0].answers.iter().map(|a|(a.teammate_id.as_str(),a.text.as_str())).collect::<Vec<_>>();
    assert_eq!(answers,[("tm_judge","Other answer"),("tm_wren","An answer")]);
    assert_eq!(mission_record(&t.1,"m_tm_sage").unwrap().phase,"cancelled");
}

// Electron index.ts:7798–7835 selects only the recent four posts
// before reading finished answers. Exercise the same history reader
// used by start_member, with ordinary room posts and made-up records.
#[test]
fn job254_f1003_room_history_reads_only_the_four_posts_the_brief_can_tell() {
    let t = temp();
    let room = room_store::create(&t.1, "Release", &ids(&["tm_wren"])).unwrap();
    for n in 0..7 {
        let mission = format!("m_history_{n}");
        let post = format!("Local post {n}.");
        let answer = format!("Local answer {n}.");
        let outcome = post_and_start(&t.1, &room.room_id, &post, None, |_, _, member, _| {
            (StartMemberOutcome::Started { mission_id: mission.clone() }, member.to_owned())
        }).unwrap();
        assert_eq!(outcome.post.missions.get("tm_wren"), Some(&mission));
        ledger(&t.1, &mission, &answer, Some("run.completed"));
    }
    let room = room_store::get(&t.1, &room.room_id).unwrap().unwrap();
    assert_eq!(room.posts.len(), 7);
    for (before, expected) in [(&room.posts[5].post_id, 1..5), (&room.posts[6].post_id, 2..6)] {
        HISTORY_RECORD_READS.with(|reads| reads.set(0));
        let history = room_history_of(&t.1, &room, before, &[]);
        assert_eq!(HISTORY_RECORD_READS.with(|reads| reads.get()), 4,
            "one physical record read per post that can be included");
        assert_eq!(history.posts.iter().map(|post| post.text.clone()).collect::<Vec<_>>(),
            expected.clone().map(|n| format!("Local post {n}.")).collect::<Vec<_>>());
        assert_eq!(history.posts.iter().map(|post| post.answers[0].text.clone()).collect::<Vec<_>>(),
            expected.map(|n| format!("Local answer {n}.")).collect::<Vec<_>>());
    }
}

#[test]
fn job256_f1005_a_held_room_write_does_not_block_another_profile_receipt() {
    let a=temp(); let b=temp();
    let prepare=|store:&Store| {
        let room=room_store::create(store,"Room",&ids(&["tm_wren"])).unwrap();
        let posted=post_and_start(store,&room.room_id,"Question",None,|_,_,who,_| (StartMemberOutcome::Unknown,who.into())).unwrap();
        marked_ledger(store,"m_exact",&room.room_id,&posted.post.post_id,Some("tm_wren"));
        room.room_id
    };
    let ra=prepare(&a.1); let rb=prepare(&b.1);
    let locked=crate::shared_write::lock(&a.1,"rooms.json").unwrap();
    let (entered, waiting)=std::sync::mpsc::channel();
    let sa=a.1.clone();
    let one=std::thread::spawn(move|| {
        crate::shared_write::on_contention_for_test(move||{let _=entered.send(());});
        on_run_ended(&sa,"m_exact");
    });
    let seen=waiting.recv_timeout(std::time::Duration::from_secs(2)).is_ok();
    let (done, answer)=std::sync::mpsc::channel();
    let sb=b.1.clone();
    let two=std::thread::spawn(move||{on_run_ended(&sb,"m_exact");let _=done.send(());});
    let independent=answer.recv_timeout(std::time::Duration::from_secs(2)).is_ok();
    drop(locked); one.join().unwrap(); two.join().unwrap();
    assert!(seen,"the first profile really held the room writer");
    assert!(independent,"the other profile did not wait for that writer");
    for (store,room) in [(&a.1,ra),(&b.1,rb)] {
        let post=room_store::get(store,&room).unwrap().unwrap().posts.remove(0);
        assert_eq!(post.missions["tm_wren"],"m_exact");
    }
}
