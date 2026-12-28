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
fn a_turn_starting_after_the_frame_keeps_the_open_commit_press_available() {
    // CommitChanges.tsx:99,190–201: open keeps the panel mounted and running
    // is not a disabling term. The prior frame still has the enabled hit
    // target. The host will recheck the shown files, not the running flag.
    let mut rt = rendered(fixture());
    let (sent, heard) = std::sync::mpsc::channel();
    rt.state.commit.test_commit = Some(std::sync::Arc::new(move |action| {
        sent.send(action).unwrap();
        CommitResult::Refused("Fixture refused the commit.".into())
    }));
    rt.state.opening_teammate = Some("Codec".into());
    assert!(turn_running(&rt.state));
    press(&mut rt, "commit-action-commit");
    assert_eq!(rt.state.commit.working, Some(Then::Commit), "the already open form still takes Commit");
    assert_eq!(heard.recv_timeout(std::time::Duration::from_secs(30)).unwrap(), Then::Commit,
        "the actual stale hit target handed the request once to the stand-in host");
    assert!(heard.try_recv().is_err(), "nothing else was dispatched");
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

fn at_width(s: State, width: f32) -> rune::Runtime<State> {
    let mut rt = rune::Runtime::new(
        s,
        |s, _| {
            let p = Palette::new(true);
            col().w_full().child(row().child(control(s, &p, false)))
                .children(view(s, &p))
        },
        (width, 600.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

// case: CommitChanges.tsx:116–136; shell.css:686–698,715–719 — the named trigger shows its active state and closes the form.
#[test]
fn the_commit_trigger_has_electrons_open_tone_and_toggles_the_form() {
    let mut rt = at_width(fixture(), 640.0);
    let l = crate::look::controls::Look::new(true);
    let open = element(&rt, "commit-header");
    assert_eq!((open.rect[3], open.role, open.expanded), (30.0, "button", Some(true)));
    assert!(open.focusable);
    assert_eq!(open.help.as_deref(), Some("4 files changed in this folder and not committed"));
    assert_eq!((open.fill, open.border), (l.c("lime-tint"), l.c("lime-border")));
    press(&mut rt, "commit-header");
    assert!(rt.find("commit-form").is_none(), "the Commit trigger did not close its open form");
    // The paint tracks still show the old tone in the zero-time press frame.
    rt.pointer_move(639.0, 599.0);
    for _ in 0..50 { rt.frame(0.02); }
    let closed = element(&rt, "commit-header");
    assert_eq!(closed.expanded, Some(false));
    assert_eq!((closed.fill, closed.border), (l.c("bg-control"), l.c("border-control")));
}

// case: CommitChanges.tsx:155–170; shell.css:23521–23560 — full path in the hover title, with a bounded file list.
#[test]
fn the_commit_preview_exposes_the_ellipsed_path_and_more_scrolls_in_its_own_list() {
    let mut s = fixture();
    let long = "src/a-very-long-folder/another-very-long-directory/a-file-with-a-long-name-and-an-extension.rs";
    if let Some((_, FolderChanges::Changes { files, .. })) = &mut s.commit.changes {
        files[0].path = long.to_owned();
        files.extend((0..30).map(|i| folder_commit::ChangedFile {
            path: format!("src/other-{i}.rs"),
            status: folder_commit::ChangeStatus::Added,
        }));
    }
    let mut rt = at_width(s, 640.0);
    let path = element(&rt, "commit-path-0");
    let card = element(&rt, "commit-form");
    assert_eq!(path.help.as_deref(), Some(long));
    assert!(path.rect[0] + path.rect[2] <= card.rect[0] + card.rect[2], "{path:?} extends outside the card");
    assert_eq!(element(&rt, "commit-status-0").help.as_deref(), Some("modified"));
    assert!(rt.find("commit-path-6").is_none(), "more than six paths initially shown");
    press(&mut rt, "commit-more");
    assert!(rt.state.commit.all_shown, "and N more did not reveal the rest");
    // Opening the list changes its viewport on the click's first frame, with no size glide.
    assert_eq!(element(&rt, "commit-files").rect[3], 220.0);
    assert!(rt.find("commit-more").is_none());
}

// case: CommitChanges.tsx:189–202; shell.css:710–713,11338–11341,23615–23620 — distinct disabled primary and wrapping actions.
#[test]
fn commit_actions_wrap_inside_a_narrow_form_and_disable_with_their_own_opacity() {
    let mut s = fixture();
    s.commit.message = TextEdit::new("");
    let rt = at_width(s, 285.0);
    let primary = element(&rt, "commit-action-commit");
    let push = element(&rt, "commit-action-push");
    let pr = element(&rt, "commit-action-pull-request");
    let card = element(&rt, "commit-form");
    assert_eq!((primary.opacity, push.opacity, pr.opacity), (0.38, 0.5, 0.5));
    assert!(pr.rect[1] > primary.rect[1], "the last button must wrap rather than leave the form");
    for button in [primary, push, pr] {
        assert!(button.rect[0] + button.rect[2] <= card.rect[0] + card.rect[2], "{button:?} extends outside the card");
    }
}

// case: CommitChanges.tsx:234–260; shell.css:23622–23632 — an after-commit refusal is amber regardless of its wording.
#[test]
fn the_failure_after_a_commit_uses_electrons_refusal_ink_not_a_word_prefix() {
    let mut s = fixture();
    let refusal = "The pull request service is unavailable.";
    s.commit.result = Some(CommitResult::Done {
        sha: "4f2c9a1".into(),
        branch: "main".into(),
        files: 4,
        left_out: Vec::new(),
        new_branch: None,
        pushed: None,
        pull_request_url: None,
        after: Some(refusal.to_owned()),
    });
    let rt = at_width(s, 640.0);
    let l = crate::look::controls::Look::new(true);
    let rows = rt.elements();
    let first = rows.iter().find(|e| e.text.as_deref().is_some_and(|t| t.starts_with("Committed 4 files"))).unwrap();
    let last = rows.iter().find(|e| e.text.as_deref() == Some(refusal)).unwrap();
    assert_eq!(first.text_color, Some(l.c("text-secondary")));
    assert_eq!(last.text_color, Some(l.c("amber-text")));
}

// case: CommitChanges.tsx:148–153; shell.css:23498–23515 — the smaller branch begins lower on the title's baseline.
#[test]
fn the_commit_branch_sits_on_the_title_baseline_not_at_its_top() {
    let rt = at_width(fixture(), 640.0);
    let elements = rt.elements();
    let title = elements.iter().find(|e| e.text.as_deref() == Some("Commit 4 files")).unwrap();
    let branch = elements.iter().find(|e| e.text.as_deref() == Some("on main")).unwrap();
    assert!(branch.rect[1] > title.rect[1], "{title:?} and {branch:?} are top-aligned");
    assert!((branch.rect[0] - (title.rect[0] + title.rect[2]) - 6.0).abs() < 0.1, "title/branch gap");
}

// case: CommitChanges.tsx:171–177; shell.css:23569–23583 — the smaller Message caption sits on the draft link's baseline.
#[test]
fn the_message_label_uses_the_draft_links_baseline() {
    let rt = at_width(fixture(), 640.0);
    let elems = rt.elements();
    let label = elems.iter().find(|e| e.text.as_deref() == Some("Message")).unwrap();
    let draft = element(&rt, "commit-write-it");
    let l = crate::look::controls::Look::new(true);
    assert!(label.rect[1] > draft.rect[1], "the caption and the larger draft link are top-aligned");
    assert_eq!(label.text_color, Some(l.c("text-muted")));
    assert_eq!(draft.text_color, Some(l.c("lime-text")));
}

// CommitChanges.tsx:238–253 and main/index.ts:6437–6459: the receipt's
// pull request is a real button; a refused address speaks beside it.
#[test]
fn job209_commit_receipt_pull_request_link_opens_and_reports_refusal() {
    for (url, label, opened, refusal) in [
        ("https://github.com/example/project/pull/7", "example/project/pull/7", true, None),
        ("file:///outside", "file:///outside", false, Some("Locust does not open that address.")),
    ] {
        let mut s = fixture();
        s.commit.result = Some(CommitResult::Done {
            sha: "1234567".into(), branch: "example".into(), files: 1, left_out: vec![],
            new_branch: None, pushed: Some(true), pull_request_url: Some(url.into()), after: None,
        });
        let mut rt = rendered(s);
        let link = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("commit-pr-link"))
            .expect("the pull request in the actual commit receipt is a button");
        assert_eq!((link.role, link.label.as_deref()), ("button", Some(label)));
        press(&mut rt, "commit-pr-link");
        assert_eq!(rt.state.opened_links, if opened { vec![url.to_owned()] } else { vec![] });
        if let Some(refusal) = refusal {
            assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(refusal)));
        }
        assert!(rt.find("commit-done").is_some());
        assert!(matches!(rt.state.commit.result, Some(CommitResult::Done { .. })));
    }
}

#[test]
fn job209_commit_receipt_returned_open_failure_stays_beside_the_receipt_until_success() {
    let mut s = fixture();
    s.commit.result = Some(CommitResult::Done {
        sha: "1234567".into(), branch: "example".into(), files: 1, left_out: vec![],
        new_branch: None, pushed: Some(true),
        pull_request_url: Some("https://github.com/example/project/pull/7".into()), after: None,
    });
    // An opener refusing a validated address, never the real browser.
    s.commit.test_link_open = Some(|_, _| Err("That link could not be opened. Nothing on this machine changed.".into()));
    let mut rt = rendered(s);
    press(&mut rt, "commit-pr-link");
    let refusal = "That link could not be opened. Nothing on this machine changed.";
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some(refusal)));
    assert!(rt.find("commit-done").is_some());
    rt.state.commit.test_link_open = Some(|_, _| Ok(()));
    press(&mut rt, "commit-pr-link");
    assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some(refusal)));
}

#[test]
fn job209_an_old_commit_receipt_cannot_open_the_new_result() {
    let mut s = fixture();
    s.commit.result = Some(CommitResult::Done {
        sha: "1234567".into(), branch: "example".into(), files: 1, left_out: vec![],
        new_branch: None, pushed: Some(true),
        pull_request_url: Some("https://github.com/example/project/pull/7".into()), after: None,
    });
    let mut rt = rendered(s);
    // Replace the receipt before the previously drawn button can act.
    if let Some(CommitResult::Done { pull_request_url, .. }) = &mut rt.state.commit.result {
        *pull_request_url = Some("https://github.com/example/project/pull/8".into());
    }
    press(&mut rt, "commit-pr-link");
    assert!(rt.state.opened_links.is_empty(), "the stale hit did not open either receipt");
    press(&mut rt, "commit-pr-link");
    assert_eq!(rt.state.opened_links, ["https://github.com/example/project/pull/8"]);
}

// A refusal said under a reply's own link is not this panel's to take away, or to show.
#[test]
fn a_pull_request_link_leaves_another_links_refusal_where_it_was() {
    let mut s = fixture();
    s.commit.result = Some(CommitResult::Done {
        sha: "1234567".into(), branch: "example".into(), files: 1, left_out: vec![],
        new_branch: None, pushed: Some(true),
        pull_request_url: Some("https://github.com/example/project/pull/7".into()), after: None,
    });
    let elsewhere = Some(("ftp://example.test/file".to_owned(), "Locust does not open that address.".to_owned()));
    s.link_refusal = elsewhere.clone();
    let mut rt = rendered(s);
    press(&mut rt, "commit-pr-link");
    assert_eq!(rt.state.opened_links, ["https://github.com/example/project/pull/7"]);
    assert_eq!(rt.state.link_refusal, elsewhere, "the reply's refusal stays beside the reply");
    assert!(rt.state.commit.link_refusal.is_none());
}
