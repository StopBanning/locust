//! The real Commit form and dispatch. Electron's visual contract is CommitChanges.tsx:113–209 and shell.css:23480–23640.
use super::*;

fn fixture() -> State {
    let mut s = State::default();
    scene(&mut s);
    let folder = std::env::temp_dir().join("locust-job48-missing-commit-folder");
    s.teammates[s.selected].folder = Some(folder.to_string_lossy().into_owned());
    s.commit.changes.as_mut().unwrap().0 = folder.clone();
    s.commit.folder = folder;
    s.commit.message = TextEdit::new("Adjust the weekly report.");
    s
}

fn rendered(s: State) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(s, |s, _| view(s, &Palette::new(true)).unwrap_or_else(el), (640.0, 600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} not drawn"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // Rune drains the queued press against the old hit targets before it builds.
    rt.frame(0.0);
}

#[test]
fn the_commit_dialog_and_its_fields_measure_like_electrons_form() {
    // CSS rather than an Electron unit test: shell.css:23480 (width/surface), :23521 (list), :23586 (message).
    let rt = rendered(fixture());
    let elements = rt.elements();
    let find = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let l = crate::look::controls::Look::new(true);
    let card = find("commit-form");
    assert_eq!(card.role, "dialog");
    assert_eq!(card.rect[2], 380.0);
    assert_eq!(card.fill, l.c("bg-raised-2"));
    assert_eq!(card.border_width, 1.0);
    assert_eq!(card.radius, 11.0);
    assert_eq!(find("commit-message").rect[3], 87.0);
    assert_eq!(find("commit-message").fill, l.c("bg-chrome"));
    assert_eq!(find("commit-files").rect[0] - card.rect[0], 9.0);
    assert_eq!(find("commit-status-0").text_color, Some(l.c("amber-text")));
    assert_eq!(find("commit-status-1").text_color, Some(l.c("green-text")));
    assert_eq!(find("commit-status-3").text_color, Some(l.c("red-text")));
}

#[test]
fn a_turn_starting_after_the_frame_blocks_commit_on_press() {
    // CommitChanges.tsx:19–20, 99; the prior frame still has the enabled hit target.
    let mut rt = rendered(fixture());
    rt.state.opening_teammate = Some("Codec".into());
    press(&mut rt, "commit-action-commit");
    assert_eq!(rt.state.commit.working, None, "an old Commit hit target sent half a turn");
}

#[test]
fn the_old_commit_button_never_commits_a_newly_selected_folder() {
    // CommitChanges.tsx:104–106 requires the shown files from the same folder.
    let mut rt = rendered(fixture());
    let next = std::env::temp_dir().join("locust-job48-another-missing-commit-folder");
    rt.state.teammates[0].folder = Some(next.to_string_lossy().into_owned());
    rt.state.commit.folder = next.clone();
    rt.state.commit.changes.as_mut().unwrap().0 = next;
    press(&mut rt, "commit-action-commit");
    assert_eq!(rt.state.commit.working, None, "the old frame sent the new folder");
}

#[test]
fn when_the_remote_goes_away_the_already_drawn_push_cannot_commit_or_push() {
    // CommitChanges.tsx:193–197; no real remote is used, even if the guard is broken.
    let mut rt = rendered(fixture());
    if let Some((_, FolderChanges::Changes { remote, .. })) = &mut rt.state.commit.changes {
        *remote = None;
    }
    press(&mut rt, "commit-action-push");
    assert_eq!(rt.state.commit.working, None, "Push ran without an offered remote");
}

#[test]
fn when_gh_stops_offering_pull_requests_the_already_drawn_button_cannot_commit() {
    // CommitChanges.tsx:198–202.
    let mut rt = rendered(fixture());
    if let Some((_, FolderChanges::Changes { remote: Some(remote), .. })) = &mut rt.state.commit.changes {
        remote.pull_requests = false;
    }
    press(&mut rt, "commit-action-pull-request");
    assert_eq!(rt.state.commit.working, None, "Open a pull request ran after its permission was lost");
}

#[test]
fn commit_rechecks_a_message_deleted_from_the_previous_enabled_frame() {
    // CommitChanges.tsx:189–191.
    let mut rt = rendered(fixture());
    rt.state.commit.message = TextEdit::new(" ");
    press(&mut rt, "commit-action-commit");
    assert_eq!(rt.state.commit.working, None, "the old frame sent an empty message");
}

#[test]
fn a_reread_cannot_slip_newly_changed_files_into_already_drawn_commit() {
    // CommitChanges.tsx:104–106; the previous frame authorized only its own paths.
    let mut rt = rendered(fixture());
    if let Some((_, FolderChanges::Changes { files, .. })) = &mut rt.state.commit.changes {
        files.push(folder_commit::ChangedFile { path: "not-yet-shown.txt".into(), status: folder_commit::ChangeStatus::Added });
    }
    press(&mut rt, "commit-action-commit");
    assert_eq!(rt.state.commit.working, None, "Commit used files that had not been shown");
}

#[test]
fn a_late_busy_or_closed_commit_form_refuses_a_press_before_the_next_frame() {
    // CommitChanges.tsx:140–146,174–202: these states replace or disable the action in the next frame.
    for changed in ["closed", "working", "drafting", "outcome"] {
        let mut rt = rendered(fixture());
        match changed {
            "closed" => rt.state.commit.open = false,
            "working" => rt.state.commit.working = Some(Then::Push),
            "drafting" => rt.state.commit.drafting = true,
            _ => rt.state.commit.result = Some(CommitResult::Refused("Synthetic refusal".into())),
        }
        let before = rt.state.commit.working;
        press(&mut rt, "commit-action-commit");
        assert_eq!(rt.state.commit.working, before, "stale action dispatched while {changed}");
        assert!(!rt.state.commit_job.is_pending() && rt.state.commit_job.take().is_none());
    }
}

#[test]
fn changes_read_from_another_folder_cannot_be_committed_after_the_teammate_moves() {
    // CommitChanges.tsx:104–106: the files shown must come from the folder being committed. The drawn button's own
    // folder still matches; the teammate's folder changes after the frame, before the press.
    let mut rt = rendered(fixture());
    let selected = rt.state.selected;
    let next = std::env::temp_dir().join("locust-job48-moved-teammate-folder");
    rt.state.teammates[selected].folder = Some(next.to_string_lossy().into_owned());
    press(&mut rt, "commit-action-commit");
    assert_eq!(rt.state.commit.working, None, "files read from the old folder were committed");
    assert!(!rt.state.commit_job.is_pending());
}
