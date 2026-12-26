//! Electron main c29efbfd1 an-attached-file-stays-with-its-conversation.test.ts.
//! A and B go through the production teammate navigation and mounted composer.
use super::*;

const A: &str = "codec";
const B: &str = "scout";
const CA: &str = "draft-a";
const CB: &str = "draft-b";

fn window(first_id: Option<&str>, words: &str, files: &[&str]) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::scenes::team_scene(&mut s);
    crate::scenes::seed_picture_agents(&mut s);
    s.ledger_available = false;
    s.browser.initialized = true;
    s.selected = s.teammates.iter().position(|t| t.id == A).unwrap();
    s.conversations.get_mut(A).unwrap().conversation_id = first_id.map(str::to_owned);
    s.conversations.get_mut(B).unwrap().conversation_id = Some(CB.into());
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    sync_draft_key(&mut s);
    s.draft.replace_text(words);
    s.attached = files.iter().map(|f| (*f).to_owned()).collect();
    let mut rt = rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(true, 1.0));
    rt.frame(0.15);
    rt
}

fn visit(rt: &mut rune::Runtime<State>, teammate: &str) {
    rt.update(|s, tx| crate::select_teammate(s, teammate, tx));
    for _ in 0..5 { rt.frame(0.1); }
}

fn shows(rt: &rune::Runtime<State>, words: &str, files: &[&str]) {
    assert_eq!(rt.state.draft.text, words, "words in the shown box");
    assert_eq!(rt.state.attached, files, "files in the shown box");
    let drawn = rt.elements().into_iter().filter_map(|e| (!e.exiting).then_some(e.key).flatten())
        .filter_map(|k| k.strip_prefix("remove-attachment-").map(str::to_owned)).collect::<Vec<_>>();
    assert_eq!(drawn, files, "the mounted composer draws only its own file chips");
}

// case: stay with the conversation they were attached in
// Electron an-attached-file-stays-with-its-conversation.test.ts:16–22.
#[test]
fn files_follow_the_words_back_to_their_conversation() {
    let mut rt = window(Some(CA), "look at this", &["notes.md"]);
    visit(&mut rt, B);
    shows(&rt, "", &[]);
    visit(&mut rt, A);
    shows(&rt, "look at this", &["notes.md"]);
}

// case: stay even with no words beside them
// Electron an-attached-file-stays-with-its-conversation.test.ts:24–28.
#[test]
fn a_file_only_draft_is_kept() {
    let mut rt = window(Some(CA), "", &["shot.png"]);
    visit(&mut rt, B);
    shows(&rt, "", &[]);
    visit(&mut rt, A);
    shows(&rt, "", &["shot.png"]);
}

// case: are forgotten once taken off before leaving
// Electron an-attached-file-stays-with-its-conversation.test.ts:30–37.
#[test]
fn removing_a_file_clears_it_on_the_next_departure() {
    let mut rt = window(Some(CA), "", &["shot.png"]);
    visit(&mut rt, B);
    visit(&mut rt, A);
    let (x,y) = rt.find("remove-attachment-shot.png").expect("the actual remove control");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.1);
    shows(&rt, "", &[]);
    visit(&mut rt, B);
    visit(&mut rt, A);
    shows(&rt, "", &[]);
}

// case: stay in the box when a new conversation takes its id while starting
// Electron an-attached-file-stays-with-its-conversation.test.ts:39–44.
#[test]
fn accepted_first_send_keeps_what_was_added_while_starting() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    let mut rt = window(None, "start here", &[]);
    let (go, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let (done, receipt) = mpsc::channel();
    rt.update(|s, tx| {
        s.demo = false;
        s.route_can_run = true;
        s.selected_ready = true;
        s.test_send = Some(Arc::new(move |conversation, words| {
            assert_eq!(conversation, None);
            assert_eq!(words, "start here");
            wait.lock().unwrap().recv_timeout(Duration::from_secs(4)).unwrap();
            Ok(crate::Started { conversation_id: CA.into(), mode: "ask".into(), turn: None })
        }));
        s.sending.set_waker(Arc::new(move || { let _ = done.send(()); }));
        crate::submit_composer(s, tx, false);
    });
    assert!(rt.state.sending.is_pending());
    assert_eq!(rt.state.draft.text, "");
    rt.update(|s, _| {
        s.draft.replace_text("and this");
        s.attached.push("more.md".into());
    });
    let source_while_starting = capture_draft_key(&mut rt.state).unwrap();
    go.send(()).unwrap();
    receipt.recv_timeout(Duration::from_secs(3)).expect("host acceptance reached the window");
    rt.update_if(|s, tx| crate::poll(s, 0.0, tx));
    rt.frame(0.15);
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some(CA));
    assert_eq!(resolve_draft_key(&rt.state, &source_while_starting), CA, "the accepted start promotes just its own draft");
    shows(&rt, "and this", &["more.md"]);
    visit(&mut rt, B);
    shows(&rt, "", &[]);
}

// case: come back beside the files of a send from there that did not start
// Electron an-attached-file-stays-with-its-conversation.test.ts:46–54.
#[test]
fn returned_file_and_newer_files_appear_once_on_arrival() {
    let mut rt = window(Some(CA), "", &["second.md"]);
    visit(&mut rt, B);
    rt.update(|s,_| crate::send_away::return_draft(s, &crate::send_away::Origin {
        draft_key: CA.into(), queue_key: None, words: "the words".into(), files: Some(vec!["sent.md".into(), "second.md".into()]),
    }, "The send did not start."));
    shows(&rt, "", &[]);
    visit(&mut rt, A);
    shows(&rt, "the words", &["second.md", "sent.md"]);
    visit(&mut rt, B);
    visit(&mut rt, A);
    shows(&rt, "the words", &["second.md", "sent.md"]);
    assert!(rt.state.draft_return_note.is_none(), "the receipt was consumed on first arrival");
}

// case: takes the place of the files that were attached there, as of its words
// Electron an-attached-file-stays-with-its-conversation.test.ts:58–64.
#[test]
fn an_offscreen_fill_replaces_the_old_files_and_words() {
    let mut rt = window(Some(CA), "old words", &["old.md"]);
    let target = capture_draft_key(&mut rt.state).unwrap();
    visit(&mut rt, B);
    rt.update(|s, _| assert!(!fill_draft(s, &target, "Fix the login page".into(), vec!["shot.png".into()])));
    shows(&rt, "", &[]);
    visit(&mut rt, A);
    shows(&rt, "Fix the login page", &["shot.png"]);
}

// case: tells the drafts what is attached as it moves, and shows what the conversation it arrives at had
// Electron an-attached-file-stays-with-its-conversation.test.ts:68–75.
#[test]
fn the_window_transition_draws_the_arrived_box_not_the_departed_box() {
    let mut rt = window(Some(CA), "A words", &["a.md"]);
    visit(&mut rt, B);
    shows(&rt, "", &[]);
    rt.update(|s, _| {
        s.draft.replace_text("B words");
        s.attached.push("b.md".into());
    });
    visit(&mut rt, A);
    shows(&rt, "A words", &["a.md"]);
    visit(&mut rt, B);
    shows(&rt, "B words", &["b.md"]);
}

// The real recent-row press changes only the conversation id, not the teammate.
// The keyed packet must distinguish both boxes even with the same owner.
#[test]
fn two_recent_rows_of_the_same_teammate_keep_distinct_files() {
    let mut rt = window(Some(CA), "A words", &["a.md"]);
    rt.update(|s, _| {
        s.recent = [CA, CB].into_iter().map(|id| crate::ConversationRow {
            id: id.into(), teammate: "Codec".into(), title: format!("Read {id}"),
            state: "completed".into(), started_by: "the person".into(),
            updated: "2026-11-12T00:00:00Z".into(),
        }).collect();
    });
    for _ in 0..5 { rt.frame(0.1); }
    let click = |rt: &mut rune::Runtime<State>, id: &str| {
        let (x,y) = rt.find(&format!("conversation-open-{id}")).expect("the actual recent row");
        rt.pointer_down(x,y);
        rt.pointer_up(x,y);
        for _ in 0..5 { rt.frame(0.1); }
    };
    click(&mut rt, CB);
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some(CB));
    shows(&rt, "", &[]);
    rt.update(|s, _| s.attached.push("b.md".into()));
    click(&mut rt, CA);
    shows(&rt, "A words", &["a.md"]);
    click(&mut rt, CB);
    shows(&rt, "", &["b.md"]);
}

#[test]
fn a_separate_send_leaves_the_current_composers_files_in_place() {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    let mut rt = window(Some(CA), "prepared by the queue", &["unsent-notes.md"]);
    let (finished, receipt) = mpsc::channel();
    rt.update(|s, tx| {
        s.demo = false;
        s.route_can_run = true;
        s.selected_ready = true;
        s.test_send = Some(Arc::new(move |conversation, prompt| {
            assert_eq!(conversation.as_deref(), Some(CA));
            assert_eq!(prompt, "prepared by the queue");
            Err("Nothing started".into())
        }));
        s.sending.set_waker(Arc::new(move || { let _ = finished.send(()); }));
        crate::send(s, tx);
    });
    shows(&rt, "", &["unsent-notes.md"]);
    receipt.recv_timeout(Duration::from_secs(3)).expect("host refusal reached the window");
    rt.update_if(|s, tx| crate::poll(s, 0.0, tx));
    rt.frame(0.15);
    shows(&rt, "prepared by the queue", &["unsent-notes.md"]);
}

// Electron main c29efbfd1: a-send-that-did-not-start-goes-back-to-its-own-conversation.test.ts:135–151.
// case: leaves each conversation its own unsent words, as before
// "leaves each conversation its own unsent words, as before": an emptied box forgets its draft,
// and what is typed during a first send belongs to the conversation that takes its real id.
#[test]
fn accepting_the_first_send_does_not_revive_a_saved_starting_draft() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    let mut rt = window(None, "start here", &[]);
    rt.on_key = Some(crate::on_key);
    let pending = conversation_draft_key(&rt.state).expect("the fresh teammate has a draft");
    assert!(pending.starts_with("pending:"));
    let (go, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let (done, receipt) = mpsc::channel();
    rt.update(|s, _| {
        s.demo = false;
        s.route_can_run = true;
        s.selected_ready = true;
        s.test_send = Some(Arc::new(move |conversation, words| {
            assert_eq!(conversation, None, "this is the teammate's first send");
            assert_eq!(words, "start here");
            wait.lock().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
            Ok(crate::Started { conversation_id: CA.into(), mode: "ask".into(), turn: None })
        }));
        s.sending.set_waker(Arc::new(move || { let _ = done.send(()); }));
    });
    rt.frame(0.15);
    let (x, y) = rt.find("send").expect("the mounted Send button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.15);
    assert!(rt.state.sending.is_pending(), "the start is still with the host");
    shows(&rt, "", &[]);
    rt.update(|s, _| {
        // A saved copy for the old starting key must not come back on the next New.
        s.drafts.fill_at(&pending, "stale starting copy".into(), vec!["stale.md".into()]);
        s.draft.replace_text("typed while it started");
        s.attached.push("current.md".into());
    });
    assert_eq!(rt.state.drafts.get(&pending), Some("stale starting copy"));

    go.send(()).unwrap();
    receipt.recv_timeout(Duration::from_secs(10)).expect("the first-send receipt reached the window");
    rt.update_if(|s, tx| crate::poll(s, 0.0, tx));
    rt.frame(0.15);
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some(CA));
    shows(&rt, "typed while it started", &["current.md"]);

    // Open a new box for the same teammate through the window's real New shortcut.
    rt.key(rune::Key::Command('n').into());
    for _ in 0..5 { rt.frame(0.1); }
    assert_eq!(conversation_draft_key(&rt.state).as_deref(), Some(pending.as_str()));
    assert_eq!(rt.state.draft.text, "", "New must not revive a saved copy under the old starting key");
    shows(&rt, "", &[]);
    assert_eq!(rt.state.drafts.get(CA), Some("typed while it started"), "newer words belong to the accepted conversation");
}

struct AttachmentTestRoot(std::path::PathBuf);
impl AttachmentTestRoot {
    fn new() -> Self {
        let path=std::env::temp_dir().join(format!("locust-attachment-{}-{}",std::process::id(),crate::invariants::unique_nanos()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &std::path::Path { &self.0 }
}
impl Drop for AttachmentTestRoot {
    fn drop(&mut self) { let _=std::fs::remove_dir_all(&self.0); }
}

#[test]
fn job233_attachment_opens_checked_file_then_only_remove_discards_it() {
    let temp=AttachmentTestRoot::new();
    let project=std::fs::canonicalize(temp.path()).unwrap();
    std::fs::write(project.join("picked.txt"), "made up draft file contents").unwrap();
    let mut rt=Box::new(window(Some(CA),"keep what I typed",&["picked.txt","other.txt"]));
    rt.update(|s,_|s.home.folder_path=Some(project.to_string_lossy().into_owned()));
    rt.frame(0.1);
    let (x,y)=rt.find("open-attachment-picked.txt").expect("actual Open tile");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.1);
    crate::reply_actions::wait_for_file_open_test(&mut rt.state);
    rt.frame(0.1);
    assert_eq!(rt.state.file_view.as_ref().map(|(f,read)| (f.path.as_str(),read.as_ref().map(String::as_str))),Some(("picked.txt",Ok("made up draft file contents"))));
    assert_eq!(rt.state.attached,vec!["picked.txt","other.txt"]);
    assert_eq!(rt.state.draft.text,"keep what I typed");
    let (x,y)=rt.find("remove-attachment-picked.txt").expect("separate Remove button");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.1);
    assert_eq!(rt.state.attached,vec!["other.txt"]);
    assert_eq!(rt.state.draft.text,"keep what I typed");
}

#[test]
fn job233_attachment_open_refuses_a_file_outside_the_checked_project() {
    let temp=AttachmentTestRoot::new();
    let path=temp.path().join("project");
    std::fs::create_dir_all(&path).unwrap();
    let project=std::fs::canonicalize(path).unwrap();
    let outside=temp.path().join("outside.txt");
    std::fs::write(&outside,"not in the project").unwrap();
    let name=outside.to_string_lossy().into_owned();
    let mut rt=Box::new(window(Some(CA),"still here",&[&name]));
    rt.update(|s,_|s.home.folder_path=Some(project.to_string_lossy().into_owned()));
    rt.frame(0.1);
    let (x,y)=rt.find(&format!("open-attachment-{name}")).expect("actual Open tile");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.1);
    crate::reply_actions::wait_for_file_open_test(&mut rt.state);
    rt.frame(0.1);
    assert!(rt.state.file_view.as_ref().is_some_and(|(_,read)|read.is_err()));
    assert_eq!(rt.state.attached,vec![name]);
}
