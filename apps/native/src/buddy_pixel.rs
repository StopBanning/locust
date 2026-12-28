//! The pixel buddies a person can pick beside Locust's furry ghost: nine characters drawn for this app, each a sheet of
//! twelve poses in the app itself, moved by `locust_core::buddy::moves`. The furry ghost stays the one a new buddy is.
use crate::buddy::{PetChoice, PET};
use locust_core::buddy::moves::{Stance, POSES};
use rune::{el, El, Pixels};

/// How the settings name where these come from, beside the pet library's own sources.
pub const SOURCE: &str = "buddy";

/// Each buddy: its id in the settings, its name in the menu, its sheet.
const BUDDIES: [(&str, &str, &[u8]); 9] = [
    ("duck", "Duckling", include_bytes!("../assets/buddies/duck.webp")),
    ("cat", "Cat", include_bytes!("../assets/buddies/cat.webp")),
    ("robot", "Robot", include_bytes!("../assets/buddies/robot.webp")),
    ("frog", "Frog", include_bytes!("../assets/buddies/frog.webp")),
    ("ladybug", "Ladybug", include_bytes!("../assets/buddies/ladybug.webp")),
    ("hamster", "Hamster", include_bytes!("../assets/buddies/hamster.webp")),
    ("axolotl", "Axolotl", include_bytes!("../assets/buddies/axolotl.webp")),
    ("crab", "Crab", include_bytes!("../assets/buddies/crab.webp")),
    ("ghost", "Pixel ghost", include_bytes!("../assets/buddies/ghost.webp")),
];

/// A sheet is six poses across and two down, each this many pixels: a 96-point pet at twice its size, its feet this far
/// down the cell.
const CELL: (usize, usize) = (192, 216);
const FEET: f32 = 212.0;
/// The outline under its feet, in points: kept inside the pet's box, which can end at the window's edge.
const SOLE: f32 = 2.0;

pub fn choices() -> Vec<PetChoice> {
    BUDDIES.iter().map(|(id, name, _)| PetChoice { source: SOURCE.to_owned(), id: (*id).to_owned(), name: (*name).to_owned() }).collect()
}

/// A buddy's sheet as it ships.
pub(crate) fn sheet(id: &str) -> Option<&'static [u8]> {
    BUDDIES.iter().find(|(buddy, _, _)| *buddy == id).map(|(_, _, sheet)| *sheet)
}

/// A buddy's poses, ready to draw; `None` for an id that is none of them.
pub fn poses(id: &str) -> Option<Vec<Pixels>> {
    let (width, height, rgba) = crate::pet_picks::decode_webp(sheet(id)?)?;
    let (w, h) = CELL;
    if (width as usize, height as usize) != (w * POSES / 2, h * 2) {
        return None;
    }
    let cut = |pose: usize| {
        let (left, top) = (pose % (POSES / 2) * w, pose / (POSES / 2) * h);
        let bytes: Vec<u8> = (top..top + h).flat_map(|y| &rgba[(y * width as usize + left) * 4..][..w * 4]).copied().collect();
        let pixels = Pixels::new();
        pixels.set(w as u32, h as u32, bytes);
        pixels
    };
    Some((0..POSES).map(cut).collect())
}

/// The buddy in the pet's box. It is lifted, stretched and turned by the GPU, its feet at the box's foot; what leaps or
/// leans out of the box goes into the room kept round it.
pub fn draw(poses: &[Pixels], stance: &Stance) -> El {
    let Some(pixels) = poses.get(stance.pose as usize) else { return el().size(PET, PET) };
    let cell = (CELL.0 as f32 / 2.0, CELL.1 as f32 / 2.0);
    let (w, h) = (cell.0 * stance.wide as f32, cell.1 * stance.tall as f32);
    let feet = FEET / CELL.1 as f32;
    // On the ground it leans from its feet; in the air it turns about its middle; carried, it swings from its head.
    let in_air = (stance.up as f32 / 0.12).clamp(0.0, 1.0);
    let pivot = if stance.hung { 0.2 } else { feet + (0.54 - feet) * in_air };
    el().size(PET, PET).child(
        el().key("buddy-pixel")
            .absolute((PET - w) / 2.0 + stance.across as f32 * PET, PET - SOLE - h * feet - stance.up as f32 * PET)
            .size(w, h)
            .pixels(pixels)
            .origin(0.5, pivot)
            .rotate((stance.tilt as f32).to_radians())
            .instant_changes()
            .a11y_hidden(),
    )
}
