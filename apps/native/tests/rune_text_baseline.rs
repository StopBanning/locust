//! A baseline row aligns the painted first line, not the centers or bottoms of text boxes.
use rune::text::TextSystem;
use rune::{col, row, text, El, Env, Runtime, TextStyle};

const BIG: TextStyle = TextStyle::new(24.0, 400.0).lh(32.0);
const SMALL: TextStyle = TextStyle::new(12.0, 500.0).lh(22.0);
const WRAPPED: &str = "one two three four five";

fn fonts() -> TextSystem {
    TextSystem::new(
        &[include_bytes!("../assets/fonts/Figtree-Variable.ttf")],
        ("Figtree", "Figtree"),
    )
}

fn render(aligned: &bool, _: &mut rune::Cx<bool>) -> El {
    let slots = row().gap(12.0)
        .child(text("Name").font(BIG).key("large").exact_lines())
        .child(row().child(text("Intact").font(SMALL).key("small").exact_lines().pt(3.0))
            .child(col().size(6.0, 6.0).absolute(0.0, 16.0).key("decoration")))
        .child(text(WRAPPED).font(SMALL).w(42.0).wrap().exact_lines().key("wrap"));
    col().child(if *aligned { slots.items_baseline() } else { slots.center_y() })
}

fn native(aligned: bool) -> Runtime<bool> {
    let mut rt = Runtime::with_text(aligned, render, (280.0, 160.0), Env::new(true, 1.0), fonts());
    rt.frame(0.0);
    rt
}

fn rect(rt: &Runtime<bool>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect
}

fn baseline(rt: &Runtime<bool>, key: &str, text: &str, font: TextStyle, pad_top: f32, width: Option<f32>) -> f32 {
    let mut ts = fonts();
    let layout = ts.layout_rich(text, &[], font, 1.0, width);
    rect(rt, key)[1] + pad_top + layout.get(0).unwrap().metrics().baseline
}

#[test]
fn a_row_carries_the_first_text_baseline_through_a_padded_nested_cell() {
    let rt = native(true);
    let name = baseline(&rt, "large", "Name", BIG, 0.0, None);
    let word = baseline(&rt, "small", "Intact", SMALL, 3.0, None);
    assert!((name - word).abs() < 0.02, "big baseline {name}, nested text {word}");
    assert!((rect(&rt, "large")[1] - rect(&rt, "small")[1]).abs() > 1.0);
    assert_eq!(rect(&rt, "decoration")[2..], [6.0, 6.0]);
}

#[test]
fn the_first_line_of_wrapped_text_counts_not_its_last_line() {
    let rt = native(true);
    assert!(rect(&rt, "wrap")[3] > SMALL.line_height * 2.0);
    let name = baseline(&rt, "large", "Name", BIG, 0.0, None);
    let wrap = baseline(&rt, "wrap", WRAPPED, SMALL, 0.0, Some(42.0));
    assert!((name - wrap).abs() < 0.02, "big baseline {name}, wrapped first {wrap}");
}

#[test]
fn a_row_that_asked_for_centering_does_not_move_to_baseline_alignment() {
    let rt = native(false);
    let name = baseline(&rt, "large", "Name", BIG, 0.0, None);
    let wrap = baseline(&rt, "wrap", WRAPPED, SMALL, 0.0, Some(42.0));
    assert!((name - wrap).abs() > 8.0);
}
