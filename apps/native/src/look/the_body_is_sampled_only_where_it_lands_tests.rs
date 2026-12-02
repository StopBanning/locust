//! THE BODY IS SAMPLED ONLY WHERE IT LANDS: the warp skips the empty ground of its overscanned square, and draws every
//! pose exactly as sampling the whole square does (the buddy's ghost moves its big lit body at 30 steps a second).

use super::*;
use crate::look::bot_stage::BotSnapshot;
use locust_core::bot_rig::{rest_pose, BotAvatarPose, BotAvatarState};

fn snap_at(yaw: f64, pitch: f64, roll: f64, x: f64, y: f64, sx: f64, sy: f64, hop: bool) -> BotSnapshot {
    let mut snap = still_snapshot(true, true);
    snap.pose = BotAvatarPose { yaw, pitch, roll, x, y, sx, sy, ..rest_pose(BotAvatarState::Default) };
    snap.hop = hop;
    snap
}

#[test]
fn every_pose_is_drawn_exactly_as_the_whole_square_draws_it() {
    let poses = [
        snap_at(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, false),
        snap_at(0.35, -0.12, 0.08, 3.0, -6.0, 1.0, 1.0, false),
        snap_at(-0.4, 0.2, -0.15, -4.0, 2.0, 1.12, 0.86, false),
        snap_at(0.1, 0.05, 0.3, 8.0, -12.0, 0.9, 1.1, true),
        snap_at(0.6, 0.3, 0.0, 0.0, 0.0, 1.0, 1.0, false),
    ];
    for (i, snap) in poses.iter().enumerate() {
        for size in [56.0, 96.0] {
            let spec = BotDrawSpec { shape: "ghost", face: BotFace::Eyes, hue: "pearl", size, light_theme: false, presence: None, ring: false, snap };
            let lit = lit_body_for(&spec, BODY_SCALE);
            let vt = view_of(&spec);
            let count = |only: bool| {
                SAMPLES.store(0, std::sync::atomic::Ordering::Relaxed);
                let frame = warp_body_within(&lit, &vt, BODY_SCALE, true, only);
                (frame, SAMPLES.load(std::sync::atomic::Ordering::Relaxed))
            };
            let (boxed, boxed_samples) = count(true);
            let (whole, whole_samples) = count(false);
            assert!(boxed_samples * 2 < whole_samples, "pose {i} at {size}: {boxed_samples} of {whole_samples} samples");
            assert_eq!(boxed.side, whole.side);
            let drawn = whole.rgba.chunks(4).filter(|px| px[3] > 0).count();
            assert!(drawn > 1000, "pose {i} at {size}: the body is drawn ({drawn} px)");
            let differ = boxed.rgba.chunks(4).zip(whole.rgba.chunks(4)).filter(|(a, b)| a != b).count();
            assert_eq!(differ, 0, "pose {i} at {size}: {differ} pixels differ from the whole square's");
        }
    }
}

#[test]
fn the_turn_worked_out_once_lands_every_pixel_where_the_per_pixel_turn_did() {
    for snap in [
        snap_at(0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, false),
        snap_at(0.35, -0.12, 0.08, 3.0, -6.0, 1.0, 1.0, true),
        snap_at(-1.3, 1.1, -0.9, -4.0, 2.0, 1.12, 0.86, false),
    ] {
        let spec = BotDrawSpec { shape: "ghost", face: BotFace::Eyes, hue: "pearl", size: 96.0, light_theme: false, presence: None, ring: false, snap: &snap };
        let vt = view_of(&spec);
        let um = vt.unmapper();
        for (nx, ny, z) in [(0.0, 0.0, 0.0), (50.0, 50.0, -2.1), (-20.0, 120.0, -4.2), (77.7, 13.3, 0.0)] {
            let (a, b) = (vt.unmap(nx, ny, z), um.at(nx, ny, z));
            assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "{a:?} vs {b:?} at {nx},{ny},{z}");
        }
    }
}
