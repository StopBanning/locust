//! The Electron continuation creates one separate worktree. No Claude command or actual terminal is launched.
use super::*;
use std::cell::RefCell;
use std::process::Command;

const ID: &str = "cc_abcdef";
const SESSION: &str = "session_0123456789";
const HERE: &str = "locust-cloud-abcdef-here";

fn fixture_launch() -> Option<ClaudeLaunch> {
    Some(ClaudeLaunch {
        discovered_path: "/fixture/claude".into(),
        executable_path: "/fixture/claude".into(),
        prefix_args: Vec::new(),
        env: None,
    })
}

struct World {
    root: PathBuf,
    seen_git: RefCell<Vec<Vec<String>>>,
    seen_windows: RefCell<Vec<WindowRun>>,
}

impl World {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("locust-cloud-continue-{}", crate::invariants::unique_nanos()));
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        Self { root, seen_git: RefCell::new(Vec::new()), seen_windows: RefCell::new(Vec::new()) }
    }

    fn folder(&self) -> &str {
        self.root.to_str().unwrap()
    }

    fn target(&self) -> String {
        self.root.join(".claude/worktrees").join(HERE).to_str().unwrap().into()
    }

    fn cloud(&self, id: &str, fail_git: bool, fail_window: bool) -> ClaudeCloud<'_> {
        let git_dir = self.root.join(".git");
        let cloud = self.git_cloud(id).with_git(move |args, cwd, stdin| {
            assert_eq!(cwd, self.folder());
            assert_eq!(stdin, None);
            self.seen_git.borrow_mut().push(args.iter().map(|arg| (*arg).into()).collect());
            GitRan {
                code: i32::from(fail_git && args.starts_with(&["worktree", "add"])),
                stdout: git_dir.display().to_string(),
                stderr: String::new(),
            }
        });
        cloud.with_run_window(move |run| {
            self.seen_windows.borrow_mut().push(run.clone());
            if fail_window { Err("Not opened".into()) } else { Ok(()) }
        })
    }

    fn git_cloud(&self, id: &str) -> ClaudeCloud<'_> {
        let cloud = ClaudeCloud::new(self.root.join("sessions.json"), CloudPlatform::Darwin, fixture_launch);
        cloud.write_sessions(&[ClaudeCloudSession {
            id: ID.into(),
            started_at: "2026-12-01T03:00:00Z".into(),
            prompt: "Test".into(),
            folder: self.folder().into(),
            teammate_id: None,
            session_id: Some(id.into()),
            url: None,
            title: None,
            note: None,
        }]).unwrap();
        cloud
    }

    fn git(&self, args: &[&str]) {
        let out = Command::new("git").args(args).current_dir(crate::child_paths::ordinary(&self.root).unwrap()).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

// case: A cloud terminal teleports the validated id instead of resuming a local session.
#[test]
fn the_terminal_teleports_a_validated_id_instead_of_resuming() {
    let w = World::new();
    assert_eq!(w.cloud(SESSION, false, false).continue_in_terminal(ID, w.folder(), SESSION), CloudSendResult::Ok);
    let windows = w.seen_windows.borrow();
    assert_eq!(windows[0].args, ["--teleport", "session_0123456789"]);
    assert_eq!(windows[0].file, "/fixture/claude");
    assert_eq!(windows[0].kind, WindowKind::ScriptTerminal);
}

// case: A cloud terminal refuses the invalid session id %j.
#[test]
fn terminal_rejects_each_unsafe_session_word_with_no_git_or_window() {
    for id in ["", "--cloud", "a & calc", "%PATH%", "a;b", "a\nb"] {
        let w = World::new();
        assert!(matches!(w.cloud(id, false, false).continue_in_terminal(ID, w.folder(), id), CloudSendResult::Err { .. }), "{id:?}");
        assert!(w.seen_git.borrow().is_empty());
        assert!(w.seen_windows.borrow().is_empty());
    }
}

// case: Continuing a cloud session creates a detached worktree without touching its folder or reading worktree.
#[test]
fn continuation_uses_a_detached_checkout_at_the_terminal_only_path() {
    let w = World::new();
    assert_eq!(w.cloud(SESSION, false, false).continue_in_terminal(ID, w.folder(), SESSION), CloudSendResult::Ok);
    let target = w.target();
    let child=crate::child_paths::text(Path::new(&target)).unwrap();
    assert_eq!(w.seen_git.borrow()[1], ["worktree", "add", "--detach", &child, "HEAD"]);
    assert_eq!(w.seen_windows.borrow()[0].cwd, target);
}

// case: An invalid stored cloud id creates no worktree and opens nothing.
#[test]
fn invalid_or_replaced_saved_session_never_creates_a_checkout() {
    let w = World::new();
    for (stored, expected) in [("a & calc", "a & calc"), ("session_0987654321", SESSION)] {
        assert!(matches!(
            w.cloud(stored, false, false).continue_in_terminal(ID, w.folder(), expected),
            CloudSendResult::Err { .. }
        ));
    }
    assert!(w.seen_git.borrow().is_empty());
    assert!(w.seen_windows.borrow().is_empty());
}

// case: A worktree creation failure opens no terminal and preserves any earlier copy.
#[test]
fn a_failed_add_does_not_open_or_remove_the_earlier_copy() {
    let w = World::new();
    let earlier = PathBuf::from(w.target());
    fs::create_dir_all(&earlier).unwrap();
    fs::write(earlier.join("notes.txt"), "earlier copy").unwrap();
    assert!(matches!(w.cloud(SESSION, true, false).continue_in_terminal(ID, w.folder(), SESSION), CloudSendResult::Err { .. }));
    assert!(w.seen_windows.borrow().is_empty());
    assert!(!w.seen_git.borrow().iter().any(|args| args.contains(&"remove".to_owned())));
    assert_eq!(fs::read_to_string(earlier.join("notes.txt")).unwrap(), "earlier copy");
}

// case: A terminal launch failure removes only the newly created clean worktree without force.
#[test]
fn a_failed_terminal_only_attempts_non_forcing_cleanup_of_its_fresh_copy() {
    let w = World::new();
    assert_eq!(w.cloud(SESSION, false, true).continue_in_terminal(ID, w.folder(), SESSION),
        CloudSendResult::Err { message: "Not opened".into() });
    let target = w.target();
    let child=crate::child_paths::text(Path::new(&target)).unwrap();
    assert_eq!(w.seen_git.borrow()[2], ["worktree", "remove", &child]);
}

// case: Real git makes a fresh terminal checkout while the original folder keeps its uncommitted work.
#[test]
fn a_real_detached_checkout_gets_head_and_leaves_the_persons_written_work_untouched() {
    let w = World::new();
    w.git(&["init", "-q", "-b", "main"]);
    w.git(&["config", "user.email", "test@example.com"]);
    w.git(&["config", "user.name", "Test"]);
    fs::write(w.root.join("cart.txt"), "committed").unwrap();
    w.git(&["add", "cart.txt"]);
    w.git(&["commit", "-qm", "Fixture"]);
    fs::write(w.root.join("cart.txt"), "uncommitted").unwrap();
    let cloud = w.git_cloud(SESSION).with_run_window(|run| {
        assert_eq!(Path::new(&run.cwd).canonicalize().unwrap(),Path::new(&w.target()).canonicalize().unwrap());
        assert_eq!(fs::read_to_string(Path::new(&run.cwd).join("cart.txt")).unwrap(), "committed");
        let out = Command::new("git").args(["symbolic-ref", "-q", "HEAD"]).current_dir(crate::child_paths::ordinary(Path::new(&run.cwd)).unwrap()).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "the copied HEAD is detached");
        Ok(())
    });
    assert_eq!(cloud.continue_in_terminal(ID, w.folder(), SESSION), CloudSendResult::Ok);
    assert_eq!(fs::read_to_string(w.root.join("cart.txt")).unwrap(), "uncommitted");
}

#[test]
fn managed_cloud_or_terminal_policy_stops_continuation_before_discovery_or_git() {
    use crate::org_policy::{PolicyState, use_policy_on_this_thread};
    struct PolicyReset;
    impl Drop for PolicyReset {
        fn drop(&mut self) {
            use_policy_on_this_thread(None);
        }
    }

    let w = World::new();
    let mut cloud = w.cloud(SESSION, false, false);
    cloud.discover = Box::new(|| panic!("policy must be decided before discovery"));
    for (settings, word) in [(json!({"cloud": false}), "cloud"), (json!({"terminal": false}), "terminal")] {
        let _reset = PolicyReset;
        use_policy_on_this_thread(Some(PolicyState {
            path: "/fixture/policy.json".into(),
            present: true,
            policy: crate::org_policy::parse_policy(&settings, &mut |_| {}).unwrap(),
            error: None,
        }));
        let CloudSendResult::Err { message } = cloud.continue_in_terminal(ID, w.folder(), SESSION) else {
            panic!("policy must refuse");
        };
        assert!(message.contains(word), "{message}");
        assert!(w.seen_git.borrow().is_empty());
        assert!(w.seen_windows.borrow().is_empty());
    }
}
