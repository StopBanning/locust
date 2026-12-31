use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::cloud_tasks::{CloudState, Ran};

use super::{CloudApplyResult, CloudStartInput, CloudStartResult, CloudTaskService};

fn ran(stdout: &str, code: i32, stderr: &str) -> Ran {
    Ran::new(code, stdout, stderr)
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "{prefix}-{}-{n}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn run_with_setup<F>(git_overrides: HashMap<&'static str, Ran>, body: F)
where
    F: FnOnce(&CloudTaskService<'_>, &RefCell<Vec<Vec<String>>>),
{
    let dir = TempDir::new("locust-cloud-svc");
    let calls: RefCell<Vec<Vec<String>>> = RefCell::new(Vec::new());
    let codex = |args: &[&str], _cwd: &Path| -> Result<Ran, String> {
        calls
            .borrow_mut()
            .push(args.iter().map(|s| (*s).to_string()).collect());
        Ok(match args.get(1).copied() {
            Some("exec") => ran("https://chatgpt.com/codex/tasks/task_e_abc123\n", 0, ""),
            Some("status") => ran(
                "[READY] Update greeting in greet.js acme/widgets  •  1m ago +2/-2 • 2 files\n",
                0,
                "",
            ),
            Some("diff") => ran(
                "diff --git a/greet.js b/greet.js\n--- a/greet.js\n+++ b/greet.js\n@@ -1 +1 @@\n-a\n+b\n",
                0,
                "",
            ),
            _ => ran("Applied.\n", 0, ""),
        })
    };
    let git = |args: &[&str], _cwd: &Path| -> Result<Ran, String> {
        let cmd = args.first().copied().unwrap_or("");
        if let Some(over) = git_overrides.get(cmd) {
            return Ok(over.clone());
        }
        Ok(match cmd {
            "remote" => ran("https://github.com/acme/widgets.git\n", 0, ""),
            "rev-parse" => ran("main\n", 0, ""),
            "rev-list" => ran("0\n", 0, ""),
            _ => ran("", 0, ""),
        })
    };
    let service = CloudTaskService::new(dir.path.join("cloud-tasks.json"), &codex, &git)
        .with_now(|| "2026-09-30T12:00:00.000Z".into());
    body(&service, &calls);
}

#[test]
// case: starts on the folder's own repository and branch, and is kept
fn starts_on_the_folders_own_repository_and_branch_and_is_kept() {
    run_with_setup(HashMap::new(), |service, calls| {
        let started = service.start(CloudStartInput {
            folder: "/w".into(),
            prompt: "Make the greeting louder.".into(),
            teammate_id: None,
        });
        match started {
            CloudStartResult::Ok { task, notes } => {
                assert_eq!(task.task_id, "task_e_abc123");
                assert_eq!(task.repo, "acme/widgets");
                assert_eq!(task.branch.as_deref(), Some("main"));
                assert!(notes.is_empty());
            }
            CloudStartResult::Err { message, .. } => panic!("expected ok, got {message}"),
        }
        assert_eq!(
            calls.borrow()[0],
            vec![
                "cloud",
                "exec",
                "--env",
                "acme/widgets",
                "--branch",
                "main",
                "Make the greeting louder.",
            ]
        );
        let ids: Vec<String> = service
            .list(Some("/w"))
            .into_iter()
            .map(|t| t.task_id)
            .collect();
        assert_eq!(ids, vec!["task_e_abc123"]);
    });
}

#[test]
// case: says, before it runs, what the cloud will not see
fn says_before_it_runs_what_the_cloud_will_not_see() {
    let mut git = HashMap::new();
    git.insert("rev-list", ran("2\n", 0, ""));
    git.insert("status", ran(" M greet.js\n", 0, ""));
    run_with_setup(git, |service, _calls| {
        let started = service.start(CloudStartInput {
            folder: "/w".into(),
            prompt: "x".into(),
            teammate_id: None,
        });
        match started {
            CloudStartResult::Ok { notes, .. } => {
                assert_eq!(
                    notes,
                    vec![
                        "2 commits on main are not on GitHub, so the cloud works without them.",
                        "Uncommitted changes in this folder stay here: the cloud works from what GitHub has.",
                    ]
                );
            }
            CloudStartResult::Err { message, .. } => panic!("expected ok, got {message}"),
        }
    });
}

#[test]
// case: refuses a folder with no GitHub repository, and starts nothing
fn refuses_a_folder_with_no_github_repository_and_starts_nothing() {
    let mut git = HashMap::new();
    git.insert("remote", ran("", 2, "fatal: No such remote"));
    run_with_setup(git, |service, calls| {
        let started = service.start(CloudStartInput {
            folder: "/w".into(),
            prompt: "x".into(),
            teammate_id: None,
        });
        match started {
            CloudStartResult::Err { message, .. } => {
                assert!(message.contains("GitHub repository, and this folder has none"));
            }
            CloudStartResult::Ok { .. } => panic!("expected refusal"),
        }
        assert!(calls.borrow().is_empty());
    });
}

#[test]
// case: is followed to READY, its change fetched, and applied only when asked
fn is_followed_to_ready_its_change_fetched_and_applied_only_when_asked() {
    run_with_setup(HashMap::new(), |service, calls| {
        let _ = service.start(CloudStartInput {
            folder: "/w".into(),
            prompt: "x".into(),
            teammate_id: None,
        });
        let refreshed = service.refresh("task_e_abc123").expect("refreshed");
        assert_eq!(refreshed.status.state, CloudState::Ready);
        assert_eq!(refreshed.status.added, Some(2));
        assert_eq!(refreshed.status.removed, Some(2));
        assert_eq!(refreshed.status.files, Some(2));

        let diff = service.diff("task_e_abc123").expect("diff");
        assert!(diff.starts_with("diff --git a/greet.js"));
        assert!(!calls.borrow().iter().any(|c| c.get(1).map(String::as_str) == Some("apply")));

        match service.apply("task_e_abc123") {
            CloudApplyResult::Ok { task } => {
                assert_eq!(task.applied_at.as_deref(), Some("2026-09-30T12:00:00.000Z"));
                assert_eq!(task.status.state, CloudState::Applied);
            }
            CloudApplyResult::Err { message } => panic!("expected ok, got {message}"),
        }
        assert_eq!(
            service.apply("task_e_abc123"),
            CloudApplyResult::Err {
                message: "Its change is already in this folder.".into(),
            }
        );
    });
}

#[test]
// case: never applies a task it did not start
fn never_applies_a_task_it_did_not_start() {
    run_with_setup(HashMap::new(), |service, calls| {
        assert!(matches!(
            service.apply("task_e_someone_elses"),
            CloudApplyResult::Err { .. }
        ));
        assert!(calls.borrow().is_empty());
    });
}

#[test]
fn from_runners_reports_codex_readiness_and_environment() {
    use crate::cloud_tasks::CloudEnvironment;
    let dir = TempDir::new("locust-cloud-svc-env");
    let store = crate::store::Store::new(dir.path.join("native"), dir.path.join("electron")).unwrap();
    assert_eq!(
        super::store_path_of(&store),
        store.root().join("cloud-tasks.json")
    );
    let svc = CloudTaskService::from_runners(
        dir.path.join("cloud-tasks.json"),
        |args: &[&str], _cwd: &Path| {
            if args == ["cloud", "list", "--env", "acme/missing", "--limit", "1"] {
                Ok(ran("", 1, "environment 'acme/missing' not found"))
            } else {
                Ok(ran("", 0, ""))
            }
        },
        |_args: &[&str], _cwd: &Path| Ok(ran("", 0, "")),
    )
    .with_ready(|| false);
    assert!(!svc.codex_ready());
    assert_eq!(svc.environment("acme/ready", &dir.path), CloudEnvironment::Ready);
    assert_eq!(svc.environment("acme/missing", &dir.path), CloudEnvironment::Missing);
}

/// A damaged history is not an empty one: the new task goes on in the cloud, and the old rows stay to be repaired.
/// Codex can leave part of a change behind when it cannot apply all of it, so the folder is looked at, not guessed.
#[test]
fn a_change_that_failed_half_way_is_not_called_harmless() {
    for (left_something, says) in [(true, "Part of it may be in the folder"), (false, "Nothing in the folder was changed by Locust.")] {
        let dir = TempDir::new("locust-cloud-half");
        let codex = |args: &[&str], _: &Path| -> Result<Ran, String> {
            Ok(match args.get(1).copied() {
                Some("exec") => ran("https://chatgpt.com/codex/tasks/task_e_new\n", 0, ""),
                Some("apply") => ran("", 1, "conflict in greet.js"),
                _ => ran("", 0, ""),
            })
        };
        let diffs = std::cell::Cell::new(0);
        let git = |args: &[&str], _: &Path| -> Result<Ran, String> {
            Ok(match args[0] {
                "remote" => ran("https://github.com/acme/widgets.git\n", 0, ""),
                "rev-parse" => ran("main\n", 0, ""),
                "rev-list" => ran("0\n", 0, ""),
                "diff" => {
                    diffs.set(diffs.get() + 1);
                    ran(if left_something && diffs.get() > 1 { "+<<<<<<< ours\n" } else { "" }, 0, "")
                }
                _ => ran("", 0, ""),
            })
        };
        let service = CloudTaskService::new(dir.path.join("cloud-tasks.json"), &codex, &git);
        let started = service.start(CloudStartInput { folder: "/w".into(), prompt: "x".into(), teammate_id: None });
        assert!(matches!(started, CloudStartResult::Ok { .. }), "{started:?}");
        let CloudApplyResult::Err { message } = service.apply("task_e_new") else { panic!("it failed") };
        assert!(message.contains(says), "{message}");
    }
}

/// Windows shows a console window for a program started without this.
#[test]
fn every_program_a_cloud_task_starts_is_started_without_a_window() {
    let source = include_str!("cloud_task_service.rs");
    assert_eq!(source.matches("Command::new(").count(), source.matches("without_window(&mut Command::new(").count());
}

#[test]
fn a_history_that_cannot_be_read_is_never_written_over() {
    let dir = TempDir::new("locust-cloud-kept");
    let file = dir.path.join("cloud-tasks.json");
    std::fs::write(&file, "[{\"taskId\":\"task_e_old\"").unwrap();
    let codex = |_: &[&str], _: &Path| -> Result<Ran, String> { Ok(ran("https://chatgpt.com/codex/tasks/task_e_new\n", 0, "")) };
    let git = |args: &[&str], _: &Path| -> Result<Ran, String> {
        Ok(match args.first().copied().unwrap_or("") {
            "remote" => ran("https://github.com/acme/widgets.git\n", 0, ""),
            "rev-parse" => ran("main\n", 0, ""),
            "rev-list" => ran("0\n", 0, ""),
            _ => ran("", 0, ""),
        })
    };
    let service = CloudTaskService::new(file.clone(), &codex, &git);
    let started = service.start(CloudStartInput { folder: "/w".into(), prompt: "x".into(), teammate_id: None });
    let CloudStartResult::Ok { notes, .. } = started else { panic!("it started") };
    assert!(notes.contains(&"Locust could not save this Cloud task to its history.".to_owned()), "{notes:?}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "[{\"taskId\":\"task_e_old\"");
}

fn refusing_service<R>(exec: Ran, body: impl FnOnce(&CloudTaskService<'_>, &RefCell<Vec<Vec<String>>>) -> R) -> R {
    let dir = TempDir::new("locust-cloud-svc-refused");
    let calls: RefCell<Vec<Vec<String>>> = RefCell::new(Vec::new());
    let codex = |args: &[&str], _cwd: &Path| -> Result<Ran, String> {
        calls.borrow_mut().push(args.iter().map(|s| (*s).to_string()).collect());
        Ok(exec.clone())
    };
    let git = |args: &[&str], _cwd: &Path| -> Result<Ran, String> {
        Ok(match args.first().copied().unwrap_or("") {
            "remote" => ran("https://github.com/acme/widgets.git\n", 0, ""),
            "rev-parse" => ran("main\n", 0, ""),
            _ => ran("", 0, ""),
        })
    };
    let service = CloudTaskService::new(dir.path.join("cloud-tasks.json"), &codex, &git);
    body(&service, &calls)
}

#[test]
// case: says which repository has no environment, so the window can offer the cloud computer, and keeps nothing (27 Nov)
fn says_which_repository_has_no_environment_and_keeps_nothing() {
    let missing = ran("", 1, "Error: environment 'acme/widgets' not found; run `codex cloud` to list available environments");
    refusing_service(missing, |service, calls| {
        let started = service.start(CloudStartInput { folder: "/w".into(), prompt: "Make the greeting louder.".into(), teammate_id: None });
        let words = crate::cloud_tasks::refusal_for(&crate::cloud_tasks::CloudStartProblem::NoEnvironment { repo: "acme/widgets".into() });
        assert_eq!(started, CloudStartResult::Err { message: words, no_environment: Some("acme/widgets".into()) });
        assert_eq!(calls.borrow().len(), 1, "one exec, nothing more");
        assert!(service.list(Some("/w")).is_empty(), "a refused task is never kept");
    });
}

#[test]
// case: says any other refusal in Codex's words, with no cloud computer offer
fn says_any_other_refusal_in_codexs_words_with_no_cloud_computer_offer() {
    refusing_service(ran("", 1, "Error: rate limited, try later"), |service, _calls| {
        let started = service.start(CloudStartInput { folder: "/w".into(), prompt: "x".into(), teammate_id: None });
        assert_eq!(started, CloudStartResult::Err { message: "Codex Cloud did not start the task: Error: rate limited, try later".into(), no_environment: None });
    });
}

#[cfg(unix)]
fn with_cloud_exec_program(
    stdout: &str,
    stderr: &str,
    exit_code: i32,
    test: impl FnOnce(&CloudTaskService<'_>, &Path),
) {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new("locust-cloud-exec");
    let program = dir.path.join("codex");
    std::fs::write(
        &program,
        "#!/bin/sh\nif [ \"$1\" = --version ]; then\n  echo probe >> calls\n  echo 'codex-cli 0.179.0'\n  exit 0\nfi\nprintf '%s\\n' launch \"$#\" \"$@\" >> calls\nif [ -f mode ]; then\n  mode=$(cat mode)\n  if [ \"$mode\" = stderr ]; then dd if=/dev/zero bs=1024 count=200 >&2 2>/dev/null; fi\n  cat reply\n  if [ \"$mode\" = die ]; then kill -KILL $$; fi\n  count=0\n  while [ ! -f release ]; do\n    count=$((count + 1))\n    if [ \"$count\" -eq 100 ]; then touch timed-out; exit 1; fi\n    sleep 0.05\n  done\n  echo '{\"type\":\"turn.completed\",\"usage\":{\"input_tokens\":0,\"cached_input_tokens\":0,\"cache_write_input_tokens\":0,\"output_tokens\":0,\"reasoning_output_tokens\":0}}'\n  exit 0\nfi\ncat reply\ncat error-reply >&2\nexit $(cat exit-code)\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(dir.path.join("reply"), stdout).unwrap();
    std::fs::write(dir.path.join("error-reply"), stderr).unwrap();
    std::fs::write(dir.path.join("exit-code"), exit_code.to_string()).unwrap();
    let git = |args: &[&str], _: &Path| {
        Ok(Ran::ok(match args[0] {
            "remote" => "https://github.com/acme/widgets.git",
            "rev-parse" => "topic",
            _ => "",
        }))
    };
    let service = CloudTaskService::from_runners(
        dir.path.join("cloud-tasks.json"),
        |args, cwd| super::run_codex(&program, args, cwd),
        git,
    )
    .with_cloud_exec(|args, cwd, line| super::run_cloud_exec(&program, args, cwd, line))
    .with_cli_check(|cwd| super::installed_cli(&program, cwd));
    test(&service, &dir.path);
}

#[cfg(unix)]
#[test]
fn cloud_exec_uses_the_thread_events_and_disables_legacy_commands() {
    use crate::cloud_tasks::CloudEnvironment;

    with_cloud_exec_program(
        concat!(
            "{\"type\":\"thread.started\",\"thread_id\":\"12345678-1234-4321-8123-123456789abc\"}\n",
            "{\"type\":\"turn.started\"}\n",
            "{\"type\":\"turn.completed\",\"usage\":{\"input_tokens\":1,\"cached_input_tokens\":0,\"cache_write_input_tokens\":0,\"output_tokens\":2,\"reasoning_output_tokens\":0}}\n",
        ),
        "",
        0,
        |service, folder| {
            assert_eq!(service.environment("acme/widgets", folder), CloudEnvironment::Unknown);
            let started = service.start(CloudStartInput {
                folder: folder.to_string_lossy().into_owned(),
                prompt: "--help; do the work".into(),
                teammate_id: None,
            });
            let CloudStartResult::Ok { task, .. } = started else {
                panic!("expected a Cloud thread, got {started:?}");
            };
            assert_eq!(task.task_id, "12345678-1234-4321-8123-123456789abc");
            assert_eq!(task.branch, None);
            assert!(task.url.is_empty());
            assert_eq!(task.status.state, CloudState::Ready);
            assert_eq!(service.list(None), vec![task.clone()]);
            assert_eq!(service.refresh(&task.task_id), Some(task.clone()));
            assert!(service.diff(&task.task_id).is_none());
            assert!(matches!(service.apply(&task.task_id), CloudApplyResult::Err { .. }));
            assert_eq!(
                std::fs::read_to_string(folder.join("calls")).unwrap(),
                "probe\nlaunch\n5\nexec\n--cloud\n--json\n--\n--help; do the work\n",
            );
        },
    );
}

#[cfg(unix)]
#[test]
fn cloud_exec_lost_receipt_is_reported_without_relaunching() {
    with_cloud_exec_program("", "app-server disconnected: lost reply", 1, |service, folder| {
        let answer = service.start(CloudStartInput {
            folder: folder.to_string_lossy().into_owned(),
            prompt: "Do the work".into(),
            teammate_id: None,
        });
        assert!(matches!(
            answer,
            CloudStartResult::Err { message, no_environment: None } if message.contains("may have started")
        ));
        assert!(service.list(None).is_empty());
        assert_eq!(
            std::fs::read_to_string(folder.join("calls")).unwrap(),
            "probe\nlaunch\n5\nexec\n--cloud\n--json\n--\nDo the work\n",
        );
    });
}

#[cfg(unix)]
#[test]
fn a_cloud_task_keeps_the_first_thread_it_was_given() {
    // One start is one Cloud thread: a later thread line must not move the saved task to another one.
    with_cloud_exec_program(
        concat!(
            "{\"type\":\"thread.started\",\"thread_id\":\"12345678-1234-4321-8123-123456789abc\"}\n",
            "{\"type\":\"thread.started\",\"thread_id\":\"99999999-1234-4321-8123-123456789abc\"}\n",
        ),
        "",
        0,
        |service, folder| {
            let CloudStartResult::Ok { task, .. } = service.start(CloudStartInput {
                folder: folder.to_string_lossy().into_owned(),
                prompt: "Do the work".into(),
                teammate_id: None,
            }) else { panic!("expected a Cloud thread") };
            assert_eq!(task.task_id, "12345678-1234-4321-8123-123456789abc");
            assert_eq!(service.list(None), vec![task]);
        },
    );
}

#[cfg(unix)]
#[test]
fn a_long_diagnostic_keeps_only_its_end_in_memory() {
    let dir = TempDir::new("locust-cloud-tail");
    let script = "head -c 300000 /dev/zero | tr '\\0' x >&2; echo >&2; echo 'Error: the last words' >&2; exit 1";
    let ran = super::run_cloud_exec(Path::new("/bin/sh"), &["-c", script], &dir.path, &mut |_| {}).unwrap();
    assert_eq!(ran.code, 1);
    assert!(ran.stderr.ends_with("Error: the last words\n"), "the end is what says why it failed");
    assert_eq!(ran.stderr.len(), 64 * 1024);
}

#[cfg(unix)]
#[test]
fn cloud_exec_shows_codex_approval_words_and_keeps_the_thread() {
    let approval = "Cloud thread 12345678-1234-4321-8123-123456789abc is waiting for approval or user input. Open it in an interactive client to continue.";
    with_cloud_exec_program(
        "{\"type\":\"thread.started\",\"thread_id\":\"12345678-1234-4321-8123-123456789abc\"}\n",
        &format!("Error: {approval}\n"),
        1,
        |service, folder| {
            let result = service.start(CloudStartInput {
                folder: folder.to_string_lossy().into_owned(),
                prompt: "Do the work".into(),
                teammate_id: None,
            });
            let CloudStartResult::Ok { task, notes } = result else {
                panic!("expected a Cloud thread, got {result:?}");
            };
            assert_eq!(task.status.state, CloudState::Unknown);
            assert!(notes.iter().any(|note| note == approval));
            assert_eq!(service.list(None), vec![task]);
        },
    );
}

#[cfg(unix)]
#[test]
fn cloud_exec_shows_codex_sign_in_refusal() {
    let sign_in = "Sign in with ChatGPT and reopen Codex to use Cloud.";
    with_cloud_exec_program("", &format!("Error: {sign_in}\n"), 1, |service, folder| {
        let result = service.start(CloudStartInput {
            folder: folder.to_string_lossy().into_owned(),
            prompt: "Do the work".into(),
            teammate_id: None,
        });
        assert_eq!(result, CloudStartResult::Err { message: sign_in.into(), no_environment: None });
        assert!(service.list(None).is_empty());
    });
}

#[cfg(unix)]
#[test]
fn cloud_cli_is_checked_again_after_executable_replacement() {
    with_cloud_exec_program("", "", 0, |service, folder| {
        assert!(!service.supports_legacy_cloud(folder));
        let program = folder.join("codex");
        let source = std::fs::read_to_string(&program).unwrap();
        std::fs::write(&program, source.replace("0.179.0", "0.174.0+older")).unwrap();
        std::fs::write(
            folder.join("reply"),
            "https://chatgpt.com/codex/tasks/task_e_old\n",
        )
        .unwrap();
        let result = service.start(CloudStartInput {
            folder: folder.to_string_lossy().into_owned(),
            prompt: "--help is the prompt".into(),
            teammate_id: None,
        });
        let CloudStartResult::Ok { task, .. } = result else {
            panic!("expected a legacy task, got {result:?}");
        };
        assert_eq!(task.task_id, "task_e_old");
        assert_eq!(task.branch.as_deref(), Some("topic"));
        assert_eq!(
            std::fs::read_to_string(folder.join("calls")).unwrap(),
            "probe\nprobe\nlaunch\n8\ncloud\nexec\n--env\nacme/widgets\n--branch\ntopic\n--\n--help is the prompt\n",
        );
    });
}

#[cfg(unix)]
#[test]
fn cloud_exec_stream_disconnect_can_leave_the_turn_running() {
    let disconnect = "Error: app-server stream disconnected: Cloud stream ended. Reopen the conversation to reconnect.\n";
    for stdout in [
        "",
        concat!(
            "{\"type\":\"thread.started\",\"thread_id\":\"12345678-1234-4321-8123-123456789abc\"}\n",
            "{\"type\":\"turn.started\"}\n",
        ),
    ] {
        with_cloud_exec_program(stdout, disconnect, 1, |service, folder| {
            let result = service.start(CloudStartInput {
                folder: folder.to_string_lossy().into_owned(),
                prompt: "Do the work".into(),
                teammate_id: None,
            });
            if stdout.is_empty() {
                let CloudStartResult::Err { message, no_environment: None } = result else {
                    panic!("expected an uncertain launch, got {result:?}");
                };
                assert!(message.contains("may have started"));
                assert!(message.contains("may still be running"));
                assert!(service.list(None).is_empty());
            } else {
                let CloudStartResult::Ok { task, notes } = result else {
                    panic!("expected the retained Cloud thread, got {result:?}");
                };
                assert_eq!(task.status.state, CloudState::Unknown);
                assert!(notes.iter().any(|note| note.contains("may still be running")));
                assert_eq!(service.refresh(&task.task_id), Some(task));
            }
            assert_eq!(
                std::fs::read_to_string(folder.join("calls")).unwrap(),
                "probe\nlaunch\n5\nexec\n--cloud\n--json\n--\nDo the work\n",
            );
        });
    }
}

#[cfg(unix)]
#[test]
fn cloud_task_receipt_is_saved_before_the_child_can_finish() {
    check_streaming_cloud_task("wait", CloudState::Ready);
}

#[cfg(unix)]
#[test]
fn cloud_task_that_dies_after_its_receipt_keeps_the_same_row() {
    check_streaming_cloud_task("die", CloudState::Unknown);
}

#[cfg(unix)]
#[test]
fn cloud_task_drains_large_stderr_before_its_receipt() {
    check_streaming_cloud_task("stderr", CloudState::Ready);
}

// Linux will not start a program file that anything still holds open for writing: "Text file busy". Another thread's fork
// can hold a freshly written one for a moment, and the start of a cloud task was then refused with "Locust could not check
// the installed Codex CLI version."
#[cfg(unix)]
#[test]
fn a_codex_program_that_is_busy_for_a_moment_is_waited_for() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new("locust-cloud-busy");
    let program = dir.path.join("codex");
    std::fs::write(&program, "#!/bin/sh\necho 'codex-cli 0.179.0'\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let held_for_a_moment = || {
        let held = std::fs::OpenOptions::new().append(true).open(&program).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(held);
        })
    };

    let holder = held_for_a_moment();
    let checked = super::run_codex(&program, &["--version"], &dir.path);
    holder.join().unwrap();
    assert_eq!(checked.expect("the version check waits").stdout.trim(), "codex-cli 0.179.0");

    let holder = held_for_a_moment();
    let mut lines = Vec::new();
    let ran = super::run_cloud_exec(&program, &["exec"], &dir.path, &mut |line| lines.push(line.trim().to_owned()));
    holder.join().unwrap();
    assert_eq!(ran.expect("the cloud start waits").code, 0);
    assert_eq!(lines, ["codex-cli 0.179.0"]);
}

#[cfg(unix)]
fn check_streaming_cloud_task(mode: &str, expected: CloudState) {
    with_cloud_exec_program(
        "{\"type\":\"thread.started\",\"thread_id\":\"12345678-1234-4321-8123-123456789abc\"}\n",
        "",
        0,
        |service, folder| {
            std::fs::write(folder.join("mode"), mode).unwrap();
            let mut receipts = Vec::new();
            let result = service.start_with_receipt(
                CloudStartInput {
                    folder: folder.to_string_lossy().into_owned(),
                    prompt: "Do the work".into(),
                    teammate_id: None,
                },
                |task, _| {
                    assert_eq!(task.status.state, CloudState::Pending);
                    assert_eq!(service.list(None), vec![task.clone()]);
                    assert!(!folder.join("timed-out").exists());
                    receipts.push(task.task_id.clone());
                    std::fs::write(folder.join("release"), "").unwrap();
                },
            );
            let CloudStartResult::Ok { task, .. } = result else {
                panic!("expected the saved Cloud thread, got {result:?}");
            };
            assert_eq!(receipts, vec![task.task_id.clone()]);
            assert_eq!(task.status.state, expected);
            assert_eq!(service.list(None), vec![task]);
            assert_eq!(
                std::fs::read_to_string(folder.join("calls")).unwrap(),
                "probe\nlaunch\n5\nexec\n--cloud\n--json\n--\nDo the work\n",
            );
        },
    );
}

#[cfg(unix)]
#[test]
fn cloud_task_browser_link_uses_only_a_checked_thread_id() {
    with_cloud_exec_program(
        "{\"type\":\"thread.started\",\"thread_id\":\"12345678-1234-4321-8123-123456789abc\"}\n",
        "",
        0,
        |service, folder| {
            let result = service.start(CloudStartInput {
                folder: folder.to_string_lossy().into_owned(),
                prompt: "Do the work".into(),
                teammate_id: None,
            });
            let CloudStartResult::Ok { mut task, .. } = result else {
                panic!("expected the saved Cloud thread, got {result:?}");
            };
            let url = "https://chatgpt.com/local/12345678-1234-4321-8123-123456789abc";
            assert_eq!(task.browser_url().as_deref(), Some(url));
            assert_eq!(service.list(None)[0].browser_url().as_deref(), Some(url));
            task.task_id.push_str("/another");
            assert_eq!(task.browser_url(), None);
        },
    );
}

/// After a change that failed, the look at what it left in the folder runs no program the folder's settings name.
#[test]
fn the_look_after_a_failed_change_runs_no_program_the_folder_names() {
    let dir = TempDir::new("locust-cloud-look");
    let codex = |args: &[&str], _: &Path| -> Result<Ran, String> {
        Ok(match args.get(1).copied() {
            Some("exec") => ran("https://chatgpt.com/codex/tasks/task_e_new\n", 0, ""),
            Some("apply") => ran("", 1, "conflict in greet.js"),
            _ => ran("", 0, ""),
        })
    };
    let diffs = RefCell::new(Vec::new());
    let git = |args: &[&str], _: &Path| -> Result<Ran, String> {
        Ok(match args[0] {
            "remote" => ran("https://github.com/acme/widgets.git\n", 0, ""),
            "rev-parse" => ran("main\n", 0, ""),
            "rev-list" => ran("0\n", 0, ""),
            "diff" => {
                diffs.borrow_mut().push(args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
                ran("", 0, "")
            }
            _ => ran("", 0, ""),
        })
    };
    let service = CloudTaskService::new(dir.path.join("cloud-tasks.json"), &codex, &git);
    let started = service.start(CloudStartInput { folder: "/w".into(), prompt: "x".into(), teammate_id: None });
    assert!(matches!(started, CloudStartResult::Ok { .. }), "{started:?}");
    assert!(matches!(service.apply("task_e_new"), CloudApplyResult::Err { .. }));
    let diffs = diffs.borrow();
    assert!(!diffs.is_empty());
    for args in diffs.iter() {
        assert!(args.iter().any(|a| a == "--no-ext-diff") && args.iter().any(|a| a == "--no-textconv"), "{args:?}");
    }
}

#[test]
// case: applies the change in the folder the task was started from
fn applies_the_change_in_the_folder_the_task_was_started_from() {
    let dir = TempDir::new("locust-cloud-svc-where");
    let asked: RefCell<Vec<(Vec<String>, PathBuf)>> = RefCell::new(Vec::new());
    let codex = |args: &[&str], cwd: &Path| -> Result<Ran, String> {
        asked.borrow_mut().push((args.iter().map(|s| (*s).to_string()).collect(), cwd.to_path_buf()));
        Ok(match args.get(1).copied() {
            Some("exec") => ran("https://chatgpt.com/codex/tasks/task_e_abc123\n", 0, ""),
            Some("status") => ran("[READY] Update greeting in greet.js acme/widgets  •  1m ago +2/-2 • 2 files\n", 0, ""),
            Some("diff") => ran("diff --git a/greet.js b/greet.js\n--- a/greet.js\n+++ b/greet.js\n@@ -1 +1 @@\n-a\n+b\n", 0, ""),
            _ => ran("Applied.\n", 0, ""),
        })
    };
    let git = |args: &[&str], _cwd: &Path| -> Result<Ran, String> {
        Ok(match args.first().copied().unwrap_or("") {
            "remote" => ran("https://github.com/acme/widgets.git\n", 0, ""),
            "rev-parse" => ran("main\n", 0, ""),
            "rev-list" => ran("0\n", 0, ""),
            _ => ran("", 0, ""),
        })
    };
    let service = CloudTaskService::new(dir.path.join("cloud-tasks.json"), &codex, &git)
        .with_now(|| "2026-09-30T12:00:00.000Z".into());
    let started = service.start(CloudStartInput { folder: "/w".into(), prompt: "x".into(), teammate_id: None });
    assert!(matches!(started, CloudStartResult::Ok { .. }), "{started:?}");
    service.refresh("task_e_abc123").expect("refreshed");
    assert!(matches!(service.apply("task_e_abc123"), CloudApplyResult::Ok { .. }));
    let asked = asked.borrow();
    let applied: Vec<&PathBuf> = asked.iter().filter(|(args, _)| args.get(1).map(String::as_str) == Some("apply")).map(|(_, cwd)| cwd).collect();
    assert_eq!(applied, [&PathBuf::from("/w")]);
    let command = asked.iter().find(|(args, _)| args.get(1).is_some_and(|arg| arg == "apply")).unwrap();
    assert_eq!(command.0, ["cloud", "apply", "task_e_abc123"]);
}
