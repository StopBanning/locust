use super::*;
use rune::{Env, Runtime};
use std::path::{Path, PathBuf};

const PATCH: &str = "diff --git a/same.txt b/same.txt\n--- a/same.txt\n+++ b/same.txt\n@@ -1 +1 @@\n-old ledger line\n+second column recorded change\n";
const FILE: &str = "/edit/file/0";
const OPEN: &str = "/edit/file/0/view";
const REVEAL: &str = "/edit/file/0/reveal";

thread_local! {
    static REVEALS: std::cell::RefCell<Option<Vec<PathBuf>>> = const { std::cell::RefCell::new(None) };
}

pub(super) fn capture_reveal(path: &Path) -> bool {
    REVEALS.with_borrow_mut(|targets| {
        if let Some(targets) = targets {
            targets.push(path.to_owned());
            true
        } else {
            false
        }
    })
}

struct Fixture {
    folder: PathBuf,
    worktree: PathBuf,
    compare: String,
    store: locust_core::compare::CompareStore,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        REVEALS.with_borrow_mut(|targets| *targets = None);
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn window_state() -> (Fixture, State) {
    use locust_core::activity_entries::Patch;
    let folder = std::env::temp_dir().join(format!("locust-column-worktree-{}", locust_core::invariants::unique_nanos()));
    let conversation = folder.join("conversation");
    std::fs::create_dir_all(&conversation).unwrap();
    std::fs::write(conversation.join("same.txt"), "not this conversation's file").unwrap();
    std::fs::create_dir_all(folder.join("electron/mission-ledger")).unwrap();
    let data = crate::store::Store::new(folder.join("native"), folder.join("electron")).unwrap();
    let store = locust_core::compare::CompareStore::from_store(&data).unwrap();
    let compare = store.create(CreateCompareInput {
        teammate_id: None, prompt: "Change the file".into(),
        routes: vec![CompareRoute::new("codex", "model-one"), CompareRoute::new("codex", "model-two")],
        changes: true, changes_in: Some(ChangesIn::Copy), blind: false, base: None, rerun_of: None,
    }).unwrap().compare_id;
    store.add_turn(&compare, CompareSlotId::A, "first").unwrap();
    store.add_turn(&compare, CompareSlotId::B, "second").unwrap();
    let copies = compare_root(&data);
    let first = copies.join(format!("{compare}-a"));
    let worktree = copies.join(format!("{compare}-b"));
    for (path, text) in [(&first, "not the first column"), (&worktree, "the second column's current words")] {
        std::fs::create_dir_all(path).unwrap();
        std::fs::write(path.join("same.txt"), text).unwrap();
    }
    let mut s = State::default();
    s.demo = true;
    s.data = Some(data);
    s.home.folder_path = Some(conversation.to_string_lossy().into_owned());
    s.teammates.push(Teammate {
        id: "selected".into(), name: "Selected member".into(), role: "Teammate".into(),
        runtime: Some("codex".into()), model: None, account: None, busy: false,
        runs_in: "ask".into(), folder: Some(conversation.to_string_lossy().into_owned()),
    });
    s.conversations.insert("selected".into(), Default::default());
    s.compare.compares = vec![store.get(&compare).unwrap().unwrap()];
    for (id, cwd) in [("first", first), ("second", worktree.clone())] {
        let mut items = Vec::new();
        if id == "second" {
            items.push(ledger::Item::Tool {
                name: "edit_file".into(), status: ledger::Status::Done, summary: "same.txt".into(),
                detail: Box::new(ledger::ToolDetail {
                    id: "edit".into(), finished: true,
                    patch: Some(Patch { text: PATCH.into(), added: 1, removed: 1, truncated: false }),
                    ..Default::default()
                }),
            });
        }
        items.push(ledger::Item::Assistant { item_id: id.into(), text: "Finished the work.".into(), r#final: true });
        s.compare.snapshots.insert(id.into(), ledger::Snapshot {
            items, tip: id.into(),
            turn_metas: vec![ledger::Metadata { mission_id: id.into(), cwd: Some(cwd.to_string_lossy().into_owned()), ..Default::default() }],
            ..Default::default()
        });
    }
    crate::pages::show(&mut s, crate::pages::Page::Compare);
    s.compare.active_id = Some(compare.clone());
    (Fixture { folder, worktree: worktree.canonicalize().unwrap(), compare, store }, s)
}

fn window() -> (Fixture, Box<Runtime<State>>) {
    let (fixture,s)=window_state();
    let mut rt = Box::new(Runtime::new(s, crate::view, (1450.0, 1350.0), Env::new(true, 1.0)));
    settle(&mut rt);
    (fixture, rt)
}

fn settle(rt: &mut Runtime<State>) {
    rt.frame(0.05);
    rt.settle_all();
    rt.frame(0.05);
}

fn key(rt: &Runtime<State>, suffix: &str) -> Option<String> {
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.key)
        .find(|key| key.ends_with(suffix))
}

fn press(rt: &mut Runtime<State>, action: &str) {
    let (x, y) = rt.find(action).unwrap_or_else(|| panic!("missing {action}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn open_activity(rt: &mut Runtime<State>) {
    let fold = key(rt, "/group/edit").filter(|k| k.starts_with("fold/"))
        .or_else(|| rt.elements().into_iter().filter_map(|e| e.key)
            .find(|k| k.starts_with("fold/") && k.ends_with("/group/edit")))
        .expect("the second comparison cell shows its recorded activity before its reply");
    press(rt, &fold);
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:436–448 — the second result's details and Open stay with that column.
#[test]
fn job183_a46_an_open_in_the_second_column_uses_its_own_worktree() {
    let (f, mut rt) = window();
    open_activity(&mut rt);
    let file = key(&rt, FILE).expect("a disclosed file row");
    // DiffView.tsx paints changed words as spans in the same code line. Read the
    // line's words in paint order rather than insisting on a single text node.
    let painted = |rt: &Runtime<State>| rt.elements().into_iter().filter(|e| !e.exiting)
        .filter_map(|e| e.text).collect::<String>();
    if !painted(&rt).contains("second column recorded change") {
        press(&mut rt, &file);
    }
    let words = painted(&rt);
    assert!(words.contains("second column recorded change"),
        "the result's diff says what this turn recorded, not the conversation's current disk text: {words}");
    let open = key(&rt, OPEN).expect("Open for the checked column file");
    press(&mut rt, &open);
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
    rt.frame(0.016);
    assert_eq!(rt.state.file_view_folder.as_ref(), Some(&f.worktree));
    assert!(rt.find("file-reader").is_some(), "the real viewer mounts beside Compare");
    assert_eq!(rt.state.file_view.as_ref().and_then(|(_, text)| text.as_deref().ok()), Some("the second column's current words"));
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:443–444 and ActivityCard.tsx's file row reveal.
#[test]
fn job183_a46_show_reaches_the_file_manager_with_the_columns_path() {
    let (f, mut rt) = window();
    REVEALS.with_borrow_mut(|targets| *targets = Some(Vec::new()));
    open_activity(&mut rt);
    let reveal = key(&rt, REVEAL).expect("Show for the checked column file");
    press(&mut rt, &reveal);
    assert_eq!(REVEALS.with_borrow(|targets| targets.clone().unwrap()), [f.worktree.join("same.txt")]);
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:411–418 — never resolve a removed copy against the retained workspace.
#[test]
fn job183_a46_a_removed_or_kept_away_copy_cannot_open_a_stale_action() {
    let (f, mut rt) = window();
    open_activity(&mut rt);
    let open = key(&rt, OPEN).expect("Open was available from the second worktree");
    f.store.keep(&f.compare, CompareSlotId::A, None).unwrap();
    // Keep is already saved on disk, but the mounted view is still the one that offered Open.
    press(&mut rt, &open);
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
    rt.frame(0.016);
    assert!(rt.state.file_view.is_none(), "a stale control cannot open a file from a dropped column");
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:443–444 plus main/index.ts's on-disk boundary.
#[cfg(unix)]
#[test]
fn job183_a46_a_link_outside_the_column_is_not_opened_or_revealed() {
    let (f, mut rt) = window();
    REVEALS.with_borrow_mut(|targets| *targets = Some(Vec::new()));
    open_activity(&mut rt);
    let open = key(&rt, OPEN).unwrap();
    let reveal = key(&rt, REVEAL).unwrap();
    let member = f.worktree.join("same.txt");
    std::fs::remove_file(&member).unwrap();
    std::os::unix::fs::symlink(f.folder.join("conversation/same.txt"), &member).unwrap();
    press(&mut rt, &open);
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
    rt.frame(0.016);
    press(&mut rt, &reveal);
    assert!(rt.state.file_view.is_none(), "the old Open cannot follow a replacement link out of the worktree");
    assert!(REVEALS.with_borrow(|targets| targets.as_ref().unwrap().is_empty()));
}

// case: apps/desktop/src/renderer/src/components/CompareView.tsx:411–418 — when a copy is gone, its old path cannot read another workspace.
#[test]
fn job183_a46_deleting_a_copy_does_not_fall_back_to_the_conversation() {
    let (f, mut rt) = window();
    open_activity(&mut rt);
    let open = key(&rt, OPEN).expect("Open was available before the copy disappeared");
    std::fs::remove_dir_all(&f.worktree).unwrap();
    press(&mut rt, &open);
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
    rt.frame(0.016);
    assert!(rt.state.file_view.is_none());
}

// case: apps/desktop/src/renderer/src/App.tsx:2326–2335,11169–11178 — a missing file in a retained workspace has a viewer refusal.
#[test]
fn job183_a46_only_the_missing_file_gets_a_refusal_in_the_retained_column() {
    let (f, mut rt) = window();
    open_activity(&mut rt);
    let open = key(&rt, OPEN).expect("the second column's Open");
    std::fs::remove_file(f.worktree.join("same.txt")).unwrap();
    press(&mut rt, &open);
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
    rt.frame(0.016);
    assert_eq!(rt.state.file_view_folder.as_ref(), Some(&f.worktree));
    assert!(rt.find("file-reader/refused").is_some());
    assert_eq!(rt.state.file_view.as_ref().and_then(|(_, result)| result.as_ref().err()).map(String::as_str),
        Some(locust_core::text_files::NOT_THERE));
}

// case: ActivityCard.tsx:65–72,629–634 — Copy reads the column at the press and explains an absent file.
#[test]
fn job183b_copy_refuses_a_file_or_worktree_removed_after_the_row_was_drawn() {
    for remove_worktree in [false, true] {
        let (f, mut rt) = window();
        open_activity(&mut rt);
        let copy = key(&rt, "/edit/file/0/copy").expect("the second column's whole-file Copy");
        let clipboard = rune::clipboard::memory();
        clipboard.set_text("already on clipboard");
        rt.use_clipboard(&clipboard);
        // The same-named conversation file and first column's file still exist.
        press(&mut rt, &copy);
        assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("the second column's current words"));
        clipboard.set_text("already on clipboard");
        if remove_worktree {
            std::fs::remove_dir_all(&f.worktree).unwrap();
        } else {
            std::fs::remove_file(f.worktree.join("same.txt")).unwrap();
        }
        press(&mut rt, &copy);
        assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("already on clipboard"));
        let elements = rt.elements();
        let button = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(copy.as_str())).unwrap();
        assert_eq!(button.help.as_deref(), Some(locust_core::text_files::NOT_THERE),
            "the stale Copy explains why it copied nothing (removed worktree: {remove_worktree})");
        assert!(elements.iter().any(|e| !e.exiting && e.text.as_deref() == Some("Not copied")));
    }
}

// case: CompareView.tsx:443–444; ActivityCard.tsx:657; DiffView.tsx:53–68,322–345 — pass the column's workspace with the recorded diff.
#[test]
fn job183b_the_mounted_diff_receives_the_second_columns_recorded_folder() {
    let (f, mut rt) = window();
    crate::review_changes::COLUMN_DIFF_FOLDERS.with_borrow_mut(|capture| *capture = Some(Vec::new()));
    open_activity(&mut rt);
    let recorded = crate::review_changes::COLUMN_DIFF_FOLDERS.with_borrow_mut(|capture| capture.take().unwrap());
    assert!(!recorded.is_empty(), "the opened fold must mount the real diff");
    for (path, folder) in recorded {
        assert_eq!(path, "same.txt");
        assert_eq!(folder.and_then(|p| p.canonicalize().ok()), Some(f.worktree.clone()),
            "the diff receives the column's workspace, not the selected conversation's or no workspace");
    }
    let words: String = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    assert!(words.contains("second column recorded change"));
    assert!(!words.contains("not this conversation's file"));
}

// ThreadItems.tsx:85-94: a compared reply's link names its site as a reply in the thread does.
#[test]
fn a_compared_replys_link_shows_its_host_in_the_line() {
    let (_f, mut rt) = window();
    rt.update(|s, _| {
        for item in &mut s.compare.snapshots.get_mut("second").unwrap().items {
            if let ledger::Item::Assistant { text, .. } = item {
                *text = "Read [his essay](https://www.example.com/x) first.".into();
            }
        }
    });
    settle(&mut rt);
    let words = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
    assert!(words.contains("his essay (example.com) first."), "{words}");
}

// ActivityCard.tsx:570,1108 and CompareView.tsx:431–449: the file menu belongs to
// the column that ran the call, not the conversation behind the comparison.
#[test]
fn job206_activity_file_menu_copies_the_second_columns_path_and_rejects_a_removed_copy() {
    let (f, mut rt) = window();
    open_activity(&mut rt);
    let file = key(&rt, FILE).expect("disclosed file");
    let open_menu = |rt: &mut Runtime<State>| {
        let (x, y) = rt.find(&file).expect("actual file disclosure");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(rt);
        assert_eq!(rt.state.row_menu.as_ref().map(|m| m.title.as_str()), Some("same.txt"));
    };
    let menu_key = |rt: &Runtime<State>, label: &str| rt.elements().into_iter()
        .find(|e| !e.exiting && e.role == "menuitem" && e.label.as_deref() == Some(label))
        .and_then(|e| e.key).expect("drawn menu choice");
    open_menu(&mut rt);
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    let copy_path = menu_key(&rt, "Copy path");
    press(&mut rt, &copy_path);
    for _ in 0..8 { rt.frame(0.016); }
    let copied = board.text().expect("path copied").to_string();
    assert_eq!(Path::new(&copied).canonicalize().unwrap(), f.worktree.join("same.txt"));
    open_menu(&mut rt);
    let attach = menu_key(&rt, "Add to my next message");
    f.store.keep(&f.compare, CompareSlotId::A, None).unwrap();
    press(&mut rt, &attach);
    assert!(rt.state.attached.is_empty(), "the retained menu cannot act on a copy that was kept away");
}

/// The box is there with no conversation behind the comparison too, nobody's, so the menu still offers it (file-menu.ts
/// `fileMenuChoices` asks only whether the file is in the folder).
#[test]
fn a_columns_file_menu_offers_the_next_message_with_or_without_a_conversation() {
    let (_f, mut rt) = window();
    open_activity(&mut rt);
    for conversation in [true, false] {
        if !conversation {
            rt.update(|s, _| { s.row_menu = None; s.ledger = None; s.teammates.clear(); });
            settle(&mut rt);
        }
        assert!(crate::composer_wiring::conversation_draft_key(&rt.state).is_some());
        let file = key(&rt, FILE).expect("disclosed file");
        let (x, y) = rt.find(&file).expect("actual file disclosure");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        settle(&mut rt);
        let menu = rt.state.row_menu.as_ref().expect("the file's menu");
        assert!(menu.items.iter().any(|item| item.label == "Add to my next message"), "behind it a conversation: {conversation}");
    }
}

// CompareView.tsx:436–448: the column viewer resolves its picture in
// the recorded copy. The first proof reads the durable comparison on a
// worker, and a column kept away while that proof waits has no picture.
#[test]
fn job217_a_first_comparison_picture_uses_the_columns_copy_and_checks_a_late_keep() {
    for scenario in ["accepted", "kept-away", "other-comparison"] {
        let kept_away = scenario == "kept-away";
        let (f, mut rt) = window();
        let name = "chart.png";
        ::image::RgbaImage::from_pixel(17, 8, ::image::Rgba([32, 123, 200, 255])).save(f.worktree.join(name)).unwrap();
        ::image::RgbaImage::from_pixel(4, 2, ::image::Rgba([232, 23, 20, 255])).save(f.folder.join("conversation").join(name)).unwrap();
        let (wake, woke) = std::sync::mpsc::channel();
        let waker: Waker = Arc::new(move || { let _ = wake.send(()); });
        let caller = std::thread::current().id();
        let (entered, starts) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel();
        let compare = &f.compare;
        let root = &f.worktree;
        let mut column = None;
        rt.update(|s,_| {
            s.image_cache = Some(Arc::new(rune::ImageCache::new(waker.clone())));
            crate::step_pictures::set_waker(s, waker);
            crate::step_pictures::hold_first_for_test(s, move || {
                let thread = std::thread::current().id(); entered.send(thread).unwrap();
                if thread != caller { held.recv_timeout(Duration::from_secs(30)).unwrap(); }
            });
            let c = s.compare.compares.iter().find(|c| c.compare_id == *compare).unwrap();
            let slot = c.slots.iter().find(|slot| slot.slot == CompareSlotId::B).unwrap();
            let drawn = ColumnFiles::drawn(s, c, slot, "second", s.compare.snapshots.get("second").unwrap());
            crate::reply_actions::install_view(s, crate::reply_actions::FileTarget { path: name.into(), start: 0, end: 0 }, Ok(String::new()), Some(root));
            s.compare.file_column = Some(drawn.clone());
            column = Some(drawn);
        });
        rt.frame(0.0);
        assert_ne!(starts.recv_timeout(Duration::from_secs(30)).unwrap(), caller);
        assert!(rt.find("viewer-picture:chart.png").is_none());
        if scenario == "other-comparison" {
            rt.update(|s,_| { s.compare.active_id = None; });
            rt.update_if(|s,_| crate::step_pictures::poll_changed(s, 1.0));
            assert!(!crate::step_pictures::column_reader_for_test(&rt.state, column.as_ref().unwrap(), name),
                "retire the held column's worker as soon as its old comparison leaves the window");
            release.send(()).unwrap();
            rt.frame(0.0);
            assert!(rt.find("viewer-picture:chart.png").is_none());
            continue;
        }
        if kept_away {
            // The view has not yet read the changed durable comparison;
            // only the worker's actual authority can catch this.
            f.store.keep(&f.compare, CompareSlotId::A, None).unwrap();
        }
        while woke.try_recv().is_ok() {}
        release.send(()).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            rt.update_if(|s,_| crate::step_pictures::poll_changed(s, 1.0));
            rt.frame(0.016);
            // A receipt can land during either that poll or its frame.
            // The transient return value of the poll is not its proof.
            let receipt = crate::step_pictures::column_receipt_for_test(&rt.state, column.as_ref().unwrap(), name);
            if kept_away && receipt.is_some() { break; }
            assert_ne!(receipt, Some(false), "the accepted column's own copy must pass its recorded authority");
            if !kept_away && rt.find("viewer-picture:chart.png").is_some() { break; }
            woke.recv_timeout(until.saturating_duration_since(std::time::Instant::now()))
                .unwrap_or_else(|_| panic!("the column's picture wakes the window ({scenario}, receipt {receipt:?}, viewer {:?})",
                    rt.state.file_view.as_ref().map(|(target, _)| &target.path)));
        }
        if kept_away {
            assert!(rt.find("viewer-picture:chart.png").is_none());
            assert_eq!(crate::step_pictures::column_receipt_for_test(&rt.state, column.as_ref().unwrap(), name), Some(false),
                "the actual worker refused the retained old column, rather than leaving a decoder in flight");
            assert!(crate::step_pictures::column_picture(&rt.state, column.as_ref().unwrap(), name).is_none());
        } else {
            assert!(rt.find("viewer-picture:chart.png").is_some());
            assert_eq!(crate::step_pictures::column_picture(&rt.state, column.as_ref().unwrap(), name).unwrap().size(), Some([17,8]));
            // The teammate writes the picture again: the column shows the new one, not the one it first read.
            ::image::RgbaImage::from_pixel(9, 5, ::image::Rgba([20, 200, 90, 255])).save(f.worktree.join(name)).unwrap();
            let mut now = 2.0;
            loop {
                rt.update_if(|s,_| crate::step_pictures::poll_changed(s, now));
                rt.frame(0.016);
                now += 1.0;
                let shown = crate::step_pictures::column_picture(&rt.state, column.as_ref().unwrap(), name).and_then(|picture| picture.size());
                if shown == Some([9,5]) { break; }
                assert!(std::time::Instant::now() < until, "the rewritten picture never replaced the first: {shown:?}");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

/// A comparison with no copies works in the folder its turn recorded. A column drawn before that record changed, or before
/// it was lost, opens nothing: neither the old folder nor another one is a guess worth making.
#[test]
fn a_column_without_a_copy_opens_only_the_folder_its_turn_still_records() {
    let (f, mut rt) = window();
    let s = &mut rt.state;
    let compare = f.store.create(CreateCompareInput {
        teammate_id: None, prompt: "Explain the file".into(),
        routes: vec![CompareRoute::new("codex", "model-one"), CompareRoute::new("codex", "model-two")],
        changes: false, changes_in: None, blind: false, base: None, rerun_of: None,
    }).unwrap().compare_id;
    f.store.add_turn(&compare, CompareSlotId::A, "asked").unwrap();
    s.compare.compares.push(f.store.get(&compare).unwrap().unwrap());
    s.compare.active_id = Some(compare.clone());
    let recorded = |cwd: Option<&Path>| ledger::Snapshot {
        tip: "asked".into(),
        turn_metas: vec![ledger::Metadata { mission_id: "asked".into(), cwd: cwd.map(|p| p.to_string_lossy().into_owned()), ..Default::default() }],
        ..Default::default()
    };
    let here = f.folder.join("conversation");
    s.compare.snapshots.insert("asked".into(), recorded(Some(&here)));
    let c = s.compare.compares.iter().find(|c| c.compare_id == compare).unwrap();
    let slot = c.slots.iter().find(|slot| slot.slot == CompareSlotId::A).unwrap();
    let column = ColumnFiles::drawn(s, c, slot, "asked", &s.compare.snapshots["asked"]);
    assert_eq!(column.current_folder(s), Some(here.canonicalize().unwrap()));
    assert_eq!(column.file_for_copy(s, "same.txt"), Ok(here.canonicalize().unwrap().join("same.txt")));
    for changed in [Some(f.worktree.as_path()), None] {
        s.compare.snapshots.insert("asked".into(), recorded(changed));
        assert_eq!(column.current_folder(s), None, "{changed:?}");
        assert_eq!(column.file_for_copy(s, "same.txt"), Err(None));
    }
}

// CompareView.tsx:443–444, ColouredCode.tsx:12–30: a compared reply
// also stays plain as it streams, and settles the same block into ink.
#[test]
fn job239_compare_fence_changes_ink_when_its_own_turn_settles() {
    let (_fixture, mut s)=window_state();
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let source="const chosen = sum([4, 8]);";
    let change=|s:&mut State,live:bool|{
        let snap=s.compare.snapshots.get_mut("second").unwrap();
        snap.running=live;
        for item in &mut snap.items {
            if let ledger::Item::Assistant {text,r#final,..}=item {
                *text=format!("```typescript\n{source}\n```").into();
                *r#final=!live;
            }
        }
    };
    change(&mut s,true);
    let mut rt=Box::new(Runtime::with_text(s,crate::view,(1450.0,1350.0),Env::new(true,1.0),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    settle(&mut rt);
    let paint=|rt:&Runtime<State>|{
        let [x,y,w,h]=rt.elements().into_iter().find(|e|!e.exiting&&e.text.as_deref().is_some_and(|t|t.trim_end()==source))
            .expect("the compared code line").rect;
        let mut glyphs:Vec<_>=rt.instances.iter().filter(|i|i.params[1]==rune::render::KIND_GLYPH
            &&i.rect[0]+i.rect[2]*0.5>=x&&i.rect[0]+i.rect[2]*0.5<x+w
            &&i.rect[1]+i.rect[3]*0.5>=y&&i.rect[1]+i.rect[3]*0.5<y+h).collect();
        glyphs.sort_by(|a,b|a.rect[0].total_cmp(&b.rect[0]));
        assert_eq!(glyphs.len(),source.chars().filter(|c|!c.is_whitespace()).count());
        glyphs.into_iter().map(|i|i.fill).collect::<Vec<_>>()
    };
    let colour=|actual:&[[f32;4]],token:&str|{
        let expected=crate::look::tokens(true).color(token);
        let inks=[expected.premul(1.0),expected.premul_srgb(1.0)];
        assert!(actual.iter().all(|got|inks.iter().any(|want|want.iter().zip(got).all(|(a,b)|(a-b).abs()<2e-3))),
            "{token}: {actual:?}");
    };
    colour(&paint(&rt),"text-secondary");
    rt.update(|s,_|change(s,false));settle(&mut rt);
    colour(&paint(&rt)[..5],"violet-text");
    rt.update(|s,_|change(s,true));settle(&mut rt);
    colour(&paint(&rt),"text-secondary");
}

// A reply-controlled link is no longer followed even when its target
// happens to be another file in the same approved worktree.
#[cfg(unix)]
#[test]
fn job250_column_open_and_show_refuse_an_inside_replacement_link(){
    let (f,mut rt)=window();
    REVEALS.with_borrow_mut(|targets|*targets=Some(Vec::new()));
    open_activity(&mut rt);
    let open=key(&rt,OPEN).unwrap();let reveal=key(&rt,REVEAL).unwrap();
    let member=f.worktree.join("same.txt");
    std::fs::write(f.worktree.join("other.txt"),"inside the same copy").unwrap();
    std::fs::remove_file(&member).unwrap();
    std::os::unix::fs::symlink(f.worktree.join("other.txt"),&member).unwrap();
    press(&mut rt,&open);
    rt.update(|s,_|crate::reply_actions::wait_for_file_open_test(s));rt.frame(0.016);
    press(&mut rt,&reveal);
    assert!(rt.state.file_view.is_none());
    assert!(REVEALS.with_borrow(|targets|targets.as_ref().unwrap().is_empty()));
    assert_eq!(std::fs::read_to_string(f.worktree.join("other.txt")).unwrap(),"inside the same copy");
}
