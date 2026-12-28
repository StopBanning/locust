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
/// back, unless something else is in the box by then (RoomScreen.tsx:573).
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
    for (typed_since, left) in [("", "Third thought."), ("Something else.", "Something else.")] {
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

/// A teammate named for another room is not asked here, and with nobody left named the post asks everyone
/// (RoomScreen.tsx:565-568). The names carry from room to room, and the post used to be refused instead.
#[test]
fn a_name_from_another_room_is_not_asked_and_the_post_asks_everyone() {
    let (_temp, store) = crate::org::tests::temp_store();
    room_store::create(&store, "Elsewhere", &["tm_wren".into()]).unwrap();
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
