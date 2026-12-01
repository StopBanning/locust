//! The commit rail reads these fields from Git, as Electron folder-commit.ts
//! and ChangesPanel.tsx:199–208 do. The fixture has no remote or user profile.
use super::*;
use std::process::Command;

#[test]
fn changes_keeps_each_commits_sha_subject_author_and_date_for_its_row() {
    struct Repo(std::path::PathBuf);
    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let repo = Repo(std::env::temp_dir().join(format!(
        "locust-changes-commits-{}",
        crate::invariants::unique_nanos()
    )));
    std::fs::create_dir_all(&repo.0).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(&repo.0)
            .args(["-c", "user.name=Débora", "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_AUTHOR_DATE", "2026-11-23T04:30:00Z")
            .env("GIT_COMMITTER_DATE", "2026-11-24T05:35:00Z")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    run(&["init", "-q", "--initial-branch=main"]);
    run(&["commit", "-q", "--allow-empty", "-m", "Starting point"]);
    run(&["switch", "-qc", "feature"]);
    std::fs::write(repo.0.join("report.txt"), "The weekly report.\n").unwrap();
    run(&["add", "report.txt"]);
    run(&["commit", "-q", "-m", "Add the weekly report"]);
    let sha = run(&["rev-parse", "HEAD"]);
    let short = run(&["rev-parse", "--short", "HEAD"]);

    let view = read(&repo.0, Some(&sha)).unwrap();
    assert_eq!(view.commits, [(sha.clone(), "Add the weekly report".into())]);
    let detail = &view.commit_details[&sha];
    assert_eq!(detail.short, short);
    assert_eq!(detail.author, "Débora");
    // folder-commit.ts:342–347 carries Git's committer date verbatim, and Git versions
    // can spell UTC as either Z or +00:00. Ask Git directly for this fixture's spelling.
    assert_eq!(detail.at, run(&["show", "-s", "--format=%cI", "HEAD"]));
    assert_eq!(
        chrono::DateTime::parse_from_rfc3339(&detail.at).unwrap(),
        chrono::DateTime::parse_from_rfc3339("2026-11-24T05:35:00Z").unwrap()
    );
    assert_eq!(view.showing, sha);
}
