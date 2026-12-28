//! The 13 Dec sweep's O240: what a turn changed was diffed one file at a time, one `git diff` per changed path (two
//! when the first was empty), and all of it inside the ledger's write queue. 300 rewritten files were 300 to 600 git
//! processes while every other conversation's notes waited. Now the tracked paths are diffed in one `git diff` (and
//! one `--cached` for those it left empty), split by file, at most `MAX_OBSERVED_PATCHES` of them; every changed file
//! still has its row. These count git processes; they never time them.
use super::*;
use std::process::Command as Git;

struct Temp(std::path::PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn repo(tag: &str) -> (Temp, impl Fn(&[&str])) {
    let root = std::env::temp_dir().join(format!("locust-observed-patches-{tag}-{}", crate::invariants::unique_nanos()));
    std::fs::create_dir_all(&root).unwrap();
    let folder = root.clone();
    let git = move |args: &[&str]| {
        let out = Git::new("git").args(args).current_dir(&folder).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.email", "person@locust.test"]); // made-up person; public-guard: allow
    git(&["config", "user.name", "The person"]);
    (Temp(root), git)
}

/// The patches, the rows, and the `git diff` processes they cost.
fn observe(folder: &Path, change: impl FnOnce()) -> (BTreeMap<String, Value>, Vec<String>, Vec<Value>, u64) {
    let host = DefaultDiskHost::new();
    let before = snapshot_workspace(folder, &host).unwrap();
    change();
    let after = snapshot_workspace(folder, &host).unwrap();
    let changed = changed_paths(&before, &after);
    let diffs = git_counts::runs(folder, "diff");
    let patches = observed_patches(folder, &after, &changed, &host, Some(&before));
    let cost = git_counts::runs(folder, "diff") - diffs;
    let rows = observed_edit_events("run_1", "mission_1", "codex", 1, &changed, "2026-12-15T10:00:00.000Z", &patches, &BTreeSet::new());
    (patches, changed, rows, cost)
}

/// O240: 300 rewritten files cost at most two `git diff` processes, not 300; each file still has its row, and the
/// patches stop at `MAX_OBSERVED_PATCHES` (the rest are rows that say the file changed on disk).
#[test]
fn three_hundred_rewritten_files_cost_two_git_diffs_not_three_hundred() {
    let (t, git) = repo("many");
    for i in 0..300 {
        std::fs::write(t.0.join(format!("file_{i:03}.txt")), format!("line {i}\n")).unwrap();
    }
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    let (patches, changed, rows, cost) = observe(&t.0, || {
        for i in 0..300 {
            std::fs::write(t.0.join(format!("file_{i:03}.txt")), format!("line {i}, rewritten\n")).unwrap();
        }
    });
    assert!(cost <= 2, "{cost} git diff processes for 300 files");
    assert_eq!(changed.len(), 300);
    assert_eq!(rows.len(), 600, "every changed file keeps its row");
    assert!(patches.len() <= 50, "{} patches", patches.len());
    assert!(patches.contains_key("file_000.txt") && patches.contains_key("file_049.txt"), "the first files keep their patch");
}

/// The patch each file is given is the one its own `git diff` gives (the worktree's, else the index's), file by file:
/// odd names, a change only in the index, a deleted file, a binary, a new file, a file in a folder.
#[test]
fn each_file_gets_the_patch_its_own_diff_gives() {
    let (t, git) = repo("each");
    // NTFS disallows tab and double-quote in names; DEL still forces
    // Git's escaped-name path and a single quote is legal.
    let odd = if cfg!(windows) { ["del\u{007f}here.txt", "quote'd.txt"] } else { ["tab\there.txt", "quote\"d.txt"] };
    let names = ["plain.txt", "with space.txt", "ünïcødé.txt", "sub/dir/deep.rs", "staged.txt", "gone.txt", "picture.bin", odd[0], odd[1]];
    for name in names {
        let path = t.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("first line of {name}\nsecond\nthird\n")).unwrap();
    }
    std::fs::write(t.0.join("picture.bin"), [0u8, 1, 2, 3, 0, 255]).unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    let (patches, changed, _, _) = observe(&t.0, || {
        for name in ["plain.txt", "with space.txt", "ünïcødé.txt", "sub/dir/deep.rs", odd[0], odd[1]] {
            std::fs::write(t.0.join(name), format!("first line of {name}\nsecond, changed\nthird\n")).unwrap();
        }
        std::fs::write(t.0.join("staged.txt"), "first line of staged.txt\nstaged only\n").unwrap();
        git(&["add", "staged.txt"]);
        std::fs::remove_file(t.0.join("gone.txt")).unwrap();
        std::fs::write(t.0.join("picture.bin"), [0u8, 9, 9, 9, 0, 255]).unwrap();
        std::fs::write(t.0.join("new.txt"), "a new file\n").unwrap();
    });
    assert_eq!(changed.len(), 10, "{changed:?}");
    let host = DefaultDiskHost::new();
    for path in &changed {
        if path == "new.txt" {
            assert!(patches.contains_key(path), "the new file's patch");
            continue;
        }
        let diff = |cached: bool| {
            let mut args = vec!["diff", "--no-color", "--no-ext-diff", "--no-textconv"];
            if cached {
                args.push("--cached");
            }
            args.extend(["--", path.as_str()]);
            host.run_git(&args, &t.0).unwrap()
        };
        let mut own = diff(false);
        if own.trim().is_empty() {
            own = diff(true);
        }
        let expected = tool_patch_from(&scrub_secrets(&own).0);
        assert_eq!(patches.get(path), expected.as_ref(), "{path}");
    }
    assert!(patches.contains_key("staged.txt") && patches.contains_key("with space.txt") && patches.contains_key("gone.txt"));
}

/// A change only in the index is diffed from the index in the same batch (one `--cached` for every such file), with
/// the patch its own `git diff --cached` gives, and no file diffed alone.
#[test]
fn a_change_only_in_the_index_is_diffed_from_the_index_in_one_batch() {
    let (t, git) = repo("index");
    for name in ["plain.txt", "staged.txt", "also staged.txt"] {
        std::fs::write(t.0.join(name), format!("first line of {name}\n")).unwrap();
    }
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    let (patches, changed, _, cost) = observe(&t.0, || {
        std::fs::write(t.0.join("plain.txt"), "first line of plain.txt, changed\n").unwrap();
        for name in ["staged.txt", "also staged.txt"] {
            std::fs::write(t.0.join(name), format!("first line of {name}, staged\n")).unwrap();
            git(&["add", name]);
        }
    });
    assert_eq!(changed.len(), 3, "{changed:?}");
    assert!(cost <= 2, "{cost} git diff processes for 3 files");
    let host = DefaultDiskHost::new();
    for name in ["staged.txt", "also staged.txt"] {
        let own = host.run_git(&["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--cached", "--", name], &t.0).unwrap();
        let expected = tool_patch_from(&scrub_secrets(&own).0);
        assert!(expected.is_some(), "{name}");
        assert_eq!(patches.get(name), expected.as_ref(), "{name}");
    }
    assert!(patches.contains_key("plain.txt"));
}
