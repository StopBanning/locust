use super::*;

/// The main screen, below its menu bar, and a second screen to its right whose top sits lower.
const MAIN: Area = [0.0, 25.0, 1512.0, 957.0];
const SECOND: Area = [1512.0, -200.0, 2560.0, 1415.0];
const PET: PetBox = PetBox { side: 40.0, above: 64.0, below: 32.0 };

fn at(x: f32, y: f32) -> Spot {
    Spot { x, y }
}

#[test]
fn a_spot_belongs_to_the_screen_it_is_on() {
    assert_eq!(screen_of(at(100.0, 500.0), &[MAIN, SECOND]), Some(MAIN));
    assert_eq!(screen_of(at(2000.0, 1000.0), &[MAIN, SECOND]), Some(SECOND));
    // Unplugged: the second screen's spot is on no screen left.
    assert_eq!(screen_of(at(2000.0, 1000.0), &[MAIN]), None);
    // On the main screen's menu bar, above its visible area: on no screen, nearest the main one.
    assert_eq!(screen_of(at(100.0, 10.0), &[MAIN, SECOND]), None);
    assert_eq!(nearest(at(100.0, 10.0), &[MAIN, SECOND]), Some(MAIN));
    assert_eq!(nearest(at(1600.0, -150.0), &[MAIN, SECOND]), Some(SECOND));
    assert_eq!(nearest(at(0.0, 0.0), &[]), None);
}

#[test]
fn a_dropped_pet_is_kept_whole_on_its_screen() {
    // Well inside: unchanged.
    assert_eq!(kept_on(at(700.0, 500.0), MAIN, PET), at(700.0, 500.0));
    // Past the left edge and the bottom: pulled in until all of it shows.
    assert_eq!(kept_on(at(5.0, 980.0), MAIN, PET), at(40.0, 25.0 + 957.0 - 32.0));
    // Up under the top: room is kept for its hop.
    assert_eq!(kept_on(at(1500.0, 30.0), MAIN, PET), at(1512.0 - 40.0, 25.0 + 64.0));
}

#[test]
fn the_bubble_opens_toward_the_middle_of_the_screen() {
    assert_eq!(corner_on(at(1400.0, 900.0), MAIN), Corner::BottomRight);
    assert_eq!(corner_on(at(100.0, 900.0), MAIN), Corner::BottomLeft);
    assert_eq!(corner_on(at(1400.0, 100.0), MAIN), Corner::TopRight);
    assert_eq!(corner_on(at(100.0, 100.0), MAIN), Corner::TopLeft);
    // Measured on the pet's own screen, not the main one.
    assert_eq!(corner_on(at(1700.0, 1000.0), SECOND), Corner::BottomLeft);
    assert_eq!(corner_on(at(3900.0, -100.0), SECOND), Corner::TopRight);
}

#[test]
fn the_overlay_is_framed_around_the_pet() {
    let spot = at(1000.0, 600.0);
    // Pet alone: the overlay is the pet's slot, its middle on the spot.
    assert_eq!(frame_at(spot, MAIN, Corner::BottomRight, (80.0, 96.0), PET), [960.0, 536.0, 80.0, 96.0]);
    // A bubble and a panel: the pet keeps its place in the corner, the rest grows away from it.
    assert_eq!(frame_at(spot, MAIN, Corner::BottomRight, (400.0, 300.0), PET), [640.0, 332.0, 400.0, 300.0]);
    assert_eq!(frame_at(spot, MAIN, Corner::TopLeft, (400.0, 300.0), PET), [960.0, 536.0, 400.0, 300.0]);
    // Too near the edge for what opens: the frame stays on the screen.
    let near = frame_at(at(60.0, 600.0), MAIN, Corner::BottomRight, (400.0, 300.0), PET);
    assert_eq!(near, [0.0, 332.0, 400.0, 300.0]);
    // On the second screen, whose top is above the main one's.
    assert_eq!(frame_at(at(1600.0, -100.0), SECOND, Corner::TopLeft, (80.0, 96.0), PET), [1560.0, -164.0, 80.0, 96.0]);
}
