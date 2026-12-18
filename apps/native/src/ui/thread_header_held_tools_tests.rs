//! Mounted comparison with Electron App.tsx at 3f8b2e0b2; the real window, not a second header renderer.
use super::*;
use rune::{Env, Runtime};
use std::path::PathBuf;

const FOLDER: &str = "/work/window-workspace";

fn state(held: bool) -> State {
    let mut s = State::default();
    crate::scenes::ledger_scene(&mut s, true, false);
    s.recent.retain(|row| row.state == "running");
    s.layout_pref = "wide".into();
    s.browser.initialized = true;
    s.home.folder_path = Some(FOLDER.into());
    s.composer_mode = Some("ask".into());
    if !held {
        s.ledger = None;
        s.flight = None;
        let mate = &s.teammates[s.selected];
        let conversation = s.conversations.get_mut(&mate.id).unwrap();
        conversation.conversation_id = Some("unheld-codec-thread".into());
        assert!(!conversation.turns.is_empty(), "saved turns alone do not hold a run");
    }
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    s
}

fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::with_text(
        s, crate::view, (1219.0, 800.0), Env::new(true, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES),
    );
    draw(&mut rt);
    rt
}

fn draw(rt: &mut Runtime<State>) {
    for _ in 0..12 {
        rt.frame(1.0 / 60.0);
    }
}

fn buttons(rt: &Runtime<State>) -> Vec<String> {
    let mut buttons = rt.elements().into_iter().filter(|e|
        !e.exiting && e.role == "button" && e.path.contains("/thread-header/") && e.label.is_some()
    ).collect::<Vec<_>>();
    buttons.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    buttons.into_iter().map(|e| e.label.unwrap()).collect()
}

fn change_button(rt: &Runtime<State>) -> Option<rune::ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("thread-header-changes"))
}

// App.tsx:3030,9954–9966,10159–10161,10316–10454: only the run held for the
// shown key mounts these actions. The title-bar pair is still available (:9379–9380).
#[test]
fn history_and_another_teammates_run_do_not_mount_this_header_actions() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let rt = window(state(false));
    assert!(buttons(&rt).is_empty(), "unheld header buttons: {:?}", buttons(&rt));
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("titlebar-running-words")
        && e.text.as_deref() == Some("1 running")), "this is not an idle window");
    for key in ["terminal-toggle", "browser-toggle"] {
        assert!(rt.elements().iter().any(|e| !e.exiting && e.path.contains("/titlebar/") && e.key.as_deref() == Some(key)));
    }
}

// App.tsx:7197,10367–10437: while asked, Changes is an ordinary diff icon
// between Terminal and Browser; no additional Undo button lives in this row.
#[test]
fn the_held_workspace_offers_one_split_changes_button_in_electrons_order() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = state(true);
    // The teammate belongs to the workspace but its own record did not assign it a folder.
    assert!(s.ledger.as_ref().unwrap().header.folder.is_none());
    s.changes_repo = None;
    let mut rt = window(s);
    let labels = ["Activity", "Terminal", "Changes", "Browser", "Open window-workspace in the file manager", "More actions"];
    assert_eq!(buttons(&rt), labels);
    let button = change_button(&rt).expect("the exact Changes element");
    assert_eq!(button.help.as_deref(), Some("Changes: every file this folder's branch changed, against where it left its base"));
    let terminal = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("terminal-toggle")).unwrap();
    assert_eq!(button.rect[2..], terminal.rect[2..], "shared .lc-headicon (shell.css:15856–15862)");
    // Held is a membership test, not a running-phase test.
    rt.update(|s, _| {
        s.ledger.as_mut().unwrap().snapshot.running = false;
        s.flight = None;
    });
    draw(&mut rt);
    assert_eq!(buttons(&rt), labels);
}

// App.tsx:7187–7197,10398–10415: an answer about the previous workspace
// cannot suppress the new one's button; a no-repository answer for this one does.
#[test]
fn the_changes_tool_uses_only_the_reading_for_the_open_workspace() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = state(true);
    s.changes_repo = Some((PathBuf::from("/work/the-other-folder"), false));
    let mut rt = window(s);
    assert!(change_button(&rt).is_some(), "an old answer must not hide Changes");
    rt.update(|s, _| s.changes_repo = Some((FOLDER.into(), false)));
    draw(&mut rt);
    assert!(change_button(&rt).is_none(), "a current non-repository hides Changes");
    assert!(buttons(&rt).iter().any(|x| x.ends_with("in the file manager")), "Folder does not depend on Git");
    rt.update(|s, _| s.changes_repo = Some((FOLDER.into(), true)));
    draw(&mut rt);
    assert!(change_button(&rt).is_some(), "a current repository shows Changes");
}

// App.tsx:10384–10415: Review replaces Changes for a teammate whose own
// worktree is enabled, even when the selected window workspace is a repository.
#[test]
fn a_teammates_own_branch_gets_review_in_the_split_slot_not_changes() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let (_dir, store) = crate::org::tests::temp_store();
    store.save_json("teammates.json", &serde_json::json!({
        "schemaVersion": 1, "teammates": [{"teammateId": "codec", "worktree": true}],
        "missionOwners": {}, "settings": {}
    })).unwrap();
    let mut s = state(true);
    s.data = Some(store);
    s.ledger.as_mut().unwrap().header.folder = Some(FOLDER.into());
    s.changes_repo = Some((FOLDER.into(), true));
    let rt = window(s);
    let labels = buttons(&rt);
    let slot = labels.iter().position(|label| label == "Terminal").unwrap();
    assert_eq!(labels[slot + 1..slot + 3], ["Review Codec's changes", "Browser"]);
    assert!(change_button(&rt).is_none(), "there is only one split slot");
}

// App.tsx:10402–10411: pressing Changes reads the open workspace and clears
// Activity, Review, Terminal and Browser. The Native panel itself is already implemented.
#[test]
fn pressing_the_split_changes_button_opens_the_windows_folder() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let mut s = state(true);
    s.inspector_open = true;
    s.changes_repo = Some((FOLDER.into(), true));
    let mut rt = window(s);
    let (x, y) = rt.find("thread-header-changes").expect("the real split-glyph target");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    draw(&mut rt);
    // Electron App.tsx:10405–10411 toggles the side panel, not the screen.
    assert_eq!(rt.state.page, crate::pages::Page::Conversation);
    assert!(rt.find("changes-panel").is_some(), "the Changes button mounts the real panel");
    assert!(rt.find("composer").is_some(), "the shown thread still has its message box");
    assert_eq!(rt.state.changes.folder, PathBuf::from(FOLDER));
    assert!(!rt.state.inspector_open, "Changes replaces Activity");
}

#[cfg(feature = "tooling")]
#[test]
#[ignore = "Job 162 header evidence; set LOCUST_JOB162_HEADER_SNAP, LOCUST_JOB162_HEADER_THEME and LOCUST_JOB162_HEADER_SCENE"]
fn capture_job162_header_tools() {
    let Ok(out) = std::env::var("LOCUST_JOB162_HEADER_SNAP") else { return };
    let theme = std::env::var("LOCUST_JOB162_HEADER_THEME").unwrap_or_else(|_| "dark".into());
    let scene = std::env::var("LOCUST_JOB162_HEADER_SCENE").unwrap_or_else(|_| "own-running".into());
    let dark = theme == "dark";
    let spec = rune::tooling::AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Job 162 header", (1219.0, 800.0), State::default, crate::view)
    };
    let app = rune::App::new(spec).init(move || {
        let mut s = state(scene == "own-running");
        s.appearance = Some(dark);
        // Codec is the only live run in the held scene; the unheld scene has Argon running instead.
        if scene == "own-running" { s.recent.clear(); }
        crate::scenes::seed_picture_agents(&mut s);
        s
    }).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let tree = std::path::Path::new(&out).with_extension("json");
    let args = ["--snap", &out, "--tree", tree.to_str().unwrap(), "--scale", "1", "--at", "0.5", "--theme", &theme];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
}
