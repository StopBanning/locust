use super::*;

const TOKEN: &str = "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
const WORDS: &str = "a plain sentence that wraps at spaces across a few short lines";

fn lines(l: &Layout<Ink>) -> Vec<std::ops::Range<usize>> {
    l.lines().map(|line| line.text_range()).collect()
}

#[test]
fn wrap_anywhere_breaks_an_unbroken_word_inside_the_width() {
    let mut ts = TextSystem::default();
    let style = TextStyle::new(14.0, 400.0);
    let (scale, max_w) = (2.0, 160.0 * 2.0);
    let clipped = ts.layout_rich(TOKEN, &[], style, scale, Some(max_w));
    assert_eq!(clipped.len(), 1, "without wrap-anywhere the token stays on one line");
    assert!(clipped.full_width() > max_w);

    let spans = [Span::new(0, 6).bold()];
    let opts = RichLayoutOptions::new().wrap_anywhere();
    let wrapped = ts.layout_rich_with(TOKEN, &spans, style, scale, Some(max_w), opts);
    assert!(wrapped.len() >= 3, "the token wraps over several lines (got {})", wrapped.len());
    for line in wrapped.lines() {
        assert!(line.metrics().advance <= max_w + 0.5, "line {:?} fits {max_w}", line.text_range());
    }
    let r = lines(&wrapped);
    assert_eq!((r[0].start, r.last().unwrap().end), (0, TOKEN.len()));
    assert!(r.windows(2).all(|w| w[0].end == w[1].start), "lines cover the token without gaps");
}

#[test]
fn wrap_anywhere_keeps_word_breaks_and_defaults_match_layout_rich() {
    let mut ts = TextSystem::default();
    let style = TextStyle::new(14.0, 400.0);
    let plain = ts.layout_rich(WORDS, &[], style, 2.0, Some(240.0));
    let anywhere = ts.layout_rich_with(WORDS, &[], style, 2.0, Some(240.0), RichLayoutOptions::new().wrap_anywhere());
    assert!(plain.len() > 1);
    assert_eq!(lines(&plain), lines(&anywhere), "words that fit break at spaces either way");

    let default = ts.layout_rich_with(WORDS, &[], style, 2.0, Some(240.0), RichLayoutOptions::default());
    assert!(Rc::ptr_eq(&plain, &default), "default options share the layout_rich cache entry");
    let aligned = ts.layout_aligned(WORDS, &[], style, 2.0, Some(240.0), Alignment::Center);
    let with = ts.layout_rich_with(WORDS, &[], style, 2.0, Some(240.0), RichLayoutOptions::new().align(Alignment::Center));
    assert!(Rc::ptr_eq(&aligned, &with), "align matches layout_aligned");
}

#[test]
fn balanced_headings_keep_the_line_count_and_even_their_widths() {
    let s = "One two three four five six seven eight nine ten";
    let mut ts = TextSystem::default();
    let plain = crate::text(s).wrap();
    let balanced = crate::text(s).balance_lines();
    let widest = |l: &Layout<Ink>| l.lines().map(|line| line.metrics().advance - line.metrics().hanging_advance)
        .fold(0.0_f32, f32::max);
    // Try widths at the wide side of a two-line layout. At least one gives an
    // obviously unbalanced greedy result, independent of the local font.
    let measure = ts.layout_for_spec(plain.text.as_ref().unwrap(), 1.0, None, Alignment::Start).full_width();
    let mut spread_shrank = false;
    for ratio in [0.65, 0.7, 0.75, 0.8, 0.85] {
        let w = Some(measure * ratio);
        let a = ts.layout_for_spec(plain.text.as_ref().unwrap(), 1.0, w, Alignment::Start);
        let b = ts.layout_for_spec(balanced.text.as_ref().unwrap(), 1.0, w, Alignment::Start);
        assert_eq!(a.len(), b.len(), "balancing must not add lines");
        spread_shrank |= widest(&b) + 4.0 < widest(&a);
    }
    assert!(spread_shrank, "balancing makes a long first line shorter");
}
