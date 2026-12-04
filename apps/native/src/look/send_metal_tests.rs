//! The send metal's sets, read against Electron's own sources: the metals Settings offers (MetalSend.tsx's `preset`),
//! the strengths (metal.ts `METAL_STRENGTHS`), "off means no shader at all" (MetalSend.tsx:272), and the baked frames'
//! own geometry (~/work/scratch/metal-frames/README.md: 192-pixel cells, 10 x 9, 90 frames).
use super::*;

const METAL_TS: &str = include_str!("../../../desktop/src/renderer/src/metal.ts");

#[test]
fn each_strength_is_one_metal_ts_names() {
    let table = METAL_TS.split("METAL_STRENGTHS").nth(1).expect("METAL_STRENGTHS in metal.ts");
    for name in ["subtle", "standard", "strong"] {
        assert!(table.lines().any(|l| l.trim_start().starts_with(&format!("{name}:"))), "{name} in metal.ts");
        assert_eq!(strength(name), name);
    }
    assert_eq!(strength("something new"), "standard", "unknown reads standard");
}

// Big Brother's test (1): every theme, metal and strength picks a set of its own, and every set is baked in.
#[test]
fn each_setting_picks_its_own_baked_set() {
    let mut keys = Vec::new();
    for dark in [true, false] {
        for metal in ["silver", "gold", "chromatic"] {
            for name in ["subtle", "standard", "strong"] {
                let key = set_key(metal, name, dark).expect("a metal draws");
                let (_, rest, sheet) = SETS.iter().find(|(k, ..)| *k == key).unwrap_or_else(|| panic!("{key} baked"));
                assert!(!rest.is_empty() && !sheet.is_empty(), "{key}");
                keys.push((key, *sheet));
            }
        }
    }
    assert_eq!(keys.len(), SETS.len());
    for (i, (a, sa)) in keys.iter().enumerate() {
        for (b, sb) in &keys[i + 1..] {
            assert_ne!(a, b);
            assert_ne!(sa, sb, "{a} and {b} share a sheet");
        }
    }
    assert_eq!(set_key("a metal from a newer version", "?", true).as_deref(), Some("dark/silver-standard"), "MetalSend's default");
}

// Big Brother's test (3): "off" mounts nothing (MetalSend.tsx:272 returns the plain <button>).
#[test]
fn off_draws_no_metal() {
    assert!(set_key("off", "standard", true).is_none());
    assert!(ring("off", "standard", true, true).is_none());
    assert!(ring("gold", "standard", false, true).is_some());
}

#[test]
fn every_still_frame_is_a_whole_cell_and_the_loop_cuts_into_ninety() {
    for (key, rest, _) in SETS.iter() {
        let still = decode(rest);
        assert_eq!((still.width(), still.height()), (CELL as u32, CELL as u32), "{key}");
    }
    let (_, rest, sheet) = SETS[0];
    let mut set = Decoded { rest: Rc::new(decode(rest).into_raw()), sheet, frames: None };
    let frames = set.frames();
    assert_eq!(frames.len(), LOOP_FRAMES);
    assert!(frames.iter().all(|f| f.len() == CELL * CELL * 4));
    assert_ne!(frames[0], frames[45], "the loop moves");
    assert_eq!(FRAME_PT, CELL as f32 / 2.0, "2x frames");
}
