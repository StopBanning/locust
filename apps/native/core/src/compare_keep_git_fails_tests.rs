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
    let out = std::process::Command::new("git").args(args).current_dir(crate::child_paths::ordinary(cwd).unwrap()).output().unwrap();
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

// compare-copies.ts:227 `inFolder`: only a path that leaves the folder is refused. A colon or a backslash is a letter in
// a file's name on a Mac or Linux.
#[cfg(unix)]
#[test]
fn keep_brings_in_a_file_with_a_colon_or_a_backslash_in_its_name() {
    let root = Temp(std::env::temp_dir().join(format!("locust-keep-odd-names-{}", crate::invariants::unique_nanos())));
    let (folder, copies) = (root.0.join("project"), root.0.join("compare"));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("notes: draft.md"), "one\n").unwrap();
    let copy = make_compare_copy(&folder, "cmp_1", CompareSlotId::A, &copies, None).unwrap();
    fs::write(copy.join("notes: draft.md"), "one\ntwo\n").unwrap();
    fs::write(copy.join("a\\b.txt"), "new\n").unwrap();
    assert_eq!(
        bring_in_copy(&folder, "cmp_1", CompareSlotId::A, &copies),
        Ok(BringIn::Brought(vec!["a\\b.txt".into(), "notes: draft.md".into()]))
    );
    assert_eq!(fs::read_to_string(folder.join("notes: draft.md")).unwrap(), "one\ntwo\n");
    assert_eq!(fs::read_to_string(folder.join("a\\b.txt")).unwrap(), "new\n");
    for outside in ["../x", "a/../../x", "/x", "a//b", "."] {
        assert!(in_folder(&folder, outside).is_err(), "{outside}");
    }
}

// compare-copies.ts:303-307,360: the judge's 6,000 are characters, not bytes: 5,000 in Japanese are 15,000 bytes.
#[test]
fn a_judge_reads_as_much_of_a_change_in_japanese_as_in_english() {
    let whole = "語".repeat(5_000);
    assert_eq!(bounded_copy_diff(&whole), whole);
    assert_eq!(bounded_copy_diff(&"語".repeat(6_001)), format!("{}\n{COPY_DIFF_CUT}", "語".repeat(6_000)));

    // Two files whose changes together fit are both read: the first alone is past 6,000 bytes.
    let root = Temp(std::env::temp_dir().join(format!("locust-judge-japanese-{}", crate::invariants::unique_nanos())));
    let (folder, copies) = (root.0.join("project"), root.0.join("compare"));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("a.txt"), "one\n").unwrap();
    let copy = make_compare_copy(&folder, "cmp_2", CompareSlotId::A, &copies, None).unwrap();
    fs::write(copy.join("a.txt"), format!("{}\n", "語".repeat(2_500))).unwrap();
    fs::write(copy.join("b.txt"), "the second file\n").unwrap();
    let read = copy_diff(&folder, "cmp_2", CompareSlotId::A, &copies, None).unwrap();
    assert!(read.contains("the second file") && !read.contains(COPY_DIFF_CUT), "{} characters", read.chars().count());
}

// index.ts:10079 (`discardCompareTrees`): emptying Trash takes a comparison's worktrees out of the person's repository,
// records and `locust/` branches both, and leaves every other branch alone.
#[test]
fn emptying_trash_leaves_no_worktree_or_branch_of_a_comparison_in_the_project() {
    use crate::compare::{CompareRoute, CompareStore, CreateCompareInput};
    let root = Temp(std::env::temp_dir().join(format!("locust-trash-worktrees-{}", crate::invariants::unique_nanos())));
    let folder = root.0.join("project");
    fs::create_dir_all(&folder).unwrap();
    git(&["init", "-q", "-b", "main"], &folder);
    git(&["config", "user.email", "person@locust.test"], &folder); // public-guard: allow
    git(&["config", "user.name", "The person"], &folder);
    fs::write(folder.join("cart.py"), "one\n").unwrap();
    git(&["add", "."], &folder);
    git(&["commit", "-q", "-m", "first"], &folder);
    git(&["branch", "mine"], &folder);

    let store = crate::store::Store::new(root.0.join("native"), root.0.join("electron")).unwrap();
    let ledger = store.ledger_dir().unwrap();
    fs::create_dir_all(&ledger).unwrap();
    let compares = CompareStore::from_store(&store).unwrap();
    let made = compares
        .create(CreateCompareInput {
            teammate_id: None,
            prompt: "Which?".into(),
            routes: vec![CompareRoute::new("claude", "fable"), CompareRoute::new("codex", "gpt-6-astra")],
            changes: true,
            changes_in: None,
            blind: false,
            base: Some(git(&["rev-parse", "HEAD"], &folder).trim().to_owned()),
            rerun_of: None,
        })
        .unwrap();
    let copies = compare_root(&store);
    for (slot, mission) in [(CompareSlotId::A, "m_a"), (CompareSlotId::B, "m_b")] {
        let copy = ensure_compare_worktree(&folder, &made.compare_id, slot, &copies, made.base.as_deref()).unwrap();
        // The teammate put its work on a branch of Locust's while it was there.
        git(&["switch", "-q", "-c", &format!("locust/{}", copy.file_name().unwrap().to_string_lossy())], &copy);
        compares.add_turn(&made.compare_id, slot, mission).unwrap();
        let line = serde_json::json!({"recordType": "mission.created", "metadata": {"missionId": mission, "prompt": "Which?"}});
        fs::write(ledger.join(format!("{mission}.jsonl")), format!("{line}\n")).unwrap();
        crate::trash::delete_mission(&ledger, mission, &[]).unwrap();
    }
    assert_eq!(git(&["branch", "--list", "locust/*"], &folder).lines().count(), 2);

    assert_eq!(crate::trash::empty_trash(&store).unwrap(), 2);
    assert_eq!(git(&["worktree", "list", "--porcelain"], &folder).matches("worktree ").count(), 1, "only the project itself");
    assert_eq!(git(&["branch", "--list", "--format=%(refname:short)"], &folder), "main\nmine\n");
}
