//! The launch's call into window_bounds (main.rs `launch_placement`, `saved_record`): Electron's `createWindow` passes
//! `screen.getAllDisplays().map((display) => display.workArea)` and the primary display's `workAreaSize`, and
//! `rememberWindow` writes `getNormalBounds()` in points. Electron has no test of these calls; these measure them.
use super::{launch_placement, saved_record};
use locust_core::window_bounds::{Rect, SavedWindow};

/// The Mac's screens as `screen_work_areas` reads them, the primary first: a 2x laptop and a monitor to its right.
const LAPTOP: Rect = Rect { x: 0, y: 33, width: 1512, height: 949 };
const MONITOR: Rect = Rect { x: 1512, y: 25, width: 2560, height: 1415 };

#[test]
fn a_window_saved_on_the_second_screen_reopens_there() {
    let saved = SavedWindow { x: 2400, y: 200, width: 1400, height: 880, maximized: false };
    let placement = launch_placement(Some(&saved), &[LAPTOP, MONITOR]);
    assert_eq!((placement.x, placement.y, placement.width, placement.height), (Some(2400), Some(200), 1400, 880));
}

#[test]
fn a_window_saved_at_the_very_top_opens_below_the_menu_bar_of_its_screen() {
    let saved = SavedWindow { x: 1600, y: 0, width: 1400, height: 880, maximized: false };
    assert_eq!(launch_placement(Some(&saved), &[LAPTOP, MONITOR]).y, Some(25));
    let saved = SavedWindow { x: 100, y: 0, width: 1215, height: 800, maximized: false };
    assert_eq!(launch_placement(Some(&saved), &[LAPTOP, MONITOR]).y, Some(33));
}

#[test]
fn nothing_saved_opens_at_the_primary_screens_opening_size_centred() {
    // openingSize(primaryWork): 1512 x 0.82 = 1240, capped at 1215; 949 x 0.86 = 816, capped at 800.
    let placement = launch_placement(None, &[LAPTOP, MONITOR]);
    assert_eq!((placement.x, placement.width, placement.height), (None, 1215, 800));
    // Clamped to the primary work area it lands on when its own screen is gone: 1512 wide at most.
    let gone = SavedWindow { x: 5000, y: 200, width: 2000, height: 900, maximized: false };
    let placement = launch_placement(Some(&gone), &[LAPTOP]);
    assert_eq!((placement.x, placement.width), (None, 1512));
}

#[test]
fn no_screen_known_falls_back_to_one_1920_by_1080_screen() {
    let saved = SavedWindow { x: 220, y: 90, width: 1500, height: 900, maximized: false };
    let placement = launch_placement(Some(&saved), &[]);
    assert_eq!((placement.x, placement.y, placement.width), (Some(220), Some(90), 1500));
}

#[test]
fn the_window_is_saved_in_points() {
    let place = rune::WindowPlacement {
        position: (2000, 400),
        content_position: (2000, 400),
        content_size: (2430, 1600),
        scale: 2.0,
        maximized: false,
        minimized: false,
        full_screen: false,
    };
    assert_eq!(saved_record(&place), SavedWindow { x: 1000, y: 200, width: 1215, height: 800, maximized: false });
}
