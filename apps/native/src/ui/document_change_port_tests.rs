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
    panel_at(diff, dark, reply_size, 1200.0)
}

fn panel_at(diff: &str, dark: bool, reply_size: &str, width: f32) -> rune::Runtime<State> {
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
    let mut rt = rune::Runtime::with_text(
        s, |s, _| view(s, &Palette::new(s.appearance.unwrap_or(true))), (width, 900.0), rune::Env::new(dark, 1.0), fonts(),
    );
    rt.frame(0.0);
    rt
}

fn fonts() -> rune::text::TextSystem {
    rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES)
}

fn keyed<'a>(els: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn painted_as(instance: &rune::render::Instance, color: rune::Color) -> bool {
    [color.premul(1.0), color.premul_srgb(1.0)].into_iter()
        .any(|expected| instance.fill.into_iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-4))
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
        let rt = panel(POLICY, dark, "standard");
        let els = rt.elements();
        let label = keyed(&els, "changes-doc-label-0-0");
        // The cascade wins, not the original uppercase/mono rule.
        let rule = "\n.lc-docchange__what,";
        assert_eq!(label.text_color, Some(ink(prop(rule, "color"), dark)));
        assert_eq!(prop(rule, "font-family"), "var(--lc-font-ui)");
        assert_eq!(prop(rule, "font-weight"), "600");
        assert_eq!(prop(rule, "text-transform"), "none");
        let size = px(prop(rule, "font-size"));
        let style = rune::TextStyle { size, weight: 600.0, ..crate::look::locust_type().body.lh(size * 1.55) };
        let reference = fonts().layout_rich("Changed", &[], style, 1.0, None).full_width();
        assert!((label.rect[2] - reference).abs() <= 1.0, "{:?} vs {reference:?}", label.rect);
        let words = keyed(&els, "changes-doc-words-0-0");
        assert_eq!(words.text.as_deref(), Some("Requests close at 43 pm on Friday."));
        for selector in ["\n.lc-docchange__words del {", "\n.lc-docchange__words ins {"] {
            let radius = px(prop(selector, "border-radius"));
            let ground = ink(prop(selector, "background"), dark);
            let fg = ink(prop(selector, "color"), dark);
            let word = rt.instances.iter().find(|i| i.params[1] == rune::render::KIND_RECT && painted_as(i, ground))
                .expect("inline mark background");
            assert_eq!(word.radii, [radius; 4]);
            assert!(rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_GLYPH && painted_as(i, fg)),
                "the marked glyphs use their own ink");
        }
    }
}

#[test]
fn document_change_reads_the_actual_prose_on_its_own_tall_line_at_the_chosen_reply_size() {
    let words = "\n.lc-docchange__words {";
    let leading: f32 = prop(words, "line-height").parse().unwrap();
    let els = panel(POLICY, true, "largest").elements();
    let line = keyed(&els, "changes-doc-words-0-0");
    assert_eq!(line.text_color, Some(ink(prop(words, "color"), true)));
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

// Case: DocumentChange.tsx:19–30; shell.css:21580–21602. At a 900 point paragraph measure
// the published long-passage witness wraps to three lines; del and ins stay beside the
// prefix/suffix on its last line. CSS inline padding contributes advance without adding leading.
#[test]
fn a_long_document_change_keeps_its_marks_on_the_third_prose_line() {
    let prefix = "Our team audits each delivery so everyone can read the evidence and reproduce it in a fresh folder. ".repeat(3);
    let patch = format!("--- a/workspace-policy.md\n+++ b/workspace-policy.md\n@@ -1 +1 @@\n-{prefix}Requests close at 4 pm on Friday.\n+{prefix}Requests close at 3 pm on Friday.\n");
    let leading: f32 = prop("\n.lc-docchange__words {", "line-height").parse().unwrap();
    let size = crate::look::tokens(true).px("text-prose");
    let line_px = size * leading;
    let inner = 900.0; // Same fixture measure as the paired Electron witness.
    let inset = px(prop("\n.lc-docchange__passage {", "padding").split_whitespace().last().unwrap());
    let border = px(prop("\n.lc-docchange__passage {", "border").split_whitespace().next().unwrap());
    let outer = px(prop("\n.lc-docchange {", "padding").split_whitespace().nth(1).unwrap());
    // The mounted Changes pane also consumes the viewer's left border (shell.css:20901).
    let pane_edge = px(prop("\n.lc-viewer {", "border-left").split_whitespace().next().unwrap());
    let rt = panel_at(&patch, true, "standard", inner + (inset + border + outer) * 2.0 + pane_edge);
    let els = rt.elements();
    let words = keyed(&els, "changes-doc-words-0-0");
    assert!((words.rect[2] - inner).abs() < 0.1, "the same measure as Electron: {:?}", words.rect);
    assert!((words.rect[3] - 3.0 * line_px).abs() < 0.1, "three prose lines: {:?}", words.rect);
    assert_eq!(words.text.as_deref(), Some(format!("{prefix}Requests close at 43 pm on Friday.").as_str()));
    let paint = |rule: &str, mark: &str| {
        let fill = ink(prop(rule, "background"), true);
        let radius = px(prop(rule, "border-radius"));
        let pad = px(prop(rule, "padding").split_whitespace().last().unwrap());
        let mut marks = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_RECT && painted_as(i, fill));
        let chip = marks.next().expect("the mark is painted");
        assert!(marks.next().is_none(), "one fragment of this one-digit mark");
        assert_eq!(chip.radii, [radius; 4]);
        assert!(chip.rect[1] >= (words.rect[1] + 2.0 * line_px).floor(),
            "the mark is inline on line three: {:?}", chip.rect);
        assert!(chip.rect[0] > words.rect[0] + 20.0, "not a detached row");
        let width = fonts().layout_rich(mark, &[], crate::look::type_::prose("standard"), 1.0, None).full_width();
        assert!((chip.rect[2] - width - 2.0 * pad).abs() <= 1.0,
            "the inline mark reserves its padding: {:?}, glyph {width}", chip.rect);
        chip
    };
    let del_rule = "\n.lc-docchange__words del {";
    let del = paint(del_rule, "4");
    let ins = paint("\n.lc-docchange__words ins {", "3");
    assert!((del.rect[0] + del.rect[2] - ins.rect[0]).abs() <= 1.0, "the del and ins share one inline run");
    let del_ink = ink(prop(del_rule, "color"), true);
    assert!(rt.instances.iter().any(|i| i.params[1] == rune::render::KIND_RECT && i.radii == [0.0; 4]
        && painted_as(i, del_ink) && i.rect[0] >= del.rect[0] && i.rect[0] + i.rect[2] <= del.rect[0] + del.rect[2]
        && i.rect[1] > del.rect[1] && i.rect[1] < del.rect[1] + del.rect[3]), "only the removed digit is struck");
}
