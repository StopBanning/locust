use super::*;

const TEXT: &str = "Herons gather by the lock.\n";
const READ_NOTES: &str = "Read this file in the workspace before you answer:\n- .locust/attachments/notes.txt\n\nSummarize it.";
const CLIPBOARD_LIMIT: u64 = 24 * 1024 * 1024; // Electron shared/attachments.ts:36 (bytes crossing IPC, not a disk pick).

fn drop_into_composer(rt: &mut Runtime<State>, path: PathBuf) {
    click(rt, "composer");
    rt.drop_files(vec![path], rt.find("composer"));
    rt.frame(0.0); // the drop or paste is delivered on the next frame
    pump(rt, "attachment copy settles", |s| !s.attaching);
    settle(rt);
}

fn pick_in_composer(rt: &mut Runtime<State>, path: PathBuf) {
    click(rt, "plus");
    click(rt, "plus-attach");
    assert_eq!(rt.file_dialog().unwrap().0, rune::FileDialogKind::Open);
    rt.resolve_file_dialog(Some(path)).unwrap();
    pump(rt, "attachment copy settles", |s| !s.attaching);
    settle(rt);
}

// case: NEVER inlines a file, however tempting
#[test]
fn text_attachment_drop_reaches_the_runtime_as_a_readable_workspace_reference() {
    // A different window test can have installed the browser MCP bridge. The
    // attachment drive does not need it or a Unix socket, so use a fresh process.
    const CHILD: &str = "LOCUST_TEST_TEXT_ATTACHMENT_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::text_attachment_drop_reaches_the_runtime_as_a_readable_workspace_reference");
        let name = name.split_once("::").map_or(name, |(_, rest)| rest);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"]).env(CHILD, "1").output().unwrap();
        assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
        return;
    }
    let (dirs, store, mut rt) = window_without_browser_bridge("ask");
    let root = dirs.0.canonicalize().unwrap();
    let outside = root.join("notes.txt");
    std::fs::write(&outside, TEXT).unwrap();
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    native::set_open_folder(&store, &project).unwrap();
    rt.state.home.folder_path = Some(project.to_string_lossy().into_owned());
    let work = root.join("work");
    drop_into_composer(&mut rt, outside.clone());
    assert_eq!(rt.state.attached, [".locust/attachments/notes.txt"], "naming an outside path does not give the run a file it can read");
    assert_eq!(std::fs::read_to_string(project.join(".locust/attachments/notes.txt")).unwrap(), TEXT);
    assert!(!work.join(".locust/attachments/notes.txt").exists());
    assert_eq!(std::fs::read_to_string(outside).unwrap(), TEXT);

    let _g = native::hooks::install(store.clone(), fake("m1-app-server.py", "cards-text-attachment"));
    type_and_send(&mut rt, "Summarize it.");
    pump(&mut rt, "the fake runtime's reply", |s| {
        s.ledger.as_ref().is_some_and(|p| p.items.iter().any(|i| matches!(i, ledger::Item::Assistant { text, .. } if text == TEXT.trim())))
    });
    assert_eq!(std::fs::read_to_string(work.join(".locust/attachments/notes.txt")).unwrap(), TEXT);
    let sent = std::fs::read_to_string(work.join("sent.txt")).unwrap();
    assert!(sent.contains(READ_NOTES), "{sent}");
    assert!(!sent.contains(TEXT), "the prompt never inlines the file");
    let shown: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    assert!(shown.iter().any(|t| t == "Summarize it."), "thread shows the typed words: {shown:?}");
    assert!(shown.iter().any(|t| t == ".locust/attachments/notes.txt"), "thread shows the .lc-sentfile pill: {shown:?}");
    assert!(!shown.iter().any(|t| t.contains("Read this file in the workspace")), "thread hides the attachment preamble: {shown:?}");
}

// No Electron it() for this size boundary on a disk pick: main/index.ts:7238–7262 copies from disk without a byte cap.
#[test]
fn text_attachment_picker_accepts_a_file_larger_than_the_paste_limit() {
    let (dirs, _store, mut rt) = window();
    let outside = dirs.0.join("large.txt");
    std::fs::File::create(&outside).unwrap().set_len(CLIPBOARD_LIMIT + 1).unwrap();
    pick_in_composer(&mut rt, outside);
    assert_eq!(rt.state.attached, [".locust/attachments/large.txt"]);
    let copy = dirs.0.join("work/.locust/attachments/large.txt");
    assert_eq!(std::fs::metadata(copy).unwrap().len(), CLIPBOARD_LIMIT + 1);
}

// No Electron it() for this size boundary for clipboard files: main/index.ts:7150–7157 refuses the byte transfer.
#[test]
fn text_attachment_from_clipboard_over_the_limit_is_refused_without_changing_the_draft() {
    let (dirs, _store, mut rt) = window();
    let outside = dirs.0.join("large.txt");
    std::fs::File::create(&outside).unwrap().set_len(CLIPBOARD_LIMIT + 1).unwrap();
    click(&mut rt, "composer");
    rt.paste("Keep this draft.");
    settle(&mut rt);
    rt.paste_content(rune::ClipboardContent::new("The clipboard path is not a typed message").with_files([outside]));
    rt.frame(0.0); // the drop or paste is delivered on the next frame
    pump(&mut rt, "attachment copy settles", |s| !s.attaching);
    settle(&mut rt);
    assert_eq!(rt.state.draft.text, "Keep this draft.");
    assert!(rt.state.attached.is_empty());
    assert_eq!(rt.state.composer_note.as_deref(), Some("That is too large to paste. Attach it with the + button instead."));
    assert!(!dirs.0.join("work/.locust/attachments/large.txt").exists());
}

// case: never overwrites a file already there
#[test]
fn text_attachment_picker_keeps_the_old_same_named_file_and_names_the_new_copy() {
    let (dirs, _store, mut rt) = window();
    let outside = dirs.0.join("notes.txt");
    std::fs::write(&outside, TEXT).unwrap();
    let work = dirs.0.join("work");
    std::fs::create_dir_all(work.join(".locust/attachments")).unwrap();
    std::fs::create_dir_all(work.join(".git/info")).unwrap();
    std::fs::write(work.join(".git/info/exclude"), "# Mine").unwrap();
    std::fs::write(work.join(".locust/attachments/notes.txt"), "Existing notes").unwrap();
    pick_in_composer(&mut rt, outside);
    assert_eq!(rt.state.attached, [".locust/attachments/notes-2.txt"]);
    assert_eq!(std::fs::read_to_string(work.join(".locust/attachments/notes.txt")).unwrap(), "Existing notes");
    assert_eq!(std::fs::read_to_string(work.join(".locust/attachments/notes-2.txt")).unwrap(), TEXT);
    assert_eq!(std::fs::read_to_string(work.join(".git/info/exclude")).unwrap(), "# Mine\n.locust/\n");
}

// case: names one file, and asks for it to be read
#[test]
fn text_attachment_picker_names_a_file_already_in_the_project_without_copying() {
    let (dirs, _store, mut rt) = window();
    let work = dirs.0.join("work");
    let inside = work.join("notes.txt");
    std::fs::write(&inside, TEXT).unwrap();
    pick_in_composer(&mut rt, inside);
    assert_eq!(rt.state.attached, ["notes.txt"]);
    assert!(!work.join(".locust/attachments").exists());
}

// No Electron it() for this clipboard boundary: main/index.ts:7147–7168 accepts non-empty bytes up to the limit.
#[test]
fn text_attachment_from_clipboard_at_the_limit_is_copied_as_bytes() {
    let (dirs, _store, mut rt) = window();
    let outside = dirs.0.join("limit.txt");
    std::fs::File::create(&outside).unwrap().set_len(CLIPBOARD_LIMIT).unwrap();
    click(&mut rt, "composer");
    rt.paste_content(rune::ClipboardContent::new("Not typed").with_files([outside]));
    rt.frame(0.0); // the drop or paste is delivered on the next frame
    pump(&mut rt, "attachment copy settles", |s| !s.attaching);
    settle(&mut rt);
    assert!(rt.state.draft.text.is_empty());
    assert_eq!(rt.state.attached, [".locust/attachments/limit.txt"]);
    assert_eq!(std::fs::metadata(dirs.0.join("work/.locust/attachments/limit.txt")).unwrap().len(), CLIPBOARD_LIMIT);
}

// Composer.tsx:1431–1437: a file paste is consumed only when the shown
// turn is not running. While it runs the text clipboard remains ordinary
// input, and Locust neither copies nor attaches the file to the next draft.
#[test]
fn file_paste_in_the_running_box_leaves_the_clipboard_text_alone() {
    for running in [false, true] {
        let (dirs, _store, mut rt) = window_without_browser_bridge("ask");
        let outside = dirs.0.join("paste.txt");
        std::fs::write(&outside, TEXT).unwrap();
        if running {
            rt.update(|s, _| {
                pages::show(s, pages::Page::Conversation);
                s.flight = Some(Flight {
                    teammate_id: s.teammates[0].id.clone(),
                    conversation_id: Some("paste-running".into()),
                    header: Some(s.teammates[0].clone()),
                    after_tip: None,
                    message: Some("Another turn is working.".into()),
                });
            });
            assert!(crate::composer_wiring::composer_running(&rt.state));
        }
        click(&mut rt, "composer");
        assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("composer") && e.focused));
        rt.paste_content(rune::ClipboardContent::new("clipboard words").with_files([outside]));
        rt.frame(0.0); // the drop or paste is delivered on the next frame
        pump(&mut rt, "attachment copy settles", |s| !s.attaching);
        settle(&mut rt);
        let copied = dirs.0.join("work/.locust/attachments/paste.txt");
        if running {
            assert!(rt.state.attached.is_empty());
            assert!(!copied.exists());
            assert_eq!(rt.state.draft.text, "clipboard words");
        } else {
            assert_eq!(rt.state.attached, [".locust/attachments/paste.txt"]);
            assert_eq!(std::fs::read_to_string(copied).unwrap(), TEXT);
            assert!(rt.state.draft.text.is_empty(), "the file press consumes the paste, not its text alias");
        }
    }
}

// Composer.tsx:1733–1773, 2274: the + is held while the copy goes on,
// not the text input. The host's reply wakes the window without another key.
#[test]
fn job211_text_attachment_copy_is_off_window_and_lands_on_its_draft() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    let (dirs, _store, mut rt) = window_without_browser_bridge("ask");
    let source = dirs.0.join("held.txt");
    std::fs::write(&source, TEXT).unwrap();
    let here = std::thread::current().id();
    let (started, observed) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    crate::composer_wiring::TEST_TEXT_ATTACHMENT.with(|slot| *slot.borrow_mut() = Some(Arc::new(move |folder, source, pasted| {
        let thread = std::thread::current().id();
        started.send((folder.to_owned(), source.to_owned(), pasted, thread)).unwrap();
        if thread == here { return Err("It waited on the window."); }
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        locust_core::attachments_for_run::take_text_attachment(folder, source, pasted)
    })));
    struct Reset;
    impl Drop for Reset { fn drop(&mut self) { crate::composer_wiring::TEST_TEXT_ATTACHMENT.with(|slot| slot.borrow_mut().take()); } }
    let _reset = Reset;
    let (wake, woke) = mpsc::channel();
    rt.state.waiting.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    click(&mut rt, "plus");
    click(&mut rt, "plus-attach");
    rt.resolve_file_dialog(Some(source.clone())).unwrap();
    rt.frame(0.016); // the dialog answer is queued for the next frame
    let (folder, path, pasted, worker) = observed.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(folder.canonicalize().unwrap(), dirs.0.join("work").canonicalize().unwrap());
    assert_eq!(path, source);
    assert!(!pasted);
    assert_ne!(worker, here);
    settle(&mut rt);
    click(&mut rt, "plus");
    assert!(rt.find("plus-attach").is_none());
    click(&mut rt, "composer");
    rt.key(rune::Key::Text("still typing".into()).into());
    settle(&mut rt);
    assert_eq!(rt.state.draft.text, "still typing");
    while woke.try_recv().is_ok() {}
    release.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("copy wakes the window");
    rt.update_if(|s, _| crate::composer_wiring::poll_text_attachments(s));
    settle(&mut rt);
    assert_eq!(rt.state.attached, [".locust/attachments/held.txt"]);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("held.txt")));
    assert_eq!(rt.state.draft.text, "still typing");
}

/// A held copy, a person who moves to a teammate working elsewhere, then the copy landing.
/// The files belong to the message they were picked for (Composer.tsx:1741–1773), and never to the one on screen.
fn boxed_window() -> (Dirs, Box<Runtime<State>>) {
    let (dirs, _store, rt) = window_without_browser_bridge("ask");
    (dirs, Box::new(rt))
}

fn moved_away_while_copying(replace_the_project: bool) -> (Dirs, Box<Runtime<State>>, Vec<String>) {
    use std::sync::{Arc, Mutex, mpsc};
    let (dirs, mut rt) = boxed_window();
    let root = dirs.0.clone();
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let pip = Teammate {
        id: "tm_pip".into(), name: "Pip".into(), folder: Some(elsewhere.to_string_lossy().into()), ..teammate(&root, "ask")
    };
    rt.update(|s, _| apply_team(s, vec![teammate(&root, "ask"), pip]));
    rt.update(|s, tx| select_teammate(s, "tm_codec", tx));
    settle(&mut rt);
    // This fixture compares a copied relative path to the remaining
    // whole-path intake. Pictures now use the checked copy as well, so a
    // non-picture sheet preserves the original two different path cases.
    let (text, sheet) = (root.join("kept.txt"), root.join("chart.csv"));
    std::fs::write(&text, TEXT).unwrap();
    std::fs::write(&sheet, b"not opened here").unwrap();
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    let stand_in: crate::composer_wiring::TestTextAttachment = Arc::new(move |folder, source, pasted| {
        held.lock().unwrap().recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        locust_core::attachments_for_run::take_text_attachment(folder, source, pasted)
    });
    crate::composer_wiring::TEST_TEXT_ATTACHMENT.with(|slot| *slot.borrow_mut() = Some(stand_in));
    rt.update(|s, _| crate::composer_wiring::attach_dropped_paths(s, &[text.clone(), sheet.clone()]));
    crate::composer_wiring::TEST_TEXT_ATTACHMENT.with(|slot| slot.borrow_mut().take());
    rt.update(|s, tx| select_teammate(s, "tm_pip", tx));
    settle(&mut rt);
    if replace_the_project {
        rt.update(|s, _| s.home.folder_path = Some(elsewhere.to_string_lossy().into_owned()));
    }
    release.send(()).unwrap();
    pump(&mut rt, "the held copy lands", |s| !s.attaching);
    settle(&mut rt);
    assert!(rt.state.attached.is_empty(), "nothing joins the message of the teammate on screen: {:?}", rt.state.attached);
    rt.update(|s, tx| select_teammate(s, "tm_codec", tx));
    settle(&mut rt);
    let whole = vec![".locust/attachments/kept.txt".to_owned(), sheet.to_string_lossy().into_owned()];
    (dirs, rt, whole)
}

#[test]
fn files_copied_while_another_teammate_is_on_screen_wait_with_their_own_message() {
    let (_dirs, rt, whole) = moved_away_while_copying(false);
    assert_eq!(rt.state.attached, whole);
    assert_eq!(rt.state.draft_return_note, None);
}

#[test]
fn a_relative_file_is_left_out_and_said_when_the_project_was_replaced_meanwhile() {
    let (_dirs, rt, whole) = moved_away_while_copying(true);
    assert_eq!(rt.state.attached, whole[1..], "a whole path still names the same file");
    assert_eq!(rt.state.draft_return_note.as_deref(), Some("Those files could not be attached. Your message is untouched."));
}

// Composer.tsx:2190–2218: the copied receipt rides on that tile, not on
// a path that merely happens to live in the attachments directory.
#[test]
fn job234_actual_copies_keep_the_fact_on_the_tile_and_the_name_yields() {
    let (dirs, _store, mut rt)=window_without_browser_bridge("ask");
    let work=dirs.0.join("work");
    let outside=dirs.0.join("a-very-long-made-up-attachment-filename-that-must-yield.txt");
    std::fs::write(&outside,TEXT).unwrap();
    let old=work.join(".locust/attachments/already-there.txt");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old,"old fixture").unwrap();
    pick_in_composer(&mut rt,old);
    assert!(!rt.elements().iter().any(|e|e.text.as_deref()==Some("copied in")));
    pick_in_composer(&mut rt,outside);
    let copy=rt.state.attached[1].clone();
    let nodes=rt.elements();
    let get=|key:&str|nodes.iter().find(|e|!e.exiting&&e.key.as_deref()==Some(key)).unwrap();
    let fact=get(&format!("attachment-copied-{copy}"));
    let tile=get(&format!("attachment-tile-{copy}"));
    let name=nodes.iter().find(|e|!e.exiting&&e.text.as_deref()==Some("copied in")).unwrap();
    let close=get(&format!("remove-attachment-{copy}"));
    let open=get(&format!("open-attachment-{copy}"));
    assert!(tile.rect[2]<=260.01);
    assert!(name.rect[0]+name.rect[2]<=close.rect[0]+0.5);
    assert!(fact.rect[2]>=name.rect[2]+10.0+4.0+4.0);
    assert_eq!(name.text_color,Some(crate::look::tokens(true).color("text-muted")));
    assert!(open.help.as_deref().unwrap().contains("copied into .locust/attachments so your teammate can read it"));
    assert!(close.label.as_deref().unwrap().contains("copied into the workspace"));
    // Replacing the shown project does not give a same-spelled path its
    // earlier receipt. Restore the real project before the remove press.
    let project=rt.state.home.folder_path.clone();
    let other=dirs.0.join("other-project");
    std::fs::create_dir_all(other.join(".locust/attachments")).unwrap();
    std::fs::write(other.join(&copy),"another fixture").unwrap();
    rt.update(|s,_|s.home.folder_path=Some(other.to_string_lossy().into_owned()));
    settle(&mut rt);
    assert!(!rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref()==Some(&format!("attachment-copied-{copy}"))));
    rt.update(|s,_|s.home.folder_path=project);
    settle(&mut rt);
    assert!(rt.find(&format!("attachment-copied-{copy}")).is_some());
    click(&mut rt,&format!("remove-attachment-{copy}"));
    settle(&mut rt);
    assert_eq!(rt.state.attached,[".locust/attachments/already-there.txt"]);
    assert!(!rt.elements().iter().any(|e|!e.exiting&&e.text.as_deref()==Some("copied in")));
}

// The picture copy added in Job250 B1 uses the same addressed placement as
// text. Both real drop files must retain their captured folder even when a
// different teammate is drawn before either worker answer can land.
fn two_images_drop_while_moving(replace_project:bool) {
    use std::sync::{Arc,Mutex,mpsc};
    use std::time::Duration;
    let (dirs,mut rt)=boxed_window();
    let root=dirs.0.clone();let elsewhere=root.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let pip=Teammate{id:"tm_pip".into(),name:"Pip".into(),folder:Some(elsewhere.to_string_lossy().into()),..teammate(&root,"ask")};
    rt.update(|s,_|apply_team(s,vec![teammate(&root,"ask"),pip]));
    rt.update(|s,tx|select_teammate(s,"tm_codec",tx));settle(&mut rt);
    let paths=[root.join("first.png"),root.join("second.png")];
    for (i,path) in paths.iter().enumerate() {
        ::image::RgbaImage::from_pixel(3,2,::image::Rgba([210,20+i as u8,60,255])).save(path).unwrap();
    }
    let (entered,starts)=mpsc::channel();
    let (release,held)=mpsc::channel::<()>();let held=Mutex::new(held);
    let stand_in:crate::composer_wiring::TestTextAttachment=Arc::new(move|folder,source,pasted|{
        entered.send((folder.to_owned(),source.to_owned(),pasted)).unwrap();
        held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        locust_core::attachments_for_run::take_text_attachment(folder,source,pasted)
    });
    struct Reset;
    impl Drop for Reset{fn drop(&mut self){crate::composer_wiring::TEST_TEXT_ATTACHMENT.with(|slot|{slot.borrow_mut().take();});}}
    let _reset=Reset;
    crate::composer_wiring::TEST_TEXT_ATTACHMENT.with(|slot|*slot.borrow_mut()=Some(stand_in));
    click(&mut rt,"composer");
    rt.drop_files(paths.to_vec(),rt.find("composer"));rt.frame(0.016);
    let (folder,source,pasted)=starts.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(folder.canonicalize().unwrap(),root.join("work").canonicalize().unwrap());
    assert_eq!(source,paths[0]);assert!(!pasted);
    rt.update(|s,tx|select_teammate(s,"tm_pip",tx));settle(&mut rt);
    if replace_project {rt.update(|s,_|s.home.folder_path=Some(elsewhere.to_string_lossy().into_owned()));}
    release.send(()).unwrap();
    let (folder,source,pasted)=starts.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(folder.canonicalize().unwrap(),root.join("work").canonicalize().unwrap());
    assert_eq!(source,paths[1]);assert!(!pasted);
    release.send(()).unwrap();
    pump(&mut rt,"both held pictures report",|s|!s.attaching);settle(&mut rt);
    assert!(rt.state.attached.is_empty(),"neither picture follows the new teammate");
    rt.update(|s,tx|select_teammate(s,"tm_codec",tx));settle(&mut rt);
    let expected=[".locust/attachments/first.png",".locust/attachments/second.png"];
    for (name,source) in expected.iter().zip(&paths) {
        assert_eq!(std::fs::read(root.join("work").join(name)).unwrap(),std::fs::read(source).unwrap());
        assert!(!elsewhere.join(name).exists(),"the other project never gets the picture");
    }
    if replace_project {
        assert!(rt.state.attached.is_empty(),"the two old relative names cannot be retargeted");
        assert_eq!(rt.state.draft_return_note.as_deref(),Some("Those files could not be attached. Your message is untouched."));
    } else {
        assert_eq!(rt.state.attached,expected);
        assert_eq!(rt.state.draft_return_note,None);
        for name in expected {assert!(rt.find(&format!("attachment-tile-{name}")).is_some());}
    }
}

#[test]
fn job250_dropped_images_wait_with_their_own_conversation() {two_images_drop_while_moving(false);}
#[test]
fn job250_dropped_images_cannot_name_the_replacement_project() {two_images_drop_while_moving(true);}
