//! a-message-sent-while-it-works-reaches-the-turn.test.tsx@3dd0bca, in the window. Where the run on screen takes a
//! message at its next step, the queued card's main action gives it there without stopping the run (Send now), and
//! Stop and send now stays beside it; where it cannot, the card is as it was. An app's queued message shows under the
//! box as from the app. The fourth case (the words given mid-turn, in the thread) is
//! core/src/a_message_sent_while_it_works_tests.rs; the thread's drawing of them is here. Expected words are
//! Electron's, written out.
use super::*;
use std::time::Duration;

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A run of its own, so tests running together never share one.
fn mission() -> String {
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    format!("mission_steer_{}_{n}", std::process::id())
}

/// Ash's conversation on screen, its turn `tip` running, with a folder of its own for the queue files.
struct Scene {
    root: std::path::PathBuf,
    tip: String,
    // Held while the run stands: every engine test resets the runs that take a message mid-turn when it takes the
    // engine and when it lets go, so a test running beside this one could wipe this run and hide Send now (seen on
    // CI, 6 Dec: "queued-steer-now is drawn" failed in a whole-package run). Dropped after `drop` ends the run.
    _engine: native::hooks::Guard,
}
impl Drop for Scene {
    fn drop(&mut self) {
        locust_core::mid_turn::run_ended(&self.tip);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

const CONVERSATION: &str = "c_ash";

fn scene(takes_mid_turn: bool, queued: Option<&str>) -> (Scene, State) {
    let tip = mission();
    let root = std::env::temp_dir().join(format!("locust-{tip}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let store = crate::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let engine = native::hooks::install(store.clone(), None);
    locust_core::mid_turn::run_began(&tip, takes_mid_turn);
    let mut s = State::default();
    s.data = Some(store);
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: Teammate { id: "tm_ash".into(), name: "Ash".into(), role: String::new(), runtime: Some("claude".into()),
            model: Some("opus".into()), account: None, busy: true, runs_in: "accept-edits".into(), folder: None },
        conversation: Conversation { conversation_id: Some(CONVERSATION.into()), turns: vec![] },
        items: vec![], dir: std::path::PathBuf::new(), worker: None,
        snapshot: ledger::Snapshot { tip: tip.clone(), running: true, ..Default::default() },
        due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
    });
    if let Some(text) = queued {
        s.queue_rows.push(queued_row("q1", text, vec![]));
    }
    (Scene { root, tip, _engine: engine }, s)
}

fn queued_row(id: &str, text: &str, attachments: Vec<String>) -> composer::QueuedRow {
    composer::QueuedRow {
        id: id.into(), key: CONVERSATION.into(), text: text.into(), origin: composer::Origin::Person, attachments,
        issue: None, restored: false, held: None, retry_at: None, wait_for: None, tries: None, cloud_runtime: None, cloud_after: None,
    }
}

fn window(mut s: State) -> rune::Runtime<State> {
    s.browser.initialized = true;
    let mut rt = rune::Runtime::new(s, crate::view, (1200.0, 900.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn drawn(rt: &rune::Runtime<State>, words: &str) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

/// The run's own drive loop, standing in: takes what is offered to `tip` and answers `taken`, once.
fn drive_loop(tip: &str, taken: bool) -> std::thread::JoinHandle<(String, String)> {
    let tip = tip.to_owned();
    std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            let (offered, _) = locust_core::mid_turn::take_for(&tip);
            if let Some(one) = offered.into_iter().next() {
                let said = (one.text.clone(), one.from.clone());
                one.answer(taken);
                return said;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("nothing was offered to the run");
    })
}

/// Waits for the run's answer, then lets the queue's own step settle it, as the window's poll does.
fn settled(s: &mut State) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while s.steering.is_pending() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!s.steering.is_pending(), "the run never answered");
    drain_queue_after_turn(s, &mut Tx::default());
}

// case: offers Send now, without stopping, where the run takes it, and keeps Stop and send now
#[test]
fn offers_send_now_without_stopping_where_the_run_takes_it_and_keeps_stop_and_send_now() {
    let (_scene, s) = scene(true, Some("Also update the docs."));
    let mut rt = window(s);
    let send_now = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("queued-steer-now")).expect("Send now is offered");
    let stop_and_send = drawn(&rt, "Stop and send now").expect("Stop and send now stays");
    // Composer.tsx:1941: Stop and send explains both effect and shortcut.
    let stop = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("queued-stop-and-send")).unwrap();
    assert_eq!(stop.help, Some(format!("Stops Ash and sends this now ({} while typing)", crate::sidebar::window_keys("Ctrl+Enter"))));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Send now") && e.rect[0] >= send_now.rect[0] - 0.5));
    assert!(send_now.rect[0] < stop_and_send.rect[0], "Send now comes first");
    // Its title says it goes without stopping (Composer.tsx@3dd0bca:1951).
    let (x, y) = rt.find("queued-steer-now").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.1);
    rt.frame(0.5);
    let tip = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("queued-steer-now-tip-tooltip")).expect("its title shows");
    assert_eq!(tip.label.as_deref(), Some("Gives this to Ash now; it reads it at its next step without stopping"));
}

// case: keeps the card as it was where the run cannot take one
#[test]
fn keeps_the_card_as_it_was_where_the_run_cannot_take_one() {
    let (_scene, s) = scene(false, Some("Also update the docs."));
    let rt = window(s);
    assert!(rt.find("queued-steer-now").is_none());
    assert!(drawn(&rt, "Send now").is_none());
    assert!(drawn(&rt, "Stop and send now").is_some());
    assert!(drawn(&rt, "Sends when Ash finishes").is_some());
}

// case: shows an app’s queued message as from the app, with its hold reason
#[test]
fn shows_an_apps_queued_message_as_from_the_app_with_its_hold_reason() {
    let (_scene, mut s) = scene(false, None);
    let row = |id: &str, text: &str, message_id: &str, queued_at: &str, held: Option<&str>| locust_core::app_queue::Row {
        id: id.into(), conversation_id: CONVERSATION.into(), text: text.into(), message_id: message_id.into(),
        queued_at: queued_at.into(), held: held.map(str::to_owned),
    };
    s.app_queued = vec![
        row("r1", "Then run the tests.", "m1", "2026-12-01T00:00:00.000Z", None),
        row("r2", "And the docs.", "m2", "2026-12-01T00:00:01.000Z", Some("held — the turn before it failed")),
    ];
    let rt = window(s);
    assert!(drawn(&rt, "Then run the tests.").is_some());
    assert!(drawn(&rt, "From an app · Sends when Ash finishes").is_some());
    assert!(drawn(&rt, "From an app · Held — the turn before it failed").is_some());
    let discard = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("app-queued-discard-r2")).expect("each has a Discard");
    assert_eq!(discard.label.as_deref(), Some("Discard the app's queued message"));
}

/// An app's row for another conversation is not this box's to show (App.tsx@3dd0bca:7467).
#[test]
fn an_apps_message_for_another_conversation_is_not_shown_here_and_one_for_its_turn_is() {
    let (scene, mut s) = scene(false, None);
    let row = |id: &str, conversation: &str| locust_core::app_queue::Row {
        id: id.into(), conversation_id: conversation.into(), text: format!("For {conversation}"), message_id: id.into(),
        queued_at: "2026-12-01T00:00:00.000Z".into(), held: None,
    };
    s.app_queued = vec![row("r1", "c_someone_else"), row("r2", &scene.tip)];
    let rt = window(s);
    assert!(drawn(&rt, "For c_someone_else").is_none());
    assert!(drawn(&rt, &format!("For {}", scene.tip)).is_some(), "an app may name the turn");
}

/// Read from the file Electron and this app share as the turn works, and Discard takes it out of the file.
#[test]
fn an_apps_queued_message_is_read_from_its_file_and_discard_takes_it_out() {
    let (scene, s) = scene(false, None);
    let root = s.data.as_ref().unwrap().root().to_path_buf();
    let queue = locust_core::app_queue::AppQueue::at(&root);
    queue.add(CONVERSATION, "Then run the tests.", "m1", "2026-12-01T00:00:00.000Z").unwrap();
    let mut rt = window(s);
    // The queue's own step reads it while the turn works.
    rt.update(|s, _| drain_queue_after_turn(s, &mut Tx::default()));
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while rt.state.app_queue_job.is_pending() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    rt.update(|s, _| drain_queue_after_turn(s, &mut Tx::default()));
    rt.frame(0.016);
    assert!(drawn(&rt, "Then run the tests.").is_some(), "read from the file");
    let id = queue.list().unwrap()[0].id.clone();
    // The card slides up from behind the message box, which takes the presses on what it still covers.
    rt.settle_all();
    rt.frame(0.016);
    press(&mut rt, &format!("app-queued-discard-{id}"));
    assert!(queue.list().unwrap().is_empty(), "out of the file");
    assert!(drawn(&rt, "Then run the tests.").is_none(), "and off the card");
    drop(scene);
}

/// After a restart nothing works, and a message held in doubt is still there to see: read as its conversation is opened,
/// and not again and again while it only stands there.
#[test]
fn an_idle_conversation_shows_the_message_held_from_before_and_reads_the_queue_once() {
    let (_scene, mut s) = scene(false, None);
    s.ledger.as_mut().unwrap().snapshot.running = false;
    let queue = locust_core::app_queue::AppQueue::at(s.data.as_ref().unwrap().root());
    let look = |s: &mut State| {
        drain_queue_after_turn(s, &mut Tx::default());
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while s.app_queue_job.is_pending() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        drain_queue_after_turn(s, &mut Tx::default());
    };
    look(&mut s);
    assert!(s.app_queued.is_empty() && !s.app_queue_job.is_pending());
    let first = s.app_queue_read.take().expect("read as it was opened");
    look(&mut s);
    assert_eq!(s.app_queue_read, None, "read again though nothing changed");
    // Opened again, as after a restart.
    queue.add(CONVERSATION, "Was this sent?", "m1", "2026-12-01T00:00:00.000Z").unwrap();
    drop(queue.take(CONVERSATION).unwrap().unwrap());
    s.app_queue_read_for = None;
    s.app_queue_read = Some(first);
    look(&mut s);
    assert_eq!(s.app_queued.len(), 1);
    assert!(s.app_queued[0].held.as_deref().unwrap().contains("could not tell"));
}

/// The read answers after the window has settled: it wakes it, and the card is drawn without another reason to.
#[test]
fn a_held_message_read_after_the_window_settled_is_drawn_by_itself() {
    let (_scene, mut s) = scene(false, None);
    s.ledger.as_mut().unwrap().snapshot.running = false;
    let queue = locust_core::app_queue::AppQueue::at(s.data.as_ref().unwrap().root());
    queue.add(CONVERSATION, "Was this sent?", "m1", "2026-12-01T00:00:00.000Z").unwrap();
    drop(queue.take(CONVERSATION).unwrap().unwrap());
    let (wake, woke) = std::sync::mpsc::channel();
    crate::setup_presentation(&mut s, std::sync::Arc::new(move || { let _ = wake.send(()); }), false);
    s.app_queue_job.cancel();
    while woke.try_recv().is_ok() {}
    // Nothing else is asked of a worker here, so the wake is this read's.
    let first = read_app_queue(&mut s);
    woke.recv_timeout(Duration::from_secs(5)).expect("the read wakes the window");
    while s.app_queue_job.is_pending() { std::thread::yield_now(); }
    assert!(!first && read_app_queue(&mut s), "and says there is something new to draw");
    assert_eq!(s.app_queued.len(), 1);
    assert!(!read_app_queue(&mut s), "once");
}

/// Only messages that go together are counted as one: a second one with a file is sent by itself afterwards.
#[test]
fn a_queue_says_sent_as_one_only_of_the_messages_that_are() {
    for (file, said) in [(None, "2 messages, sent as one · Sends when Ash finishes"), (Some("notes.md"), "Sends when Ash finishes")] {
        let (_scene, mut s) = scene(false, Some("First this."));
        s.queue_rows.push(queued_row("q2", "Then this.", file.into_iter().map(str::to_owned).collect()));
        let rt = window(s);
        assert!(drawn(&rt, said).is_some(), "{said}");
    }
}

/// Gone from the file before the press: it is not said to be discarded, for it may have been sent.
#[test]
fn discarding_an_apps_message_that_has_already_gone_says_so() {
    let (_scene, mut s) = scene(false, None);
    s.app_queued = vec![locust_core::app_queue::Row {
        id: "r1".into(), conversation_id: CONVERSATION.into(), text: "Then run the tests.".into(), message_id: "m1".into(),
        queued_at: "2026-12-01T00:00:00.000Z".into(), held: None,
    }];
    assert!(!discard_app_queued(&mut s, "r1"));
    assert!(s.app_queued.is_empty());
    assert!(s.composer_note.as_deref().is_some_and(|note| note.contains("already left the queue")));
}

/// A pasted picture with nowhere to go is not dropped without a word.
#[test]
fn a_pasted_picture_that_cannot_be_saved_says_so() {
    let (_scene, mut s) = scene(false, None);
    let dir = s.data.as_ref().unwrap().attachments_dir().unwrap();
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    std::fs::write(&dir, "a file where the folder goes").unwrap();
    assert!(save_pasted_image(&mut s, b"png").is_none());
    assert_eq!(s.composer_note.as_deref(), Some("That picture could not be saved, so it was not attached."));
}

/// Send now (App.tsx@3dd0bca:11202-11216): off the queue first, then given to the running turn as the person's.
#[test]
fn send_now_takes_it_off_the_queue_and_gives_it_to_the_running_turn() {
    let (scene, s) = scene(true, Some("Also update the docs."));
    let given = drive_loop(&scene.tip, true);
    let mut rt = window(s);
    press(&mut rt, "queued-steer-now");
    assert!(rt.state.queue_rows.is_empty(), "off the queue before the run answers");
    assert_eq!(given.join().unwrap(), ("Also update the docs.".to_owned(), "person".to_owned()));
    settled(&mut rt.state);
    assert!(rt.state.queue_rows.is_empty(), "given, it is not queued again");
    assert!(composer::read_queue(rt.state.data.as_ref().unwrap()).unwrap().is_empty());
}

/// A run that does not take it puts it back, still waiting, as it was (App.tsx@3dd0bca:11214).
#[test]
fn a_send_now_the_run_refuses_goes_back_still_waiting() {
    let (scene, s) = scene(true, Some("Also update the docs."));
    let refused = drive_loop(&scene.tip, false);
    let mut rt = window(s);
    press(&mut rt, "queued-steer-now");
    refused.join().unwrap();
    settled(&mut rt.state);
    assert_eq!(rt.state.queue_rows, vec![queued_row("q1", "Also update the docs.", vec![])]);
    assert_eq!(composer::read_queue(rt.state.data.as_ref().unwrap()).unwrap().len(), 1, "back in the file too");
}

/// Enter while it works (App.tsx@3dd0bca:11169-11174): words go to the running turn; a file stays on the queue.
#[test]
fn enter_while_it_works_gives_words_to_the_run_and_a_file_stays_queued() {
    let (scene, mut s) = scene(true, None);
    let given = drive_loop(&scene.tip, true);
    s.draft.replace_text("Stop at 100.");
    submit_composer(&mut s, &mut Tx::default(), false);
    assert_eq!(given.join().unwrap().0, "Stop at 100.");
    settled(&mut s);
    assert!(s.queue_rows.is_empty(), "given, not queued");
    assert!(s.draft.text.is_empty());
    // A file goes on the queue as before.
    s.draft.replace_text("Read this.");
    s.attached = vec!["/scratch/notes.md".into()];
    submit_composer(&mut s, &mut Tx::default(), false);
    assert!(!s.steering.is_pending());
    assert_eq!(s.queue_rows.len(), 1);
}

/// The words given mid-turn, drawn in the thread as the person's bubble with its mark (Thread.tsx@3dd0bca:567-576).
#[test]
fn the_words_given_mid_turn_draw_as_the_persons_with_their_mark_an_apps_as_the_apps() {
    let (_scene, mut s) = scene(false, None);
    s.ledger.as_mut().unwrap().items = vec![
        ledger::Item::User("Count to 200.".into()),
        ledger::Item::SaidMidTurn { text: "Stop at 100.".into(), from: "person".into(), app: None },
        ledger::Item::SaidMidTurn { text: "Then run the tests.".into(), from: "app".into(), app: None },
    ];
    let rt = window(s);
    let said = drawn(&rt, "Stop at 100.").expect("the person's words are in the thread");
    let mark = drawn(&rt, "Sent while it was working · it read this at its next step").expect("marked as given mid-turn");
    assert!(mark.rect[1] > said.rect[1], "the mark sits under the words");
    assert!(drawn(&rt, "Then run the tests.").is_some());
    assert!(drawn(&rt, "From an app · Sent while it was working · it read this at its next step").is_some());
}

/// Composer.tsx:1403 and 1402: the + is off while it works, and a waiting message turns the field off too. A press on
/// the first is not a press on the box, and a press on the box then starts nothing.
#[test]
fn a_press_on_the_box_while_it_works_types_only_where_the_field_takes_words() {
    let typing = |rt: &rune::Runtime<State>| rt.elements().iter().any(|e| e.key.as_deref() == Some("composer") && e.focused);
    let bare = |rt: &mut rune::Runtime<State>| {
        let [x, y, _, h] = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("composer-box")).unwrap().rect;
        rt.pointer_down(x + 4.0, y + h / 2.0);
        rt.pointer_up(x + 4.0, y + h / 2.0);
        rt.frame(0.016);
    };
    let (_scene, s) = scene(false, None);
    let mut rt = window(s);
    rt.update(|_, tx| tx.blur());
    rt.frame(0.016);
    press(&mut rt, "plus");
    assert!(!typing(&rt), "the + keeps its press");
    bare(&mut rt);
    assert!(typing(&rt), "the box itself takes words for the next message");
    drop(_scene);

    let (_scene, mut s) = scene(false, Some("Then the tests"));
    s.draft.replace_text("half a thought");
    s.draft.set_selection(2, 2);
    let mut rt = window(s);
    rt.update(|_, tx| tx.blur());
    rt.frame(0.016);
    bare(&mut rt);
    assert!(!typing(&rt), "one message already waits");
    assert_eq!(rt.state.draft.focus, 2, "the cursor stays where it was");
}

#[test]
fn job224_old_steer_button_cannot_take_the_replacement_queue_words(){
    let (_scene,s)=scene(true,Some("Old words."));
    let mut rt=Box::new(window(s));
    let (x,y)=rt.find("queued-steer-now").expect("Send now on the old row");
    rt.pointer_down(x,y);
    rt.update(|s,_|s.queue_rows=vec![queued_row("new","New words.",vec![])]);
    // The data answer arrived before the next frame replaces this closure.
    rt.pointer_up(x,y);
    rt.frame(0.016); // execute the actual queued Press
    assert_eq!(rt.state.queue_rows,vec![queued_row("new","New words.",vec![])]);
    assert!(!rt.state.steering.is_pending());
}

// Composer.tsx:1918–1977, shell.css:17869–17947: the queue's preview
// is bounded; full words and the order of its real controls are retained.
#[test]
fn job232_queue_preview_is_right_aligned_clamped_and_keeps_held_caption_with_actions(){
    let words=format!("{}\nSecond line\nThird line\nFourth line\nFifth line\nSixth line","Long enough to fill the whole preview. ".repeat(20));
    let (_scene,mut s)=scene(false,Some(&words));
    s.queue_rows[0].held=Some("may already have been sent".into());
    let rt=Box::new(window(s));
    let all=rt.elements();
    let get=|key:&str|all.iter().find(|e| !e.exiting && e.key.as_deref()==Some(key)).unwrap();
    let strip=get("queued");let bubble=get("queued-bubble");
    let shown=all.iter().find(|e|e.text.as_deref()==Some(words.as_str())).unwrap();
    let l=crate::look::controls::Look::new(true);
    assert!(bubble.rect[2]<=strip.rect[2]*0.78+0.5);
    assert!((bubble.rect[0]+bubble.rect[2]-strip.rect[0]-strip.rect[2]).abs()<0.75);
    assert!(shown.rect[3]<=3.0*13.5*type_::LEADING+0.75);
    assert_eq!(bubble.border,l.c("border-strong"));
    assert_eq!(bubble.radius,l.t.px("radius-card"));
    let [x,y,w,h]=bubble.rect;
    let snap=[x.round(),y.round(),(x+w).round()-x.round(),(y+h).round()-y.round()];
    assert!(rt.instances.iter().any(|i|i.params[1]==rune::render::KIND_DASHED &&
        i.rect.iter().zip(snap).all(|(a,b)|(*a-b).abs()<0.6)),"the drawn border is dashed");
    assert!((bubble.rect[2]-strip.rect[2]*0.78).abs()<1.5,"a long preview reaches its actual cap");
    let meta=get("queued-meta");
    let note=all.iter().find(|e|e.text.as_deref()==Some("May already have been sent")).unwrap();
    assert_eq!(note.text_color,Some(l.c("amber-text")));
    let edit=get("queued-edit");let discard=get("queued-discard");
    assert!(note.path.starts_with(&format!("{}/",meta.path)) && edit.path.starts_with(&format!("{}/",meta.path)));
    assert!(note.rect[0]<edit.rect[0] && edit.rect[0]<discard.rect[0]);
    assert!(rt.state.queue_rows[0].text==words,"only preview clipped");
}
