use super::*;

struct Repository(PathBuf);
impl Drop for Repository {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn comparison_worktree(name: &str, slot: CompareSlotId) -> (Repository, PathBuf) {
    let root = Repository(std::env::temp_dir().join(format!("locust-keep-{}-{}", std::process::id(), crate::invariants::unique_nanos())));
    let project = root.0.join("project");
    fs::create_dir_all(&project).unwrap();
    run_git_text(&["init", "-q", "-b", "main"], &project).unwrap();
    run_git_text(&["config", "user.email", "smoke@locust.test"], &project).unwrap();
    run_git_text(&["config", "user.name", "Locust smoke"], &project).unwrap();
    fs::write(project.join("NOTES.md"), "# notes\n").unwrap();
    run_git_text(&["add", "NOTES.md"], &project).unwrap();
    run_git_text(&["commit", "-q", "-m", "first"], &project).unwrap();
    let head = git_head(&project).unwrap();
    let tree = ensure_compare_worktree(&project, name, slot, &root.0.join("copies"), Some(&head)).unwrap();
    let branch = format!("locust/compare-{name}-{}", slot.as_str());
    run_git_text(&["checkout", "-q", "-b", &branch], &tree).unwrap();
    assert!(run_git_text(&["branch", "--format=%(refname:short)"], &project).unwrap().lines().any(|line| line == branch));
    (root, tree)
}

fn assert_branch_gone(repo: &Repository, name: &str, slot: CompareSlotId) {
    let project = repo.0.join("project");
    discard_compare_worktrees(&project, name, &[slot], &repo.0.join("copies"));
    let branches = run_git_text(&["branch", "--format=%(refname:short)"], &project).unwrap();
    assert_eq!(branches.lines().collect::<Vec<_>>(), ["main"], "Keep must not leave a recorded compare branch");
}

// apps/desktop/src/main/a-kept-comparison-leaves-no-branches.test.ts:40
// case: is discarded with its branch, as before
#[test]
fn compare_discard_drops_the_actual_worktree_and_branch() {
    let (root, tree) = comparison_worktree("cmp_x", CompareSlotId::A);
    assert_branch_gone(&root, "cmp_x", CompareSlotId::A);
    assert!(!tree.exists());
}

// apps/desktop/src/main/a-kept-comparison-leaves-no-branches.test.ts:49
// case: takes its branch with it even when its folder was removed first
#[test]
fn compare_discard_uses_the_branch_record_after_its_folder_is_gone() {
    let (root, tree) = comparison_worktree("cmp_y", CompareSlotId::B);
    fs::remove_dir_all(tree).unwrap();
    assert_branch_gone(&root, "cmp_y", CompareSlotId::B);
}

// apps/desktop/src/main/a-kept-comparison-leaves-no-branches.test.ts:60
// case: reads a tree's branch from `git worktree list --porcelain`, by path
#[test]
fn recorded_compare_branch_uses_its_path_not_the_first_branch() {
    let (root, found, absent) = if cfg!(windows) {
        ("C:/r", Path::new(r"C:\r\.locust\worktrees\t"), Path::new("C:/elsewhere"))
    } else {
        ("/r", Path::new("/r/.locust/worktrees/t"), Path::new("/elsewhere"))
    };
    let porcelain = format!("worktree {root}\nHEAD abc\nbranch refs/heads/main\n\nworktree {root}/.locust/worktrees/t\nHEAD def\nbranch refs/heads/locust/compare-t\n");
    assert_eq!(crate::worktrees::recorded_branch_of(&porcelain, found), "locust/compare-t");
    assert_eq!(crate::worktrees::recorded_branch_of(&porcelain, absent), "");
}
