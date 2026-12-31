//! The room's composer, over a real store (Electron RoomScreen.tsx).
use super::*;
use locust_core::store::Store;
use rune::{Env, Runtime};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

fn room_window(store: Store, room_id: &str) -> Runtime<State> {
    let mut s = State::default();
    s.data = Some(store);
    crate::pages::show(&mut s, crate::pages::Page::Rooms);
    s.rooms.active = RoomView::Room(room_id.into());
    Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1100.0, 820.0), Env::new(true, 1.0))
}

fn wait(done: &Receiver<()>) {
    done.recv_timeout(Duration::from_secs(8)).expect("the room job answered");
}

/// The box empties as the post is sent, so whatever the person writes next is theirs (RoomScreen.tsx:564). It used to
/// be emptied when the post's answer came back, taking those words with it. A post that never landed gives its words
/// back above anything written since, as a conversation's box does: Electron drops them there (RoomScreen.tsx:573).
#[test]
fn words_typed_while_a_post_goes_out_are_kept() {
    let (_temp, store) = crate::org::tests::temp_store();
    let room = room_store::create(&store, "The Library", &["tm_gone".into()]).unwrap();
    let mut rt = room_window(store.clone(), &room.room_id);
    let (send, done) = channel();
    rt.update(|s, _| {
        s.rooms.action_job.set_waker(Arc::new(move || {
            let _ = send.send(());
        }));
        s.rooms.rooms = room_store::list(&store).unwrap();
        s.rooms.draft.replace_text("First thought.");
        submit_post(s);
        assert_eq!(s.rooms.draft.text, "", "the box empties at the press");
    });
    rt.frame(0.016);
    assert!(rt.find("room-posting").is_some(), "and says the post is on its way");
    wait(&done);
    rt.update(|s, _| s.rooms.draft.replace_text("Second thought."));
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
    });
    assert_eq!(room_store::get(&store, &room.room_id).unwrap().unwrap().posts[0].text, "First thought.");
    assert_eq!(rt.state.rooms.draft.text, "Second thought.");
    rt.frame(0.016);
    assert!(rt.find("room-posting").is_none(), "the post is in");

    // Nothing typed meanwhile: the sent words leave the box.
    rt.update(|s, _| submit_post(s));
    wait(&done);
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
    });
    assert_eq!(rt.state.rooms.draft.text, "");

    // A post that never landed: the room was deleted elsewhere.
    room_store::remove(&store, &room.room_id).unwrap();
    for (typed_since, left) in [("", "Third thought."), ("Something else.", "Third thought.\n\nSomething else.")] {
        rt.update(|s, _| {
            s.rooms.draft.replace_text("Third thought.");
            submit_post(s);
        });
        wait(&done);
        rt.update(|s, tx| {
            s.rooms.draft.replace_text(typed_since);
            poll_at(s, tx, 0);
        });
        assert!(rt.state.rooms.error.is_some());
        assert_eq!(rt.state.rooms.draft.text, left);
    }
}

/// The box says "Ask ..." for somebody who is no longer in the room: the press must not turn into a post to everyone.
/// That is said, the words stay, and the next press asks everyone as the button then says.
#[test]
fn a_post_for_someone_no_longer_in_the_room_asks_everyone_only_when_pressed_again() {
    let (_temp, store) = crate::org::tests::temp_store();
    let here = room_store::create(&store, "The Library", &["tm_pip".into(), "tm_quill".into()]).unwrap();
    let mut rt = room_window(store.clone(), &here.room_id);
    let (send, done) = channel();
    rt.update(|s, _| {
        s.rooms.action_job.set_waker(Arc::new(move || {
            let _ = send.send(());
        }));
        s.rooms.rooms = room_store::list(&store).unwrap();
        s.rooms.ask_to = vec!["tm_wren".into()];
        s.rooms.draft.replace_text("Anyone free?");
        submit_post(s);
        assert!(!s.rooms.action_job.is_pending(), "nothing went out");
        assert_eq!((s.rooms.error.as_deref(), s.rooms.draft.text.as_str()), (Some(NOBODY_NAMED_LEFT), "Anyone free?"));
        assert!(s.rooms.ask_to.is_empty(), "and the button now says the room");
        submit_post(s);
    });
    wait(&done);
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
    });
    assert_eq!(rt.state.rooms.error, None);
    let posts = room_store::get(&store, &here.room_id).unwrap().unwrap().posts;
    assert_eq!(posts.len(), 1, "the post was made");
    assert!(posts[0].to.is_empty(), "put to everyone: {:?}", posts[0].to);
}

/// What went wrong stays said until the person tries again (RoomScreen.tsx formError). A room with a teammate still
/// answering reads its file every second, and each read used to wipe the line within that second.
#[test]
fn a_rooms_error_outlasts_the_next_read_of_the_rooms() {
    let (_temp, store) = crate::org::tests::temp_store();
    let room = room_store::create(&store, "The Library", &["tm_gone".into()]).unwrap();
    let mut rt = room_window(store, &room.room_id);
    rt.update(|s, _| {
        s.rooms.rename_draft.replace_text("   ");
        submit_rename(s, room.room_id.clone());
    });
    assert_eq!(rt.state.rooms.error.as_deref(), Some("Give the room a name."));
    let (send, done) = channel();
    rt.update(|s, _| {
        s.rooms.load_job.set_waker(Arc::new(move || {
            let _ = send.send(());
        }));
        refresh(s);
    });
    wait(&done);
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
    });
    rt.frame(0.016);
    assert!(rt.find("room-error").is_some(), "the error line is still drawn");
    assert_eq!(rt.state.rooms.error.as_deref(), Some("Give the room a name."));
}

/// A room made from the form opens without the last room's error line (open_room clears it the same way).
#[test]
fn a_new_room_opens_without_the_last_rooms_error() {
    let (_temp, store) = crate::org::tests::temp_store();
    let first = room_store::create(&store, "The Library", &["tm_gone".into()]).unwrap();
    let mut rt = room_window(store, &first.room_id);
    rt.update(|s, _| {
        s.rooms.rename_draft.replace_text("   ");
        submit_rename(s, first.room_id.clone());
    });
    assert_eq!(rt.state.rooms.error.as_deref(), Some("Give the room a name."));
    let (send, done) = channel();
    rt.update(|s, _| {
        open_new(s);
        s.rooms.create_name.replace_text("The Annex");
        s.rooms.create_picks = vec!["tm_gone".into()];
        s.rooms.change_job.set_waker(Arc::new(move || {
            let _ = send.send(());
        }));
        submit_create(s);
    });
    wait(&done);
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
    });
    rt.frame(0.016);
    assert!(matches!(&rt.state.rooms.active, RoomView::Room(id) if *id != first.room_id));
    assert_eq!(rt.state.rooms.error, None);
    assert!(rt.find("room-error").is_none());
}

/// A post can be seconds on its way. A rename meanwhile is done, not dropped, and a refused one leaves the post's words
/// alone; opening another room drops what this one said (App.tsx:9748).
#[test]
fn a_room_can_be_changed_while_a_post_goes_out() {
    let (_temp, store) = crate::org::tests::temp_store();
    let room = room_store::create(&store, "The Library", &["tm_gone".into()]).unwrap();
    let mut rt = room_window(store.clone(), &room.room_id);
    let (hold, held) = channel::<()>();
    let (send, done) = channel();
    rt.update(|s, _| {
        s.rooms.change_job.set_waker(Arc::new(move || {
            let _ = send.send(());
        }));
        s.rooms.sending = Some("On its way.".into());
        s.rooms.action_job.request((), move |()| {
            let _ = held.recv_timeout(Duration::from_secs(8));
            Err("late".into())
        });
        s.rooms.rename_draft.replace_text("The Annex");
        submit_rename(s, room.room_id.clone());
    });
    wait(&done);
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
    });
    assert_eq!(room_store::get(&store, &room.room_id).unwrap().unwrap().name, "The Annex");

    rt.update(|s, _| submit_rename(s, "room_gone".into()));
    wait(&done);
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
    });
    assert!(rt.state.rooms.error.is_some());
    assert_eq!((rt.state.rooms.sending.as_deref(), rt.state.rooms.draft.text.as_str()), (Some("On its way."), ""));
    let _ = hold.send(());

    rt.update(|s, _| {
        s.rooms.notice = Some("Wren could not start.".into());
        open_room(s, "room_other".into());
    });
    assert_eq!(rt.state.rooms.notice, None);
}

/// Two rooms and a window on the first; its post and change jobs say when they are done.
fn two_rooms() -> (crate::org::tests::Temp, Store, [String; 2], Runtime<State>, Receiver<()>, Receiver<()>) {
    let (temp, store) = crate::org::tests::temp_store();
    let a = room_store::create(&store, "The Library", &["tm_wren".into(), "tm_pip".into()]).unwrap().room_id;
    let b = room_store::create(&store, "The Annex", &["tm_pip".into(), "tm_quill".into()]).unwrap().room_id;
    let mut rt = room_window(store.clone(), &a);
    let (post, posted) = channel();
    let (change, changed) = channel();
    rt.update(|s, _| {
        s.rooms.action_job.set_waker(Arc::new(move || {
            let _ = post.send(());
        }));
        s.rooms.change_job.set_waker(Arc::new(move || {
            let _ = change.send(());
        }));
        s.rooms.rooms = room_store::list(&store).unwrap();
    });
    (temp, store, [a, b], rt, posted, changed)
}

/// Names picked in one room used to stay when another opened, where they matched nobody and the post asked everyone.
#[test]
fn each_room_keeps_its_own_words_names_and_half_written_task() {
    let (_temp, _store, [a, b], mut rt, _posted, _changed) = two_rooms();
    rt.update(|s, _| {
        s.rooms.ask_to = vec!["tm_wren".into()];
        s.rooms.draft.replace_text("For the library.");
        s.rooms.adding_task = true;
        s.rooms.new_task_draft.replace_text("Sort the shelves");
        open_room(s, b.clone());
        assert!(s.rooms.ask_to.is_empty() && !s.rooms.adding_task);
        assert_eq!((s.rooms.draft.text.as_str(), s.rooms.new_task_draft.text.as_str()), ("", ""));
        s.rooms.draft.replace_text("For the annex.");
        // Through the list, which has no box of its own.
        s.rooms.active = RoomView::List;
        open_list(s);
        open_room(s, a.clone());
        assert_eq!(s.rooms.ask_to, ["tm_wren"]);
        assert_eq!((s.rooms.draft.text.as_str(), s.rooms.new_task_draft.text.as_str()), ("For the library.", "Sort the shelves"));
        assert!(s.rooms.adding_task);
        open_room(s, b.clone());
        assert_eq!(s.rooms.draft.text, "For the annex.");
    });
}

/// A refused post's words went into whichever room was open by then, one Return from the wrong people.
#[test]
fn a_refused_post_goes_back_to_the_room_it_was_written_in() {
    let (_temp, store, [a, b], mut rt, posted, _changed) = two_rooms();
    // The first room is removed elsewhere, so its post is refused; the window still lists it.
    room_store::remove(&store, &a).unwrap();
    rt.update(|s, _| {
        s.rooms.ask_to = vec!["tm_wren".into()];
        s.rooms.draft.replace_text("Only for Wren.");
        submit_post(s);
        assert!(s.rooms.ask_to.is_empty(), "the name went with the post");
        open_room(s, b.clone());
        // The reads of the rooms are not what is tried here.
        s.rooms.load_job.cancel();
    });
    wait(&posted);
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
        assert_eq!(s.rooms.draft.text, "", "not in the room that is open now");
        assert!(s.rooms.ask_to.is_empty());
        assert!(s.rooms.error.as_deref().is_some_and(|said| said.starts_with("In The Library: ")), "{:?}", s.rooms.error);
        open_room(s, a.clone());
        assert_eq!((s.rooms.draft.text.as_str(), s.rooms.ask_to.as_slice()), ("Only for Wren.", &["tm_wren".to_owned()][..]));
    });
}

/// The names were emptied when the post landed, so one picked for the next post was lost and that post asked everyone.
#[test]
fn a_name_picked_while_a_post_goes_out_is_for_the_next_one() {
    let (_temp, _store, _rooms, mut rt, posted, _changed) = two_rooms();
    rt.update(|s, _| {
        s.rooms.draft.replace_text("First.");
        submit_post(s);
        s.rooms.ask_to = vec!["tm_pip".into()];
    });
    wait(&posted);
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
        assert_eq!(s.rooms.error, None);
        assert_eq!(s.rooms.ask_to, ["tm_pip"]);
    });
}

/// A task ticked while another is being written: the field closed over the words. And one ticked while a change is
/// still being saved is done after it, not dropped.
#[test]
fn a_task_change_leaves_a_half_written_task_and_two_in_a_row_both_land() {
    let (_temp, store, [a, _b], mut rt, _posted, changed) = two_rooms();
    let add = |text: &str| RoomTaskRequest::Add { room_id: a.clone(), text: text.into(), owner_id: None };
    for text in ["One", "Two"] { room_store::update_task(&store, add(text)).unwrap(); }
    let ids: Vec<String> = room_store::get(&store, &a).unwrap().unwrap().tasks.into_iter().map(|task| task.task_id).collect();
    rt.update(|s, _| {
        s.rooms.adding_task = true;
        s.rooms.new_task_draft.replace_text("Book the hall");
        for task_id in &ids { submit_task(s, RoomTaskRequest::Done { room_id: a.clone(), task_id: task_id.clone() }); }
    });
    for _ in &ids {
        wait(&changed);
        rt.update(|s, tx| {
            poll_at(s, tx, 0);
        });
    }
    let tasks = room_store::get(&store, &a).unwrap().unwrap().tasks;
    assert!(tasks.iter().all(|task| task.state == "done"), "{tasks:?}");
    assert!(rt.state.rooms.adding_task);
    assert_eq!(rt.state.rooms.new_task_draft.text, "Book the hall");
    // Its own adding does empty it, even from another room.
    rt.update(|s, _| {
        submit_task(s, add("Book the hall"));
        open_room(s, "room_elsewhere".into());
    });
    wait(&changed);
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
        open_room(s, a.clone());
        assert!(!s.rooms.adding_task);
        assert_eq!(s.rooms.new_task_draft.text, "");
    });
}

/// A room made, or removed, after the person moved on does not take the screen from the room they opened.
#[test]
fn a_finished_create_or_remove_leaves_the_room_opened_since() {
    let (_temp, store, [a, b], mut rt, _posted, changed) = two_rooms();
    rt.update(|s, _| {
        open_new(s);
        s.rooms.create_name.replace_text("The Attic");
        s.rooms.create_picks = vec!["tm_pip".into()];
        submit_create(s);
        open_room(s, b.clone());
    });
    wait(&changed);
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
        assert_eq!(s.rooms.active, RoomView::Room(b.clone()));
        assert_eq!(room_store::list(&store).unwrap().len(), 3, "and it was made");
        submit_remove(s, a.clone());
    });
    wait(&changed);
    rt.update(|s, tx| {
        poll_at(s, tx, 0);
        assert_eq!(s.rooms.active, RoomView::Room(b.clone()));
        assert!(crate::pages::is(s, crate::pages::Page::Rooms));
    });
}

#[test]
fn a_task_given_to_one_then_another_then_the_first_again_ends_with_the_first() {
    let (_temp, store, [a, _b], mut rt, _posted, changed) = two_rooms();
    room_store::update_task(&store, RoomTaskRequest::Add { room_id: a.clone(), text: "Sort the shelves".into(), owner_id: None }).unwrap();
    let task_id = room_store::get(&store, &a).unwrap().unwrap().tasks[0].task_id.clone();
    let give = |to: &str| RoomTaskRequest::Assign { room_id: a.clone(), task_id: task_id.clone(), owner_id: Some(to.into()) };
    let (hold, held) = channel::<()>();
    rt.update(|s, _| {
        s.rooms.change_job.request((), move |()| {
            let _ = held.recv_timeout(Duration::from_secs(8));
            Err("late".into())
        });
        for to in ["tm_wren", "tm_pip", "tm_pip", "tm_wren"] { submit_task(s, give(to)); }
        assert_eq!(Vec::from(s.rooms.next_tasks.clone()), [give("tm_pip"), give("tm_wren")]);
    });
    let _ = hold.send(());
    for _ in 0..3 {
        wait(&changed);
        rt.update(|s, tx| { poll_at(s, tx, 0); });
    }
    assert_eq!(room_store::get(&store, &a).unwrap().unwrap().tasks[0].owner_id.as_deref(), Some("tm_wren"));
}

/// A post for one teammate that failed joined the words being written for another, and then asked only the other.
#[test]
fn a_post_that_comes_back_still_asks_the_teammate_it_was_for() {
    let mut rooms = RoomsState { draft_room: Some("room".into()), ask_to: vec!["tm_pip".into()], ..Default::default() };
    rooms.draft.replace_text("For Pip.");
    let sent = ("room".to_owned(), vec!["tm_wren".to_owned(), "tm_pip".to_owned()]);
    give_back(&mut rooms, Some(&sent), "For Wren.");
    assert_eq!((rooms.draft.text.as_str(), rooms.ask_to.join(" ")), ("For Wren.\n\nFor Pip.", "tm_pip tm_wren".into()));
}
