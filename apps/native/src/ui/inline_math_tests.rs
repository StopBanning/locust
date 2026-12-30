//! Math 1: inline math stays in its sentence on the same line as the surrounding words, aligns
//! its baseline to the sentence baseline, wraps around the formula like a word, preserves bold,
//! strikethrough, and clickable links in the same paragraph, and leaves display math as its own
//! block and money/code as prose.
use super::*;
use rune::{Env, Runtime};
use std::sync::Arc;

fn draw_reply_rt(body: &str, width: f32) -> Runtime<(State, String)> {
    let mut s = State::default();
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    let mut rt = Runtime::new(
        (s, body.to_owned()),
        |(s, text), _| reply_markdown_for_tests(s, text, &Palette::new(true)),
        (width, 1200.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

fn draw_reply(body: &str, width: f32) -> Vec<rune::ElementInfo> {
    draw_reply_rt(body, width).elements()
}

fn mid_y(r: [f32; 4]) -> f32 {
    r[1] + r[3] * 0.5
}

#[test]
fn inline_math_stays_on_one_line_with_its_sentence_in_math_scene() {
    // case: draws $...$ inside a sentence as inline math
    let body = "The first coefficient is $c_1 = y$, and the whole system is\n\n$$\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}$$\n\nMoney like $5 and $10 stays prose.";
    let els = draw_reply(body, 700.0);

    let before = els
        .iter()
        .find(|e| e.text.as_deref().is_some_and(|t| t.contains("The first coefficient is")))
        .expect("opening prose");
    let formula = els
        .iter()
        .find(|e| e.role == "image" && e.label.as_deref() == Some("c_1 = y"))
        .expect("inline formula image");
    let comma = els
        .iter()
        .find(|e| e.text.as_deref() == Some(","))
        .expect("comma attached to formula");
    let after = els
        .iter()
        .find(|e| e.text.as_deref().is_some_and(|t| t.contains("and the whole system is")))
        .expect("closing prose");
    let display = els
        .iter()
        .find(|e| e.role == "image" && e.label.as_deref().is_some_and(|l| l.contains("pmatrix")))
        .expect("display math image");

    // Formula baseline aligns with the surrounding words' baseline within 1 px.
    let (_, text_base) = body_text_metrics(type_::PROSE);
    let (_, math_base) =
        crate::math_tex::render_png_with_baseline("c_1 = y", false, true).expect("math baseline");
    let prose_baseline_y = before.rect[1] + text_base;
    let formula_baseline_y = formula.rect[1] + math_base;
    assert!(
        (prose_baseline_y - formula_baseline_y).abs() <= 1.0,
        "formula baseline ({formula_baseline_y:.2}) must align with prose baseline ({prose_baseline_y:.2}) within 1px: before={:?}, formula={:?}",
        before.rect,
        formula.rect
    );
    assert!(
        (mid_y(formula.rect) - mid_y(comma.rect)).abs() < 6.0,
        "comma must stay on the same line as formula: formula={:?}, comma={:?}",
        formula.rect,
        comma.rect
    );
    assert!(
        (before.rect[1] - after.rect[1]).abs() <= 1.0,
        "closing prose must share the same baseline: before={:?}, after={:?}",
        before.rect,
        after.rect
    );
    // Horizontal order: before -> formula -> comma -> after.
    assert!(
        before.rect[0] + before.rect[2] <= formula.rect[0] + 1.0,
        "formula must follow opening prose horizontally: before={:?}, formula={:?}",
        before.rect,
        formula.rect
    );
    assert!(
        formula.rect[0] + formula.rect[2] <= after.rect[0] + 1.0,
        "closing prose must follow formula horizontally: formula={:?}, after={:?}",
        formula.rect,
        after.rect
    );
    // Display math stays on its own block below the sentence.
    assert!(
        display.rect[1] > before.rect[1] + before.rect[3],
        "display math must stay a block below the sentence: sentence={:?}, display={:?}",
        before.rect,
        display.rect
    );
}

/// `![` in the words before a formula is not the start of that formula: the words between are drawn.
#[test]
fn words_with_an_exclamation_mark_and_a_bracket_before_a_formula_are_kept() {
    let src = format!("{}inline", crate::math_tex::MATH_SRC_PREFIX);
    let shown = format!("{}display", crate::math_tex::MATH_SRC_PREFIX);
    let inline = std::collections::HashMap::from([(src.clone(), 9.0f32)]);
    let formula = InlinePiece::Math { alt: "O(n)".into(), src: src.clone(), baseline: Some(9.0) };
    let body = format!("Building `vec![0; n]` takes ![O(n)]({src}) time.");
    assert_eq!(split_inline_math_segments(&body, &inline), vec![ReplySegment::InlineMathPara { pieces: vec![
        InlinePiece::Text("Building `vec![0; n]` takes ".into()), formula.clone(), InlinePiece::Text(" time.".into()),
    ] }]);
    // Nor are the words before a displayed formula in the same paragraph dropped, nor the formula.
    let body = format!("So ![x]({shown}) is ![O(n)]({src})");
    assert_eq!(split_inline_math_segments(&body, &inline), vec![ReplySegment::InlineMathPara { pieces: vec![
        InlinePiece::Text("So ".into()), InlinePiece::Math { alt: "x".into(), src: shown, baseline: None },
        InlinePiece::Text(" is ".into()), formula,
    ] }]);
}

/// A list, a heading or a table straight under a line of prose is still one when it holds formulas; a line of the same
/// sentence that only looks like one stays in it.
#[test]
fn a_list_straight_after_prose_keeps_its_rows_when_they_hold_formulas() {
    let src = format!("{}inline", crate::math_tex::MATH_SRC_PREFIX);
    let inline = std::collections::HashMap::from([(src.clone(), 9.0f32)]);
    let formula = format!("![O(n)]({src})");
    for body in [
        format!("Costs:\n- Insert: {formula}\n- Read: {formula}\n"),
        format!("Costs:\n1. Insert: {formula}\n2. Read: {formula}\n"),
        format!("Costs:\n## Insert {formula}\n"),
        format!("Costs:\n| Insert | {formula} |\n| --- | --- |\n| Read | {formula} |\n"),
    ] {
        assert_eq!(split_inline_math_segments(&body, &inline), vec![ReplySegment::Markdown(body.clone())]);
    }
    for line in ["2. of", "#5 of", "|x| of"] {
        let segments = split_inline_math_segments(&format!("The cost is\n{line} {formula}"), &inline);
        assert!(matches!(&segments[..], [ReplySegment::InlineMathPara { .. }]), "{segments:?}");
    }
}

#[test]
fn wrapped_sentence_keeps_inline_formula_with_its_neighbouring_word() {
    // case: draws $...$ inside a sentence as inline math
    let body = "When solving a linear system of three equations in three unknowns, the first coefficient is $c_1 = y$, and the remaining coefficients follow by back substitution.";
    let els = draw_reply(body, 360.0);

    let formula = els
        .iter()
        .find(|e| e.role == "image" && e.label.as_deref() == Some("c_1 = y"))
        .expect("inline formula image");
    let comma = els
        .iter()
        .find(|e| e.text.as_deref() == Some(","))
        .expect("comma attached to formula");
    let words: Vec<_> = els
        .iter()
        .filter(|e| e.text.as_deref().is_some_and(|t| !t.trim().is_empty() && t != "Copy" && t != ","))
        .collect();

    // Sentence actually wrapped across multiple lines.
    let min_y = words.iter().map(|w| w.rect[1]).fold(f32::INFINITY, f32::min);
    let max_y = words.iter().map(|w| w.rect[1]).fold(f32::NEG_INFINITY, f32::max);
    assert!(
        max_y - min_y > 16.0,
        "sentence should wrap across multiple lines at 360px: min_y={min_y}, max_y={max_y}"
    );

    // Formula stays glued to its trailing comma and shares a line with at least one neighbouring word.
    assert!(
        (mid_y(formula.rect) - mid_y(comma.rect)).abs() < 6.0,
        "comma must stay on the formula's line: formula={:?}, comma={:?}",
        formula.rect,
        comma.rect
    );
    let same_line_word = words
        .iter()
        .find(|w| (mid_y(w.rect) - mid_y(formula.rect)).abs() < 6.0);
    assert!(
        same_line_word.is_some(),
        "wrapped inline formula must share its line with a neighbouring word: formula={:?}, words={:?}",
        formula.rect,
        words.iter().map(|w| (&w.text, w.rect)).collect::<Vec<_>>()
    );
}

#[test]
fn paren_inline_math_stays_inline_while_money_and_code_stay_prose() {
    // case: leaves money as money
    let body = "Costs $5 and $10, code `$x^2$` stays text, while \\(a + b = c\\) sits inline.";
    let els = draw_reply(body, 700.0);

    let formula = els
        .iter()
        .find(|e| e.role == "image" && e.label.as_deref() == Some("a + b = c"))
        .expect("paren inline formula image");
    let imgs: Vec<_> = els.iter().filter(|e| e.role == "image").collect();
    assert_eq!(imgs.len(), 1, "only \\(a + b = c\\) should be an image, got {imgs:?}");

    let all_text: String = els
        .iter()
        .filter_map(|e| e.text.as_deref())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(all_text.contains("$5") && all_text.contains("$10"), "{all_text}");
    assert!(all_text.contains("$x^2$"), "{all_text}");

    let sits = els
        .iter()
        .find(|e| e.text.as_deref().is_some_and(|t| t.contains("sits inline")))
        .expect("trailing prose");
    assert!(
        (mid_y(formula.rect) - mid_y(sits.rect)).abs() < 6.0,
        "\\(...\\) formula must sit on the same line as surrounding words: formula={:?}, sits={:?}",
        formula.rect,
        sits.rect
    );
}

#[test]
fn inline_math_paragraph_draws_bold_at_weight_600() {
    let p = Palette::new(true);
    let phrase = "The **important coefficient** is";
    let parsed = rune_kit::markdown::parse(phrase);
    let Some(rune_kit::markdown::Block::Para(inl)) = parsed.first() else {
        panic!("expected para, got {parsed:?}");
    };
    let spans = inline_markdown_spans(inl, &p, type_::PROSE);
    let strong = spans
        .iter()
        .find(|sp| &inl.text[sp.start as usize..sp.end as usize] == "important coefficient")
        .expect("strong span covering bold words");
    assert_eq!(
        strong.weight,
        Some(600.0),
        "bold words in an inline-math paragraph must use weight 600"
    );

    // Drawn width of the bold phrase in the frame exceeds plain weight-400 text.
    let els = draw_reply("The **important coefficient** is $c_1 = y$.", 700.0);
    let drawn_phrase = els
        .iter()
        .find(|e| e.text.as_deref() == Some("The important coefficient is"))
        .expect("drawn bold phrase");
    let (plain_w, _) = rune::text::measure("The important coefficient is", &[], type_::BODY, None);
    assert!(
        drawn_phrase.rect[2] > plain_w + 1.0,
        "drawn bold phrase width ({:.2}) must exceed plain weight-400 width ({:.2})",
        drawn_phrase.rect[2],
        plain_w
    );
}

#[test]
fn inline_math_paragraph_styles_and_opens_links() {
    let p = Palette::new(true);
    let phrase = "See [src/main.rs:1-5](src/main.rs:1-5) for";
    let parsed = rune_kit::markdown::parse(phrase);
    let Some(rune_kit::markdown::Block::Para(inl)) = parsed.first() else {
        panic!("expected para, got {parsed:?}");
    };
    let spans = inline_markdown_spans(inl, &p, type_::PROSE);
    let link_span = spans
        .iter()
        .find(|sp| &inl.text[sp.start as usize..sp.end as usize] == "src/main.rs:1-5")
        .expect("link span");
    assert_eq!(
        link_span.color,
        Some(p.text),
        "link in an inline-math paragraph must use link colour"
    );
    assert_eq!(
        link_span.underline,
        Some(p.text.alpha(0.45)),
        "link in an inline-math paragraph must be underlined"
    );

    // Clicking the link in the drawn frame opens the target file just like in a normal paragraph.
    const LINK_REPLY: &str = "See [src/main.rs:1-5](src/main.rs:1-5) for $c_1 = y$.";
    fn link_view(s: &State, _: &mut Cx<State>) -> El {
        reply_markdown_for_tests(s, LINK_REPLY, &Palette::new(true))
    }
    let mut s = State::default();
    s.image_cache = Some(Arc::new(rune::ImageCache::new(Arc::new(|| {}))));
    let mut rt = Runtime::new(s, link_view, (700.0, 1200.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let els = rt.elements();
    let link_el = els
        .iter()
        .find(|e| e.role == "link")
        .expect("clickable link element in inline-math paragraph");
    let cx = link_el.rect[0] + link_el.rect[2] * 0.5;
    let cy = link_el.rect[1] + link_el.rect[3] * 0.5;
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(0.0);
    let opened = rt
        .state
        .file_view
        .as_ref()
        .map(|(t, _)| (t.path.as_str(), t.start, t.end));
    assert_eq!(
        opened,
        Some(("src/main.rs", 1, 5)),
        "clicking link in inline-math paragraph must open target"
    );
}

#[test]
fn inline_math_paragraph_draws_strikethrough() {
    let phrase = "Use ~~old~~ value";
    let parsed = rune_kit::markdown::parse(phrase);
    let Some(rune_kit::markdown::Block::Para(inl)) = parsed.first() else {
        panic!("expected para, got {parsed:?}");
    };
    let strikes = inline_strike_ranges(inl);
    let struck: Vec<&str> = strikes
        .iter()
        .map(|&(a, b)| &inl.text[a..b])
        .collect();
    assert_eq!(
        struck,
        ["old"],
        "strikethrough range must be extracted for inline-math paragraph"
    );

    let rt = draw_reply_rt("Use ~~old~~ value $c_1 = y$.", 700.0);
    let els = rt.elements();
    let text_el = els
        .iter()
        .find(|e| e.text.as_deref() == Some("Use old value"))
        .expect("struck prose drawn without ~~ markers");
    let formula = els
        .iter()
        .find(|e| e.role == "image" && e.label.as_deref() == Some("c_1 = y"))
        .expect("inline formula");
    assert!(
        (mid_y(text_el.rect) - mid_y(formula.rect)).abs() < 6.0,
        "struck prose and inline formula must stay on one line"
    );
    let strike = rt.instances.iter().find(|i| {
        i.params[1] == rune::render::KIND_RECT
            && i.fill[3] > 0.0
            && i.rect[0] >= text_el.rect[0] - 1.0
            && i.rect[0] + i.rect[2] <= text_el.rect[0] + text_el.rect[2] + 1.0
            && i.rect[1] >= text_el.rect[1]
            && i.rect[1] + i.rect[3] <= text_el.rect[1] + text_el.rect[3]
            && i.rect[2] > 4.0
            && i.rect[2] < text_el.rect[2] - 2.0
            && i.rect[3] >= 1.0
            && i.rect[3] <= 3.0
    });
    assert!(
        strike.is_some(),
        "struck prose must paint a horizontal strikethrough bar inside {:?}",
        text_el.rect
    );
}

#[test]
fn job253_literal_brackets_before_an_equation_do_not_eat_the_intervening_prose() {
    let els = draw_reply("The literal `![` is only punctuation. Keep these words before $x^2$, then finish.", 700.0);
    let text = els.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join(" ");
    assert!(text.contains("Keep these words before"), "the real reply lost its prose: {text}");
    assert!(els.iter().any(|e| e.role == "image" && e.label.as_deref() == Some("x^2")), "the equation has its own name");
}
