//! The ASCII look: a buddy's drawing (`locust_core::buddy::ascii`) as light text with a dark edge, moved as its picture
//! would be. Text cannot be squashed, so its lines close up and spread instead.
use crate::buddy::PET;
use crate::look::type_;
use locust_core::buddy::ascii::{self, COLUMNS, LINES};
use locust_core::buddy::moves::Stance;
use rune::{col, el, row, text, Color, El};

/// The furry ghost's name among the drawings, and each buddy's colour.
pub const FURRY: &str = "furry";
const COLOURS: [(&str, [u8; 3]); 10] = [
    (FURRY, [236, 235, 242]), ("duck", [255, 217, 84]), ("cat", [255, 176, 102]), ("robot", [94, 226, 206]), ("frog", [176, 222, 92]),
    ("ladybug", [255, 122, 122]), ("hamster", [240, 186, 130]), ("axolotl", [226, 180, 250]), ("crab", [255, 132, 104]), ("ghost", [255, 243, 224]),
];

/// A character's width and a line's height, in points.
const CHARACTER: f32 = 7.2;
const LINE: f32 = 14.0;

/// The buddy `id` in the pet's box, its feet on the box's foot; `None` when it has no drawing.
pub fn draw(id: &str, stance: &Stance) -> Option<El> {
    let lines = ascii::lines(id, stance.pose)?;
    let [r, g, b] = COLOURS.iter().find(|(own, _)| *own == id).map_or([255; 3], |(_, colour)| *colour);
    let channel = |v: u8| rune::color::srgb_decode(f32::from(v) / 255.0);
    let ink = Color { r: channel(r), g: channel(g), b: channel(b), a: 1.0 };
    let line = LINE * stance.tall as f32;
    let (w, h) = (CHARACTER * COLUMNS as f32, line * LINES as f32);
    let print = |colour: Color, dx: f32, dy: f32| {
        let mut block = col().absolute(dx, dy).size(w, h);
        for words in &lines {
            block = block.child(row().size(w, line).items_center().child(text(words.clone()).font(type_::BUDDY_ASCII).color(colour)));
        }
        block
    };
    let edge = Color::BLACK.alpha(0.6);
    let in_air = (stance.up as f32 / 0.12).clamp(0.0, 1.0);
    let pivot = if stance.hung { 0.2 } else { 1.0 - 0.46 * in_air };
    Some(el().size(PET, PET).child(
        el().key("buddy-ascii")
            .absolute((PET - w) / 2.0 + stance.across as f32 * PET, PET - 2.0 - h - stance.up as f32 * PET)
            .size(w, h)
            .origin(0.5, pivot)
            .rotate((stance.tilt as f32).to_radians())
            .instant_changes()
            .a11y_hidden()
            .children([(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)].map(|(dx, dy)| print(edge, dx, dy)))
            .child(print(ink, 0.0, 0.0)),
    ))
}
