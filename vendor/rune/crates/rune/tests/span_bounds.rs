//! A styled span whose ends fall inside a character (a byte range worked out on another spelling
//! of the text, say) must not stop the text being drawn: links and selections already snap to
//! character boundaries, and a span should do the same.
use rune::{Cx, El, Env, Runtime, Span, TextStyle, col, rich, text};

const TEXT: &str = "#中 wide 中文 and é";

struct S {
    spans: Vec<Span>,
    rich: bool,
}

fn view(s: &S, _: &mut Cx<S>) -> El {
    let style = TextStyle::new(14.0, 400.0).lh(20.0);
    let t = if s.rich { rich(TEXT, s.spans.clone()) } else { text(TEXT).spans(s.spans.clone()) };
    col().w_full().h_full().padding(10.0).child(t.key("t").font(style).w(300.0))
}

fn glyph_count(spans: Vec<Span>, rich: bool) -> usize {
    let mut rt = Runtime::new(S { spans, rich }, view, (400.0, 200.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH).count()
}

#[test]
fn a_span_with_an_end_inside_a_character_still_draws_the_text() {
    let wide = TEXT.find('中').unwrap();
    let accent = TEXT.find('é').unwrap();
    let plain = glyph_count(Vec::new(), true);
    assert!(plain > 10, "{plain} glyphs");
    for rich in [true, false] {
        for (start, end) in [(wide + 1, wide + 2), (0, wide + 1), (wide + 2, TEXT.len()), (accent + 1, TEXT.len() + 3)] {
            let spans = vec![Span::new(start, end).bold(), Span { mono: true, ..Span::new(end.min(TEXT.len()), TEXT.len()) }];
            assert_eq!(glyph_count(spans, rich), plain, "rich {rich}, a span over bytes {start}..{end}");
        }
    }
}
