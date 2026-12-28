use super::*;
use rune::{ElementInfo, Env, Runtime};

const OPEN: &str = "/tmp/locust-open-workspace";

fn make_state(folder: Option<String>) -> State {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Workspace);
    s.home.folder_path = folder;
    s
}

fn window_at(mut s: State, dark: bool, smoothing: rune::FontSmoothing) -> Runtime<State> {
    s.appearance = Some(dark);
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = Runtime::with_text(s, |s, _| super::super::view(s, &Palette::new(s.appearance.unwrap_or(true))),
        (1215.0, 1100.0), Env::new(dark, 1.0), fonts);
    rt.set_font_smoothing(smoothing);
    rt.frame(0.0);
    rt
}

fn window(s: State) -> Runtime<State> {
    window_at(s, true, rune::FontSmoothing::Off)
}

fn item(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn visible(rt: &Runtime<State>, key: &str, words: &str) {
    assert_eq!(item(rt, key).text.as_deref(), Some(words));
}

fn press_at(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let xy = rt.find(key).unwrap_or_else(|| panic!("no {key} button"));
    press_at(rt, xy);
}

struct Scratch(PathBuf);
impl Scratch {
    fn path(&self) -> &Path { &self.0 }
}
impl Drop for Scratch {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn settings_store() -> (Scratch, locust_core::store::Store) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let t = Scratch(std::env::temp_dir().join(format!("locust-project-settings-{}-{n}", std::process::id())));
    let electron = t.path().join("electron");
    std::fs::create_dir_all(&electron).unwrap();
    let store = locust_core::store::Store::new(t.path().join("native"), electron).unwrap();
    (t, store)
}

fn as_project(folder: Option<String>) -> (Scratch, Runtime<State>) {
    let (t, store) = settings_store();
    let mut s = make_state(folder);
    s.settings_panel.data_folder = store.root().display().to_string();
    s.data = Some(store);
    reload(&mut s);
    (t, window(s))
}

fn check(s: &mut State, saved: &str, tries: Option<u32>) -> String {
    let folder = active_project_folder(s).unwrap();
    let key = workspace_settings::workspace_id_for(Path::new(&folder));
    if !saved.is_empty() { s.settings_panel.settings.check_commands.insert(key.clone(), saved.into()); }
    if let Some(tries) = tries { s.settings_panel.settings.check_fixes.insert(key.clone(), tries); }
    s.settings_panel.check_command.replace_text(saved);
    if let Some(store) = &s.data {
        workspace_settings::save(store, &s.settings_panel.settings).unwrap();
    }
    key
}

// Screen rule (Screens.tsx:2135–2170); no Electron renderer case for the box.
#[test]
fn the_project_page_names_the_open_folder_and_says_what_change_does() {
    let (_t, store) = settings_store();
    for dark in [false, true] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut s = make_state(Some(OPEN.into()));
            s.data = Some(store.clone());
            reload(&mut s);
            let rt = window_at(s, dark, smoothing);
            visible(&rt, "settings-project-path", OPEN);
            visible(&rt, "settings-project-warns", WARN);
            assert_eq!(item(&rt, "settings-project-choose").label.as_deref(), Some("Change"));
            let card = item(&rt, "settings-project-card");
            let folder_row = item(&rt, "settings-project-folder-row");
            let check = item(&rt, "settings-project-check");
            // Combined card and 16px inset from shell.css:25620–25624,25890–25906.
            assert_eq!(folder_row.rect[0] - card.rect[0], 16.0);
            assert_eq!(check.rect[0] - card.rect[0], 16.0);
            assert_eq!(folder_row.rect[1] - card.rect[1], 2.0);
            assert!(check.rect[1] > folder_row.rect[1] + folder_row.rect[3]);
        }
    }
}

#[test]
fn an_empty_project_asks_to_choose_not_from_the_profile_directory() {
    let (_t, rt) = as_project(None);
    visible(&rt, "settings-project-path", "Pick a project folder before the first mission.");
    assert_eq!(item(&rt, "settings-project-choose").label.as_deref(), Some("Choose folder"));
    assert!(rt.find("settings-project-warns").is_none());
    assert!(rt.find("settings-check-command").is_none());
}

#[test]
fn a_host_dialog_pick_updates_only_the_native_project_and_refreshes_the_receipt() {
    let (t, mut rt) = as_project(Some(OPEN.into()));
    let project = t.path().join("opened project");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("LOCUST.md"), "One line of directions\n").unwrap();
    let native = t.path().join("native/workspace.json");
    let electron = t.path().join("electron/workspace.json");
    let source = br#"{"path":"/sample/original","schemaVersion":1}"#;
    std::fs::write(&electron, source).unwrap();
    press(&mut rt, "settings-project-choose");
    let (kind, options) = rt.file_dialog().expect("the computer's folder chooser");
    assert_eq!(kind, rune::FileDialogKind::Folder);
    assert_eq!(options.title, PICK);
    assert_eq!(options.accept_label.as_deref(), Some("Work here"));
    assert_eq!(options.directory.as_deref(), Some(Path::new(OPEN)));
    rt.resolve_file_dialog(Some(project.clone())).unwrap();
    rt.frame(0.016);
    let expected = project.canonicalize().unwrap().display().to_string();
    visible(&rt, "settings-project-path", &expected);
    let row = item(&rt, "settings-project-brief");
    assert!(rt.elements().iter().any(|e| e.rect[1] >= row.rect[1] && e.rect[1] < row.rect[1] + row.rect[3] && e.text.as_deref() == Some("1 line briefed to every teammate before each run.")));
    assert_eq!(std::fs::read(&electron).unwrap(), source);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&std::fs::read(native).unwrap()).unwrap()["path"], expected);
}

#[test]
fn a_folder_picker_answer_after_settings_leaves_cannot_switch_the_profile() {
    let (t, mut rt) = as_project(None);
    let project = t.path().join("other");
    std::fs::create_dir(&project).unwrap();
    press(&mut rt, "settings-project-choose");
    assert!(rt.file_dialog().is_some());
    rt.update(|s, _| s.settings_panel.page = Some(SettingsPageId::App));
    rt.resolve_file_dialog(Some(project)).unwrap();
    rt.frame(0.016);
    assert!(rt.state.home.folder_path.is_none());
    assert!(!t.path().join("native/workspace.json").exists());
}

#[test]
fn an_answer_from_before_settings_reopened_cannot_change_the_project() {
    let (t, mut rt) = as_project(None);
    let project = t.path().join("other");
    std::fs::create_dir(&project).unwrap();
    press(&mut rt, "settings-project-choose");
    assert!(rt.file_dialog().is_some());
    // Reload reconstructs this section's authority, even when the active path has not changed.
    rt.update(|s, _| reload(s));
    rt.resolve_file_dialog(Some(project)).unwrap();
    rt.frame(0.016);
    assert!(rt.state.home.folder_path.is_none());
    assert!(!t.path().join("native/workspace.json").exists());
}

// case: is off until chosen: the failure is shown, with the button
#[test]
fn the_check_defaults_to_show_me_and_only_saves_when_changed() {
    let (t, mut rt) = as_project(Some(OPEN.into()));
    let ws = check(&mut rt.state, "npm test", None);
    rt.invalidate();
    rt.frame(0.016);
    assert_eq!(item(&rt, "settings-check-fix-off").label.as_deref(), Some("Show me, chosen"));
    assert!(item(&rt, "settings-check-fix-note").text.unwrap().contains("with a button to send it to the teammate"));
    assert!(item(&rt, "settings-check-save").opacity <= 0.5);
    rt.update(|s, _| s.settings_panel.check_command.replace_text(" pnpm test "));
    rt.frame(0.016);
    press(&mut rt, "settings-check-save");
    assert_eq!(workspace_settings::load(rt.state.data.as_ref().unwrap()).unwrap().check_commands[&ws], "pnpm test");
    rt.update(|s, _| s.settings_panel.check_command.replace_text(String::new()));
    rt.frame(0.016);
    assert_eq!(item(&rt, "settings-check-save").label.as_deref(), Some("Turn off"));
    press(&mut rt, "settings-check-save");
    assert!(!workspace_settings::load(rt.state.data.as_ref().unwrap()).unwrap().check_commands.contains_key(&ws));
    assert!(!t.path().join("electron/teammates.json").exists());
}

#[test]
fn a_typed_check_is_kept_when_another_window_changed_the_saved_one() {
    let (_t, mut rt) = as_project(Some(OPEN.into()));
    let ws = check(&mut rt.state, "npm test", None);
    rt.update(|s, _| s.settings_panel.check_command.replace_text("cargo test"));
    rt.frame(0.016);
    let store = rt.state.data.clone().unwrap();
    write_check_entry(&store, "checkCommands", &ws, Some(serde_json::json!("make check")), |_| true).unwrap();
    press(&mut rt, "settings-check-save");
    assert_eq!(rt.state.settings_panel.check_command.text, "cargo test", "the typed command stays");
    assert!(rt.state.settings_panel.error.contains("changed somewhere else"));
    assert_eq!(workspace_settings::load(&store).unwrap().check_commands[&ws], "make check");
    press(&mut rt, "settings-check-save");
    assert_eq!(workspace_settings::load(&store).unwrap().check_commands[&ws], "cargo test");
    assert!(rt.state.settings_panel.error.is_empty());
}

#[test]
fn a_check_that_cannot_be_saved_says_so() {
    let (_t, mut rt) = as_project(Some(OPEN.into()));
    let ws = check(&mut rt.state, "npm test", None);
    rt.update(|s, _| s.settings_panel.check_command.replace_text("npm test\nnpm run lint"));
    rt.frame(0.016);
    press(&mut rt, "settings-check-save");
    assert!(rt.state.settings_panel.error.starts_with("A check is one line"));
    assert_eq!(workspace_settings::load(rt.state.data.as_ref().unwrap()).unwrap().check_commands[&ws], "npm test");
}

// While another writer (the engine, or a second Locust) holds the team file, a folder's check is not saved over it: it
// says so, and what is on disk stays.
#[test]
fn a_folders_check_waits_for_whoever_is_writing_the_team_file() {
    let (_t, mut rt) = as_project(Some(OPEN.into()));
    let ws = check(&mut rt.state, "npm test", None);
    let store = rt.state.data.clone().unwrap();
    let save = |next: &str| write_check_entry(&store, "checkCommands", &ws, Some(serde_json::json!(next)), |_| true);
    let held = locust_core::people::hold_writes_for(&store).unwrap();
    assert!(save("pnpm test").unwrap_err().contains("Another Locust is saving this data"));
    assert_eq!(workspace_settings::load(&store).unwrap().check_commands[&ws], "npm test");
    drop(held);
    assert_eq!(save("pnpm test").unwrap().check_commands[&ws], "pnpm test");
}

// case: when on, says how many fixes at most and that each is a turn
#[test]
fn choosing_fix_tries_persists_the_count_and_show_me_clears_it() {
    let (_t, mut rt) = as_project(Some(OPEN.into()));
    let ws = check(&mut rt.state, "npm test", Some(2));
    rt.invalidate();
    rt.frame(0.016);
    assert_eq!(item(&rt, "settings-check-fix-on").label.as_deref(), Some("Send it back to fix, chosen"));
    press(&mut rt, "settings-check-fix-3");
    assert_eq!(workspace_settings::load(rt.state.data.as_ref().unwrap()).unwrap().check_fixes[&ws], 3);
    assert_eq!(item(&rt, "settings-check-fix-3").label.as_deref(), Some("3 fixes, chosen"));
    assert!(item(&rt, "settings-check-fix-note").text.unwrap().contains("3 times at most, and it stops sooner when a fix changes nothing. Each fix is one more turn."));
    press(&mut rt, "settings-check-fix-off");
    assert!(!workspace_settings::load(rt.state.data.as_ref().unwrap()).unwrap().check_fixes.contains_key(&ws));
}

// case: cannot be turned on before there is a check to run
#[test]
fn an_old_fix_button_cannot_turn_on_fixes_after_the_check_is_removed() {
    let (_t, mut rt) = as_project(Some(OPEN.into()));
    let ws = check(&mut rt.state, "npm test", None);
    rt.invalidate();
    rt.frame(0.016);
    let xy = rt.find("settings-check-fix-on").unwrap();
    rt.update(|s, _| {
        s.settings_panel.settings.check_commands.remove(&ws);
        let store = s.data.as_ref().unwrap();
        let mut file = locust_core::people::team(store).unwrap();
        file["settings"]["checkCommands"] = serde_json::json!({});
        store.save_json("teammates.json", &file).unwrap();
    });
    press_at(&mut rt, xy);
    assert!(workspace_settings::load(rt.state.data.as_ref().unwrap()).unwrap().check_fixes.is_empty());
    let off = item(&rt, "settings-check-fix-on");
    assert_eq!(off.opacity, 0.5); // shell.css:710–713
    assert!(!off.focusable);
    assert!(item(&rt, "settings-check-fix-note").text.unwrap().starts_with("Save a check first."));
}

#[test]
fn a_saved_check_can_turn_on_the_default_number_of_fixes() {
    let (_t, mut rt) = as_project(Some(OPEN.into()));
    let ws = check(&mut rt.state, "npm test", None);
    rt.invalidate();
    rt.frame(0.016);
    press(&mut rt, "settings-check-fix-on");
    assert_eq!(workspace_settings::load(rt.state.data.as_ref().unwrap()).unwrap().check_fixes[&ws], 2);
}

#[test]
fn the_project_explanation_opens_with_the_same_folder_words_as_electron() {
    let (_t, mut rt) = as_project(Some(OPEN.into()));
    let has = |rt: &Runtime<State>| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(MORE_WORDS[0]));
    assert!(!has(&rt));
    press(&mut rt, "how-it-works-project-folder");
    assert!(has(&rt));
    press(&mut rt, "how-it-works-project-folder");
    assert!(!has(&rt));
}

#[test]
fn old_copies_do_not_show_under_a_different_project_path() {
    let mut s = make_state(Some(OPEN.into()));
    let mut copies = crate::own_copies::OwnCopies::default();
    copies.folder = "/tmp/other-project".into();
    s.settings_panel.own_copies = Some(copies);
    let mut rt = window(s);
    assert!(rt.find("own-copies").is_none());
    rt.update(|s, _| s.settings_panel.own_copies.as_mut().unwrap().folder = OPEN.into());
    rt.frame(0.016);
    let card = item(&rt,"settings-project-card");
    let copies = item(&rt,"own-copies");
    assert!(copies.path.starts_with(&card.path));
}

#[test]
fn picking_the_folder_locust_is_installed_in_is_refused_and_changes_nothing() {
    // main/index.ts:5518–5556: the install folder is never a project; the workspace stays as it was.
    let install = locust_core::workspace_launch::startup_install_directory(std::env::current_exe().ok().as_deref())
        .expect("the test binary has an install folder");
    let (t, mut rt) = as_project(None);
    press(&mut rt, "settings-project-choose");
    assert!(rt.file_dialog().is_some());
    rt.resolve_file_dialog(Some(std::path::PathBuf::from(&install))).unwrap();
    rt.frame(0.016);
    assert_eq!(
        rt.state.settings_panel.project_folder.notice.as_deref(),
        Some("That is where Locust itself is installed. Pick a project folder instead.")
    );
    assert!(rt.state.home.folder_path.is_none());
    assert!(!t.path().join("native/workspace.json").exists());
}

#[cfg(unix)] // a folder link made with std::os::unix::fs::symlink
#[test]
fn an_install_folder_reached_through_a_link_is_held_as_its_real_path() {
    // The Mac CI runner's build folder is a link (~/work/gh-runner/_work/native-target -> /Volumes/...):
    // the picked folder comes back as its real path, so the install folder must be compared as one too.
    let (t, _store) = settings_store();
    let real = t.path().join("real/bin");
    std::fs::create_dir_all(&real).unwrap();
    let link = t.path().join("linked");
    std::os::unix::fs::symlink(t.path().join("real"), &link).unwrap();
    let exe = link.join("bin/locust-native");
    let held = real_install_folder(Some(&exe)).unwrap();
    assert_eq!(held, real.canonicalize().unwrap().to_str().unwrap());
    let picked = real.canonicalize().unwrap();
    assert!(locust_core::workspace_launch::is_inside_directory(picked.to_str().unwrap(), Some(&held), false));
}

// case: App.tsx:7275–7280 — the Settings picker changes folders through the window's one switch,
// so the last conversation's carry offer and mode menu do not follow into the new project.
#[test]
fn a_settings_folder_pick_goes_through_the_one_folder_switch() {
    let (t, mut rt) = as_project(Some(OPEN.into()));
    let project = t.path().join("next project");
    std::fs::create_dir(&project).unwrap();
    rt.update(|s, _| {
        s.carry_offer = Some(("codex".into(), Some("gpt".into()), None));
        s.mode_menu = true;
    });
    rt.frame(0.016);
    press(&mut rt, "settings-project-choose");
    rt.resolve_file_dialog(Some(project.clone())).unwrap();
    rt.frame(0.016);
    let expected = project.canonicalize().unwrap().display().to_string();
    assert_eq!(rt.state.home.folder_path.as_deref(), Some(expected.as_str()));
    assert!(rt.state.carry_offer.is_none(), "the old conversation's carry offer stayed after the switch");
    assert!(!rt.state.mode_menu, "the old composer's mode menu stayed open after the switch");
    assert!(crate::pages::is(&rt.state, crate::pages::Page::Settings), "the switch left Settings");
}

#[test]
fn job231_d_check_input_has_eleven_points_of_horizontal_padding() {
    let (_t,mut rt)=as_project(Some(OPEN.into()));
    let rect=item(&rt,"settings-check-command").rect;
    press_at(&mut rt,(rect[0]+2.0,rect[1]+rect[3]/2.0));
    rt.key(rune::Key::Home.into());
    rt.frame(0.032);
    let field=item(&rt,"settings-check-command");
    let caret=field.caret.expect("the actual field took focus");
    assert!((caret[0]-field.rect[0]-11.0).abs()<0.6,"field {:?}, caret {caret:?}",field.rect);
}
