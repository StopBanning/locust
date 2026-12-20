//! Window tests for Row 1 (`a-document-change-reads-as-words.test.ts`): opening the Changes panel on a changed `.md`
//! file draws its passages with old words struck and new words marked by whole word, and lets the reader toggle to the
//! line diff and back.
use super::*;

const POLICY_MD_DIFF: &str = "\
diff --git a/workspace-policy.md b/workspace-policy.md
--- a/workspace-policy.md
+++ b/workspace-policy.md
@@ -1,8 +1,9 @@
 # Workspace policy
 
-Requests close at 4 pm on Friday.
+Requests close at 3 pm on Friday.
 
 | Task | Timing |
 | --- | --- |
-| Cutoff | 4 pm |
+| Cutoff | 3 pm |
+| Review | Monday |
-- Old rule nobody follows
";

fn panel_of(diff: &str) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Changes);
    s.changes = Panel {
        diff: Some(Ok(changes::Folder {
            base: "main".into(),
            branch: "feature".into(),
            showing: "all".into(),
            files: changes::parse(diff),
            ..changes::Folder::default()
        })),
        ..Panel::default()
    };
    let mut rt = rune::Runtime::new(
        s,
        |s, _| view(s, &Palette::new(true)),
        (1200.0, 2400.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn texts<T>(rt: &rune::Runtime<T>) -> Vec<String> {
    rt.elements().into_iter().filter_map(|e| e.text).collect()
}

#[test]
fn changes_panel_draws_markdown_file_as_struck_and_marked_words_and_toggles_to_lines() {
    let mut rt = panel_of(POLICY_MD_DIFF);
    let els = rt.elements();
    let said = texts(&rt);

    // Drawn as passages, not raw diff lines or Markdown pipes.
    assert!(said.contains(&"Changed".to_owned()), "{said:?}");
    assert!(said.contains(&"Added".to_owned()), "{said:?}");
    assert!(said.contains(&"Removed".to_owned()), "{said:?}");
    assert!(said.contains(&"Requests close at 43 pm on Friday.".to_owned()), "{said:?}");
    assert!(said.contains(&"Cutoff · 43 pm".to_owned()), "{said:?}");
    assert!(said.contains(&"Review · Monday".to_owned()), "{said:?}");
    assert!(said.contains(&"• Old rule nobody follows".to_owned()), "{said:?}");
    assert!(
        !said.iter().any(|t| t.starts_with("@@ -")),
        "Markdown file should open in word mode, not line diff: {said:?}"
    );

    // Old words carry the deletion mark fill and new words carry the addition mark fill.
    let del_bg = color("#4a2429");
    let add_bg = color("#1f4029");
    // Since dot job 175 a passage is one paragraph whose marks are painted inline (DocumentChange.tsx:19-30), so the
    // struck "4" and marked "3" are painted backgrounds inside it, not elements of their own.
    let painted = |c: rune::Color| rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_RECT
        && [c.premul(1.0), c.premul_srgb(1.0)].into_iter()
            .any(|want| i.fill.into_iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4)));
    assert!(painted(del_bg), "struck old word '4' missing: {said:?}");
    assert!(painted(add_bg), "marked new word '3' missing: {said:?}");

    // Whole-word check: Monday -> Tuesday never splits inside "day".
    let rt_day = panel_of(
        "diff --git a/plan.md b/plan.md\n--- a/plan.md\n+++ b/plan.md\n@@ -1 +1 @@\n-Ship on Monday\n+Ship on Tuesday\n",
    );
    // One paragraph since dot job 175: a split inside "day" would read "Ship on MonTuesday", so the whole words show
    // in the text, and one struck and one marked background are painted (DocumentChange.tsx:19-30).
    assert!(texts(&rt_day).contains(&"Ship on MondayTuesday".to_owned()), "Monday and Tuesday kept whole: {:?}", texts(&rt_day));
    let count = |c: rune::Color| rt_day.instances.iter().filter(|i| i.params[1] == rune::render::KIND_RECT
        && [c.premul(1.0), c.premul_srgb(1.0)].into_iter()
            .any(|want| i.fill.into_iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4))).count();
    assert_eq!((count(del_bg), count(add_bg)), (1, 1), "one struck Monday, one marked Tuesday");

    // Clicking "Show the lines that changed" switches to the line diff, and "Show it as words" switches back.
    let (x, y) = rt
        .find("changes-doc-lines-0")
        .expect("Show the lines that changed button");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    let line_said = texts(&rt);
    assert!(
        line_said.iter().any(|t| t.starts_with("@@ -")),
        "expected line diff after toggling: {line_said:?}"
    );
    let (wx, wy) = rt
        .find("changes-doc-words-0")
        .expect("Show it as words button");
    rt.pointer_down(wx, wy);
    rt.pointer_up(wx, wy);
    rt.frame(0.016);
    let back_said = texts(&rt);
    assert!(
        back_said.contains(&"Review · Monday".to_owned()),
        "expected word mode back: {back_said:?}"
    );
}
