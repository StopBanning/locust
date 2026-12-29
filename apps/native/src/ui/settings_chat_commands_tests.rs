//! Real Settings pane and buttons; native host folder creation with only the file-manager launch faked.
use super::*;
use crate::own_commands_ui::own_commands_ui_tests as command_fixtures;
use rune::{ElementInfo, Env, Runtime};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

fn window(mut s: State) -> Runtime<State> {
    crate::pages::show(&mut s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(SettingsPageId::Chat);
    let mut rt = Runtime::new(s, |s, _| crate::settings_panel::view(s, &Palette::new(true)), (1215.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

// The window drive's 60 s overall budget, not a fresh 60 s after each wake (window_drive_tests.rs:157–168).
const COMMAND_JOB_DEADLINE: Duration = Duration::from_secs(60);

fn wait_for_command_jobs(
    what: &str,
    mut poll: impl FnMut() -> Option<String>,
    mut elapsed: impl FnMut() -> Duration,
    mut wait: impl FnMut(Duration) -> Result<(), RecvTimeoutError>,
) -> Result<(), String> {
    while let Some(pending) = poll() {
        let remaining = COMMAND_JOB_DEADLINE.saturating_sub(elapsed());
        if remaining.is_zero() {
            return Err(format!("timed out waiting for {what}: {pending}"));
        }
        match wait(remaining) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout) => return Err(format!("timed out waiting for {what}: {pending}")),
            Err(RecvTimeoutError::Disconnected) => return Err(format!("wake channel closed while waiting for {what}: {pending}")),
        }
    }
    Ok(())
}

fn take_jobs(rt: &mut Runtime<State>, what: &str) {
    let (send, recv) = std::sync::mpsc::channel();
    let wake: rune::Waker = std::sync::Arc::new(move || { let _ = send.send(()); });
    rt.state.own_commands.settings.read.set_waker(wake.clone());
    for (_, open) in &rt.state.own_commands.settings.opening {
        open.set_waker(wake.clone());
    }
    // Instant is only the test watchdog; drawing still uses the fixture's time.
    let started = Instant::now();
    wait_for_command_jobs(
        what,
        || {
            crate::own_commands_ui::poll(&mut rt.state, &mut Tx::default());
            let settings = &rt.state.own_commands.settings;
            let reading = settings.read.is_pending();
            let opens = settings.opening.len();
            (reading || opens != 0).then(|| format!("read pending {reading}; {opens} folder opens pending"))
        },
        || started.elapsed(),
        |remaining| recv.recv_timeout(remaining),
    ).unwrap_or_else(|why| panic!("{why}"));
    crate::own_commands_ui::poll(&mut rt.state, &mut Tx::default());
    rt.invalidate();
    rt.frame(0.0);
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
    take_jobs(&mut rt, "the initial command lists");
    for (key, label, path) in [
        ("chat-commands-open-global", "Open your commands folder", "electron/commands"),
        ("chat-commands-open-project", "Open this folder's commands", "work/.locust/commands"),
    ] {
        assert_eq!(item(&rt, key).label.as_deref(), Some(label));
        assert!(!dir.0.join(path).exists());
        press(&mut rt, key);
        assert_eq!(rt.state.own_commands.settings.opening.len(), 1, "the press queues one job");
        take_jobs(&mut rt, label);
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
    take_jobs(&mut rt, "the command list without a project");
    press(&mut rt, "chat-commands-open-project");
    take_jobs(&mut rt, "the no-project refusal");
    assert_eq!(item(&rt, "chat-commands-refusal").text.as_deref(), Some("Choose a folder first. There is nowhere to open."));
    assert!(!dir.0.join("electron/commands").exists());
}

#[test]
fn settings_chat_stale_project_button_does_not_open_either_projects_folder() {
    let (dir, mut s) = command_fixtures::state();
    s.own_commands.settings.open_for_test = Some(opener);
    let mut rt = window(s);
    take_jobs(&mut rt, "the first project command list");
    rt.state.home.folder_path = Some(dir.0.join("next").display().to_string());
    // Intentionally no frame after switching projects: this press targets the prior frame.
    press(&mut rt, "chat-commands-open-project");
    assert!(rt.state.own_commands.settings.opening.is_empty());
    take_jobs(&mut rt, "the command list after the stale press");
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
    take_jobs(&mut rt, "the global and current project Markdown command lists");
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
    let mut rt = window(s);
    take_jobs(&mut rt, "the known empty command lists for geometry");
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

#[test]
fn settings_chat_a_stuck_poll_reports_what_it_waited_for() {
    let mut waits = 0;
    let result = wait_for_command_jobs(
        "the two command lists",
        || Some("read pending true; 0 folder opens pending".into()),
        || Duration::ZERO,
        |remaining| {
            waits += 1;
            assert_eq!(remaining, Duration::from_secs(60));
            Err(RecvTimeoutError::Timeout)
        },
    );
    assert_eq!(result.unwrap_err(), "timed out waiting for the two command lists: read pending true; 0 folder opens pending");
    assert_eq!(waits, 1);
}

#[test]
fn settings_chat_extra_wakes_do_not_reset_the_poll_deadline() {
    let mut times = [0, 59, 60].into_iter();
    let mut waits = Vec::new();
    let result = wait_for_command_jobs(
        "the project folder open",
        || Some("read pending false; 1 folder opens pending".into()),
        || Duration::from_secs(times.next().expect("no poll beyond the deadline")),
        |remaining| {
            waits.push(remaining);
            assert!(!remaining.is_zero(), "an expired wait must not touch the receiver");
            Ok(())
        },
    );
    assert_eq!(waits, [Duration::from_secs(60), Duration::from_secs(1)]);
    assert_eq!(result.unwrap_err(), "timed out waiting for the project folder open: read pending false; 1 folder opens pending");
}

#[test]
fn settings_chat_ending_a_poll_leaves_its_last_wake_unread() {
    let mut pending = [Some("the read".to_string()), None].into_iter();
    let mut waits = 0;
    let result = wait_for_command_jobs(
        "the listing",
        || pending.next().expect("no poll after the listing landed"),
        || Duration::from_secs(59),
        |remaining| {
            assert_eq!(remaining, Duration::from_secs(1));
            waits += 1;
            Ok(())
        },
    );
    assert_eq!(result, Ok(()));
    assert_eq!(waits, 1);
}

#[test]
fn settings_chat_a_closed_wake_channel_names_the_pending_job() {
    let result = wait_for_command_jobs(
        "the global folder open",
        || Some("read pending false; 1 folder opens pending".into()),
        || Duration::ZERO,
        |_| Err(RecvTimeoutError::Disconnected),
    );
    assert_eq!(result.unwrap_err(), "wake channel closed while waiting for the global folder open: read pending false; 1 folder opens pending");
}

#[test]
fn settings_chat_reflows_command_descriptions_beside_a_fixed_folder_button() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let tokens = include_str!("../../../desktop/src/renderer/src/tokens.css");
    assert!(css.contains("flex-wrap: wrap;\n  gap: var(--lc-space-2) var(--lc-space-4);"));
    assert!(css.contains(".lc-commandlist .lc-settingrow > .lc-button {\n  flex: none;"));
    assert!(tokens.contains("--lc-space-4: 8px;"));
    let (dir, s) = command_fixtures::state();
    let description = "Reviews the changes made in this folder";
    command_fixtures::write(&dir.0.join("electron/commands/team/review.md"),
        &format!("---\ndescription: {description}\n---\nReview\n"));
    let mut rt = window(s);
    take_jobs(&mut rt, "the described command");
    let command = "/team/review";
    let get = |rt: &Runtime<State>, words: &str| rt.elements().into_iter()
        .find(|node| node.text.as_deref() == Some(words)).unwrap();
    let name = get(&rt, command);
    let note = get(&rt, description);
    let button = item(&rt, "chat-commands-open-global");
    assert!((note.rect[0] - name.rect[0] - name.rect[2] - 8.0).abs() < 0.25);

    rt.set_viewport((535.0, 800.0), 1.0);
    for _ in 0..12 { rt.frame(0.05); }
    let name = get(&rt, command);
    let note = get(&rt, description);
    let narrow_button = item(&rt, "chat-commands-open-global");
    assert!(note.rect[1] >= name.rect[1] + name.rect[3]);
    assert!((note.rect[0] - name.rect[0]).abs() < 0.25);
    assert!(note.rect[0] + note.rect[2] <= narrow_button.rect[0] - 15.75);
    assert!((narrow_button.rect[2] - button.rect[2]).abs() < 0.25);
    assert!(narrow_button.focusable);
}

#[test]
fn settings_chat_uses_worker_wakes_and_drops_a_refusal_from_the_previous_page() {
    let (_dir, mut s) = command_fixtures::state();
    s.own_commands.settings.open_for_test = Some(opener);
    let (wake, woke) = std::sync::mpsc::channel();
    s.own_commands.set_settings_commands_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
    let mut rt = window(s);
    let timeout = Duration::from_secs(5);
    rt.update(|s, tx| { poll(s, tx); });
    woke.recv_timeout(timeout).unwrap();
    // The first look can already find the list read, when the worker was that quick: what counts is that it lands.
    rt.update(|s, tx| { poll(s, tx); });
    assert!(!rt.state.own_commands.settings.read.is_pending());
    rt.settle_all();
    rt.frame(0.0);
    assert!(rt.wake_deadline().is_none());
    press(&mut rt, "chat-commands-open-global");
    woke.recv_timeout(timeout).unwrap();
    rt.update(|s, tx| { assert!(poll(s, tx)); });
    rt.frame(0.0);
    assert!(words(&rt).iter().any(|s| s.starts_with("Refused by the opener:")));

    press(&mut rt, "chat-commands-open-project");
    rt.update(|s, _| s.settings_panel.page = Some(SettingsPageId::App));
    woke.recv_timeout(timeout).unwrap();
    rt.update(|s, tx| { poll(s, tx); });
    assert!(rt.state.own_commands.settings.opening.is_empty());
    assert!(rt.state.own_commands.settings.refusal.is_none());
}

#[test]
fn job256_s3_the_command_lists_distinguish_pending_unreadable_and_empty() {
    let (dir, s) = command_fixtures::state();
    // A non-directory is a portable unreadable command root; no command is run.
    std::fs::write(dir.0.join("electron/commands"), b"not a command directory").unwrap();
    command_fixtures::write(&dir.0.join("work/.locust/commands/status.md"), "Status\n");
    let mut rt = Box::new(window(s));
    assert!(words(&rt).iter().any(|label| label == "Reading commands…"));
    assert!(!words(&rt).iter().any(|label| label.starts_with("None yet.") || label == "None in this folder yet."));
    take_jobs(&mut rt, "the independent command receipts");
    assert!(words(&rt).iter().any(|label| label == "The command list could not be read."));
    assert!(words(&rt).iter().any(|label| label == "/status"));
    assert!(!words(&rt).iter().any(|label| label.starts_with("None yet.")));
    assert_eq!(std::fs::read(dir.0.join("electron/commands")).unwrap(), b"not a command directory");
}
