//! Where a saved window reopens on a real Mac's screens. Electron `main/index.ts` hands `openingPlacement` each
//! display's `workArea` -- the screen less the menu bar and Dock, top-down in points (DIPs) -- and saves
//! `getNormalBounds()`, also in points. Its BrowserWindow is an NSWindow, which AppKit's `constrainFrameRect:toScreen:`
//! keeps from opening with its title bar above the work area (under the menu bar); Electron has no test of that, so
//! `a_saved_top_above_the_work_area_opens_just_below_the_menu_bar` measures it. The window-bounds.test.ts cases
//! themselves are in window_bounds_tests.rs.
use crate::window_bounds::{Rect, SavedWindow, Size, opening_placement, saved_in_points, to_physical, work_area_from_bottom_up};

/// A 1512x982 MacBook screen: a 33-point menu bar (with the notch), the Dock hidden.
const MAC: Rect = Rect { x: 0, y: 33, width: 1512, height: 949 };
const MAC_WORK: Size = Size { width: 1512, height: 949 };

#[test]
fn a_saved_top_above_the_work_area_opens_just_below_the_menu_bar() {
    let saved = SavedWindow { x: 140, y: 0, width: 1215, height: 800, maximized: false };
    let placement = opening_placement(Some(&saved), &[MAC], MAC_WORK);
    assert_eq!((placement.x, placement.y), (Some(140), Some(33)), "x as saved; the top moved down to the work area's");
    assert_eq!((placement.width, placement.height), (1215, 800));
}

#[test]
fn a_saved_top_inside_the_work_area_is_kept_as_saved() {
    let saved = SavedWindow { x: 140, y: 60, width: 1215, height: 800, maximized: false };
    assert_eq!(opening_placement(Some(&saved), &[MAC], MAC_WORK).y, Some(60));
}

#[test]
fn a_second_screen_above_keeps_its_own_top() {
    // Arranged above the laptop: its work area starts at a negative y, and a window there keeps its y.
    let above = Rect { x: 0, y: -1415, width: 2560, height: 1415 };
    let saved = SavedWindow { x: 300, y: -1200, width: 1400, height: 900, maximized: false };
    assert_eq!(opening_placement(Some(&saved), &[MAC, above], MAC_WORK).y, Some(-1200));
}

#[test]
fn appkits_visible_frame_reads_as_electrons_work_area() {
    // NSScreen's visibleFrame is bottom-up from the primary screen's bottom edge; workArea is top-down from its top.
    assert_eq!(work_area_from_bottom_up([0.0, 0.0, 1512.0, 949.0], 982.0), MAC);
    // A second screen to the right, its Dock at the bottom taking 70 of its 1440.
    assert_eq!(work_area_from_bottom_up([1512.0, -458.0, 2560.0, 1370.0], 982.0), Rect { x: 1512, y: 70, width: 2560, height: 1370 });
}

#[test]
fn the_file_keeps_points_as_electrons_does_not_a_retina_screens_pixels() {
    // getNormalBounds() is in points. Rune's placement is in physical pixels: on a 2x screen a window at (140, 60),
    // 1215x800, reads (280, 120), 2430x1600, which as points is off a 1512-wide screen and twice the size.
    let saved = saved_in_points((280, 120), (2430, 1600), 2.0, true);
    assert_eq!(saved, SavedWindow { x: 140, y: 60, width: 1215, height: 800, maximized: true });
    assert_eq!(saved_in_points((281, 121), (2431, 1601), 2.0, false), SavedWindow { x: 141, y: 61, width: 1216, height: 801, maximized: false });
}

#[test]
fn a_position_in_points_goes_to_the_window_in_its_pixels() {
    // set_position takes physical pixels at the window's own scale; winit divides by the same scale on a Mac.
    assert_eq!(to_physical(140, 33, 2.0), (280, 66));
    assert_eq!(to_physical(-300, 40, 1.0), (-300, 40));
    assert_eq!(to_physical(101, 33, 1.5), (152, 50));
}

#[test]
fn saved_then_reopened_on_a_retina_screen_lands_where_it_was() {
    // The relaunch on 29 Nov: saved in pixels and checked against a made-up 1920x1080 display, a window on the right
    // of a 2x screen was "on no display" and opened centred. In points, against the screen's work area, it stays.
    let saved = saved_in_points((2000, 400), (2430, 1600), 2.0, false);
    let placement = opening_placement(Some(&saved), &[Rect { x: 0, y: 25, width: 2560, height: 1415 }], Size { width: 2560, height: 1415 });
    assert_eq!((placement.x, placement.y, placement.width, placement.height), (Some(1000), Some(200), 1215, 800));
    assert_eq!(to_physical(placement.x.unwrap(), placement.y.unwrap(), 2.0), (2000, 400));
}
