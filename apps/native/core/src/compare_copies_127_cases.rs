use super::*;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "locust-compare127-{}-{}", std::process::id(), crate::invariants::unique_nanos()
        ));
        fs::create_dir(&root).unwrap();
        Self(root.canonicalize().unwrap())
    }
}
impl Drop for Scratch {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn project(root: &Path) -> PathBuf {
    let path = root.join("project");
    fs::create_dir(&path).unwrap();
    run_git_text(&["init", "-q", "-b", "main"], &path).unwrap();
    run_git_text(&["config", "user.email", "fixture@locust.test"], &path).unwrap();
    run_git_text(&["config", "user.name", "Fixture"], &path).unwrap();
    fs::write(path.join("index.html"), "<h1>Todo</h1>\n").unwrap();
    run_git_text(&["add", "index.html"], &path).unwrap();
    run_git_text(&["commit", "-q", "-m", "first"], &path).unwrap();
    path
}

// apps/desktop/src/main/a-compare-root-follows-the-environment.test.ts:35
// case: is LOCUST_COMPARE_ROOT when set, and ~/.locust/compare when not
#[test]
fn compare_root_trims_override_and_defaults_to_the_profiles_compare_folder() {
    let scratch = Scratch::new();
    let fallback = scratch.0.join(".locust");
    for unset in [None, Some(""), Some("  ")] {
        assert_eq!(compare_root_from(&fallback, unset), fallback.join("compare"), "empty override leaves the profile fallback unchanged");
    }
    for (value, expected) in [(r"D:\drive-scratch\compare", r"D:\drive-scratch\compare"), ("  C:/tmp/cmp  ", "C:/tmp/cmp")] {
        assert_eq!(compare_root_from(&fallback, Some(value)), PathBuf::from(expected), "compare root trims the environment override");
    }
}

// apps/desktop/src/main/a-compare-root-follows-the-environment.test.ts:43
// case: makes, reads, keeps and removes under a set root and never touches the home one
#[test]
fn compare_copy_lifecycle_uses_only_the_configured_root() {
    let scratch = Scratch::new();
    let home = scratch.0.join("home");
    let folder = scratch.0.join("source");
    let override_path = scratch.0.join("override");
    fs::create_dir(&folder).unwrap();
    fs::create_dir_all(home.join("compare")).unwrap();
    fs::write(home.join("compare/sentinel"), "leave me alone").unwrap();
    fs::write(folder.join("page.html"), "<h1>was</h1>\n").unwrap();
    let root = compare_root_from(&home, override_path.to_str());
    let slot = CompareSlotId::A;
    let copy = make_compare_copy(&folder, "cmp_drive1", slot, &root, None).unwrap();
    assert!(copy.starts_with(&override_path), "comparison copies use the selected root");
    fs::write(copy.join("page.html"), "<h1>now</h1>\n").unwrap();
    let changes = copy_changes("cmp_drive1", slot, &root).unwrap();
    assert_eq!(changes.changed, ["page.html"], "comparison reads from the same selected root");
    assert!(changes.deleted.is_empty());
    assert!(matches!(bring_in_copy(&folder, "cmp_drive1", slot, &root).unwrap(), BringIn::Brought(files) if files == ["page.html"]));
    assert_eq!(fs::read_to_string(folder.join("page.html")).unwrap(), "<h1>now</h1>\n");
    remove_compare_copies("cmp_drive1", &root).unwrap();
    assert!(!copy.exists());
    assert!(!fs::read_dir(&root).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with("cmp_drive1")));
    assert_eq!(fs::read_dir(home.join("compare")).unwrap().count(), 1);
    assert_eq!(fs::read_to_string(home.join("compare/sentinel")).unwrap(), "leave me alone");
}

// apps/desktop/src/main/a-compare-column-works-outside-the-folder.test.ts:29
// case: is made outside the project folder, and is still one of its worktrees
#[test]
fn comparison_column_is_outside_the_project_but_registered_in_its_git_repo() {
    let scratch = Scratch::new();
    let folder = project(&scratch.0);
    let copies = scratch.0.join("elsewhere");
    let column = ensure_compare_worktree(&folder, "cmp_abc123", CompareSlotId::B, &copies, None).unwrap();
    assert!(!column.starts_with(&folder) && column.starts_with(&copies), "compare column lives outside the project");
    assert_eq!(fs::read_to_string(column.join("index.html")).unwrap().trim(), "<h1>Todo</h1>");
    let records = run_git_text(&["worktree", "list", "--porcelain"], &folder).unwrap();
    assert!(records.lines().filter_map(|line| line.strip_prefix("worktree "))
        .any(|listed| Path::new(listed).canonicalize().is_ok_and(|path| path == column)),
        "the project's Git still owns the column worktree");
}

// apps/desktop/src/main/a-kept-column-brings-its-changes-in.test.ts:63
// case: keeps its copies out of the teammates' worktrees list
#[test]
fn sibling_comparisons_are_not_teammate_worktrees() {
    let scratch = Scratch::new();
    let folder = project(&scratch.0);
    let copies = scratch.0.join("copies");
    let a = ensure_compare_worktree(&folder, "cmp_1", CompareSlotId::A, &copies, None).unwrap();
    let b = ensure_compare_worktree(&folder, "cmp_1", CompareSlotId::B, &copies, None).unwrap();
    assert!(a.is_dir() && b.is_dir());
    let records = run_git_text(&["worktree", "list", "--porcelain"], &folder).unwrap();
    let mut ids: Vec<_> = records.lines().filter_map(|line| line.strip_prefix("worktree "))
        .filter_map(|line| Path::new(line).canonicalize().ok())
        .filter(|path| path.starts_with(&copies))
        .filter_map(|path| path.file_name().map(|id| id.to_string_lossy().into_owned()))
        .collect();
    ids.sort();
    assert_eq!(ids, ["cmp_1-a", "cmp_1-b"]);
    assert!(crate::worktrees::Manager::new(&folder).list().is_empty(), "compare copies stay out of the teammates' worktrees");
    assert!(!folder.join(crate::worktrees::WORKTREE_DIR).exists());
}

// apps/desktop/src/main/a-kept-column-brings-its-changes-in.test.ts:123
// case: discards a copy and its branch, whatever is in it
#[test]
fn discard_removes_only_the_named_dirty_column_and_its_branch_twice() {
    let scratch = Scratch::new();
    let folder = project(&scratch.0);
    let copies = scratch.0.join("copies");
    let a = ensure_compare_worktree(&folder, "cmp_1", CompareSlotId::A, &copies, None).unwrap();
    let b = ensure_compare_worktree(&folder, "cmp_1", CompareSlotId::B, &copies, None).unwrap();
    run_git_text(&["checkout", "-q", "-b", "locust/compare-cmp_1-a"], &a).unwrap();
    run_git_text(&["checkout", "-q", "-b", "locust/compare-cmp_1-b"], &b).unwrap();
    fs::write(a.join("untracked.txt"), "not kept").unwrap();
    for _ in 0..2 {
        discard_compare_worktrees(&folder, "cmp_1", &[CompareSlotId::A], &copies);
        assert!(!a.exists(), "discard removes the dirty worktree");
        assert!(b.exists());
        let branches = run_git_text(&["branch", "--list", "--format=%(refname:short)", "locust/*"], &folder).unwrap();
        assert_eq!(branches.trim(), "locust/compare-cmp_1-b", "discard removes only its branch");
    }
}

/// A teammate may switch its column to a branch the person made (Commit names those `locust/<words>` too). Throwing the
/// column away took that branch, and every commit only it held, with it.
#[test]
fn discarding_a_column_never_takes_a_branch_the_person_made() {
    let scratch = Scratch::new();
    let folder = project(&scratch.0);
    let copies = scratch.0.join("copies");
    let a = ensure_compare_worktree(&folder, "cmp_1", CompareSlotId::A, &copies, None).unwrap();
    run_git_text(&["branch", "locust/fix-login"], &folder).unwrap();
    run_git_text(&["branch", "locust/cmp_1-b"], &folder).unwrap();
    run_git_text(&["branch", "locust/compare-cmp_1-a"], &folder).unwrap();
    run_git_text(&["checkout", "-q", "locust/fix-login"], &a).unwrap();
    discard_compare_worktrees(&folder, "cmp_1", &[CompareSlotId::A], &copies);
    assert!(!a.exists());
    let left = run_git_text(&["branch", "--list", "--format=%(refname:short)", "locust/*"], &folder).unwrap();
    assert_eq!(left.lines().collect::<Vec<_>>(), ["locust/cmp_1-b", "locust/compare-cmp_1-a", "locust/fix-login"],
        "a branch with a column's name that no column is on is the person's too");
    // Nor is one taken when git no longer knows of the column at all.
    run_git_text(&["branch", "locust/cmp_1-a"], &folder).unwrap();
    discard_compare_worktrees(&folder, "cmp_1", &[CompareSlotId::A], &copies);
    assert!(run_git_text(&["branch", "--list", "locust/cmp_1-a"], &folder).unwrap().contains("cmp_1-a"));
}

/// One whose name begins with the column's is the person's all the same.
#[test]
fn discarding_a_column_leaves_a_branch_that_only_begins_with_its_name() {
    let scratch = Scratch::new();
    let folder = project(&scratch.0);
    let copies = scratch.0.join("copies");
    for (branch, own) in [("locust/cmp_1-a-followup", false), ("locust/compare-cmp_1-a-2", false), ("locust/cmp_1-a", true), ("locust/compare-cmp_1-a-cmp_1-a", true)] {
        let a = ensure_compare_worktree(&folder, "cmp_1", CompareSlotId::A, &copies, None).unwrap();
        run_git_text(&["checkout", "-q", "-b", branch], &a).unwrap();
        discard_compare_worktrees(&folder, "cmp_1", &[CompareSlotId::A], &copies);
        assert!(!a.exists());
        let left = run_git_text(&["branch", "--list", "--format=%(refname:short)", branch], &folder).unwrap();
        assert_eq!(left.trim().is_empty(), own, "{branch}");
    }
}
