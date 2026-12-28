//! Big Brother, 2 Dec: the folder chip and the window title said "locust" while the turn ran in ~/Documents/Codex (a
//! continuing turn runs in the folder its last turn recorded: native::resolve_run_folder). Electron names "Codex" in
//! both places. Both now name the folder the runner would use (native::run_folder_choice, the runner's own choice).
use crate::*;
use crate::rail::title_bar_with_needs_you;
use locust_core::ledger::{Metadata, Snapshot};
use rune::{Env, Runtime};
use std::path::PathBuf;

struct Dirs(PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mate() -> Teammate {
    Teammate {
        id: "tm_wren".into(),
        name: "Wren".into(),
        role: "Code & Migrations".into(),
        runtime: Some("claude".into()),
        model: None,
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    }
}

/// The window has "locust" open; the open conversation's turns ran in "Codex" (a folder Locust knows).
fn opened_elsewhere() -> (Dirs, native::hooks::Guard, State) {
    let root = std::env::temp_dir().join(format!("locust-run-folder-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
    std::fs::create_dir_all(root.join("electron")).unwrap();
    let dirs = Dirs(root.clone());
    let open = root.join("locust");
    let ran = root.join("Codex");
    std::fs::create_dir_all(&open).unwrap();
    std::fs::create_dir_all(&ran).unwrap();
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    let known = locust_core::folders::use_folder(&store, &ran, "2026-12-01T00:00:00Z").unwrap();
    native::set_open_folder(&store, &open).unwrap();

    let hook = native::hooks::install(store.clone(), None);
    let mut s = State::default();
    s.data = Some(store);
    s.home.folder_path = Some(open.to_string_lossy().into_owned());
    apply_team(&mut s, vec![mate()]);
    s.ledger = Some(LedgerPane {
        cold_tip: None,
        header: mate(),
        conversation: Conversation { conversation_id: Some("m_tv".into()), turns: Vec::new() },
        items: Vec::new(),
        dir: root.clone(),
        worker: None,
        snapshot: Snapshot {
            turn_metas: vec![Metadata { mission_id: "m_tv".into(), workspace_id: Some(known.id), ..Default::default() }],
            ..Default::default()
        },
        due: 0.0,
        loading: false,
        after_tip: None,
        after_tip_deadline: None,
        backoff: 0.0,
    });
    (dirs, hook, s)
}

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
fn the_folder_chip_names_the_folder_the_conversation_runs_in_not_the_open_one() {
    let (_dirs, _hook, s) = opened_elsewhere();
    let mut rt = Runtime::new(s, |s: &State, _| thread_view(s, &Palette::new(true)), (1100.0, 780.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let words = words_inside(&rt, "folder-chip");
    assert!(words.iter().any(|t| t == "Codex"), "the chip names where the turn runs: {words:?}");
    assert!(!words.iter().any(|t| t == "locust"), "never the folder the window has open: {words:?}");
}

#[test]
fn the_window_title_names_the_folder_the_conversation_runs_in_not_the_open_one() {
    let (_dirs, _hook, s) = opened_elsewhere();
    let mut rt = Runtime::new(s, |s: &State, _| title_bar_with_needs_you(s, &Palette::new(true), false, 1, 0, true), (1000.0, 60.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let words: Vec<String> = rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect();
    assert!(words.iter().any(|t| t == "Codex"), "the title names where the turn runs: {words:?}");
    assert!(!words.iter().any(|t| t == "locust"), "never the folder the window has open: {words:?}");
}

#[test]
fn a_conversation_whose_folder_is_gone_names_it_in_the_chips_grey_with_the_runners_refusal_on_hover() {
    let (_dirs, _hook, mut s) = opened_elsewhere();
    let store = s.data.clone().unwrap();
    let gone = store.root().parent().unwrap().join("Gone");
    std::fs::create_dir_all(&gone).unwrap();
    let id = locust_core::folders::use_folder(&store, &gone, "2026-12-01T00:00:00Z").unwrap().id;
    std::fs::remove_dir_all(&gone).unwrap();
    s.ledger.as_mut().unwrap().snapshot.turn_metas[0].workspace_id = Some(id.clone());
    let runner = native::run_folder_choice(&store, store.electron(), &mate(), None, Some(&id)).unwrap();
    let refusal = runner.refusal().expect("the runner refuses a conversation whose folder is gone");
    let mut rt = Runtime::new(s, |s: &State, _| thread_view(s, &Palette::new(true)), (1100.0, 780.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let name = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .find(|e| e.text.as_deref() == Some("Gone"))
        .expect("the chip names the folder the conversation ran in");
    // Composer.tsx:2700–2702 keeps the warning out of the ink. The under-box chip
    // uses muted grey at rest and secondary grey on hover (shell.css:25141–25161).
    let look = crate::look::controls::Look::new(true);
    let grey = look.c("text-muted");
    assert_eq!(name.text_color, Some(grey), "the folder's name keeps the chip's grey");
    let (x, y) = rt.find("folder-chip").unwrap();
    rt.pointer_move(x, y);
    for _ in 0..100 {
        rt.frame(0.016);
    }
    let hovered = rt.elements().into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("Gone")).expect("the hover keeps the folder's name");
    assert_eq!(hovered.text_color, Some(look.c("text-secondary")), "the warning does not turn the hovered chip yellow");
    let words = rt.accessibility_json().to_string();
    assert!(words.contains(&refusal), "the hover says the runner's own refusal: {words}");
}

#[test]
fn the_chip_and_title_name_what_the_runner_chooses_for_every_case() {
    let (_dirs, _hook, mut s) = opened_elsewhere();
    let store = s.data.clone().unwrap();
    let recorded = s.ledger.as_ref().unwrap().snapshot.turn_metas[0].workspace_id.clone();
    for ws in [recorded.clone(), Some("ws_nobody_knows".to_owned()), None] {
        s.ledger.as_mut().unwrap().snapshot.turn_metas[0].workspace_id = ws.clone();
        let runner = native::run_folder_choice(&store, store.electron(), &mate(), None, ws.as_deref()).unwrap();
        assert_eq!(crate::thread_view::conversation_run_folder(&s, Some(&mate())), runner, "chip, recorded {ws:?}");
        assert_eq!(crate::thread_view::conversation_run_folder(&s, None), runner, "title, recorded {ws:?}");
    }
    // The tip has no folder (an older Rust build, a terminal record) and an earlier turn names Codex: the runner reads
    // only the turn it continues, so neither the chip nor the title names Codex.
    let codex = s.ledger.as_ref().unwrap().snapshot.turn_metas[0].clone();
    let pane = s.ledger.as_mut().unwrap();
    pane.snapshot.turn_metas = vec![
        Metadata { workspace_id: recorded.clone(), ..codex },
        Metadata { mission_id: "m_tip".into(), workspace_id: None, ..Default::default() },
    ];
    let runner = native::run_folder_choice(&store, store.electron(), &mate(), None, None).unwrap();
    assert_eq!(crate::thread_view::conversation_run_folder(&s, Some(&mate())), runner, "chip, tip without a folder");
    assert_eq!(crate::thread_view::conversation_run_folder(&s, None), runner, "title, tip without a folder");
    assert!(!matches!(&runner, native::RunFolder::Here(p) if p.ends_with("Codex")), "the open folder, never an earlier turn's");
}

#[test]
fn with_no_data_folder_both_name_where_a_new_turn_would_run() {
    let mut s = State::default();
    s.home.folder_path = Some("/work/open".into());
    assert_eq!(crate::thread_view::chip_folder(&crate::thread_view::conversation_run_folder(&s, Some(&mate()))).0.as_deref(), Some("/work/open"));
    let mut own = mate();
    own.folder = Some("/elsewhere/own".into());
    assert_eq!(crate::thread_view::chip_folder(&crate::thread_view::conversation_run_folder(&s, Some(&own))).0.as_deref(), Some("/elsewhere/own"), "a teammate's own folder comes first");
}

#[test]
fn a_folder_deleted_while_the_window_was_away_shows_as_gone_once_it_has_focus_again() {
    let (_dirs, _hook, s) = opened_elsewhere();
    let ran = s.data.as_ref().unwrap().root().parent().unwrap().join("Codex");
    let mut rt = Runtime::new(s, view, (1100.0, 780.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(matches!(crate::thread_view::conversation_run_folder(&rt.state, None), native::RunFolder::Here(_)));
    std::fs::remove_dir_all(&ran).unwrap();
    rt.frame(0.016);
    assert!(
        matches!(crate::thread_view::conversation_run_folder(&rt.state, None), native::RunFolder::Here(_)),
        "a frame reads no file: still the choice made before"
    );
    rt.window_focus(false);
    rt.window_focus(true);
    rt.frame(0.016);
    assert!(
        matches!(crate::thread_view::conversation_run_folder(&rt.state, None), native::RunFolder::Gone(_)),
        "back in focus, the chip sees the folder is gone, as the runner does"
    );
}

#[test]
fn the_hover_names_both_folders_when_the_conversation_runs_elsewhere_than_a_new_one_would() {
    // KNOWN-DIFFERENCES (Big Brother, 2 Dec): Electron's hover says only where new conversations work.
    let (_dirs, _hook, s) = opened_elsewhere();
    let store = s.data.clone().unwrap();
    let open = store.root().parent().unwrap().join("locust").canonicalize().unwrap();
    let mut rt = Runtime::new(s, |s: &State, _| thread_view(s, &Palette::new(true)), (1100.0, 780.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("folder-chip").unwrap();
    rt.pointer_move(x, y);
    for _ in 0..100 {
        rt.frame(0.016);
    }
    let words = rt.accessibility_json().to_string();
    assert!(words.contains("This conversation works in ") && words.contains("Codex. New conversations work in "), "both folders: {words}");
    assert!(words.contains(&format!("New conversations work in {}.", open.display())), "the folder a new conversation starts in: {words}");
}

#[test]
fn job242_a_folder_in_use_keeps_its_choice_while_other_rows_fill_the_cache_until_focus() {
    let (_dirs, _hook, s) = opened_elsewhere();
    let ran = s.data.as_ref().unwrap().root().parent().unwrap().join("Codex");
    let mut rt = Runtime::new(s, view, (1100.0, 780.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(matches!(crate::thread_view::conversation_run_folder(&rt.state, None), native::RunFolder::Here(_)));
    assert!(words_inside(&rt, "folder-chip").iter().any(|word| word=="Codex"));
    // Use the existing focus invalidation contract as the witness of a read:
    // until the window is focused again the last choice is known. An eviction
    // for somebody else's conversation must not read this one's folder.
    std::fs::remove_dir_all(&ran).unwrap();
    for index in 0..66 {
        let folder = ran.with_file_name(format!("other-{index}"));
        std::fs::create_dir(&folder).unwrap();
        let mut other = mate();
        other.folder = Some(folder.to_string_lossy().into_owned());
        let _ = crate::thread_view::conversation_folders(&rt.state, Some(&other));
        assert!(matches!(crate::thread_view::conversation_run_folder(&rt.state, None), native::RunFolder::Here(_)),
            "the displayed folder was re-read instead of retaining the hot choice after row {index}");
    }
    rt.window_focus(false);
    rt.window_focus(true);
    rt.frame(0.016);
    assert!(matches!(crate::thread_view::conversation_run_folder(&rt.state, None), native::RunFolder::Gone(_)),
        "explicit focus invalidation still reads the folder");
}
