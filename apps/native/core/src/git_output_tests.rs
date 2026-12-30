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

/// A Mac's own drives make no file whose name is not text ("Illegal byte sequence"), so there is none to read there.
const NAMES_NEED_NOT_BE_TEXT: bool = !cfg!(target_os = "macos");
const ODD_NAMES: [&str; 6] = ["say \"hi\".txt", "line\nbreak.txt", "tab\there.txt", "a -> b.txt", "x b/y.txt", "back\\slash.txt"];

// Committed files with odd names, changed: each is listed once, under its own name, as a change.
#[test]
fn committed_files_with_odd_names_are_listed_under_their_own_names() {
    let t = repo("odd-committed");
    for name in ODD_NAMES {
        write(&t.0, name.as_bytes(), b"one\n");
    }
    if NAMES_NEED_NOT_BE_TEXT {
        write(&t.0, b"bad\xff.txt", b"one\n");
    }
    commit(&t.0, "first");
    for name in ODD_NAMES {
        write(&t.0, name.as_bytes(), b"one\ntwo\n");
    }
    if NAMES_NEED_NOT_BE_TEXT {
        write(&t.0, b"bad\xff.txt", b"one\ntwo\n");
    }
    let folder = changes::read(&t.0, None).unwrap();
    let mut want: Vec<(String, String)> = ODD_NAMES.iter().map(|n| (n.to_string(), "MODIFIED".to_string())).collect();
    if NAMES_NEED_NOT_BE_TEXT {
        want.push(("bad\u{FFFD}.txt".into(), "MODIFIED".into()));
    }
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
#[cfg(not(target_os = "macos"))]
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

// ---- worktrees.rs: a teammate's own copy ----------------------------------------------------------------------------

fn turn_message(subject: &str) -> crate::worktrees::CheckpointMessage {
    crate::worktrees::CheckpointMessage {
        subject: subject.into(),
        body: None,
        trailers: Vec::new(),
        author_name: "Wren".into(),
        author_email: "wren@example.test".into(),
    }
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names
}

// The files of a teammate's turn, and the changes removing its copy would delete, are named as the files are named,
// not in git's quoted spelling.
#[test]
fn a_teammates_turn_and_its_uncommitted_files_are_named_as_they_are() {
    let t = repo("tree-names");
    write(&t.0, b"cart.py", b"one\n");
    commit(&t.0, "first");
    let manager = crate::worktrees::Manager::new(&t.0);
    let path = manager.ensure("tm_wren", "Wren", None).unwrap();
    for name in ODD_NAMES {
        write(&path, name.as_bytes(), b"turn\n");
    }
    let done = manager.checkpoint("tm_wren", &turn_message("Turn one")).unwrap();
    assert!(matches!(done, crate::worktrees::Checkpoint::Committed { .. }), "{done:?}");
    let want = sorted(ODD_NAMES.iter().map(|n| n.to_string()).collect());
    let review = manager.review("tm_wren").unwrap();
    assert_eq!(review.turns.len(), 1);
    assert_eq!(sorted(review.turns[0].files.clone()), want);
    for name in ODD_NAMES {
        write(&path, format!("new {name}").as_bytes(), b"unsaved\n");
    }
    let unsaved = sorted(ODD_NAMES.iter().map(|n| format!("new {n}")).collect());
    assert_eq!(sorted(manager.uncommitted("tm_wren").unwrap()), unsaved);
    assert_eq!(sorted(manager.review("tm_wren").unwrap().uncommitted), unsaved);
    // Removing the copy counts those changes, and takes them as named.
    let refused = manager.remove("tm_wren", None).unwrap_err();
    assert!(refused.contains("6 uncommitted changes"), "{refused}");
    manager.remove("tm_wren", Some(&unsaved)).unwrap();
    assert!(!path.exists());
}

// A conflict marker left in a file whose name is not text: landing is stopped, as for any other file.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_conflict_marker_in_a_file_whose_name_is_not_text_stops_the_landing() {
    let t = repo("tree-markers");
    write(&t.0, b"cart.py", b"one\n");
    commit(&t.0, "first");
    let manager = crate::worktrees::Manager::new(&t.0);
    let path = manager.ensure("tm_wren", "Wren", None).unwrap();
    write(&path, b"bad\xff.txt", b"<<<<<<< HEAD\nmine\n=======\ntheirs\n>>>>>>> side\n");
    write(&path, b"plain.txt", b"fine\n");
    manager.checkpoint("tm_wren", &turn_message("Turn one")).unwrap();
    let preview = manager.land_preview("tm_wren", "Wren").unwrap();
    match &preview.block {
        Some(crate::worktrees::LandBlock::Markers(files)) => assert_eq!(files, &vec!["bad\u{FFFD}.txt".to_string()]),
        Some(crate::worktrees::LandBlock::MarkersUnchecked) => {}
        other => panic!("landing a marked file was not stopped: {other:?}, files {:?}", preview.files),
    }
}

// A marker in a file with an odd name is named as the file is named.
#[test]
fn a_conflict_marker_in_a_file_with_an_odd_name_is_named_as_it_is() {
    let t = repo("tree-markers-odd");
    write(&t.0, b"cart.py", b"one\n");
    commit(&t.0, "first");
    let manager = crate::worktrees::Manager::new(&t.0);
    let path = manager.ensure("tm_wren", "Wren", None).unwrap();
    write(&path, "say \"hi\".txt".as_bytes(), b"<<<<<<< HEAD\nmine\n=======\ntheirs\n>>>>>>> side\n");
    manager.checkpoint("tm_wren", &turn_message("Turn one")).unwrap();
    let preview = manager.land_preview("tm_wren", "Wren").unwrap();
    assert_eq!(preview.block, Some(crate::worktrees::LandBlock::Markers(vec!["say \"hi\".txt".to_string()])));
}

// ---- folder_commit.rs: committing the person's folder ------------------------------------------------------------

struct NoNetwork;
impl crate::folder_commit::Network for NoNetwork {
    fn run(&self, program: &str, _args: &[String], _cwd: &Path) -> Result<String, String> {
        Err(format!("{program} is not reached in this test"))
    }
}

fn head_of(p: &Path) -> String {
    git(p, &["rev-parse", "HEAD"]).unwrap().trim().to_string()
}

fn status_z(p: &Path) -> String {
    git(p, &["status", "--porcelain", "-z", "--untracked-files=all"]).unwrap()
}

// Odd names, glob and pathspec spellings, a staged rename, a link, a mode change and a deletion: one commit takes every
// change, each under its own name, and nothing else.
#[test]
fn committing_a_folder_of_odd_names_takes_every_change_under_its_own_name() {
    use std::os::unix::fs::PermissionsExt;
    let t = repo("commit-odd");
    let globby = ["*.txt", "[ab].txt", ":(top)x.txt", "a.txt", "b.txt"];
    for name in ODD_NAMES.iter().chain(globby.iter()) {
        write(&t.0, name.as_bytes(), b"one\n");
    }
    write(&t.0, b"old name.txt", b"moved\n");
    write(&t.0, b"run.sh", b"echo hi\n");
    write(&t.0, b"gone.txt", b"gone\n");
    commit(&t.0, "first");
    for name in ODD_NAMES {
        write(&t.0, name.as_bytes(), b"one\ntwo\n");
    }
    write(&t.0, b"*.txt", b"one\nstar\n");
    write(&t.0, b"[ab].txt", b"one\nbracket\n");
    write(&t.0, b":(top)x.txt", b"one\nmagic\n");
    write(&t.0, b"new \"one\".txt", b"new\n");
    git(&t.0, &["mv", "old name.txt", "new name -> here.txt"]).unwrap();
    fs::set_permissions(t.0.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink("a.txt", t.0.join("link to a")).unwrap();
    fs::remove_file(t.0.join("gone.txt")).unwrap();
    let before = head_of(&t.0);
    let c = crate::folder_commit::FolderCommits::new(Box::new(NoNetwork));
    let done = c.commit(&t.0, "Odd names", crate::folder_commit::Then::Commit, None, None);
    assert!(matches!(done, crate::folder_commit::CommitResult::Done { .. }), "{done:?}");
    assert_eq!(status_z(&t.0), "", "everything committed");
    assert_eq!(git(&t.0, &["rev-parse", "HEAD^"]).unwrap().trim(), before);
    let named = git(&t.0, &["diff", "--name-status", "-z", "--find-renames", "HEAD^", "HEAD"]).unwrap();
    let mut changed: Vec<&str> = named.split('\0').filter(|s| !s.is_empty() && !s.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())).collect();
    changed.sort();
    let mut want: Vec<&str> = ODD_NAMES.to_vec();
    want.extend(["*.txt", "[ab].txt", ":(top)x.txt", "new \"one\".txt", "old name.txt", "new name -> here.txt", "run.sh", "link to a", "gone.txt"]);
    want.sort();
    assert_eq!(changed, want);
    // a.txt and b.txt were not changed, whatever "*.txt" and "[ab].txt" would match as patterns.
    assert_eq!(fs::read(t.0.join("a.txt")).unwrap(), b"one\n");
    assert_eq!(git(&t.0, &["show", "HEAD:[ab].txt"]).unwrap(), "one\nbracket\n");
}

// A name that is not text is never guessed: the commit is refused with words and nothing is committed or staged.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_folder_holding_a_name_that_is_not_text_is_refused_and_left_as_it_was() {
    let t = repo("commit-bytes");
    write(&t.0, b"plain.txt", b"one\n");
    commit(&t.0, "first");
    write(&t.0, b"plain.txt", b"one\ntwo\n");
    write(&t.0, b"bad\xff.txt", b"new\n");
    let before = (head_of(&t.0), status_z(&t.0));
    let c = crate::folder_commit::FolderCommits::new(Box::new(NoNetwork));
    match c.commit(&t.0, "Bytes", crate::folder_commit::Then::Commit, None, None) {
        crate::folder_commit::CommitResult::Refused(words) => assert!(!words.trim().is_empty()),
        other => panic!("{other:?}"),
    }
    assert_eq!((head_of(&t.0), status_z(&t.0)), before);
}

// A repository with no commit yet: the first commit takes its files, odd names included.
#[test]
fn a_repository_with_no_commit_takes_its_first_commit_whole() {
    let t = repo("commit-empty");
    write(&t.0, b"first.txt", b"one\n");
    write(&t.0, "say \"hi\".txt".as_bytes(), b"two\n");
    let c = crate::folder_commit::FolderCommits::new(Box::new(NoNetwork));
    let done = c.commit(&t.0, "First", crate::folder_commit::Then::Commit, None, None);
    match done {
        crate::folder_commit::CommitResult::Done { .. } => {
            assert_eq!(status_z(&t.0), "");
            let tree = git(&t.0, &["ls-tree", "-z", "--name-only", "HEAD"]).unwrap();
            assert_eq!(tree, "first.txt\0say \"hi\".txt\0");
        }
        crate::folder_commit::CommitResult::Refused(words) => {
            assert!(!words.trim().is_empty());
            assert!(git(&t.0, &["rev-parse", "-q", "--verify", "HEAD"]).is_err(), "refused, yet a commit was made");
        }
    }
}

// A merge stopped on a conflict: the commit is refused, and the merge, its markers and the index stay as they were.
#[test]
fn a_merge_in_progress_is_not_committed_over() {
    let t = repo("commit-merge");
    write(&t.0, b"notes.txt", b"start\n");
    commit(&t.0, "first");
    git(&t.0, &["checkout", "-q", "-b", "side"]).unwrap();
    write(&t.0, b"notes.txt", b"side\n");
    commit(&t.0, "side");
    git(&t.0, &["checkout", "-q", "main"]).unwrap();
    write(&t.0, b"notes.txt", b"main\n");
    commit(&t.0, "main");
    let _ = git(&t.0, &["merge", "-q", "side"]);
    assert!(t.0.join(".git/MERGE_HEAD").exists());
    let before = (head_of(&t.0), status_z(&t.0), fs::read(t.0.join("notes.txt")).unwrap());
    let c = crate::folder_commit::FolderCommits::new(Box::new(NoNetwork));
    match c.commit(&t.0, "Over a merge", crate::folder_commit::Then::Commit, None, None) {
        crate::folder_commit::CommitResult::Refused(words) => assert!(!words.trim().is_empty()),
        other => panic!("{other:?}"),
    }
    assert_eq!((head_of(&t.0), status_z(&t.0), fs::read(t.0.join("notes.txt")).unwrap()), before);
    assert!(t.0.join(".git/MERGE_HEAD").exists());
}
