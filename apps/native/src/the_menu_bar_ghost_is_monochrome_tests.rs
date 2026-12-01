//! The menu bar item is the ghost as a template image, so macOS tints it like the icons beside it.

const GHOST_PNG: &[u8] = include_bytes!("../assets/tray/buddyGhostTemplate@2x.png");

#[test]
fn the_menu_bar_ghost_is_an_18_point_template_in_one_ink() {
    let image = image::load_from_memory_with_format(GHOST_PNG, image::ImageFormat::Png).expect("decodes").to_rgba8();
    assert_eq!(image.dimensions(), (36, 36), "18 points at 2x");
    let inked: Vec<_> = image.pixels().filter(|p| p[3] > 128).collect();
    // A template is drawn by its alpha alone: every inked pixel is black.
    assert!(inked.iter().all(|p| p[0] < 40 && p[1] < 40 && p[2] < 40), "one black ink");
    // Control: it is not blank, and not a filled square: there is ink and there is clear.
    assert!(inked.len() > 200, "the ghost has a body");
    assert!(image.pixels().filter(|p| p[3] < 10).count() > 300, "the screen and the corners are clear");
}

#[test]
fn the_ghost_fills_its_box_and_sits_in_the_middle() {
    let image = image::load_from_memory_with_format(GHOST_PNG, image::ImageFormat::Png).expect("decodes").to_rgba8();
    let inked = |x: u32, y: u32| image.get_pixel(x, y)[3] > 128;
    let cols: Vec<u32> = (0..36).filter(|&x| (0..36).any(|y| inked(x, y))).collect();
    let rows: Vec<u32> = (0..36).filter(|&y| (0..36).any(|x| inked(x, y))).collect();
    let (left, right) = (cols[0], 35 - cols[cols.len() - 1]);
    let (top, bottom) = (rows[0], 35 - rows[rows.len() - 1]);
    // Colin, 1 Dec: it looked small and off centre. Tall to within a pixel, even margins left and right.
    assert!(top <= 1 && bottom <= 1, "top {top} bottom {bottom}");
    assert!(left.abs_diff(right) <= 1, "left {left} right {right}");
    // Control: it is not stretched edge to edge; a ghost is a little narrower than it is tall.
    assert!(left >= 1 && right >= 1, "left {left} right {right}");
}
