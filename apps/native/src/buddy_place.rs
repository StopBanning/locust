//! What dragging the pet reads from the Mac: each screen's visible area and where the pointer is, both in global points
//! from the main screen's top-left, y down (`locust_core::buddy::spot`). AppKit counts up from the main screen's
//! bottom, so both are flipped by its height. Elsewhere, and in tests, there are none: the pet stays in its corner.

use locust_core::buddy::spot::Area;

/// Each screen's visible area (below the menu bar, beside the Dock), the main screen first. The main thread only.
#[cfg(all(target_os = "macos", not(test)))]
pub fn screens() -> Vec<Area> {
    let Some(mtm) = objc2::MainThreadMarker::new() else { return Vec::new() };
    let screens = objc2_app_kit::NSScreen::screens(mtm);
    let Some(main) = screens.iter().next().map(|s| s.frame().size.height) else { return Vec::new() };
    screens
        .iter()
        .map(|s| {
            let v = s.visibleFrame();
            [v.origin.x as f32, (main - v.origin.y - v.size.height) as f32, v.size.width as f32, v.size.height as f32]
        })
        .collect()
}

#[cfg(not(all(target_os = "macos", not(test))))]
pub fn screens() -> Vec<Area> {
    Vec::new()
}

/// How long since the person last pressed a key or moved the pointer, in milliseconds. Only the time: macOS says nothing
/// of what was pressed, and asks for no permission.
#[cfg(all(target_os = "macos", not(test)))]
pub fn idle_ms() -> Option<u64> {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event: u32) -> f64;
    }
    // kCGEventSourceStateCombinedSessionState, kCGAnyInputEventType.
    // SAFETY: a plain read of the window server's counter, callable from any thread.
    let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) };
    (seconds.is_finite() && seconds >= 0.0).then_some((seconds * 1000.0) as u64)
}

#[cfg(not(all(target_os = "macos", not(test))))]
pub fn idle_ms() -> Option<u64> {
    None
}

/// Where the pointer is now. The main thread only.
#[cfg(all(target_os = "macos", not(test)))]
pub fn pointer() -> Option<(f32, f32)> {
    let mtm = objc2::MainThreadMarker::new()?;
    let main = objc2_app_kit::NSScreen::screens(mtm).iter().next()?.frame().size.height;
    let at = objc2_app_kit::NSEvent::mouseLocation();
    Some((at.x as f32, (main - at.y) as f32))
}

#[cfg(not(all(target_os = "macos", not(test))))]
pub fn pointer() -> Option<(f32, f32)> {
    None
}
