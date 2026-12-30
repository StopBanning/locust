//! Electron's `main/a-reference-stays-with-its-conversation.test.ts`: a reference is kept by its conversation (across a
//! restart and later turns, never another conversation's), refused when the window names a path, an unknown id, a
//! repeat or a sixth, and never widens the mode it runs in. The cancelled picker is the window's
//! (`window_drive_tests`); the GitHub copies are not ported (Rust adds folders on this computer only).
use super::*;
use std::sync::Mutex;

struct Dirs(std::path::PathBuf);
impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> (Dirs, Store, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("locust-reference-test-{}-{}", std::process::id(), crate::invariants::unique_nanos()));
    std::fs::create_dir_all(dir.join("electron")).unwrap();
    let picked = dir.join("picked");
    std::fs::create_dir_all(&picked).unwrap();
    let store = Store::new(dir.join("native"), dir.join("electron")).unwrap();
    let picked = picked.canonicalize().unwrap();
    (Dirs(dir), store, picked)
}

// case: survives a restart and later turns, but not another conversation of the same teammate
#[test]
fn survives_a_restart_and_later_turns_but_not_another_conversation() {
    let (dir, store, picked) = fixture();
    let item = add_folder(&store, &picked).unwrap();
    bind(&store, "mission_first", None, std::slice::from_ref(&item.id), Some("/actual-working-folder")).unwrap();
    // A restart: a new store over the same folders.
    let restarted = Store::new(dir.0.join("native"), dir.0.join("electron")).unwrap();
    assert_eq!(load(&restarted).unwrap()["folders"]["mission_first"], "/actual-working-folder");
    bind(&restarted, "mission_second", Some("mission_first"), std::slice::from_ref(&item.id), None).unwrap();
    assert_eq!(select(&restarted, Some("mission_second"), None).unwrap().iter().map(|r| r.path.clone()).collect::<Vec<_>>(), vec![picked.to_string_lossy().into_owned()]);
    bind(&restarted, "mission_third", Some("mission_second"), std::slice::from_ref(&item.id), None).unwrap();
    assert_eq!(select(&restarted, Some("mission_third"), None).unwrap(), vec![item]);
    assert_eq!(select(&restarted, Some("mission_other"), None).unwrap(), vec![]);
}

// case: removal affects the conversation, not the chosen folder or another conversation
#[test]
fn removal_affects_the_conversation_not_the_folder_or_another_conversation() {
    let (_dir, store, picked) = fixture();
    let item = add_folder(&store, &picked).unwrap();
    bind(&store, "mission_first", None, std::slice::from_ref(&item.id), None).unwrap();
    bind(&store, "mission_other", None, std::slice::from_ref(&item.id), None).unwrap();
    bind(&store, "mission_second", Some("mission_first"), std::slice::from_ref(&item.id), None).unwrap();
    set(&store, "mission_second", &[]).unwrap();
    assert_eq!(select(&store, Some("mission_first"), None).unwrap(), vec![]);
    assert_eq!(select(&store, Some("mission_other"), None).unwrap(), vec![item.clone()]);
    assert!(picked.is_dir());
    // The last conversation that had it lets go too: the entry goes, the person's own folder never.
    std::fs::write(picked.join("theirs.txt"), "theirs").unwrap();
    set(&store, "mission_other", &[]).unwrap();
    assert!(picked.join("theirs.txt").is_file());
}

// case: refuses paths or invented identities from the window, duplicate IDs, and a sixth reference
#[test]
fn refuses_paths_invented_identities_duplicates_and_a_sixth() {
    let (_dir, store, picked) = fixture();
    let items: Vec<Item> = (0..6).map(|_| add_folder(&store, &picked).unwrap()).collect();
    let path = picked.to_string_lossy().into_owned();
    assert!(bind(&store, "mission_first", None, &[path], None).unwrap_err().contains("using Add a reference"));
    assert!(select(&store, None, Some(&["__proto__".to_owned()])).unwrap_err().contains("using Add a reference"));
    let six: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
    assert!(bind(&store, "mission_first", None, &six, None).unwrap_err().contains("five"));
    assert!(bind(&store, "mission_first", None, &six[..5], None).is_ok(), "five is allowed");
    set(&store, "mission_first", &[]).unwrap();
    assert!(bind(&store, "mission_first", None, &[six[0].clone(), six[0].clone()], None).unwrap_err().contains("five"));
    assert_eq!(select(&store, Some("mission_first"), None).unwrap(), vec![]);
}

const AUTO_NOTE: &str = "This mode can change it. The brief asks for reading, not changing.";

// case: full-access modes keep the reference with a plain write warning
#[test]
fn full_access_modes_keep_the_reference_with_a_plain_write_warning() {
    for runtime in ["codex", "claude", "opencode", "copilot", "antigravity", "cursor", "muse"] {
        assert_eq!(access(runtime, "auto", "/reference", None, false), (true, AUTO_NOTE), "{runtime}");
    }
}

// case: Codex reads outside its workspace without granting add-dir write access
#[test]
fn codex_reads_outside_its_workspace_without_granting_write_access() {
    let (include, note) = access("codex", "accept-edits", "/reference", Some("/project"), false);
    assert!(include);
    assert!(note.contains("No extra writable folder"), "{note}");
}

// case: names references without changing an unextended runtime or inventing a write-access reason to omit them
#[test]
fn names_references_without_changing_an_unextended_runtime() {
    for runtime in ["cursor", "muse", "another-runtime"] {
        for mode in ["ask", "plan", "accept-edits", "approve-each"] {
            assert_eq!(
                access(runtime, mode, "/reference", Some("/project"), false),
                (true, "Named in the brief; this runtime's existing permissions still apply."),
                "{runtime} {mode}"
            );
        }
    }
}

// case: a restricted runtime omits a grant that would make the reference writable and says why
#[test]
fn a_restricted_runtime_omits_a_grant_that_would_make_it_writable() {
    for runtime in ["opencode", "copilot", "antigravity"] {
        assert!(access(runtime, "ask", "/reference", None, false).0, "{runtime}");
        let (include, note) = access(runtime, "accept-edits", "/reference", None, false);
        assert!(!include, "{runtime}");
        assert!(note.contains("also grant write access"), "{note}");
    }
}

// case: does not pretend a folder already writable in the workspace is read-only
#[test]
fn does_not_pretend_a_folder_already_writable_in_the_workspace_is_read_only() {
    assert!(access("opencode", "accept-edits", "C:\\project\\design", Some("C:/project"), false).1.contains("This mode can change it"));
    assert!(!access("opencode", "accept-edits", "/Project/design", Some("/project"), false).0);
    assert!(!access("opencode", "accept-edits", "/project-other", Some("/project"), false).0);
    assert!(!access("codex", "auto", "/reference", Some("/project"), true).0);
}

// case: Claude Edit and Approve each keep references with their scoped read-only promise, but Auto keeps its warning
#[test]
fn claude_edit_and_approve_each_keep_their_read_only_promise_but_auto_warns() {
    for mode in ["accept-edits", "approve-each"] {
        assert_eq!(access("claude", mode, "C:/reference", None, false), (true, "For reading, not changing."), "{mode}");
    }
    assert_eq!(access("claude", "accept-edits", "C:/project/reference", Some("C:/project"), false).1, "For reading, not changing.");
    assert!(access("claude", "auto", "C:/reference", None, false).1.contains("This mode can change it"));
}

// case: the every-turn brief names only attached folders and explicitly withdraws old references
#[test]
fn the_every_turn_brief_names_only_attached_folders_and_withdraws_old_ones() {
    assert!(section(&["/reference one", "/reference two"]).contains("for reading, not changing: \"/reference one\", \"/reference two\""));
    assert!(section(&[]).contains("earlier references are not attached now"));
}

// ---- a GitHub reference is a bounded, recoverable host copy ----------------------------------------------------------

type Calls = std::sync::Arc<Mutex<Vec<(String, Vec<String>)>>>;

/// A fake download: records the call, then `make(program, args, calls so far)`.
fn copies(make: impl Fn(&str, &[String], usize) -> Result<(), String> + Send + Sync + 'static, now: std::sync::Arc<std::sync::atomic::AtomicU64>) -> (Copies, Calls) {
    let calls: Calls = Default::default();
    let seen = calls.clone();
    let run = move |program: &str, args: &[String], _cwd: &std::path::Path, _check: &dyn Fn() -> Result<(), String>| {
        let n = {
            let mut c = seen.lock().unwrap();
            c.push((program.to_owned(), args.to_vec()));
            c.len()
        };
        make(program, args, n)
    };
    let copies = Copies { run: Box::new(run), now: Box::new(move || now.load(std::sync::atomic::Ordering::SeqCst)), max_bytes: SIZE_CAP };
    (copies, calls)
}

fn clock(at: u64) -> std::sync::Arc<std::sync::atomic::AtomicU64> {
    std::sync::Arc::new(std::sync::atomic::AtomicU64::new(at))
}

/// Where a fake clone writes: `gh repo clone <repo> <dir>` names it fourth; `git ... clone ... -- <url> <dir>` last,
/// after Locust's own `-c` settings. Never a relative path, which would land in whatever folder the tests run from.
fn clone_target<'a>(program: &str, args: &'a [String]) -> &'a str {
    let target = if program == "git" { args.last().unwrap() } else { &args[3] };
    assert!(std::path::Path::new(target).is_absolute(), "{program} {args:?}");
    target
}

fn write_copy(path: &str, file: &str, text: &str) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| e.to_string())?;
    std::fs::write(std::path::Path::new(path).join(file), text).map_err(|e| e.to_string())
}

fn entries(path: std::path::PathBuf) -> usize {
    std::fs::read_dir(path).map(|d| d.count()).unwrap_or(0)
}

// case: accepts only repository identities, not arbitrary git URLs, paths, options or shell fragments
#[test]
fn accepts_only_repository_identities() {
    assert_eq!(repository("owner/repo").as_deref(), Some("owner/repo"));
    assert_eq!(repository("https://github.com/owner/repo.git/").as_deref(), Some("owner/repo"));
    for value in ["../repo", "--upload-pack=evil/repo", "https://user:secret@github.com/owner/repo", "file:///repo", "https://evil.test/owner/repo", "owner/..", "owner/repo;evil", "owner/repo/tree/main"] {
        assert_eq!(repository(value), None, "{value}");
    }
}

// case: uses gh first, shallow-clones into its cache, refreshes after an hour, and keeps the old copy in trash
#[test]
fn uses_gh_first_shallow_clones_into_its_cache_refreshes_after_an_hour_and_keeps_the_old_copy_in_trash() {
    let (_dir, store, _) = fixture();
    let time = clock(1000);
    let (copies, calls) = copies(|program, args, n| write_copy(&clone_target(program, args), "source.txt", &format!("copy {n}")), time.clone());
    let item = github(&store, &copies, "owner/private").unwrap();
    {
        let c = calls.lock().unwrap();
        assert_eq!(c[0].0, "gh");
        assert_eq!(c[0].1[..3], ["repo", "clone", "owner/private"]);
        assert!(c[0].1.contains(&"--depth".to_owned()));
    }
    let cache = store.root().join("reference-repositories").canonicalize().unwrap();
    assert!(std::path::Path::new(&item.path).starts_with(&cache), "{}", item.path);
    bind(&store, "mission_first", None, std::slice::from_ref(&item.id), None).unwrap();
    list(&store, &copies, Some("mission_first")).unwrap();
    assert_eq!(calls.lock().unwrap().len(), 1, "fresh: not downloaded again");
    time.fetch_add(REFRESH_MS + 1, std::sync::atomic::Ordering::SeqCst);
    let live = lease(&store, "run_live_refresh", std::slice::from_ref(&item.id)).unwrap();
    list(&store, &copies, Some("mission_first")).unwrap();
    assert_eq!(calls.lock().unwrap().len(), 1, "a live run's copy is not swapped under it");
    drop(live);
    let refreshed = list(&store, &copies, Some("mission_first")).unwrap().remove(0);
    assert_ne!(refreshed.path, item.path);
    assert_eq!(std::fs::read_to_string(std::path::Path::new(&refreshed.path).join("source.txt")).unwrap(), "copy 2");
    assert_eq!(entries(store.root().join("reference-trash")), 1);
    // The new path is what is saved: a later turn reads it.
    assert_eq!(select(&store, Some("mission_first"), None).unwrap()[0].path, refreshed.path);
    // Refreshed now: the next hour reads this copy, not another download.
    list(&store, &copies, Some("mission_first")).unwrap();
    assert_eq!(calls.lock().unwrap().len(), 2, "a copy just downloaded is not downloaded again");
}

// case: falls back to an HTTPS public clone without shell interpretation
#[test]
fn falls_back_to_an_https_public_clone_without_shell_interpretation() {
    let (_dir, store, _) = fixture();
    let (copies, calls) = copies(
        |program, args, _| if program == "gh" { Err("not installed".into()) } else { write_copy(args.last().unwrap(), "README.md", "public") },
        clock(0),
    );
    github(&store, &copies, "owner/public").unwrap();
    let c = calls.lock().unwrap();
    assert_eq!(c.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["gh", "git"]);
    let git = &c[1].1;
    assert_eq!(git[git.len() - 3..git.len() - 1], ["--", "https://github.com/owner/public.git"]);
}

// case: refuses an oversized clone and recycles it, never the local folder
#[test]
fn refuses_an_oversized_clone_and_recycles_it_never_the_local_folder() {
    let (_dir, store, picked) = fixture();
    let (mut copies, _) = copies(|program, args, _| write_copy(&clone_target(program, args), "large", "too large"), clock(0));
    copies.max_bytes = 5;
    assert!(github(&store, &copies, "owner/large").unwrap_err().contains("larger than 500 MB"));
    assert_eq!(entries(store.root().join("reference-repositories")), 0);
    assert_eq!(entries(store.root().join("reference-trash")), 1);
    assert!(picked.is_dir());
}

// case: only recycles a clone when its last conversation and live run release it
#[test]
fn only_recycles_a_clone_when_its_last_conversation_and_live_run_release_it() {
    let (_dir, store, _) = fixture();
    let (copies, _) = copies(|program, args, _| write_copy(&clone_target(program, args), "README.md", "reference"), clock(0));
    let item = github(&store, &copies, "owner/shared").unwrap();
    bind(&store, "mission_first", None, std::slice::from_ref(&item.id), None).unwrap();
    bind(&store, "mission_other", None, std::slice::from_ref(&item.id), None).unwrap();
    set(&store, "mission_first", &[]).unwrap();
    assert!(std::path::Path::new(&item.path).is_dir());
    let live = lease(&store, "run_live_shared", std::slice::from_ref(&item.id)).unwrap();
    set(&store, "mission_other", &[]).unwrap();
    assert!(std::path::Path::new(&item.path).is_dir(), "the live run still reads it");
    drop(live);
    assert!(!std::path::Path::new(&item.path).exists());
    assert_eq!(entries(store.root().join("reference-trash")), 1);
}

// case: keeps an unsent reference after a failed start releases its lease, until the person removes it
#[test]
fn keeps_an_unsent_reference_after_a_failed_start_releases_its_lease() {
    let (_dir, store, _) = fixture();
    let (copies, _) = copies(|program, args, _| write_copy(&clone_target(program, args), "README.md", "reference"), clock(0));
    let item = github(&store, &copies, "owner/draft").unwrap();
    drop(lease(&store, "run_failed_before_binding", std::slice::from_ref(&item.id)).unwrap());
    assert_eq!(select(&store, None, Some(std::slice::from_ref(&item.id))).unwrap(), vec![item.clone()]);
    assert!(std::path::Path::new(&item.path).is_dir());
    discard(&store, &item.id).unwrap();
    assert!(!std::path::Path::new(&item.path).exists());
}

// case: does not follow a repository junction while counting bytes
// Creating symlinks without elevation is Unix-only.
#[cfg(unix)]
#[test]
fn does_not_follow_a_repository_link_while_counting_bytes() {
    let (dir, _store, picked) = fixture();
    let clone = dir.0.join("clone");
    std::fs::create_dir_all(&clone).unwrap();
    std::fs::write(picked.join("large"), "large outside").unwrap();
    std::os::unix::fs::symlink(&picked, clone.join("link")).unwrap();
    assert_eq!(bytes(&clone, 1), Ok(0));
}

/// The real runner (no fake): a clone that grows past the cap is stopped, and the size check's words are the answer.
#[test]
fn the_real_runner_stops_a_clone_the_size_check_refuses() {
    let (dir, _store, _) = fixture();
    let started = std::time::Instant::now();
    let refused = run_clone("sh", &["-c".into(), "sleep 20".into()], &dir.0, &|| Err(TOO_LARGE.to_owned()));
    assert_eq!(refused, Err(TOO_LARGE.to_owned()));
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "stopped, not waited out: {:?}", started.elapsed());
    assert_eq!(run_clone("sh", &["-c".into(), "exit 0".into()], &dir.0, &|| Ok(())), Ok(()));
    assert_eq!(run_clone("sh", &["-c".into(), "exit 3".into()], &dir.0, &|| Ok(())), Err(DOWNLOAD_FAILED.to_owned()));
}

/// gh hands the download to a git of its own: stopping one stops the other.
#[cfg(unix)]
#[test]
fn a_stopped_clone_takes_what_it_started_with_it() {
    let (dir, _store, _) = fixture();
    let noted = dir.0.join("started");
    let refused = run_clone("sh", &["-c".into(), "sleep 20 & echo $! > started; wait".into()], &dir.0, &|| {
        if std::fs::read_to_string(&noted).is_ok_and(|pid| pid.ends_with('\n')) { Err(TOO_LARGE.to_owned()) } else { Ok(()) }
    });
    assert_eq!(refused, Err(TOO_LARGE.to_owned()));
    let pid = std::fs::read_to_string(&noted).unwrap().trim().to_owned();
    let running = || {
        let state = std::process::Command::new("ps").args(["-o", "stat=", "-p", &pid]).output().unwrap().stdout;
        let state = String::from_utf8_lossy(&state).trim().to_owned();
        !state.is_empty() && !state.starts_with('Z')
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while running() {
        assert!(std::time::Instant::now() < until, "the download it started is still running");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// A gh clone stopped for its size is the answer: it is not tried again over HTTPS, and its partial copy is trashed.
#[test]
fn a_clone_stopped_for_its_size_is_not_tried_again() {
    let (_dir, store, _) = fixture();
    let calls: Calls = Default::default();
    let seen = calls.clone();
    let run = move |program: &str, args: &[String], _: &std::path::Path, check: &dyn Fn() -> Result<(), String>| {
        seen.lock().unwrap().push((program.to_owned(), args.to_vec()));
        write_copy(&clone_target(program, args), "large", "too large")?;
        check()
    };
    let copies = Copies { run: Box::new(run), now: Box::new(|| 0), max_bytes: 5 };
    assert!(github(&store, &copies, "owner/large").unwrap_err().contains("larger than 500 MB"));
    assert_eq!(calls.lock().unwrap().iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["gh"]);
    assert_eq!(entries(store.root().join("reference-repositories")), 0);
}

#[test]
fn a_refused_reference_index_save_keeps_its_conversations_copy() {
    // Electron conversation-references.ts:242–252 saves first, then collects. No Electron test injects disk failure.
    let (_dir, store, _) = fixture();
    let (copies, _) = copies(|program, args, _| write_copy(clone_target(program, args), "README.md", "reference"), clock(0));
    let item = github(&store, &copies, "owner/keep-on-disk-error").unwrap();
    bind(&store, "mission_reference52_disk", None, std::slice::from_ref(&item.id), None).unwrap();
    let before = std::fs::read(store.root().join(FILE)).unwrap();
    let mut attempts = 0;
    let result = set_saving(&store, "mission_reference52_disk", &[], |index| {
        attempts += 1;
        assert!(index["conversations"]["mission_reference52_disk"].as_array().unwrap().is_empty());
        Err("fixture disk write refused".into())
    });
    assert_eq!(result.unwrap_err(), "fixture disk write refused");
    assert_eq!(attempts, 1);
    assert_eq!(std::fs::read(store.root().join(FILE)).unwrap(), before);
    assert_eq!(std::fs::read_to_string(std::path::Path::new(&item.path).join("README.md")).unwrap(), "reference");
    assert_eq!(entries(store.root().join("reference-trash")), 0, "nothing was collected");
}

#[test]
fn a_turn_whose_list_cannot_be_saved_moves_no_copy_away() {
    let (_dir, store, _) = fixture();
    let (copies, _) = copies(|program, args, _| write_copy(clone_target(program, args), "README.md", "reference"), clock(0));
    let item = github(&store, &copies, "owner/keep-on-refused-turn").unwrap();
    bind(&store, "mission_refused_turn", None, std::slice::from_ref(&item.id), None).unwrap();
    let refused = bind_saving(&store, "mission_refused_turn", None, None, &[], None, |_| Err("fixture disk write refused".into()));
    assert_eq!(refused.unwrap_err(), "fixture disk write refused");
    assert_eq!(std::fs::read_to_string(std::path::Path::new(&item.path).join("README.md")).unwrap(), "reference");
    assert_eq!(entries(store.root().join("reference-trash")), 0, "nothing was collected");
    // The save that goes through takes it, and says so on disk.
    bind(&store, "mission_refused_turn", None, &[], None).unwrap();
    assert_eq!(entries(store.root().join("reference-trash")), 1);
    assert!(load(&store).unwrap()["items"].get(&item.id).is_none());
}

#[test]
fn reference_clones_use_the_persons_gh_and_only_a_fixed_github_https_fallback() {
    // case: reference clones use the person's gh and only a fixed GitHub HTTPS fallback
    // Electron: apps/desktop/src/main/the-network-is-written-down.test.ts:100–107.
    let (_dir, store, _) = fixture();
    let (copies, calls) = copies(
        |program, args, _| {
            if program == "gh" { Err("offline fake gh".into()) }
            else { write_copy(clone_target(program, args), "README.md", "public") }
        },
        clock(0),
    );
    assert!(github(&store, &copies, "https://unrelated.invalid/owner/repo").is_err());
    assert!(calls.lock().unwrap().is_empty(), "a non-GitHub source never reaches the launcher");
    github(&store, &copies, "owner/repo").unwrap();
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(&*calls[0].0, "gh");
    assert_eq!(calls[0].1[..3], ["repo", "clone", "owner/repo"]);
    assert_eq!(&*calls[1].0, "git");
    assert_eq!(calls[1].1[calls[1].1.len() - 3..calls[1].1.len() - 1], ["--", "https://github.com/owner/repo.git"], "the clone's fallback is fixed GitHub HTTPS");
    assert_eq!(SIZE_CAP, 500 * 1024 * 1024);
    let doc = include_str!("../../../../docs/NETWORK.md");
    for words in ["Conversation references from GitHub", "reference-trash", "500 MB"] {
        assert!(doc.contains(words), "reference disclosure is missing: {words}");
    }
}

#[test]
fn a_window_does_not_recycle_an_engines_live_reference_and_the_last_release_collects_it() {
    let (_dir, store, _) = fixture();
    let (copies, _) = copies(|program, args, _| write_copy(&clone_target(program, args), "README.md", "reference"), clock(0));
    let item = github(&store, &copies, "owner/shared").unwrap();
    bind(&store, "mission_first", None, std::slice::from_ref(&item.id), None).unwrap();
    let mut child = reference_reader(&store, &item.id);
    set(&store, "mission_first", &[]).unwrap();
    assert!(std::path::Path::new(&item.path).join("README.md").is_file(), "the engine is still reading that copy");
    assert!(select(&store, None, Some(std::slice::from_ref(&item.id))).is_ok(), "the held record stays");
    finish_reference_reader(&mut child);
    assert!(!std::path::Path::new(&item.path).exists());
    assert_eq!(entries(store.root().join("reference-trash")), 1);
}

#[test]
fn a_window_does_not_refresh_a_copy_an_engine_is_reading() {
    let (_dir, store, _) = fixture();
    let now = clock(0);
    let (copies, calls) = copies(|program, args, n| write_copy(&clone_target(program, args), "README.md", &format!("copy {n}")), now.clone());
    let item = github(&store, &copies, "owner/shared").unwrap();
    bind(&store, "mission_first", None, std::slice::from_ref(&item.id), None).unwrap();
    let mut child = reference_reader(&store, &item.id);
    now.store(REFRESH_MS, std::sync::atomic::Ordering::SeqCst);
    let same = list(&store, &copies, Some("mission_first")).unwrap();
    assert_eq!(same[0].path, item.path);
    assert_eq!(calls.lock().unwrap().len(), 1, "no refresh while the other process reads");
    finish_reference_reader(&mut child);
    let fresh = list(&store, &copies, Some("mission_first")).unwrap();
    assert_ne!(fresh[0].path, item.path);
    assert_eq!(calls.lock().unwrap().len(), 2);
}

fn reference_reader(store: &Store, id: &str) -> std::process::Child {
    use std::io::BufRead;
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "references::references_tests::reference_reader_child", "--nocapture"])
        .env("LOCUST_JOB199_REFERENCE_CHILD", id)
        .env("LOCUST_NATIVE_DATA", store.root())
        .env("LOCUST_ELECTRON_DATA", store.electron())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::inherit())
        .spawn().unwrap();
    let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
    loop {
        let mut line = String::new();
        assert_ne!(output.read_line(&mut line).unwrap(), 0, "reference holder before ready");
        // With one test thread the harness prints "test <name> ... " first, on this same line.
        if line.trim_end().ends_with("REFERENCE-READER-READY") { break; }
    }
    child.stdout = Some(output.into_inner());
    child
}
fn finish_reference_reader(child: &mut std::process::Child) {
    use std::io::Write;
    child.stdin.take().unwrap().write_all(b"release\n").unwrap();
    assert!(child.wait().unwrap().success(), "reference holder failed");
}

#[test]
fn reference_reader_child() {
    let Some(id) = std::env::var_os("LOCUST_JOB199_REFERENCE_CHILD") else { return; };
    let id = id.into_string().unwrap();
    let store = Store::local().unwrap();
    let lease = lease(&store, "run_other_process", std::slice::from_ref(&id)).unwrap();
    use std::io::Write;
    println!("REFERENCE-READER-READY");
    std::io::stdout().flush().unwrap();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    drop(lease);
}

#[test]
fn a_refresh_that_started_before_a_turn_cannot_replace_the_copy_it_selected() {
    use std::sync::Arc;
    let (_dir, store, _) = fixture();
    let now = clock(0);
    let hold: Arc<Mutex<Option<Lease>>> = Default::default();
    let held = hold.clone();
    let during = store.clone();
    let id: Arc<Mutex<Option<String>>> = Default::default();
    let chosen = id.clone();
    let (copies, calls) = copies(move |program, args, n| {
        if n == 2 {
            let chosen = chosen.lock().unwrap().clone().unwrap();
            // The engine starts after the window begins the download, before
            // the window saves its fresh path. No sleeps or real provider.
            let (_, lease) = select_and_lease(&during, None, Some(&[chosen]))?;
            *held.lock().unwrap() = Some(lease);
        }
        write_copy(&clone_target(program, args), "README.md", &format!("copy {n}"))
    }, now.clone());
    let item = github(&store, &copies, "owner/shared").unwrap();
    *id.lock().unwrap() = Some(item.id.clone());
    bind(&store, "mission_first", None, std::slice::from_ref(&item.id), None).unwrap();
    now.store(REFRESH_MS, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(list(&store, &copies, Some("mission_first")).unwrap()[0].path, item.path);
    assert_eq!(calls.lock().unwrap().len(), 2, "clone ran but could not replace the held copy");
    assert_eq!(std::fs::read_to_string(std::path::Path::new(&item.path).join("README.md")).unwrap(), "copy 1");
    drop(hold.lock().unwrap().take());
    let fresh = list(&store, &copies, Some("mission_first")).unwrap();
    assert_ne!(fresh[0].path, item.path);
}

/// The list is read, the turn takes seconds to start, and only then does its conversation keep the list. What the person
/// did with the chips meanwhile is not undone.
#[test]
fn a_chip_changed_while_a_turn_starts_stays_as_the_person_left_it() {
    let (dir, store, _) = fixture();
    let folder = |name: &str| {
        let path = dir.0.join(name);
        std::fs::create_dir_all(&path).unwrap();
        add_folder(&store, &path).unwrap().id
    };
    let (kept, taken_off, put_on, left_out) = (folder("kept"), folder("taken-off"), folder("put-on"), folder("left-out"));
    let now = |mission: &str| select(&store, Some(mission), None).unwrap().into_iter().map(|item| item.id).collect::<Vec<_>>();
    bind(&store, "mission_first", None, &[kept.clone(), taken_off.clone(), left_out.clone()], None).unwrap();
    let (_, turn) = select_and_lease(&store, Some("mission_first"), Some(&[kept.clone(), taken_off.clone()])).unwrap();
    change_item(&store, "mission_first", &put_on, true).unwrap();
    change_item(&store, "mission_first", &taken_off, false).unwrap();
    turn.bind("mission_second", Some("mission_first"), Some("/work")).unwrap();
    assert_eq!(now("mission_second"), [kept.clone(), put_on.clone()]);
    drop(turn);

    // Nothing changed meanwhile: the turn's own list, and a first turn has only that.
    let (_, turn) = select_and_lease(&store, Some("mission_second"), Some(std::slice::from_ref(&kept))).unwrap();
    turn.bind("mission_third", Some("mission_second"), None).unwrap();
    assert_eq!(now("mission_third"), [kept.clone()]);
    let (_, turn) = select_and_lease(&store, None, Some(std::slice::from_ref(&kept))).unwrap();
    turn.bind("mission_new", None, None).unwrap();
    assert_eq!(now("mission_new"), [kept]);
}

#[test]
fn two_reference_readers_hold_the_copy_until_both_have_ended() {
    let (_dir, store, _) = fixture();
    let (copies, _) = copies(|program, args, _| write_copy(&clone_target(program, args), "README.md", "reference"), clock(0));
    let item = github(&store, &copies, "owner/shared").unwrap();
    bind(&store, "mission_first", None, std::slice::from_ref(&item.id), None).unwrap();
    let first = lease(&store, "first", std::slice::from_ref(&item.id)).unwrap();
    let mut second = reference_reader(&store, &item.id);
    set(&store, "mission_first", &[]).unwrap();
    drop(first);
    assert!(std::path::Path::new(&item.path).exists());
    finish_reference_reader(&mut second);
    assert!(!std::path::Path::new(&item.path).exists());
}

/// The file keeps two lines for every turn, and a send that cannot read it is refused: years of turns still read.
#[test]
fn a_long_history_of_turns_never_stops_the_next_send() {
    let (_dir, store, picked) = fixture();
    let item = add_folder(&store, &picked).unwrap();
    bind(&store, "mission_first", None, std::slice::from_ref(&item.id), Some("/work")).unwrap();
    let mut s = load(&store).unwrap();
    for turn in 0..30_000 {
        let id = format!("mission_{turn:036}");
        s["turns"][&id] = json!("mission_first");
        s["folders"][&id] = json!("/work/some/folder/of/the/person");
    }
    store.save_json(FILE, &s).unwrap();
    assert!(std::fs::metadata(store.root().join(FILE)).unwrap().len() > 2 << 20);
    assert_eq!(select(&store, Some("mission_first"), None).unwrap(), vec![item.clone()]);
    bind(&store, "mission_next", Some("mission_first"), std::slice::from_ref(&item.id), Some("/work")).unwrap();
}
