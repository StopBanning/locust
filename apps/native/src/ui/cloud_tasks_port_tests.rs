//! CloudTasks.tsx and the pinned Electron shell, measured on the pane the real app mounts.
//! No system terminal, browser, engine installation, provider or poll is used.
use super::*;
use locust_core::cloud_tasks::{CloudState, CloudStatus, CloudTask, Ran};
use rune::{Cx, ElementInfo, Env, Runtime};
use std::sync::atomic::{AtomicU64, Ordering};

const ELECTRON_SHELL: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const HERE: &str = "/fixture/project";
const OLD_URL: &str = "https://chatgpt.com/codex/tasks/cloud_1";
const CLAUDE_URL: &str = "https://claude.ai/code/session_1";
const TASK: &str = "cloud_1";
const SESSION: &str = "cloud_a";

fn state() -> State {
    let mut s = State::default();
    s.cloud.open = true;
    s.home.folder_path = Some(HERE.into());
    s.cloud.codex.place = Some(CloudWhere { repo: Some("acme/notes".into()), branch: Some("main".into()), ..Default::default() });
    s.cloud.codex.tasks.push(CloudTask {
        task_id: TASK.into(),
        url: OLD_URL.into(),
        runtime: "codex".into(),
        repo: "acme/notes".into(),
        branch: None,
        prompt: "Review the migration notes".into(),
        folder: HERE.into(),
        created_at: "2026-12-01T03:00:00Z".into(),
        teammate_id: None,
        status: CloudStatus { state: CloudState::Ready, title: None, added: None, removed: None, files: None },
        applied_at: None,
    });
    s
}

fn add_claude(s: &mut State) {
    s.cloud.panel.claude = Some(ClaudeSide { picked: false, sessions: vec![ClaudeCloudSession {
        id: SESSION.into(),
        started_at: "2026-12-01T03:00:00Z".into(),
        prompt: "Review the migration notes from Claude".into(),
        folder: HERE.into(),
        teammate_id: None,
        session_id: Some("session_0123456789".into()),
        url: Some(CLAUDE_URL.into()),
        title: None,
        note: None,
    }] });
}

fn draw(s: State) -> Runtime<State> {
    fn render(s: &State, _: &mut Cx<State>) -> El {
        row().w_full().h_full().justify_end().children(beside(s, &Palette::new(true)))
    }
    let mut rt = Runtime::new(s, render, (800.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

struct World(std::path::PathBuf);

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// No provider binary can start even if a mutated guard dispatches.
fn fake_store(s: &mut State) -> World {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("locust-cloud-port-{}-{}", std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(root.join("electron/mission-ledger")).unwrap();
    s.data = Some(Store::new(root.join("native"), root.join("electron")).unwrap());
    s.cloud.codex.make = Some(Arc::new(|store: &Store| {
        let file = locust_core::cloud_task_service::store_path_of(store);
        locust_core::cloud_task_service::CloudTaskService::from_runners(file,
            |_args: &[&str], _cwd: &std::path::Path| Ok(Ran::ok("")),
            |_args: &[&str], _cwd: &std::path::Path| Ok(Ran::ok("")))
    }));
    World(root)
}

#[test]
fn the_cloud_panel_uses_the_viewers_head_and_places_the_problem_first() {
    assert!(ELECTRON_SHELL.contains("border-left: 1px solid var(--lc-border-hairline);\n  background: var(--lc-bg-chrome);"));
    assert!(ELECTRON_SHELL.contains(".lc-cloudtasks__problem {\n  margin: 0;\n  color: var(--lc-amber-text);"));
    let mut s = state();
    add_claude(&mut s);
    s.cloud.codex.problem = Some("The cloud refused this fixture.".into());
    s.cloud.codex.place = Some(CloudWhere { folder_name: Some("This fixture".into()), ..Default::default() });
    let mut rt = draw(s);
    let pane = element(&rt, "cloud-tasks-beside");
    let head = element(&rt, "cloud-tasks");
    let cloud = element(&rt, "cloud-tasks-icon");
    let title = element(&rt, "cloud-tasks-title");
    let title_where = element(&rt, "cloud-tasks-where");
    let problem = element(&rt, "codex-cloud-problem");
    let claude = element(&rt, "cloud-session-cloud_a");
    let where_else = element(&rt, "cloud-tasks-elsewhere");
    let codex = element(&rt, "codex-task-cloud_1");
    let l = Look::new(true);
    assert_eq!(pane.rect[2], 420.0);
    assert_eq!(pane.fill, l.c("bg-chrome"));
    assert_eq!(&cloud.rect[2..], &[14.0, 14.0]);
    assert_eq!(cloud.rect[0] - head.rect[0], 12.0);
    assert!(title.rect[1] < title_where.rect[1]);
    // shell.css:24–30,20917–20929,21152–21167. Body/mono line boxes use the
    // inherited 1.55; the 1px rule is in the box, as are 8px pads and the gap.
    assert!((head.rect[3] - (13.5 * 1.55 + 11.5 * 1.55 + 16.0 + 1.0 + 1.0)).abs() < 0.1);
    assert_eq!(problem.text_color, Some(l.c("amber-text")));
    assert!(problem.rect[1] < claude.rect[1] && claude.rect[1] < where_else.rect[1] && where_else.rect[1] < codex.rect[1]);
    let close = element(&rt, "cloud-tasks-close");
    assert_eq!(&close.rect[2..], &[19.0, 19.0]);
    press(&mut rt, "cloud-tasks-close");
    assert!(!rt.state.cloud.open);
}

#[test]
fn a_ready_task_has_a_diff_mark_and_a_waiting_task_has_the_small_amber_dot() {
    assert!(ELECTRON_SHELL.contains("width: 7px;\n  height: 7px;\n  border-radius: 50%;\n  background: var(--lc-amber);"));
    let mut rt = draw(state());
    let icon = element(&rt, "cloud-action-icon-diff");
    assert_eq!(&icon.rect[2..], &[13.0, 13.0]);
    assert!(rt.find("cloud-task-pending-dot").is_none());
    rt.state.cloud.codex.tasks[0].status.state = CloudState::Pending;
    let rt = draw(rt.state);
    let dot = element(&rt, "cloud-task-pending-dot");
    assert_eq!(&dot.rect[2..], &[7.0, 7.0]);
    assert_eq!(dot.radius, 3.5);
    assert_eq!(dot.fill, Look::new(true).c("amber"));
    assert!(dot.loop_phase.is_some(), "a pending dot breathes on Rune's render clock");
    assert!(rt.find("codex-task-apply-cloud_1").is_none());
}

#[test]
fn a_change_press_reads_only_that_tasks_diff_and_can_hide_it() {
    let mut s = state();
    let _world = fake_store(&mut s);
    let mut rt = draw(s);
    press(&mut rt, "codex-task-diff-cloud_1");
    let open = rt.state.cloud.codex.open.as_ref().expect("the press requests a diff");
    assert_eq!(open.task_id, TASK);
    assert!(open.loading);
    assert!(rt.state.cloud.codex.applying.is_none(), "showing does not apply");
    press(&mut rt, "codex-task-diff-cloud_1");
    assert!(rt.state.cloud.codex.open.is_none(), "second press hides it");
}

#[test]
fn apply_does_not_act_if_the_folder_or_ready_state_changed_after_drawing() {
    for folder_changed in [true, false] {
        let mut s = state();
        let _world = fake_store(&mut s);
        let mut rt = draw(s);
        if folder_changed {
            rt.state.home.folder_path = Some("/fixture/another-folder".into());
        } else {
            rt.state.cloud.codex.tasks[0].status.state = CloudState::Applied;
        }
        press(&mut rt, "codex-task-apply-cloud_1");
        assert!(rt.state.cloud.codex.applying.is_none(), "an old enabled Apply did not launch");
    }
}

#[test]
fn an_old_apply_does_not_start_while_a_different_cloud_apply_is_pending() {
    let mut s = state();
    let _world = fake_store(&mut s);
    let mut rt = draw(s);
    rt.state.cloud.codex.applying = Some("already-started".into());
    press(&mut rt, "codex-task-apply-cloud_1");
    assert_eq!(rt.state.cloud.codex.applying.as_deref(), Some("already-started"));
}

#[test]
fn an_old_open_button_does_not_open_a_replaced_cloud_address() {
    let mut rt = draw(state());
    rt.state.cloud.codex.tasks[0].url = "https://chatgpt.com/codex/tasks/a-different-task".into();
    press(&mut rt, "codex-task-open-cloud_1");
    assert!(rt.state.opened_links.is_empty());
    press(&mut rt, "codex-task-open-cloud_1");
    assert_eq!(rt.state.opened_links, ["https://chatgpt.com/codex/tasks/a-different-task"]);
}

#[test]
fn an_old_remove_does_not_forget_a_session_from_the_previous_folder() {
    let mut s = state();
    add_claude(&mut s);
    let mut rt = draw(s);
    let remove = element(&rt, "cloud-session-forget-cloud_a");
    assert_eq!(&remove.rect[2..], &[28.0, 28.0]); // Later .lc-iconbutton, shell.css:17683–17693.
    rt.state.home.folder_path = Some("/fixture/another-folder".into());
    press(&mut rt, "cloud-session-forget-cloud_a");
    assert_eq!(rt.state.cloud.panel.claude.as_ref().unwrap().sessions.len(), 1);
    rt.state.home.folder_path = Some(HERE.into());
    press(&mut rt, "cloud-session-forget-cloud_a");
    assert!(rt.state.cloud.panel.claude.as_ref().unwrap().sessions.is_empty());
}

#[test]
fn an_old_claude_web_press_does_not_open_an_address_from_a_different_folder() {
    let mut s = state();
    add_claude(&mut s);
    let mut rt = draw(s);
    rt.state.home.folder_path = Some("/fixture/another-folder".into());
    press(&mut rt, "cloud-session-web-cloud_a");
    assert!(rt.state.opened_links.is_empty());
    rt.state.home.folder_path = Some(HERE.into());
    press(&mut rt, "cloud-session-web-cloud_a");
    assert_eq!(rt.state.opened_links, [CLAUDE_URL]);
}

#[test]
fn a_ready_codex_apply_calls_the_handler_for_the_selected_task() {
    let mut s = state();
    let _world = fake_store(&mut s);
    let mut rt = draw(s);
    press(&mut rt, "codex-task-apply-cloud_1");
    assert_eq!(rt.state.cloud.codex.applying.as_deref(), Some(TASK));
}

#[test]
fn a_claude_apply_press_cannot_write_the_old_folder_or_an_already_applied_change() {
    let mut s = state();
    add_claude(&mut s);
    // The provider is not installed in this fixture. Applying is synchronous window state;
    // the absence of a Store means there is no worker and no possible disk change.
    s.cloud.rows.insert(SESSION.into(), Row {
        expanded: true,
        reading: Some(ClaudeCloudReading::Ok {
            exchanges: Vec::new(),
            checked_at: "2026-12-01T03:00:00Z".into(),
            diff: None,
            change_too_big: true,
            note: None,
        }),
        ..Default::default()
    });
    let mut rt = draw(s);
    rt.state.home.folder_path = Some("/fixture/another-folder".into());
    press(&mut rt, "cloud-session-apply-cloud_a");
    assert!(!rt.state.cloud.rows[SESSION].applying);
    rt.state.home.folder_path = Some(HERE.into());
    rt.state.cloud.rows.get_mut(SESSION).unwrap().applied = true;
    press(&mut rt, "cloud-session-apply-cloud_a");
    assert!(!rt.state.cloud.rows[SESSION].applying);
}

fn with_terminal_fixture(s: &mut State) -> World {
    let world = fake_store(s);
    s.cloud.make = Some(Arc::new(|store, reads| {
        use locust_core::claude_cloud::{CloudPlatform, ClaudeLaunch};
        ClaudeCloud::new(locust_core::claude_cloud::store_path_of(store), CloudPlatform::Darwin, || {
            Some(ClaudeLaunch { discovered_path: "/fixture/claude".into(), executable_path: "/fixture/claude".into(),
                prefix_args: Vec::new(), env: None })
        }).with_reads(reads).with_run_window(|_| panic!("this fixture has no saved session and cannot open a window"))
    }));
    world
}

// case: A known cloud row offers a terminal copy and explains visibility and phone steering.
#[test]
fn a_known_session_offers_and_dispatches_the_terminal_copy_with_its_visibility_note() {
    let mut s = state();
    add_claude(&mut s);
    let _world = with_terminal_fixture(&mut s);
    let mut rt = draw(s);
    assert_eq!(element(&rt, "cloud-session-terminal-cloud_a").label.as_deref(), Some("Continue in terminal"));
    let words = element(&rt, "cloud-session-terminal-note-cloud_a").text.unwrap();
    assert!(words.contains("fresh worktree") && words.contains("Locust does not see what happens there"));
    assert!(words.contains("/remote-control"));
    press(&mut rt, "cloud-session-terminal-cloud_a");
    assert!(rt.state.cloud.rows[SESSION].opening_terminal);
    assert_eq!(element(&rt, "cloud-session-terminal-cloud_a").label.as_deref(), Some("Opening terminal…"));
}

#[test]
fn an_old_terminal_press_does_not_use_a_replaced_session_or_duplicate_a_pending_read() {
    let mut s = state();
    add_claude(&mut s);
    let _world = with_terminal_fixture(&mut s);
    let mut rt = draw(s);
    rt.state.cloud.panel.claude.as_mut().unwrap().sessions[0].session_id = Some("session_9876543210".into());
    press(&mut rt, "cloud-session-terminal-cloud_a");
    assert!(!rt.state.cloud.rows.get(SESSION).is_some_and(|row| row.opening_terminal));
    rt.state.cloud.rows.entry(SESSION.into()).or_default().checking = true;
    press(&mut rt, "cloud-session-terminal-cloud_a");
    assert!(!rt.state.cloud.rows[SESSION].opening_terminal);
}
