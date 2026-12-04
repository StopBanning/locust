//! The send ring's numbers, read from Electron's own sources: the metals Settings offers (MetalSend.tsx's `preset`),
//! the strengths (metal.ts `METAL_STRENGTHS`) and "off means no shader at all" (MetalSend.tsx:272).
use super::*;

const METAL_TS: &str = include_str!("../../../desktop/src/renderer/src/metal.ts");

fn electron_strength(name: &str) -> f32 {
    let table = METAL_TS.split("METAL_STRENGTHS").nth(1).expect("METAL_STRENGTHS in metal.ts");
    let line = table.lines().find(|l| l.trim_start().starts_with(&format!("{name}:"))).expect("strength line");
    line.split(':').nth(1).unwrap().trim().trim_end_matches(',').parse().unwrap()
}

#[test]
fn each_strength_is_metal_ts_own_number() {
    for name in ["subtle", "standard", "strong"] {
        assert_eq!(strength_value(name), electron_strength(name), "{name}");
    }
    assert_eq!(strength_value("something new"), electron_strength("standard"), "unknown reads standard");
}

#[test]
fn off_draws_no_ring_and_every_other_metal_draws_one() {
    // MetalSend.tsx:272: `if (preset === 'off' ...) return <button>` -- no shader mounted.
    assert!(ring("off", "standard", false, true).is_none());
    for metal in ["silver", "gold", "chromatic", "a metal from a newer version"] {
        assert!(ring(metal, "standard", false, true).is_some(), "{metal}");
    }
    assert_eq!(metal_index("silver"), metal_index("a metal from a newer version"), "MetalSend's default is silver");
    assert_ne!(metal_index("gold"), metal_index("silver"));
    assert_ne!(metal_index("chromatic"), metal_index("silver"));
}

#[test]
fn the_metal_flows_only_while_awake() {
    // MetalSend.tsx: `paused={motion === 'always' ? false : warm ? frozen : false}` -- still at rest, moving on hover.
    let (_, resting) = params([0.0, RING_WIDTH, 0.0, 0.55]);
    let (_, awake) = params([0.0, RING_WIDTH, 1.0, 0.55]);
    assert!(!resting);
    assert!(awake);
}

#[test]
fn each_metal_paints_its_own_colour_and_strength_lights_it() {
    let (silver, _) = params([0.0, RING_WIDTH, 0.0, 0.55]);
    let (gold, _) = params([1.0, RING_WIDTH, 0.0, 0.55]);
    let (chromatic, _) = params([2.0, RING_WIDTH, 0.0, 0.55]);
    assert_eq!(gold.tint, LiquidMetalParams::gold().tint);
    assert_ne!(silver.tint, gold.tint);
    assert!(chromatic.iridescence > silver.iridescence, "chromatic is the coloured one");
    let (subtle, _) = params([0.0, RING_WIDTH, 0.0, 0.35]);
    let (strong, _) = params([0.0, RING_WIDTH, 0.0, 0.8]);
    assert!(subtle.contrast < silver.contrast && silver.contrast < strong.contrast);
}

#[test]
fn a_light_theme_draws_the_paler_ring() {
    // metal-fx's `[data-theme='light']` ring is paler (Big Brother's light rest frames).
    let (dark, _) = params([0.0, RING_WIDTH, 0.0, 0.55]);
    let (light, _) = params([LIGHT, RING_WIDTH, 0.0, 0.55]);
    assert_eq!(light.tint, dark.tint, "the same metal");
    assert!(light.contrast < dark.contrast);
}
