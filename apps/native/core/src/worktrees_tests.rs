//! Electron's worktrees.test.ts and a-turn-is-committed-on-its-own-branch.test.ts, against real git in temporary
//! repositories. Nothing here touches a repository outside the temporary folder.
use super::*;

static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp(prefix: &str) -> Temp {
    let p = std::env::temp_dir().join(format!("{prefix}-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&p).unwrap();
    Temp(std::fs::canonicalize(&p).unwrap())
}

fn git(args: &[&str], cwd: &Path) -> String {
    let out = std::process::Command::new("git").args(args).current_dir(cwd).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A repository with one commit on `main`, a person of its own, and `cart.py`.
fn repository() -> Temp {
    let t = temp("locust-turns");
    git(&["init", "-q", "-b", "main"], &t.0);
    git(&["config", "user.email", "person@locust.test"], &t.0);
    git(&["config", "user.name", "The person"], &t.0);
    std::fs::write(t.0.join("cart.py"), "def total(items):\n    return 0\n").unwrap();
    git(&["add", "."], &t.0);
    git(&["commit", "-q", "-m", "first"], &t.0);
    t
}

fn message(subject: &str) -> CheckpointMessage {
    CheckpointMessage {
        subject: subject.into(),
        body: None,
        trailers: vec![("Locust-Mission".into(), "m_1".into()), ("Locust-Route".into(), "opencode / nemotron".into())],
        author_name: "Wren".into(),
        author_email: "tm_wren@teammates.locust".into(), // made-up teammate author; public-guard: allow
    }
}

#[test]
fn names_a_branch_from_the_teammate_folded_to_what_git_accepts() {
    assert_eq!(branch_name_for("Wren", None), "locust/wren");
    assert_eq!(branch_name_for("  Booty Call! ", None), "locust/booty-call");
    assert_eq!(branch_name_for("...", None), "locust/teammate");
    // A name that folds to nothing is named by the teammate instead, so two such teammates never share a branch.
    assert_eq!(branch_name_for("小明", Some("tm_1a2b3c4d")), "locust/tm_1a2b3c4d");
    assert_eq!(branch_name_for("小红", Some("tm_9f8e7d6c")), "locust/tm_9f8e7d6c");
    assert_eq!(branch_name_for("Wren", Some("tm_1a2b3c4d")), "locust/wren");
    assert!(branch_name_for(&"x".repeat(80), None).len() <= "locust/".len() + 40);
    assert_eq!(distinct_branch_name_for("Dev-1", "tm_dev_one_b2"), "locust/dev-1-dev_one_b2");
}

#[test]
fn reads_the_git_version_and_knows_which_ones_have_worktrees() {
    assert_eq!(parse_git_version("git version 2.45.1.windows.1\n").as_deref(), Some("2.45.1"));
    assert!(git_version_supports_worktrees("2.45.1"));
    assert!(!git_version_supports_worktrees("2.4.9"));
    assert!(git_version_supports_worktrees("3.0"));
}

#[test]
fn keeps_only_the_trees_locust_made_under_the_folder_out_of_a_porcelain_list() {
    let output = [
        "worktree /w/shop", "HEAD abc", "branch refs/heads/main", "",
        "worktree /w/shop/.locust/worktrees/tm_wren", "HEAD def", "branch refs/heads/locust/wren", "",
        "worktree /elsewhere/other", "HEAD 123", "branch refs/heads/feature", "",
    ]
    .join("\n");
    assert_eq!(
        parse_worktree_list(&output, Path::new("/w/shop"), WORKTREE_DIR),
        vec![WorktreeInfo { teammate_id: "tm_wren".into(), path: "/w/shop/.locust/worktrees/tm_wren".into(), branch: "locust/wren".into() }]
    );
}

#[test]
fn names_changes_the_way_git_status_does_a_quoted_path_unquoted() {
    assert_eq!(changed_paths_of(" M NOTES.md\n?? REPORT.md\r\n?? \"with space.md\"\n"), vec!["NOTES.md", "REPORT.md", "with space.md"]);
    assert!(changed_paths_of("").is_empty());
}

#[test]
fn reads_status_z_a_renames_old_name_skipped() {
    let got = status_entries_of(" M cart.py\0?? new file.txt\0R  b.py\0a.py\0");
    assert_eq!(got, vec![(" M".into(), "cart.py".into()), ("??".into(), "new file.txt".into()), ("R ".into(), "b.py".into())]);
}

#[test]
fn reads_the_turns_of_a_log() {
    let sha = "a".repeat(40);
    let merge = "b".repeat(40);
    let log = format!("\x1e{sha}\x1fTurn one\x1f2026-11-12T10:00:00Z\x1fp1\n\ncart.py\nnotes.md\n\x1e{merge}\x1fMerge\x1f2026-11-12T11:00:00Z\x1fp1 p2\n\x1enot-a-sha\x1fx\x1fy\x1fz\n");
    let turns = branch_turns_of(&log);
    assert_eq!(turns.len(), 2);
    assert_eq!((turns[0].subject.as_str(), turns[0].files.clone(), turns[0].merge), ("Turn one", vec!["cart.py".to_string(), "notes.md".to_string()], false));
    assert!(turns[1].merge);
}

#[test]
fn refuses_a_folder_that_is_not_a_repository_with_the_reason() {
    let plain = temp("locust-notrepo");
    let manager = Manager::new(&plain.0);
    let probe = manager.probe();
    assert!(!probe.repository);
    assert_eq!(probe.reason.as_deref(), Some("The project folder is not a git repository."));
    assert!(manager.ensure("tm_wren", "Wren", None).unwrap_err().contains("not a git repository"));
}

#[test]
fn makes_the_tree_under_locust_worktrees_on_its_own_branch_excludes_locust_and_is_idempotent() {
    let root = repository();
    let manager = Manager::new(&root.0);
    assert!(manager.probe().repository);
    let path = manager.ensure("tm_wren", "Wren", None).unwrap();
    assert_eq!(path, root.0.join(".locust/worktrees/tm_wren"));
    assert!(path.join("cart.py").is_file());
    assert_eq!(git(&["rev-parse", "--abbrev-ref", "HEAD"], &path).trim(), "locust/wren");
    assert!(std::fs::read_to_string(root.0.join(".git/info/exclude")).unwrap().contains(".locust/"));
    // The person's checkout does not see the new folder as untracked.
    assert_eq!(git(&["status", "--porcelain"], &root.0).trim(), "");
    assert_eq!(manager.ensure("tm_wren", "Wren", None).unwrap(), path);
    let listed: Vec<(String, String)> = manager.list().into_iter().map(|w| (w.teammate_id, w.branch)).collect();
    assert_eq!(listed, vec![("tm_wren".to_string(), "locust/wren".to_string())]);
}

#[test]
fn two_teammates_whose_names_fold_to_one_branch_each_get_a_tree() {
    let root = repository();
    let manager = Manager::new(&root.0);
    manager.ensure("tm_dev_one_a1", "Dev 1", None).unwrap();
    let second = manager.ensure("tm_dev_one_b2", "Dev-1", None).unwrap();
    assert_eq!(git(&["rev-parse", "--abbrev-ref", "HEAD"], &second).trim(), "locust/dev-1-dev_one_b2");
    manager.ensure("tm_ming_c3", "小明", None).unwrap();
    manager.ensure("tm_hong_d4", "小红", None).unwrap();
    let mut branches: Vec<String> = manager.list().into_iter().map(|e| e.branch).collect();
    branches.sort();
    assert_eq!(branches, vec!["locust/dev-1", "locust/dev-1-dev_one_b2", "locust/tm_hong_d4", "locust/tm_ming_c3"]);
}

#[test]
fn two_teammates_get_two_trees_that_do_not_see_each_other_and_the_main_checkout_stays_untouched() {
    let root = repository();
    let manager = Manager::new(&root.0);
    let wren = manager.ensure("tm_wren", "Wren", None).unwrap();
    let booty = manager.ensure("tm_booty", "Booty", None).unwrap();
    std::fs::write(wren.join("cart.py"), "# notes\nwren was here\n").unwrap();
    std::fs::write(booty.join("cart.py"), "# notes\nbooty was here\n").unwrap();
    assert_eq!(std::fs::read_to_string(root.0.join("cart.py")).unwrap(), "def total(items):\n    return 0\n");
    assert!(std::fs::read_to_string(wren.join("cart.py")).unwrap().contains("wren"));
    assert!(!std::fs::read_to_string(booty.join("cart.py")).unwrap().contains("wren"));
    let mut branches: Vec<String> = manager.list().into_iter().map(|e| e.branch).collect();
    branches.sort();
    assert_eq!(branches, vec!["locust/booty", "locust/wren"]);
    // Booty's edit is uncommitted: removing the tree deletes it, so it goes only when agreed to (C1).
    manager.remove("tm_booty", Some(&["cart.py".into()])).unwrap();
    let ids: Vec<String> = manager.list().into_iter().map(|e| e.teammate_id).collect();
    assert_eq!(ids, vec!["tm_wren"]);
    // The branch outlives the tree: the work is the person's to merge or drop.
    assert!(git(&["branch", "--list", "locust/booty"], &root.0).contains("locust/booty"));
    // A tree removed and asked for again comes back on the same branch.
    let again = manager.ensure("tm_booty", "Booty", None).unwrap();
    assert_eq!(git(&["rev-parse", "--abbrev-ref", "HEAD"], &again).trim(), "locust/booty");
}

// case: C1: refuses to remove a copy with uncommitted work, naming it, and keeps every file
#[test]
fn refuses_to_remove_a_copy_with_uncommitted_work_naming_it_and_keeps_every_file() {
    let root = repository();
    let manager = Manager::new(&root.0);
    let wren = manager.ensure("tm_wren", "Wren", None).unwrap();
    std::fs::write(wren.join("cart.py"), "changed\n").unwrap();
    std::fs::write(wren.join("REPORT.md"), "the findings\n").unwrap();
    let mut changes = manager.uncommitted("tm_wren").unwrap();
    changes.sort();
    assert_eq!(changes, vec!["REPORT.md", "cart.py"]);
    let refused = manager.remove("tm_wren", None).unwrap_err();
    assert_eq!(refused, "It has 2 uncommitted changes, and removing it would delete them.");
    assert_eq!(std::fs::read_to_string(wren.join("REPORT.md")).unwrap(), "the findings\n");
    assert_eq!(manager.list().len(), 1);
}

// case: C1: removes it only for the exact changes agreed to -- one made since is refused again
#[test]
fn removes_it_only_for_the_exact_changes_agreed_to_one_made_since_is_refused_again() {
    let root = repository();
    let manager = Manager::new(&root.0);
    let wren = manager.ensure("tm_wren", "Wren", None).unwrap();
    std::fs::write(wren.join("REPORT.md"), "the findings\n").unwrap();
    std::fs::write(wren.join("LATER.md"), "written after\n").unwrap();
    assert!(manager.remove("tm_wren", Some(&["REPORT.md".into()])).is_err());
    assert_eq!(std::fs::read_to_string(wren.join("LATER.md")).unwrap(), "written after\n");
    manager.remove("tm_wren", Some(&["LATER.md".into(), "REPORT.md".into()])).unwrap();
    assert!(manager.list().is_empty());
    // The branch stays: removing a copy never deletes the teammate's work on its branch.
    assert!(git(&["branch", "--list", "locust/wren"], &root.0).contains("locust/wren"));
}

// case: CI run 47743622995 (7 Dec 2026): on Linux a stand-in git written a moment before it ran failed to start with
// "Text file busy" while another thread's fork still held the file open for writing, and the probe said "git was not
// found on this machine.". A git that is busy for a moment starts once it is let go.
#[cfg(unix)]
#[test]
fn a_git_still_held_open_for_writing_starts_once_it_is_let_go() {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    let tools = temp("locust-busy-git");
    let script = tools.0.join("busy-git");
    let mut held = std::fs::File::create(&script).unwrap();
    held.write_all(b"#!/bin/sh\necho 'git version 2.99.0'\n").unwrap();
    held.flush().unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let let_go = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        drop(held);
    });
    let said = run_git_with(&script.to_string_lossy(), &["--version"], &tools.0, Duration::from_secs(10));
    let_go.join().unwrap();
    assert_eq!(said.map_err(|e| e.message).unwrap().trim(), "git version 2.99.0");
}

// case: C1: removes a clean copy at once, with git’s own unforced remove
#[test]
fn removes_a_clean_copy_at_once() {
    let root = repository();
    #[cfg(unix)]
    let (manager, calls_file, _tools) = {
        use std::os::unix::fs::PermissionsExt;
        let tools = temp("locust-remove-git");
        let calls = tools.0.join("calls.txt");
        let script = tools.0.join("recording-git");
        std::fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexec git \"$@\"\n", calls.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        (Manager::new(&root.0).with_git_program(script.to_string_lossy().into_owned()), Some(calls), Some(tools))
    };
    #[cfg(not(unix))]
    let (manager, calls_file, _tools): (Manager, Option<PathBuf>, Option<Temp>) = (Manager::new(&root.0), None, None);
    manager.ensure("tm_wren", "Wren", None).unwrap();
    manager.remove("tm_wren", None).unwrap();
    assert!(manager.list().is_empty());
    if let Some(calls) = calls_file {
        let log = std::fs::read_to_string(&calls).unwrap();
        let removal = log.lines().find(|l| l.contains("worktree remove")).expect("worktree remove called");
        assert!(!removal.contains("--force"), "clean removal must not pass --force: {removal}");
    }
}

#[test]
fn refuses_an_id_that_could_name_a_path_outside_the_folder() {
    let root = repository();
    let manager = Manager::new(&root.0);
    assert!(manager.ensure("../escape", "x", None).unwrap_err().contains("cannot name a worktree"));
    assert!(manager.remove("..", None).unwrap_err().contains("cannot name a worktree"));
}

#[test]
fn commits_nothing_when_the_turn_changed_nothing() {
    let root = repository();
    let manager = Manager::new(&root.0);
    manager.ensure("tm_wren", "Wren", None).unwrap();
    assert_eq!(manager.checkpoint("tm_wren", &message("Nothing")).unwrap(), Checkpoint::Clean);
}

// Spawns a #!/bin/sh git hook made executable with POSIX mode 0755.
#[cfg(unix)]
#[test]
fn commits_every_change_new_files_too_as_the_teammate_past_a_hook_that_would_refuse_and_leaves_the_persons_branch_alone() {
    let root = repository();
    let hook = root.0.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let manager = Manager::new(&root.0);
    let tree = manager.ensure("tm_wren", "Wren", None).unwrap();
    let main_before = git(&["rev-parse", "main"], &root.0).trim().to_string();
    std::fs::write(tree.join("cart.py"), "def total(items):\n    return sum(items)\n").unwrap();
    std::fs::write(tree.join("cart_test.py"), "assert True\n").unwrap();
    let Checkpoint::Committed { sha, branch, mut files, .. } = manager.checkpoint("tm_wren", &message("Fix the cart total")).unwrap() else {
        panic!("committed")
    };
    assert_eq!(branch, "locust/wren");
    files.sort();
    assert_eq!(files, vec!["cart.py", "cart_test.py"]);
    let shown = git(&["log", "-1", "--format=%an <%ae>%n%B", &sha], &root.0);
    for want in ["Wren <tm_wren@teammates.locust>", "Fix the cart total", "Locust-Mission: m_1", "Locust-Route: opencode / nemotron"] { // made-up teammate author; public-guard: allow
        assert!(shown.contains(want), "{want} in {shown}");
    }
    assert_eq!(git(&["status", "--porcelain"], &tree).trim(), "");
    assert_eq!(git(&["rev-parse", "main"], &root.0).trim(), main_before);
    assert_eq!(std::fs::read_to_string(root.0.join("cart.py")).unwrap(), "def total(items):\n    return 0\n");
}

#[test]
fn refuses_a_teammate_with_no_tree_of_its_own() {
    let root = repository();
    let manager = Manager::new(&root.0);
    assert!(manager.checkpoint("tm_nobody", &message("x")).unwrap_err().contains("no own branch"));
}

#[test]
fn shows_the_branch_against_where_it_left_the_persons_branch_whole_and_turn_by_turn_oldest_first() {
    let root = repository();
    let manager = Manager::new(&root.0);
    let tree = manager.ensure("tm_wren", "Wren", None).unwrap();
    std::fs::write(tree.join("cart.py"), "def total(items):\n    return sum(items)\n").unwrap();
    manager.checkpoint("tm_wren", &message("Turn one")).unwrap();
    std::fs::write(tree.join("notes.md"), "why\n").unwrap();
    manager.checkpoint("tm_wren", &message("Turn two")).unwrap();
    std::fs::write(root.0.join("README.md"), "mine\n").unwrap();
    git(&["add", "."], &root.0);
    git(&["commit", "-q", "-m", "the person's own"], &root.0);
    std::fs::write(tree.join("scratch.txt"), "not yet\n").unwrap();

    let review = manager.review("tm_wren").unwrap();
    assert_eq!(review.branch, "locust/wren");
    assert_eq!(review.against.as_deref(), Some("main"));
    assert_eq!(review.turns.iter().map(|t| t.subject.as_str()).collect::<Vec<_>>(), vec!["Turn one", "Turn two"]);
    assert_eq!(review.turns[1].files, vec!["notes.md"]);
    let diff = review.diff.clone().unwrap();
    assert!(diff.contains("+    return sum(items)") && diff.contains("+++ b/notes.md") && !diff.contains("README.md"), "{diff}");
    assert_eq!(review.uncommitted, vec!["scratch.txt"]);

    let one = manager.turn_diff("tm_wren", &review.turns[0].sha).unwrap();
    assert!(one.contains("cart.py") && !one.contains("notes.md"));
    assert!(manager.turn_diff("tm_wren", &review.base).unwrap_err().contains("not a turn"));
    let main = git(&["rev-parse", "main"], &root.0).trim().to_string();
    assert!(manager.turn_diff("tm_wren", &main).unwrap_err().contains("not a turn"));
    assert!(manager.turn_diff("tm_wren", "HEAD~1").unwrap_err().contains("not a turn"));
}

#[test]
fn never_runs_a_program_the_repository_names_to_draw_a_diff() {
    let root = repository();
    let marker = root.0.join("ran.txt");
    git(&["config", "diff.external", &format!("sh -c \"echo ran > '{}'\"", marker.display())], &root.0);
    let manager = Manager::new(&root.0);
    let tree = manager.ensure("tm_wren", "Wren", None).unwrap();
    std::fs::write(tree.join("cart.py"), "changed\n").unwrap();
    manager.checkpoint("tm_wren", &message("Turn")).unwrap();
    let review = manager.review("tm_wren").unwrap();
    assert!(review.diff.unwrap().contains("+changed"));
    assert!(!marker.exists(), "the repository's diff program never ran");
}

#[cfg(unix)]
#[test]
fn never_runs_the_converter_a_repository_names_for_its_files_when_it_draws_a_diff() {
    let root = repository();
    let marker = root.0.join("converted.txt");
    git(&["config", "diff.shown.textconv", &format!("sh -c 'echo ran > \"{}\"; cat \"$1\"' --", marker.display())], &root.0);
    std::fs::write(root.0.join(".git/info/attributes"), "cart.py diff=shown\n").unwrap();
    let manager = Manager::new(&root.0);
    let tree = manager.ensure("tm_wren", "Wren", None).unwrap();
    std::fs::write(tree.join("cart.py"), "changed\n").unwrap();
    // Plain git does run it here, so its silence below is Locust's doing.
    assert!(git(&["diff", "--", "cart.py"], &tree).contains("+changed"));
    assert!(marker.exists(), "the converter works");
    std::fs::remove_file(&marker).unwrap();
    manager.checkpoint("tm_wren", &message("Turn")).unwrap();
    let review = manager.review("tm_wren").unwrap();
    assert!(manager.turn_diff("tm_wren", &review.turns[0].sha).unwrap().contains("+changed"));
    assert!(review.diff.unwrap().contains("+changed"));
    assert!(!marker.exists(), "neither the review nor one turn's changes ran it");
}

#[test]
fn a_half_made_tree_is_finished_keeping_what_is_in_it_rather_than_handed_out() {
    // git's own `initializing` lock left on a tree whose checkout was cut off: every file reads as deleted.
    let root = repository();
    let manager = Manager::new(&root.0);
    let path = manager.ensure("tm_wren", "Wren", None).unwrap();
    std::fs::write(path.join("KEEP.md"), "made by the teammate\n").unwrap();
    std::fs::remove_file(path.join("cart.py")).unwrap();
    let admin = admin_directory_of(&path.join(".git"), &root.0).expect("its admin folder");
    std::fs::write(admin.join("locked"), "initializing\n").unwrap();
    assert!(manager.checkpoint("tm_wren", &message("x")).unwrap_err().contains("not finished being made"), "never committed half-made");
    assert_eq!(manager.ensure("tm_wren", "Wren", None).unwrap(), path);
    assert!(path.join("cart.py").is_file(), "the checkout was finished");
    assert_eq!(std::fs::read_to_string(path.join("KEEP.md")).unwrap(), "made by the teammate\n", "what was in it is kept");
    assert!(!admin.join("locked").exists(), "and unlocked");
}

fn subject(prompt: &str, runtime: &str, model: &str, outcome: TurnOutcome) -> CheckpointMessage {
    checkpoint_message(prompt, None, "tm_wren", "Wren", "m_1", runtime, Some(model), outcome)
}

#[test]
fn takes_the_persons_words_from_a_routine_step_or_a_tag_not_the_host_text_around_them() {
    let s = |p: &str| subject(p, "codex", "gpt-6-luna", TurnOutcome::Stopped).subject;
    assert_eq!(s("Wren did the step before this one and answered:\n\nstuff\n\nYour step: Write the plan."), "Write the plan.");
    assert_eq!(s("Check the rate.\n\n(You were tagged in Atlas's conversation.)"), "Check the rate.");
    assert!(s(&"x".repeat(200)).chars().count() <= 72);
    assert_eq!(s("   "), "Wren's turn");
    assert!(subject("Go", "codex", "gpt-6-luna", TurnOutcome::Stopped).trailers.contains(&("Locust-Route".into(), "codex / gpt-6-luna".into())));
}

#[test]
fn makes_a_subject_of_the_first_sentence_or_cuts_at_a_word_never_mid_word() {
    let base = |p: &str| subject(p, "opencode", "opencode/nemotron-3-ultra-free", TurnOutcome::Completed);
    assert_eq!(
        base("In cart.py, change `return 0` to `return sum(items)`. Change nothing else and do not run anything.").subject,
        "In cart.py, change `return 0` to `return sum(items)`."
    );
    let long = base("Rename every helper in the billing module so that each name says what it returns and not how").subject;
    assert!(long.chars().count() <= 72 && !long.ends_with(" …"), "{long}");
    assert!(crate::invariants::regex(r" [a-z]+…$").is_match(&long), "{long}");
    let m = base("Go");
    assert!(m.trailers.contains(&("Locust-Route".into(), "opencode / nemotron-3-ultra-free".into())));
    assert!(m.trailers.contains(&("Locust-Turn".into(), "completed".into())));
    assert_eq!(m.author_email, "tm_wren@teammates.locust"); // made-up teammate author; public-guard: allow
}

#[test]
fn a_finished_turn_is_committed_with_its_ask_its_answers_first_line_and_its_teammate_as_author() {
    // Electron a-turn-on-its-own-branch-leaves-a-receipt.test.ts, the committed case's message and receipt.
    let m = checkpoint_message("Fix the cart total\nit doubles", Some("Fixed the total.\nIt summed twice."), "tm_wren", "Wren", "m_1", "codex", None, TurnOutcome::Completed);
    assert_eq!(m.subject, "Fix the cart total");
    assert_eq!(m.body.as_deref(), Some("Fixed the total."));
    assert!(m.trailers.contains(&("Locust-Turn".into(), "completed".into())), "{:?}", m.trailers);
    assert_eq!((m.author_name.as_str(), m.author_email.as_str()), ("Wren", "tm_wren@teammates.locust")); // made-up teammate author; public-guard: allow
    let saved = Checkpoint::Committed {
        sha: "0123456789abcdef0123456789abcdef01234567".into(),
        branch: "locust/wren".into(),
        files: vec!["cart.py".into(), "cart_test.py".into()],
        skipped: vec![],
        merge_finished: false,
        still_marked: Some(vec![]),
    };
    assert_eq!(checkpoint_sentence(&Ok(saved)).as_deref(), Some("Saved this turn on locust/wren as 0123456789ab: 2 files (cart.py, cart_test.py)."));
}

#[test]
fn names_what_was_left_out_for_being_too_big_and_says_nothing_for_a_clean_turn() {
    assert_eq!(
        checkpoint_sentence(&Ok(Checkpoint::Skipped { skipped: vec![("data.bin".into(), 80 * 1024 * 1024)] })).as_deref(),
        Some("Nothing from this turn was saved on the branch. Left out, too big to commit: data.bin (80 MB).")
    );
    let sha = "a".repeat(40);
    let files: Vec<String> = ["a", "b", "c", "d", "e"].iter().map(|s| s.to_string()).collect();
    assert_eq!(
        checkpoint_sentence(&Ok(Checkpoint::Committed { sha: sha.clone(), branch: "locust/wren".into(), files, skipped: vec![], merge_finished: false, still_marked: Some(vec![]) })).as_deref(),
        Some(format!("Saved this turn on locust/wren as {}: 5 files (a, b, c and 2 more).", &sha[..12]).as_str())
    );
    assert_eq!(checkpoint_sentence(&Ok(Checkpoint::Clean)), None);
    let failed = checkpoint_sentence(&Err("git commit: index.lock exists.".into())).unwrap();
    assert!(failed.contains("index.lock exists. They are still in its folder."), "{failed}");
}

// ---- landing (Electron a-branch-lands-as-one-commit.test.ts) -------------------------------------------------------

fn turn(subject: &str) -> CheckpointMessage {
    CheckpointMessage {
        subject: subject.into(),
        body: None,
        trailers: vec![("Locust-Route".into(), "opencode / nemotron".into())],
        author_name: "Wren".into(),
        author_email: "tm_wren@teammates.locust".into(), // made-up teammate author; public-guard: allow
    }
}

/// A repository, Wren's copy on it, and her two turns: cart.py changed, notes.md added.
fn two_turns() -> (Temp, PathBuf, Manager) {
    let root = temp("locust-land");
    git(&["init", "-q", "-b", "main"], &root.0);
    git(&["config", "user.email", "person@locust.test"], &root.0); // made-up person; public-guard: allow
    git(&["config", "user.name", "The person"], &root.0);
    std::fs::write(root.0.join("cart.py"), "def total(items):\n    return 0\n").unwrap();
    std::fs::write(root.0.join("README.md"), "mine\n").unwrap();
    git(&["add", "."], &root.0);
    git(&["commit", "-q", "-m", "first"], &root.0);
    let manager = Manager::new(&root.0);
    let tree = manager.ensure("tm_wren", "Wren", None).unwrap();
    std::fs::write(tree.join("cart.py"), "def total(items):\n    return sum(items)\n").unwrap();
    manager.checkpoint("tm_wren", &turn("Fix the cart total")).unwrap();
    std::fs::write(tree.join("notes.md"), "summed items\n").unwrap();
    manager.checkpoint("tm_wren", &turn("Write down why")).unwrap();
    (root, tree, manager)
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap().replace("\r\n", "\n")
}

#[test]
fn lands_both_turns_as_one_commit_of_the_persons_and_the_teammates_branch_starts_from_it() {
    let (root, _tree, manager) = two_turns();
    let preview = manager.land_preview("tm_wren", "Wren").unwrap();
    assert_eq!(preview.block, None);
    assert_eq!(preview.onto.as_deref(), Some("main"));
    let mut files = preview.files.clone();
    files.sort();
    assert_eq!(files, vec!["cart.py", "notes.md"]);
    assert_eq!(preview.draft, "Fix the cart total\n\n- Fix the cart total\n- Write down why\n\nLocust-Teammate: Wren\nLocust-Route: opencode / nemotron");
    let LandResult::Landed { branch_reset, .. } = manager.land("tm_wren", "Wren", &preview.draft).unwrap() else { panic!("landed") };
    assert!(branch_reset);
    assert_eq!(git(&["rev-list", "--count", "main"], &root.0).trim(), "2");
    assert_eq!(git(&["log", "-1", "--format=%an|%s", "main"], &root.0).trim(), "The person|Fix the cart total");
    assert_eq!(read(&root.0.join("cart.py")), "def total(items):\n    return sum(items)\n");
    assert_eq!(read(&root.0.join("notes.md")), "summed items\n");
    assert_eq!(git(&["status", "--porcelain"], &root.0).trim(), "");
    assert!(manager.review("tm_wren").unwrap().turns.is_empty());
    assert_eq!(manager.land_preview("tm_wren", "Wren").unwrap().block, Some(LandBlock::Nothing));
}

#[test]
fn refuses_when_the_person_has_changed_a_file_it_would_write_and_touches_nothing() {
    let (root, _tree, manager) = two_turns();
    std::fs::write(root.0.join("cart.py"), "def total(items):\n    return 42  # mine, unsaved\n").unwrap();
    let head = git(&["rev-parse", "HEAD"], &root.0);
    assert_eq!(manager.land("tm_wren", "Wren", "").unwrap(), LandResult::Blocked(LandBlock::YourChanges(vec!["cart.py".into()])));
    assert_eq!(read(&root.0.join("cart.py")), "def total(items):\n    return 42  # mine, unsaved\n");
    assert_eq!(git(&["rev-parse", "HEAD"], &root.0), head);
}

#[test]
fn lands_around_the_persons_unsaved_edits_to_other_files_and_keeps_them() {
    let (root, _tree, manager) = two_turns();
    std::fs::write(root.0.join("README.md"), "mine, still being written\n").unwrap();
    assert!(matches!(manager.land("tm_wren", "Wren", "").unwrap(), LandResult::Landed { .. }));
    assert_eq!(read(&root.0.join("README.md")), "mine, still being written\n");
    let mut changed: Vec<String> = git(&["diff", "--name-only", "HEAD~1", "HEAD"], &root.0).lines().map(str::to_owned).collect();
    changed.sort();
    assert_eq!(changed, vec!["cart.py", "notes.md"]);
}

#[test]
fn names_a_conflict_before_touching_anything_the_teammate_resolves_it_on_its_branch_and_then_it_lands() {
    let (root, tree, manager) = two_turns();
    std::fs::write(root.0.join("cart.py"), "def total(items):\n    return len(items)\n").unwrap();
    git(&["commit", "-q", "-am", "mine"], &root.0);
    let head = git(&["rev-parse", "HEAD"], &root.0);
    assert_eq!(manager.land_preview("tm_wren", "Wren").unwrap().block, Some(LandBlock::Conflicts(vec!["cart.py".into()])));
    assert!(matches!(manager.land("tm_wren", "Wren", "").unwrap(), LandResult::Blocked(_)));
    assert_eq!(git(&["rev-parse", "HEAD"], &root.0), head);
    assert_eq!(git(&["status", "--porcelain"], &root.0).trim(), "");

    assert_eq!(manager.start_resolving("tm_wren").unwrap(), vec!["cart.py"]);
    assert!(read(&tree.join("cart.py")).contains("<<<<<<<"));
    assert_eq!(manager.land_preview("tm_wren", "Wren").unwrap().block, Some(LandBlock::Merging));
    std::fs::write(tree.join("cart.py"), "def total(items):\n    return sum(items) if items else len(items)\n").unwrap();
    assert!(matches!(manager.checkpoint("tm_wren", &turn("Resolve the conflict with main")).unwrap(), Checkpoint::Committed { .. }));
    let review = manager.review("tm_wren").unwrap();
    assert!(review.turns.iter().find(|t| t.subject == "Resolve the conflict with main").is_some_and(|t| t.merge));
    assert!(review.diff.unwrap().contains("+    return sum(items) if items else len(items)"));
    let ready = manager.land_preview("tm_wren", "Wren").unwrap();
    assert_eq!(ready.block, None);
    assert!(!ready.draft.contains("Resolve the conflict"));
    assert!(matches!(manager.land("tm_wren", "Wren", "").unwrap(), LandResult::Landed { .. }));
    assert_eq!(read(&root.0.join("cart.py")), "def total(items):\n    return sum(items) if items else len(items)\n");
}

#[test]
fn finishes_the_merge_even_when_the_teammate_resolved_it_by_keeping_its_own_side_which_changes_nothing() {
    let (root, tree, manager) = two_turns();
    std::fs::write(root.0.join("cart.py"), "def total(items):\n    return len(items)\n").unwrap();
    git(&["commit", "-q", "-am", "mine"], &root.0);
    manager.start_resolving("tm_wren").unwrap();
    std::fs::write(tree.join("cart.py"), "def total(items):\n    return sum(items)\n").unwrap();
    let Checkpoint::Committed { merge_finished, .. } = manager.checkpoint("tm_wren", &turn("Keep mine")).unwrap() else { panic!("committed") };
    assert!(merge_finished);
    assert_eq!(manager.land_preview("tm_wren", "Wren").unwrap().block, None);
}

#[test]
fn a_turn_that_asked_instead_of_resolving_does_not_say_the_merge_can_land() {
    let (root, _tree, manager) = two_turns();
    std::fs::write(root.0.join("cart.py"), "def total(items):\n    return len(items)\n").unwrap();
    git(&["commit", "-q", "-am", "mine"], &root.0);
    manager.start_resolving("tm_wren").unwrap();
    let saved = manager.checkpoint("tm_wren", &turn("Which side?"));
    let Ok(Checkpoint::Committed { merge_finished, still_marked, .. }) = &saved else { panic!("committed") };
    assert!(*merge_finished);
    assert_eq!(still_marked.as_deref(), Some(&["cart.py".to_string()][..]));
    let said = checkpoint_sentence(&saved).unwrap();
    assert!(!said.contains("can land now"), "{said}");
    assert!(said.contains("cart.py still has conflict markers, so it cannot land until it is resolved"), "{said}");
    assert_eq!(manager.land_preview("tm_wren", "Wren").unwrap().block, Some(LandBlock::Markers(vec!["cart.py".into()])));
}

#[test]
fn refuses_a_branch_that_still_carries_conflict_markers() {
    let (_root, tree, manager) = two_turns();
    std::fs::write(tree.join("notes.md"), "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> main\n").unwrap();
    manager.checkpoint("tm_wren", &turn("Half a merge")).unwrap();
    assert_eq!(manager.land_preview("tm_wren", "Wren").unwrap().block, Some(LandBlock::Markers(vec!["notes.md".into()])));
}

// Spawns a #!/bin/sh git hook made executable with POSIX mode 0755.
#[cfg(unix)]
#[test]
fn puts_the_checkout_back_exactly_when_the_persons_hook_refuses_the_commit() {
    let (root, _tree, manager) = two_turns();
    let hook = root.0.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho \"lint failed\" >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::write(root.0.join("README.md"), "mine, unsaved\n").unwrap();
    let head = git(&["rev-parse", "HEAD"], &root.0);
    let LandResult::Refused(message) = manager.land("tm_wren", "Wren", "").unwrap() else { panic!("refused") };
    assert!(message.contains("lint failed"), "{message}");
    assert_eq!(git(&["rev-parse", "HEAD"], &root.0), head);
    assert_eq!(read(&root.0.join("cart.py")), "def total(items):\n    return 0\n");
    assert!(!root.0.join("notes.md").exists());
    assert_eq!(read(&root.0.join("README.md")), "mine, unsaved\n");
    assert_eq!(git(&["status", "--porcelain"], &root.0).trim(), "M README.md");
    assert!(!root.0.join(".git/SQUASH_MSG").exists());
    assert_eq!(manager.land_preview("tm_wren", "Wren").unwrap().block, None);
}

#[test]
fn refuses_work_no_turn_saved_and_a_checkout_on_no_branch() {
    let (root, tree, manager) = two_turns();
    std::fs::write(tree.join("scratch.txt"), "by hand\n").unwrap();
    assert_eq!(manager.land_preview("tm_wren", "Wren").unwrap().block, Some(LandBlock::Unsaved(vec!["scratch.txt".into()])));
    std::fs::remove_file(tree.join("scratch.txt")).unwrap();
    git(&["checkout", "-q", "--detach"], &root.0);
    assert_eq!(manager.land_preview("tm_wren", "Wren").unwrap().block, Some(LandBlock::Detached));
}

#[test]
fn needs_git_2_38_to_check_conflicts_without_touching_anything() {
    assert!(git_version_can_land("2.54.0"));
    assert!(git_version_can_land("2.38.0"));
    assert!(!git_version_can_land("2.37.9"));
}

#[test]
fn drafts_one_ask_plainly_and_several_as_a_list() {
    let routes: Vec<String> = ["codex / luna", "codex / luna", ""].iter().map(|s| s.to_string()).collect();
    assert_eq!(landing_draft("Wren", &["Fix it".to_string()], &routes), "Fix it\n\nLocust-Teammate: Wren\nLocust-Route: codex / luna");
    assert_eq!(landing_draft("Wren", &[], &[]), "Wren's work\n\nLocust-Teammate: Wren");
}

/// A `git` stand-in: the real git for everything, except that asked its `--version` it runs `on_version`.
#[cfg(unix)]
fn git_that(on_version: &str) -> (Temp, String) {
    use std::os::unix::fs::PermissionsExt;
    let dir = temp("locust-fake-git");
    let script = dir.0.join("fake-git");
    std::fs::write(&script, format!("#!/bin/sh\nfor a in \"$@\"; do\n  if [ \"$a\" = \"--version\" ]; then {on_version}; fi\ndone\nexec git \"$@\"\n")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = script.to_string_lossy().into_owned();
    (dir, path)
}

// ReviewChanges.tsx: "this machine has an older one" -- said when git cannot even say what version it is.
#[cfg(unix)]
#[test]
fn landing_is_blocked_with_no_version_when_git_cannot_say_its_version() {
    let (_root, _tree, manager) = two_turns();
    let (_dir, fake) = git_that("exit 1");
    let manager = manager.with_git_program(fake);
    assert_eq!(manager.land_preview("tm_wren", "Wren").unwrap().block, Some(LandBlock::OldGit(None)));
    assert!(matches!(manager.land("tm_wren", "Wren", "").unwrap(), LandResult::Blocked(LandBlock::OldGit(None))));
}

#[cfg(unix)]
#[test]
fn landing_is_blocked_with_the_version_when_git_is_older_than_2_38() {
    let (_root, _tree, manager) = two_turns();
    let (_dir, fake) = git_that("echo 'git version 2.30.1'; exit 0");
    let manager = manager.with_git_program(fake);
    assert_eq!(manager.land_preview("tm_wren", "Wren").unwrap().block, Some(LandBlock::OldGit(Some("2.30.1".into()))));
}

// ---- Electron a-codex-turn-on-its-branch-is-completed.test.ts ------------------------------------------------------

#[test]
fn finds_a_completion_written_before_the_process_ended() {
    assert_eq!(
        turn_outcome_of(&["run.started", "message.delta", "run.completed", "usage"]),
        TurnOutcome::Completed
    );
}

#[test]
fn says_stopped_for_a_run_the_person_stopped_and_failed_for_one_that_failed() {
    assert_eq!(turn_outcome_of(&["run.started", "run.cancelled"]), TurnOutcome::Stopped);
    assert_eq!(turn_outcome_of(&["run.started", "run.failed"]), TurnOutcome::Failed);
}

#[test]
fn takes_the_newest_ending_and_says_failed_when_there_is_none() {
    assert_eq!(turn_outcome_of(&["run.failed", "run.completed"]), TurnOutcome::Completed);
    assert_eq!(turn_outcome_of(&["run.started"]), TurnOutcome::Failed);
}

// ---- Electron a-run-in-its-own-copy-is-not-told-the-project-folder.test.ts -----------------------------------------

fn sample_brief() -> crate::teammate_setup::WorkspaceBrief {
    crate::teammate_setup::WorkspaceBrief {
        text: "# Project\nKeep answers short.".into(),
        lines: 2,
        truncated: false,
    }
}

#[test]
fn names_the_project_folder_to_a_run_that_stands_in_it() {
    let b = sample_brief();
    assert!(crate::people::folder_sentences(None, false, "arena-rpg").join("\n").contains("You are working in the folder \"arena-rpg\""));
    assert!(crate::people::folder_sentences(Some(&b), false, "arena-rpg").join("\n").contains("Instructions for the folder \"arena-rpg\""));
}

#[test]
fn tells_a_run_in_its_own_copy_that_it_has_one_and_never_the_folders_name() {
    let b = sample_brief();
    let plain = crate::people::folder_sentences(None, true, "arena-rpg").join("\n");
    assert_eq!(plain, crate::people::worktree_section());
    assert!(!plain.contains("arena-rpg"));
    let with_brief = crate::people::folder_sentences(Some(&b), true, "arena-rpg").join("\n");
    assert!(!with_brief.contains("\"arena-rpg\""));
    assert!(with_brief.contains("Keep answers short."));
}

// case: hands the run's own folder to the brief, for a teammate's run and for nobody's
#[test]
fn hands_the_runs_own_folder_to_the_brief_for_a_teammates_run_and_for_nobodys() {
    let store_dir = temp("locust-own-copy-store");
    let project_dir = temp("locust-arena-rpg");
    let copy_dir = temp("locust-cmp-1-b");
    let store = crate::store::Store::new(store_dir.0.join("native"), store_dir.0.join("electron")).unwrap();
    std::fs::write(project_dir.0.join("LOCUST.md"), "# Project\nKeep answers short.\n").unwrap();
    // Solo / nobody's run in its own copy: never told the project folder's path, gets worktree wording + LOCUST.md.
    let (solo, _) = crate::people::turn_brief_with_group_room_and_copy(
        &store,
        "nobody",
        &project_dir.0,
        "Make the game.",
        None,
        None,
        Some("opencode"),
        &[],
        0,
        None,
        Some(&copy_dir.0),
    )
    .unwrap();
    assert!(!solo.contains(&project_dir.0.display().to_string()), "solo own copy must not name project folder: {solo}");
    let child_project = crate::child_paths::text(&project_dir.0).unwrap();
    assert!(!solo.contains(&child_project), "solo own copy must not name the project by its child spelling either: {solo}");
    assert!(solo.contains("Your missions run in your own copy of the project"), "{solo}");
    assert!(solo.contains("Keep answers short."), "{solo}");
    // Standing in the project folder itself: told the project folder's full path.
    let (in_project, _) = crate::people::turn_brief_with_group_room_and_copy(
        &store,
        "nobody",
        &project_dir.0,
        "Make the game.",
        None,
        None,
        Some("opencode"),
        &[],
        0,
        None,
        None,
    )
    .unwrap();
    assert!(in_project.contains(&format!("Instructions for the folder \"{}\", from its LOCUST.md.", child_project)), "{in_project}");
}

#[test]
fn in_its_own_line_and_in_its_locust_md_section() {
    let b = sample_brief();
    let folder = "C:\\Users\\me\\work\\shop";
    assert!(crate::people::folder_sentences(None, false, folder).join("\n").contains(&format!("You are working in the folder \"{folder}\".")));
    assert!(crate::people::folder_sentences(Some(&b), false, folder).join("\n").contains(&format!("Instructions for the folder \"{folder}\", from its LOCUST.md.")));
}

#[test]
fn and_a_run_in_its_own_copy_still_hears_neither() {
    let b = sample_brief();
    let folder = "C:\\Users\\me\\work\\shop";
    assert!(!crate::people::folder_sentences(None, true, folder).join("\n").contains(folder));
    assert!(!crate::people::folder_sentences(Some(&b), true, folder).join("\n").contains(folder));
}


// Electron a-folder-given-by-its-short-name-is-still-the-root.test.ts:43–65.
// Rust's canonical DOS spelling has a verbatim prefix that git's listing
// need not carry. Exercise real list/branch parsing on every test platform.
#[test]
fn job249_windows_verbatim_and_git_worktree_spellings_share_only_the_same_root() {
    for (root,git_root) in [
        (r"\\?\C:\fixture\project","C:/fixture/project"),
        (r"\\?\UNC\fixture\share\project","//fixture/share/project"),
        // Uppercase dotted I expands when lowercased; a folded byte offset
        // cannot safely slice the original UTF-8 porcelain name.
        (r"\\?\C:\fixture\İproject","C:/fixture/İproject"),
    ] {
        assert_eq!(git_path_argument_for_platform(Path::new(root),true),git_root);
        let tree=format!("{git_root}/.locust/worktrees/tm_fixture");
        let elsewhere=format!("{git_root}-elsewhere/.locust/worktrees/tm_fixture");
        let output=format!("worktree {git_root}\nHEAD abc\nbranch refs/heads/main\n\nworktree {tree}\nHEAD def\nbranch refs/heads/locust/fixture\n\nworktree {elsewhere}\nHEAD xyz\nbranch refs/heads/elsewhere\n");
        let listed=parse_worktree_list_for_platform(&output,Path::new(root),WORKTREE_DIR,true);
        assert_eq!(listed,vec![WorktreeInfo{teammate_id:"tm_fixture".into(),path:tree,branch:"locust/fixture".into()}]);
        let full=Path::new(root).join(WORKTREE_DIR).join("tm_fixture");
        assert_eq!(recorded_branch_of_for_platform(&output,&full,true),"locust/fixture");
        assert!(recorded_branch_of_for_platform(&output,&Path::new(root).join("other"),true).is_empty());
        assert!(parse_worktree_list_for_platform(&output,Path::new(root),WORKTREE_DIR,false).is_empty());
    }
    // A device, volume GUID or nonabsolute prefix is not a DOS spelling.
    for path in [r"\\?\Volume{fixture}\project",r"\\.\C:\fixture",r"\\?\C:relative"] {
        assert_eq!(windows_git_spelling(path),path.replace('\\',"/"));
    }
}

#[cfg(unix)]
#[test]
fn job249_real_repository_alias_is_one_root_one_tree_and_one_listed_branch(){
    let repo=repository();
    let holder=temp("locust-job249-worktree-alias");
    let alias=holder.0.join("alternate-folder");
    std::os::unix::fs::symlink(&repo.0,&alias).unwrap();
    let manager=Manager::new(&alias);
    assert!(manager.probe().repository);
    let first=manager.ensure("tm_fixture","Fixture",None).unwrap();
    assert_eq!(first,repo.0.join(WORKTREE_DIR).join("tm_fixture"));
    assert!(first.join("cart.py").is_file());
    assert_eq!(manager.ensure("tm_fixture","Fixture",None).unwrap(),first);
    assert_eq!(Manager::new(&repo.0).ensure("tm_fixture","Fixture",None).unwrap(),first);
    let listed=manager.list();
    assert_eq!(listed.len(),1);
    assert_eq!((listed[0].teammate_id.as_str(),listed[0].branch.as_str()),("tm_fixture","locust/fixture"));
}

#[cfg(windows)]
#[test]
fn job249_real_windows_short_repository_name_is_one_root_one_tree_when_volume_supports_it(){
    use std::os::windows::ffi::{OsStrExt,OsStringExt};
    #[link(name="kernel32")]
    unsafe extern "system" {
        fn GetShortPathNameW(long:*const u16,short:*mut u16,cap:u32)->u32;
    }
    let repo=repository();
    let mut input:Vec<u16>=repo.0.as_os_str().encode_wide().collect();
    input.push(0);
    // SAFETY: nul-terminated owned input; query length then supply that
    // many writable u16s, and only read the returned initialized prefix.
    let cap=unsafe{GetShortPathNameW(input.as_ptr(),std::ptr::null_mut(),0)};
    if cap==0 {eprintln!("volume did not supply short names");return;}
    let mut output=vec![0u16;cap as usize];
    let used=unsafe{GetShortPathNameW(input.as_ptr(),output.as_mut_ptr(),cap)};
    if used==0||used>=cap {eprintln!("volume did not supply short names");return;}
    let short=PathBuf::from(std::ffi::OsString::from_wide(&output[..used as usize]));
    if windows_git_spelling(&short.to_string_lossy()).eq_ignore_ascii_case(&windows_git_spelling(&repo.0.to_string_lossy())) {
        eprintln!("volume has no different 8.3 spelling");return;
    }
    let manager=Manager::new(&short);
    assert!(manager.probe().repository);
    let tree=manager.ensure("tm_fixture","Fixture",None).unwrap();
    assert_eq!(std::fs::canonicalize(&tree).unwrap(),std::fs::canonicalize(repo.0.join(WORKTREE_DIR).join("tm_fixture")).unwrap());
    assert!(tree.join("cart.py").is_file());
    assert_eq!(manager.ensure("tm_fixture","Fixture",None).unwrap(),tree);
    let listed=manager.list();
    assert_eq!(listed.len(),1);
    assert_eq!((listed[0].teammate_id.as_str(),listed[0].branch.as_str()),("tm_fixture","locust/fixture"));
}

#[test]
fn work_the_person_has_staged_is_neither_committed_nor_lost_by_a_landing() {
    let (root, _tree, manager) = two_turns();
    std::fs::write(root.0.join("mine.md"), "staged, mine\n").unwrap();
    git(&["add", "mine.md"], &root.0);
    let head = git(&["rev-parse", "HEAD"], &root.0);
    assert_eq!(manager.land("tm_wren", "Wren", "").unwrap(), LandResult::Blocked(LandBlock::YourStaged(vec!["mine.md".into()])));
    assert_eq!(git(&["rev-parse", "HEAD"], &root.0), head);
    assert_eq!(git(&["status", "--porcelain"], &root.0).trim(), "A  mine.md");
    git(&["commit", "-q", "-m", "mine"], &root.0);
    assert!(matches!(manager.land("tm_wren", "Wren", "").unwrap(), LandResult::Landed { .. }));
}

#[test]
fn an_unfinished_merge_of_the_persons_own_is_left_alone() {
    let (root, _tree, manager) = two_turns();
    git(&["checkout", "-q", "-b", "side"], &root.0);
    std::fs::write(root.0.join("side.md"), "side\n").unwrap();
    git(&["add", "side.md"], &root.0);
    git(&["commit", "-q", "-m", "side"], &root.0);
    git(&["checkout", "-q", "main"], &root.0);
    git(&["merge", "-q", "--no-ff", "--no-commit", "side"], &root.0);
    assert_eq!(manager.land("tm_wren", "Wren", "").unwrap(), LandResult::Blocked(LandBlock::YourMerge));
    assert!(root.0.join(".git/MERGE_HEAD").exists());
    assert_eq!(read(&root.0.join("side.md")), "side\n");
}

#[test]
fn only_what_the_person_read_is_landed() {
    let (root, tree, manager) = two_turns();
    let seen = manager.land_preview("tm_wren", "Wren").unwrap();
    std::fs::write(tree.join("unread.md"), "nobody read this\n").unwrap();
    git(&["add", "unread.md"], &tree);
    git(&["commit", "-q", "-m", "since"], &tree);
    assert_eq!(manager.land_as_read("tm_wren", "Wren", "", Some(&seen)).unwrap(), LandResult::Blocked(LandBlock::Moved));
    assert!(!root.0.join("unread.md").exists());
    let seen = manager.land_preview("tm_wren", "Wren").unwrap();
    std::fs::write(root.0.join("other.md"), "the person's own commit\n").unwrap();
    git(&["add", "other.md"], &root.0);
    git(&["commit", "-q", "-m", "mine, since"], &root.0);
    assert_eq!(manager.land_as_read("tm_wren", "Wren", "", Some(&seen)).unwrap(), LandResult::Blocked(LandBlock::Moved));
    let seen = manager.land_preview("tm_wren", "Wren").unwrap();
    assert!(matches!(manager.land_as_read("tm_wren", "Wren", "", Some(&seen)).unwrap(), LandResult::Landed { .. }));
    assert!(root.0.join("unread.md").exists());
}

// Spawns a #!/bin/sh git hook made executable with POSIX mode 0755.
#[cfg(unix)]
#[test]
fn a_commit_hook_that_says_a_great_deal_does_not_stand_the_landing_still() {
    let (root, _tree, manager) = two_turns();
    let hook = root.0.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\nhead -c 400000 /dev/zero | tr '\\0' 'x' >&2\n").unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let start = std::time::Instant::now();
    assert!(matches!(manager.land("tm_wren", "Wren", "").unwrap(), LandResult::Landed { .. }));
    assert!(start.elapsed() < Duration::from_secs(15), "{:?}", start.elapsed());
}

// Spawns a #!/bin/sh git hook made executable with POSIX mode 0755.
#[cfg(unix)]
#[test]
fn a_commit_hook_that_leaves_a_program_running_does_not_hold_the_landing_or_call_it_refused() {
    let (root, _tree, manager) = two_turns();
    let hook = root.0.join(".git/hooks/post-commit");
    std::fs::write(&hook, "#!/bin/sh\nsleep 30 &\n").unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let start = std::time::Instant::now();
    assert!(matches!(manager.land("tm_wren", "Wren", "").unwrap(), LandResult::Landed { .. }));
    assert!(start.elapsed() < Duration::from_secs(15), "{:?}", start.elapsed());
}

#[test]
fn two_turns_that_start_together_make_the_teammates_copy_once() {
    let root = repository();
    let manager = Manager::new(&root.0);
    let made: Vec<_> = std::thread::scope(|s| {
        let starts: Vec<_> = (0..4).map(|_| s.spawn(|| manager.ensure("tm_wren", "Wren", None))).collect();
        starts.into_iter().map(|t| t.join().unwrap().unwrap()).collect()
    });
    assert!(made.iter().all(|path| path == &made[0]));
    assert_eq!(read(&made[0].join("cart.py")), "def total(items):\n    return 0\n");
    assert_eq!(git(&["status", "--porcelain"], &made[0]).trim(), "");
}

/// git's status leaves ignored files out and its remove deletes them: a `.env` a teammate made is named first, and what
/// a build made is not.
#[test]
fn a_copy_with_ignored_work_in_it_is_not_removed_without_naming_it() {
    let root = repository();
    std::fs::write(root.0.join(".gitignore"), ".env\nnode_modules/\n").unwrap();
    git(&["add", "."], &root.0);
    git(&["commit", "-q", "-m", "ignores"], &root.0);
    let manager = Manager::new(&root.0);
    let wren = manager.ensure("tm_wren", "Wren", None).unwrap();
    std::fs::create_dir(wren.join("node_modules")).unwrap();
    std::fs::write(wren.join("node_modules/made.js"), "1\n").unwrap();
    assert!(manager.uncommitted("tm_wren").unwrap().is_empty());
    std::fs::write(wren.join(".env"), "PORT=1\n").unwrap();
    assert_eq!(manager.uncommitted("tm_wren").unwrap(), vec![".env"]);
    assert!(manager.remove("tm_wren", None).is_err());
    assert!(wren.join(".env").is_file());
    manager.remove("tm_wren", Some(&[".env".into()])).unwrap();
    assert!(!wren.exists());
}

#[test]
fn own_copies_work_in_a_project_that_is_itself_a_linked_worktree() {
    let first = repository();
    let elsewhere = temp("locust-linked");
    let project = elsewhere.0.join("project");
    git(&["worktree", "add", "-q", "-b", "side", project.to_str().unwrap()], &first.0);
    let manager = Manager::new(&project);
    let wren = manager.ensure("tm_wren", "Wren", None).unwrap();
    std::fs::write(wren.join("cart.py"), "changed\n").unwrap();
    assert!(matches!(manager.checkpoint("tm_wren", &message("Change the cart")), Ok(Checkpoint::Committed { .. })));
    assert_eq!(git(&["status", "--porcelain"], &project), "");
}

#[test]
fn leaves_a_new_file_over_fifty_megabytes_out_of_the_commit_and_where_it_is() {
    let root = repository();
    let manager = Manager::new(&root.0);
    let tree = manager.ensure("tm_wren", "Wren", None).unwrap();
    std::fs::File::create(tree.join("data.bin")).unwrap().set_len(CHECKPOINT_MAX_FILE_BYTES + 1).unwrap();
    std::fs::write(tree.join("notes.md"), "why\n").unwrap();
    let Checkpoint::Committed { files, skipped, .. } = manager.checkpoint("tm_wren", &message("Turn")).unwrap() else {
        panic!("the small file was not committed")
    };
    assert_eq!(files, vec!["notes.md"]);
    assert_eq!(skipped, vec![("data.bin".to_string(), CHECKPOINT_MAX_FILE_BYTES + 1)]);
    assert!(!git(&["ls-tree", "-r", "--name-only", "HEAD"], &tree).lines().any(|f| f == "data.bin"), "committed");
    assert_eq!(std::fs::metadata(tree.join("data.bin")).unwrap().len(), CHECKPOINT_MAX_FILE_BYTES + 1, "and still there");

    // Alone, it is named and nothing is committed.
    let head = git(&["rev-parse", "HEAD"], &tree);
    let Checkpoint::Skipped { skipped } = manager.checkpoint("tm_wren", &message("Turn two")).unwrap() else {
        panic!("committed with only the big file changed")
    };
    assert_eq!(skipped, vec![("data.bin".to_string(), CHECKPOINT_MAX_FILE_BYTES + 1)]);
    assert_eq!(git(&["rev-parse", "HEAD"], &tree), head);
}

#[test]
fn two_names_that_differ_in_a_byte_that_is_no_text_stay_two_names() {
    let listed = "?? \"caf\\351.txt\"\n?? \"caf\\350.txt\"\n?? \"caf\\303\\251.txt\"\n";
    assert_eq!(would_go(listed), ["\"caf\\351.txt\"", "\"caf\\350.txt\"", "café.txt"]);
}
