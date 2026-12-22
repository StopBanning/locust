//! Keep for a column that worked in a git worktree (worktrees.ts `bringIn`): when git cannot say what the column changed,
//! Keep is refused, never read as "it changed nothing". The window removes every column's worktree after a Keep.
use super::*;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn git(args: &[&str], cwd: &Path) -> String {
    let out = std::process::Command::new("git").args(args).current_dir(cwd).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

// worktrees.ts:797: the `git diff --name-only` that lists the column's files throws on failure, and Keep says why.
#[test]
fn keep_is_refused_when_git_cannot_list_what_the_column_changed() {
    let root = Temp(std::env::temp_dir().join(format!("locust-keep-git-fails-{}", crate::invariants::unique_nanos())));
    let (folder, copies) = (root.0.join("project"), root.0.join("compare"));
    fs::create_dir_all(&folder).unwrap();
    git(&["init", "-q", "-b", "main"], &folder);
    git(&["config", "user.email", "person@locust.test"], &folder); // public-guard: allow
    git(&["config", "user.name", "The person"], &folder);
    fs::write(folder.join("cart.py"), "def total(items):\n    return 0\n").unwrap();
    git(&["add", "."], &folder);
    git(&["commit", "-q", "-m", "first"], &folder);
    let base = git(&["rev-parse", "HEAD"], &folder).trim().to_owned();
    let column = ensure_compare_worktree(&folder, "cmp_1", CompareSlotId::A, &copies, Some(&base)).unwrap();
    fs::write(column.join("cart.py"), "def total(items):\n    return sum(items)\n").unwrap();
    // A starting point git does not have: the diff fails rather than listing nothing.
    let missing = "0123456789abcdef0123456789abcdef01234567";
    let kept = bring_in_compare_worktree(&folder, "cmp_1", CompareSlotId::A, &copies, Some(missing));
    assert!(kept.is_err(), "a failed git diff must not read as no changes: {kept:?}");
    assert_eq!(fs::read_to_string(column.join("cart.py")).unwrap(), "def total(items):\n    return sum(items)\n");
}
