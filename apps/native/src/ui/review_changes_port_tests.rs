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
        preview: Some(LandPreview { branch: "locust/codec".into(), read_at: Default::default(), onto: Some("main".into()),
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
    let words=elements.iter().find(|e|e.text.as_deref()==Some("notes.txt")&&e.path.starts_with(&elements[head].path)).unwrap();
    assert!((words.rect[0]-elements[head].rect[0]-10.0).abs()<0.5);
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
    rt.state.mission_owners = locust_core::people::roster_owners(&store, &locust_core::people::team(&store).unwrap());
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

// No Electron renderer case runs a drag. These measurements use ReviewChanges.tsx:373–379
// and the live Chromium CSS resize behavior under shell.css:21000–21012.
fn textarea_rect(rt: &Runtime<State>) -> [f32; 4] {
    rt.elements().iter().find(|e| !e.exiting && e.key.as_deref() == Some("review-land-message")).unwrap().rect
}

fn focus_review_editor(rt: &mut Runtime<State>) {
    // Advance the drawer’s layout on Rune’s test clock before pressing a freshly mounted editor.
    rt.frame(0.125);
    let (x, y) = rt.find("review-land-message").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.state.review.as_ref().unwrap().message.focused, "the click focused the live input");
}

fn move_review_grip(rt: &mut Runtime<State>, dx: f32, dy: f32) {
    let (x, y) = rt.find("review-resize-message").expect("the live textarea has a resize grip");
    rt.pointer_move(x, y);
    rt.frame(0.125);
    let (x, y) = rt.find("review-resize-message").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.016);
    rt.pointer_move(x + dx, y + dy);
    rt.frame(0.0);
    rt.pointer_up(x + dx, y + dy);
    rt.frame(0.0);
}

#[test]
fn the_review_commit_editor_resizes_from_87_to_142_then_down_to_its_18_point_floor() {
    let (_dir, s) = fixture(false, None);
    let mut rt = rendered(s);
    press(&mut rt, "review-land-start");
    focus_review_editor(&mut rt);
    let [_, _, w, h] = textarea_rect(&rt);
    assert_eq!(h, 87.0);
    move_review_grip(&mut rt, 96.0, 55.0);
    assert_eq!(textarea_rect(&rt)[2..], [w, 142.0]);
    assert!(rt.state.review.as_ref().unwrap().message.focused);
    move_review_grip(&mut rt, -80.0, -190.0);
    assert_eq!(textarea_rect(&rt)[2..], [w, 18.0]);
    assert!(rt.state.review.as_ref().unwrap().message.focused);
    assert!(!job_present(&rt.state), "dragging does not land anything");
}

#[test]
fn typing_keeps_the_manual_height_but_a_new_review_editor_starts_at_its_rows() {
    let (_dir, s) = fixture(false, None);
    let mut rt = rendered(s);
    press(&mut rt, "review-land-start");
    focus_review_editor(&mut rt);
    move_review_grip(&mut rt, 0.0, 55.0);
    rt.paste("\nmore\nrows\nkept\nright\nhere");
    rt.frame(0.0);
    assert_eq!(textarea_rect(&rt)[3], 142.0);
    assert_eq!(rt.state.review.as_ref().unwrap().message.text.lines().count(), 6);
    press(&mut rt, "review-land-cancel");
    assert!(!rt.state.review.as_ref().unwrap().editing, "Cancel unmounts the editor");
    rt.frame(0.125);
    press(&mut rt, "review-land-start");
    assert!(rt.state.review.as_ref().unwrap().editing, "the next Land on press mounts a new editor");
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(textarea_rect(&rt)[3], 138.75);
}

#[test]
fn resizing_the_drawn_textarea_does_not_depend_on_the_landing_buttons_being_enabled() {
    let (_dir, s) = fixture(false, None);
    let mut rt = rendered(s);
    press(&mut rt, "review-land-start");
    focus_review_editor(&mut rt);
    // A landing is pending, but Electron's textarea, unlike Land it and Cancel, is not disabled.
    rt.update(|s, _| s.review.as_mut().unwrap().working = true);
    rt.frame(0.125);
    move_review_grip(&mut rt, 0.0, 55.0);
    assert_eq!(textarea_rect(&rt)[3], 142.0);
    assert!(rt.state.review.as_ref().unwrap().working);
    assert!(!job_present(&rt.state));
}

#[test]
fn an_old_grip_press_cannot_resize_a_replacement_review_before_the_next_frame() {
    let (_dir, s) = fixture(false, None);
    let mut rt = rendered(s);
    press(&mut rt, "review-land-start");
    focus_review_editor(&mut rt);
    let (x, y) = rt.find("review-resize-message").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.016);
    rt.update(|s, _| {
        let r = s.review.as_mut().unwrap();
        r.preview.as_mut().unwrap().onto = Some("the-new-branch".into());
    });
    rt.pointer_move(x, y + 55.0);
    rt.frame(0.0);
    rt.pointer_up(x, y + 55.0);
    rt.frame(0.0);
    assert_eq!(textarea_rect(&rt)[3], 87.0);
    assert!(!job_present(&rt.state));
}

#[test]
#[ignore = "optional Job 74 review capture; run alone with LOCUST_REVIEW_RESIZE_SNAP"]
fn draw_the_review_resize_for_the_side_by_side() {
    let Ok(path) = std::env::var("LOCUST_REVIEW_RESIZE_SNAP") else { return };
    let (dir, mut s) = fixture(true, None);
    let draft = &mut s.review.as_mut().unwrap().message;
    draft.replace_text("Tidy the folder.");
    draft.begin_textarea_resize();
    let spec = rune::tooling::AppSpec { fonts: crate::look::FONTS, families: crate::look::FAMILIES,
        ..rune::tooling::AppSpec::new("Review resize", (780.0, 400.0), State::default, |s, cx| {
            let l = Look::new(cx.system_dark());
            col().w_full().h_full().padding(20.0).fill(l.c("bg-app")).child(col().w(600.0)
                .children(s.review.as_ref().and_then(|r| land_card(s, r, &l))))
        })
    };
    let script = std::env::var("LOCUST_REVIEW_RESIZE_SCRIPT").unwrap();
    let at = std::env::var("LOCUST_REVIEW_RESIZE_AT").unwrap();
    let tree = std::path::Path::new(&path).with_extension("json");
    let app = rune::App::new(spec).init(move || s).srgb_blend(true).font_smoothing(crate::look::type_::SMOOTHING);
    let theme = std::env::var("LOCUST_REVIEW_RESIZE_THEME").unwrap_or_else(|_| "dark".into());
    let args = ["--snap", &path, "--tree", &tree.to_string_lossy(), "--script", &script, "--at", &at, "--scale", "1", "--theme", &theme];
    rune::tooling::headless(app, rune::tooling::Args::parse_from(args.map(str::to_owned).into()));
    drop(dir);
}

// case: ReviewChanges.tsx:112,199–211 — the complementary landmark has one path-named section per file in order.
#[test]
fn review_changes_announces_the_landmark_and_one_named_section_per_file() {
    let (_dir, mut s) = fixture(false, None);
    s.review.as_mut().unwrap().review.as_mut().unwrap().diff = Some(
        "diff --git a/first.md b/first.md
--- a/first.md
+++ b/first.md
@@ -1 +1 @@
-one
+two
diff --git a/second.md b/second.md
--- a/second.md
+++ b/second.md
@@ -1 +1 @@
-three
+four
".into()
    );
    let rt = rendered(s);
    let elements = rt.elements();
    let shell = elements.iter().find(|e| e.key.as_deref() == Some("review-changes")).unwrap();
    assert_eq!((shell.role, shell.label.as_deref()), ("complementary", Some("Review changes")));
    let files = elements.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("review-file-") && !k.starts_with("review-file-head-")))
        .map(|e| (e.role, e.label.as_deref())).collect::<Vec<_>>();
    assert_eq!(files, [("region", Some("first.md")), ("region", Some("second.md"))]);
}

/// ReviewChanges.tsx:61–73: if a finished turn is still committing its
/// checkpoint, wait for the host's busy answer before refreshing the branch.
/// Hold an actual worker answer, then move only the mounted window clock.
#[test]
fn job209_review_waits_for_the_checkpoint_and_stops_retrying_on_close() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;
    let (_dir, mut s) = fixture(false, None);
    s.review = None;
    let (called, calls) = mpsc::channel();
    let (release, releases) = mpsc::channel();
    let releases = Arc::new(Mutex::new(releases));
    let branch = in_folder(PathBuf::new(), false, None);
    let read = { let called = called.clone(); let review = branch.review.unwrap(); let preview = branch.preview.unwrap();
        let reads = std::sync::atomic::AtomicUsize::new(0);
        Arc::new(move || {
            called.send("read").unwrap();
            let mut review = review.clone();
            if reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed) != 0 {
                review.branch = "locust/codec-settled".into();
            }
            Answer::Read(Ok(review), Ok(preview.clone()))
        })
    };
    let busy = Arc::new(move || {
        called.send("probe").unwrap();
        releases.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap()
    });
    s.review_test_host = Some(TestHost { read, busy });
    // Begin with the teammate's turn active, then let the real header open.
    s.opening_teammate = Some("tm_codec".into());
    let (wake, woken) = mpsc::channel();
    s.review_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    let mut rt = rendered(s);
    rt.poll = Some(poll);
    press(&mut rt, "review-changes-open");
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "read");
    woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("locust/codec against main")));
    // The visible run ends before the host has released the checkpoint.
    rt.update(|s, _| s.opening_teammate = None);
    rt.frame(0.0);
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "probe",
        "the old branch must not be refreshed while its checkpoint is still being written");
    rt.frame(2.0);
    assert!(calls.try_recv().is_err(), "only one probe can be in flight");
    assert!(rt.find("review-land-start").is_none(), "no landing while the checkpoint's answer is held");
    assert!(rt.find("review-land-block").is_some(), "the existing busy reason stays readable");
    release.send(true).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    let deadline = rt.wake_deadline().expect("a busy checkpoint needs its own clock");
    assert!((deadline - 2.5).abs() < 0.001, "wait 500ms from the answer: {deadline}");
    rt.frame(0.499);
    assert!(calls.try_recv().is_err(), "not before the 500ms deadline");
    rt.frame(0.002);
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "probe");
    release.send(false).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "read");
    woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("locust/codec-settled against main")));
    rt.frame(2.0);
    assert!(calls.try_recv().is_err(), "settled means no more clock");
    // A later turn ends, but the person closes the side panel during the wait.
    rt.update(|s, _| s.opening_teammate = Some("tm_codec".into()));
    rt.frame(0.0);
    rt.update(|s, _| s.opening_teammate = None);
    rt.frame(0.0);
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "probe");
    release.send(true).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Settings));
    rt.frame(1.0);
    assert!(calls.try_recv().is_err(), "the retained Review is not a timer on Settings");
    rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Conversation));
    rt.frame(0.0);
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "probe", "the visible review resumes its wait");
    release.send(true).unwrap();
    woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    press(&mut rt, "review-close");
    rt.frame(1.0);
    assert!(rt.find("review-changes").is_none());
    assert!(calls.try_recv().is_err(), "the unmounted panel never retries");
}

#[test]
fn job209_review_has_the_electron_thirty_probe_limit() {
    use std::sync::{Arc, mpsc};
    use std::time::Duration;
    let (_dir, mut s) = fixture(false, None);
    s.review.as_mut().unwrap().was_running = true;
    let (called, calls) = mpsc::channel();
    let branch = in_folder(PathBuf::new(), false, None);
    let (review, preview) = (branch.review.unwrap(), branch.preview.unwrap());
    let read = { let called = called.clone();
        Arc::new(move || { called.send("read").unwrap(); Answer::Read(Ok(review.clone()), Ok(preview.clone())) })
    };
    let busy = Arc::new(move || { called.send("probe").unwrap(); true });
    s.review_test_host = Some(TestHost { read, busy });
    let (wake, woken) = mpsc::channel();
    s.review_job.set_waker(Arc::new(move || { let _ = wake.send(()); }));
    let mut rt = rendered(s);
    rt.poll = Some(poll);
    rt.frame(0.0);
    for attempt in 0..30 {
        assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "probe", "attempt {attempt}");
        woken.recv_timeout(Duration::from_secs(30)).unwrap();
        rt.frame(0.0);
        rt.frame(0.5);
    }
    assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "read");
    woken.recv_timeout(Duration::from_secs(30)).unwrap();
    rt.frame(0.0);
    rt.frame(10.0);
    assert!(calls.try_recv().is_err(), "thirty is a limit, not an idle interval");
    assert!(rt.find("review-changes").is_some());
}

// App.tsx:10388–10394; shell.css:15856–15879: a 30pt header button,
// 15pt icon, primary ink and strong surface when the review is open.
#[test]
fn job236_review_changes_is_the_same_header_glyph_and_keeps_its_open_wash() {
    for dark in [true,false] {
        job236_review_header_theme(dark);
    }
}

#[inline(never)]
fn job236_review_header_theme(dark:bool) {
    let (_dir, mut s)=fixture(false,None);
    s.review=None;
    s.review_test_host=Some(TestHost{
        read:std::sync::Arc::new(||Answer::Read(Err("Made up unavailable branch".into()),Err("Made up unavailable landing".into()))),
        busy:std::sync::Arc::new(||false),
    });
    let mut rt=Box::new(Runtime::with_text(s,|s,cx|{
        col().w_full().h_full().children(control(s,&Palette::new(cx.env().system_dark)))
    },(800.0,720.0),Env::new(dark,1.0),rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    let l=Look::new(dark);
    rt.frame(0.0);
    let measure=|rt:&Runtime<State>,open:bool| {
        let elements=rt.elements();
        let idx=elements.iter().position(|e|!e.exiting&&e.key.as_deref()==Some("review-changes-open")).unwrap();
        let seat=&elements[idx];
        let glyph=elements.iter().find(|e|!e.exiting&&e.parent==Some(idx)).expect("centred glyph");
        assert_eq!(seat.rect[2..],[30.0,30.0]);
        assert_eq!(glyph.rect[2..],[15.0,15.0]);
        assert!((glyph.rect[0]-seat.rect[0]-7.5).abs()<0.5&&(glyph.rect[1]-seat.rect[1]-7.5).abs()<0.5);
        assert_eq!(seat.radius,l.t.px("radius-control"));
        assert_eq!(glyph.text_color,Some(l.c(if open{"text-primary"}else{"text-muted"})));
        assert_eq!(rt.painted_fill("review-changes-open").map(|c|c.hex()),
            Some(if open{l.c("hover-surface-strong")}else{rune::Color::TRANSPARENT}.hex()));
        eprintln!("Review changes dark={dark}, open={open}, seat={:?}, glyph={:?}",seat.rect,glyph.rect);
    };
    rt.pointer_move(700.0,600.0);
    rt.frame(1.0);
    measure(&rt,false);
    press(&mut rt,"review-changes-open");
    assert!(rt.state.review.is_some());
    rt.pointer_move(700.0,600.0);
    for _ in 0..15 { rt.frame(0.05); }
    measure(&rt,true);
    press(&mut rt,"review-changes-open");
    assert!(rt.state.review.is_none());
    rt.pointer_move(700.0,600.0);
    for _ in 0..15 { rt.frame(0.05); }
    measure(&rt,false);
}

/// Waits for the job's answer to land.
fn answered(s: &State) {
    let from = std::time::Instant::now();
    while s.review_job.is_pending() {
        assert!(from.elapsed() < Duration::from_secs(60), "the answer never landed");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_landing_whose_panel_was_closed_is_not_run_twice_and_still_says_how_it_ended() {
    let (_dir, mut s) = fixture(false, None);
    s.review.as_mut().unwrap().working = true;
    let mut rt = rendered(s);
    press(&mut rt, "review-close");
    assert!(rt.state.review.is_none());
    // Opened again, it is the same panel, still at work: no second job beside the first.
    press(&mut rt, "review-changes-open");
    assert!(rt.state.review.as_ref().is_some_and(|r| r.working));
    assert!(!job_present(&rt.state));
    press(&mut rt, "review-close");
    let refused = Answer::Land(Ok(LandResult::Refused("The branch moved.".into())));
    rt.state.review_job.request(refused, |answer| answer);
    answered(&rt.state);
    assert!(poll(&mut rt.state, 0.0, &mut Tx::default()));
    assert_eq!(rt.state.status, "The branch moved. Your checkout is as it was.");
    assert!(rt.state.review_finishing.is_none());
}

#[test]
fn a_landing_message_being_written_outlives_another_read_of_the_branch() {
    let (_dir, mut s) = fixture(true, None);
    let fresh = |s: &State| Answer::Read(Err("not read".into()), Ok(LandPreview { draft: "The branch's own words".into(), ..s.review.as_ref().unwrap().preview.clone().unwrap() }));
    let land = |s: &mut State| {
        let answer = fresh(s);
        s.review_job.request(answer, |answer| answer);
        answered(&s);
        poll(s, 0.0, &mut Tx::default());
        s.review.as_ref().unwrap().message.text.clone()
    };
    s.review.as_mut().unwrap().message.replace_text("My own words");
    assert_eq!(land(&mut s), "My own words");
    s.review.as_mut().unwrap().editing = false;
    assert_eq!(land(&mut s), "The branch's own words");
}

#[test]
fn asking_for_a_conflict_to_be_resolved_takes_nothing_of_the_persons_and_says_when_it_did_not_go() {
    let (_dir, mut s) = fixture(false, Some(LandBlock::Merging));
    // Nothing can be sent in this window (it has no engine), so the ask does not go.
    s.demo = true;
    s.draft.replace_text("My half-written words");
    s.compare.composer_mode = crate::compare_view::CompareComposerMode::Compare;
    assert!(!ask_teammate(&mut s, &mut Tx::default(), "Resolve them.".into()));
    assert_eq!(s.draft.text, "My half-written words");
    assert_eq!(s.compare.composer_mode, crate::compare_view::CompareComposerMode::Compare);
    s.review.as_mut().unwrap().working = true;
    s.review_job.request(Answer::Resolve(Ok(vec!["notes.txt".into()])), |answer| answer);
    answered(&s);
    poll(&mut s, 0.0, &mut Tx::default());
    let r = s.review.as_ref().unwrap();
    assert_eq!(r.note, None);
    assert_eq!(r.problem.as_deref(), Some("Codec could not be asked just now, so nothing was sent. Ask again to resolve notes.txt."));
}

/// What the panel says about the branch is the person's only sign of what landing would carry: how many finished turns
/// are saved on it, and which files are not saved on it yet.
#[test]
fn the_review_says_how_many_turns_are_saved_and_names_the_files_not_saved_yet() {
    let said = |rt: &Runtime<State>| rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
    let (_dir, s) = fixture(false, None);
    let words = said(&rendered(s));
    assert!(words.contains("1 turn saved on locust/codec since it left main. Nothing here is in your branch until you land it."),
        "one saved turn is counted on its branch: {words}");
    assert!(!words.contains("Nothing new on"), "a branch with a saved turn is not called empty: {words}");
    assert!(!words.contains("Not saved on the branch yet"), "nothing is said to be unsaved when every file is saved: {words}");

    let (_dir, mut s) = fixture(false, None);
    let review = s.review.as_mut().unwrap().review.as_mut().unwrap();
    review.turns.clear();
    review.uncommitted = vec!["draft.md".into(), "notes.txt".into()];
    let words = said(&rendered(s));
    assert!(words.contains("Nothing new on locust/codec. Each turn Codec finishes is saved there as it ends."),
        "a branch with no saved turn says so: {words}");
    assert!(words.contains("Not saved on the branch yet (2): draft.md, notes.txt."),
        "files edited but not saved on the branch are named: {words}");
}

/// Under the list of turns the panel says why it shows no whole change (too large to read at once) or why that change
/// shows no text (only file modes or binary files), and says neither over a change it can show. Asked to resolve a
/// conflict while a turn of the teammate is still being sent, it sends nothing and says so.
#[test]
fn the_review_says_when_the_change_is_too_large_or_only_modes_and_never_asks_over_a_turn_being_sent() {
    const TOO_LARGE: &str = "The whole change is too large to show at once. Pick a turn to see it turn by turn.";
    const ONLY_MODES: &str = "No difference in text: the change is only to file modes or binary files.";
    let said = |rt: &Runtime<State>| rt.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
    let with_diff = |diff: Option<&str>| {
        let (dir, mut s) = fixture(false, None);
        s.review.as_mut().unwrap().review.as_mut().unwrap().diff = diff.map(Into::into);
        (dir, said(&rendered(s)))
    };

    // The fixture's whole change has no text in it.
    let (_dir, words) = with_diff(Some(""));
    assert!(words.contains(ONLY_MODES), "a change of modes or binary files says why it shows no text: {words}");
    assert!(!words.contains(TOO_LARGE), "a change that was read is not called too large: {words}");

    let (_dir, words) = with_diff(Some("diff --git a/notes.txt b/notes.txt\n--- a/notes.txt\n+++ b/notes.txt\n@@ -1 +1 @@\n-old\n+new\n"));
    assert!(!words.contains(ONLY_MODES), "a change with text is not called modes only: {words}");
    assert!(!words.contains(TOO_LARGE), "a change that was read is not called too large: {words}");

    let (_dir, words) = with_diff(None);
    assert!(words.contains(TOO_LARGE), "a change too large to read whole says to pick a turn: {words}");
    assert!(!words.contains(ONLY_MODES), "a change not read is not called modes only: {words}");

    let (_dir, mut s) = fixture(false, Some(LandBlock::Merging));
    s.demo = true;
    s.flight = Some(Flight {
        teammate_id: "tm_codec".into(), conversation_id: Some("m_running".into()),
        header: None, after_tip: None, message: None,
    });
    s.draft.replace_text("My half-written words");
    s.review.as_mut().unwrap().working = true;
    s.review_job.request(Answer::Resolve(Ok(vec!["notes.txt".into()])), |answer| answer);
    answered(&s);
    poll(&mut s, 0.0, &mut Tx::default());
    let r = s.review.as_ref().unwrap();
    assert_eq!(r.note, None, "nothing is said to have been asked while a turn is being sent");
    assert_eq!(r.problem.as_deref(), Some("Codec could not be asked just now, so nothing was sent. Ask again to resolve notes.txt."));
    assert_eq!(s.draft.text, "My half-written words");
}
