//! Row 21 (`menu-model`, `menu-mode`, `menu-folder`, `menu-plus`, plus the running-thread scenes `thread-quiet`,
//! `thread-stop`, `thread-command`, `thread-steps`, `thread-failed`): verifies every Row 21 scene is registered in
//! `main.rs` `SCENES`, paired in `scripts/electron-refs.mjs` `SCENES`, and draws its expected dropdown menu.
use super::*;
use rune::{Env, Runtime};

const ELECTRON_REFS: &str = include_str!("../../scripts/electron-refs.mjs");

fn render_texts(setup: fn(&mut State)) -> Vec<String> {
    let mut s = State::default();
    setup(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect()
}

#[test]
fn main_scene_table_registers_all_row21_running_thread_and_dropdown_scenes() {
    let required = [
        "thread-quiet",
        "thread-stop",
        "thread-command",
        "thread-steps",
        "thread-failed",
        "menu-model",
        "menu-mode",
        "menu-folder",
        "menu-plus",
    ];
    for name in required {
        assert!(
            crate::SCENES.iter().any(|(n, _)| *n == name),
            "main.rs SCENES must register {name}"
        );
        assert!(
            ELECTRON_REFS.contains(&format!("'{name}':")),
            "scripts/electron-refs.mjs SCENES must carry {name}"
        );
    }
}

#[test]
fn scenes_composer_dropdown_scenes_draw_their_menus_over_thread_next() {
    let model_words = render_texts(menu_model_scene);
    assert!(
        model_words.iter().any(|w| w.contains("Privacy and permissions live in Settings.")),
        "menu-model draws the route picker footer: {model_words:?}"
    );
    assert!(
        model_words.iter().any(|w| w.contains("Account Default")),
        "menu-model lists Account Default: {model_words:?}"
    );

    let mode_words = render_texts(menu_mode_scene);
    for expected in ["Ask", "Edit", "Plan", "Approve each action", "Auto"] {
        assert!(
            mode_words.iter().any(|w| w == expected),
            "menu-mode draws {expected}: {mode_words:?}"
        );
    }

    let folder_words = render_texts(menu_folder_scene);
    assert!(
        folder_words.iter().any(|w| w == "Add a reference...")
            && folder_words.iter().any(|w| w == "Choose a folder..."),
        "menu-folder draws both folder menu rows: {folder_words:?}"
    );

    let plus_words = render_texts(menu_plus_scene);
    assert!(
        plus_words.iter().any(|w| w == "Attach files")
            && plus_words.iter().any(|w| w == "Choose a folder"),
        "menu-plus draws both plus menu satellites: {plus_words:?}"
    );
}
