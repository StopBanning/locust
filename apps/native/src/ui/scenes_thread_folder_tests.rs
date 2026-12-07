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
