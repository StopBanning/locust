//! Row 12 (`thread-folder`): a conversation that ran in another folder (`Codex`) than the window's open folder
//! (`locust`), rendered beside Electron's `thread-folder` scene. Both the title bar and composer folder chip read
//! the conversation's own folder (`Codex`), never the window's open folder (`locust`).
use super::*;
use rune::{Env, Runtime};

const ELECTRON_REFS: &str = include_str!("../../scripts/electron-refs.mjs");

fn words_inside(rt: &Runtime<State>, key: &str) -> Vec<String> {
    let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("no {key} on screen"));
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter(|e| {
            let (cx, cy) = (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0);
            cx >= x && cx <= x + w && cy >= y && cy <= y + h
        })
        .filter_map(|e| e.text)
        .collect()
}

#[test]
fn thread_folder_scene_shows_conversations_own_folder_in_chip_and_title_bar() {
    let mut s = State::default();
    thread_folder_scene(&mut s);
    assert!(
        s.home.folder_path.as_deref().is_some_and(|p| p.ends_with("locust")),
        "the window's open folder is locust, not Codex: {:?}",
        s.home.folder_path
    );
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);

    let chip_words = words_inside(&rt, "folder-chip");
    assert!(chip_words.iter().any(|w| w == "Codex"), "folder chip names Codex: {chip_words:?}");
    assert!(!chip_words.iter().any(|w| w == "locust"), "folder chip does not name locust: {chip_words:?}");

    // The title bar sits at the top (y < 40) and names Codex, not locust.
    let title_words: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.rect[1] < 40.0)
        .filter_map(|e| e.text)
        .collect();
    assert!(title_words.iter().any(|w| w == "Codex"), "title bar names Codex: {title_words:?}");
    assert!(!title_words.iter().any(|w| w == "locust"), "title bar does not name locust: {title_words:?}");
}

#[test]
fn main_scene_table_registers_thread_folder_matching_electron_refs() {
    let (_, build) = crate::SCENES
        .iter()
        .find(|(name, _)| *name == "thread-folder")
        .expect("main.rs SCENES must register thread-folder");
    let mut s = State::default();
    build(&mut s);
    assert!(
        s.ledger
            .as_ref()
            .and_then(|p| p.snapshot.turn_metas.first())
            .and_then(|m| m.workspace_id.as_deref())
            .is_some(),
        "thread-folder records the conversation's workspace_id"
    );
    assert!(
        ELECTRON_REFS.contains("'thread-folder': { theme: 'dark', turn: 'folder', go: ['open-folder'] }"),
        "scripts/electron-refs.mjs SCENES must carry thread-folder"
    );
}

/// Seen 23 Dec: a lane's conversation ran in its own worktree, and Changes beside it listed another checkout's files.
/// Electron cannot: opening a conversation takes its window to that conversation's folder (App.tsx:7618-7623).
#[test]
fn changes_and_the_folder_button_are_about_the_folder_the_conversation_ran_in() {
    let mut s = State::default();
    thread_folder_scene(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    let ran = crate::thread_view::conversation_folder(&rt.state).expect("the conversation's folder is known");
    assert!(ran.ends_with("Codex"), "{ran:?}");
    let help = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("thread-header-folder"))
        .expect("the Folder button").help.unwrap_or_default();
    // App.tsx:10419–10429 names the ordinary folder, while the
    // checked recorded root must still drive the Changes button below.
    let raw=ran.to_string_lossy();
    #[cfg(windows)]
    let displayed=raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    #[cfg(not(windows))]
    let displayed=raw.as_ref();
    assert_eq!(help, format!("Open the folder: {displayed}"));

    let (x, y) = rt.find("thread-header-changes").expect("the Changes button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.state.changes.open, "Changes opened beside the conversation");
    assert_eq!(rt.state.changes.folder, ran, "Changes reads where the conversation ran");
    rt.update(|s, tx| { crate::changes_panel::poll(s, tx); });
    assert!(rt.state.changes.open && rt.state.changes.folder == ran, "and the next poll does not take it to the window's folder");
}

#[test]
fn a_conversation_whose_folder_is_unknown_shows_no_other_folders_changes() {
    let mut s = State::default();
    thread_folder_scene(&mut s);
    s.ledger.as_mut().unwrap().snapshot.turn_metas[0].workspace_id = Some("ws_never_seen".into());
    assert_eq!(crate::thread_view::conversation_folder(&s), None);
    // A record that names no folder, as an older build wrote it, is about the folder the window has open.
    for unnamed in [None, Some("native".to_owned())] {
        s.ledger.as_mut().unwrap().snapshot.turn_metas[0].workspace_id = unnamed;
        assert_eq!(crate::thread_view::conversation_folder(&s), s.home.folder_path.as_ref().map(std::path::PathBuf::from));
    }
}

/// The same folder for what a reply opens beside the thread and for a page in the browser there: a file it names is read
/// where the conversation ran, not in the window's folder (App.tsx:2268-2274 reads it in the active workspace).
#[test]
fn a_file_a_reply_names_opens_from_the_folder_the_conversation_ran_in() {
    let mut s = State::default();
    thread_folder_scene(&mut s);
    let ran = crate::thread_view::conversation_folder(&s).expect("the conversation's folder is known");
    let open = std::path::PathBuf::from(s.home.folder_path.clone().unwrap());
    std::fs::write(ran.join("same-name.txt"), "from the conversation").unwrap();
    std::fs::write(open.join("same-name.txt"), "from the window").unwrap();
    crate::reply_actions::open_file(&mut s, crate::reply_actions::FileTarget { path: "same-name.txt".into(), start: 0, end: 0 });
    crate::reply_actions::wait_for_file_open_test(&mut s);
    let (_, body) = s.file_view.as_ref().expect("the viewer opened");
    assert!(body.as_ref().is_ok_and(|text| text.contains("from the conversation")), "{body:?}");
}

#[cfg(windows)]
#[test]
fn job251_the_header_hover_names_the_ordinary_folder_but_changes_uses_the_recorded_path() {
    use std::sync::atomic::{AtomicU64,Ordering};
    static NEXT:AtomicU64=AtomicU64::new(0);
    let root=std::env::temp_dir().join(format!("job251-header-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    std::fs::create_dir(&root).unwrap();
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    let _guard=Temp(root.clone());
    let canonical=root.canonicalize().unwrap();
    assert!(canonical.to_string_lossy().starts_with(r"\\?\"));
    #[inline(never)]
    fn mounted(folder:&std::path::Path)->Box<Runtime<State>> {
        let mut s=State::default();
        thread_folder_scene(&mut s);
        s.data=None;
        s.home.folder_path=Some(folder.to_string_lossy().into_owned());
        s.teammates[0].folder=None;
        Box::new(Runtime::new(s,crate::view,(1215.0,800.0),Env::new(true,1.0)))
    }
    let mut rt=mounted(&canonical);
    rt.frame(0.0); rt.frame(0.05);
    assert_eq!(crate::thread_view::conversation_folder(&rt.state).unwrap(),canonical);
    let hover=rt.elements().into_iter().find(|e|!e.exiting && e.key.as_deref()==Some("thread-header-folder")).unwrap().help.unwrap();
    assert_eq!(hover,format!("Open the folder: {}",root.display()));
    let (x,y)=rt.find("thread-header-changes").unwrap();
    rt.pointer_down(x,y); rt.pointer_up(x,y); rt.frame(0.016);
    assert_eq!(rt.state.changes.folder,canonical);
}
