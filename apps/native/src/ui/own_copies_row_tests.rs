//! WorktreeRow.tsx at 3f8b2e0b2, drawn: each own copy in Settings as `.lc-worktreerow` and its parts (shell.css:3981-4027,
//! 11272-11288 and 12549-12552 at that commit, written beside each value: the repository's copy has moved), laid out
//! and read back. Electron's removal cases are in own_copies_live_tests.rs; these measure what the row's rules decide.
use super::*;
use rune::{Env, Runtime};

fn copies(list: &[(&str, &str, &str)], answers: Vec<(&str, Answer)>, live: Vec<String>) -> OwnCopies {
    OwnCopies {
        folder: "/nowhere".into(),
        reason: None,
        list: list.iter().map(|(id, branch, path)| WorktreeInfo { teammate_id: (*id).into(), branch: (*branch).into(), path: (*path).into() }).collect(),
        answers: answers.into_iter().map(|(id, a)| (id.to_owned(), a)).collect(),
        live_fixture: Some(std::sync::Arc::new(std::sync::Mutex::new(live))),
        fresh_fixture: None,
    }
}

thread_local! {
    static DARK: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

fn drawn(s: &State, _: &mut rune::Cx<State>) -> El {
    section(s, &Palette::new(DARK.with(|d| d.get())))
}

fn drawn_with(dark: bool, c: OwnCopies, prep: impl FnOnce(&mut State)) -> Runtime<State> {
    let mut s = State::default();
    s.settings_panel.own_copies = Some(c);
    prep(&mut s);
    DARK.with(|d| d.set(dark));
    // Hosted as Settings hosts it: in a column, at its own height (a row that wraps stretches its lines into any
    // height it is given, in CSS and in Rune alike).
    let mut rt = Runtime::new(s, |s, cx| col().child(drawn(s, cx)), (720.0, 600.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn one(answers: Vec<(&str, Answer)>) -> Runtime<State> {
    drawn_with(true, copies(&[("tm_codec", "locust/codec-abc", "/work/.locust/worktrees/tm_codec")], answers, vec![]), |_| {})
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn said(rt: &Runtime<State>, words: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words:?}"))
}

fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() < 2e-3 && (a.g - b.g).abs() < 2e-3 && (a.b - b.b).abs() < 2e-3 && (a.a - b.a).abs() < 2e-3
}

/// A token written as `rgba(r, g, b, a)` in tokens.css, as Rune holds it.
fn rgba(r: f32, g: f32, b: f32, a: f32) -> Color {
    let d = rune::color::srgb_decode;
    Color { r: d(r / 255.0), g: d(g / 255.0), b: d(b / 255.0), a }
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn changes() -> Answer {
    let c = vec!["src/a.rs".to_owned()];
    Answer { message: locust_core::worktrees::has_changes_message(&c), changes: Some(c) }
}

/// `.lc-settingcard .lc-worktreerow { border: 0; background: var(--lc-bg-control) }` (shell.css:12549-12552) on
/// `.lc-worktreerow { padding: var(--lc-space-2) var(--lc-space-3); border-radius: var(--lc-radius-card) }`
/// (shell.css:3989-3998): a card with no edge on the control fill (tokens.css:231 `#1d2122`, :829 `#f2f1ed`), radius 10
/// (:585), 4 above and below and 6 either side (:574-575).
#[test]
fn each_copy_is_a_card_on_the_control_fill_with_no_edge_radius_ten_and_four_by_six_inside() {
    for (dark, fill) in [(true, "#1d2122"), (false, "#f2f1ed")] {
        let rt = drawn_with(dark, copies(&[("tm_codec", "locust/codec-abc", "/w/tm_codec")], vec![], vec![]), |_| {});
        let card = info(&rt, "own-copy-card-tm_codec");
        assert!(same(card.fill, color(fill)), "dark {dark}: {:?}", card.fill);
        assert!(card.border_width < 1e-3, "no edge: {}", card.border_width);
        assert!((card.radius - 10.0).abs() < 1e-3, "radius {}", card.radius);
        let line = info(&rt, "own-copy-tm_codec").rect;
        assert!((line[0] - card.rect[0] - 6.0).abs() < 0.5, "6 in from the left");
        assert!((card.rect[0] + card.rect[2] - (line[0] + line[2]) - 6.0).abs() < 0.5, "6 in from the right");
        assert!((line[1] - card.rect[1] - 4.0).abs() < 0.5, "4 from the top");
        assert!((card.rect[1] + card.rect[3] - (line[1] + line[3]) - 4.0).abs() < 0.5, "4 from the bottom");
    }
}

/// `.lc-worktreelist { gap: var(--lc-space-1); margin-top: var(--lc-space-2) }` (shell.css:3981-3987; tokens.css:573-574):
/// Two between cards. The list takes a line of its own (`flex-basis: 100%`) 12 under the words (`.lc-policyrow` gap
/// `--lc-space-5`, shell.css:12333–12336; tokens.css:577), and its own four-point margin under that.
#[test]
fn the_cards_are_two_apart_and_the_list_four_under_the_words_above() {
    let rt = drawn_with(true, copies(&[("tm_a", "locust/a", "/w/a"), ("tm_b", "locust/b", "/w/b")], vec![], vec![]), |_| {});
    let (a, b) = (info(&rt, "own-copy-card-tm_a").rect, info(&rt, "own-copy-card-tm_b").rect);
    assert!((b[1] - (a[1] + a[3]) - 2.0).abs() < 0.5, "2 apart: {a:?} {b:?}");
    let list = info(&rt, "own-copy-list").rect;
    let above = said(&rt, "Removing one keeps its branch, with what was committed on it; uncommitted changes are named before anything is deleted.").rect;
    // `.lc-policyrow--stack` wraps (shell.css:3977–3979): the row gap (12) and the list's margin (4) stand between them.
    assert!((list[1] - (above[1] + above[3]) - (12.0 + 4.0)).abs() < 0.5, "4 more under the words: {above:?} {list:?}");
}

/// `.lc-worktreerow { grid-template-columns: minmax(0, 1fr) minmax(0, 1.4fr) auto; gap: var(--lc-space-3) }`
/// (shell.css:3989-3994; tokens.css:575): the name and the branch share what Remove leaves, 1 to 1.4, 6 apart.
#[test]
fn the_name_and_the_branch_share_the_row_one_to_one_point_four_six_apart() {
    let rt = one(vec![]);
    let who = info(&rt, "own-copy-who-tm_codec").rect;
    let branch = info(&rt, "own-copy-branch-tm_codec").rect;
    let remove = info(&rt, "own-copy-remove-tm_codec").rect;
    assert!((branch[2] / who[2] - 1.4).abs() < 0.02, "1 : 1.4, got {} : {}", who[2], branch[2]);
    assert!((branch[0] - (who[0] + who[2]) - 6.0).abs() < 0.5, "6 between the name and the branch");
    assert!((remove[0] - (branch[0] + branch[2]) - 6.0).abs() < 0.5, "6 between the branch and Remove");
}

/// The name inherits the body's 13.5 in primary (shell.css:24-30,4000-4002; tokens.css:500, :255 `#f2efe9`); the branch
/// is `.lc-mono` (shell.css:54-56) at 11, muted (shell.css:4004-4010; tokens.css:260 `#8b9190`), on one line cut with an
/// ellipsis, its folder on hover (WorktreeRow.tsx:51 `title={tree.path}`).
#[test]
fn the_name_is_the_bodys_thirteen_and_a_half_and_the_branch_eleven_mono_muted_on_one_line_with_its_folder_on_hover() {
    let long = "locust/a-very-long-branch-name-that-cannot-possibly-fit-in-its-share-of-the-row-at-all-not-even-close";
    let rt = drawn_with(true, copies(&[("tm_codec", long, "/w/tm_codec")], vec![], vec![]), |_| {});
    let who = said(&rt, "tm_codec");
    assert!(same(who.text_color.unwrap(), color("#f2efe9")));
    assert_eq!(type_::BODY_INHERITED.size, 13.5);
    let branch = said(&rt, long);
    assert!(same(branch.text_color.unwrap(), color("#8b9190")));
    assert_eq!((type_::WORKTREE_BRANCH.size, type_::WORKTREE_BRANCH.weight), (11.0, 400.0));
    let share = info(&rt, "own-copy-branch-tm_codec");
    assert!(branch.visible[2] <= share.rect[2] + 0.5, "cut to its share: {:?} in {:?}", branch.visible, share.rect);
    assert!(branch.rect[3] < 11.0 * 2.0, "one line: {}", branch.rect[3]);
    assert_eq!(share.help.as_deref(), Some("/w/tm_codec"));
}

/// `.lc-ghostbutton` (shell.css:11272-11288): 32 high, 15 either side of the words, radius 7, a 1-point strong edge
/// (tokens.css:238 `rgba(255, 255, 255, 0.11)`), secondary words (`#c7c3bc`) at `--lc-text-control` 14 (:544); under the
/// pointer the strong hover surface (:739 `rgba(255, 255, 255, 0.07)`) and the hover edge (:740 `rgba(255, 255, 255,
/// 0.2)`).
#[test]
fn remove_is_a_thirty_two_high_ghost_button_with_a_strong_edge_that_lights_under_the_pointer() {
    let mut rt = one(vec![]);
    let b = info(&rt, "own-copy-remove-tm_codec");
    assert!((b.rect[3] - 32.0).abs() < 0.01, "32 high: {:?}", b.rect);
    assert!((b.radius - 7.0).abs() < 1e-3);
    assert!((b.border_width - 1.0).abs() < 1e-3);
    assert!(same(b.border, rgba(255.0, 255.0, 255.0, 0.11)), "{:?}", b.border);
    // The words, the 15 of padding either side and, the box being `border-box` (shell.css:11-14), the edge.
    let control = crate::look::controls::Look::new(true).ty.control;
    assert_eq!(control.size, 14.0, "tokens.css:544 --lc-text-control");
    let words = rune::text::measure("Remove", &[], control, None).0;
    assert!((b.rect[2] - (words + 2.0 * (15.0 + 1.0))).abs() < 0.5, "{} against the words' {words} and 16 either side", b.rect[2]);
    assert!(same(b.text_color.unwrap(), color("#c7c3bc")));
    rt.pointer_move(b.rect[0] + 10.0, b.rect[1] + 10.0);
    settle(&mut rt);
    let want = rgba(255.0, 255.0, 255.0, 0.07).premul(1.0);
    let lit = rt.instances.iter().find(|i| (0..4).all(|k| (i.rect[k] - b.rect[k]).abs() < 0.75) && i.fill[3] > 0.0).expect("lit");
    assert!((0..4).all(|k| (lit.fill[k] - want[k]).abs() < 3e-3), "{:?}", lit.fill);
    let edge = rgba(255.0, 255.0, 255.0, 0.2).premul(1.0);
    assert!((0..4).all(|k| (lit.border[k] - edge[k]).abs() < 3e-3), "the hover edge: {:?}", lit.border);
}

/// WorktreeRow.tsx:53-58: while a run is live the button says "In use", is disabled for a reader, says why on hover, and
/// a press does nothing.
#[test]
fn in_use_is_disabled_and_says_why() {
    let mut rt = drawn_with(true, copies(&[("tm_codec", "locust/codec-abc", "/w/tm_codec")], vec![], vec!["m_codec".into()]), |s| {
        let root = std::env::temp_dir().join(format!("locust-own-copy-row-{}", native::uuid_v4().unwrap()));
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        store
            .save_json("teammates.json", &serde_json::json!({"schemaVersion": 1, "teammates": [], "missionOwners": {"m_codec": "tm_codec"}, "settings": {}}))
            .unwrap();
        s.mission_owners = locust_core::people::roster_owners(&store, &locust_core::people::team(&store).unwrap());
        s.data = Some(store);
    });
    rt.frame(0.016);
    let b = info(&rt, "own-copy-remove-tm_codec");
    assert_eq!(b.label.as_deref(), Some("In use"));
    assert_eq!(b.help.as_deref(), Some("A run is live in this worktree"));
    let tree = rt.accessibility_json();
    let text = tree.to_string();
    assert!(text.contains("\"disabled\""), "a reader hears it disabled");
    rt.pointer_move(b.rect[0] + 10.0, b.rect[1] + 10.0);
    rt.pointer_down(b.rect[0] + 10.0, b.rect[1] + 10.0);
    rt.pointer_up(b.rect[0] + 10.0, b.rect[1] + 10.0);
    rt.frame(0.016);
    assert!(rt.state.settings_panel.own_copies.as_ref().unwrap().answers.is_empty(), "nothing was asked");
}

/// `.lc-worktreerow__confirm { display: flex; gap: var(--lc-space-2) }` (shell.css:4013-4016) and WorktreeRow.tsx:63
/// `role="group" aria-label={`Remove ${who}'s copy`}`: the two answers 4 apart, in a group named for whose copy;
/// Delete in red (shell.css:4025-4027; tokens.css:310 `#ee9188`).
#[test]
fn the_two_answers_are_four_apart_in_a_group_named_for_whose_copy_and_delete_is_red() {
    let rt = one(vec![("tm_codec", changes())]);
    let group = info(&rt, "own-copy-confirm-tm_codec");
    assert_eq!((group.role, group.label.as_deref()), ("group", Some("Remove tm_codec's copy")));
    let (keep, delete) = (info(&rt, "own-copy-keep-tm_codec").rect, info(&rt, "own-copy-delete-tm_codec").rect);
    assert!((delete[0] - (keep[0] + keep[2]) - 4.0).abs() < 0.5, "4 apart: {keep:?} {delete:?}");
    assert!(same(said(&rt, "Delete the changes and remove").text_color.unwrap(), color("#ee9188")));
    assert!(same(said(&rt, "Keep it").text_color.unwrap(), color("#c7c3bc")));
}

/// `.lc-worktreerow__note { grid-column: 1 / -1; color: var(--lc-text-secondary); font-size: var(--lc-text-description) }`
/// (shell.css:4018-4023; tokens.css:259 `#c7c3bc`, :545 13) and WorktreeRow.tsx:73: the note is inside the card, across
/// it, 6 under the line; a status beside the confirmation, an alert for anything else.
#[test]
fn the_note_is_inside_the_card_across_it_secondary_at_thirteen_status_or_alert() {
    for (answer, role) in [(changes(), "status"), (Answer { message: "git said no.".into(), changes: None }, "alert")] {
        let rt = one(vec![("tm_codec", answer)]);
        let card = info(&rt, "own-copy-card-tm_codec").rect;
        let line = info(&rt, "own-copy-tm_codec").rect;
        let note = info(&rt, "own-copy-note-tm_codec");
        assert_eq!(note.role, role);
        assert!(note.rect[1] + note.rect[3] <= card[1] + card[3] + 0.5, "inside the card");
        assert!((note.rect[0] - line[0]).abs() < 0.5 && (note.rect[2] - line[2]).abs() < 0.5, "across the card");
        assert!((note.rect[1] - (line[1] + line[3]) - 6.0).abs() < 0.5, "6 under the line");
        assert!(same(note.text_color.unwrap(), color("#c7c3bc")));
        assert_eq!(type_::BODY.size, 13.0);
    }
}

/// index.ts:9745-9750: only the refusal that says the copy has changes (`WorktreeHasChangesError`) becomes the question
/// about them; any other failure is shown as itself (index.ts:9749), even on a copy that has changes. Driven on a real
/// copy with a change, locked so that git itself refuses the removal the person agreed to.
#[test]
fn another_failure_on_a_copy_with_changes_is_shown_as_itself() {
    let root = std::env::temp_dir().join(format!("locust-own-copy-row-{}", native::uuid_v4().unwrap()));
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let git = |dir: &std::path::Path, args: &[&str]| {
        let out = std::process::Command::new("git").args(args).current_dir(dir).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    git(&work, &["init", "-q", "-b", "main"]);
    std::fs::write(work.join("README.md"), "project\n").unwrap();
    git(&work, &["add", "README.md"]);
    git(&work, &["-c", "user.name=Fixture", "-c", "user.email=fixture@example.test", "-c", "commit.gpgsign=false", "commit", "-qm", "first"]);
    let manager = Manager::new(&work);
    let tree = manager.ensure("tm_codec", "Codec", None).unwrap();
    std::fs::write(tree.join("draft.txt"), "unsaved\n").unwrap();
    git(&work, &["worktree", "lock", &tree.to_string_lossy()]);
    let changes = manager.uncommitted("tm_codec").unwrap();
    assert_eq!(changes, vec!["draft.txt".to_owned()]);
    let mut s = State::default();
    s.home.folder_path = Some(work.to_string_lossy().into());
    reload(&mut s, Some(work.to_string_lossy().into()));
    wait_for_list_test(&mut s);
    s.settings_panel.own_copies.as_mut().unwrap().live_fixture = Some(std::sync::Arc::new(std::sync::Mutex::new(vec![])));
    remove(&mut s, "tm_codec", Some(changes));
    wait_for_remove_test(&mut s);
    let answer = s.settings_panel.own_copies.as_ref().unwrap().answers.get("tm_codec").cloned().expect("an answer");
    assert!(answer.changes.is_none(), "not the question about changes: {answer:?}");
    assert_ne!(answer.message, locust_core::worktrees::has_changes_message(&["draft.txt".to_owned()]));
    assert!(tree.join("draft.txt").exists(), "nothing was deleted");
    DARK.with(|d| d.set(true));
    let mut rt = Runtime::new(s, drawn, (720.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("own-copy-confirm-tm_codec")), "no Keep it / Delete");
    let note = info(&rt, "own-copy-note-tm_codec");
    assert_eq!((note.role, note.text.as_deref()), ("alert", Some(answer.message.as_str())));
    let _ = std::process::Command::new("git").args(["worktree", "unlock", &tree.to_string_lossy()]).current_dir(&work).output();
    let _ = std::fs::remove_dir_all(&root);
}

// Electron does not name a policy-tag case: measure Screens.tsx:2192–2199, shell.css:25744–25749,
// :25795–25807 and :26156–26189 in the same row that draws the actual receipt and worktrees.
#[test]
fn the_own_copies_receipt_uses_the_settings_dot_note_and_row_spacing() {
    let note = "None yet. Turn Own copy on in a teammate's card and its next run makes one.";
    for (dark, muted, secondary) in [
        (true, "#8b9190", "#c7c3bc"), (false, "#5f6563", "#3a3e3d"),
    ] {
        for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
            let mut s = State::default();
            s.settings_panel.own_copies = Some(copies(&[], vec![], vec![]));
            DARK.with(|d| d.set(dark));
            let _families = rune::text::with_families("Figtree", "Geist Mono");
            let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
            fonts.set_font_smoothing(smoothing);
            let mut rt = Runtime::with_text(s, |s, cx| {
                col().child(drawn(s, cx)).child(row().child(text("Own copies").key("electron-sentence-case")
                    .font(rune::TextStyle { size: 12.0, weight: 500.0, line_height: 18.6, ..type_::LABEL })))
            }, (720.0, 560.0), Env::new(dark, 1.0), fonts);
            rt.frame(0.0);
            let near = |actual: f32, want: f32| assert!((actual - want).abs() < 0.2, "{actual} != {want}");
            let section = info(&rt, "own-copies");
            let tag = info(&rt, "own-copies-tag");
            let word = info(&rt, "own-copies-tag-words");
            let dot = info(&rt, "own-copies-tag-dot");
            let receipt = info(&rt, "own-copies-receipt");
            assert_eq!(word.label.as_deref(), Some("OWN COPIES"));
            // Rune exposes authored text, as the browser does. The measured glyphs use CSS casing.
            assert_eq!(word.text.as_deref(), Some("OWN COPIES"));
            near(word.rect[2], info(&rt, "electron-sentence-case").rect[2]);
            assert_eq!(receipt.text.as_deref(), Some(note));
            assert!(same(word.text_color.unwrap(), color(muted)));
            assert!(same(dot.fill, color(muted)));
            assert!(same(receipt.text_color.unwrap(), color(secondary)));
            assert_eq!(tag.border_width, 0.0);
            assert_eq!(tag.fill.a, 0.0);
            near(dot.rect[2], 6.0);
            near(dot.rect[3], 6.0);
            near(dot.radius, 3.0);
            near(word.rect[0] - tag.rect[0], 12.0);
            near(dot.rect[1] + dot.rect[3] / 2.0 - tag.rect[1], tag.rect[3] * 0.55);
            near(tag.rect[1] - section.rect[1], 11.0);
            near(tag.rect[0], section.rect[0]);
            // A short note sits beside the tag, 12 after it and level with its top (`.lc-policyrow`: flex, gap
            // `--lc-space-5`, `align-items: flex-start`, shell.css:12333–12336), as Electron draws it (6 Dec sheet).
            near(receipt.rect[0] - tag.rect[0] - tag.rect[2], 12.0);
            near(receipt.rect[1], tag.rect[1]);
            near(section.rect[1] + section.rect[3] - tag.rect[1] - tag.rect[3].max(receipt.rect[3]), 11.0);
            near(word.rect[3], 18.6);
            let receipt_lines = receipt.rect[3] / (12.0 * 1.42);
            near(receipt_lines, receipt_lines.round());
        }
    }
}

#[test]
fn the_unavailable_own_copies_receipt_keeps_its_reason_in_front() {
    let mut c = copies(&[], vec![], vec![]);
    c.reason = Some("This folder is not a git repository.".into());
    let rt = drawn_with(true, c, |_| {});
    assert_eq!(info(&rt, "own-copies-receipt").text.as_deref(), Some(
        "This folder is not a git repository. A teammate with Own copy on cannot start until this is fixed."
    ));
    assert!(!rt.elements().iter().any(|e| e.key.as_deref() == Some("own-copy-list")));
}

// case: WorktreeRow.tsx:49–51 — the branch is read as the branch; the folder is title/help only.
#[test]
fn a_worktree_branch_keeps_its_branch_text_and_uses_the_folder_only_as_help() {
    let rt = one(vec![]);
    let branch = info(&rt, "own-copy-branch-tm_codec");
    assert_eq!(branch.label, None, "the branch wrapper must not override its text's accessible name");
    assert_eq!(branch.help.as_deref(), Some("/work/.locust/worktrees/tm_codec"));
    let words = said(&rt, "locust/codec-abc");
    assert!(words.path.starts_with(&format!("{}/", branch.path)), "the branch's text is in its own column");
    let spoken = rt.accessibility_json().to_string();
    assert!(spoken.contains("locust/codec-abc"), "the branch is present in the actual accessibility tree: {spoken}");
}

// index.ts:9711–9716 returns ownership with the host's reading; every frame
// of the renderer uses that state, never a metadata lookup on each draw.
#[test]
fn job216_the_worktree_owner_paint_uses_the_landed_owner_snapshot() {
    let root = std::env::temp_dir().join(format!("locust-copy-owner-{}", locust_core::invariants::unique_nanos()));
    struct Clean(std::path::PathBuf);
    impl Drop for Clean { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    let _clean = Clean(root.clone());
    let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
    store.save_json("teammates.json", &serde_json::json!({
        "schemaVersion":1, "teammates":[], "missionOwners":{"m_codec":"tm_other"}, "settings":{}
    })).unwrap();
    let rt = drawn_with(true, copies(&[("tm_codec", "locust/codec", "/w/codec")], vec![], vec!["m_codec".into()]), |s| {
        s.data = Some(store);
        // This is the owner from the last successful history answer, while
        // the replacement disk record is still awaiting its worker read.
        s.mission_owners.insert("m_codec".into(), "tm_codec".into());
    });
    let b = info(&rt, "own-copy-remove-tm_codec");
    assert_eq!(b.label.as_deref(), Some("In use"));
    assert!(!b.focusable);
}
