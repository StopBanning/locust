//! Electron main/a-theme-is-the-persons-choice.test.ts; only the theme, not font faces.
use super::*;
use crate::workspace_settings::{self, ThemeChoice};
use rune::{Env, Runtime};

fn profile() -> (crate::tests::TempDir, store::Store) {
    let dir = crate::tests::TempDir::new();
    let native = dir.0.join("native");
    let electron = dir.0.join("electron");
    std::fs::create_dir_all(&native).unwrap();
    std::fs::create_dir_all(&electron).unwrap();
    let store = store::Store::new(native, electron).unwrap();
    (dir, store)
}

fn chosen(store: &store::Store, platform: &str) -> State {
    let mut state = State::default();
    load_startup_appearance(&mut state, store, platform);
    state
}

fn first_frame(state: State, system_dark: bool) -> rune::Color {
    let mut window = Runtime::new(state, crate::window_fallback::draw, (1215., 800.), Env::new(system_dark, 1.0));
    window.frame(0.0);
    window.elements().into_iter().find(|el| el.key.as_deref() == Some("app-window")).expect("the real window has a ground on frame one").fill
}

// case: is Dark when nothing was saved, or what was saved cannot be read
// Electron main/a-theme-is-the-persons-choice.test.ts:13–17.
#[test]
fn a_missing_corrupt_or_unknown_saved_theme_stays_dark() {
    for text in [None, Some("not json"), Some(r#"{"theme":"sepia"}"#)] {
        let (_dir, store) = profile();
        if let Some(text) = text {
            std::fs::write(store.root().join("appearance.json"), text).unwrap();
        }
        assert_eq!(chosen(&store, "darwin").settings_panel.theme, ThemeChoice::Dark, "unreadable saved preference is dark");
    }
}

// case: is what the person chose
// Electron main/a-theme-is-the-persons-choice.test.ts:19–22.
#[test]
fn a_persons_saved_light_or_system_choice_survives_startup() {
    for (name, expected) in [("light", ThemeChoice::Light), ("system", ThemeChoice::System)] {
        let (_dir, store) = profile();
        // The source is Electron's profile until it is seeded once into the Native profile.
        std::fs::write(store.electron().join("appearance.json"), format!(r#"{{"theme":"{name}"}}"#)).unwrap();
        assert_eq!(chosen(&store, "linux").settings_panel.theme, expected, "a seeded preference outranks the first-Linux default");
    }
}

// case: is the computer's on a Linux profile that has never run
// Electron main/a-theme-is-the-persons-choice.test.ts:26–28.
#[test]
fn first_linux_start_applies_and_saves_the_system_choice() {
    let (_dir, store) = profile();
    let state = chosen(&store, "linux");
    assert_eq!(state.settings_panel.theme, ThemeChoice::System, "the live startup path applies system on new Linux profiles");
    assert_eq!(state.appearance, None);
    assert_eq!(workspace_settings::load_theme(&store), ThemeChoice::System);
}

// case: leaves a Linux profile that has run, and every Windows and Mac profile, to what was saved
// Electron main/a-theme-is-the-persons-choice.test.ts:30–34.
#[test]
fn existing_linux_and_new_mac_or_windows_profiles_do_not_get_the_linux_default() {
    for (platform, prior_teammates) in [("linux", true), ("win32", false), ("darwin", false), ("windows", false), ("macos", false)] {
        let (_dir, store) = profile();
        if prior_teammates {
            std::fs::write(store.electron().join("teammates.json"), "[]").unwrap();
        }
        assert_eq!(chosen(&store, platform).settings_panel.theme, ThemeChoice::Dark, "{platform} must leave the Dark fallback alone");
    }
}

// case: follows the computer under Match computer, and is itself otherwise
// Electron main/a-theme-is-the-persons-choice.test.ts:38–43.
#[test]
fn the_first_frame_resolves_system_but_not_explicit_choices_against_the_computer() {
    for (choice, system_dark, expected_dark) in [
        (ThemeChoice::System, true, true), (ThemeChoice::System, false, false),
        (ThemeChoice::Light, true, false), (ThemeChoice::Dark, false, true),
    ] {
        let (_dir, store) = profile();
        workspace_settings::save_theme(&store, choice).unwrap();
        assert_eq!(first_frame(chosen(&store, "linux"), system_dark), Palette::new(expected_dark).bg, "the first drawn ground follows the person's saved choice");
    }
}

// case: paints the window's first frame in that theme's ground
// Electron main/a-theme-is-the-persons-choice.test.ts:45–48.
#[test]
fn the_native_first_frame_uses_its_selected_ground_without_a_default_theme_frame() {
    assert_eq!(workspace_settings::window_ground(true), "#090a0c");
    assert_eq!(workspace_settings::window_ground(false), "#f3f2ee");
    for (choice, dark) in [(ThemeChoice::Dark, true), (ThemeChoice::Light, false)] {
        let (_dir, store) = profile();
        workspace_settings::save_theme(&store, choice).unwrap();
        assert_eq!(first_frame(chosen(&store, "linux"), !dark), Palette::new(dark).bg);
    }
}

#[test]
fn startup_and_theme_picks_apply_the_native_appearance_and_system_stays_live() {
    thread_local! {
        static APPLIED: std::cell::RefCell<Vec<ThemeChoice>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    let (_dir, store) = profile();
    workspace_settings::save_theme(&store, ThemeChoice::Dark).unwrap();
    let mut state = State::default();
    state.native_appearance = Some(|theme| APPLIED.with_borrow_mut(|picks| picks.push(theme)));
    load_startup_appearance(&mut state, &store, "macos");
    let mut rt = Runtime::new(state, crate::window_fallback::draw, (1215., 800.), Env::new(true, 1.0));
    let ground = |rt: &mut Runtime<State>| {
        rt.frame(0.0);
        for _ in 0..60 { rt.frame(1.0 / 30.0); } // the ground comes to rest
        rt.elements().into_iter().find(|el| el.key.as_deref() == Some("app-window")).unwrap().fill
    };

    rt.update(|s, _| crate::settings_panel::set_theme(s, ThemeChoice::Light));
    assert_eq!(ground(&mut rt), Palette::new(false).bg, "explicit Light ignores Rune's dark event");
    rt.update(|s, _| crate::settings_panel::set_theme(s, ThemeChoice::System));
    assert_eq!(ground(&mut rt), Palette::new(true).bg);
    rt.set_system_dark(false);
    assert_eq!(ground(&mut rt), Palette::new(false).bg);
    crate::settings_panel::finish_io_test(&mut rt.state);
    APPLIED.with_borrow(|picks| assert_eq!(picks.as_slice(), [ThemeChoice::Dark, ThemeChoice::Light, ThemeChoice::System]));
}
