//! Electron's `sols-review-is-answered.test.ts` (0.683), the cases about committing a folder: an adversarial review
//! found ways the commit could do the wrong thing, and each case here is one of them, in its own words. Real git in
//! temporary repositories, a stand-in for the network that records what it was asked.
//!
//! Not carried here: cases 1 and 2 and the last case are about `leavingNoLog`, which cuts the `error.log` Codex's
//! cloud commands leave. Rust runs no Codex cloud command and cuts no log anywhere, so there is no log to cut. Case 9
//! is in `worktrees_markers_tests.rs`, beside the private `files_with_markers` it checks.
use super::*;
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
};

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Temp(PathBuf);
impl Temp {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!(
            "locust-sol-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).expect("temp folder");
        Self(p.canonicalize().expect("canonical temp"))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// The local bare-repository argument is not a network URL. Git for
// Windows expects an ordinary drive path here, not the canonical NT
// namespace spelling which can be read as a remote hostname.
fn local_remote(path: &Path) -> String {
    let name = crate::child_paths::text(path).expect("ordinary local fixture path");
    #[cfg(windows)]
    { name.replace('\\', "/") }
    #[cfg(not(windows))]
    { name }
}

fn sh(args: &[&str], cwd: &Path) -> String {
    let out = Command::new("git").args(args).current_dir(cwd).output().expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Electron's `repository()`: one commit of `cart.py` on main, no remote.
fn repository() -> Temp {
    let folder = Temp::new("ws");
    sh(&["init", "-q", "-b", "main"], &folder.0);
    sh(&["config", "user.email", "you@example.test"], &folder.0);
    sh(&["config", "user.name", "You"], &folder.0);
    sh(&["config", "commit.gpgsign", "false"], &folder.0);
    sh(&["config", "core.autocrlf", "false"], &folder.0);
    fs::write(folder.0.join("cart.py"), "x = 0\n").expect("write");
    sh(&["add", "."], &folder.0);
    sh(&["commit", "-q", "-m", "first"], &folder.0);
    folder
}

fn hook(folder: &Path, name: &str, body: &str) {
    let path = folder.join(".git/hooks").join(name);
    fs::write(&path, body).expect("hook");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
    }
}

/// Electron's `noNetwork` (every call fails), or its `signedIn` (gh auth answers, nothing else does). Every call is
/// recorded either way.
struct Net {
    signed_in: bool,
    calls: Arc<Mutex<Vec<Vec<String>>>>,
}
impl Network for Net {
    fn run(&self, program: &str, args: &[String], _cwd: &Path) -> Result<String, String> {
        let mut call = vec![program.to_owned()];
        call.extend(args.iter().cloned());
        self.calls.lock().expect("calls").push(call);
        if self.signed_in && program == "gh" && args.first().map(String::as_str) == Some("auth") {
            Ok("ok".into())
        } else {
            Err("no network in this test".into())
        }
    }
}

fn commits(signed_in: bool) -> (FolderCommits, Arc<Mutex<Vec<Vec<String>>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    (FolderCommits::new(Box::new(Net { signed_in, calls: calls.clone() })), calls)
}

fn shown(files: &[&str]) -> Vec<String> {
    files.iter().map(|f| (*f).to_owned()).collect()
}

// case: 3. a branch named like a flag is refused before git is ever asked to push it
#[test]
fn a_branch_named_like_a_flag_is_refused_before_git_is_ever_asked_to_push_it() {
    let folder = repository();
    sh(&["symbolic-ref", "HEAD", "refs/heads/--mirror"], &folder.0);
    fs::write(folder.0.join("cart.py"), "x = 1\n").expect("write");
    let (c, calls) = commits(false);
    assert_eq!(c.changes(&folder.0), FolderChanges::Blocked { why: Blocked::BranchName, files: Vec::new() });
    let refused = c.commit(&folder.0, "x", Then::Push, Some(&shown(&["cart.py"])), None);
    assert_eq!(refused, CommitResult::Refused(blocked_sentence(Blocked::BranchName).into()));
    assert!(calls.lock().expect("calls").iter().all(|call| !call.iter().any(|a| a == "push")), "no push was asked for");
    assert_eq!(sh(&["rev-list", "--count", "main"], &folder.0).trim(), "1", "nothing was committed");
}

// case: 4. a .locust file already staged is never committed
#[test]
fn a_dot_locust_file_already_staged_is_never_committed() {
    let folder = repository();
    fs::create_dir_all(folder.0.join(".locust")).expect("dir");
    fs::write(folder.0.join(".locust/private.json"), "{}").expect("write");
    sh(&["add", "-f", ".locust/private.json"], &folder.0);
    fs::write(folder.0.join("cart.py"), "x = 1\n").expect("write");
    let (c, _) = commits(false);
    let done = c.commit(&folder.0, "Change x", Then::Commit, Some(&shown(&["cart.py"])), None);
    assert!(matches!(done, CommitResult::Done { .. }), "{done:?}");
    assert_eq!(sh(&["show", "--name-only", "--format=", "HEAD"], &folder.0).trim(), "cart.py");
}

// case: 5. a refused commit leaves alone what the person staged while the hook ran, and says so
#[test]
fn a_refused_commit_leaves_alone_what_the_person_staged_while_the_hook_ran_and_says_so() {
    let folder = repository();
    fs::write(folder.0.join("cart.py"), "x = 1\n").expect("write");
    // The hook stands in for the person staging something new meanwhile, then refuses.
    hook(&folder.0, "pre-commit", "#!/bin/sh\necho theirs > theirs.md\ngit add theirs.md\necho refused >&2\nexit 1\n");
    let (c, _) = commits(false);
    let refused = c.commit(&folder.0, "Change x", Then::Commit, Some(&shown(&["cart.py"])), None);
    let CommitResult::Refused(message) = refused else { panic!("{refused:?}") };
    assert!(message.contains("What is staged changed while the commit ran"), "{message}");
    let staged = sh(&["diff", "--cached", "--name-only"], &folder.0);
    assert!(staged.lines().any(|l| l == "theirs.md"), "{staged}");
    assert_eq!(sh(&["rev-list", "--count", "HEAD"], &folder.0).trim(), "1");
}

// case: 6. the commit is of the files the person was shown, or nothing
#[test]
fn the_commit_is_of_the_files_the_person_was_shown_or_nothing() {
    let folder = repository();
    fs::write(folder.0.join("cart.py"), "x = 1\n").expect("write");
    let (c, _) = commits(false);
    // Shown cart.py; then a file appears before the press.
    fs::write(folder.0.join("late.md"), "late\n").expect("write");
    let refused = c.commit(&folder.0, "Change x", Then::Commit, Some(&shown(&["cart.py"])), None);
    assert!(matches!(&refused, CommitResult::Refused(m) if m.contains("changed since this was opened")), "{refused:?}");
    assert_eq!(sh(&["rev-list", "--count", "HEAD"], &folder.0).trim(), "1");
}

// case: 8. a checkout hook that fails after the switch leaves the person on their branch, and no new one
#[test]
fn a_checkout_hook_that_fails_after_the_switch_leaves_the_person_on_their_branch_and_no_new_one() {
    let folder = repository();
    let bare = Temp::new("remote");
    sh(&["init", "-q", "--bare", "-b", "main"], &bare.0);
    sh(&["remote", "add", "origin", "https://github.com/someone/pebble.git"], &folder.0);
    sh(&["remote", "set-url", "--push", "origin", &local_remote(&bare.0)], &folder.0);
    sh(&["push", "-q", "-u", "origin", "main"], &folder.0);
    sh(&["remote", "set-head", "origin", "main"], &folder.0);
    hook(&folder.0, "post-checkout", "#!/bin/sh\nexit 1\n");
    fs::write(folder.0.join("cart.py"), "x = 1\n").expect("write");
    let (c, _) = commits(true);
    let refused = c.commit(&folder.0, "Change x", Then::PullRequest, Some(&shown(&["cart.py"])), None);
    assert!(matches!(refused, CommitResult::Refused(_)), "{refused:?}");
    assert_eq!(sh(&["symbolic-ref", "--short", "HEAD"], &folder.0).trim(), "main");
    assert_eq!(sh(&["branch", "--list", "locust/*"], &folder.0).trim(), "");
}

// case: 10. a URL that only mentions github.com is not GitHub
#[test]
fn a_url_that_only_mentions_github_com_is_not_github() {
    let folder = repository();
    sh(&["remote", "add", "origin", "https://evil.example/github.com/owner/repo.git"], &folder.0);
    fs::write(folder.0.join("cart.py"), "x = 1\n").expect("write");
    let (c, _) = commits(true);
    let FolderChanges::Changes { remote: Some(remote), .. } = c.changes(&folder.0) else { panic!("changes with a remote") };
    assert!(!remote.pull_requests);
    // The control: the same folder with GitHub's own host does offer pull requests, so gh really was signed in.
    sh(&["remote", "set-url", "origin", "https://github.com/owner/repo.git"], &folder.0);
    let FolderChanges::Changes { remote: Some(remote), .. } = c.changes(&folder.0) else { panic!("changes with a remote") };
    assert!(remote.pull_requests);
}

// The mounted Job250 Write it from the changes journey starts a hidden
// panel which creates an ignored .locust folder. A literal staging list
// must commit the same ordinary files that status showed, never that folder.
#[test]
fn job250_ignored_private_folder_does_not_refuse_the_reviewed_commit(){
    let folder=repository();
    let root=&folder.0;
    fs::write(root.join(".gitignore"),".locust/\n").unwrap();
    for path in ["rename.txt","staged-delete.txt","worktree-delete.txt"] {
        fs::write(root.join(path),path).unwrap();
    }
    sh(&["add","-A"],root);
    sh(&["commit","-qm","Initial review files"],root);
    fs::create_dir_all(root.join(".locust")).unwrap();
    fs::write(root.join(".locust/private.json"),"private fixture").unwrap();
    fs::write(root.join(".locust/other.json"),"other fixture").unwrap();
    sh(&["add","-f",".locust/private.json"],root);
    sh(&["mv","rename.txt","renamed.txt"],root);
    sh(&["rm","staged-delete.txt"],root);
    fs::remove_file(root.join("worktree-delete.txt")).unwrap();
    fs::write(root.join("renamed.txt"),"renamed and changed").unwrap();
    fs::write(root.join("cart.py"),"x = 2\n").unwrap();
    for path in ["-flag.txt","with spaces.txt","café.txt","[literal].txt"]{
        fs::write(root.join(path),path).unwrap();
    }
    fs::write(root.join("staged-only.txt"),"staged").unwrap();
    sh(&["add","staged-only.txt"],root);
    let (c,calls)=commits(false);
    let FolderChanges::Changes{files,..}=c.changes(root) else {panic!("the real ignored-folder list")};
    let mut paths=files.into_iter().map(|f|f.path).collect::<Vec<_>>();paths.sort();
    let expected=shown(&["-flag.txt","[literal].txt","café.txt","cart.py","renamed.txt","staged-delete.txt","staged-only.txt","with spaces.txt","worktree-delete.txt"]);
    let mut sorted=expected.clone();sorted.sort();
    assert_eq!(paths,sorted);
    let answer=c.commit(root,"Review exact files",Then::Commit,Some(&paths),None);
    assert!(matches!(&answer,CommitResult::Done{files:9,..}),"{answer:?}");
    assert_eq!(sh(&["show","HEAD:cart.py"],root),"x = 2\n");
    assert_eq!(sh(&["show","HEAD:renamed.txt"],root),"renamed and changed");
    let tree=sh(&["ls-tree","-r","--name-only","-z","HEAD"],root);
    let names=tree.split_terminator('\0').collect::<Vec<_>>();
    for path in ["-flag.txt","[literal].txt","café.txt","staged-only.txt","with spaces.txt"]{
        assert!(names.contains(&path),"{names:?}");
        assert_eq!(sh(&["show",&format!("HEAD:{path}")],root),fs::read_to_string(root.join(path)).unwrap());
    }
    for path in ["rename.txt","staged-delete.txt","worktree-delete.txt",".locust/private.json",".locust/other.json"]{
        assert!(!names.contains(&path),"{names:?}");
    }
    assert_eq!(fs::read_to_string(root.join(".locust/private.json")).unwrap(),"private fixture");
    assert_eq!(fs::read_to_string(root.join(".locust/other.json")).unwrap(),"other fixture");
    assert!(sh(&["diff","--cached","--name-only"],root).is_empty());
    assert!(sh(&["status","--porcelain"],root).is_empty());
    assert!(calls.lock().unwrap().is_empty(),"no remote call");
}

// This is deliberately not an argv-size test using a smaller limit: the
// names really exceed Windows' whole command line limit, Git receives them
// from NUL stdin, and the committed tree is exact.
#[test]
fn job250_a_real_large_reviewed_path_list_is_committed_without_argv_expansion(){
    let folder=repository();let root=&folder.0;
    let mut paths=Vec::new();
    for i in 0..300 {
        let path=format!("file-{i:03}-{}.txt","a".repeat(112));
        fs::write(root.join(&path),i.to_string()).unwrap();
        paths.push(path);
    }
    assert!(paths.iter().map(|p|p.len()+1).sum::<usize>()>32767);
    let (c,_)=commits(false);
    let answer=c.commit(root,"Review a large list",Then::Commit,Some(&paths),None);
    assert!(matches!(&answer,CommitResult::Done{files:300,..}),"{answer:?}");
    let tree=sh(&["ls-tree","-r","--name-only","-z","HEAD"],root);
    assert_eq!(tree.split_terminator('\0').count(),301);
    for path in paths {assert!(tree.split_terminator('\0').any(|n|n==path));}
    assert!(sh(&["status","--porcelain"],root).is_empty());
}

// Unix permits a literal colon-magic name and control characters in
// filenames. Git must not parse the former as its own selection syntax.
#[cfg(unix)]
#[test]
fn job250_literal_magic_and_newline_file_names_are_reviewed_and_committed(){
    let folder=repository();let root=&folder.0;
    let paths=shown(&[":(literal)ghost","line\nbreak.txt","tab\tname.txt"]);
    for path in &paths {fs::write(root.join(path),path).unwrap();}
    let (c,_)=commits(false);
    let answer=c.commit(root,"Review literal names",Then::Commit,Some(&paths),None);
    assert!(matches!(&answer,CommitResult::Done{files:3,..}),"{answer:?}");
    let tree=sh(&["ls-tree","-r","--name-only","-z","HEAD"],root);
    for path in paths {assert!(tree.split_terminator('\0').any(|n|n==path));}
    assert!(sh(&["status","--porcelain"],root).is_empty());
}

// A Mac refuses to make such a name at all (EILSEQ), so only other systems can have the file.
#[cfg(all(unix,not(target_os="macos")))]
#[test]
fn job250_invalid_utf8_name_cannot_select_a_different_utf8_file(){
    use std::os::unix::ffi::OsStringExt;
    let folder=repository();let root=&folder.0;
    let malformed=std::ffi::OsString::from_vec(b"unknown-\xff.txt".to_vec());
    fs::write(root.join(&malformed),"wrong name").unwrap();
    fs::write(root.join("unknown-\u{fffd}.txt"),"different real file").unwrap();
    let (c,_)=commits(false);
    let before=sh(&["rev-parse","HEAD"],root);
    let answer=c.commit(root,"Do not guess",Then::Commit,None,None);
    assert!(matches!(answer,CommitResult::Refused(_)),"{answer:?}");
    assert_eq!(sh(&["rev-parse","HEAD"],root),before);
    assert!(sh(&["diff","--cached","--name-only"],root).is_empty());
    assert_eq!(fs::read_to_string(root.join(&malformed)).unwrap(),"wrong name");
    assert_eq!(fs::read_to_string(root.join("unknown-\u{fffd}.txt")).unwrap(),"different real file");
}

// Defensive boundaries, including the empty stdin list: an empty
// pathspec would broaden git add -A, never let it reach Git.
#[test]
fn job250_commit_path_receipt_refuses_incomplete_or_private_or_unbounded_selection(){
    assert_eq!(complete_name_output(b"a\0".to_vec(),2).unwrap(),"a\0");
    assert!(complete_name_output(b"a\0".to_vec(),1).is_err());
    assert!(complete_name_output(b"\xff\0".to_vec(),2).is_err());
    assert!(commit_status(" M note.txt").is_none());
    assert!(commit_status("X  note.txt\0").is_none());
    assert!(commit_status("  \0").is_none());
    assert!(commit_status("R  renamed.txt\0").is_none());
    assert!(commit_status(" M ../outside.txt\0").is_none());
    assert_eq!(commit_status(" M .locust/private.json\0D  old\0 R new\0source\0").unwrap(),
        (vec![("D ".into(),"old".into()),(" R".into(),"new".into())],shown(&["new","source"])));
    assert_eq!(commit_status(" R new\0.locust/private\0").unwrap().1,shown(&["new"]));
    assert_eq!(pathspec_bytes(&shown(&["abc"]),4,false).unwrap(),b"abc\0");
    assert!(pathspec_bytes(&shown(&["abc"]),3,false).is_err());
    assert!(pathspec_bytes(&shown(&[".locust/private.json"]),100,false).is_err());
    assert!(pathspec_bytes(&shown(&["ordinary.txt"]),100,true).is_err());
    assert!(pathspec_bytes(&shown(&["a\0b"]),100,false).is_err());
    assert!(pathspec_bytes(&shown(&["../elsewhere"]),100,false).is_err());
    let folder=repository();
    fs::write(folder.0.join("unseen.txt"),"not reviewed").unwrap();
    git_paths(&folder.0,&["add","-A"],&[],LOCAL_TIMEOUT,false).unwrap();
    assert!(sh(&["diff","--cached","--name-only"],&folder.0).is_empty());
    assert!(sh(&["status","--porcelain"],&folder.0).contains("?? unseen.txt"));
    fs::write(folder.0.join("reviewed.txt"),"reviewed").unwrap();
    git_paths(&folder.0,&["add","-A"],&shown(&["reviewed.txt"]),LOCAL_TIMEOUT,false).unwrap();
    assert_eq!(sh(&["diff","--cached","--name-only"],&folder.0).trim(),"reviewed.txt");
    assert!(sh(&["status","--porcelain"],&folder.0).contains("?? unseen.txt"));
}

#[cfg(any(windows,target_os="macos"))]
#[test]
fn job250_private_path_case_alias_is_never_staged(){
    let folder=repository();let root=&folder.0;
    fs::create_dir_all(root.join(".LOCUST")).unwrap();
    fs::write(root.join(".LOCUST/fixture.txt"),"private fixture").unwrap();
    sh(&["add","-f",".LOCUST/fixture.txt"],root);
    fs::write(root.join("cart.py"),"x = 1\n").unwrap();
    let (c,_)=commits(false);
    let answer=c.commit(root,"Commit only the note",Then::Commit,Some(&shown(&["cart.py"])),None);
    assert!(matches!(&answer,CommitResult::Done{files:1,..}),"{answer:?}");
    assert_eq!(sh(&["show","--name-only","--format=","HEAD"],root).trim(),"cart.py");
    assert!(sh(&["diff","--cached","--name-only"],root).is_empty());
    assert_eq!(fs::read_to_string(root.join(".LOCUST/fixture.txt")).unwrap(),"private fixture");
    assert!(pathspec_bytes(&shown(&[".LOCUST/fixture.txt"]),100,false).is_err());
}

#[test]
fn job251_repository_top_identity_accepts_only_the_same_existing_folder() {
    let folder = repository();
    let root = &folder.0;
    let nested = root.join("subfolder");
    fs::create_dir(&nested).unwrap();
    let reported = crate::child_paths::ordinary(root).unwrap();
    assert!(same_existing_top(root, &reported));
    assert!(!same_existing_top(&nested, &reported));
    assert!(!same_existing_top(root, &nested));
    assert!(!same_existing_top(root, &root.join("missing")));
    assert!(!same_existing_top(root, Path::new("")));
    assert!(!same_existing_top(root, Path::new(".")));
    // Even a relative spelling that resolves to the very same folder is
    // not an admissible Git top-level receipt.
    assert!(!same_existing_top(&std::env::current_dir().unwrap(), Path::new(".")));
}

#[cfg(windows)]
#[test]
fn job251_windows_git_top_ordinary_spelling_keeps_the_real_commit_scope() {
    let folder = repository();
    let root = &folder.0;
    assert!(root.to_string_lossy().starts_with(r"\\?\"));
    let ordinary = sh(&["rev-parse", "--show-toplevel"], root);
    assert!(!ordinary.trim().starts_with(r"\\?\"));
    assert_eq!(Path::new(ordinary.trim()).canonicalize().unwrap(), *root);
    fs::write(root.join("cart.py"), "x = 2\n").unwrap();
    let (c, _) = commits(false);
    let shown = ["cart.py".to_owned()];
    assert!(matches!(c.changes(root), FolderChanges::Changes { files, .. } if files.iter().map(|f|f.path.as_str()).eq(["cart.py"])));
    let nested = root.join("subfolder");
    fs::create_dir(&nested).unwrap();
    assert_eq!(c.changes(&nested), FolderChanges::None(Nothing::NotARepository));
    assert!(matches!(c.commit(root, "Change x", Then::Commit, Some(&shown), None), CommitResult::Done { .. }));
    assert_eq!(sh(&["show", "--format=", "--name-only", "HEAD"], root).trim(), "cart.py");
}
