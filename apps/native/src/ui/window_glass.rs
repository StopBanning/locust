//! A MAC'S WINDOW IS GLASS BEHIND THE PAGE (Electron: main/window-chrome.ts, main/index.ts, renderer shell.css
//! `[data-glass='mac']`). On a Mac the window is made transparent and its whole ground is macOS's sidebar material,
//! following the window (Rune's `SystemMaterial::Sidebar`, the local patch in RUNE.md), as Finder's, Notes' and Mail's
//! are. The page lets the glass through the sidebar and the title bar under a light wash of its own ground, and every
//! other pane keeps a ground of its own. Off a Mac, and in a headless run, nothing changes.
use super::*;
use crate::look::{Glass, controls::Look};
use locust_core::workspace_settings::{GlassGround, LookChoice};
use rune::{MaterialImage, SystemMaterial};

// Bundle the identical Electron resource into the executable. Native needs no
// unpacked Node addon or dev-environment path to show the installed artwork.
static RAINBOW_GROUND: MaterialImage =
    MaterialImage::new(include_bytes!("../../../desktop/resources/glass-rainbow.jpg"));

/// The wash over the glass in the sidebar and the title bar (tokens.css `--lc-glass-tint`): a wash, not a fill, so the
/// glass comes through in both themes.
pub(crate) fn glass_tint(dark: bool) -> Color {
    // rgba(18, 20, 21, 0.42) and rgba(246, 245, 241, 0.46).
    if dark { color("#121415").alpha(0.42) } else { color("#f6f5f1").alpha(0.46) }
}

/// The window's options: transparent on a Mac, so the material behind the page shows (window-chrome.ts gives Windows
/// and Linux no vibrancy).
pub(crate) fn window_options(os: &str) -> rune::WindowOptions {
    rune::WindowOptions { transparent: os == "macos", ..Default::default() }
}

/// Whether this window is drawn on glass: the Mac's own window only, never a headless run (main.tsx marks the page
/// only in the Mac window, never in a browser, the loading window or the cover).
pub(crate) fn marks_glass(os: &str, headless: bool) -> bool {
    os == "macos" && !headless
}

/// The window's whole ground: the sidebar material behind the page, its `fill` the stand-in where no native view backs
/// it. Without glass, the ground as it was.
pub(crate) fn window_ground(app: El, s: &State, p: &Palette) -> El {
    let app = app.fill(p.bg);
    if liquid(s) {
        // Liquid glass in place of the sidebar material, never over it (mac-glass.ts takes the vibrancy off first).
        let material = if s.settings_panel.glass_ground == GlassGround::Rainbow {
            SystemMaterial::GlassOverImage(&RAINBOW_GROUND)
        } else {
            SystemMaterial::Glass
        };
        app.system_material(material)
    } else if s.mac_glass {
        app.system_material(SystemMaterial::Sidebar)
    } else {
        app
    }
}

/// The sidebar's (and the compact rail's) own ground: the glass wash on glass, else its solid ground.
pub(crate) fn sidebar_ground(s: &State, p: &Palette) -> Color {
    if liquid(s) {
        Color::TRANSPARENT
    } else if s.mac_glass {
        glass_tint(p.dark)
    } else {
        p.sidebar
    }
}

/// What an unpicked row in the sidebar paints: nothing on glass (the sidebar's wash is under it), else the sidebar's
/// ground.
pub(crate) fn sidebar_row_ground(s: &State, p: &Palette) -> Color {
    if s.mac_glass { Color::TRANSPARENT } else { p.sidebar }
}

/// What an open row, face, page button or rail tile paints on the sidebar: `--lc-bg-selected`, except on a light Mac's
/// glass. There the glass turns the sidebar to about the token's own grey and the open row was fainter (1.03 to 1) than
/// one under the pointer (1.10), so it takes the wash Electron's light Liquid glass gives the same token (shell.css
/// 25424-25433), which darkens whatever shows through. A KNOWN DIFFERENCE, decided 27 Dec 2026.
pub(crate) fn sidebar_open_row(s: &State, p: &Palette, l: &Look) -> Color {
    if s.mac_glass && !p.dark && !liquid(s) { color("#1c1e1d").alpha(0.07) } else { l.c("bg-selected") }
}

/// The title bar's ground: the glass wash on glass, else the chrome's.
pub(crate) fn title_bar_ground(s: &State, p: &Palette, l: &crate::look::controls::Look) -> Color {
    if liquid(s) {
        Color::TRANSPARENT
    } else if s.mac_glass {
        glass_tint(p.dark)
    } else {
        l.c("bg-chrome")
    }
}

/// Every pane of the body beside the sidebar keeps a ground (`.lc-body > :not(.lc-sidebar)` gets the window's): on
/// glass it paints the window's ground itself, since the window's is now the glass.
pub(crate) fn pane_ground(s: &State, p: &Palette) -> Color {
    if s.mac_glass && !liquid(s) { p.bg } else { Color::TRANSPARENT }
}

/// The hairline at the sidebar's and the title bar's edge: none in Liquid glass, where they float on the panel.
pub(crate) fn edge(s: &State, hairline: Color) -> Color {
    if liquid(s) { Color::TRANSPARENT } else { hairline }
}

/// The sidebar's width: in Liquid glass the inset wider, so the panel is set in and the rows keep their width.
pub(crate) fn sidebar_width(s: &State) -> f32 {
    SIDEBAR_WIDTH + sidebar_inset(s)
}

/// The sidebar's own inset from its left edge: the panel's, in Liquid glass.
pub(crate) fn sidebar_inset(s: &State) -> f32 {
    if liquid(s) { GLASS_INSET } else { 0.0 }
}

/// The compact rail's width: in Liquid glass wide enough that the traffic lights sit inside its panel, not across its
/// edge (shell.css:25436-25438 `--lc-sidebar-rail-width: 82px`), else Standard's 64 (tokens.css:611).
pub(crate) fn rail_width(s: &State) -> f32 {
    if liquid(s) { LIQUID_RAIL_WIDTH } else { crate::rail::RAIL_WIDTH }
}

/// The title bar's height: in Liquid glass as tall as macOS 26's own, so the lights sit inside the panel's corner
/// (shell.css:25395-25396 `--lc-titlebar-height: 50px`), else Standard's 38 (tokens.css:607).
pub(crate) fn titlebar_height(s: &State) -> f32 {
    let base=if liquid(s) { LIQUID_TITLEBAR_HEIGHT } else { crate::rail::TITLEBAR_HEIGHT };
    let zoom=s.chrome_zoom.get();
    // Native buttons cannot shrink with app content. Below 100%, keep the
    // approved physical bar height and let the contents/body reflow around it.
    base / zoom.min(1.0)
}

/// The same physical frame that the native lights and the headless overlay
/// see. At 100% the Electron-approved origin (including Standard's one-point
/// centre bias) is exact; at other scales the height and vertical origin move, and in Liquid glass the lights step in
/// with the growing panel.
pub(crate) fn drawn_titlebar(s:&State)->rune::Titlebar {
    let zoom=s.chrome_zoom.get();
    let base=if liquid(s){LIQUID_TITLEBAR_HEIGHT}else{crate::rail::TITLEBAR_HEIGHT};
    let height=titlebar_height(s)*zoom;
    let (x,y)=if liquid(s){LIQUID_LIGHTS}else{crate::WINDOW_CHROME.traffic_lights.expect("standard traffic lights")};
    // The glass panel's own inset grows with the view, so the lights keep their distance from its edge. Below 100% they
    // stay: the panel only moves away from them.
    let x=if liquid(s){x+GLASS_INSET*(zoom.max(1.0)-1.0)}else{x};
    rune::Titlebar::new(height).traffic_lights(x,y+(height-base)*0.5)
}

/// The native lights stay at fixed window-point width. The titlebar's
/// drawn leading seat is in content points, including the tool's four-point
/// clearance. Only enlarged/reduced Mac-chrome views need the extra seat.
pub(crate) fn zoomed_leading_seat(s:&State)->Option<f32> {
    let zoom=s.chrome_zoom.get();
    if zoom==1.0{return None;}
    let (x,_)=drawn_titlebar(s).traffic_lights_origin().expect("explicit light origin");
    let expected=(x+2.0*rune::Chrome::TRAFFIC_PITCH+rune::Chrome::TRAFFIC_LIGHT)/zoom;
    // mac::titlebar_inset uses AppKit's actual zoom button; Cx has
    // already divided by zoom. The projected receipt covers the one
    // frame before a Standard/Liquid move lands on the native shell.
    Some(expected.max(s.chrome_leading.get())+4.0/zoom)
}

/// The title bar the window takes while it is drawn in Liquid glass, its lights moved into the panel (mac-glass.ts:33
/// `LIQUID_LIGHTS`). None in any other look: the window's own, `standard_titlebar`, comes back with its lights where
/// the window was made with them (mac-glass.ts `apply`, `STANDARD_LIGHTS`).
pub(crate) fn liquid_titlebar(s: &State) -> Option<rune::Titlebar> {
    liquid(s).then(|| drawn_titlebar(s))
}

/// The title bar the main window is made with. It names no lights, so they stay where `WINDOW_CHROME` puts them; it is
/// there because Rune only moves the lights of a window that has one (`Cx::set_titlebar`).
pub(crate) fn standard_titlebar() -> rune::Titlebar {
    rune::Titlebar::new(crate::rail::TITLEBAR_HEIGHT)
}

pub(crate) const LIQUID_LIGHTS: (f32, f32) = (20.0, 18.0);
pub(crate) const LIQUID_TITLEBAR_HEIGHT: f32 = 50.0;
pub(crate) const LIQUID_RAIL_WIDTH: f32 = 82.0;

/// The sidebar's Standard width (tokens.css `--lc-sidebar-width: 268px`). Liquid glass draws it the inset wider, 276
/// (shell.css `[data-look='liquid'] { --lc-sidebar-width: 276px }`), in `sidebar_width`.
pub(crate) const SIDEBAR_WIDTH: f32 = 268.0;


// LIQUID GLASS (Electron 0.855: main/mac-glass.ts, renderer glassPanel.ts, shell.css `[data-look='liquid']`). On a Mac
// with macOS 26's glass, Settings > Appearance > Look puts the window on two of macOS's own glass views: the window's
// whole ground, and a floating panel under the sidebar, set in 8 points from the window's edges with its corners
// rounded. The sidebar, the title bar and the panes paint nothing; a smoked ground lies all round the panel (its spread
// shadow, which the native glass cuts out of its own interior), dark or light enough to read on over any desktop.

/// The panel's inset from the window's edges and its corner radius (glassPanel.ts GLASS_INSET, GLASS_RADIUS; shell.css
/// `--lc-liquid-inset`, `--lc-liquid-radius`).
pub(crate) const GLASS_INSET: f32 = 8.0;
pub(crate) const GLASS_RADIUS: f32 = crate::look::shape::WINDOW_GLASS_PANE;

#[cfg(test)]
/// Where the sidebar's glass panel goes, in points from the window's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GlassPanel {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

#[cfg(test)]
/// The panel for a sidebar `sidebar_width` wide in a window `window_height` tall (glassPanelFor): from the window's top
/// inset to its bottom inset, as wide as the sidebar less the inset, or none when there is no room for one.
pub(crate) fn glass_panel_for(sidebar_width: Option<f32>, window_height: f32) -> Option<GlassPanel> {
    let width = panel_width(sidebar_width?)?;
    let height = (window_height - 2.0 * GLASS_INSET).round();
    if window_height < 4.0 * GLASS_INSET || height < 2.0 * GLASS_INSET
        || !panel_is_sane(GLASS_INSET, GLASS_INSET, width, Some(height), GLASS_RADIUS)
    {
        return None;
    }
    Some(GlassPanel {
        x: GLASS_INSET,
        y: GLASS_INSET,
        width,
        height,
        radius: GLASS_RADIUS,
    })
}

// mac-glass.ts readGlassPanel rejects dimensions above 20,000 points and a radius above 200.
const PANEL_DIMENSION_MAX: f32 = 20_000.0;
const PANEL_RADIUS_MAX: f32 = 200.0;

/// Whether a panel may be asked of macOS (mac-glass.ts `readGlassPanel`): every number finite, none negative or huge,
/// and a size to draw. `height` is None where the panel is laid out as tall as its window. Its last row, a number sent
/// as a string, cannot be written here: these are numbers by type.
fn panel_is_sane(x: f32, y: f32, width: f32, height: Option<f32>, radius: f32) -> bool {
    // A range holds neither NaN nor an infinity.
    let within = |value: f32, most: f32| (0.0..=most).contains(&value);
    let size = |value: f32| within(value, PANEL_DIMENSION_MAX) && value != 0.0;
    within(x, PANEL_DIMENSION_MAX) && within(y, PANEL_DIMENSION_MAX) && size(width) && height.is_none_or(size)
        && within(radius, PANEL_RADIUS_MAX)
}

fn panel_width(sidebar_width: f32) -> Option<f32> {
    if sidebar_width < 2.0 * GLASS_INSET {
        return None;
    }
    let width = (sidebar_width - GLASS_INSET).round();
    (GLASS_INSET..=PANEL_DIMENSION_MAX).contains(&width).then_some(width)
}

/// Whether Liquid glass is offered (mac-glass.ts `offered`): only in the Mac's own window, and only where macOS has its
/// glass view (`NSGlassEffectView`, macOS 26); never in a headless run or off a Mac.
pub(crate) fn liquid_offered(os: &str, headless: bool, has_glass_view: bool) -> bool {
    os == "macos" && !headless && has_glass_view
}

/// Whether this Mac has macOS 26's glass view.
pub(crate) fn mac_has_glass_view() -> bool {
    #[cfg(target_os = "macos")]
    {
        objc2::runtime::AnyClass::get(c"NSGlassEffectView").is_some()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Asks macOS for the glass when Liquid is chosen. A refusal leaves the window as it was made, on the sidebar material
/// with its lights where they were, until the look is chosen again or the window is made again (mac-glass.ts:74-91
/// `apply`: an `attach` that fails or throws puts `setVibrancy('sidebar')` back and answers false).
pub(crate) fn attach_glass(s: &mut State) {
    s.glass_refused = s.mac_glass
        && draws_liquid(s.settings_panel.look, s.settings_panel.liquid_offered)
        && !glass_attaches();
}

#[cfg(test)]
thread_local! {
    /// macOS's answer in a test, on any computer and any thread: set it to refuse the glass view.
    pub(crate) static REFUSE_GLASS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn glass_attaches() -> bool {
    !REFUSE_GLASS.get()
}

/// Whether macOS makes its glass view now: mac-glass.mm:69-70, the one way `attach` fails in a live window. The view is
/// only a question; the ones the window shows are Rune's.
#[cfg(not(test))]
fn glass_attaches() -> bool {
    #[cfg(target_os = "macos")]
    {
        use objc2::{MainThreadMarker, msg_send, rc::Retained, runtime::{AnyClass, AnyObject}};
        use objc2_foundation::{NSPoint, NSRect, NSSize};
        // AppKit makes views on the main thread only, where the window's setup and presses run: no answer elsewhere.
        if MainThreadMarker::new().is_none() {
            return true;
        }
        let Some(class) = AnyClass::get(c"NSGlassEffectView") else { return false };
        let nowhere = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
        // SAFETY: NSView's own alloc and initWithFrame: on the main thread; `Retained` owns the view and drops it.
        unsafe {
            let alloc: *mut AnyObject = msg_send![class, alloc];
            let view: *mut AnyObject = msg_send![alloc, initWithFrame: nowhere];
            Retained::from_raw(view).is_some()
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// A window is drawn in Liquid glass only when it is chosen and offered (shared/appearance.ts drawsLiquid).
pub(crate) fn draws_liquid(look: LookChoice, offered: bool) -> bool {
    look == LookChoice::Liquid && offered
}

/// This window is drawn in Liquid glass now: it is on a Mac's glass, the look is chosen and offered, and macOS did not
/// refuse the glass.
pub(crate) fn liquid(s: &State) -> bool {
    s.mac_glass && !s.glass_refused && draws_liquid(s.settings_panel.look, s.settings_panel.liquid_offered)
}

/// The washes over the glass: the smoked ground all round the panel, the panel's own wash, and its rim
/// (`--lc-liquid-ground`, `--lc-liquid-panel`, `--lc-liquid-rim`), each theme its own.
pub(crate) fn liquid_washes(dark: bool) -> (Color, Color, Color) {
    if dark {
        (color("#0d0e0f").alpha(0.62), color("#0d0e0f").alpha(0.4), Color::WHITE.alpha(0.13))
    } else {
        (color("#faf9f6").alpha(0.62), Color::WHITE.alpha(0.38), Color::WHITE.alpha(0.55))
    }
}

/// `--lc-liquid-blur: blur(26px) saturate(1.7)` (shell.css:25403): the blur's radius in points and its saturation.
pub(crate) const LIQUID_BLUR: (f32, f32) = (26.0, 1.7);

/// `--lc-liquid-float` (shell.css:25402,25423): the tint over the blur of whatever floats.
pub(crate) fn liquid_float(dark: bool) -> Color {
    if dark { color("#1e2122").alpha(0.68) } else { color("#fcfbf9").alpha(0.74) }
}

/// The in-window glass of raised surfaces, not a blur of the desktop.
pub(crate) fn frosted_surface(s: &State, dark: bool, surface: El) -> El {
    if !liquid(s) { return surface; }
    // shell.css:25494–25509. The rule outweighs each float's own `:hover` and `:focus-within` ground and edge.
    surface.fill(liquid_float(dark)).border(1.0, liquid_washes(dark).2).backdrop_blur_saturated(LIQUID_BLUR.0, LIQUID_BLUR.1)
}

/// A strip that stays put while the page scrolls beneath it: the window's own ground, and in Liquid glass, where that is
/// clear, the frost of whatever floats, so nothing under it reads through its words. A KNOWN DIFFERENCE: Electron's
/// `.lc-compare__head` is `background: var(--lc-bg-window)` (shell.css:14880-14889), transparent in Liquid (25404).
pub(crate) fn kept_over_the_scroll(s: &State, l: &Look, strip: El) -> El {
    if !liquid(s) { return strip.fill(l.c("bg-window")); }
    strip.fill(liquid_float(l.dark)).backdrop_blur_saturated(LIQUID_BLUR.0, LIQUID_BLUR.1)
}

/// The look a dialog is drawn in: in Liquid glass its strips, fields and buttons let the frost through
/// (shell.css:25407-25415,25425-25433); in any other look, the ordinary one.
pub(crate) fn dialog_look(s: &State, dark: bool) -> Look {
    if liquid(s) { Look::on_glass(dark, Glass::Page) } else { Look::new(dark) }
}

/// The look the sidebar, the rail and its card are drawn in: in Liquid glass their quiet words and icons are a step
/// stronger (shell.css:25478-25482); in any other look, the ordinary one.
pub(crate) fn sidebar_look(s: &State, dark: bool) -> Look {
    if liquid(s) { Look::on_glass(dark, Glass::Sidebar) } else { Look::new(dark) }
}

/// The palette of this window's page: in Liquid glass its grounds are washes over the glass, and every screen that asks
/// `Look::of` it reads the sheet's Liquid tokens; in any other look, the ordinary one.
pub(crate) fn page_palette(s: &State, dark: bool) -> Palette {
    let p = Palette::new(dark);
    if liquid(s) { p.on_glass() } else { p }
}

/// The sidebar's palette, its quiet words as `sidebar_look`'s (shell.css:25481 `--lc-text-muted: var(--lc-text-secondary)`).
pub(crate) fn sidebar_palette(s: &State, dark: bool) -> Palette {
    let p = page_palette(s, dark);
    if liquid(s) { Palette { muted: p.secondary, ..p } } else { p }
}

/// The message box in Liquid glass (shell.css `:root[data-look='liquid'] .lc-composer__box`): a half-point rim in
/// `--lc-liquid-rim`, a one-point inset shine along its top in `--lc-liquid-rim-top`, and `0 10px 30px` of shadow at
/// 22% black under it, and the thread blurred behind it (shell.css:25513-25517 `backdrop-filter: var(--lc-liquid-blur)`).
/// Its own see-through colour stays as it is. Under the pointer the rim is `--lc-border-hover` (25519-25521), and that
/// rule's shadow takes the place of Standard's hairline (8710-8712). Any other look leaves the box as it is.
///
/// A KNOWN DIFFERENCE: the focus ring stays here and is lost in Electron. There it is a `box-shadow` of
/// `.lc-composer__box:focus-within` (8714-8733, weight 0,2,0), and `:root[data-look='liquid'] .lc-composer__box`
/// (25513-25517, weight 0,3,0) and its `:hover` (25519-25521, 0,4,0) set `box-shadow` too, so they win over it; the field
/// itself has `outline: none` (8772). Only forced colours still draw one (22195-22199, an outline). Nothing would then
/// tell a person on the keyboard that the box has the keys, which 8718-8720 says the ring is there for. So
/// `composer_box`'s ring is kept over the glass.
pub(crate) fn liquid_composer(s: &State, dark: bool, composer: El) -> El {
    if !liquid(s) {
        return composer;
    }
    let (_, _, rim) = liquid_washes(dark);
    let rim = if s.composer_hover { Look::new(dark).c("border-hover") } else { rim };
    composer
        .hover_outline(1.0, Color::TRANSPARENT)
        .on_hover_change(|s: &mut State, over, _| s.composer_hover = over)
        .backdrop_blur_saturated(LIQUID_BLUR.0, LIQUID_BLUR.1)
        .box_shadow(rune::Shadow { spread: LIQUID_COMPOSER_RIM, color: rim, inset: true, ..Default::default() })
        .box_shadow(rune::Shadow { y: 1.0, color: liquid_rim_top(dark), inset: true, ..Default::default() })
        .box_shadow(rune::Shadow { y: 10.0, blur: 30.0, color: Color::BLACK.alpha(0.22), ..Default::default() })
}

/// The composer's liquid rim, in points (`inset 0 0 0 0.5px`).
pub(crate) const LIQUID_COMPOSER_RIM: f32 = 0.5;

/// `--lc-liquid-rim-top`: the inset shine above a liquid surface's rim.
pub(crate) fn liquid_rim_top(dark: bool) -> Color {
    Color::WHITE.alpha(if dark { 0.20 } else { 0.85 })
}

/// The sidebar's glass panel, under everything else in the window, for a sidebar (or rail) `sidebar_width` wide; none
/// unless the window is drawn in Liquid glass.
pub(crate) fn liquid_panel(s: &State, p: &Palette, sidebar_width: f32) -> Option<El> {
    if !liquid(s) {
        return None;
    }
    let width = panel_width(sidebar_width)?;
    if !panel_is_sane(GLASS_INSET, GLASS_INSET, width, None, GLASS_RADIUS) {
        return None;
    }
    let (ground, wash, rim) = liquid_washes(p.dark);
    let top_rim = liquid_rim_top(p.dark);
    Some(
        el().key("liquid-panel-frame")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .padding(GLASS_INSET)
            .a11y_hidden()
            .child(
                el().key("liquid-panel")
                    .w(width)
                    .h_full()
                    .radius(GLASS_RADIUS)
                    .system_material(SystemMaterial::Glass)
                    // The smoked ground, everywhere but the panel: the native glass cuts its own interior out of it.
                    .box_shadow(rune::Shadow { spread: 4000.0, color: ground, ..Default::default() })
                    .child(
                        el().key("liquid-panel-wash").w_full().h_full()
                            .radius(GLASS_RADIUS).fill(wash).border(0.5, rim).clip_rounded(GLASS_RADIUS)
                            // The one-point inset shine above the regular rim (shell.css --lc-liquid-rim-top).
                            .child(el().key("liquid-panel-top-rim").absolute(0.0, 0.0).w_full().h(1.0).fill(top_rim)),
                    ),
            ),
    )
}

#[cfg(test)]
#[path = "window_glass_tests.rs"]
mod window_glass_tests;
#[cfg(test)]
#[path = "liquid_glass_tests.rs"]
mod liquid_glass_tests;

#[cfg(test)]
#[path = "the_sidebar_is_electrons_width_tests.rs"]
mod the_sidebar_is_electrons_width_tests;

#[cfg(test)]
#[path="job248_traffic_lights_tests.rs"]
mod job248_traffic_lights_tests;
