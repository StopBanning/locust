use super::*;

// case: C1: refuses to remove a copy with uncommitted work, naming it, and keeps every file
#[test]
fn remove_names_the_uncommitted_files_and_keep_it_closes_the_question_without_touching_them() {
    let mut f = Fixture::new();
    std::fs::write(f.tree.join("draft.md"), "keep me\n").unwrap();
    f.press("remove");
    assert!(f.says(
        "tm_codec's copy has 1 uncommitted change that is not on locust/codec: draft.md. Removing it deletes it for good."
    ));
    f.press("keep");
    assert!(f.says("Remove"));
    assert!(!f.says("Delete the changes and remove"));
    assert_eq!(std::fs::read_to_string(f.tree.join("draft.md")).unwrap(), "keep me\n");
    assert_eq!(std::fs::read_to_string(f.work.join("README.md")).unwrap(), "project\n");
    assert!(!f.work.join("draft.md").exists());
}

// case: C1: removes it only for the exact changes agreed to -- one made since is refused again
#[test]
fn delete_reasks_if_another_change_arrives_and_only_removes_the_confirmed_copy() {
    let mut f = Fixture::new();
    let manager = Manager::new(&f.work);
    let peer = manager.ensure("tm_other", "Other", None).unwrap();
    std::fs::write(peer.join("other.md"), "other work\n").unwrap();
    std::fs::write(f.tree.join("draft.md"), "keep until agreed\n").unwrap();
    f.press("remove");
    std::fs::write(f.tree.join("another.md"), "new work\n").unwrap();
    f.press("delete");
    assert!(f.says(
        "tm_codec's copy has 2 uncommitted changes that are not on locust/codec: another.md, draft.md. Removing it deletes them for good."
    ));
    assert_eq!(std::fs::read_to_string(f.tree.join("draft.md")).unwrap(), "keep until agreed\n");
    assert_eq!(std::fs::read_to_string(f.tree.join("another.md")).unwrap(), "new work\n");
    f.press("delete");
    assert!(!f.tree.exists());
    assert_eq!(std::fs::read_to_string(peer.join("other.md")).unwrap(), "other work\n");
    assert_eq!(std::fs::read_to_string(f.work.join("README.md")).unwrap(), "project\n");
    assert!(git(&f.work, &["branch", "--list", "locust/codec"]).contains("locust/codec"));
}

// case: C1: removes a clean copy at once, with git’s own unforced remove
#[test]
fn remove_takes_a_clean_copy_at_once_without_removing_its_branch() {
    let mut f = Fixture::new();
    f.press("remove");
    assert!(!f.tree.exists());
    assert!(!f.says("Delete the changes and remove"));
    assert!(git(&f.work, &["branch", "--list", "locust/codec"]).contains("locust/codec"));
    assert_eq!(std::fs::read_to_string(f.work.join("README.md")).unwrap(), "project\n");
}

// Code-only: the disabled/absent row in WorktreeRow.tsx:49-70 has no accepting press.
#[test]
fn a_remove_press_left_over_from_another_folder_does_not_remove_the_current_copy() {
    let mut f = Fixture::new();
    let other = Fixture::new_in(f.root.join("another-project"));
    // Swap the model without drawing a new frame: these hit the original row's captured callbacks.
    f.rt.state.settings_panel.own_copies = other.rt.state.settings_panel.own_copies.clone();
    f.press("remove");
    assert!(f.tree.exists());
    assert!(other.tree.exists());
}

// Code-only: Keep it dismisses that particular question; an old Delete is no longer an answer to it.
#[test]
fn a_discard_press_after_keep_it_cannot_use_the_old_consent() {
    let mut f = Fixture::new();
    let draft = f.tree.join("draft.md");
    std::fs::write(&draft, "keep me\n").unwrap();
    f.press("remove");
    let (kx, ky) = f.rt.find(&format!("own-copy-keep-{CODEC}")).unwrap();
    let (dx, dy) = f.rt.find(&format!("own-copy-delete-{CODEC}")).unwrap();
    f.rt.pointer_down(kx, ky);
    f.rt.pointer_up(kx, ky);
    f.rt.pointer_down(dx, dy);
    f.rt.pointer_up(dx, dy);
    f.rt.frame(0.0);
    assert_eq!(std::fs::read_to_string(draft).unwrap(), "keep me\n");
    assert!(f.rt.state.settings_panel.own_copies.as_ref().unwrap().answers.is_empty());
    // Both presses were queued before the frame above. Now finish the old label's exit animation.
    for _ in 0..40 {
        f.rt.frame(0.05);
    }
    assert!(!f.says("Delete the changes and remove"));
}
