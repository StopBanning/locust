//! Real Settings pane and buttons; native host folder creation with only the file-manager launch faked.
use super::*;
use crate::own_commands_ui::own_commands_ui_tests as command_fixtures;
use rune::{ElementInfo, Env, Runtime};

fn window(mut s: State) -> Runtime<State> {
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Chat);
    let mut rt = Runtime::new(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)), (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn take_jobs(rt: &mut Runtime<State>) {
    let (send, recv) = std::sync::mpsc::channel();
    let wake: rune::Waker = std::sync::Arc::new(move || { let _ = send.send(()); });
    rt.state.own_commands.settings.read.set_waker(wake.clone());
    for (_, open) in &rt.state.own_commands.settings.opening {
        open.set_waker(wake.clone());
    }
    loop {
        crate::own_commands_ui::poll(&mut rt.state, &mut Tx::default());
        let settings = &rt.state.own_commands.settings;
        if !settings.read.is_pending() && settings.opening.is_empty() {
            crate::own_commands_ui::poll(&mut rt.state, &mut Tx::default());
            rt.invalidate();
            rt.frame(0.0);
            return;
        }
        recv.recv().unwrap();
    }
}

fn item(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no Settings element {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = item(rt, key).rect;
    let (x, y) = (x + w * 0.5, y + h * 0.5);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn words(rt: &Runtime<State>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

fn opener(path: &Path) -> Result<(), String> {
    if !path.is_dir() { return Err("The host did not make the commands folder.".into()) }
    Err(format!("Refused by the opener: {}", path.display()))
}

// case: opens a commands folder the host names, never one the window names
#[test]
fn settings_chat_opens_only_the_hosts_global_and_current_project_command_folders() {
    let (dir, mut s) = command_fixtures::state();
    s.own_commands.settings.open_for_test = Some(opener);
    let mut rt = window(s);
    take_jobs(&mut rt);
    for (key, label, path) in [
        ("chat-commands-open-global", "Open your commands folder", "electron/commands"),
        ("chat-commands-open-project", "Open this folder's commands", "work/.locust/commands"),
    ] {
        assert_eq!(item(&rt, key).label.as_deref(), Some(label));
        assert!(!dir.0.join(path).exists());
        press(&mut rt, key);
        assert_eq!(rt.state.own_commands.settings.opening.len(), 1, "the press queues one job");
        take_jobs(&mut rt);
        assert!(dir.0.join(path).is_dir());
        assert_eq!(item(&rt, "chat-commands-refusal").text.as_deref(),
            Some(format!("Refused by the opener: {}", dir.0.join(path).display()).as_str()));
    }
    assert!(!dir.0.join("electron/command-allows.json").exists(), "opening a folder does not allow its commands");
}

#[test]
fn settings_chat_project_open_refuses_without_a_project() {
    let (dir, mut s) = command_fixtures::state();
    s.home.folder_path = None;
    s.own_commands.settings.open_for_test = Some(opener);
    let mut rt = window(s);
    take_jobs(&mut rt);
    press(&mut rt, "chat-commands-open-project");
    take_jobs(&mut rt);
    assert_eq!(item(&rt, "chat-commands-refusal").text.as_deref(), Some("Choose a folder first. There is nowhere to open."));
    assert!(!dir.0.join("electron/commands").exists());
}

#[test]
fn settings_chat_stale_project_button_does_not_open_either_projects_folder() {
    let (dir, mut s) = command_fixtures::state();
    s.own_commands.settings.open_for_test = Some(opener);
    let mut rt = window(s);
    take_jobs(&mut rt);
    rt.state.home.folder_path = Some(dir.0.join("next").display().to_string());
    // Intentionally no frame after switching projects: this press targets the prior frame.
    press(&mut rt, "chat-commands-open-project");
    assert!(rt.state.own_commands.settings.opening.is_empty());
    take_jobs(&mut rt);
    assert!(!dir.0.join("work/.locust/commands").exists());
    assert!(!dir.0.join("next/.locust/commands").exists());
}

#[test]
fn settings_chat_lists_markdown_from_both_origins_then_shows_how_to_write_it() {
    let (dir, mut s) = command_fixtures::state();
    command_fixtures::write(&dir.0.join("electron/commands/team/review.md"), "---\ndescription: Looks at the diff\n---\nReview\n");
    command_fixtures::write(&dir.0.join("work/.locust/commands/status.md"), "Status\n");
    s.teammates.push(locust_core::engine::Teammate {
        id: "chosen".into(), name: "Other".into(), role: "Code".into(), runtime: None,
        model: None, account: None, busy: false, runs_in: "ask".into(),
        folder: Some(dir.0.join("other").display().to_string()),
    });
    s.selected = 0;
    s.conversations.insert("chosen".into(), Conversation::default());
    command_fixtures::write(&dir.0.join("other/.locust/commands/wrong.md"), "Do not list\n");
    let mut rt = window(s);
    take_jobs(&mut rt);
    let labels = words(&rt);
    // The navigation also contains a “This folder” group; test the ordered words inside the Settings pane.
    let start = labels.iter().position(|label| label == "Your commands").expect("the Chat pane");
    let labels = &labels[start..];
    let positions: Vec<_> = [
        "Your commands",
        "Markdown files become slash commands in the chat box, next to the agents' own. Yours are on this computer. A folder's are in that folder, and only there.",
        "On this computer", "/team/review", "Looks at the diff", "This folder", "/status", "How to write one",
    ].iter().map(|needle| labels.iter().position(|words| words == needle).unwrap_or_else(|| panic!("{needle} missing: {labels:?}"))).collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]), "{labels:?}");
    assert!(!labels.iter().any(|label| label == "/wrong"));
    assert_eq!(item(&rt, "chat-commands-help").text.as_deref(), Some("The top of the file can name a description, a teammate, and a mode. The rest is the prompt. $ARGUMENTS is everything typed after the name. $1 and $2 are the words, and the last one takes the rest. With none of those, what you type is added after a blank line. A line with !`command` inserts that command's output when you choose it. One in this folder asks before it runs; one of yours runs at once. Choosing a command fills the box. Send is what sends it."));
}

#[test]
fn settings_chat_two_folder_rows_have_one_hairline_and_the_css_button_geometry() {
    let (_dir, s) = command_fixtures::state();
    let rt = window(s);
    let labels = words(&rt);
    assert!(labels.iter().any(|label| label == "None yet. Add a Markdown file to the folder."));
    assert!(labels.iter().any(|label| label == "None in this folder yet."));
    // shell.css:687,12591,25800, measured on the actual settings surface.
    let [_, global_y, _, global_h] = item(&rt, "chat-commands-global").rect;
    let [_, project_y, _, _] = item(&rt, "chat-commands-project").rect;
    let [_, open_y, _, open_h] = item(&rt, "chat-commands-open-global").rect;
    assert_eq!(open_h, 30.0);
    assert!((open_y - global_y - (global_h - open_h) / 2.0).abs() < 0.01);
    assert!(global_h >= 44.0);
    assert_eq!(project_y - (global_y + global_h), 1.0);
}
