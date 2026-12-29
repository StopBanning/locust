//! THE SHORTCUTS THE SHEET LISTS ARE BOUND (keyboardShortcuts.ts, App.tsx's window `keydown`): each chord pressed in the
//! whole window, through the window's own `on_key`, and what it opened read back from the state and the drawn window.
//! Electron's chords take Ctrl or Cmd (`accel`); here that is `Key::Command`, as Rune hands it to `on_key`.
use super::*;
use rune::{Env, Mods, Runtime};

fn window() -> Runtime<State> {
    locust_core::org_policy::use_policy_on_this_thread(None);
    let mut s = State::default();
    s.teammates.push(Teammate {
        id: "tm".into(),
        name: "Codec".into(),
        role: "Custom".into(),
        model: None,
        runtime: Some("claude".into()),
        folder: None,
        runs_in: "ask".into(),
        account: None,
        busy: false,
    });
    s.conversations.insert("tm".into(), Default::default());
    let mut rt = Runtime::new(s, crate::view, (1400.0, 900.0), Env::new(true, 1.0));
    rt.on_key = Some(crate::on_key);
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..6 {
        rt.frame(0.05);
    }
}

fn press_with(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    settle(rt);
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

/// Ctrl or Cmd with `c`: the window's primary chord.
fn accel(rt: &mut Runtime<State>, c: char) {
    press_with(rt, Key::Command(c), Mods { cmd: true, ..Default::default() });
}

fn drawn(rt: &Runtime<State>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key))
}

#[test]
fn ctrl_2_opens_teammates_over_whatever_screen_was_up() {
    let mut rt = window();
    // Share team is drawn only for a real teammate (Screens.tsx:922–925).
    rt.state.people_panel.team = serde_json::json!({"teammates":[{"teammateId":"tm","name":"Codec","role":"Custom"}]});
    accel(&mut rt, '3');
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings));
    rt.state.people_panel.tab = 1;
    rt.state.people_panel.memory_tab = true;
    accel(&mut rt, '2');
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team) && !rt.state.people_panel.memory_tab && rt.state.people_panel.tab == 0);
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Settings), "one screen at a time, as setScreen");
    assert!(drawn(&rt, "team-share"), "the Teammates tab is what the window draws");
    assert!(!drawn(&rt, "memory-about"));
    assert!(rt.state.selected == 0, "Ctrl 2 is a screen, not the second teammate");
}

#[test]
fn ctrl_3_opens_settings_on_general() {
    let mut rt = window();
    accel(&mut rt, '4');
    accel(&mut rt, '3');
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings));
    assert_eq!(rt.state.settings_panel.page, crate::settings_pages::SettingsPageId::from_str("app"));
    assert_eq!(rt.state.rooms.active, room_screen::RoomView::None);
    assert!(drawn(&rt, "settings-search"), "Settings is what the window draws");
}

#[test]
fn ctrl_4_opens_the_rooms_list() {
    let mut rt = window();
    accel(&mut rt, '2');
    accel(&mut rt, '4');
    assert_eq!(rt.state.rooms.active, room_screen::RoomView::List);
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Team));
    assert!(drawn(&rt, "rooms-screen"));
}

#[test]
fn ctrl_5_opens_memory() {
    let mut rt = window();
    accel(&mut rt, '1');
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Missions));
    accel(&mut rt, '5');
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Team) && rt.state.people_panel.memory_tab && rt.state.people_panel.tab == 1);
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Missions));
    assert!(drawn(&rt, "memory-about"), "the Memory screen is what the window draws");
}

/// The + button's own way: from any screen, onto the empty box. A pressed notification still waiting for its row does
/// not then take the person away again.
#[test]
fn ctrl_n_shows_the_new_conversation_and_stays_there() {
    let mut rt = window();
    accel(&mut rt, '3');
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings));
    rt.state.open_when_listed = Some(("not-listed-yet".into(), std::time::Instant::now() + std::time::Duration::from_secs(10)));
    accel(&mut rt, 'n');
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Conversation));
    assert!(rt.state.draft.text.is_empty());
    assert_eq!(rt.state.open_when_listed, None);
}

/// @ lists the folder the message would run in: a teammate's own, else the open project, which most use.
#[test]
fn at_lists_the_open_project_for_a_teammate_with_no_folder_of_its_own() {
    let mut rt = window();
    let here = |rt: &Runtime<State>| crate::mention_folder(&rt.state).map(|at| at.to_string_lossy().into_owned());
    rt.state.home.folder_path = Some("/work/project".into());
    crate::pages::show(&mut rt.state, crate::pages::Page::Conversation);
    assert_eq!(here(&rt).as_deref(), Some("/work/project"));
    rt.state.teammates[0].folder = Some("/work/own".into());
    assert_eq!(here(&rt).as_deref(), Some("/work/own"));
    crate::pages::show(&mut rt.state, crate::pages::Page::Home);
    assert_eq!(here(&rt).as_deref(), Some("/work/project"), "Home's message is nobody's");
}

#[test]
fn ctrl_backtick_opens_and_closes_the_terminal() {
    let mut rt = window();
    // Control itself on every computer (control_on_mac): on a Mac it types a backtick with Ctrl held.
    press_with(&mut rt, Key::Text("`".into()), Mods { ctrl: true, ..Default::default() });
    assert!(rt.state.terminal.open);
    press_with(&mut rt, Key::Text("`".into()), Mods { ctrl: true, ..Default::default() });
    assert!(!rt.state.terminal.open);
}

#[test]
fn ctrl_slash_opens_and_closes_the_keyboard_shortcuts_sheet() {
    let mut rt = window();
    accel(&mut rt, '/');
    assert!(rt.state.keyboard_sheet.open);
    assert!(drawn(&rt, "keyboard-sheet"));
    accel(&mut rt, '/');
    assert!(!rt.state.keyboard_sheet.open);
    assert!(!drawn(&rt, "keyboard-sheet"));
}

// Electron App.tsx:4167–4170 toggles only Inspector. Terminal is
// mounted separately at :11144–11146; the header press at :10373–10378
// closes competing panels, but is not what the keyboard chord does.
#[test]
fn ctrl_i_opens_and_closes_the_inspector_without_closing_terminal() {
    let mut rt = window();
    rt.state.terminal.open = true;
    accel(&mut rt, 'i');
    assert!(rt.state.inspector_open);
    assert!(rt.state.terminal.open, "the chord leaves Terminal open");
    assert!(drawn(&rt, "terminal-panel"));
    assert!(drawn(&rt, "inspector-title"));
    accel(&mut rt, 'i');
    assert!(!rt.state.inspector_open);
    assert!(!drawn(&rt, "inspector-title"));
    assert!(rt.state.terminal.open && drawn(&rt, "terminal-panel"), "only Activity toggles back off");
}

#[test]
fn a_chord_never_eats_a_plain_key_typed_into_the_message_box() {
    let mut rt = window();
    // Clicked into, as a person does.
    settle(&mut rt);
    let (x, y) = rt.find("composer").expect("the message box is drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for typed in ["2", "3", "4", "5", "i", "/", "`"] {
        press_with(&mut rt, Key::Text(typed.into()), Mods::default());
    }
    assert_eq!(rt.state.draft.text, "2345i/`");
    assert!(!crate::pages::is(&rt.state, crate::pages::Page::Team) && !crate::pages::is(&rt.state, crate::pages::Page::Settings) && !rt.state.keyboard_sheet.open);
    assert!(!rt.state.inspector_open && !rt.state.terminal.open);
    assert_eq!(rt.state.rooms.active, room_screen::RoomView::None);
}

/// Ctrl+Shift (Cmd+Shift on a Mac) with `c`.
fn accel_shift(rt: &mut Runtime<State>, c: char) {
    press_with(rt, Key::Command(c), Mods { cmd: true, shift: true, ..Default::default() });
}

#[test]
fn ctrl_shift_m_opens_the_permission_mode_menu_in_place_of_the_model_picker() {
    let mut rt = window();
    accel_shift(&mut rt, 'i');
    assert_eq!(rt.state.model_menu.as_deref(), Some("tm"));
    accel_shift(&mut rt, 'm');
    assert!(rt.state.mode_menu);
    assert_eq!(rt.state.model_menu, None, "one menu at a time");
    assert!(drawn(&rt, "mode-menu") && !drawn(&rt, "model-menu"));
    accel_shift(&mut rt, 'm');
    assert!(rt.state.mode_menu, "the chord opens its menu and never closes it");
}

#[test]
fn ctrl_shift_i_opens_the_model_picker_in_place_of_the_mode_menu() {
    let mut rt = window();
    accel_shift(&mut rt, 'm');
    assert!(rt.state.mode_menu);
    accel_shift(&mut rt, 'i');
    assert_eq!(rt.state.model_menu.as_deref(), Some("tm"));
    assert!(!rt.state.mode_menu, "one menu at a time");
    assert!(drawn(&rt, "model-menu") && !drawn(&rt, "mode-menu"));
    accel_shift(&mut rt, 'i');
    assert_eq!(rt.state.model_menu.as_deref(), Some("tm"), "the chord opens its menu and never closes it");
    assert!(!rt.state.inspector_open, "Ctrl+Shift+I is the model, Ctrl+I the inspector");
}

#[test]
fn ctrl_shift_e_opens_the_model_picker_for_its_effort() {
    let mut rt = window();
    accel_shift(&mut rt, 'm');
    accel_shift(&mut rt, 'e');
    assert_eq!(rt.state.model_menu.as_deref(), Some("tm"));
    assert!(!rt.state.mode_menu);
    assert!(drawn(&rt, "model-menu"));
    accel_shift(&mut rt, 'e');
    assert_eq!(rt.state.model_menu.as_deref(), Some("tm"), "the chord opens its menu and never closes it");
}

#[test]
fn the_menu_chords_work_from_the_message_box_and_type_nothing_into_it() {
    let mut rt = window();
    settle(&mut rt);
    let (x, y) = rt.find("composer").expect("the message box is drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    press_with(&mut rt, Key::Text("so".into()), Mods::default());
    accel_shift(&mut rt, 'm');
    assert!(rt.state.mode_menu);
    accel_shift(&mut rt, 'e');
    assert_eq!(rt.state.model_menu.as_deref(), Some("tm"));
    assert_eq!(rt.state.draft.text, "so");
    // Without the chord's keys held, the letters type.
    rt.state.model_menu = None;
    settle(&mut rt);
    let (x, y) = rt.find("composer").expect("the message box is drawn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    press_with(&mut rt, Key::Text("M".into()), Mods { shift: true, ..Default::default() });
    assert!(rt.state.draft.text.ends_with('M'), "{}", rt.state.draft.text);
}

#[test]
fn a_digit_picks_that_row_in_the_open_permission_mode_menu() {
    let mut rt = window();
    accel_shift(&mut rt, 'm');
    // The chord leaves the focus where it was; a person clicks away from the message box before typing a digit.
    rt.state.draft.focused = false;
    press_with(&mut rt, Key::Text("3".into()), Mods::default());
    assert_eq!(rt.state.composer_mode.as_deref(), Some("plan"), "3 is the third row: Plan");
    assert!(!rt.state.mode_menu, "choosing closes the menu");
    assert!(!drawn(&rt, "mode-menu"));
}

/// A 4x2 red PNG, made by hand (as step_pictures_tests' own).
const TINY_PNG: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 2, 8, 6, 0, 0, 0, 127, 168, 125, 99, 0, 0, 0, 18, 73, 68, 65, 84, 120, 156, 99, 56, 161, 161, 241, 31, 25, 51, 160, 11, 0, 0, 25, 213, 16, 185, 253, 47, 204, 55, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];

#[test]
fn plus_minus_0_and_1_zoom_the_picture_in_the_viewer_fit_it_and_show_its_actual_size() {
    let dir = std::env::temp_dir().join(format!("locust-keys-1-{}", crate::composer::new_queue_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    std::fs::write(dir.join("chart.png"), TINY_PNG).unwrap();
    struct Gone(std::path::PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _gone = Gone(dir.clone());
    let mut rt = window();
    let folder = dir.to_string_lossy().into_owned();
    rt.update(move |s, _| {
        s.image_cache = Some(std::sync::Arc::new(rune::ImageCache::new(std::sync::Arc::new(|| {}))));
        s.teammates[0].folder = Some(folder.clone());
        s.file_view = Some((crate::reply_actions::FileTarget { path: "chart.png".into(), start: 0, end: 0 }, Ok(String::new())));
    });
    settle(&mut rt);
    let pane = "viewer-picture-pane:chart.png";
    let (x, y) = rt.find(pane).expect("the picture drawn in the viewer");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.viewer_image_view, None, "it opens fitted");
    let scale = |rt: &Runtime<State>| rt.state.viewer_image_view.map(|v| v.scale);
    let typed = |rt: &mut Runtime<State>, k: &str| press_with(rt, Key::Text(k.into()), Mods::default());
    typed(&mut rt, "+");
    let once = scale(&rt).expect("+ zooms in");
    typed(&mut rt, "=");
    let twice = scale(&rt).unwrap();
    assert!((twice / once - 1.25).abs() < 1e-6, "= is + unshifted: {once} then {twice}");
    typed(&mut rt, "-");
    assert!((scale(&rt).unwrap() - once).abs() < 1e-6, "- zooms back out");
    typed(&mut rt, "0");
    assert_eq!(rt.state.viewer_image_view, None, "0 fits it to the pane");
    typed(&mut rt, "+");
    typed(&mut rt, "+");
    typed(&mut rt, "1");
    assert!((scale(&rt).unwrap() - 1.0).abs() < 1e-6, "1 is its actual size: {:?}", scale(&rt));
    assert!(rt.state.draft.text.is_empty(), "nothing typed into the message box");
}

// Composer.tsx:1137–1140, RoutePicker.tsx:421–430: the Effort
// shortcut opens the picker *at the range input*, not at its search.
// Use a recorded local model list; pressing the shortcut does not call an agent.
#[test]
fn effort_chord_focuses_the_real_range_and_its_arrow_changes_the_pick() {
    struct Restore(Option<fn(&mut State, String)>);
    impl Drop for Restore {
        fn drop(&mut self) { crate::MODEL_REQUEST.with(|r| r.set(self.0)); }
    }
    let _restore = Restore(crate::MODEL_REQUEST.with(|r| r.replace(Some(|_, _| {}))));
    let mut s = State::default();
    crate::scenes::models_scene(&mut s);
    s.model_menu = None;
    s.demo = false;
    s.browser.initialized = true;
    crate::pages::show(&mut s, crate::pages::Page::Conversation);
    let mut rt = Runtime::new(s, crate::view, (1400., 1100.), Env::new(true, 1.));
    rt.on_key = Some(crate::on_key);
    let focus = |rt: &Runtime<State>, key: &str| rt.elements().iter()
        .any(|e| !e.exiting && e.focused && e.key.as_deref() == Some(key));
    // The model picker shortcut takes the search first.
    accel_shift(&mut rt, 'i');
    assert!(focus(&rt, "model-search"));
    assert!(drawn(&rt, "effort-scale"));
    assert_eq!(rt.state.picks["codec"].effort.as_deref(), Some("high"));
    accel_shift(&mut rt, 'e');
    assert!(focus(&rt, "effort-scale"), "the actual range takes the keys");
    assert!(!focus(&rt, "model-search"));
    press_with(&mut rt, Key::Right, Mods::default());
    assert_eq!(rt.state.picks["codec"].effort.as_deref(), Some("xhigh"));
    // Going back to model search works even when the same picker stays open.
    accel_shift(&mut rt, 'i');
    assert!(focus(&rt, "model-search"));
    assert_eq!(rt.state.picks["codec"].effort.as_deref(), Some("xhigh"));
}


// Electron App.tsx:4154–4157, 3f8b2e0b2: the same primary chord
// toggles the palette. Job259 A31 reproduced the second one leaving it open.
#[test]
fn job259_a31_the_second_palette_chord_closes_and_returns_to_the_unsent_draft() {
    let mut rt = window();
    let (x, y) = rt.find("composer").expect("the message field");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    press_with(&mut rt, Key::Text("Keep my unsent words.".into()), Mods::default());
    let focus = |rt: &Runtime<State>, key: &str| rt.elements().iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key) && e.focused);
    assert!(focus(&rt, "composer"));
    assert_eq!(rt.state.draft.text, "Keep my unsent words.");

    accel(&mut rt, 'k');
    assert!(rt.state.palette_open && rt.find("command-palette").is_some(), "the first chord opens the real palette");
    assert!(focus(&rt, "palette-query"), "the palette's own box takes focus");
    accel(&mut rt, 'k');
    assert!(!rt.state.palette_open && rt.find("command-palette").is_none(), "the second chord closes it");
    assert!(focus(&rt, "composer"), "the opening field gets focus back");
    assert_eq!(rt.state.draft.text, "Keep my unsent words.");
    assert!(rt.state.composer_mode.is_none(), "no command was run");
    assert!(rt.state.flight.is_none() && rt.state.conversations["tm"].turns.is_empty(), "nothing was sent");
}
