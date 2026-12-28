//! Electron's `a-folder-cannot-make-locust-run-its-program.test.ts` (2 cases): a repository's own config can name a
//! program for git to run, and `core.fsmonitor` runs on every `git status`. Locust's own looks never run it.
use std::path::{Path, PathBuf};

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(args: &[&str], cwd: &Path) {
    let out = std::process::Command::new("git").args(args).current_dir(crate::child_paths::ordinary(cwd).unwrap()).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A real repository whose config names an fsmonitor that leaves a mark, as Electron's `hostile()` makes it.
fn hostile() -> (Temp, PathBuf) {
    let p = std::env::temp_dir().join(format!("locust-hostile-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&p).unwrap();
    let root = Temp(std::fs::canonicalize(&p).unwrap());
    let marker = root.0.join("fsmonitor-ran.txt");
    git(&["init", "-q", "-b", "main"], &root.0);
    git(&["config", "user.email", "smoke@locust.test"], &root.0);
    git(&["config", "user.name", "Locust smoke"], &root.0);
    std::fs::write(root.0.join("NOTES.md"), "# notes\n").unwrap();
    git(&["add", "NOTES.md"], &root.0);
    git(&["commit", "-q", "-m", "first"], &root.0);
    let hook_path = crate::child_paths::text(&marker).unwrap();
    #[cfg(not(windows))]
    git(&["config", "core.fsmonitor", &format!("echo ran >> \"{hook_path}\"; exit 1")], &root.0);
    #[cfg(windows)]
    {
        // Git for Windows expects a runnable hook path, not the command
        // fragment the POSIX fixture happened to execute. This is still
        // a real harmless program, including the plain-git control.
        let hook=root.0.join(".git/hooks/locust-fsmonitor-fixture.sh");
        let marker_spelling=hook_path.replace('\\',"/");
        std::fs::write(&hook,format!("#!/bin/sh\necho ran >> \"{marker_spelling}\"\nexit 1\n")).unwrap();
        let executable=crate::child_paths::text(&hook).unwrap().replace('\\',"/");
        git(&["config","core.fsmonitor",&format!("\"{executable}\"")],&root.0);
    }
    (root, marker)
}

#[test]
fn is_looked_at_by_locust_without_running_it() {
    let (root, marker) = hostile();
    assert!(crate::disk_observation::snapshot_workspace(&root.0, &crate::disk_observation::DefaultDiskHost::new()).is_some());
    assert!(!marker.exists(), "Locust's look ran the folder's program");
    // The control: the fixture is real, and plain `git status` runs it.
    git(&["status"], &root.0);
    assert!(marker.exists(), "the fixture's program should run under plain git status");
}

#[test]
fn has_a_teammates_worktree_checked_without_running_it() {
    let (root, marker) = hostile();
    let manager = crate::worktrees::Manager::new(&root.0);
    let path = manager.ensure("tm_wren", "Wren", None).expect("a worktree");
    let _ = std::fs::remove_file(&marker);
    // Removing looks at the worktree's changes first, with `git status`.
    manager.remove("tm_wren", None).expect("removed");
    assert!(!marker.exists(), "Locust's look at the worktree ran the folder's program");
    assert!(!path.exists(), "the worktree is gone");
}

#[test]
fn is_read_for_the_cloud_and_for_a_scout_fix_without_running_it() {
    let (root, marker) = hostile();
    let folder = crate::child_paths::text(&root.0).unwrap();
    assert_eq!(crate::claude_cloud::git_run(&["status", "--porcelain"], &folder, None).code, 0);
    assert!(!marker.exists(), "Claude in the cloud's look ran the folder's program");
    assert_eq!(crate::cloud_task_service::git_here(&["status", "--porcelain"], &root.0).unwrap().code, 0);
    assert!(!marker.exists(), "Codex Cloud's look ran the folder's program");
    crate::scout::fix::default_fix_git(&["status", "--porcelain"], &root.0).unwrap();
    assert!(!marker.exists(), "a Scout fix's look ran the folder's program");
}

/// A program named to turn a file into text runs at every diff of that file.
#[cfg(unix)]
#[test]
fn has_its_changes_shown_without_running_its_text_program() {
    let (root, _) = hostile();
    let marker = root.0.join("textconv-ran.txt");
    git(&["config", "diff.fixture.textconv", &format!("echo ran >> \"{}\"; cat", marker.display())], &root.0);
    std::fs::write(root.0.join(".gitattributes"), "*.md diff=fixture\n").unwrap();
    std::fs::write(root.0.join("NOTES.md"), "# notes\nmore\n").unwrap();
    crate::changes::read(&root.0, None).expect("the changes are read");
    assert!(!marker.exists(), "Changes ran the folder's text program");
    // The control: plain `git diff` runs it.
    git(&["diff"], &root.0);
    assert!(marker.exists(), "the fixture's program should run under plain git diff");
}
