//! DiffView.tsx's unified review, measured in the real Changes panel. Shell rules are unchanged from 3f8b2e0b2.
use super::*;
use rune::{ElementInfo, Env, Runtime};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const DIFF: &str = "--- a/src/app.ts
+++ b/src/app.ts
@@ -10,3 +10,3 @@ main()
 first
-before
+after
 last
";

fn rule(selector: &str) -> &'static str {
    CSS.split_once(&format!("\n{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

pub(super) fn draw(diff: &str, dark: bool, width: f32, notes: bool) -> Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Changes);
    s.changes.diff = Some(Ok(changes::Folder { files: changes::parse(diff), ..Default::default() }));
    if notes {
        s.teammates.push(Teammate {
            id: "tm1".into(), name: "Wren".into(), role: "Builder".into(), runtime: Some("codex".into()),
            model: None, account: None, busy: false, runs_in: "folder".into(), folder: None,
        });
        s.conversations.insert("tm1".into(), Conversation {
            conversation_id: Some("conv-1".into()), turns: vec![("You".into(), "hello".into())],
        });
    }
    let build: fn(&State, &mut Cx<State>) -> El = if dark {
        |s, _| crate::changes_panel::view(s, &Palette::new(true))
    } else {
        |s, _| crate::changes_panel::view(s, &Palette::new(false))
    };
    let mut rt = Runtime::new(s, build,
        (width, 720.0), Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn keyed<'a>(els: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    els.iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() <= 1.0, "{a} vs {b}");
}

// No Electron test pins the complete surface or hunk band; shell.css:2480-2498 does.
#[test]
fn changes_diff_uses_a_ruled_mono_surface_and_a_separate_range_and_heading() {
    let surface_rule = CSS.rsplit_once("\n.lc-diff {").unwrap().1.split_once('}').unwrap().0;
    assert!(surface_rule.contains("line-height: 1.85"));
    assert!(rule(".lc-diff__hunk").contains("gap: var(--lc-space-5)"));
    for dark in [true, false] {
        let rt = draw(DIFF, dark, 820.0, false);
        let els = rt.elements();
        let area = keyed(&els, "diff-view");
        let band = keyed(&els, "diff-hunk-0");
        let d = if dark { "#16191a" } else { "#f7f7f4" };
        let h = if dark { "#1a1e20" } else { "#eef0ef" };
        assert_eq!(area.fill, color(d));
        assert_eq!(band.fill, color(h));
        assert_eq!(area.role, "region");
        assert_eq!(area.label.as_deref(), Some("Changes to src/app.ts")); // Electron DiffView.tsx:53.
        close(band.rect[1] - area.rect[1], 1.0);
        let range = els.iter().find(|e| e.text.as_deref() == Some("@@ -10,3 +10,3 @@")).unwrap();
        let heading = els.iter().find(|e| e.text.as_deref() == Some("main()")).unwrap();
        close(heading.rect[0] - range.rect[0] - range.rect[2], 12.0);
        close(range.rect[3], 11.5 * 1.85);
    }
}

// case: wraps rather than scrolling on its own
#[test]
fn changes_diff_wraps_a_long_line_without_a_scrollbar_of_its_own() {
    assert!(rule(".lc-diff__code").contains("overflow-wrap: anywhere"));
    let long = "a".repeat(420);
    let rt = draw(&format!("--- /dev/null\n+++ b/x.unknown\n@@ -0,0 +1 @@\n+{long}\n"), true, 430.0, false);
    let els = rt.elements();
    let code = keyed(&els, "diff-code");
    let text = els.iter().find(|e| e.text.as_deref() == Some(long.as_str())).unwrap();
    assert!(text.rect[3] > 3.0 * 11.5 * 1.85, "{:?}", text.rect);
    assert!(text.rect[0] + text.rect[2] <= code.rect[0] + code.rect[2] + 1.0);
}

// case: in a column that may be narrower than its longest word
#[test]
fn changes_diff_keeps_the_44_44_and_18_point_gutter_in_a_narrow_panel() {
    assert!(rule(".lc-diff__row").contains("44px 44px 18px minmax(0, 1fr)"));
    let rt = draw(DIFF, true, 360.0, false);
    let els = rt.elements();
    let first = keyed(&els, "diff-old");
    let second = keyed(&els, "diff-new");
    let sign = keyed(&els, "diff-sign");
    let code = keyed(&els, "diff-code");
    close(first.rect[2], 44.0);
    close(second.rect[2], 44.0);
    close(sign.rect[2], 18.0);
    close(code.rect[0] - first.rect[0], 106.0);
}

// No Electron test pins the appearance on hover or in the foot; shell.css:2658-2729.
#[test]
fn changes_diff_folds_show_an_ellipsis_and_the_foot_centers_its_statement() {
    let mut diff = DIFF.replace("-10,3 +10,3", "-10,13 +10,13");
    for i in 0..10 {
        diff.push_str(&format!(" folded {i}\n"));
    }
    let rt = draw(&diff, true, 820.0, false);
    let els = rt.elements();
    let fold = els.iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("diff-fold-"))).unwrap();
    let area = keyed(&els, "diff-view");
    let foot = keyed(&els, "diff-foot");
    let words = els.iter().find(|e| e.text.as_deref() == Some("The whole change is shown")).unwrap();
    assert!(els.iter().any(|e| e.text.as_deref() == Some("⋯")));
    assert!(fold.label.as_deref().unwrap().ends_with(" unchanged lines"));
    close(fold.rect[2], area.rect[2]);
    close(words.rect[0] + words.rect[2] / 2.0, foot.rect[0] + foot.rect[2] / 2.0);
    let copy = keyed(&els, "diff-copy-slot");
    close(foot.rect[0] + foot.rect[2] - copy.rect[0] - copy.rect[2], 6.0);
}

const ADD: &str = "diff-note-add-src/app.ts:add::11";
fn press(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.frame(0.18);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.18);
}

// case: offers a note on every line where one can be sent, and nowhere else
#[test]
fn changes_diff_only_draws_note_buttons_when_the_conversation_can_send_them() {
    let with = draw(DIFF, true, 820.0, true);
    let without = draw(DIFF, true, 820.0, false);
    let is_button = |e: &ElementInfo| e.key.as_deref().is_some_and(|k| k.starts_with("diff-note-add-"));
    let els = with.elements();
    assert_eq!(els.iter().filter(|e| is_button(e)).count(), 4);
    assert_eq!(keyed(&els, ADD).label.as_deref(), Some("Add a note on src/app.ts, line 11"));
    assert!(!without.elements().iter().any(is_button));
}

// case: shows a note under its line, and marks the line
#[test]
fn changes_diff_marks_the_line_in_lime_and_removes_only_the_note_pressed() {
    let mut rt = draw(DIFF, true, 820.0, true);
    let before = rt.elements();
    let index = before.iter().position(|e| e.key.as_deref() == Some(ADD)).unwrap();
    let button = &before[index];
    let art = before.iter().find(|e| e.parent == Some(index) && e.fill == color("#f2efe9")).unwrap();
    assert_eq!((art.rect[2], art.rect[3], art.radius, art.opacity), (17.0, 17.0, 4.0, 0.0));
    let (x, y) = rt.find(ADD).unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.18);
    rt.frame(0.18);
    let hovered = rt.elements();
    let index = hovered.iter().position(|e| e.key.as_deref() == Some(ADD)).unwrap();
    assert!(hovered.iter().any(|e| e.parent == Some(index) && e.fill == art.fill && e.opacity > 0.95));
    close(button.rect[0] - keyed(&before, "diff-old").rect[0], 4.0);
    press(&mut rt, ADD);
    rt.paste("Read it from PORT.");
    rt.frame(0.016);
    press(&mut rt, "diff-note-save");
    let els = rt.elements();
    let line = keyed(&els, "has-note-src/app.ts:add::11");
    let note = keyed(&els, "diff-note-src/app.ts:add::11");
    assert_eq!(line.border, color("#f2efe9"));
    assert_eq!(note.border, color("#f2efe9"));
    close(note.rect[0] - line.rect[0], 106.0);
    assert!(els.iter().any(|e| e.text.as_deref() == Some("Read it from PORT.")));
    press(&mut rt, "diff-note-remove-src/app.ts:add::11");
    assert!(rt.state.diff_notes.waiting.is_empty());
    assert!(rt.find("has-note-src/app.ts:add::11").is_none());
}

// The matching Electron case is already named in change_copied_tests.rs; this additionally checks the footer geometry.
#[test]
fn changes_diff_offers_to_copy_the_new_code_by_path_at_the_foot() {
    let rt = draw(DIFF, true, 820.0, false);
    let els = rt.elements();
    let slot = els.iter().position(|e| e.key.as_deref() == Some("diff-copy-slot")).unwrap();
    let copy = els.iter().find(|e| e.label.as_deref() == Some("Copy the new code in src/app.ts")).unwrap();
    assert_eq!(copy.parent, Some(slot));
    assert_eq!(copy.role, "button");
    assert!(copy.focusable);
    close(copy.rect[2], 26.0);
    close(copy.rect[3], 26.0);
}

// The old frame's Remove cannot delete another conversation's note, even on the same file and line.
#[test]
fn changes_diff_a_stale_remove_press_leaves_the_other_conversations_note() {
    let mut rt = draw(DIFF, true, 820.0, true);
    let file = changes::parse(DIFF).remove(0);
    let line = file.hunks[0].rows.iter().find(|row| row.kind == '+').unwrap();
    let note = locust_core::diff_notes::diff_note_for(&file.path, line, "Read it from PORT.");
    rt.update(|s, _| s.diff_notes.waiting = vec![note.clone()]);
    rt.frame(0.016);
    let (x, y) = rt.find("diff-note-remove-src/app.ts:add::11").unwrap();
    let conversation = rt.state.conversations.get_mut("tm1").unwrap();
    conversation.conversation_id = Some("another-conversation".into());
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    // Rune drains the queued press against the old hit targets before it builds.
    rt.frame(0.0);
    assert_eq!(rt.state.diff_notes.waiting, [note]);
}

// case: shows in the diff once its grammar has coloured it
#[test]
fn changes_diff_syntax_colors_known_code_and_leaves_an_unknown_file_plain() {
    assert!(rule(".lc-diff").contains("--shiki-token-keyword: var(--lc-violet-text)"));
    let patch = "--- a/a.ts\n+++ b/a.ts\n@@ -1 +1 @@\n-const x = 1\n+const x = 2\n";
    let colored = draw(patch, true, 820.0, false).elements();
    let word = colored.iter().find(|e| e.text.as_deref() == Some("const")).unwrap();
    assert_eq!(word.text_color, Some(color("#c9b8f3")));
    assert!(colored.iter().any(|e| e.text.as_deref() == Some("2") && e.fill == color("#1f4029")));
    let plain = draw(&patch.replace(".ts", ".unknown"), true, 820.0, false).elements();
    assert!(plain.iter().filter(|e| e.text.as_deref().is_some_and(|t| t.contains("const")))
        .all(|e| e.text_color == Some(color("#e7e3dc"))));
}
