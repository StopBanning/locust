//! Where the person dragged the pet: a point on any screen, kept in the settings, instead of one of the four corners of
//! the main screen (Colin, 21 Dec: "is there a way to make like Codebuddy draggable so I can move him to my other
//! monitor?").
//!
//! Every point and area here is in global points from the main screen's top-left, y down: the space a screen's
//! visible area and the pointer are both read in on a Mac. The bubble and the panels open toward the middle of the
//! screen the pet is on, as they do from a corner: from a spot in a screen's right half the bubble sits to its left,
//! from a spot in its bottom half the panel opens above.

use super::settings::Corner;

/// The pet's middle, in global points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
}

/// A screen's visible area: x, y, width, height in global points.
pub type Area = [f32; 4];

/// How the pet sits in the overlay's corner, measured from its middle: to the slot's side edges, to its top (the slot
/// has room above the pet for a hop) and to its bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PetBox {
    pub side: f32,
    pub above: f32,
    pub below: f32,
}

fn inside(spot: Spot, [x, y, w, h]: Area) -> bool {
    spot.x >= x && spot.y >= y && spot.x < x + w && spot.y < y + h
}

/// How far `spot` is from `area`: zero inside it.
fn distance(spot: Spot, [x, y, w, h]: Area) -> f32 {
    let dx = (x - spot.x).max(spot.x - (x + w)).max(0.0);
    let dy = (y - spot.y).max(spot.y - (y + h)).max(0.0);
    dx.hypot(dy)
}

/// The screen the spot is on. `None` when it is on none of them: the screen it was dropped on is unplugged.
pub fn screen_of(spot: Spot, screens: &[Area]) -> Option<Area> {
    screens.iter().copied().find(|area| inside(spot, *area))
}

/// The screen nearest the spot, for a drop that ends past every screen's visible area (on the menu bar, or in the gap
/// between two screens of different heights).
pub fn nearest(spot: Spot, screens: &[Area]) -> Option<Area> {
    screens.iter().copied().min_by(|a, b| distance(spot, *a).total_cmp(&distance(spot, *b)))
}

/// The spot moved just enough that the whole pet, its hop room too, is inside `area`.
pub fn kept_on(spot: Spot, [x, y, w, h]: Area, pet: PetBox) -> Spot {
    let keep = |v: f32, low: f32, high: f32| if low > high { (low + high) / 2.0 } else { v.clamp(low, high) };
    Spot { x: keep(spot.x, x + pet.side, x + w - pet.side), y: keep(spot.y, y + pet.above, y + h - pet.below) }
}

/// Which way the bubble and the panels open from the spot: away from the nearer side and the nearer end of its screen,
/// named as the corner they would open from.
pub fn corner_on(spot: Spot, [x, y, w, h]: Area) -> Corner {
    let right = spot.x >= x + w / 2.0;
    let bottom = spot.y >= y + h / 2.0;
    match (bottom, right) {
        (true, true) => Corner::BottomRight,
        (true, false) => Corner::BottomLeft,
        (false, true) => Corner::TopRight,
        (false, false) => Corner::TopLeft,
    }
}

/// The overlay's frame, `size` points, with the pet's middle at the spot: the pet in the overlay's `corner`, as the
/// view lays it out, and everything else growing toward the screen's middle. Kept inside `area`, so a bubble or panel
/// never opens off the screen; near an edge the pet then shifts in with it.
pub fn frame_at(spot: Spot, area: Area, corner: Corner, (w, h): (f32, f32), pet: PetBox) -> [f32; 4] {
    let right = matches!(corner, Corner::BottomRight | Corner::TopRight);
    let bottom = matches!(corner, Corner::BottomRight | Corner::BottomLeft);
    let x = if right { spot.x + pet.side - w } else { spot.x - pet.side };
    let y = if bottom { spot.y + pet.below - h } else { spot.y - pet.above };
    let [ax, ay, aw, ah] = area;
    let keep = |v: f32, low: f32, high: f32| if low > high { low } else { v.clamp(low, high) };
    [keep(x, ax, ax + aw - w), keep(y, ay, ay + ah - h), w, h]
}

#[cfg(test)]
#[path = "the_pet_stays_where_it_is_dropped_tests.rs"]
mod the_pet_stays_where_it_is_dropped_tests;
