//! Electron's Office tests pin reading/parsing, not this React component's look. These verify the
//! actual File Viewer entry point and the DocumentView CSS, rather than inventing Electron cases.
use super::*;
use crate::office::{DocumentBlock, DocumentKind, OfficeDocument};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn prop(selector: &str, prop: &str) -> &'static str {
    // The full selector includes the opening brace, including in the grouped table rule.
    let body = CSS.split_once(selector).unwrap_or_else(|| panic!("missing {selector}")).1
        .split_once('}').unwrap().0;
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

fn css_ink(s: &str) -> rune::Color {
    crate::look::tokens(true).color(s.strip_prefix("var(--lc-").unwrap().strip_suffix(')').unwrap())
}

fn element<'a>(els: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("missing {key}"))
}

fn words<'a>(els: &'a [rune::ElementInfo], words: &str) -> &'a rune::ElementInfo {
    els.iter().find(|e| !e.exiting && e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("missing {words}"))
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() <= 1.0, "{a} vs {b}");
}

#[test]
fn document_view_opens_a_deck_with_its_slide_number_and_title_on_the_same_ruled_row() {
    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let dir = Temp(std::env::temp_dir().join(format!("locust-document-view-{}", locust_core::invariants::unique_nanos())));
    std::fs::create_dir_all(&dir.0).unwrap();
    std::fs::write(dir.0.join("deck.pptx"), include_bytes!("../../../desktop/test/documents/deck-python-pptx.pptx")).unwrap();
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    s.teammates[s.selected].folder = Some(dir.0.to_string_lossy().into_owned());
    open_file(&mut s, FileTarget { path: "deck.pptx".into(), start: 0, end: 0 });
    crate::reply_actions::wait_for_file_open_test(&mut s);
    let mut rt = rune::Runtime::new(
        s, |s, _| viewer_on(s, &Palette::new(true), "darwin", &[]).unwrap(),
        (1200.0, 900.0), rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);

    let els = rt.elements();
    let heading = element(&els, "office-block-0");
    let label = words(&els, "Slide 1");
    let title = words(&els, "Launch Plan");
    let rule = "\n.lc-docview__slide {";
    assert!(rt.find("office-document").is_some());
    assert_eq!(heading.role, "heading");
    assert_eq!(heading.level, Some(3));
    assert_eq!(heading.border_width, 1.0);
    assert_eq!(heading.border, css_ink(prop(rule, "border-top").split_whitespace().last().unwrap()));
    close(title.rect[0] - label.rect[0] - label.rect[2], px(prop(rule, "gap")));
    close(title.rect[1] - heading.rect[1], 1.0 + px(prop(rule, "padding-top")));
    assert_eq!(label.parent, title.parent);
    assert_eq!(label.text_color, Some(css_ink(prop("\n.lc-docview__slidenum {", "color"))));
}

#[test]
fn document_view_reads_literal_words_and_hangs_each_list_bullet_to_its_left() {
    let mut rt = rune::Runtime::new(
        OfficeDocument {
            kind: DocumentKind::Word,
            more: 1,
            blocks: vec![
                DocumentBlock::Paragraph { text: "<b>literal</b> **not markup**".into() },
                DocumentBlock::Item { depth: 1, text: "Review the changes.".into() },
            ],
        },
        |doc, _| document_reading_view(doc, false, "standard", &Palette::new(true)),
        (480.0, 260.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let els = rt.elements();
    let paragraph = words(&els, "<b>literal</b> **not markup**");
    let bullet = words(&els, "•");
    let item = words(&els, "Review the changes.");
    let note = words(&els, "The words in this document. Pictures and layout are not shown.");
    let more = words(&els, "1 more parts are not shown here.");
    assert_eq!(prop("\n.lc-docview {", "font-size"), "var(--lc-text-prose)");
    let size = crate::look::reading_size::px("standard");
    let leading: f32 = crate::look::tokens(true).raw("leading-prose").parse().unwrap();
    close(paragraph.rect[3], size * leading);
    close(paragraph.rect[1] - note.rect[1] - note.rect[3], px(prop("\n.lc-docview {", "gap")));
    close(item.rect[0] - bullet.rect[0], -px(prop("\n.lc-docview__item::before {", "margin-inline-start")));
    close(item.rect[0] - paragraph.rect[0], 14.0 + 18.0); // DocumentView.tsx:49, one level in.
    assert_eq!(bullet.text_color, Some(css_ink(prop("\n.lc-docview__item::before {", "color"))));
    assert!(paragraph.rect[1] < bullet.rect[1] && bullet.rect[1] < more.rect[1]);
}

#[test]
fn document_view_table_scrolls_sideways_without_breaking_cells_and_only_rules_between_rows() {
    let long = "A long single cell with several words that must not wrap, no matter how wide the pane is".to_owned();
    let mut rt = rune::Runtime::new(
        OfficeDocument {
            kind: DocumentKind::Word,
            more: 0,
            blocks: vec![DocumentBlock::Table {
                rows: vec![vec!["Track".into(), "Hours".into()], vec![long.clone(), "12".into()], vec!["Review".into(), "24".into()]],
            }],
        },
        |doc, _| document_reading_view(doc, false, "standard", &Palette::new(true)),
        (280.0, 300.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let els = rt.elements();
    let table = element(&els, "office-block-0");
    let cell = words(&els, &long);
    let header = words(&els, "Track");
    let r0 = element(&els, "rule-0");
    let r1 = element(&els, "rule-1");
    let padding: Vec<_> = prop("\n.lc-table th,\n.lc-table td {", "padding").split_whitespace().map(px).collect();
    let size = crate::look::reading_size::px("standard") - 2.0; // shell.css:19059: two under the prose.
    let leading: f32 = crate::look::tokens(true).raw("leading-prose").parse().unwrap();
    assert_eq!(header.role, "columnheader");
    assert_eq!(header.text_color, Some(css_ink(prop("\n.lc-table th {", "color"))));
    assert_eq!(cell.role, "cell");
    close(cell.rect[3], 2.0 * padding[0] + size * leading);
    assert!(cell.rect[2] > table.rect[2]);
    assert!(cell.visible[2] < cell.rect[2]);
    assert_eq!(r0.fill, css_ink(prop("\n.lc-table th,\n.lc-table td {", "border-bottom").split_whitespace().last().unwrap()));
    assert_eq!((r0.rect[3], r1.rect[3]), (1.0, 1.0));
    assert!(rt.find("rule-2").is_none());
    let (x, y) = rt.find("office-block-0").unwrap();
    rt.wheel_xy(x, y, -60.0, 0.0);
    rt.frame(0.016);
    assert!(words(&rt.elements(), &long).scrolled[0].abs() > 0.0);
}
