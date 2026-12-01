//! ReviewChanges.tsx at 3f8b2e0b2 has no renderer cases for these buttons or dimensions.
//! These rendered checks name its CSS and press the actual hit targets.
use super::*;
use locust_core::worktrees::BranchTurn;
use rune::{Env, Runtime};

const SHA: &str = "0123456789abcdef";

fn in_folder(folder: PathBuf, editing: bool, block: Option<LandBlock>) -> Review {
    Review {
        teammate_id: "tm_codec".into(), name: "Codec".into(), folder,
        review: Some(BranchReview {
            branch: "locust/codec".into(), against: Some("main".into()), base: "abcabc".into(), diff: Some(String::new()),
            turns: vec![BranchTurn { sha: SHA.into(), subject: "Polish the review".into(), at: String::new(),
                files: vec!["notes.txt".into()], merge: false }],
            uncommitted: Vec::new(),
        }),
        preview: Some(LandPreview { branch: "locust/codec".into(), onto: Some("main".into()),
            files: vec!["notes.txt".into()], draft: "Polish the review".into(), block }),
        problem: None, showing: None, turn_text: None, note: None, editing,
        message: TextEdit::new("Polish the review"), working: false, was_running: false,
    }
}

fn fixture(editing: bool, block: Option<LandBlock>) -> (crate::org::tests::Temp, State) {
    let (dir, store) = crate::org::tests::temp_store();
    // This folder does not exist. Even a deliberate break cannot write files in a real checkout.
    let folder = store.root().join("missing-review-folder");
    store.save_json("teammates.json", &serde_json::json!({
        "schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "worktree": true}],
        "missionOwners": {}, "settings": {}
    })).unwrap();
    let mut s = State::default();
    s.data = Some(store);
    s.teammates.push(Teammate {
        id: "tm_codec".into(), name: "Codec".into(), role: "Engineer".into(), runtime: Some("codex".into()),
        model: None, account: None, busy: false, runs_in: "folder".into(), folder: Some(folder.display().to_string()),
    });
    s.review = Some(in_folder(folder, editing, block));
    (dir, s)
}

fn draw(s: &State, _: &mut Cx<State>) -> El {
    let p = Palette::new(true);
    col().w_full().h_full().children(control(s, &p)).children(panel(s, &p))
}

fn rendered(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, draw, (800.0, 840.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<State>, key: &str) {
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x,y);
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.0);
}

fn job_present(s: &State) -> bool {
    s.review_job.is_pending() || s.review_job.take().is_some()
}

#[test]
fn viewer_chrome_header_and_body_use_electrons_rules() {
    let (_dir, mut s) = fixture(false, None);
    s.review.as_mut().unwrap().problem = Some("The branch could not be read.".into());
    s.review.as_mut().unwrap().note = Some("Landed on main.".into());
    let rt = rendered(s);
    let elements = rt.elements();
    let find = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let l = Look::new(true);
    let aside = find("review-changes");
    let head = find("review-head");
    // tokens.css:651–655, shell.css:20896–20902,20944–20971,21152–21189.
    assert_eq!(aside.rect[2], 420.0);
    assert_eq!(aside.fill, l.c("bg-chrome"));
    assert_eq!(aside.border_width, 1.0);
    assert_eq!(head.border_width, 1.0);
    assert_eq!(find("review-icon").rect[0] - head.rect[0], 12.0);
    assert_eq!(find("review-close").rect[2..], [19.0, 19.0]);
    assert_eq!(find("review-problem").rect[0] - head.rect[0], 12.0);
    assert_eq!(find("review-problem").fill, l.c("amber-tint"));
    assert_eq!(find("review-problem").border, l.c("amber-border"));
    assert_eq!(find("review-note").text_color, Some(l.c("text-secondary")));
    assert_eq!(find("review-summary").text_color, Some(l.c("text-muted")));
    assert_eq!(find("review-tabs").label.as_deref(), Some("What to show"));
    assert_eq!(find("review-whole").fill, l.c("hover-surface-strong"));
    assert_eq!(find("review-turn-1").fill.a, 0.0);
    assert_eq!(find("review-turn-1").help.as_deref(), Some("0123456789ab: notes.txt"));
}

#[test]
fn the_header_opens_the_reading_view_but_never_a_folder_changed_before_the_press() {
    let (_dir, mut s) = fixture(false, None);
    s.review = None;
    let mut rt = rendered(s);
    let old = rt.state.teammates[0].folder.clone();
    rt.state.teammates[0].folder = Some("/not-the-shown-folder".into());
    press(&mut rt, "review-changes-open");
    assert!(rt.state.review.is_none(), "the old icon opened a different folder");
    assert!(!job_present(&rt.state));
    rt.state.teammates[0].folder = old;
    rt.update(|_, _| {});
    rt.frame(0.0);
    press(&mut rt, "review-changes-open");
    assert!(rt.state.review.is_some(), "opening from a fresh frame must work");
    assert!(job_present(&rt.state));
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("Reading the branch…")));
}

#[test]
fn land_is_a_separate_confirmed_write_with_electrons_field_and_actions() {
    // ReviewChanges.tsx:370–398 and shell.css:20978–21012.
    let (_dir, s) = fixture(false, None);
    let mut rt = rendered(s);
    press(&mut rt, "review-land-start");
    assert!(rt.state.review.as_ref().unwrap().editing);
    assert!(!job_present(&rt.state), "the first press may not write");
    // The new button is below the larger confirmation field. Finish Rune's layout transition
    // on the virtual frame clock before clicking it; no wall-clock wait.
    rt.frame(1.0);
    let elements = rt.elements();
    let find = |key: &str| elements.iter().find(|e| e.key.as_deref() == Some(key)).unwrap();
    let l = Look::new(true);
    assert_eq!(find("review-land").fill, l.c("bg-raised"));
    assert_eq!(find("review-land").radius, 8.0);
    assert_eq!(find("review-land-message").rect[3], 87.0);
    assert_eq!(find("review-land-message").fill, l.c("bg-chrome"));
    assert_eq!(find("review-land-it").rect[3], 32.0);
    assert_eq!(find("review-land-cancel").rect[3], 30.0);
    press(&mut rt, "review-land-it");
    assert!(rt.state.review.as_ref().unwrap().working, "pressing the visible Land it must start the write");
    assert!(job_present(&rt.state), "Land it must dispatch exactly the bound review");
}

#[test]
fn old_land_hit_target_refuses_a_moved_folder_changed_preview_or_already_pending_write() {
    for why in ["actual folder", "preview", "already pending", "closed confirmation", "empty message"] {
        let (_dir, s) = fixture(true, None);
        let mut rt = rendered(s);
        let r = rt.state.review.as_mut().unwrap();
        match why {
            "actual folder" => rt.state.teammates[0].folder = Some("/different-actual-folder".into()),
            "preview" => r.preview.as_mut().unwrap().files.push("unseen.txt".into()),
            "already pending" => r.working = true,
            "closed confirmation" => r.editing = false,
            _ => r.message = TextEdit::new(" "),
        }
        press(&mut rt, "review-land-it");
        assert!(!job_present(&rt.state), "a stale press still dispatched while {why}");
    }
}

#[test]
fn resolve_dispatches_only_from_a_current_editable_conflict_and_not_when_pending() {
    // ReviewChanges.tsx:328–367; the action is not ordinary approval or deletion.
    for why in ["mode", "conflict", "pending", "valid"] {
        let (_dir, s) = fixture(false, Some(LandBlock::Conflicts(vec!["notes.txt".into()])));
        let mut rt = rendered(s);
        let r = rt.state.review.as_mut().unwrap();
        match why {
            "mode" => rt.state.composer_mode = Some("ask".into()),
            "conflict" => r.preview.as_mut().unwrap().block = None,
            "pending" => r.working = true,
            _ => {}
        }
        press(&mut rt, "review-resolve");
        assert_eq!(job_present(&rt.state), why == "valid", "Resolve under {why}");
    }
}

#[test]
fn selecting_a_turn_uses_its_sha_and_whole_change_without_writing() {
    let (_dir, mut s) = fixture(false, None);
    // Avoid worker timing but use the same protected code path that opens cached turn text.
    s.review.as_mut().unwrap().turn_text = Some((SHA.into(), String::new()));
    let mut rt = rendered(s);
    press(&mut rt, "review-turn-1");
    assert_eq!(rt.state.review.as_ref().unwrap().showing.as_deref(), Some(SHA));
    assert!(!rt.state.review.as_ref().unwrap().working);
    press(&mut rt, "review-whole");
    assert!(rt.state.review.as_ref().unwrap().showing.is_none());
    assert!(!job_present(&rt.state));
}

#[test]
fn a_review_file_head_names_its_file_status_and_counts_without_copy_in_the_head() {
    // ReviewChanges.tsx:199–209; shell.css:21065–21084; DiffView.tsx:67–68 puts Copy below the body.
    let (_dir, mut s) = fixture(false, None);
    s.review.as_mut().unwrap().review.as_mut().unwrap().diff = Some(
        "diff --git a/notes.txt b/notes.txt\nnew file mode 100644\n--- /dev/null\n+++ b/notes.txt\n@@ -0,0 +1 @@\n+notes\n".into(),
    );
    let rt = rendered(s);
    let elements = rt.elements();
    let head = elements.iter().position(|e| e.key.as_deref() == Some("review-file-head-notes.txt")).unwrap();
    let find_text = |wanted| elements.iter().find(|e| e.parent == Some(head) && e.text.as_deref() == Some(wanted)).unwrap();
    let l = Look::new(true);
    assert_eq!(find_text("notes.txt").text_color, Some(l.c("text-primary")));
    assert_eq!(find_text("added").text_color, Some(l.c("text-muted")));
    assert!(!elements.iter().any(|e| e.parent == Some(head) && e.text.as_deref() == Some("Copy")));
    assert!(elements.iter().any(|e| e.text.as_deref() == Some("+1")));
}

#[test]
fn land_it_refuses_when_the_teammates_run_starts_after_the_card_was_drawn() {
    // ReviewChanges.tsx: land waits while the teammate's run is live (its turn is saved when it ends). The run starts
    // after the frame drew Land it, so the press lands on the old button before any redraw hides it.
    let (_dir, s) = fixture(true, None);
    let mut rt = rendered(s);
    let store = rt.state.data.clone().unwrap();
    store.save_json("teammates.json", &serde_json::json!({
        "schemaVersion": 1, "teammates": [{"teammateId": "tm_codec", "worktree": true}],
        "missionOwners": {"mission_live": "tm_codec"}, "settings": {}
    })).unwrap();
    rt.state.settings_panel.own_copies = Some(crate::own_copies::with_live_missions(vec!["mission_live".into()]));
    press(&mut rt, "review-land-it");
    assert!(!job_present(&rt.state), "Land it dispatched while the teammate's run was live");
    assert!(!rt.state.review.as_ref().unwrap().working);
}

#[test]
fn the_header_never_replaces_another_review_that_is_still_writing() {
    // A land or resolve for another folder is in flight: pressing the header may not drop it for a fresh read.
    let (_dir, mut s) = fixture(false, None);
    let r = s.review.as_mut().unwrap();
    r.folder = PathBuf::from("/a-review-still-writing");
    r.working = true;
    let mut rt = rendered(s);
    press(&mut rt, "review-changes-open");
    let r = rt.state.review.as_ref().unwrap();
    assert_eq!(r.folder, PathBuf::from("/a-review-still-writing"), "the working review was replaced");
    assert!(r.working);
    assert!(!job_present(&rt.state));
}
