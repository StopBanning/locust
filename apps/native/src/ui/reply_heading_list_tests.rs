use super::*;

#[test]
fn list_markers_are_muted_mono_and_the_third_heading_is_secondary() {
    let marker = last_rule(".lc-list li::marker", "font-size");
    assert_eq!(value(marker, "font-family"), "var(--lc-font-mono)");
    assert_eq!(value(marker, "font-size"), "var(--lc-text-mono-caption)");
    assert_eq!(value(marker, "color"), "var(--lc-text-muted)");
    assert_eq!(value(last_rule(".lc-heading", "text-wrap"), "text-wrap"), "balance");
    assert_eq!(value(last_rule(".lc-heading--3", "color"), "color"), "var(--lc-text-secondary)");
    let rt = window("### Smaller heading\n\n5. One entry\n6. Another entry");
    assert_eq!(words(&rt, "Smaller heading").text_color, Some(color(value(TOKENS_CSS, "--lc-text-secondary"))));
    for mark in ["5.", "6."] {
        assert_eq!(words(&rt, mark).text_color, Some(color(value(TOKENS_CSS, "--lc-text-muted"))));
    }
}

// case: reads a numbered list as ordered
#[test]
fn a_numbered_list_keeps_its_written_order() {
    let rt = window("1. first\n2) second");
    assert_eq!(rt.elements().iter().filter(|e| e.role == "list").count(), 1);
    for (number, body) in [("1.", "first"), ("2.", "second")] {
        let marker = words(&rt, number).rect;
        let body = words(&rt, body).rect;
        near(marker[1], body[1], "the marker sits beside its own item");
        assert!(marker[0] < body[0]);
    }
}

#[test]
fn list_markers_use_the_mono_caption_glyphs_not_the_body_glyphs() {
    let css = last_rule(".lc-list li::marker", "font-size");
    assert_eq!(value(css, "font-family"), "var(--lc-font-mono)");
    let size = px(value(css, "font-size"));
    // The window first: it is what puts the app's own fonts behind the slots, for the reference too.
    let rt = window("5. One entry\n6. Another entry");
    let mut reference = rune::Runtime::new(size, |size, _| {
        text("5.").font((rune::TextStyle { size: *size, weight: 400.0, ..type_::BODY }).mono())
    }, (120.0, 100.0), rune::Env::new(true, 1.0));
    reference.frame(0.0);
    let glyphs = |inst: &[rune::render::Instance], within: Option<[f32; 4]>| {
        inst.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH)
            .filter(|i| within.is_none_or(|r| i.rect[0] >= r[0] - 1.0 && i.rect[0] < r[0] + r[2]
                && i.rect[1] >= r[1] && i.rect[1] < r[1] + r[3]))
            .map(|i| [i.rect[2], i.rect[3]])
            .collect::<Vec<_>>()
    };
    let want = glyphs(&reference.instances, None);
    assert_eq!(want.len(), 2);
    let mark = words(&rt, "5.");
    let style = mark.text_style.unwrap();
    assert_eq!((style.family, style.size), (rune::Family::Mono, size));
    // Drawn as that face draws them. A glyph's box is whole pixels, so one starting elsewhere on its pixel may differ by one.
    let got = glyphs(&rt.instances, Some(mark.rect));
    assert_eq!(got.len(), want.len(), "{got:?}");
    assert!(got.iter().zip(&want).all(|(g, w)| (g[0] - w[0]).abs() <= 1.0 && (g[1] - w[1]).abs() <= 1.0), "{got:?} vs {want:?}");
}

#[test]
fn a_wrapping_third_heading_balances_its_lines() {
    let css = last_rule(".lc-heading", "text-wrap");
    assert_eq!(value(css, "text-wrap"), "balance");
    let size = crate::look::reading_size::px("standard") * number(value(last_rule(".lc-heading--3", "font-size"), "font-size"));
    let leading = size * number(value(css, "line-height"));
    let weight = number(value(css, "font-weight"));
    let phrase = ["Alpha beta gamma delta epsilon zeta eta theta iota kappa"; 2].join(" ");
    let mut rt = window(&format!("### {phrase}"));
    let mut improved = false;
    // Try an intermediate width and the two clamps. The fonts on the two OSes need not
    // put the same word at the edge. The lines must be shorter than greedy at some width.
    for w in [640.0, 720.0, 800.0, 1090.0, 1280.0] {
        rt.set_viewport((w, 1400.0), 1.0);
        rt.settle_all();
        rt.frame(0.016);
        rt.frame(0.016);
        let heading = words(&rt, &phrase).rect;
        let long = |inst: &[rune::render::Instance], rect: [f32; 4]| {
            inst.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
                && i.rect[0] >= rect[0] && i.rect[0] < rect[0] + rect[2]
                && i.rect[1] >= rect[1] && i.rect[1] < rect[1] + rect[3])
                .map(|i| i.rect[0] + i.rect[2] - rect[0])
                .fold(0.0_f32, f32::max)
        };
        let width = heading[2];
        let phrase = phrase.clone();
        let mut greedy = rune::Runtime::new((phrase, rune::TextStyle { size, weight, line_height: leading, ..type_::BODY }, width),
            |(phrase, font, width), _| col().child(text(phrase.clone()).font(*font).wrap().w(*width)),
            (width, 200.0), rune::Env::new(true, 1.0));
        greedy.frame(0.0);
        let title = greedy.elements().into_iter().find(|e| e.role == "text").unwrap();
        near(heading[3], title.rect[3], "balancing does not add a line");
        improved |= long(&rt.instances, heading) + 8.0 < long(&greedy.instances, title.rect);
    }
    assert!(improved, "a long first line is shorter when balanced");
}
