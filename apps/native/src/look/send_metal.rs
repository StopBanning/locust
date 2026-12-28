//! The send button's metal, as Electron's `MetalSend` shows it (MetalSend.tsx, `<MetalFx variant="circle">`): a polished
//! ring around the 40-point disc, still at rest and alive while the pointer is on it, in the metal and strength chosen
//! in Settings > Send button. "Off" draws the plain button.
//!
//! Not redrawn: these are metal-fx's own frames. metal-fx 2.0.10 (MIT), the library Electron mounts, was rendered in
//! headless Chromium at 2x around an empty 40px button for every theme, metal and strength (Big Brother, 4 Dec 2026;
//! tools in ~/work/scratch/metal-bake). Each set is the still frame Electron shows with no pointer and a seamless
//! 90-frame hover loop at the library's own 15 fps, played here on the window's clock the way the orbs turn
//! (`look::orb::tick`): one image, redrawn in place, so the view is never rebuilt to move it.
//!
//! Every frame is 96 points with the 40-point button centred: the halo reaches past the disc. The ring is the disc's
//! outer 2 points and the disc inside it is part of the frame, so the button draws over it without a fill of its own.
//! Not baked (KNOWN-DIFFERENCES): metal-fx's cursor bend and proximity light, which follow the pointer.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use rune::{El, Pixels, el};

use super::controls::SEND_SIZE;

/// metal-fx composites at 15 frames a second.
pub const FPS: f64 = crate::look::motion::SEND_METAL_FRAME_FPS;
/// Frames in each hover loop (6 s at 15 fps, the join crossfaded).
pub const LOOP_FRAMES: usize = 90;
/// A frame's side in points; 192 pixels at 2x.
pub const FRAME_PT: f32 = 96.0;
/// How far the frame reaches past the 40-point button on each side.
pub const REACH_PT: f32 = (FRAME_PT - SEND_SIZE) / 2.0;
/// Frames the halo takes to fade back to the still frame when the metal falls asleep: Electron eases the glow out over
/// ~240 ms, then freezes (MetalSend.tsx, `glowGain` to 0).
pub const FADE_FRAMES: i64 = crate::look::motion::SEND_METAL_FADE_FRAMES;
const CELL: usize = 192;
const COLUMNS: usize = 10;

macro_rules! set {
    ($theme:literal, $name:literal) => {
        (
            concat!($theme, "/", $name),
            include_bytes!(concat!("../../assets/metal/", $theme, "/", $name, "/rest.webp")).as_slice(),
            include_bytes!(concat!("../../assets/metal/", $theme, "/", $name, "/sheet.webp")).as_slice(),
        )
    };
}

/// Every baked set: its key, the still frame and the hover loop's sheet (10 x 9 cells of 192 pixels, row by row).
const SETS: [(&str, &[u8], &[u8]); 18] = [
    set!("dark", "silver-subtle"),
    set!("dark", "silver-standard"),
    set!("dark", "silver-strong"),
    set!("dark", "gold-subtle"),
    set!("dark", "gold-standard"),
    set!("dark", "gold-strong"),
    set!("dark", "chromatic-subtle"),
    set!("dark", "chromatic-standard"),
    set!("dark", "chromatic-strong"),
    set!("light", "silver-subtle"),
    set!("light", "silver-standard"),
    set!("light", "silver-strong"),
    set!("light", "gold-subtle"),
    set!("light", "gold-standard"),
    set!("light", "gold-strong"),
    set!("light", "chromatic-subtle"),
    set!("light", "chromatic-standard"),
    set!("light", "chromatic-strong"),
];

/// Settings > Send button's metal as a set name: nothing for "off"; anything unknown is silver, as `MetalSend`'s
/// default `preset = 'silver'`.
pub fn preset(metal: &str) -> Option<&'static str> {
    match metal {
        "off" => None,
        "gold" => Some("gold"),
        "chromatic" => Some("chromatic"),
        _ => Some("silver"),
    }
}

/// metal.ts `METAL_STRENGTHS` names (subtle 0.35, standard 0.55, strong 0.8); anything unknown is standard.
pub fn strength(strength: &str) -> &'static str {
    match strength {
        "subtle" => "subtle",
        "strong" => "strong",
        _ => "standard",
    }
}

/// The baked set the settings pick, as `theme/metal-strength`, or nothing when the metal is off.
pub fn set_key(metal: &str, strength_name: &str, dark: bool) -> Option<String> {
    let theme = if dark { "dark" } else { "light" };
    Some(format!("{theme}/{}-{}", preset(metal)?, strength(strength_name)))
}

/// Whether the metal is moving: motion is "always", or Send can be pressed and the pointer or keyboard focus is on it
/// (MetalSend's `awake = hover || focused`; a disabled button hears neither); never under reduced motion.
pub fn awake(s: &crate::State) -> bool {
    let settings = &s.settings_panel.settings;
    let can_wake = METAL.with(|m| m.borrow().shown.as_ref().is_some_and(|shown| shown.can_wake));
    preset(&settings.metal).is_some()
        && !s.reduced_motion.get()
        && (settings.metal_motion == "always" || (can_wake && (s.send_metal_awake || s.send_metal_focused)))
}

fn decode(bytes: &[u8]) -> image::RgbaImage {
    image::load_from_memory_with_format(bytes, image::ImageFormat::WebP).expect("baked metal frame").to_rgba8()
}

/// One set, decoded when first shown; its loop only when it first moves.
struct Decoded {
    rest: Rc<Vec<u8>>,
    sheet: &'static [u8],
    frames: Option<Rc<Vec<Vec<u8>>>>,
}

impl Decoded {
    fn frames(&mut self) -> Rc<Vec<Vec<u8>>> {
        if let Some(frames) = &self.frames {
            return frames.clone();
        }
        let sheet = decode(self.sheet);
        let frames: Vec<Vec<u8>> = (0..LOOP_FRAMES)
            .map(|i| {
                let (cx, cy) = ((i % COLUMNS) * CELL, (i / COLUMNS) * CELL);
                let mut rgba = Vec::with_capacity(CELL * CELL * 4);
                for y in 0..CELL {
                    let start = ((cy + y) * sheet.width() as usize + cx) * 4;
                    rgba.extend_from_slice(&sheet.as_raw()[start..start + CELL * 4]);
                }
                rgba
            })
            .collect();
        let frames = Rc::new(frames);
        self.frames = Some(frames.clone());
        frames
    }
}

/// The set on screen, the frame it holds (`None` = the still frame), whether Send can wake it, and a fade under way: the
/// loop frame it fades from and the clock step it started on.
struct Shown {
    key: String,
    pixels: Pixels,
    frame: Option<usize>,
    can_wake: bool,
    fade: Option<(Vec<u8>, i64)>,
}

#[derive(Default)]
struct Metal {
    decoded: HashMap<&'static str, Decoded>,
    shown: Option<Shown>,
}

thread_local! {
    static METAL: RefCell<Metal> = RefCell::new(Metal::default());
}

impl Metal {
    fn decoded(&mut self, key: &str) -> Option<&mut Decoded> {
        let (name, rest, sheet) = SETS.iter().find(|(name, ..)| *name == key)?;
        Some(self.decoded.entry(name).or_insert_with(|| {
            Decoded { rest: Rc::new(decode(rest).into_raw()), sheet, frames: None }
        }))
    }
}

/// The metal frame behind a 40-point Send, pinned so the button sits in its centre, or nothing when the metal is off.
/// The image is the one `tick` redraws: a new set starts on its still frame.
/// `can_wake`: Send can be pressed, so pointing at it or focusing it wakes the metal.
pub fn ring(metal: &str, strength_name: &str, dark: bool, can_wake: bool) -> Option<El> {
    let key = set_key(metal, strength_name, dark)?;
    let (name, ..) = SETS.iter().find(|(name, ..)| *name == key)?;
    let pixels = METAL.with(|m| {
        let mut m = m.borrow_mut();
        if let Some(shown) = m.shown.as_mut().filter(|shown| shown.key == key) {
            shown.can_wake = can_wake;
            return Some(shown.pixels.clone());
        }
        let rest = m.decoded(&key)?.rest.clone();
        let pixels = Pixels::new();
        pixels.set(CELL as u32, CELL as u32, rest.as_ref().clone());
        m.shown = Some(Shown { key: key.clone(), pixels: pixels.clone(), frame: None, can_wake, fade: None });
        Some(pixels)
    })?;
    Some(
        el().key("send-metal")
            .trace_name("send-metal")
            .trace_namespace("send-metal", name)
            .pin(Some(-REACH_PT), Some(-REACH_PT), None, None)
            .w(FRAME_PT)
            .h(FRAME_PT)
            .pixels(&pixels)
            .a11y_hidden(),
    )
}

/// Send is not wearing the metal (Stop, Queue, a running turn, "off"): nothing left to turn.
pub fn forget() {
    METAL.with(|m| m.borrow_mut().shown = None);
}

/// Steps the metal on the window's clock: while it is awake, the loop frame for `now`, and when the next one is due;
/// once it sleeps, a `FADE_FRAMES` fade from the last loop frame to the still frame, then no wake (nothing moves at rest).
pub fn tick(s: &crate::State, now: f64) -> Option<Duration> {
    let moving = awake(s);
    let step = crate::working_shimmer::grid_step(now.max(0.0), FPS);
    let next = Some(Duration::from_secs_f64(1.0 / FPS));
    METAL.with(|m| {
        let mut m = m.borrow_mut();
        let Metal { decoded, shown } = &mut *m;
        let shown = shown.as_mut()?;
        // Stop or a different page can remove the ring without calling
        // `forget`. A kept image isn't a mounted one.
        if !shown.pixels.is_mounted() { return None; }
        let set = decoded.get_mut(shown.key.as_str())?;
        if moving {
            shown.fade = None;
            let i = step.rem_euclid(LOOP_FRAMES as i64) as usize;
            if shown.frame != Some(i) {
                shown.pixels.set(CELL as u32, CELL as u32, set.frames()[i].clone());
                shown.frame = Some(i);
            }
            return next;
        }
        if let Some(i) = shown.frame.take() {
            shown.fade = Some((set.frames()[i].clone(), step));
        }
        // Reduced motion: straight to the still frame, no fade.
        if s.reduced_motion.get() && shown.fade.take().is_some() {
            shown.pixels.set(CELL as u32, CELL as u32, set.rest.as_ref().clone());
            return None;
        }
        let (from, start) = shown.fade.as_ref()?;
        let done = step - start + 1;
        if done >= FADE_FRAMES {
            shown.pixels.set(CELL as u32, CELL as u32, set.rest.as_ref().clone());
            shown.fade = None;
            return None;
        }
        let k = done as f32 / FADE_FRAMES as f32;
        let rgba = from.iter().zip(set.rest.iter()).map(|(a, b)| (*a as f32 + (*b as f32 - *a as f32) * k).round() as u8).collect();
        shown.pixels.set(CELL as u32, CELL as u32, rgba);
        next
    })
}

/// How far a fade to the still frame has gone, in frames, for the window's own tests.
#[cfg(test)]
pub(crate) fn fading(now: f64) -> Option<i64> {
    let step = crate::working_shimmer::grid_step(now.max(0.0), FPS);
    METAL.with(|m| m.borrow().shown.as_ref().and_then(|s| s.fade.as_ref().map(|(_, start)| step - start + 1)))
}

/// The set on screen and its frame (`None` = still), for the window's own tests.
#[cfg(test)]
pub(crate) fn shown() -> Option<(String, Option<usize>)> {
    METAL.with(|m| m.borrow().shown.as_ref().map(|s| (s.key.clone(), s.frame)))
}

#[cfg(test)]
#[path = "send_metal_tests.rs"]
mod tests;
