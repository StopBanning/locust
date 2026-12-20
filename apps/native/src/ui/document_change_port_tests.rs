//! The three Electron parser cases (a-document-change-reads-as-words.test.ts:30,40,47) already
//! have exact `// case:` counterparts in core/src/document_change_tests.rs. Electron has no
//! React presentation test here. These check the real Changes panel against its CSS instead.
use super::*;

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const POLICY: &str = "--- a/workspace-policy.md
+++ b/workspace-policy.md
@@ -1,4 +1,4 @@
 # Policy
-Requests close at 4 pm on Friday.
+Requests close at 3 pm on Friday.
 | Task | Timing |
-- Old rule nobody follows
+| Review | Monday |
";

fn prop(selector: &str, prop: &str) -> &'static str {
    let start = CSS.find(selector).unwrap_or_else(|| panic!("missing {selector}"));
    let body = CSS[start..].split_once('{').unwrap().1.split_once('}').unwrap().0;
    body.split(';')
        .filter_map(|line| line.trim().split_once(':'))
        .find_map(|(key, value)| (key == prop).then_some(value.trim()))
        .unwrap_or_else(|| panic!("missing {prop} in {selector}"))
}

fn px(s: &str) -> f32 {
    if let Some(token) = s.strip_prefix("var(--lc-").and_then(|s| s.strip_suffix(')')) {
        return crate::look::tokens(true).px(token);
    }
    s.strip_suffix("px").unwrap().parse().unwrap()
}

fn ink(s: &str, dark: bool) -> rune::Color {
    crate::look::tokens(dark).color(s.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap())
}

fn panel(diff: &str, dark: bool, reply_size: &str) -> rune::Runtime<State> {
    let mut s = State::default();
    s.appearance = Some(dark);
    s.settings_panel.settings.reply_size = reply_size.to_owned();
    crate::pages::show(&mut s, crate::pages::Page::Changes);
    s.changes = Panel {
        diff: Some(Ok(changes::Folder {
            showing: "all".into(),
            files: changes::parse(diff),
            ..changes::Folder::default()
        })),
        ..Panel::default()
    };
    let mut rt = rune::Runtime::new(
        s, |s, _| view(s, &Palette::new(s.appearance.unwrap_or(true))), (1200.0, 900.0), rune::Env::new(dark, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn keyed<'a>(els: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

#[test]
fn document_change_in_changes_opens_words_above_lines_and_passages_as_cards() {
    let mut rt = panel(POLICY, true, "standard");
    let els = rt.elements();
    let list = keyed(&els, "changes-doc-0");
    let first = keyed(&els, "changes-doc-passage-0-0");
    let second = keyed(&els, "changes-doc-passage-0-1");
    let label = keyed(&els, "changes-doc-label-0-0");
    let words = keyed(&els, "changes-doc-words-0-0");
    let selector = "\n.lc-docchange__passage {";
    let padding: Vec<_> = prop(selector, "padding").split_whitespace().map(px).collect();
    assert_eq!(list.role, "list");
    assert_eq!(list.label.as_deref(), Some("What changed, in the document's words"));
    assert_eq!(label.text.as_deref(), Some("Changed"));
    assert_eq!(first.fill, ink(prop(selector, "background"), true));
    assert_eq!(first.radius, px(prop(selector, "border-radius")));
    assert_eq!(first.border_width, px(prop(selector, "border").split_whitespace().next().unwrap()));
    assert_eq!(first.border, ink(prop(selector, "border").split_whitespace().last().unwrap(), true));
    assert_eq!(label.rect[0] - first.rect[0], padding[1] + first.border_width);
    assert_eq!(label.rect[1] - first.rect[1], padding[0] + first.border_width);
    assert_eq!(words.rect[1] - label.rect[1] - label.rect[3], px(prop(selector, "gap")));
    assert_eq!(second.rect[1] - first.rect[1] - first.rect[3], px(prop("\n.lc-docchange {", "gap")));

    let (x, y) = rt.find("changes-doc-lines-0").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert!(rt.find("changes-doc-passage-0-0").is_none());
    assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|word| word.starts_with("@@ -"))));
}

#[test]
fn document_change_names_passages_in_secondary_interface_ink_and_marks_the_words_in_both_themes() {
    for dark in [false, true] {
        let els = panel(POLICY, dark, "standard").elements();
        let label = keyed(&els, "changes-doc-label-0-0");
        // The cascade wins, not the original uppercase/mono rule.
        let rule = "\n.lc-docchange__what,";
        assert_eq!(label.text_color, Some(ink(prop(rule, "color"), dark)));
        assert_eq!(prop(rule, "font-family"), "var(--lc-font-ui)");
        assert_eq!(prop(rule, "font-weight"), "600");
        assert_eq!(prop(rule, "text-transform"), "none");
        let size = px(prop(rule, "font-size"));
        let reference = rune::text::measure(
            "Changed", &[], rune::TextStyle { size, weight: 600.0, ..crate::look::locust_type().body.lh(size * 1.55) }, None,
        );
        assert!((label.rect[2] - reference.0).abs() <= 1.0, "{:?} vs {reference:?}", label.rect);
        for (key, selector, value) in [
            ("changes-doc-0-del-0", "\n.lc-docchange__words del {", "4"),
            ("changes-doc-0-add-0", "\n.lc-docchange__words ins {", "3"),
        ] {
            let word = keyed(&els, key);
            assert_eq!(word.text.as_deref(), Some(value));
            assert_eq!(word.fill, ink(prop(selector, "background"), dark));
            assert_eq!(word.text_color, Some(ink(prop(selector, "color"), dark)));
            assert_eq!(word.radius, px(prop(selector, "border-radius")));
        }
    }
}

#[test]
fn document_change_reads_the_actual_prose_on_its_own_tall_line_at_the_chosen_reply_size() {
    let words = "\n.lc-docchange__words {";
    let leading: f32 = prop(words, "line-height").parse().unwrap();
    let els = panel(POLICY, true, "largest").elements();
    let line = keyed(&els, "changes-doc-0-del-0");
    let plain = els.iter().find(|e| e.text.as_deref() == Some("Requests close at ")).unwrap();
    assert_eq!(plain.text_color, Some(ink(prop(words, "color"), true)));
    assert_eq!(prop(words, "font-family"), "var(--lc-font-prose)");
    let tokens = crate::look::TOKENS_CSS.split_once("[data-replysize='largest']").unwrap().1;
    let large = px(tokens.split_once("--lc-text-prose:").unwrap().1.split_once(';').unwrap().0.trim());
    assert!((line.rect[3] - leading * large).abs() <= 1.0, "{:?}", line.rect);
}

#[test]
fn document_change_the_empty_note_keeps_the_inherited_body_size_and_its_muted_insets() {
    // case: DocumentChange.tsx:10–13, shell.css:24–31,21604–21608 —
    // Markdown that only changed its heading level has no changed words.
    const DOC: &str = include_str!("../../../desktop/src/renderer/src/components/DocumentChange.tsx");
    const LAYOUT_ONLY: &str = "--- a/workspace-policy.md\n+++ b/workspace-policy.md\n@@ -1 +1 @@\n-# Requests close by noon.\n+## Requests close by noon.\n";
    let expected = DOC.split_once("lc-docchange__none\">").unwrap().1.split_once("</p>").unwrap().0;
    let rule = "\n.lc-docchange__none {";
    let p: Vec<_> = prop(rule, "padding").split_whitespace().map(|part| if part == "0" { 0.0 } else { px(part) }).collect();
    let size = px(prop("\nbody {", "font-size"));
    let leading: f32 = crate::look::tokens(true).raw("leading-prose").parse().unwrap();
    for dark in [true, false] {
        let rt = panel(LAYOUT_ONLY, dark, "largest");
        let els = rt.elements();
        let notice = keyed(&els, "changes-doc-0");
        let file = keyed(&els, "changes-section-0");
        let tree: Vec<serde_json::Value> = serde_json::from_str(&rt.a11y_json()).unwrap();
        let text = tree.iter().find(|e| e["p"] == notice.path).unwrap();
        assert_eq!(notice.text.as_deref(), Some(expected));
        assert_eq!(text["s"].as_f64(), Some(size as f64));
        assert_eq!(notice.text_color, Some(ink(prop(rule, "color"), dark)));
        assert!((notice.rect[3] - (size * leading + p[0] + p[2])).abs() < 0.1, "body leading and bottom inset: {:?}", notice.rect);
        let ground = rune::Color::TRANSPARENT;
        assert_eq!((notice.fill, notice.border_width, notice.radius), (ground, 0.0, 0.0));
        assert!(notice.rect[0] >= file.rect[0] && notice.rect[0] + notice.rect[2] <= file.rect[0] + file.rect[2] + 0.01);
    }
}
