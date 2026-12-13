//! Fixtures exercise the app's plain-copy and git diff paths without any remotes.
use super::*;

struct Held {
    home: PathBuf,
    folder: PathBuf,
    root: PathBuf,
    copy: PathBuf,
    base: Option<String>,
}

impl Drop for Held {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.home); }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

impl Held {
    fn make(gitted: bool) -> Self {
        let home = std::env::temp_dir().join(format!("locust-case-copy-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
        let folder = home.join("project");
        let root = home.join("private-model-name");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&root).unwrap();
        fs::write(folder.join("sum.js"), "export const sum = (a, b) => a - b\n").unwrap();
        fs::write(folder.join("old.txt"), "remove this\n").unwrap();
        let (copy, base) = if gitted {
            git(&folder, &["init", "--quiet"]);
            git(&folder, &["add", "."]);
            git(&folder, &["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "--no-verify", "-qm", "Starting point"]); // public-guard: allow
            let base = git(&folder, &["rev-parse", "HEAD"]).trim().to_owned();
            let copy = ensure_compare_worktree(&folder, "cmp_privateIdentity", CompareSlotId::B, &root, Some(&base)).unwrap();
            (copy, Some(base))
        } else {
            (make_compare_copy(&folder, "cmp_privateIdentity", CompareSlotId::B, &root, None).unwrap(), None)
        };
        Self { home, folder, root, copy, base }
    }
    fn diff(&self) -> Result<String, String> {
        copy_diff(&self.folder, "cmp_privateIdentity", CompareSlotId::B, &self.root, self.base.as_deref())
    }
    fn plain_edit(&self) {
        fs::write(self.copy.join("sum.js"), "export const sum = (a, b) => a + b\n").unwrap();
        fs::write(self.copy.join("new.txt"), "new work\n").unwrap();
        fs::remove_file(self.copy.join("old.txt")).unwrap();
    }
    fn assert_no_paths(&self, diff: &str) {
        for path in [&self.root, &self.copy, &self.folder] {
            assert!(!diff.contains(path.to_str().unwrap()));
        }
        assert!(!diff.contains("cmp_privateIdentity") && !diff.contains("private-model-name"));
    }
    fn bring(&self) -> BringIn {
        bring_in_copy(&self.folder, "cmp_privateIdentity", CompareSlotId::B, &self.root).unwrap()
    }
}

#[test]
fn actual_worktree_diff_is_against_the_held_base_and_does_not_stage() {
    // apps/desktop/src/main/a-judge-reads-each-columns-work.test.ts:113
    // case: includes committed, staged, unsaved, new and deleted work against the saved base, never the moving project HEAD
    let held = Held::make(true);
    fs::write(held.copy.join("sum.js"), "export const sum = (a, b) => a + b\n").unwrap();
    git(&held.copy, &["add", "sum.js"]);
    git(&held.copy, &["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "--no-verify", "-qm", "Fix sum"]); // public-guard: allow
    fs::write(held.copy.join("staged.txt"), "staged work\n").unwrap();
    git(&held.copy, &["add", "staged.txt"]);
    fs::write(held.copy.join("sum.js"), "export const sum = (a, b) => Number(a) + Number(b)\n").unwrap();
    fs::write(held.copy.join("new.txt"), "new work\n").unwrap();
    fs::remove_file(held.copy.join("old.txt")).unwrap();
    fs::write(held.folder.join("sum.js"), "the person moved on\n").unwrap();
    git(&held.folder, &["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "--no-verify", "-qam", "Project moved"]); // public-guard: allow
    let index = git(&held.copy, &["diff", "--cached"]);
    let patch = held.diff().unwrap();
    for s in ["-export const sum = (a, b) => a - b", "+export const sum = (a, b) => Number(a) + Number(b)", "File \"staged.txt\" (added):", "File \"new.txt\" (added):", "-remove this", "File \"old.txt\" (deleted):\ndeleted file mode", "new file mode"] {
        assert!(patch.contains(s), "copy diff missing {s}: {patch}");
    }
    assert!(!patch.contains("the person moved on"));
    held.assert_no_paths(&patch);
    assert_eq!(git(&held.copy, &["diff", "--cached"]), index);
}

#[test]
fn copy_diff_redacts_binary_even_when_an_attribute_calls_it_text() {
    // apps/desktop/src/main/a-judge-reads-each-columns-work.test.ts:143
    // case: names tracked and new binary files without their bodies, even when attributes force text
    let held = Held::make(true);
    fs::write(held.copy.join("sum.js"), b"private binary body\0do not inline").unwrap();
    fs::write(held.copy.join("new.bin"), b"new binary body\0do not inline").unwrap();
    fs::write(held.copy.join(".gitattributes"), "*.js diff\n").unwrap();
    let patch = held.diff().unwrap();
    assert!(patch.contains("File \"sum.js\":\nBinary file; contents not shown."), "{patch}");
    assert!(patch.contains("File \"new.bin\" (added):\nBinary file; contents not shown."), "{patch}");
    assert!(!patch.contains("binary body") && !patch.contains('\0'));
}

#[test]
fn real_copy_diff_is_bounded_without_naming_the_copy() {
    // apps/desktop/src/main/a-judge-reads-each-columns-work.test.ts:155
    // case: cuts a large real diff per column, rather than leaking the copy path or an unbounded file
    let held = Held::make(true);
    fs::write(held.copy.join("new.txt"), "new line\n".repeat(2_000)).unwrap();
    let patch = held.diff().unwrap();
    assert!(patch.len() <= COPY_DIFF_CHARS + 1 + COPY_DIFF_CUT.len());
    assert!(patch.contains(COPY_DIFF_CUT), "missing copy diff cut marker");
    held.assert_no_paths(&patch);
}

#[test]
fn only_an_existing_unchanged_copy_has_an_empty_diff() {
    // apps/desktop/src/main/a-judge-reads-each-columns-work.test.ts:164
    // case: reports no changes only for a copy that exists and still has no changes
    let held = Held::make(true);
    let mut plain = Held::make(false);
    assert_eq!(held.diff().unwrap(), "");
    assert_eq!(plain.diff().unwrap(), "");
    fs::remove_dir_all(&held.copy).unwrap();
    assert!(held.diff().is_err());
    plain.base = Some("not-a-base".into());
    assert!(plain.diff().unwrap_err().contains("starting point"));
}

#[test]
fn plain_copy_diff_checks_originals_and_preserves_a_newer_source() {
    // apps/desktop/src/main/a-judge-reads-each-columns-work.test.ts:174
    // case: reads a plain copy against verified originals and refuses a source that moved, instead of judging the person's changes
    let held = Held::make(false);
    held.plain_edit();
    let patch = held.diff().unwrap();
    for s in ["-export const sum = (a, b) => a - b", "+export const sum = (a, b) => a + b", "File \"new.txt\" (added):", "File \"old.txt\" (deleted):"] {
        assert!(patch.contains(s), "plain copy diff missing {s}: {patch}");
    }
    held.assert_no_paths(&patch);
    fs::write(held.folder.join("sum.js"), "the person's newer code\n").unwrap();
    assert!(held.diff().unwrap_err().contains("source changed"));
    assert_eq!(fs::read_to_string(held.folder.join("sum.js")).unwrap(), "the person's newer code\n");
}

#[test]
fn copy_diff_refuses_a_failed_git_read_and_a_path_outside_its_copy() {
    // apps/desktop/src/main/a-judge-reads-each-columns-work.test.ts:191
    // case: refuses a failed diff or an unsafe path instead of passing partial output to the judge
    let mut held = Held::make(true);
    held.base = Some("a".repeat(40));
    fs::write(held.copy.join("new.txt"), "new work\n").unwrap();
    assert!(held.diff().is_err(), "a failed git base must not produce a partial diff");
    assert_eq!(local_file(&held.copy, "../outside.txt").unwrap_err(), "A change names a file outside the copy.");
}

#[test]
fn oversized_new_plain_copy_file_is_named_not_read_as_an_empty_diff() {
    // apps/desktop/src/main/a-judge-reads-each-columns-work.test.ts:202
    // case: names an oversized file rather than silently declaring a plain copy unchanged
    let held = Held::make(false);
    fs::File::create(held.copy.join("big.bin")).unwrap().set_len(MAX_COPIED_FILE_BYTES + 1).unwrap();
    assert_eq!(held.diff().unwrap(), "File \"big.bin\" (added):\nFile too large; contents not shown.");
}

#[test]
fn copy_changes_name_only_changed_and_deleted_files() {
    // apps/desktop/src/main/a-copy-column-brings-its-changes-in.test.ts:46
    // case: knows what it changed and what it deleted, and nothing else
    let held = Held::make(false);
    held.plain_edit();
    let facts = copy_changes("cmp_privateIdentity", CompareSlotId::B, &held.root).unwrap();
    assert_eq!(facts.changed, ["new.txt", "sum.js"]);
    assert_eq!(facts.deleted, ["old.txt"]);
    assert_eq!(fs::read_dir(&held.root).unwrap().count(), 2);
    assert!(held.root.join("cmp_privateIdentity-b.manifest.json").is_file());
}

#[test]
fn plain_copy_counts_its_lines_like_git() {
    // apps/desktop/src/main/a-copy-column-brings-its-changes-in.test.ts:53
    // case: counts its lines the way git does
    let held = Held::make(false);
    held.plain_edit();
    assert_eq!(copy_line_changes(&held.folder, "cmp_privateIdentity", CompareSlotId::B, &held.root).unwrap(), (3, Some(2), Some(2)));
}

#[test]
fn keep_plain_copy_writes_only_its_changes_and_removes_deleted() {
    // apps/desktop/src/main/a-copy-column-brings-its-changes-in.test.ts:58
    // case: keeps: writes what it changed into the folder, removes what it deleted, and leaves the rest
    let held = Held::make(false);
    held.plain_edit();
    fs::write(held.folder.join("mine.txt"), "mine\n").unwrap();
    assert_eq!(held.bring(), BringIn::Brought(vec!["new.txt".into(), "old.txt".into(), "sum.js".into()]));
    assert_eq!(fs::read_to_string(held.folder.join("mine.txt")).unwrap(), "mine\n");
    assert_eq!(fs::read_to_string(held.folder.join("new.txt")).unwrap(), "new work\n");
    assert_eq!(fs::read_to_string(held.folder.join("sum.js")).unwrap(), "export const sum = (a, b) => a + b\n");
    assert!(!held.folder.join("old.txt").exists());
    remove_compare_copies("cmp_privateIdentity", &held.root).unwrap();
    assert_eq!(fs::read_dir(&held.root).unwrap().count(), 0);
}

#[test]
fn keep_plain_copy_refuses_before_touching_any_own_edits() {
    // apps/desktop/src/main/a-copy-column-brings-its-changes-in.test.ts:70
    // case: refuses, changing nothing, when the person has changed one of those files since
    let held = Held::make(false);
    held.plain_edit();
    fs::write(held.folder.join("sum.js"), "mine\n").unwrap();
    assert_eq!(held.bring(), BringIn::YourChanges(vec!["sum.js".into()]));
    assert_eq!(fs::read_to_string(held.folder.join("sum.js")).unwrap(), "mine\n");
    assert!(!held.folder.join("new.txt").exists());
    assert!(held.folder.join("old.txt").is_file());
}

#[test]
fn keep_plain_copy_refuses_a_same_name_file() {
    // apps/desktop/src/main/a-copy-column-brings-its-changes-in.test.ts:79
    // case: refuses when the person made a file of the same name meanwhile
    let held = Held::make(false);
    held.plain_edit();
    fs::write(held.folder.join("new.txt"), "mine\n").unwrap();
    assert_eq!(held.bring(), BringIn::YourChanges(vec!["new.txt".into()]));
    assert_eq!(fs::read_to_string(held.folder.join("new.txt")).unwrap(), "mine\n");
}

#[test]
fn keep_plain_copy_says_when_it_changed_nothing() {
    // apps/desktop/src/main/a-copy-column-brings-its-changes-in.test.ts:86
    // case: says so when a column changed nothing
    assert_eq!(Held::make(false).bring(), BringIn::Nothing);
}

#[test]
fn compare_copy_refusal_is_upfront_and_skips_rebuilt_folders() {
    // apps/desktop/src/main/a-copy-column-brings-its-changes-in.test.ts:104
    // case: is told up front, with the reason; one that fits is not; what is left out does not count
    let held = Held::make(false);
    let node = held.folder.join("node_modules/dep");
    fs::create_dir_all(&node).unwrap();
    for i in 0..=5 { fs::write(node.join(format!("{i}.js")), "").unwrap(); }
    let limits = Limits { files: 5, bytes: 1024 * 1024 };
    assert_eq!(copy_refusal(&held.folder, Some(limits)), None);
    for i in 0..=5 { fs::write(held.folder.join(format!("{i}.txt")), "").unwrap(); }
    assert_eq!(copy_refusal(&held.folder, Some(limits)).as_deref(), Some("This folder is too big to give each model its own copy (more than 5 files or 1 MB)."));
}
