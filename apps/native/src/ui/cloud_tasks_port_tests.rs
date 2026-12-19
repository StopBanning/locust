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

fn ready_claude() -> State {
    let mut s = state();
    add_claude(&mut s);
    let diff = concat!(
        "diff --git a/app.rs b/app.rs\n",
        "--- a/app.rs\n+++ b/app.rs\n@@ -1 +1 @@\n-old\n+new\n",
        "diff --git a/notes.txt b/notes.txt\nnew file mode 100644\n",
        "--- /dev/null\n+++ b/notes.txt\n@@ -0,0 +1 @@\n+note\n",
    );
    s.cloud.rows.insert(SESSION.into(), Row {
        expanded: true,
        reading: Some(ClaudeCloudReading::Ok {
            exchanges: Vec::new(),
            checked_at: "2026-12-01T03:00:00Z".into(),
            diff: Some(diff.into()),
            change_too_big: false,
            note: None,
        }),
        ..Default::default()
    });
    s
}

fn themed(s: State, dark: bool) -> Runtime<State> {
    fn render(s: &State, cx: &mut Cx<State>) -> El {
        row().w_full().h_full().justify_end().children(beside(s, &Palette::new(cx.env().system_dark)))
    }
    let mut rt = Runtime::new(s, render, (1000.0, 1200.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

// case: CloudTasks.tsx:467–481, shell.css:21059–21084, the file's name, status and
// LineCounts are distinct in the rendered head, with the full diff just underneath.
#[test]
fn claude_cloud_read_shows_named_colored_file_headers_above_actual_diffs() {
    for dark in [true, false] {
        let rt = themed(ready_claude(), dark);
        let els = rt.elements();
        let header = |key: &str| els.iter().position(|e| e.key.as_deref() == Some(key)).expect("file header");
        let first = header("cloud-session-file-head-cloud_a-app.rs");
        let second = header("cloud-session-file-head-cloud_a-notes.txt");
        let in_head = |e: &ElementInfo, head| {
            let mut at = e.parent;
            while let Some(i) = at {
                if i == head { return true; }
                at = els[i].parent;
            }
            false
        };
        let word = |head, words: &str| els.iter().find(|e| in_head(e, head) && e.text.as_deref() == Some(words))
            .unwrap_or_else(|| panic!("file heading did not paint {words}"));
        let l = Look::new(dark);
        let p = Palette::new(dark);
        assert_eq!(word(first, "app.rs").text_color, Some(l.c("text-primary")), "path is primary ink");
        assert_eq!(word(first, "+1").text_color, Some(crate::changes_panel::line_count_ink(&p, true)));
        assert_eq!(word(first, "−1").text_color, Some(crate::changes_panel::line_count_ink(&p, false)));
        assert!(!els.iter().any(|e| in_head(e, first) && e.text.as_deref() == Some("modified")));
        assert_eq!(word(second, "added").text_color, Some(l.c("text-muted")), "status is muted ink");
        let f = element(&rt, "cloud-session-file-cloud_a-app.rs");
        let g = element(&rt, "cloud-session-file-cloud_a-notes.txt");
        let delta = |a: f32, b: f32| (a - b).abs() < 0.05;
        assert!(delta(g.rect[1] - f.rect[1] - f.rect[3], l.t.px("space-4")), "space-4 between review files");
        let owner = els.iter().position(|e| e.key.as_deref() == f.key.as_deref()).unwrap();
        let diff = els.iter().find(|e| e.key.as_deref() == Some("diff-view") && e.parent == Some(owner))
            .expect("full diff is in its file section");
        let h = els[first].rect;
        assert!(delta(diff.rect[1] - h[1] - h[3], l.t.px("space-2")), "space-2 below the header");
    }
}

// case: CloudTasks.tsx:438–440, 483–487 and shell.css:23300–23304, 22608–22612;
// the reading is inset below the note, and Apply sits in its own compact action band.
#[test]
fn claude_cloud_read_insets_its_first_note_and_keeps_apply_compact() {
    let rt = draw(ready_claude());
    let reading = element(&rt, "cloud-session-read-cloud_a");
    let status = rt.elements().into_iter().find(|e| e.role == "status"
        && e.text.as_deref().is_some_and(|words| words.starts_with("Updated")))
        .expect("the read shows its status");
    assert!((status.rect[1] - reading.rect[1] - Look::new(true).t.px("space-3")).abs() < 0.05,
        "the first read note sits one space-3 below the start of the read region");
    let band = element(&rt, "cloud-session-read-actions-cloud_a");
    let apply = element(&rt, "cloud-session-apply-cloud_a");
    assert!((band.rect[0] - apply.rect[0]).abs() < 0.05 && apply.rect[2] + 20.0 < band.rect[2],
        "the primary action starts at the leading edge and only fits its own words");
}

fn close_ink(rt: &Runtime<State>) -> [f32; 4] {
    let g = element(rt, "cloud-tasks-close-glyph").rect;
    rt.instances.iter()
        .filter(|i| i.rect[0] >= g[0] - 0.5 && i.rect[1] >= g[1] - 0.5
            && i.rect[0] + i.rect[2] <= g[0] + g[2] + 0.5
            && i.rect[1] + i.rect[3] <= g[1] + g[3] + 0.5 && i.fill[3] > 0.0)
        .max_by(|a, b| a.fill[3].total_cmp(&b.fill[3])).expect("Close paints its glyph").fill
}

// case: CloudTasks.tsx:95–97 and shell.css:21173–21190; Close's ink and wash
// transition together and stop moving once the pointer stays put.
#[test]
fn claude_cloud_close_hover_interpolates_its_ink_and_then_goes_idle() {
    for dark in [true, false] {
        let mut rt = themed(state(), dark);
        let l = Look::new(dark);
        let close = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(x, y)| (*x - y).abs() < 0.012);
        let rest = l.c("text-muted").premul(1.0);
        let primary = l.c("text-primary").premul(1.0);
        assert!(close(close_ink(&rt), rest));
        let (x, y) = rt.find("cloud-tasks-close").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(f64::from(crate::look::motion::CLAUDE_CLOUD_CONTROL_HOVER_SECONDS) / 2.0);
        assert!(element(&rt, "cloud-tasks-close").hover > 0.0);
        assert!(!close(close_ink(&rt), rest) && !close(close_ink(&rt), primary), "Close's ink is on its way");
        for _ in 0..15 { rt.frame(0.02); }
        assert!(close(close_ink(&rt), primary), "Close reaches text-primary on hover");
        assert!(!rt.frame(0.02), "settled hover requests no frame");
        rt.pointer_move(1.0, 1100.0);
        for _ in 0..15 { rt.frame(0.02); }
        assert!(close(close_ink(&rt), rest));
        assert!(!rt.frame(0.02), "settled leave requests no frame");
    }
}

// CloudTasks.tsx:432–434, shell.css:248–269 and :11272–11285. Check the
// removal control without sending any provider request.
#[test]
fn cloud_remove_fades_the_hover_and_releases_its_active_scale_at_once() {
    let mut s = state();
    add_claude(&mut s);
    let mut rt = draw(s);
    let key = "cloud-session-forget-cloud_a";
    let css = ELECTRON_SHELL.split_once(".lc-iconbutton:active:not(:disabled) {").unwrap().1;
    let active = css.split_once("scale(").unwrap().1.split_once(')').unwrap().0.parse::<f32>().unwrap();
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_move(x, y);
    for _ in 0..3 { rt.frame(0.02); }
    let hover = element(&rt, key).hover;
    assert!(hover > 0.05 && hover < 0.95, "the CSS background is still changing: {hover}");
    rt.pointer_down(x, y);
    rt.frame(0.0);
    assert!((element(&rt, key).scale - active).abs() < 0.0001);
    rt.pointer_move(0.0, 0.0);
    rt.pointer_up(0.0, 0.0);
    rt.frame(0.0);
    assert_eq!(element(&rt, key).scale, 1.0);
    assert_eq!(rt.state.cloud.panel.claude.as_ref().unwrap().sessions.len(), 1);
}
