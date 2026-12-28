//! Row 50 of Colin's 28 Nov look: the conversation header's buttons, drawn in the whole window, as Electron's.
//!
//! No Electron test file pins the whole row: App.tsx 0.797 (`App.tsx:10358-10449`) decides it, and Electron's drive
//! `_tools/drive-the-header-is-a-row-of-icons.mjs:70-73` reads it in a real window ("in Claude Code's order, the menu
//! last"). So these measure the Rust header against that code: Activity, Terminal, Changes, Browser, the folder, then
//! More; no clock (Electron reads the terminal back on its own, App.tsx:7639-7667, carried in terminal_comes_back_tests.rs);
//! Ask on the side is an entry in More (App.tsx:8836-8844), not an icon; the folder opens in the file manager
//! (App.tsx:10417-10430, main/index.ts:6554-6565).
use super::*;
use rune::{Env, Runtime};

/// A folder of this test's own, removed when it goes.
struct Shop(std::path::PathBuf);
impl Shop {
    fn new(tag: &str) -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!("locust-header-shop-{tag}-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        Shop(dir)
    }
    fn path(&self) -> &std::path::Path {
        &self.0
    }
}
impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A settled Claude Code conversation on screen, with `folder` open in the chat box (Electron's `workspacePath`).
fn window(folder: Option<&std::path::Path>) -> Runtime<State> {
    let mut s = State::default();
    let header = Teammate { id: "tm".into(), name: "Codec".into(), role: "Custom".into(), model: None, runtime: Some("claude".into()), folder: None, runs_in: "ask".into(), account: None, busy: false };
    s.teammates.push(header.clone());
    s.conversations.insert("tm".into(), Default::default());
    s.home.folder_path = folder.map(|f| f.display().to_string());
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header,
        conversation: Conversation { conversation_id: Some("mission_1".into()), turns: Vec::new() },
        items: vec![
            ledger::Item::User("Check the migration.".into()),
            ledger::Item::Assistant { item_id: "a1".into(), text: "The migration is fine.".into(), r#final: true },
        ],
        dir: std::path::PathBuf::new(),
        worker: None,
        snapshot: ledger::Snapshot { turn_metas: vec![ledger::Metadata { mission_id: "mission_1".into(), ..Default::default() }], ..Default::default() },
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    let mut rt = Runtime::new(s, crate::view, (1400.0, 900.0), Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..5 {
        rt.frame(0.05);
    }
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

/// The header's buttons from Activity to More, left to right, by the names a screen reader hears: every button whose
/// middle is on the More button's line and that starts at or after Activity.
fn header_buttons(rt: &Runtime<State>) -> Vec<String> {
    let elements = rt.elements();
    let more = elements.iter().find(|e| e.key.as_deref() == Some("thread-header-more")).expect("More is drawn");
    let line = more.rect[1] + more.rect[3] / 2.0;
    let activity = elements.iter().find(|e| e.role == "button" && e.label.as_deref() == Some("Activity")).expect("Activity is drawn");
    let mut buttons: Vec<_> = elements
        .iter()
        .filter(|e| e.role == "button" && !e.exiting && e.rect[0] >= activity.rect[0] && (e.rect[1] + e.rect[3] / 2.0 - line).abs() < 4.0)
        .filter_map(|e| Some((e.rect[0], e.label.clone()?)))
        .collect();
    buttons.sort_by(|a, b| a.0.total_cmp(&b.0));
    buttons.dedup_by(|a, b| a.1 == b.1);
    buttons.into_iter().map(|(_, label)| label).collect()
}

fn opened() -> Vec<std::path::PathBuf> {
    crate::header_menu::OPENED_FOLDERS.with(|o| o.lock().unwrap().clone())
}

// The two existing receipt checks now wait for the real opener's worker
// answer, rather than relying on synchronous file-manager completion.
fn await_folder_open(rt: &mut Runtime<State>) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while rt.state.folder_open.busy {
        assert!(std::time::Instant::now() < until, "the folder-open answer never landed");
        rt.update_if(|s, _| crate::header_menu::poll_folder_open(s));
        std::thread::yield_now();
    }
    rt.frame(0.05);
}

// Measured against App.tsx 0.797 and the drive's "in Claude Code's order, the menu last": Activity, Terminal, Browser,
// the folder, then More (the opened folder here is confirmed not to be a repository), and no clock and no chat icon among them.
#[test]
fn the_header_is_activity_terminal_browser_the_folder_and_more_in_claude_codes_order() {
    let shop = Shop::new("order");
    let mut rt = window(Some(shop.path()));
    // App.tsx:7197,10398: Changes is absent only after this folder returns
    // repository=false. This fixture exercises the confirmed non-repo row.
    rt.update(|s, _| s.changes_repo = Some((shop.path().to_path_buf(), false)));
    for _ in 0..5 { rt.frame(0.05); }
    let name = locust_core::folders::folder_name(&shop.path().display().to_string());
    assert_eq!(
        header_buttons(&rt),
        ["Activity", "Terminal", "Browser", &format!("Open {name} in the file manager"), "More actions"],
        "Electron's row: no clock (the terminal comes back on its own) and no Ask on the side icon (it is in More)"
    );
}

// Measured against App.tsx:10417-10430: drawn only while a folder is open (`workspacePath !== undefined`).
#[test]
fn the_folder_button_is_drawn_only_while_a_folder_is_open() {
    let rt = window(None);
    assert!(rt.find("thread-header-folder").is_none());
    assert_eq!(header_buttons(&rt), ["Activity", "Terminal", "Browser", "More actions"]);
}

// Measured against App.tsx:10419-10429: named "Open <the folder's name> in the file manager", its hover "Open the folder:
// <path>", and a press hands the folder to the file manager (main/index.ts `shell.openPath(workspacePath)`).
#[test]
fn the_folder_button_names_the_folder_and_opens_it_in_the_file_manager() {
    let shop = Shop::new("opens");
    let path = shop.path().display().to_string();
    let mut rt = window(Some(shop.path()));
    let button = rt.elements().into_iter().find(|e| e.role == "button" && e.label.as_deref().is_some_and(|l| l.ends_with(" in the file manager"))).expect("the folder button");
    let name = locust_core::folders::folder_name(&path);
    assert_eq!(button.label.as_deref(), Some(format!("Open {name} in the file manager").as_str()));
    assert_eq!(button.help.as_deref(), Some(format!("Open the folder: {path}").as_str()));
    let words: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(!words.iter().any(|w| w.contains("file manager")), "an icon: its words are for hover and screen readers");
    assert!(opened().is_empty());
    press(&mut rt, "thread-header-folder");
    await_folder_open(&mut rt);
    assert_eq!(opened(), [shop.path().to_path_buf()]);
    assert_eq!(rt.state.composer_note, None, "nothing to say when it opened");
}

// Measured against main/index.ts:6556-6562: a folder no longer there is said in Electron's words, and nothing opens.
#[test]
fn a_folder_no_longer_there_is_said_and_nothing_opens() {
    let shop = Shop::new("gone");
    let gone = shop.path().join("gone");
    let mut rt = window(Some(&gone));
    press(&mut rt, "thread-header-folder");
    await_folder_open(&mut rt);
    assert!(opened().is_empty(), "nothing is handed to the file manager");
    assert_eq!(rt.state.composer_note.as_deref(), Some("That folder is not there any more. Choose it again in the chat box."));
}

// Measured against App.tsx:10421-10422 and main/index.ts:9488 (`basename(workspacePath) || workspacePath`): the folder's
// last name, the whole path where it has none (the disk's root), and "the folder" only for an empty name.
#[test]
fn the_folder_is_named_by_its_last_name_and_the_root_by_its_path() {
    assert_eq!(crate::header_menu::folder_label("/Users/colin/shop"), "Open shop in the file manager");
    assert_eq!(crate::header_menu::folder_label("/Users/colin/shop/"), "Open shop in the file manager");
    assert_eq!(crate::header_menu::folder_label("/"), "Open / in the file manager");
    assert_eq!(crate::header_menu::folder_label(""), "Open the folder in the file manager");
}

// Measured against App.tsx:8836-8844: Ask on the side is More's entry after Open in terminal, for a runtime that can
// copy its session and a turn to copy, and choosing it opens the side chat on that conversation.
#[test]
fn ask_on_the_side_is_an_entry_in_more_that_opens_the_side_chat() {
    let mut rt = window(None);
    assert!(
        !rt.elements().into_iter().any(|e| e.role == "button" && e.label.as_deref() == Some("Ask on the side")),
        "not an icon of the header's own"
    );
    press(&mut rt, "thread-header-more");
    let labels: Vec<String> = rt.state.row_menu.as_ref().unwrap().items.iter().map(|i| i.label.clone()).collect();
    assert_eq!(labels.iter().position(|l| l == "Ask on the side"), Some(1), "after Verbose (Open in terminal is absent here): {labels:?}");
    assert!(rt.state.side_chat.is_none());
    press(&mut rt, "row-menu-item-ask-on-the-side");
    assert!(rt.state.side_chat.is_some(), "the side chat opens");
    assert!(rt.find("side-chat-panel").is_some());
    let side = info(&rt, "side-chat-panel");
    assert!(side.rect[2] > 0.0);
}

// Measured against App.tsx:8840: a runtime that cannot copy its session has no entry.
#[test]
fn ask_on_the_side_is_not_offered_where_the_runtime_cannot_copy_its_session() {
    let mut rt = window(None);
    rt.update(|s, _| {
        if let Some(pane) = s.ledger.as_mut() {
            pane.header.runtime = Some("gemini".into());
        }
        s.teammates[0].runtime = Some("gemini".into());
    });
    press(&mut rt, "thread-header-more");
    let labels: Vec<String> = rt.state.row_menu.as_ref().unwrap().items.iter().map(|i| i.label.clone()).collect();
    assert!(!labels.iter().any(|l| l == "Ask on the side"), "{labels:?}");
}


// case: App.tsx:10419–10429. The header icon asks the host about its own folder,
// and the reply can come after another page is drawn without holding the window.
#[test]
fn job210_header_folder_open_does_not_hold_the_window_and_wakes_for_its_answer() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    let shop = Shop::new("worker-open");
    let here = std::thread::current().id();
    let (started, observed) = mpsc::channel();
    let (answer, hold) = mpsc::channel::<()>();
    let hold = Mutex::new(hold);
    let open: FolderOpener = Arc::new(move |path| {
        let thread = std::thread::current().id();
        started.send((path.to_path_buf(), thread)).unwrap();
        // The red witness never freezes the testing harness.
        if thread == here { return Err("It waited on the window.".into()); }
        hold.lock().unwrap().recv_timeout(Duration::from_secs(30)).expect("the test releases the opener");
        Err("The file manager refused the folder.".into())
    });
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) { TEST_FOLDER_OPENER.with(|slot| slot.borrow_mut().take()); }
    }
    TEST_FOLDER_OPENER.with(|slot| *slot.borrow_mut() = Some(open));
    let _reset = Reset;
    let (wake, woke) = mpsc::channel();
    let mut s = State::default();
    s.demo = true; // only the pressed host operation ever leaves the fixture
    s.browser.initialized = true;
    s.home.folder_path = Some(shop.path().display().to_string());
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    crate::setup_presentation(&mut s, Arc::new(move || { let _ = wake.send(()); }), false);
    let mut rt = Runtime::new(s, |s, _| {
        col().w_full().children(crate::pages::is(s, crate::pages::Page::Conversation)
            .then(|| folder_control(s, &Palette::new(true))).flatten())
            .child(rune::text_input(&s.draft, type_::BODY).key("held-folder-draft").w(320.0)
                .on_edit(|s: &mut State| &mut s.draft))
    }, (850.0, 360.0), Env::new(true, 1.0));
    rt.frame(0.0);
    while woke.try_recv().is_ok() {}
    press(&mut rt, "thread-header-folder");
    let (path, worker) = observed.recv_timeout(Duration::from_secs(30)).expect("the real folder icon asks it to open");
    assert_eq!(path, shop.path());
    assert_ne!(worker, here, "the window's own thread cannot wait for Finder");
    assert!(!info(&rt, "thread-header-folder").focusable, "the same icon is held");
    press(&mut rt, "thread-header-folder");
    assert!(observed.try_recv().is_err(), "second press starts no other opener");
    press(&mut rt, "held-folder-draft");
    rt.key(rune::Key::Text("still typing".into()).into());
    rt.frame(0.02);
    assert_eq!(rt.state.draft.text, "still typing");
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("still typing")));
    // Electron's folderProblem belongs to App, not the icon branch; leaving the page
    // doesn't cancel an already-requested open, nor discard its eventual answer.
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Home));
    for _ in 0..5 { rt.frame(0.05); }
    assert!(rt.find("thread-header-folder").is_none());
    while woke.try_recv().is_ok() {}
    answer.send(()).unwrap();
    woke.recv_timeout(Duration::from_secs(30)).expect("the opener's final answer wakes the window");
    rt.update_if(|s, tx| crate::poll_data(s, 0.3, tx));
    rt.frame(0.02);
    // The existing Native receipt remains readable; the old press cannot send another.
    assert_eq!(rt.state.composer_note.as_deref(), Some("The file manager refused the folder."));
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Conversation));
    for _ in 0..5 { rt.frame(0.05); }
    assert!(info(&rt, "thread-header-folder").focusable, "the answer re-enables the icon");
    assert_eq!(info(&rt, "thread-header-folder").help.as_deref(), Some("The file manager refused the folder."));
    assert!(observed.try_recv().is_err());
}
