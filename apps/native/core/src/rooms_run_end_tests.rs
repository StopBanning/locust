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
