//! Made-up git output from real repositories: names with spaces, quotes, line breaks, tabs, arrows and bytes that
//! are not text; renames, binary files, links, submodules, mode changes, an empty repository and a merge in progress.
//! Each repository is made in the test, and git itself writes what the code reads.
#![cfg(unix)]
use crate::changes::{self, git};
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn temp(what: &str) -> Temp {
    let p = std::env::temp_dir().join(format!("locust-gitout-{what}-{}", crate::invariants::unique_nanos()));
    fs::create_dir_all(&p).unwrap();
    Temp(p.canonicalize().unwrap())
}
fn repo_at(p: &Path) {
    git(p, &["init", "-q", "-b", "main"]).unwrap();
    for (k, v) in [
        ("user.email", "you@example.test"),
        ("user.name", "You"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("protocol.file.allow", "always"),
    ] {
        git(p, &["config", k, v]).unwrap();
    }
}
fn repo(what: &str) -> Temp {
    let t = temp(what);
    repo_at(&t.0);
    t
}
fn commit(p: &Path, message: &str) {
    git(p, &["add", "-A"]).unwrap();
    git(p, &["commit", "-q", "-m", message]).unwrap();
}
fn write(p: &Path, name: &[u8], bytes: &[u8]) {
    let full = p.join(OsStr::from_bytes(name));
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(full, bytes).unwrap();
}
fn listed(folder: &changes::Folder) -> Vec<(String, String)> {
    let mut all: Vec<_> = folder.files.iter().map(|f| (f.path.clone(), f.status.clone())).collect();
    all.sort();
    all
}
fn has(folder: &changes::Folder, path: &str, status: &str) -> bool {
    folder.files.iter().any(|f| f.path == path && f.status == status)
}

const ODD_NAMES: [&str; 6] = ["say \"hi\".txt", "line\nbreak.txt", "tab\there.txt", "a -> b.txt", "x b/y.txt", "back\\slash.txt"];

// Committed files with odd names, changed: each is listed once, under its own name, as a change.
#[test]
fn committed_files_with_odd_names_are_listed_under_their_own_names() {
    let t = repo("odd-committed");
    for name in ODD_NAMES {
        write(&t.0, name.as_bytes(), b"one\n");
    }
    write(&t.0, b"bad\xff.txt", b"one\n");
    commit(&t.0, "first");
    for name in ODD_NAMES {
        write(&t.0, name.as_bytes(), b"one\ntwo\n");
    }
    write(&t.0, b"bad\xff.txt", b"one\ntwo\n");
    let folder = changes::read(&t.0, None).unwrap();
    let mut want: Vec<(String, String)> = ODD_NAMES.iter().map(|n| (n.to_string(), "MODIFIED".to_string())).collect();
    want.push(("bad\u{FFFD}.txt".into(), "MODIFIED".into()));
    want.sort();
    assert_eq!(listed(&folder), want);
    for f in &folder.files {
        assert_eq!(f.counts(), (1, 0), "{:?}", f.path);
    }
}

// New files not yet added to git, with names git writes in quotes: each is listed under its own name, as new, whether
// it holds text, nothing at all or bytes that are not text.
#[test]
fn new_files_with_odd_names_are_listed_under_their_own_names_text_empty_or_binary() {
    let t = repo("odd-new");
    write(&t.0, b"kept.txt", b"kept\n");
    commit(&t.0, "first");
    let cases: [(&str, &[u8]); 7] = [
        ("say \"hi\"", b""),
        ("\"quoted\"", b"words\n"),
        ("line\nbreak.txt", b"words\n"),
        ("empty\nline", b""),
        ("pic \"x\"", b"\0\x01binary"),
        ("tab\tname", b"\0binary"),
        ("back\\slash.txt", b"words\n"),
    ];
    for (name, bytes) in cases {
        write(&t.0, name.as_bytes(), bytes);
    }
    let folder = changes::read(&t.0, None).unwrap();
    let mut want: Vec<(String, String)> = cases.iter().map(|(n, _)| (n.to_string(), "ADDED".to_string())).collect();
    want.sort();
    assert_eq!(listed(&folder), want);
    let words = folder.files.iter().find(|f| f.path == "line\nbreak.txt").unwrap();
    assert_eq!(words.counts(), (1, 0));
}

// A binary file renamed into a name with a space, a link pointed elsewhere, a mode change and a submodule moved to
// another commit: each is listed with what happened to it.
#[test]
fn renames_binary_files_links_modes_and_submodules_are_each_listed() {
    let t = repo("kinds");
    let inner = repo("kinds-inner");
    write(&inner.0, b"lib.txt", b"lib\n");
    commit(&inner.0, "lib");
    let mut picture = vec![0u8, 1, 2, 3];
    picture.extend(std::iter::repeat_n(7u8, 4000));
    write(&t.0, b"old.bin", &picture);
    write(&t.0, b"run.sh", b"echo hi\n");
    write(&t.0, b"target-a.txt", b"a\n");
    std::os::unix::fs::symlink("target-a.txt", t.0.join("link")).unwrap();
    git(&t.0, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &inner.0.to_string_lossy(), "sub"]).unwrap();
    commit(&t.0, "first");
    git(&t.0, &["mv", "old.bin", "new name.bin"]).unwrap();
    fs::remove_file(t.0.join("link")).unwrap();
    std::os::unix::fs::symlink("elsewhere.txt", t.0.join("link")).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(t.0.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    let sub = t.0.join("sub");
    git(&sub, &["config", "user.email", "you@example.test"]).unwrap();
    git(&sub, &["config", "user.name", "You"]).unwrap();
    git(&sub, &["config", "commit.gpgsign", "false"]).unwrap();
    write(&sub, b"lib.txt", b"lib\nmore\n");
    commit(&sub, "more");
    let folder = changes::read(&t.0, None).unwrap();
    assert!(has(&folder, "new name.bin", "RENAMED"), "{:?}", listed(&folder));
    assert!(has(&folder, "link", "MODIFIED"), "{:?}", listed(&folder));
    assert!(has(&folder, "run.sh", "MODIFIED"), "{:?}", listed(&folder));
    assert!(has(&folder, "sub", "MODIFIED"), "{:?}", listed(&folder));
    assert_eq!(folder.files.len(), 4, "{:?}", listed(&folder));
}

// A repository with no commit yet: its files are listed as new, odd names included.
#[test]
fn a_repository_with_no_commit_lists_its_files_as_new() {
    let t = repo("empty");
    let folder = changes::read(&t.0, None).unwrap();
    assert!(folder.files.is_empty());
    write(&t.0, b"first.txt", b"one\n");
    write(&t.0, b"with space.txt", b"two\n");
    git(&t.0, &["add", "first.txt"]).unwrap();
    let folder = changes::read(&t.0, None).unwrap();
    assert_eq!(
        listed(&folder),
        vec![("first.txt".into(), "ADDED".into()), ("with space.txt".into(), "ADDED".into())]
    );
}

// A merge stopped on a conflict: the read still answers, and the file in conflict is listed with its markers.
#[test]
fn a_merge_in_progress_is_read_and_its_conflicted_file_listed() {
    let t = repo("merge");
    write(&t.0, b"notes.txt", b"start\n");
    write(&t.0, b"other.txt", b"other\n");
    commit(&t.0, "first");
    git(&t.0, &["checkout", "-q", "-b", "side"]).unwrap();
    write(&t.0, b"notes.txt", b"side\n");
    commit(&t.0, "side");
    git(&t.0, &["checkout", "-q", "main"]).unwrap();
    write(&t.0, b"notes.txt", b"main\n");
    write(&t.0, b"other.txt", b"other\nmore\n");
    commit(&t.0, "main");
    assert!(git(&t.0, &["merge", "-q", "side"]).is_err() || t.0.join(".git/MERGE_HEAD").exists());
    assert!(t.0.join(".git/MERGE_HEAD").exists());
    let folder = changes::read(&t.0, None).unwrap();
    assert_eq!(listed(&folder), vec![("notes.txt".into(), "MODIFIED".into())]);
    assert!(folder.raw.contains("+<<<<<<< HEAD"), "{}", folder.raw);
}

// A file whose name is not text, in a folder kept before each turn: it is kept, or named as not kept. Without either,
// Undo would leave the turn's change to it in place with no word.
#[test]
fn a_file_whose_name_is_not_text_is_kept_or_named_as_not_kept() {
    for with_git in [true, false] {
        let base = temp("checkpoint-name");
        let work = base.0.join("work");
        fs::create_dir_all(&work).unwrap();
        fs::create_dir_all(base.0.join("native")).unwrap();
        fs::create_dir_all(base.0.join("electron")).unwrap();
        let store = crate::store::Store::new(base.0.join("native"), base.0.join("electron")).unwrap();
        if with_git {
            repo_at(&work);
        }
        write(&work, b"plain.txt", b"plain\n");
        write(&work, b"caf\xe9.txt", b"latin-1 name\n");
        let snapshot = crate::checkpoints::take(&store, &work).unwrap();
        assert!(snapshot.files.contains_key("plain.txt"), "git {with_git}");
        let named = snapshot.files.keys().any(|k| k.starts_with("caf") && k != "plain.txt")
            || snapshot.not_kept.iter().any(|k| k.starts_with("caf"));
        assert!(named, "git {with_git}: files {:?}, not kept {:?}", snapshot.files.keys().collect::<Vec<_>>(), snapshot.not_kept);
    }
}
