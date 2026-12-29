use super::*;
use rune::{Env, Runtime};
use serde_json::json;
use std::sync::{Arc, Mutex, mpsc, atomic::{AtomicUsize, Ordering}};
use std::time::Duration;
const WAIT: Duration = Duration::from_secs(5);

struct Disk(std::path::PathBuf, store::Store);
impl Disk {
    fn new(saved: serde_json::Value) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("locust-queue-ack-{}-{id}", std::process::id()));
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let path = composer::queue_store::queue_path(&store).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, json!({"schemaVersion":1, "rows":saved}).to_string()).unwrap();
        Self(root, store)
    }
    fn state(&self) -> State {
        let mut s = State::default();
        s.engine = Some(Kind::Native);
        s.data = Some(self.1.clone());
        s.teammates.push(Teammate {
            id: "tm_wren".into(), name: "Wren".into(), role: "Code".into(),
            runtime: Some("codex".into()), model: Some("gpt-5.6-luna".into()), account: None,
            busy: false, runs_in: "ask".into(), folder: Some(self.0.to_string_lossy().into_owned()),
        });
        s.conversations.insert("tm_wren".into(), Conversation { conversation_id: Some("run_one".into()), ..Default::default() });
        crate::pages::show(&mut s, crate::pages::Page::Conversation);
        s
    }
    fn rows(&self) -> Rows { composer::read_queue(&self.1).unwrap() }
}
impl Drop for Disk { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

fn window(mut s: State) -> (Runtime<State>, mpsc::Receiver<()>) {
    let (wake, ready) = mpsc::channel();
    s.queue_io.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    let store = s.data.clone().unwrap();
    begin(&mut s, store);
    let mut rt = Runtime::new(s, |s, _| crate::thread_view(s, &Palette::new(true)), (1000., 900.), Env::new(true, 1.));
    rt.frame(0.0);
    (rt, ready)
}

fn land(rt: &mut Runtime<State>, ready: &mpsc::Receiver<()>) {
    ready.recv_timeout(WAIT).expect("queue disk job did not finish");
    rt.update(|s, tx| assert!(poll_queue_io(s, tx)));
    rt.frame(0.016);
}

fn busy_elsewhere(s: &mut State) {
    s.mission_owners.insert("run_other".into(), "tm_wren".into());
    s.seen_live = vec!["run_other".into()];
}

/// The conversation on screen has a turn running, so what is typed waits for it.
fn busy_here(s: &mut State) {
    s.mission_owners.insert("run_one".into(), "tm_wren".into());
    s.seen_live = vec!["run_one".into()];
}

fn type_and_queue(rt: &mut Runtime<State>) {
    let (x, y) = rt.find("composer").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.paste("New words.");
    rt.frame(0.016);
    rt.key(Key::Enter.into());
    rt.frame(0.016);
}

fn press_send(rt: &mut Runtime<State>) {
    let [x, y, w, h] = rt.elements().iter().find(|e| !e.exiting
        && e.text.as_deref() == Some("Send now") && e.path.contains("/queued")).expect("the rendered queue's Send now").rect;
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.pointer_up(x + w / 2., y + h / 2.);
    rt.frame(0.016);
}

fn pairs(rows: &[composer::QueuedRow]) -> Vec<(&str, &str)> {
    rows.iter().map(|r| (r.key.as_str(), r.text.as_str())).collect()
}

// case: Queue edits wait for the initial read and do not erase saved conversations.
// Electron: apps/desktop/src/renderer/src/a-restored-queue-waits-for-send.test.ts:57 — do not use an empty list while the first read is paused.
#[test]
fn pressing_queue_during_first_read_keeps_the_saved_other_conversation() {
    let disk = Disk::new(json!([{"id":"saved","key":"someone_else","text":"Already saved."}]));
    let mut s = disk.state();
    busy_here(&mut s);
    let (release, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    s.queue_io.read_hook = Some(Arc::new(move |store| {
        wait.lock().unwrap().recv_timeout(WAIT).unwrap();
        composer::read_queue(store)
    }));
    let (mut rt, ready) = window(s);
    type_and_queue(&mut rt);
    assert_eq!(rt.state.draft.text, "New words.");
    assert!(rt.state.queue_rows.is_empty(), "the read has not reported yet");
    assert_eq!(pairs(&disk.rows()), [("someone_else", "Already saved.")]);
    release.send(()).unwrap();
    land(&mut rt, &ready);
    land(&mut rt, &ready);
    assert_eq!(pairs(&disk.rows()), [("someone_else", "Already saved."), ("run_one", "New words.")]);
    assert_eq!((&rt.state.queue_rows[1].wait_for, &disk.rows()[1].wait_for), (&None, &None), "it is in the conversation it waits for");
    assert!(rt.state.draft.text.is_empty());
}

fn a_note(text: &str) -> locust_core::diff_notes::DiffNote {
    locust_core::diff_notes::DiffNote {
        key: format!("app.ts:add::{text}"), path: "app.ts".into(), line: Some(1), kind: '+', code: String::new(), text: text.into(),
    }
}

// Electron Composer.tsx:1255: notes on the changes are a message by themselves, and one sent during a turn carries them.
#[test]
fn notes_alone_are_queued_behind_the_running_turn_and_sent_when_none_runs() {
    let disk = Disk::new(json!([]));
    let mut s = disk.state();
    busy_here(&mut s);
    let (release, writing) = pause_write(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    rt.update(|s, tx| {
        s.diff_notes.waiting = vec![a_note("Read it from PORT.")];
        assert!(can_queue(s));
        submit_composer(s, tx, false);
    });
    writing.recv_timeout(WAIT).expect("the notes were not queued");
    // One left while the first is being saved is for the next message.
    rt.update(|s, _| s.diff_notes.waiting.push(a_note("And log it.")));
    release.send(()).unwrap();
    land(&mut rt, &ready);
    let words = "Notes on your changes (1):\n- app.ts, line 1: Read it from PORT.";
    assert_eq!(pairs(&disk.rows()), [("run_one", words)]);
    assert_eq!(rt.state.diff_notes.waiting, [a_note("And log it.")]);

    let disk = Disk::new(json!([]));
    let mut s = disk.state();
    let told = heard(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    rt.update(|s, tx| {
        s.diff_notes.waiting = vec![a_note("Read it from PORT.")];
        assert!(send_blocked_now(s).is_none());
        submit_composer(s, tx, false);
    });
    assert_eq!(told.recv_timeout(WAIT).unwrap(), (Some("run_one".into()), words.into()));
    assert!(rt.state.diff_notes.waiting.is_empty());
}

// The saved queue holds 8,000 characters a message: said at once, where "try again" could never work.
#[test]
fn a_message_too_long_for_the_queue_says_so_and_stays_in_the_box() {
    let disk = Disk::new(json!([]));
    let mut s = disk.state();
    busy_here(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    let long = "a".repeat(8_001);
    rt.update(|s, _| {
        s.draft.replace_text(&long);
        enqueue(s, long.clone(), Vec::new(), long.clone(), true, false, (None, Vec::new()));
    });
    assert!(rt.state.composer_note.as_deref().is_some_and(|note| note.contains("8,000 characters at most")));
    assert!(rt.state.queue_error.is_none());
    assert_eq!(rt.state.draft.text, long);
    assert!(disk.rows().is_empty() && rt.state.queue_io.deferred.is_empty());
}

fn pause_write(s: &mut State) -> (mpsc::Sender<()>, mpsc::Receiver<()>) {
    let (release, wait) = mpsc::channel();
    let (started, writing) = mpsc::channel();
    let wait = Mutex::new(wait);
    s.queue_io.write_hook = Some(Arc::new(move |store, rows| {
        started.send(()).unwrap();
        wait.lock().unwrap().recv_timeout(WAIT).unwrap();
        composer::write_queue(store, rows).map(|_| ())
    }));
    (release, writing)
}

// case: The UI does not acknowledge a queue change before the write succeeds.
// Electron: apps/desktop/src/renderer/src/a-restored-queue-waits-for-send.test.ts:65 — do not publish or clear the draft before the write succeeds.
#[test]
fn a_pressed_queue_edit_is_published_only_after_the_saved_write_lands() {
    let disk = Disk::new(json!([]));
    let mut s = disk.state();
    busy_here(&mut s);
    let (release, writing) = pause_write(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    type_and_queue(&mut rt);
    writing.recv_timeout(WAIT).expect("the real queue press did not start a write");
    assert!(rt.state.queue_rows.is_empty(), "not yet acknowledged");
    assert_eq!(rt.state.draft.text, "New words.");
    assert!(disk.rows().is_empty());
    release.send(()).unwrap();
    land(&mut rt, &ready);
    assert_eq!(pairs(&rt.state.queue_rows), [("run_one", "New words.")]);
    assert!(rt.state.draft.text.is_empty());
    assert!(rt.find("queued").is_some());
}

/// Words typed while a message is being saved to the queue are the next message: the queued ones leave the box.
#[test]
fn what_is_typed_while_a_message_is_being_queued_is_all_that_stays_in_the_box() {
    let disk = Disk::new(json!([]));
    let mut s = disk.state();
    busy_here(&mut s);
    s.attached = vec!["first.txt".into()];
    let (release, writing) = pause_write(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    type_and_queue(&mut rt);
    writing.recv_timeout(WAIT).expect("the message was not being saved");
    rt.update(|s, _| {
        s.draft.replace_text("New words. And more");
        s.attached.push("second.txt".into());
    });
    release.send(()).unwrap();
    land(&mut rt, &ready);
    assert_eq!(pairs(&rt.state.queue_rows), [("run_one", "New words.")]);
    assert_eq!(rt.state.queue_rows[0].attachments, ["first.txt"]);
    assert_eq!(rt.state.draft.text, "And more");
    assert_eq!(rt.state.attached, ["second.txt"]);
}

/// Typing while a queued message is taken off the list does not hold it back, and the typing stays.
#[test]
fn a_queued_message_goes_while_the_next_one_is_being_typed() {
    let disk = Disk::new(json!([{"id":"one","key":"run_one","text":"First words."}]));
    let mut s = disk.state();
    let (release, writing) = pause_write(&mut s);
    let dispatch = refuse(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    press_send(&mut rt);
    writing.recv_timeout(WAIT).expect("removal was requested");
    rt.update(|s, _| s.draft.replace_text("My next thought"));
    release.send(()).unwrap();
    land(&mut rt, &ready);
    assert_eq!(dispatch.recv_timeout(WAIT).expect("the queued message goes"), ("run_one".into(), "First words.".into()));
    assert_eq!(rt.state.draft.text, "My next thought");
}

/// A press that cannot send says why and is over. A wait that passes by itself keeps it.
#[test]
fn send_now_that_cannot_send_says_why_and_does_not_fire_later() {
    let disk = Disk::new(json!([{"id":"one","key":"run_one","text":"First words."}]));
    let mut s = disk.state();
    s.route_can_run = false;
    let dispatch = refuse(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    rt.update(|s, tx| press_queue_send(s, tx, "run_one", "one", false));
    assert!(rt.state.queue_send_now.is_none());
    assert!(rt.state.composer_note.as_deref().is_some_and(|why| why.contains("mode cannot run")), "{:?}", rt.state.composer_note);
    // The team list is being read again: this one settles by itself.
    let (settle, settled) = mpsc::channel::<()>();
    rt.update(|s, _| {
        s.route_can_run = true;
        s.composer_note = None;
        s.team.request(settled, |settled| { let _ = settled.recv_timeout(WAIT); Err("Fixture team list".into()) });
    });
    rt.update(|s, tx| press_queue_send(s, tx, "run_one", "one", false));
    assert!(rt.state.queue_send_now.is_some(), "it goes once the list is read");
    assert!(rt.state.composer_note.is_none() && !rt.state.queue_io.writing());
    assert!(dispatch.try_recv().is_err());
    drop(settle);
}

// case: Another queued Send waits while the first Send is still being acknowledged.
// Electron: apps/desktop/src/renderer/src/a-restored-queue-waits-for-send.test.ts:103 — a second actual Send cannot dispatch before the first acknowledgment.
#[test]
fn another_send_during_an_unacknowledged_queued_send_dispatches_nothing() {
    let disk = Disk::new(json!([
        {"id":"one","key":"run_one","text":"First words."},
        {"id":"two","key":"run_two","text":"Other words."}
    ]));
    let mut s = disk.state();
    let (sent, dispatch) = mpsc::channel();
    let (end, waiting) = mpsc::channel();
    let waiting = Mutex::new(waiting);
    s.queue_io.dispatch_hook = Some(Arc::new(move |key, prompt| {
        sent.send((key.to_owned(), prompt.to_owned())).unwrap();
        waiting.lock().unwrap().recv_timeout(WAIT).unwrap();
        "Fixture refusal".into()
    }));
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    press_send(&mut rt);
    land(&mut rt, &ready);
    assert_eq!(dispatch.recv_timeout(WAIT).unwrap(), ("run_one".into(), "First words.".into()));
    rt.update(|s, _| { s.conversations.get_mut("tm_wren").unwrap().conversation_id = Some("run_two".into()); });
    rt.frame(0.016);
    press_send(&mut rt);
    assert_eq!(pairs(&disk.rows()), [("run_two", "Other words.")]);
    assert!(rt.state.queue_send_now.is_none(), "the second press must not be armed for later");
    assert!(!rt.state.queue_io.writing(), "the second press did not remove its row");
    assert!(dispatch.try_recv().is_err());
    end.send(()).unwrap();
}

fn refuse(s: &mut State) -> mpsc::Receiver<(String, String)> {
    let (sent, dispatch) = mpsc::channel();
    s.queue_io.dispatch_hook = Some(Arc::new(move |key, prompt| {
        sent.send((key.to_owned(), prompt.to_owned())).unwrap();
        "Fixture refusal".into()
    }));
    dispatch
}

// case: A refused folded message restores its original rows without exceeding the saved row limit.
// Electron: apps/desktop/src/renderer/src/a-restored-queue-waits-for-send.test.ts:129 — dispatch the fold, then restore both original rows on refusal.
#[test]
fn refusal_of_a_dispatched_fold_puts_back_each_original_saved_row() {
    let a = "a".repeat(8_000);
    let b = "b".repeat(8_000);
    let disk = Disk::new(json!([
        {"id":"one","key":"run_one","text":a},
        {"id":"two","key":"run_one","text":b},
        {"id":"other","key":"run_other","text":"Other words."}
    ]));
    let mut s = disk.state();
    let dispatch = refuse(&mut s);
    let (refused, refusal) = mpsc::channel();
    s.sending.set_waker(Arc::new(move || { let _ = refused.send(()); }));
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    press_send(&mut rt);
    land(&mut rt, &ready);
    assert_eq!(dispatch.recv_timeout(WAIT).unwrap(), ("run_one".into(), format!("{a}\n\n{b}")));
    assert_eq!(pairs(&disk.rows()), [("run_other", "Other words.")]);
    refusal.recv_timeout(WAIT).expect("the refusal did not reach the real send receipt slot");
    rt.update(|s, tx| { crate::poll(s, 1.0, tx); });
    rt.frame(0.016);
    assert_eq!(pairs(&disk.rows()), [("run_one", a.as_str()), ("run_one", b.as_str()), ("run_other", "Other words.")]);
    assert!(rt.state.queue_rows[..2].iter().all(|row| row.held.as_deref() == Some(QUEUED_SEND_NOT_ACKNOWLEDGED)));
    assert!(rt.state.flight.is_none());
}

/// Every message `send` is handed, with the conversation it is for.
fn heard(s: &mut State) -> mpsc::Receiver<(Option<String>, String)> {
    let (tell, told) = mpsc::channel();
    s.test_send = Some(Arc::new(move |conversation, words| {
        let _ = tell.send((conversation, words));
        Ok(Started { conversation_id: "run_new".into(), mode: "ask".into(), turn: None })
    }));
    told
}

// Electron App.tsx:7355-7362 (0.551): a message waits behind the live run on screen and no other, so several
// conversations with one teammate go at once. queueHome's own answers, with a run elsewhere, are in composer/queue.rs.
#[test]
fn a_finished_conversation_takes_a_message_while_its_teammate_works_in_another() {
    let disk = Disk::new(json!([]));
    let mut s = disk.state();
    busy_elsewhere(&mut s);
    let told = heard(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    type_and_queue(&mut rt);
    assert_eq!(told.recv_timeout(WAIT).unwrap(), (Some("run_one".into()), "New words.".into()));
    assert!(disk.rows().is_empty() && rt.state.queue_rows.is_empty());
    assert_eq!(rt.state.flight.as_ref().unwrap().conversation_id.as_deref(), Some("run_one"));
}

#[test]
fn a_new_conversation_starts_while_its_teammate_works_in_another() {
    let disk = Disk::new(json!([]));
    let mut s = disk.state();
    busy_elsewhere(&mut s);
    s.conversations.insert("tm_wren".into(), Conversation::default());
    let told = heard(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    type_and_queue(&mut rt);
    assert_eq!(told.recv_timeout(WAIT).unwrap(), (None, "New words.".into()));
    assert!(disk.rows().is_empty());
}

#[test]
fn a_message_from_home_starts_a_conversation_of_its_own_whoever_is_working() {
    let disk = Disk::new(json!([]));
    let mut s = disk.state();
    busy_elsewhere(&mut s);
    crate::pages::show(&mut s, crate::pages::Page::Home);
    let told = heard(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    rt.update(|s, tx| {
        s.draft.replace_text("Home words.");
        submit_composer(s, tx, false);
    });
    assert_eq!(told.recv_timeout(WAIT).unwrap(), (None, "Home words.".into()));
    assert!(disk.rows().is_empty());
    let flight = rt.state.flight.as_ref().unwrap();
    assert_eq!((flight.teammate_id.as_str(), flight.conversation_id.as_deref()), (LEDGER_TARGET, None), "nobody's, not Wren's");
}

fn fresh_waiting(s: &mut State) {
    busy_elsewhere(s);
    s.queue_rows = vec![composer::QueuedRow {
        id: "queued".into(), key: "run_one".into(), text: "Now add tests.".into(),
        origin: composer::Origin::Person, attachments: vec![], issue: None,
        restored: false, held: None, retry_at: None, tries: None, cloud_runtime: None, cloud_after: None, wait_for: Some("run_other".into()),
    }];
    composer::write_queue(s.data.as_ref().unwrap(), &s.queue_rows).unwrap();
}

fn blocker_ended(s: &mut State, result: ledger::RunEnd) {
    s.seen_live.clear();
    s.ledger_summaries.insert("run_other".into(), ledger::Summary {
        mission_id: "run_other".into(), run_end: Some(result), ..Default::default()
    });
}

// case: is judged by the run it waits for: held while that runs, sent when it ends
// Electron: apps/desktop/src/renderer/src/a-queued-message-stays-in-its-conversation.test.ts:148 — the blocker, not the destination, releases the real Send.
#[test]
fn an_automatic_send_waits_for_the_blocking_run_but_dispatches_to_the_original_owner() {
    let disk = Disk::new(json!([]));
    let mut s = disk.state();
    busy_here(&mut s);
    let dispatch = refuse(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    // Use the actual queue press and wait for its durable acknowledgement.
    // Writing a raw fixture row behind QueueIo's back bypasses the observed
    // baseline, making it indistinguishable from a second window's addition.
    let (x,y)=rt.find("composer").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);
    rt.paste("Now add tests.");
    rt.frame(0.016);
    rt.key(Key::Enter.into());
    rt.frame(0.016);
    land(&mut rt,&ready);
    // Words kept by a window that still made them wait for a run elsewhere: they go on waiting for that one.
    busy_elsewhere(&mut rt.state);
    rt.state.queue_rows[0].wait_for = Some("run_other".into());
    rt.state.queue_io.observed = rt.state.queue_rows.clone();
    composer::write_queue(&disk.1, &rt.state.queue_rows).unwrap();
    rt.update(|s,tx|drain_queue_after_turn(s,tx));
    assert!(!rt.state.queue_io.writing());
    assert_eq!(pairs(&disk.rows()), [("run_one", "Now add tests.")]);
    assert_eq!(disk.rows()[0].wait_for.as_deref(),Some("run_other"));
    assert!(!rt.state.queue_rows[0].restored);
    assert!(dispatch.try_recv().is_err(),"the busy run has not released this queue");
    rt.update(|s, tx| {
        blocker_ended(s, ledger::RunEnd::Completed);
        drain_queue_after_turn(s, tx);
    });
    land(&mut rt, &ready);
    assert_eq!(dispatch.recv_timeout(WAIT).unwrap(), ("run_one".into(), "Now add tests.".into()));
    assert!(disk.rows().is_empty());
}

// case: judges and shows a waiting row by the run it waits for (M32)
// Electron: apps/desktop/src/renderer/src/a-queued-message-stays-in-its-conversation.test.ts:157 — the real strip names the blocker's outcome.
#[test]
fn the_real_queue_strip_says_waiting_then_held_using_the_other_runs_outcome() {
    let disk = Disk::new(json!([]));
    let mut s = disk.state();
    fresh_waiting(&mut s);
    let mut rt = Runtime::new(s, |s, _| crate::thread_view(s, &Palette::new(true)),
        (1000., 900.), Env::new(true, 1.));
    rt.frame(0.0);
    let text = |rt: &Runtime<State>| rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("/queued"))
        .filter_map(|e| e.text).collect::<Vec<_>>();
    let before = text(&rt);
    assert!(before.iter().any(|word| word == "Sends when Wren finishes"));
    assert!(!before.iter().any(|word| word == "Send now"));
    rt.update(|s, _| blocker_ended(s, ledger::RunEnd::Cancelled));
    rt.frame(0.016);
    let after = text(&rt);
    assert!(after.iter().any(|word| word == "Held — the run was stopped"));
    assert!(after.iter().any(|word| word == "Send now"));
}

// case: conversationQueue.ts:57–61 — an invalidated send restores the removed rows instead of dispatching on a replacement route.
#[test]
fn a_route_change_while_send_writes_restores_the_original_row_without_dispatch() {
    let disk = Disk::new(json!([{"id":"one","key":"run_one","text":"First words."}]));
    let mut s = disk.state();
    let (release, writing) = pause_write(&mut s);
    let dispatch = refuse(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    press_send(&mut rt);
    writing.recv_timeout(WAIT).expect("removal was requested");
    rt.update(|s, _| {
        s.teammates[0].account = Some("Other account".into());
        s.attached = vec!["new.txt".into()];
    });
    rt.frame(0.016);
    release.send(()).unwrap();
    land(&mut rt, &ready);
    assert!(dispatch.try_recv().is_err(), "the old Send cannot dispatch under the new route");
    assert!(rt.state.flight.is_none());
    assert_eq!(pairs(&disk.rows()), [("run_one", "First words.")]);
    assert_eq!(rt.state.queue_rows[0].held.as_deref(), Some(QUEUED_SEND_NOT_ACKNOWLEDGED));
    assert_eq!(rt.state.attached, ["new.txt"]);
}

// case: Composer.tsx:1977–1989; a-restored-queue-waits-for-send.test.ts:32–38,65–73 — Edit waits
// for durable removal. Native's late acknowledgment may only fill the draft that asked for it.
#[test]
fn a_late_edit_removal_leaves_the_replacement_draft_or_route_alone() {
    for change_route in [false, true] {
        let disk = Disk::new(json!([
            {"id":"one","key":"run_one","text":"Old queued words.","attachments":["old.txt"]},
            {"id":"other","key":"run_other","text":"Keep these."}
        ]));
        let mut s = disk.state();
        s.draft.replace_text("Working draft.");
        s.attached = vec!["working.txt".into()];
        let (release, writing) = pause_write(&mut s);
        let (mut rt, ready) = window(s);
        land(&mut rt, &ready);
        let [x, y, w, h] = rt.elements().iter().find(|e| !e.exiting
            && e.text.as_deref() == Some(composer::EDIT_LABEL) && e.path.contains("/queued"))
            .expect("the rendered queue's Edit").rect;
        rt.pointer_down(x + w / 2., y + h / 2.);
        rt.pointer_up(x + w / 2., y + h / 2.);
        rt.frame(0.016);
        writing.recv_timeout(WAIT).expect("the real Edit press did not start a removal");
        assert_eq!(rt.state.draft.text, "Working draft.", "no draft change before the save");
        assert_eq!(disk.rows().len(), 2, "the removal is still paused");
        rt.update(|s, _| {
            if change_route {
                s.teammates[0].account = Some("Other account".into());
            } else {
                s.draft.replace_text("My newer draft.");
                s.attached = vec!["new.txt".into()];
            }
        });
        release.send(()).unwrap();
        land(&mut rt, &ready);
        assert_eq!(pairs(&disk.rows()), [("run_other", "Keep these.")]);
        // The words went to no box, so they go back where they were queued: held, never lost and never sent alone.
        writing.recv_timeout(WAIT).expect("the words are put back");
        release.send(()).unwrap();
        land(&mut rt, &ready);
        let both = [("run_one", "Old queued words."), ("run_other", "Keep these.")];
        assert_eq!(pairs(&disk.rows()), both);
        assert_eq!(pairs(&rt.state.queue_rows), both);
        assert_eq!(rt.state.queue_rows[0].attachments, ["old.txt"]);
        assert_eq!(rt.state.queue_rows[0].held.as_deref(), Some(QUEUED_SEND_NOT_ACKNOWLEDGED));
        assert!(rt.state.queue_rows[1].held.is_none());
        let (words, attachment) = if change_route { ("Working draft.", "working.txt") } else { ("My newer draft.", "new.txt") };
        assert_eq!(rt.state.draft.text, words, "late Edit must not replace a newer draft or route");
        assert_eq!(rt.state.attached, [attachment]);
        assert!(!rt.state.off_the_queue, "the replacement draft was never taken off the queue");
    }
}

fn press_edit(rt: &mut Runtime<State>) {
    let [x, y, w, h] = rt.elements().iter().find(|e| !e.exiting
        && e.text.as_deref() == Some(composer::EDIT_LABEL) && e.path.contains("/queued"))
        .expect("the rendered queue's Edit").rect;
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.pointer_up(x + w / 2., y + h / 2.);
    rt.frame(0.016);
}

/// Edit on a queued message while another is being written: both are in the box.
#[test]
fn edit_puts_the_queued_message_before_what_is_already_in_the_box() {
    let disk = Disk::new(json!([{"id":"one","key":"run_one","text":"Old queued words.","attachments":["old.txt"]}]));
    let mut s = disk.state();
    s.draft.replace_text("Working draft.");
    s.attached = vec!["working.txt".into()];
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    press_edit(&mut rt);
    land(&mut rt, &ready);
    assert_eq!(rt.state.draft.text, "Old queued words.\n\nWorking draft.");
    assert_eq!(rt.state.attached, ["old.txt", "working.txt"]);
    assert!(rt.state.off_the_queue && rt.state.queue_rows.is_empty());
}

/// A message the running turn would not take goes back to the queue. When that write fails its words are still shown.
#[test]
fn a_message_the_turn_refused_is_still_shown_when_it_cannot_be_saved_again() {
    let disk = Disk::new(json!([
        {"id":"one","key":"run_one","text":"Given to the turn."},
        {"id":"other","key":"run_other","text":"Keep these."}
    ]));
    let mut s = disk.state();
    s.queue_io.write_hook = Some(Arc::new(|_, _| Err("Fixture disk is full".into())));
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    // As `steer_row` leaves it: the row is off the list while the turn is asked.
    let given = rt.state.queue_rows.remove(0);
    rt.update(|s, _| steer_returned(s, vec![given], locust_core::mid_turn::Given::Refused));
    land(&mut rt, &ready);
    assert_eq!(pairs(&rt.state.queue_rows), [("run_one", "Given to the turn."), ("run_other", "Keep these.")]);
    assert_eq!(rt.state.queue_rows[0].held.as_deref(), Some(QUEUED_SEND_NOT_ACKNOWLEDGED));
    assert!(rt.state.queue_rows[1].held.is_none());
    assert!(rt.state.queue_error.is_some());
}

/// The put-back is a second write. When it fails, the window still holds every row, so the next one saves them all.
#[test]
fn words_put_back_by_a_failed_write_are_still_there_for_the_next_one() {
    let disk = Disk::new(json!([
        {"id":"one","key":"run_one","text":"Old queued words."},
        {"id":"other","key":"run_other","text":"Keep these."}
    ]));
    let mut s = disk.state();
    let writes = Arc::new(AtomicUsize::new(0));
    let count = writes.clone();
    s.queue_io.write_hook = Some(Arc::new(move |store, rows| {
        if count.fetch_add(1, Ordering::SeqCst) == 1 { return Err("Fixture disk is full".into()); }
        composer::write_queue(store, rows).map(|_| ())
    }));
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    press_edit(&mut rt);
    rt.update(|s, _| { s.draft.replace_text("My newer draft."); });
    land(&mut rt, &ready);
    land(&mut rt, &ready);
    assert_eq!(writes.load(Ordering::SeqCst), 2);
    let both = [("run_one", "Old queued words."), ("run_other", "Keep these.")];
    assert_eq!(pairs(&rt.state.queue_rows), both);
    assert!(rt.state.queue_error.as_deref().is_some_and(|e| e.contains("still here")));
    assert_eq!(pairs(&disk.rows()), [("run_other", "Keep these.")]);
    rt.update(|s, _| { assert!(add(s, "One more.".into(), vec![])); });
    land(&mut rt, &ready);
    let mut saved = pairs(&disk.rows()).into_iter().map(|(k, t)| (k.to_owned(), t.to_owned())).collect::<Vec<_>>();
    assert_eq!(saved.pop().unwrap().1, "One more.");
    assert_eq!(saved, both.map(|(k, t)| (k.to_owned(), t.to_owned())));
}

/// Quitting while Edit's removal is being saved: the box is closing, so the words stay in the saved queue.
#[test]
fn quitting_during_an_edit_keeps_the_words_in_the_saved_queue() {
    let disk = Disk::new(json!([{"id":"one","key":"run_one","text":"Old queued words."}]));
    let (mut rt, ready) = window(disk.state());
    land(&mut rt, &ready);
    press_edit(&mut rt);
    rt.update(|s, tx| assert!(flush_queue_for_quit(s, tx).is_ok()));
    assert_eq!(pairs(&disk.rows()), [("run_one", "Old queued words.")]);
}

// case: a-restored-queue-waits-for-send.test.ts:82–87; conversationQueue.ts:20–34 — an unreadable
// store refuses new messages instead of saving over the file or accepting a permanently deferred edit.
#[test]
fn an_unreadable_queue_refuses_the_toolbar_follow_up_without_deferring_it() {
    let disk = Disk::new(json!([]));
    let path = composer::queue_store::queue_path(&disk.1).unwrap();
    let saved = b"not a readable queue";
    std::fs::write(&path, saved).unwrap();
    let (mut rt, ready) = window(disk.state());
    land(&mut rt, &ready);
    assert!(rt.state.queue_error.as_deref().is_some_and(|e| e.contains("the saved file has been kept")));
    assert_eq!(queue_key_now(&rt.state).as_deref(), Some("run_one"), "there is a valid destination");
    rt.update(|s, _| {
        assert!(!enqueue_follow_up(s, "New words.".into(), vec![]), "the unreadable store must refuse, not defer");
    });
    assert!(rt.state.queue_io.deferred.is_empty());
    assert!(!rt.state.queue_io.writing());
    assert!(rt.state.queue_rows.is_empty());
    assert_eq!(std::fs::read(path).unwrap(), saved);
}

// The old pending run is not authoritative after reopening (App.tsx:6136–6140 only
// moves a queue on a real receipt); a restored queue is held (a-restored-queue-waits-for-send.test.ts:22–30).
#[test]
fn job189_unacknowledged_pending_queue_reopens_held_at_its_origin() {
    let origin = "pending:tm_wren";
    let key = composer::queue_store::starting_key(origin);
    let disk = Disk::new(json!([
        {"id":"pending","key":key,"text":"Words still saved."},
        {"id":"other","key":"run_other","text":"Other words."}
    ]));
    let mut s = disk.state();
    s.conversations.get_mut("tm_wren").unwrap().conversation_id = None;
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    assert_eq!(pairs(&rt.state.queue_rows), [(origin, "Words still saved."), ("run_other", "Other words.")]);
    assert!(rt.state.queue_rows[0].restored);
    rt.update(|s, tx| drain_queue_after_turn(s, tx));
    assert!(!rt.state.sending.is_pending());
    assert_eq!(disk.rows()[0].key, key, "startup did not mutate the file on a guess");
}

// App.tsx:6136–6140, conversationQueue.ts:7–63: the next acknowledged disk
// write moves exactly this waiter's address, even if the old-key write was already out.
#[test]
fn job189_receipt_rekeys_a_queued_disk_write_that_lands_later() {
    let disk = Disk::new(json!([]));
    let mut s = disk.state();
    busy_here(&mut s);
    let (release, writing) = pause_write(&mut s);
    let (mut rt, ready) = window(s);
    land(&mut rt, &ready);
    type_and_queue(&mut rt);
    // Simulate a queue on a busy run, then receive that run's replacement key while writing.
    writing.recv_timeout(WAIT).expect("queued disk edit in flight");
    rt.update(|s, _| send_away::queue_accepted(s, "run_one", "named_run"));
    assert!(disk.rows().is_empty());
    release.send(()).unwrap();
    land(&mut rt, &ready);
    writing.recv_timeout(WAIT).expect("receipt's serial rekey followed the edit");
    release.send(()).unwrap();
    land(&mut rt, &ready);
    assert_eq!(pairs(&disk.rows()), [("named_run", "New words.")]);
}

fn job222_window(mut s: State) -> (Box<Runtime<State>>, mpsc::Receiver<()>) {
    let (wake,ready)=mpsc::channel();
    s.queue_io.set_waker(Arc::new(move || {let _=wake.send(());}));
    let store=s.data.clone().unwrap();
    begin(&mut s,store);
    let mut rt=Box::new(Runtime::new(s, |s,_| crate::thread_view(s,&Palette::new(true)),(1000.,900.),Env::new(true,1.)));
    rt.frame(0.);
    (rt,ready)
}

fn job222_land(rt:&mut Runtime<State>,ready:&mpsc::Receiver<()>) {
    let deadline=std::time::Instant::now()+Duration::from_secs(30);
    loop {
        let mut changed=false;
        rt.update(|s,tx|changed=poll_queue_io(s,tx));
        rt.frame(0.016);
        if changed || !rt.state.queue_io.blocked() { return; }
        ready.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).expect("queue worker did not answer");
    }
}

// Two separately opened copies of the same window each saw the initial
// saved row. Pressing the real composer Queue in the second must retain
// what the first already saved, even though the second has not drawn it.
#[test]
fn job222_b_two_stale_windows_keep_each_others_new_words() {
    let disk = Disk::new(json!([{"id":"saved","key":"some_else","text":"Already saved."}]));
    let mut first = disk.state();
    busy_here(&mut first);
    let (mut first, ready1) = job222_window(first);
    job222_land(&mut first, &ready1);
    let mut second = disk.state();
    busy_here(&mut second);
    let (mut second, ready2) = job222_window(second);
    job222_land(&mut second, &ready2);
    type_and_queue(&mut first);
    job222_land(&mut first, &ready1);
    assert_eq!(disk.rows().len(),2);
    let mut ids = disk.rows().iter().map(|r|r.id.clone()).collect::<Vec<_>>();
    assert_eq!(second.state.queue_rows.len(),1);
    type_and_queue(&mut second);
    job222_land(&mut second, &ready2);
    let rows = disk.rows();
    assert_eq!(rows.len(),3);
    assert!(ids.drain(..).all(|id|rows.iter().any(|r|r.id==id)));
    assert_eq!(rows.iter().filter(|r| r.text=="New words.").count(),2);
    assert_eq!(second.state.queue_rows.len(),3);
}

// The first window actually commits a Send's durable removal while the
// second still draws the same old Send now. The second press cannot claim
// that same packet. Nothing new reaches the fake host, and its receipt is
// still present for reopening.
#[test]
fn job222_b_a_second_windows_stale_send_cannot_claim_the_reserved_words() {
    let disk = Disk::new(json!([{"id":"one","key":"run_one","text":"First words."}]));
    let (mut first, ready1) = job222_window(disk.state());
    job222_land(&mut first,&ready1);
    let (mut second, ready2) = job222_window(disk.state());
    job222_land(&mut second,&ready2);
    let (started, answered)=mpsc::channel();
    second.state.queue_io.dispatch_hook=Some(Arc::new(move |_,_| {
        let _=started.send(());
        "Unexpected duplicate send".into()
    }));
    press_send(&mut first);
    // Hold the first answer outside its window, before the host starts.
    let deadline=std::time::Instant::now()+Duration::from_secs(30);
    while !disk.rows().is_empty() {
        ready1.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())).expect("first durable removal");
    }
    let (mut opened, ready_opened) = job222_window(disk.state());
    job222_land(&mut opened,&ready_opened);
    assert!(opened.state.queue_rows.is_empty(),"a newly opened window must not recover live words");
    drop(opened);
    press_send(&mut second);
    job222_land(&mut second,&ready2);
    assert!(second.state.queue_error.is_some(),"stale Send must refuse");
    assert!(answered.try_recv().is_err());
    assert!(second.state.flight.is_none());
    assert!(composer::queue_store::read_for_desk(&disk.1).is_err());
    assert!(disk.rows().is_empty());
    drop(first);
    drop(second);
    let (mut reopened, ready)=job222_window(disk.state());
    job222_land(&mut reopened,&ready);
    assert_eq!(reopened.state.queue_rows[0].text,"First words.");
    assert_eq!(reopened.state.queue_rows[0].held.as_deref(),Some(composer::queue::QUEUE_UNCERTAIN_NOTE));
}

#[test]
fn job224_queue_edit_killed_before_its_handback_keeps_the_original_words_held(){
    let disk=Disk::new(json!([
        {"id":"one","key":"run_one","text":"First words.","attachments":["note.txt"]},
        {"id":"two","key":"run_one","text":"Second words."},
        {"id":"other","key":"run_other","text":"Other words."}
    ]));
    let (rt,ready)=window(disk.state());let mut rt=Box::new(rt);
    land(&mut rt,&ready);
    press_edit(&mut rt);
    ready.recv_timeout(Duration::from_secs(30)).expect("Edit removal saved");
    assert_eq!(disk.rows().iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["other"]);
    assert!(rt.state.draft.text.is_empty(),"the handback answer has not yet landed");
    // A second window cannot recover the old row while its owner holds
    // the handback lease, even though it sees the newly written file.
    assert_eq!(composer::queue_store::recover_queue(&disk.1).unwrap().iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["other"]);
    // Drop the real window before its write acknowledgment. This is the
    // same durable boundary as a process killed after replacing the file.
    drop(rt);
    let reopened=composer::queue_store::recover_queue(&disk.1).unwrap();
    assert_eq!(reopened.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["one","two","other"]);
    assert_eq!(reopened[0].text,"First words.");assert_eq!(reopened[0].attachments,["note.txt"]);
    assert_eq!(reopened[1].text,"Second words.");
    assert!(reopened[..2].iter().all(|r|r.restored&&r.held.as_deref()==Some(composer::queue::QUEUE_EDIT_RECOVERY_NOTE)));
}

#[test]
fn job224_queue_edit_hands_back_once_and_releases_its_receipt(){
    let disk=Disk::new(json!([
        {"id":"one","key":"run_one","text":"First words.","attachments":["note.txt"]},
        {"id":"other","key":"run_other","text":"Other words."}
    ]));
    let (rt,ready)=window(disk.state());let mut rt=Box::new(rt);land(&mut rt,&ready);
    press_edit(&mut rt);
    ready.recv_timeout(Duration::from_secs(30)).expect("Edit removal saved");
    rt.update(|s,tx|assert!(poll_queue_io(s,tx)));
    assert_eq!(rt.state.draft.text,"First words.");assert_eq!(rt.state.attached,["note.txt"]);
    let deadline=std::time::Instant::now()+Duration::from_secs(30);
    while rt.state.queue_io.writing(){
        assert!(std::time::Instant::now()<deadline,"Edit receipt did not settle");
        rt.update(|s,tx|{poll_queue_io(s,tx);});
        if rt.state.queue_io.writing(){let _=ready.recv_timeout(Duration::from_millis(20));}
    }
    drop(rt);
    assert_eq!(composer::queue_store::recover_queue(&disk.1).unwrap().iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["other"]);
}

#[test]
fn job224_stop_and_send_cannot_consume_the_next_windows_replacement_row(){
    let disk=Disk::new(json!([{"id":"old","key":"run_one","text":"Old words."}]));
    let mut s=disk.state();s.seen_live.push("run_one".into());
    let (rt,ready)=window(s);let mut rt=Box::new(rt);land(&mut rt,&ready);
    // The real button arms a stop for the displayed row. This fixture's
    // running story has no local owned process to stop, so no real host runs.
    let (x,y)=rt.find("queued-stop-and-send").expect("Stop and send now");
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    assert!(rt.state.queue_send_now.is_some());
    let before=disk.rows();let mut next=before[0].clone();next.id="new".into();next.text="New held words.".into();
    let mut added=before.clone();added.push(next);
    composer::queue_store::write_observed(&disk.1,&before,&added,None,&[],true).unwrap();
    // This window still sees only old: a second window has put its words
    // behind it. Discard uses exactly the old displayed row.
    let (x,y)=rt.find("queued-discard").unwrap();
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    land(&mut rt,&ready);
    assert_eq!(rt.state.queue_rows.iter().map(|r|r.id.as_str()).collect::<Vec<_>>(),["new"]);
    assert!(rt.state.queue_send_now.is_none(),"the discarded row's Stop and send intent is not transferable");
    rt.update(|s,tx|{s.seen_live.clear();drain_queue_after_turn(s,tx);});
    assert!(!rt.state.queue_io.writing(),"no removal or dispatch on behalf of the discarded row");
    assert_eq!(disk.rows()[0].text,"New held words.");
}

#[test]
fn job224_ctrl_enter_never_arms_an_unseen_earlier_row_from_another_window(){
    let disk=Disk::new(json!([]));let mut s=disk.state();s.seen_live.push("run_one".into());
    let (rt,ready)=window(s);let mut rt=Box::new(rt);land(&mut rt,&ready);
    // Window B wrote after window A's first read. Window A cannot treat
    // that earlier row as the new Ctrl+Enter packet it is about to save.
    let earlier=composer::queue_store::saved_queued_messages(&json!([{"id":"earlier","key":"run_one","text":"Earlier held words."}])).unwrap();
    composer::queue_store::write_observed(&disk.1,&[],&earlier,None,&[],true).unwrap();
    let (x,y)=rt.find("composer").unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);rt.paste("New words.");rt.frame(0.016);
    rt.key(rune::KeyEvent{key:Key::Enter,mods:rune::Mods{ctrl:true,..Default::default()}});
    rt.frame(0.016);land(&mut rt,&ready);
    assert_eq!(pairs(&disk.rows()),[("run_one","Earlier held words."),("run_one","New words.")]);
    assert!(rt.state.queue_send_now.is_none(),"the later press cannot force the other window's earlier row");
    assert!(!rt.state.queue_io.writing());
    assert!(rt.state.draft.text.is_empty());
}

#[test]
fn job224_armed_send_looks_at_row_identity_before_removing_any_words(){
    let disk=Disk::new(json!([{"id":"replacement","key":"run_one","text":"Held replacement."}]));
    let (rt,ready)=window(disk.state());let mut rt=Box::new(rt);land(&mut rt,&ready);
    // The Stop-and-send request was admitted for a different row before
    // this latest observed list landed. Preserve that exact address.
    rt.update(|s,tx|{
        s.queue_send_now=Some(("run_one".into(),"old".into()));
        drain_queue_after_turn(s,tx);
    });
    assert!(!rt.state.queue_io.writing());assert!(rt.state.queue_send_now.is_none());
    assert_eq!(disk.rows()[0].id,"replacement");
}

#[test]
fn job224_old_edit_button_cannot_remove_the_row_that_replaced_it(){
    let disk=Disk::new(json!([{"id":"old","key":"run_one","text":"Old words."}]));
    let (rt,ready)=window(disk.state());let mut rt=Box::new(rt);land(&mut rt,&ready);
    let [x,y,w,h]=rt.elements().iter().find(|e|!e.exiting&&e.text.as_deref()==Some(composer::EDIT_LABEL)&&e.path.contains("/queued")).unwrap().rect;
    rt.pointer_down(x+w/2.,y+h/2.);
    // A fresh owner answer replaced the row, before the coalesced paint
    // that would replace the old button's closure.
    let old=disk.rows();let mut replacement=old[0].clone();replacement.id="new".into();replacement.text="New words.".into();
    let replacement=composer::queue_store::write_observed(&disk.1,&old,&[replacement],None,&[],true).unwrap();
    rt.update(|s,_|{s.queue_io.observed=replacement.clone();s.queue_rows=replacement;});
    rt.pointer_up(x+w/2.,y+h/2.);
    rt.frame(0.016); // queued Press runs before the replacement tree commits
    assert!(!rt.state.queue_io.writing());
    assert!(rt.state.draft.text.is_empty());
    assert_eq!(disk.rows()[0].id,"new");
}

// Composer.tsx:1077–1081, 1267–1279, 1904–1980.
// Real Queue, Edit, a changed draft, Queue again and Discard; each saved
// acknowledgement reaches the mounted strip, not just a state transition.
#[test]
fn job250_busy_queue_edit_clear_requeue_and_discard_survive_a_fresh_window() {
    let disk=Disk::new(json!([{"id":"other","key":"run_other","text":"Other words."}]));
    #[inline(never)]
    fn open(disk:&Disk) -> (Box<Runtime<State>>,mpsc::Receiver<()>) {
        let mut s=disk.state();busy_here(&mut s);
        // The mounted thread has the same provisional active turn the
        // engine has reported. A queue-only seen_live fixture is insufficient
        // for the actual composer-disabled and off-queue caption branches.
        s.flight=Some(Flight{teammate_id:"tm_wren".into(),conversation_id:Some("run_one".into()),
            header:Some(s.teammates[0].clone()),after_tip:None,message:Some("Already working.".into())});
        job222_window(s)
    }
    fn no_pending(rt:&mut Runtime<State>,ready:&mpsc::Receiver<()>) {
        let until=std::time::Instant::now()+Duration::from_secs(30);
        loop {
            rt.update_if(|s,tx|poll_queue_io(s,tx));rt.frame(0.016);
            if !rt.state.queue_io.blocked() {return;}
            ready.recv_timeout(until.saturating_duration_since(std::time::Instant::now())).unwrap();
        }
    }
    fn words(rt:&Runtime<State>,part:&str)->bool {
        rt.elements().iter().any(|e|!e.exiting && e.text.as_deref().is_some_and(|text|text.contains(part)))
    }
    fn click(rt:&mut Runtime<State>,key:&str) {
        let (x,y)=rt.find(key).expect(key);rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    }
    let (mut rt,ready)=open(&disk);
    no_pending(&mut rt,&ready);
    type_and_queue(&mut rt);
    no_pending(&mut rt,&ready);
    assert_eq!(pairs(&disk.rows()),[("run_other","Other words."),("run_one","New words.")]);
    assert!(words(&rt,"Sends when Wren finishes"));
    assert!(rt.find("queued-stop-and-send").is_some(),"Stop and send now is offered on the busy turn");
    assert!(rt.elements().iter().any(|e|!e.exiting && e.key.as_deref()==Some("composer") && !e.focusable));
    click(&mut rt,"composer");
    rt.paste("This press must not type.");rt.frame(0.016);
    assert!(rt.state.draft.text.is_empty(),"the actual disabled textarea cannot accept text");
    assert!(!rt.elements().iter().any(|e|!e.exiting && e.key.as_deref()==Some("composer") && e.focused));
    assert_eq!(pairs(&disk.rows()),[("run_other","Other words."),("run_one","New words.")]);
    press_edit(&mut rt);
    no_pending(&mut rt,&ready);
    assert_eq!(pairs(&disk.rows()),[("run_other","Other words.")]);
    assert_eq!(rt.state.draft.text,"New words.");
    assert!(words(&rt,"Off the queue while you edit"));
    click(&mut rt,"composer");
    rt.key(rune::KeyEvent{key:Key::Command('a'),mods:rune::Mods{cmd:true,ctrl:!cfg!(target_os="macos"),..Default::default()}});
    rt.frame(0.016);
    rt.key(Key::Backspace.into());rt.frame(0.016);
    assert!(rt.state.draft.text.is_empty());
    assert!(!words(&rt,"Off the queue"),"clearing the edit leaves a fresh box, as Electron says");
    rt.paste("Replacement words.");rt.frame(0.016);
    assert!(!words(&rt,"Off the queue"),"a later message is not an edit of the discarded one");
    rt.key(Key::Enter.into());rt.frame(0.016);
    no_pending(&mut rt,&ready);
    assert_eq!(pairs(&disk.rows()),[("run_other","Other words."),("run_one","Replacement words.")]);
    drop(rt);
    let (mut reopened,ready)=open(&disk);
    no_pending(&mut reopened,&ready);
    assert!(words(&reopened,"Replacement words."));
    click(&mut reopened,"queued-discard");
    no_pending(&mut reopened,&ready);
    assert_eq!(pairs(&disk.rows()),[("run_other","Other words.")]);
    assert!(reopened.find("queued").is_none());
    drop(reopened);
    let (mut fresh,ready)=open(&disk);
    no_pending(&mut fresh,&ready);
    assert!(fresh.find("queued").is_none());
    assert_eq!(pairs(&disk.rows()),[("run_other","Other words.")]);
}

// An Add acknowledgement owns the page-point note which was in the queued
// packet, not text typed into the same point while the write was held.
#[test]
fn job253_queued_point_note_edited_during_add_survives_its_receipt() {
    #[inline(never)]
    fn mount(disk: &Disk) -> (Box<Runtime<State>>, mpsc::Receiver<()>, mpsc::Sender<()>, mpsc::Receiver<()>) {
        let mut s = disk.state();
        busy_here(&mut s);
        let (release, writing) = pause_write(&mut s);
        let (rt, ready) = job222_window(s);
        (rt, ready, release, writing)
    }
    let disk = Disk::new(json!([]));
    let (mut rt, ready, release, writing) = mount(&disk);
    job222_land(&mut rt, &ready);
    let point = locust_core::browser_point::read_browser_point(&json!({
        "selector": "button#save", "html": "<button id=\"save\">Save</button>", "htmlLength": 31,
        "rect": {"x": 4, "y": 8, "width": 180, "height": 40}, "viewport": {"width": 800, "height": 600},
        "styles": {}
    }), "http://127.0.0.1:9786/").expect("made-up picker answer").point;
    rt.update(move |s, _| crate::page_points_ui::take_answer(s, locust_core::browser_point::PointAnswer::Picked { point, png: None }));
    rt.frame(0.016);
    let (x, y) = rt.find("point-1/note").expect("the point note editor");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.paste("First note");
    rt.frame(0.016);
    type_and_queue(&mut rt);
    writing.recv_timeout(WAIT).expect("the real Queue press started its saved write");
    assert!(disk.rows().is_empty());
    assert!(rt.find("point-1/note").is_some(), "the unacknowledged draft is still drawn");
    assert!(rt.accessibility_action("point-1/note", rune::accesskit::Action::SetValue,
        Some(rune::accesskit::ActionData::Value("Another note".into()))), "the mounted text box accepts the edit");
    rt.frame(0.016);
    let newer = rt.state.page_points.notes["point-1"].text.clone();
    assert_eq!(newer, "Another note");
    release.send(()).unwrap();
    job222_land(&mut rt, &ready);
    let saved = disk.rows();
    assert_eq!(saved.len(), 1);
    assert!(saved[0].text.contains("First note"));
    assert!(!saved[0].text.contains("Another note"));
    assert_eq!(rt.state.page_points.notes.get("point-1").map(|e| e.text.as_str()), Some(newer.as_str()),
        "the accepted packet must not erase a newer note");
}


// A second window's earlier picture is not a saved receipt. The actual
// Discard in the first window was acknowledged; the second's stale press
// must explain that the saved queue changed, never tell it all words remain
// saved and to simply try again.
#[test]
fn job259_a_stale_discard_says_the_saved_queue_changed() {
    #[inline(never)]
    fn mount(disk: &Disk) -> (Box<Runtime<State>>, mpsc::Receiver<()>) {
        job222_window(disk.state())
    }
    fn discard(rt: &mut Runtime<State>) {
        let (x, y) = rt.find("queued-discard").expect("the queue's Discard");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    }

    let disk = Disk::new(json!([{"id":"one","key":"run_one","text":"First words."}]));
    let (mut first, ready1) = mount(&disk);
    job222_land(&mut first, &ready1);
    let (mut second, ready2) = mount(&disk);
    job222_land(&mut second, &ready2);
    assert!(first.find("queued-discard").is_some());
    assert!(second.find("queued-discard").is_some());

    discard(&mut first);
    job222_land(&mut first, &ready1);
    assert!(disk.rows().is_empty(), "the first Discard was saved");
    assert!(first.state.queue_rows.is_empty());
    assert_eq!(second.state.queue_rows[0].text, "First words.", "the second window still draws the old picture");

    discard(&mut second);
    job222_land(&mut second, &ready2);
    assert!(disk.rows().is_empty(), "the second press didn't bring it back");
    assert!(second.state.flight.is_none(), "neither Discard sent anything");
    let warning = "Saved messages changed in another Locust window. Review them before trying again.";
    assert!(second.elements().iter().any(|e| !e.exiting && e.text.as_deref()==Some(warning)),
        "show the exact known refusal instead of a generic assurance: {:?}",second.state.queue_error);
}
