//! Electron main c29efbfd1 an-attached-file-stays-with-its-conversation.test.ts.
//! A and B go through the production teammate navigation and mounted composer.
use super::*;

const A: &str = "codec";
const B: &str = "scout";
const CA: &str = "draft-a";
const CB: &str = "draft-b";

#[inline(never)]
fn attachment_state(first_id: Option<&str>, words: &str, files: &[&str]) -> State {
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
    s
}

fn window(first_id: Option<&str>, words: &str, files: &[&str]) -> rune::Runtime<State> {
    let s = attachment_state(first_id, words, files);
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
        carried: Default::default(),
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

fn node(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} not drawn"))
}

fn at(rt: &mut rune::Runtime<State>, x: f32, y: f32) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..3 { rt.frame(0.1); }
}

// Big Brother, 26 Dec: a press on the file opens it; the x's press runs to the tile's edge and is as tall as the tile.
#[test]
fn the_tiles_last_24_points_take_the_file_off_and_open_nothing() {
    for file in ["notes.md", "a-name-as-long-as-this-one-is-sixty-letters-before-its-ending.pdf"] {
        let mut rt = window(Some(CA), "look at this", &[file, "second.md"]);
        let (tile, x, open) = (node(&rt, &format!("attachment-tile-{file}")), node(&rt, &format!("remove-attachment-{file}")),
            node(&rt, &format!("open-attachment-{file}")));
        let (right, foot) = (tile.rect[0] + tile.rect[2], tile.rect[1] + tile.rect[3]);
        assert!(tile.rect[2] <= 260.01, "{:?}", tile.rect);
        assert_eq!(x.rect[2], 24.0);
        assert!((right - 1.0 - x.rect[0] - x.rect[2]).abs() < 0.1, "the x reaches the tile's edge: {:?} in {:?}", x.rect, tile.rect);
        assert!((x.rect[3] - tile.rect[3] + 2.0).abs() < 0.1, "as tall as the tile: {:?} in {:?}", x.rect, tile.rect);
        assert!(open.rect[0] + open.rect[2] <= x.rect[0], "the name stops before the x");
        for word in rt.elements().iter().filter(|e| e.path.starts_with(&format!("{}/", open.path)) && e.text.is_some()) {
            assert!(word.rect[0] + word.rect[2] <= x.rect[0] + 0.1, "{:?} runs under the x", word.text);
        }
        at(&mut rt, right - 2.0, foot - 3.0);
        shows(&rt, "look at this", &["second.md"]);
        assert!(rt.state.file_view.is_none(), "nothing was opened");
    }
}

// Under the pointer the x lights up alone: a bright name would say "open".
#[test]
fn only_the_part_under_the_pointer_lights_up() {
    // A group's colour is put on as its words are painted: the glyphs carry it, the element keeps its resting one.
    let inks = |rt: &rune::Runtime<State>, key: &str| {
        let [x, y, w, h] = node(rt, key).rect;
        rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH)
            .filter(|i| {
                let (cx, cy) = (i.rect[0] + i.rect[2] * 0.5, i.rect[1] + i.rect[3] * 0.5);
                (x..x + w).contains(&cx) && (y..y + h).contains(&cy)
            })
            .map(|i| i.fill).collect::<Vec<_>>()
    };
    // Do not mount a first window just to move its large State into a
    // second Runtime: two temporaries overflow the small test stack.
    #[inline(never)]
    fn hover_window(dark: bool) -> Box<rune::Runtime<State>> {
        let mut s = attachment_state(Some(CA), "", &["notes.md"]);
        s.appearance = Some(dark);
        Box::new(rune::Runtime::new(s, crate::view, (1215.0, 800.0), rune::Env::new(dark, 1.0)))
    }
    for dark in [true, false] {
        let mut rt = hover_window(dark);
        for _ in 0..3 { rt.frame(0.2); }
        let bright = crate::look::tokens(dark).color("text-primary");
        let lit = |fills: &[[f32; 4]]| fills.iter().any(|fill| [bright.premul(1.0), bright.premul_srgb(1.0)].iter()
            .any(|b| (0..4).all(|k| (fill[k] - b[k]).abs() < 0.01)));
        let (x, open) = ("remove-attachment-notes.md", "open-attachment-notes.md");
        for (over, quiet) in [(x, open), (open, x)] {
            let (px, py) = rt.find(over).unwrap();
            rt.pointer_move(px, py);
            for _ in 0..60 { rt.frame(1.0 / 60.0); }
            let seen = [over, quiet].map(|key| (key, node(&rt, key).hover, inks(&rt, key)));
            assert!(lit(&seen[0].2), "{over} lights under the pointer, dark={dark}, {:?}: {seen:?}", bright.premul(1.0));
            assert!(!lit(&seen[1].2), "{quiet} stays quiet beside it, dark={dark}: {seen:?}");
        }
    }
}

// shell.css:13789-13821: the tagged row has no margin and the files' row has space-2 under it, before the box.
#[test]
fn files_and_tags_sit_as_close_to_the_box_as_electrons() {
    let mut rt = window(Some(CA), "", &["notes.md"]);
    rt.update(|s, _| { s.tagged = vec![B.into()]; });
    for _ in 0..4 { rt.frame(0.2); }
    let (tag, files, tile, shell) = (node(&rt, &format!("untag-{B}")).rect, node(&rt, "composer-attachments").rect,
        node(&rt, "attachment-tile-notes.md").rect, node(&rt, "composer-box").rect);
    assert!((shell[1] - files[1] - files[3] - 4.0).abs() < 0.6, "files {files:?}, box {shell:?}");
    assert!((shell[1] - tile[1] - tile[3] - 4.0).abs() < 0.6, "tile {tile:?}, box {shell:?}");
    assert!(files[1] >= tag[1] + tag[3] - 0.6 && files[1] - tag[1] - tag[3] < 4.0, "tag {tag:?}, files {files:?}");
}

// Taking a file off with the keyboard leaves it on the next file, on the one before when it was the last in the row,
// and in the words when none is left.
#[test]
fn enter_on_the_x_moves_on_to_the_next_file_then_the_words() {
    let mut rt = window(Some(CA), "", &["one.md", "two.md", "three.md"]);
    rt.update(|_, tx| tx.focus_key("remove-attachment-two.md"));
    rt.frame(0.1);
    for (left, focus) in [(&["one.md", "three.md"][..], "remove-attachment-three.md"), (&["one.md"], "remove-attachment-one.md"), (&[], "composer")] {
        rt.key(rune::KeyEvent::from(rune::Key::Enter));
        for _ in 0..3 { rt.frame(0.1); }
        shows(&rt, "", left);
        let focused = rt.elements().into_iter().find(|e| e.focused && !e.exiting).expect("the keyboard is somewhere");
        assert_eq!(focused.key.as_deref(), Some(focus));
    }
}

// Composer.tsx:2142–2224; shell.css:13789–13842,24910.
// A real draft with every kind of thing carried: reference, tag, point,
// one notes tile and the file tiles. The note and first file share the same
// wrap row, and the trays' margins, not the outer composer's gap, separate it.
#[test]
fn job237_b_every_carried_kind_is_in_order_and_notes_share_the_file_row() {
    let mut rt = Box::new(window(Some(CA), "Keep my draft", &["one.md", "two.md"]));
    let point = locust_core::browser_point::read_browser_point(&serde_json::json!({
        "selector": "button#save", "html": "<button id=\"save\">Save</button>", "htmlLength": 31,
        "rect": {"x": 4, "y": 8, "width": 180, "height": 40}, "viewport": {"width": 800, "height": 600},
        "styles": {}
    }), "http://127.0.0.1:9786/").expect("a made-up picker answer").point;
    let notes = locust_core::diff_notes::DiffNote {
        key: "src/example.rs:1".into(), path: "src/example.rs".into(), line: Some(1),
        kind: '+', code: "fn example() {}".into(), text: "See this.".into()
    };
    rt.update(|s, _| {
        s.tagged = vec![B.into()];
        s.reference_items = vec![locust_core::references::Item {
            id: "r1".into(), name: "docs".into(), path: "/fixture/docs".into(), ..Default::default()
        }];
        s.page_points.chips = vec![locust_core::browser_point::PagePointChip { id: "point-1".into(), note: String::new(), attachment: None, point }];
        s.diff_notes.waiting = vec![notes];
    });
    rt.settle_all();
    rt.frame(0.0);
    let rect = |key| node(&rt, key).rect;
    let (reference, tag, page, files, note, first, shell) = (rect("conversation-reference-panel"),
        rect("composer-tagged"), rect("page-points"), rect("composer-attachments"), rect("diff-notes-tile"),
        rect("attachment-tile-one.md"), rect("composer-box"));
    let bottom = |r: [f32; 4]| r[1] + r[3];
    let right = |r: [f32; 4]| r[0] + r[2];
    let near = |a: f32, b: f32, what: &str| assert!((a-b).abs() < 0.7, "{what}: {a} != {b}");
    near(tag[1] - bottom(reference), 0.0, "reference has no outer margin");
    near(page[1] - bottom(tag), 0.0, "tag row has no bottom margin");
    near(files[1] - bottom(page), 4.0, "point tray's four point bottom margin");
    near(shell[1] - bottom(files), 4.0, "attached row's four point bottom margin");
    near(note[0] - files[0], 4.0, "left inset");
    near(first[0] - right(note), 4.0, "notes precede files on one row");
    // Files have the approved separate taller remove control, so the
    // note/file top, not the heights of their action areas, is compared.
    near(first[1], note[1], "notes and first file share the wrapping line");
    let tile = node(&rt, "diff-notes-tile");
    let look = crate::look::controls::Look::new(true);
    assert_eq!(tile.border_width, 1.0);
    assert_eq!(tile.border, look.c("border-control"));
    assert_eq!(tile.radius, look.t.px("radius-control"));
    assert_eq!(tile.fill, look.c("bg-raised-2"));
    assert_eq!(tile.label.as_deref(), Some("Remove 1 note on the changes"));
    let mark = node(&rt, "diff-notes-mark");
    let close = node(&rt, "diff-notes-clear");
    assert_eq!(&mark.rect[2..], &[13.0, 13.0]);
    assert_eq!(&close.rect[2..], &[11.0, 11.0]);
    near(mark.rect[0] - note[0], 9.0, "8pt padding + 1pt edge");
    near(right(note) - right(close.rect), 9.0, "8pt padding + 1pt edge");
    assert!(!close.focusable);
    let written = rt.elements().into_iter().find(|e| e.text.as_deref() == Some("1 note on the changes")).unwrap();
    assert_eq!(written.text_style, Some(type_::SIDEBAR_MONO_CAPTION));
    near(written.rect[0] - right(mark.rect), 4.0, "message icon gap");
    near(close.rect[0] - right(written.rect), 4.0, "close icon gap");
    // Press inside the message icon, not the x. The *whole* notes tile
    // removes notes without changing the files, points, tag or typed words.
    let (x,y) = rt.find("diff-notes-mark").unwrap();
    at(&mut rt, x, y);
    assert!(rt.state.diff_notes.waiting.is_empty());
    assert!(rt.find("diff-notes-tile").is_none());
    assert!(rt.find("open-attachment-one.md").is_some() && rt.find("remove-attachment-one.md").is_some());
    assert_eq!(rt.state.attached, ["one.md", "two.md"]);
    assert_eq!(rt.state.draft.text, "Keep my draft");
    assert_eq!(rt.state.tagged, [B]);
    assert!(rt.find("point-1/note").is_some());
}

// The wrap line shares the same 4pt row gap and side inset for notes and
// files. A notes-only draft has the same attached tray, not an isolated pill.
#[test]
fn job237_b_notes_only_and_many_files_share_one_wrapping_tray() {
    let long = (0..5).map(|i| format!("long-file-number-{i}-{}-ending.md", "a".repeat(48))).collect::<Vec<_>>();
    let names = long.iter().map(String::as_str).collect::<Vec<_>>();
    let mut rt = Box::new(window(Some(CA), "", &names));
    rt.update(|s, _| s.diff_notes.waiting = vec![locust_core::diff_notes::DiffNote {
        key: "src/example.rs:1".into(), path: "src/example.rs".into(), line: Some(1),
        kind: '+', code: "fn example() {}".into(), text: "A note.".into()
    }]);
    rt.settle_all();
    rt.frame(0.0);
    let tray = node(&rt, "composer-attachments").rect;
    let notes = node(&rt, "diff-notes-tile").rect;
    let left = tray[0] + 4.0;
    let right = tray[0] + tray[2] - 4.0;
    let mut lines = vec![(notes[1], notes[1] + notes[3])];
    for name in &long {
        let r = node(&rt, &format!("attachment-tile-{name}")).rect;
        assert!(r[0] >= left - 0.7 && r[0] + r[2] <= right + 0.7, "wrapped inside the row: {r:?}, {tray:?}");
        if let Some(line) = lines.iter_mut().find(|line| (line.0-r[1]).abs() < 0.7) {
            line.1 = line.1.max(r[1]+r[3]);
        } else {
            lines.push((r[1], r[1]+r[3]));
        }
    }
    assert!(lines.len() >= 2, "long file tiles wrap into another line");
    for w in lines.windows(2) {
        assert!((w[1].0-w[0].1-4.0).abs() < 0.7, "each wrap line is four points apart: {lines:?}");
    }
    rt.update(|s, _| s.attached.clear());
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(node(&rt, "composer-attachments").label.as_deref(), Some("Notes on changes attached"), "no files are not counted");
    let tray = node(&rt, "composer-attachments").rect;
    let tile = node(&rt, "diff-notes-tile").rect;
    let shell = node(&rt, "composer-box").rect;
    assert!((tile[1]+tile[3]-tray[1]-tray[3]).abs() < 0.7);
    assert!((shell[1]-tray[1]-tray[3]-4.0).abs() < 0.7);
    assert!((tile[0]-tray[0]-4.0).abs() < 0.7);
}

// Composer.tsx:633–644, 1509–1530: two real recent conversations,
// same teammate, distinct typed drafts and a file picked with @ by Tab.
#[test]
fn job250_actual_composer_drafts_follow_recent_conversation_keys() {
    #[inline(never)]
    fn make_window() -> Box<rune::Runtime<State>> {
        let mut s=attachment_state(Some(CA),"",&[]);
        s.project_files=vec!["README.md".into()];
        s.recent=[CA,CB].into_iter().map(|id|crate::ConversationRow{
            id:id.into(),teammate:"Codec".into(),title:format!("Read {id}"),state:"completed".into(),
            started_by:"the person".into(),updated:"2026-11-12T00:00:00Z".into(),
        }).collect();
        let mut rt=Box::new(rune::Runtime::new(s,crate::view,(1215.,800.),rune::Env::new(true,1.0)));
        rt.frame(0.15);rt
    }
    fn click(rt:&mut rune::Runtime<State>,key:&str) {
        let (x,y)=rt.find(key).expect(key);rt.pointer_down(x,y);rt.pointer_up(x,y);
        for _ in 0..5 {rt.frame(0.1);}
    }
    let mut rt=make_window();
    click(&mut rt,"composer");
    rt.paste("First draft @README");rt.frame(0.016);
    assert!(rt.elements().iter().any(|e|!e.exiting && e.help.as_deref()==Some("README.md")));
    rt.key(rune::Key::Tab.into());rt.frame(0.016);
    assert_eq!(rt.state.draft.text,"First draft ");
    assert!(rt.elements().iter().any(|e|!e.exiting && e.key.as_deref()==Some("composer") && e.focused));
    rt.paste("please");rt.frame(0.016);
    shows(&rt,"First draft please",&["README.md"]);
    click(&mut rt,&format!("conversation-open-{CB}"));
    shows(&rt,"",&[]);
    click(&mut rt,"composer");rt.paste("Second draft");rt.frame(0.016);
    click(&mut rt,&format!("conversation-open-{CA}"));
    shows(&rt,"First draft please",&["README.md"]);
    click(&mut rt,"remove-attachment-README.md");
    shows(&rt,"First draft please",&[]);
    click(&mut rt,&format!("conversation-open-{CB}"));
    shows(&rt,"Second draft",&[]);
    click(&mut rt,&format!("conversation-open-{CA}"));
    shows(&rt,"First draft please",&[]);
}

/// Up in one conversation, then Down in another: Down belongs to the walk through sent messages begun in the first.
#[test]
fn walking_sent_messages_does_not_follow_into_another_conversations_draft() {
    let mut rt = window(Some(CA), "", &[]);
    visit(&mut rt, B);
    rt.update(|s, _| s.draft.replace_text("B's draft"));
    visit(&mut rt, A);
    let press = |rt: &mut rune::Runtime<State>, key: Key| rt.update(|s, tx| { composer_input_key(s, &key.into(), tx); });
    rt.update(|s, _| s.sent_history = vec!["An old message".into()]);
    press(&mut rt, Key::Up);
    assert_eq!(rt.state.draft.text, "An old message");
    visit(&mut rt, B);
    press(&mut rt, Key::Down);
    shows(&rt, "B's draft", &[]);
}

/// A window on A's conversation, whose first message can be edited, with half a message and a file in the box.
fn half_a_thought() -> rune::Runtime<State> {
    let mut rt = window(Some(CA), "Half a thought", &["half.md"]);
    rt.update(|s, _| {
        let mut header = s.teammates.iter().find(|t| t.id == A).unwrap().clone();
        header.folder = None;
        s.ledger = Some(LedgerPane {
            cold_tip: None, header,
            conversation: Conversation { conversation_id: Some(CA.into()), turns: Vec::new() },
            items: Vec::new(), dir: Default::default(), worker: None,
            snapshot: ledger::Snapshot {
                turn_metas: vec![ledger::Metadata { mission_id: CA.into(), ..Default::default() }],
                tip: CA.into(), ..Default::default()
            },
            due: 0.0, loading: false, after_tip: None, after_tip_deadline: None, backoff: 0.0,
        });
        crate::edit_message::start(s, CA.into(), "The first message".into());
        assert_eq!(s.draft.text, "The first message");
        assert!(s.attached.is_empty(), "the file is not the edit's");
    });
    rt
}

#[test]
fn cancelling_an_edit_gives_back_the_message_that_was_being_written() {
    let mut rt = half_a_thought();
    rt.update(|s, _| {
        // The pencil again: what was set aside is still the person's own message.
        crate::edit_message::start(s, CA.into(), "The first message".into());
        crate::edit_message::cancel(s);
    });
    assert!(rt.state.edit.editing.is_none());
    assert_eq!((rt.state.draft.text.as_str(), rt.state.attached.as_slice()), ("Half a thought", ["half.md".to_owned()].as_slice()));
}

#[test]
fn an_edit_that_went_gives_back_the_message_that_was_being_written() {
    let mut rt = half_a_thought();
    rt.update(|s, _| {
        s.draft.clear();
        s.edit.sending = true;
        crate::edit_message::sent(s, "started");
    });
    assert!(rt.state.edit.rewound.is_some());
    assert_eq!((rt.state.draft.text.as_str(), rt.state.attached.as_slice()), ("Half a thought", ["half.md".to_owned()].as_slice()));
}

#[test]
fn leaving_an_edit_says_it_was_let_go_and_keeps_both_messages() {
    let mut rt = half_a_thought();
    visit(&mut rt, B);
    rt.update(|s, _| assert!(crate::edit_message::poll(s)));
    shows(&rt, "", &[]);
    visit(&mut rt, A);
    assert_eq!(rt.state.draft.text, "Half a thought\n\nThe first message");
    assert_eq!(rt.state.attached, ["half.md"]);
    assert!(rt.state.draft_return_note.as_deref().is_some_and(|why| why.contains("the edit was let go")));
}
