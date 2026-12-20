use rune::{Color, Span, TextStyle};
use rune::text::{RichLayoutOptions, TextSystem};

#[test]
fn an_inline_background_reserves_only_its_two_edges_and_keeps_the_authored_text() {
    const TEXT: &str = "before café after";
    let a = TEXT.find("café").unwrap();
    let b = a + "café".len();
    let style = TextStyle::new(15.0, 400.0).lh(24.0);
    let mut ts = TextSystem::default();
    let overlay = Span::new(a, b).bg(Color::WHITE, 2.0);
    let inline = Span::new(a, b).inline_bg(Color::WHITE, 2.0, 3.0);
    // Seed the shape cache with the same brush and padding in paint-only mode.
    let plain = ts.layout_rich(TEXT, &[overlay], style, 2.0, None);
    let marked = ts.layout_rich(TEXT, &[inline.clone()], style, 2.0, None);
    assert_eq!(marked.len(), 1);
    assert_eq!(plain.get(0).unwrap().text_range(), marked.get(0).unwrap().text_range());
    assert_eq!(plain.height(), marked.height());
    assert!((marked.full_width() - plain.full_width() - 8.0).abs() < 0.01);
    let e: Vec<_> = marked.inline_boxes().map(|edge| edge.index).collect();
    assert_eq!(e, [a, b], "padding adds no source bytes");
    let mut d = Vec::new();
    ts.decorations(&marked, &[inline], 2.0, [0.0; 2], &mut d);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].radius, 6.0);
    let bare = ts.layout_rich("café", &[], style, 2.0, None);
    assert!((d[0].rect[2] - bare.full_width() - 8.0).abs() <= 1.0);
}

#[test]
fn a_wide_mark_can_break_inside_without_making_the_line_boxes_taller() {
    const TEXT: &str = "before many marked words that must keep wrapping inside the change after";
    let a = TEXT.find("many").unwrap();
    let b = TEXT.find(" after").unwrap();
    let style = TextStyle::new(15.0, 400.0).lh(24.0);
    let span = Span::new(a, b).inline_bg(Color::WHITE, 2.0, 3.0);
    let mut ts = TextSystem::default();
    let layout = ts.layout_rich_with(
        TEXT, &[span.clone()], style, 1.0, Some(125.0), RichLayoutOptions::new().wrap_anywhere(),
    );
    let mut d = Vec::new();
    ts.decorations(&layout, &[span], 1.0, [0.0; 2], &mut d);
    assert!(d.len() >= 3, "the decoration follows the word breaks: {d:?}");
    assert!(d.windows(2).all(|pair| pair[0].rect[1] < pair[1].rect[1]));
    assert!(d.iter().all(|mark| mark.rect[0] >= 0.0 && mark.rect[0] + mark.rect[2] <= 126.0));
    assert!((layout.height() - 24.0 * layout.len() as f32).abs() < 0.01);
    assert_eq!(layout.inline_boxes().count(), 2, "middle fragments add no extra padding");
}

#[test]
fn wrapping_does_not_leave_the_padding_on_a_different_line_than_the_mark() {
    use parley::PositionedLayoutItem;
    let before = "A sentence with many words lays out at a range of widths. ".repeat(3);
    let text = format!("{before}At 43 in the afternoon.");
    let i = text.find("43").unwrap();
    let spans = [
        Span::new(i, i + 1).inline_bg(Color::WHITE, 2.0, 3.0),
        Span::new(i + 1, i + 2).inline_bg(Color::BLACK, 2.0, 3.0),
    ];
    let style = TextStyle::new(15.0, 400.0).lh(24.0);
    let opts = RichLayoutOptions::new().wrap_anywhere();
    let mut ts = TextSystem::default();
    for w in 90..=360 {
        let l = ts.layout_rich_with(&text, &spans, style, 1.0, Some(w as f32), opts);
        let first_edge = l.inline_boxes().next().unwrap().id;
        for line in l.lines() {
            for edge in line.items().filter_map(|item| match item { PositionedLayoutItem::InlineBox(edge) => Some(edge), _ => None }) {
                let brush = if edge.id - first_edge < 2 { 1 } else { 2 };
                assert!(line.items().any(|it| matches!(it, PositionedLayoutItem::GlyphRun(run) if run.style().brush.0 == brush)),
                    "the padding and its glyph share a line at width {w}");
            }
        }
    }
}
