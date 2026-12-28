//! Electron's `main/attachments-for-run.test.ts` ("attached files, placed where the run reads"), one Rust test for each
//! of its six cases, in its order, with its files and words. Some carry more than Electron asks, so that breaking a
//! rule fails a test: a second file of the same name, the exclude file, and a real file outside the project.
use super::*;
use crate::attachments::with_attachments;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Project {
    /// The test's own folder, holding the project and a file outside it.
    outer: PathBuf,
    root: PathBuf,
    tree: PathBuf,
    own: PathBuf,
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.outer);
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn project() -> Project {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let outer = std::env::temp_dir().join(format!("locust-attach-run-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&outer);
    let root = outer.join("project");
    let tree = root.join(".locust").join("worktrees").join("tm_wren");
    let own = root.join("elsewhere");
    std::fs::create_dir_all(root.join(".locust").join("attachments")).unwrap();
    std::fs::create_dir_all(tree.join("src")).unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(&own).unwrap();
    write(&root.join(".locust/attachments/shot.png"), "PNG");
    write(&root.join("src/app.ts"), "project copy");
    write(&tree.join("src/app.ts"), "branch copy");
    write(&root.join("NOTES.md"), "notes");
    write(&outer.join("secret.txt"), "secret");
    Project { outer, root, tree, own }
}

fn files(of: &[&str]) -> Vec<String> {
    of.iter().map(|p| (*p).to_owned()).collect()
}

// case: changes nothing for a run in the project folder
#[test]
fn changes_nothing_for_a_run_in_the_project_folder() {
    let p = project();
    let prompt = with_attachments("Look at this.", &files(&[".locust/attachments/shot.png"]));
    assert_eq!(attachments_for_run(&prompt, &p.root, &p.root), prompt);
    // Named the same way with a trailing `.`, it is still the project folder.
    assert_eq!(attachments_for_run(&prompt, &p.root, &p.root.join(".")), prompt);
    // Nothing is copied onto itself, and a repository's exclude file is not touched.
    std::fs::create_dir_all(p.root.join(".git")).unwrap();
    attachments_for_run(&with_attachments("Look at these.", &files(&[".locust/attachments/shot.png", "NOTES.md"])), &p.root, &p.root);
    assert_eq!(read(&p.root.join(".locust/attachments/shot.png")), "PNG");
    assert!(!p.root.join(".git/info/exclude").exists());
}

// case: copies a pasted file into a worktree at the same path
#[test]
fn copies_a_pasted_file_into_a_worktree_at_the_same_path() {
    let p = project();
    let prompt = with_attachments("Look at this.", &files(&[".locust/attachments/shot.png"]));
    assert_eq!(attachments_for_run(&prompt, &p.root, &p.tree), prompt);
    assert_eq!(read(&p.tree.join(".locust/attachments/shot.png")), "PNG");
}

// case: leaves a project file the worktree has alone: its own branch’s copy
#[test]
fn leaves_a_project_file_the_worktree_has_alone_its_own_branchs_copy() {
    let p = project();
    let prompt = with_attachments("Fix this.", &files(&["src/app.ts"]));
    assert_eq!(attachments_for_run(&prompt, &p.root, &p.tree), prompt);
    assert_eq!(read(&p.tree.join("src/app.ts")), "branch copy");
    assert!(!p.tree.join(".locust/attachments/app.ts").exists());
}

// case: copies a project file a folder of its own lacks, and names the copy
#[test]
fn copies_a_project_file_a_folder_of_its_own_lacks_and_names_the_copy() {
    let p = project();
    let sent = attachments_for_run(&with_attachments("Read these.", &files(&["NOTES.md", "src/app.ts"])), &p.root, &p.own);
    assert_eq!(sent, with_attachments("Read these.", &files(&[".locust/attachments/NOTES.md", ".locust/attachments/app.ts"])));
    assert_eq!(read(&p.own.join(".locust/attachments/NOTES.md")), "notes");
    assert_eq!(read(&p.own.join(".locust/attachments/app.ts")), "project copy");

    // Two files of one name get two copies, the second numbered; and in a repository, `.locust/` is kept out of its
    // commits through `.git/info/exclude`, once.
    let p = project();
    write(&p.root.join("lib/app.ts"), "lib copy");
    std::fs::create_dir_all(p.own.join(".git")).unwrap();
    write(&p.own.join(".git/info/exclude"), "# mine");
    let sent = attachments_for_run(&with_attachments("Read these.", &files(&["src/app.ts", "lib/app.ts"])), &p.root, &p.own);
    assert_eq!(sent, with_attachments("Read these.", &files(&[".locust/attachments/app.ts", ".locust/attachments/app-2.ts"])));
    assert_eq!(read(&p.own.join(".locust/attachments/app.ts")), "project copy");
    assert_eq!(read(&p.own.join(".locust/attachments/app-2.ts")), "lib copy");
    assert_eq!(read(&p.own.join(".git/info/exclude")), "# mine\n.locust/\n");
    attachments_for_run(&with_attachments("Again.", &files(&["NOTES.md"])), &p.root, &p.own);
    assert_eq!(read(&p.own.join(".git/info/exclude")), "# mine\n.locust/\n");
}

/// A pasted file and a project file of one name go to a folder that has neither: each keeps its own words.
#[test]
fn a_pasted_file_and_a_project_file_of_one_name_are_two_files() {
    for listed in [[".locust/attachments/report.txt", "docs/report.txt"], ["docs/report.txt", ".locust/attachments/report.txt"]] {
        let p = project();
        write(&p.root.join(".locust/attachments/report.txt"), "pasted");
        write(&p.root.join("docs/report.txt"), "from the project");
        let sent = attachments_for_run_with(&with_attachments("Compare.", &files(&listed)), &p.root, &p.own, |_, _, _| None);
        let named = split_attachments(&sent).1;
        let words = |at: &str| if at.starts_with("docs/") { "from the project" } else { "pasted" };
        assert_eq!(named.len(), 2);
        for (path, listed) in named.iter().zip(listed) {
            assert_eq!(read(&p.own.join(path)), words(listed), "{listed}");
        }
    }
}

// case: never reads outside the project for a path that climbs out of it
#[test]
fn never_reads_outside_the_project_for_a_path_that_climbs_out_of_it() {
    let p = project();
    let prompt = with_attachments("Read this.", &files(&["../../secret.txt"]));
    assert_eq!(attachments_for_run(&prompt, &p.root, &p.own), prompt);
    // One that climbs to a file that IS there is not copied either.
    let prompt = with_attachments("Read this.", &files(&["../secret.txt"]));
    assert_eq!(attachments_for_run(&prompt, &p.root, &p.own), prompt);
    assert!(!p.own.join(".locust/attachments/secret.txt").exists());
    // Nor is a path named from the root of the disk.
    let outside = p.outer.join("secret.txt").to_string_lossy().into_owned();
    let prompt = with_attachments("Read this.", &[outside]);
    assert_eq!(attachments_for_run(&prompt, &p.root, &p.own), prompt);
    assert!(!p.own.join(".locust/attachments/secret.txt").exists());
}

// case: leaves a message without attachments exactly as typed
#[test]
fn leaves_a_message_without_attachments_exactly_as_typed() {
    let p = project();
    assert_eq!(attachments_for_run("Just words.", &p.root, &p.tree), "Just words.");
}

// Electron cloud-turns.ts and codex-mission.ts:2866-2874: a turn on the cloud computer is sent the same placed files,
// and told which of them are Locust's own to carry there.
#[cfg(unix)]
#[test]
fn a_cloud_turn_names_every_file_that_has_to_be_carried() {
    let p = project();
    write(&p.root.join("docs/spec.pdf"), "%PDF");
    let prompt = with_attachments("Read these.", &files(&[".locust/attachments/shot.png", "docs/spec.pdf", "src/app.ts"]));
    let opened = |folder: &Path, pdf: &str, name: &str| {
        assert!(folder.join(pdf).is_file());
        Some(ReadablePdf { pdf: pdf.into(), text: Some(format!("{ATTACHMENT_DIR}/{name}.txt")), pictures: files(&[".locust/attachments/spec.pdf-pages/page-01.png"]), pages: 1 })
    };
    write(&p.own.join("src/app.ts"), "own copy");
    let placed = attachments_placed_for_cloud_with(&prompt, &p.root, &p.own, opened);
    assert_eq!(placed.files, files(&[".locust/attachments/shot.png", ".locust/attachments/spec.pdf",
        ".locust/attachments/spec.pdf.txt", ".locust/attachments/spec.pdf-pages/page-01.png"]));
    assert!(placed.prompt.contains("- .locust/attachments/spec.pdf\n- src/app.ts\n"), "{}", placed.prompt);
    assert!(placed.prompt.contains(".locust/attachments/spec.pdf.txt") && placed.prompt.ends_with("Read these."));
    assert_eq!(read(&p.own.join(".locust/attachments/shot.png")), "PNG");
    assert_eq!(read(&p.own.join(".locust/attachments/spec.pdf")), "%PDF");
    assert_eq!(read(&p.own.join("src/app.ts")), "own copy");
    // In the project's own folder nothing moves, and its own files still have to be carried.
    let same = attachments_placed_for_cloud_with(&with_attachments("Look.", &files(&[".locust/attachments/shot.png", "NOTES.md"])), &p.root, &p.root, |_, _, _| None);
    assert_eq!(same.files, files(&[".locust/attachments/shot.png"]));
    assert_eq!(same.prompt, with_attachments("Look.", &files(&[".locust/attachments/shot.png", "NOTES.md"])));
    assert_eq!(attachments_placed_for_cloud("Just words.", &p.root, &p.own), PlacedForRun { prompt: "Just words.".into(), files: vec![] });
}

#[cfg(unix)]
#[test]
fn a_cloud_turn_never_takes_a_file_through_a_link() {
    use std::os::unix::fs::symlink;
    let p = project();
    symlink(p.outer.join("secret.txt"), p.root.join(".locust/attachments/innocent.txt")).unwrap();
    symlink(p.outer.join("secret.txt"), p.root.join("linked.pdf")).unwrap();
    symlink(&p.outer, p.root.join("up")).unwrap();
    let prompt = with_attachments("Read these.", &files(&[".locust/attachments/innocent.txt", "up/secret.txt", "linked.pdf"]));
    let placed = attachments_placed_for_cloud_with(&prompt, &p.root, &p.own, |_, _, _| panic!("a linked PDF is not opened"));
    assert_eq!(placed.prompt, prompt);
    assert!(!p.own.join(".locust/attachments").exists() || std::fs::read_dir(p.own.join(".locust/attachments")).unwrap().next().is_none());
    // In the project itself as well, where nothing is copied first.
    attachments_placed_for_cloud_with(&prompt, &p.root, &p.root, |_, _, _| panic!("a linked PDF is not opened"));
    // Nor is one written through a link out of the run's folder.
    let aside = p.outer.join("aside");
    std::fs::create_dir_all(&aside).unwrap();
    symlink(&aside, p.own.join(".locust")).unwrap();
    attachments_placed_for_cloud_with(&with_attachments("Read it.", &files(&["NOTES.md"])), &p.root, &p.own, |_, _, _| None);
    assert_eq!(std::fs::read_dir(&aside).unwrap().count(), 0);
    std::fs::remove_file(p.own.join(".locust")).unwrap();
    write(&p.own.join(".locust/attachments/keep"), "");
    symlink(p.outer.join("secret.txt"), p.own.join(".locust/attachments/NOTES.md")).unwrap();
    attachments_placed_for_cloud_with(&with_attachments("Read it.", &files(&["NOTES.md"])), &p.root, &p.own, |_, _, _| None);
    assert_eq!(read(&p.outer.join("secret.txt")), "secret");
}

#[cfg(unix)]
#[test]
fn one_folder_reached_by_two_names_never_empties_its_files() {
    let p = project();
    let other_name = p.outer.join("same-project");
    std::os::unix::fs::symlink(&p.root, &other_name).unwrap();
    let prompt = with_attachments("Look at this.", &files(&[".locust/attachments/shot.png"]));
    assert_eq!(attachments_for_run(&prompt, &other_name, &p.root), prompt);
    assert_eq!(read(&p.root.join(".locust/attachments/shot.png")), "PNG");
    let placed = attachments_placed_for_cloud(&prompt, &other_name, &p.root);
    assert_eq!((placed.prompt, placed.files), (prompt, files(&[".locust/attachments/shot.png"])));
    assert_eq!(read(&p.root.join(".locust/attachments/shot.png")), "PNG");
}

#[test]
fn only_a_file_the_person_picked_is_copied_in_and_a_refused_start_leaves_nothing() {
    let p = project();
    let secret = p.outer.join("secret.txt").to_string_lossy().into_owned();
    let inside = p.root.join("NOTES.md").to_string_lossy().into_owned();
    // Win32 cannot create U+000A in a filename. DEL is legal on NTFS and
    // still takes attachment_preamble's identical JSON-quoted branch.
    #[cfg(windows)]
    let odd_name = "two\u{007f}lines.txt";
    #[cfg(not(windows))]
    let odd_name = "two\nlines.txt";
    let odd = p.outer.join(odd_name).to_string_lossy().into_owned();
    std::fs::write(&odd, "odd").unwrap();
    let copy = p.root.join(".locust/attachments/secret.txt");
    let prompt = with_attachments("Read these.", &[secret.clone(), inside.clone(), "src/app.ts".into()]);
    // Named by words alone: said so, and never copied.
    assert!(names_an_unpicked_file(&prompt, &[]));
    assert!(names_an_unpicked_file(&prompt, std::slice::from_ref(&secret)), "every one has to be the person's");
    assert!(names_an_unpicked_file(&with_attachments("Read it.", std::slice::from_ref(&odd)), std::slice::from_ref(&secret)));
    assert_eq!(PickedCopies::place(&prompt, &[], &p.root).unwrap().prompt, prompt);
    assert!(!copy.exists());
    // Picked: a copy for the one outside, its own name for the one inside, and the rest as it was.
    let picked = [secret.clone(), inside, odd.clone()];
    assert!(!names_an_unpicked_file(&prompt, &picked) && !names_an_unpicked_file("Just words.", &[]));
    let placed = with_attachments("Read these.", &files(&[".locust/attachments/secret.txt", "NOTES.md", "src/app.ts"]));
    let copies = PickedCopies::place(&prompt, &picked, &p.root).unwrap();
    assert_eq!(copies.prompt, placed);
    assert_eq!(read(&copy), "secret");
    drop(copies);
    assert!(!copy.exists(), "a refused start leaves no copy behind");
    assert_eq!(read(&p.root.join("NOTES.md")), "notes", "a project file is not a copy to take away");
    PickedCopies::place(&prompt, &picked, &p.root).unwrap().keep();
    assert_eq!(read(&copy), "secret");
    // A name the list has to quote is still the person's own file.
    let quoted = with_attachments("Read it.", std::slice::from_ref(&odd));
    assert!(!names_an_unpicked_file(&quoted, &picked));
    let copies = PickedCopies::place(&quoted, &picked, &p.root).unwrap();
    assert!(!copies.prompt.contains(&*p.outer.to_string_lossy()), "{}", copies.prompt);
    drop(copies);
    // One that cannot be copied refuses the whole message, and takes back the one that could.
    std::fs::remove_file(&copy).unwrap();
    let gone = p.outer.join("gone.txt").to_string_lossy().into_owned();
    let both = [secret, gone];
    assert!(PickedCopies::place(&with_attachments("Read these.", &both), &both, &p.root).is_err());
    assert!(!copy.exists());
    assert_eq!(read(&p.outer.join("secret.txt")), "secret");
}

/// The person's own ignore list holds a name in an older alphabet: the line is added and nothing of theirs is lost.
#[test]
fn an_ignore_list_that_is_not_plain_text_keeps_every_rule_of_the_persons() {
    let p = project();
    let exclude = p.root.join(".git").join("info").join("exclude");
    std::fs::create_dir_all(exclude.parent().unwrap()).unwrap();
    let theirs = b"secrets.env\ncaf\xe9.txt\nlast".to_vec();
    std::fs::write(&exclude, &theirs).unwrap();
    keep_out_of_git(&p.root);
    let after = std::fs::read(&exclude).unwrap();
    assert_eq!(after, [theirs.as_slice(), b"\n.locust/\n"].concat());
    keep_out_of_git(&p.root);
    assert_eq!(std::fs::read(&exclude).unwrap(), after);
}
