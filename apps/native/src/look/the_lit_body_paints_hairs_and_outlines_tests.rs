//! The few canvas operations the lit body paints with (`bot_paint`): hairs thinner than a pixel, filled outlines.

use super::bot_paint::{Alpha, Blend, Path, fill_coverage};

#[test]
fn a_hair_thinner_than_a_pixel_covers_as_much_of_it_as_its_width() {
    let mut canvas = Alpha::new(8);
    let mut path = Path::default();
    path.move_to(0.0, 4.5);
    path.line_to(8.0, 4.5);
    let mut cover = Vec::new();
    canvas.stroke(&path, 0.4, 1.0, Blend::Over, &mut cover);
    assert!((canvas.a[4 * 8 + 4] - 0.4).abs() < 1e-5);
    // Control: a row away, nothing.
    assert_eq!(canvas.a[2 * 8 + 4], 0.0);
}

#[test]
fn a_square_fills_its_inside_and_softens_its_edge() {
    let square = vec![vec![[1.0, 1.0], [5.5, 1.0], [5.5, 5.0], [1.0, 5.0]]];
    let cover = fill_coverage(&square, 8, |p| p);
    assert_eq!(cover[3 * 8 + 3], 1.0);
    assert!((cover[3 * 8 + 5] - 0.5).abs() < 1e-5);
    // Control: outside, nothing.
    assert_eq!(cover[6 * 8 + 6], 0.0);
}
