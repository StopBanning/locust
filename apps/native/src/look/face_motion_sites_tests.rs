//! only-the-face-you-talk-to-hops.test.ts (main): "which faces hop". Electron reads its own source for the call sites that ask
//! for `motion="full"`, so a third hopping copy of the same teammate is a decision and not a paste. This reads the
//! window's source the same way, for `BotMotionLevel::Full`.
//!
//! The default is subtle (Electron TeammateBot.tsx:361). Hold explicit Full sites separately.

use std::path::Path;

fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if name.ends_with("_tests.rs") || name == "tests.rs" {
                continue;
            }
            out.push((path.to_string_lossy().replace('\\', "/"), std::fs::read_to_string(&path).unwrap()));
        }
    }
}

fn window_sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = Vec::new();
    sources(&root, &mut all);
    all
}

/// The source before its test module (`#[cfg(test)]` over a `mod` or a `#[path]`), whatever helpers come before it.
fn without_tests(text: &str) -> &str {
    let at = ["#[cfg(test)]\nmod ", "#[cfg(test)]\n#[path"].iter().filter_map(|marker| text.find(marker)).min();
    &text[..at.unwrap_or(text.len())]
}

// Electron only-the-face-you-talk-to-hops.test.ts:37–43; TeammateBot.tsx:361.
// case: is full in three places only: the face beside the live line, the New teammate preview, and the teammate on a call
#[test]
fn is_full_in_three_places_only_the_face_beside_the_live_line_the_new_teammate_preview_and_the_teammate_on_a_call() {
    let mut asking: Vec<(String, usize)> = window_sources()
        .into_iter()
        // Buddy View is the desktop pet surface, not a teammate copy inside the main window.
        .filter(|(name, _)| !name.ends_with("look/bot_stage.rs") && !name.ends_with("buddy_view.rs"))
        .map(|(name, text)| {
            let at = name.split("/src/").nth(1).unwrap_or(&name).to_owned();
            // External test modules do not contribute literals to the file. VoicePanel has two
            // such declarations before its real strip, so don't cut off the rest of the file.
            (at, text.matches("BotMotionLevel::Full").count())
        })
        .filter(|(_, n)| *n > 0)
        .collect();
    asking.sort();
    assert_eq!(asking, vec![("ui/look_picker.rs".to_owned(), 1), ("ui/messages.rs".to_owned(), 1), ("ui/voice_panel.rs".to_owned(), 1)]);
}

// case: is never computed, so the list above is the whole list
#[test]
fn the_motion_a_face_asks_for_is_never_computed() {
    for (name, text) in window_sources() {
        for line in without_tests(&text).lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("motion:") {
                let rest = rest.trim();
                // A declaration of the type (`motion: BotMotionLevel,`), or one literal level spelled out: not an `if`, a
                // `match` or a variable.
                let tail = rest.rsplit("BotMotionLevel::").next().unwrap_or("");
                let literal = rest.matches("BotMotionLevel::").count() == 1 && (tail == "Full," || tail == "Subtle,");
                assert!(rest == "BotMotionLevel," || literal, "{name}: {line}");
            }
        }
    }
}

// case: leaves the header and the sidebar subtle
#[test]
fn the_sidebar_and_the_rail_and_settings_leave_faces_subtle() {
    for file in ["ui/sidebar.rs", "ui/rail.rs", "ui/settings_panel.rs"] {
        let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file)).unwrap();
        assert!(!without_tests(&text).contains("BotMotionLevel::Full"), "{file}");
    }
    let sidebar = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/sidebar.rs")).unwrap();
    assert!(sidebar.contains("BotMotionLevel::Subtle"));
}

// Electron ThreadItems.tsx:1373–1411; NewTeammateDialog.tsx:509–516.
#[test]
fn the_real_live_line_and_new_teammate_preview_ask_the_stage_for_full_motion() {
    use crate::look::faces::take_drawn_motion;
    use locust_core::bot_rig::BotMotionLevel;
    let _ = take_drawn_motion("thread-live");
    let _ = take_drawn_motion("team-look-preview");
    let mut live = crate::messages::tests_live_state();
    let face = crate::messages::tests_live_face(&mut live);
    assert_eq!([face.rect[2], face.rect[3]], [34.0, 34.0]);
    assert_eq!(take_drawn_motion("thread-live"), Some(BotMotionLevel::Full));

    let mut state = crate::State::default();
    crate::pages::show(&mut state, crate::pages::Page::Team);
    crate::people_panel::edit(&mut state, None);
    let mut dialog = rune::Runtime::new(state, |s, _| {
        crate::people_panel::edit_form(s, &crate::Palette::new(true))
    }, (1219.0, 800.0), rune::Env::new(true, 1.0));
    dialog.frame(0.0);
    assert_eq!(take_drawn_motion("team-look-preview"), Some(BotMotionLevel::Full));
}
