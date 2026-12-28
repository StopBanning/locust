//! a-task-goes-to-claudes-cloud.test.ts: `claude --cloud` needs a real terminal, so Locust opens one, and what the
//! person wrote reaches Claude Code as words, never as part of a command line cmd reads. Windows are recorded, never
//! opened.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{
    ClaudeCloud, ClaudeCloudAnswer, ClaudeLaunch, CloudAction, CloudPlatform, CloudSendResult, TASK_VARIABLE,
    WindowKind, WindowRun, WindowsCommandOptions, cloud_task_text, windows_command_line,
};

struct Store(PathBuf);

impl Store {
    fn new() -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("locust-claude-cloud-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn path(&self) -> PathBuf {
        self.0.join("claude-cloud.json")
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const CLAUDE: &str = "C:\\Users\\a b\\AppData\\Roaming\\npm\\claude.cmd";

fn claude() -> Option<ClaudeLaunch> {
    Some(ClaudeLaunch { discovered_path: CLAUDE.into(), executable_path: CLAUDE.into(), prefix_args: Vec::new(), env: None })
}

fn cloud<'a>(store: &Store, spawned: &'a RefCell<Vec<WindowRun>>, discover: fn() -> Option<ClaudeLaunch>) -> ClaudeCloud<'a> {
    ClaudeCloud::new(store.path(), CloudPlatform::Win32, discover).with_run_window(move |run: &WindowRun| {
        spawned.borrow_mut().push(run.clone());
        Ok(())
    })
}

#[test]
// case: is one line with no double quote
fn is_one_line_with_no_double_quote() {
    assert_eq!(cloud_task_text("Fix \"the\" bug\r\nthen\ttest  it"), "Fix 'the' bug then test it");
}

#[test]
// case: is never in the command line: cmd sees only a quoted variable
fn is_never_in_the_command_line_cmd_sees_only_a_quoted_variable() {
    let line = |action| windows_command_line("C:\\a b\\claude.cmd", &[], action, &WindowsCommandOptions::default()).unwrap();
    assert_eq!(line(CloudAction::Start), "/d /k \"\"C:\\a b\\claude.cmd\" --cloud \"%LOCUST_CLAUDE_CLOUD_TASK%\"\"");
    assert_eq!(line(CloudAction::Home), "/d /k \"\"C:\\a b\\claude.cmd\" --teleport\"");
}

#[test]
// case: opens Claude Code in a window of its own, in the folder, with the task in the variable -- & and | stay words
fn opens_claude_code_in_a_window_of_its_own_in_the_folder_with_the_task_in_the_variable_and_and_stay_words() {
    let store = Store::new();
    let spawned = RefCell::new(Vec::new());
    let cloud = cloud(&store, &spawned, claude);
    let sent = cloud.start("C:/work/app", "Fix the cart & run tests | report \"done\"", Some("tm_wren"), None);
    assert!(matches!(sent, ClaudeCloudAnswer::Ok { .. }));
    let spawned = spawned.borrow();
    assert_eq!(spawned.len(), 1);
    let call = &spawned[0];
    assert_eq!(call.file, "cmd.exe");
    assert_eq!(call.cwd, "C:/work/app");
    // Electron's `detached: true, windowsVerbatimArguments: true`: a console of its own, its line passed as is.
    assert_eq!(call.kind, WindowKind::Console);
    assert!(!call.args.join(" ").contains("Fix the cart"));
    assert_eq!(call.env.get(TASK_VARIABLE).map(String::as_str), Some("Fix the cart & run tests | report 'done'"));
    // Listed for this folder only, without saying where it is.
    let prompts: Vec<String> = cloud.list("C:/work/app").into_iter().map(|s| s.prompt).collect();
    assert_eq!(prompts, vec!["Fix the cart & run tests | report 'done'"]);
    assert!(cloud.list("C:/elsewhere").is_empty());
}

#[test]
fn a_visible_console_uses_only_its_checked_plan_or_refuses() {
    let store = Store::new();
    let seen = RefCell::new(Vec::new());
    let cloud = ClaudeCloud::new(store.path(), CloudPlatform::Win32, claude).with_run_window(|run| {
        let line = run.console_line.as_ref().ok_or(super::WINDOW_NOT_OPENED)?;
        seen.borrow_mut().push(line.clone());
        Ok(())
    });
    assert!(matches!(cloud.start("C:/work/app", "Write the docs.", None, None), ClaudeCloudAnswer::Ok { .. }));
    assert_eq!(seen.borrow().len(), 1);
    assert!(seen.borrow()[0].starts_with("/d /v:off /s /k "));
    assert!(!seen.borrow()[0].contains("Write the docs."));
    assert_eq!(cloud.start("C:/work/app", "Review the 50% result.", None, None), ClaudeCloudAnswer::Err {
        message: super::WINDOW_NOT_OPENED.into(),
    });
    assert_eq!(seen.borrow().len(), 1, "a task the raw command host cannot accept did not open a second window");
}

#[test]
fn a_console_refuses_an_unqualified_or_non_program_launcher_and_unchecked_prefix() {
    for (file, prefix) in [
        ("claude.cmd", Vec::new()),
        ("C:/work/claude.txt", Vec::new()),
        ("C:/work/Claude (copy).cmd", Vec::new()),
        ("C:/work/node.exe", vec!["C:/work/tool (copy).js".to_owned()]),
    ] {
        let store = Store::new();
        let opened = RefCell::new(0);
        let launch = move || Some(ClaudeLaunch {
            discovered_path: file.into(), executable_path: file.into(),
            prefix_args: prefix.clone(), env: Some(Default::default()),
        });
        let cloud = ClaudeCloud::new(store.path(), CloudPlatform::Win32, launch).with_run_window(|run| {
            let _ = run.console_line.as_ref().ok_or(super::WINDOW_NOT_OPENED)?;
            *opened.borrow_mut() += 1;
            Ok(())
        });
        assert_eq!(cloud.start("C:/work/app", "Write docs", None, None), ClaudeCloudAnswer::Err {
            message: super::WINDOW_NOT_OPENED.into(),
        }, "{file}");
        assert_eq!(*opened.borrow(), 0);
    }
}

#[test]
fn a_console_worker_without_a_receipt_is_not_a_definite_launch_failure() {
    let attempts = std::sync::Arc::new(AtomicU64::new(0));
    let worker = attempts.clone();
    let outcome = super::cloud_console_worker(move |_answer| {
        worker.fetch_add(1, Ordering::SeqCst);
        // The stand-in worker leaves without a receipt. Its outcome is not known.
    });
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(outcome, Err("Locust could not confirm that the window for Claude Code opened. Check before opening it again.".into()));
    assert_eq!(super::cloud_console_worker(|answer| { let _ = answer.send(Err(super::WINDOW_NOT_OPENED.into())); }),
        Err(super::WINDOW_NOT_OPENED.into()));
    assert_eq!(super::cloud_console_worker(|answer| { let _ = answer.send(Ok(())); }), Ok(()));
}

#[cfg(windows)]
#[test]
fn a_real_windows_console_can_start_a_system_cmd_and_refuses_an_impossible_launch() {
    let store = Store::new();
    let root = std::env::var_os("SystemRoot").expect("Windows system root");
    let cmd = PathBuf::from(root).join("System32").join("cmd.exe");
    assert_eq!(super::spawn_cloud_console(&cmd, "/d /v:off /s /c exit 0", &store.0, &Default::default()), Ok(()));
    let missing = store.0.join("not-a-program.exe");
    assert_eq!(super::spawn_cloud_console(&missing, "/d /v:off /s /c exit 0", &store.0, &Default::default()),
        Err(super::WINDOW_NOT_OPENED.into()));
}

#[test]
// case: brings one home with --teleport in its own folder, and forgets one on request
fn brings_one_home_with_teleport_in_its_own_folder_and_forgets_one_on_request() {
    let store = Store::new();
    let spawned = RefCell::new(Vec::new());
    let cloud = cloud(&store, &spawned, claude).with_git_changes(|_: &str| None);
    let ClaudeCloudAnswer::Ok { session } = cloud.start("C:/work/app", "Write the docs", None, None) else { panic!("not sent") };
    assert_eq!(cloud.home(&session.id), CloudSendResult::Ok);
    {
        let spawned = spawned.borrow();
        assert!(spawned[1].args[0].ends_with("--teleport\""), "{}", spawned[1].args[0]);
        assert_eq!(spawned[1].cwd, "C:/work/app");
        assert_eq!(spawned[1].env.get(TASK_VARIABLE), None);
    }
    cloud.forget(&session.id);
    assert!(cloud.list("C:/work/app").is_empty());
    assert!(matches!(cloud.home(&session.id), CloudSendResult::Err { .. }));
}

#[test]
// case: says so, and opens nothing, when Claude Code is not installed or the task is empty
fn says_so_and_opens_nothing_when_claude_code_is_not_installed_or_the_task_is_empty() {
    let spawned = RefCell::new(Vec::new());
    let none_store = Store::new();
    assert_eq!(
        cloud(&none_store, &spawned, || None).start("C:/work", "Do it", None, None),
        ClaudeCloudAnswer::Err { message: "Claude Code is not installed here. Settings > AI agents shows how to add it.".into() }
    );
    let store = Store::new();
    assert!(matches!(cloud(&store, &spawned, claude).start("C:/work", "  \n ", None, None), ClaudeCloudAnswer::Err { .. }));
    assert!(spawned.borrow().is_empty());
}
