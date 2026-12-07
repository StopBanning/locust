//! Big Brother M15: in a narrow window (760 wide) the Stop button's beam ring was cut at its right edge by a pixel or
//! two. Electron's ring is the Beam wrapper round the 40-point Stop disc (`.lc-stopbeam`, shell.css:5435-5448;
//! `look::stop_beam`, 1.5 points outside the disc), whole on every side. In Rust each wedge reached half a point past the
//! ring and leaned on the ring's rounded clip to cut the arc; at 760 wide the ring stands on a half point
//! (686.5), where that clip, snapped to whole pixels, sat off the arc. Now the arc ends at the ring itself, inside a
//! canvas a point larger, and nothing clips it. In the real window.
use super::*;
use crate::look::stop_beam::{wedge_points, CANVAS_SIZE, RING_SIZE, SLACK, STEPS};

fn window(width: f32, scale: f32) -> rune::Runtime<State> {
    let mut s = State::default();
    crate::scenes::thread_rich_scene(&mut s);
    let mut rt = rune::Runtime::new(s, crate::view, (width, 800.0), rune::Env::new(true, scale));
    for _ in 0..10 {
        rt.frame(0.05);
    }
    rt
}

fn inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] && inner[1] >= outer[1] && inner[0] + inner[2] <= outer[0] + outer[2] && inner[1] + inner[3] <= outer[1] + outer[3]
}

// case: `.lc-stopbeam` (shell.css:5435-5448) round the Stop disc, at 760 wide: the stop ring's rect is inside the window
// and inside the message box, nothing clips the ring or any wedge of it, and every wedge's arc ends at the ring's own
// 21.5 points with its canvas a point beyond, so no box snapped to whole pixels at 1x or 2x can shave it.
#[test]
fn the_stop_rings_rect_is_inside_the_window_at_760_wide() {
    for scale in [1.0, 2.0] {
        let rt = window(760.0, scale);
        let all = rt.elements();
        let find = |key: &str| all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
        let ring = find("stop-beam-light");
        let stop = find("send");
        assert!(inside(ring.rect, [0.0, 0.0, 760.0, 800.0]), "scale {scale}: the ring {:?} is inside the window", ring.rect);
        assert!(inside(ring.rect, find("composer-box").rect), "scale {scale}: and inside the message box");
        assert_eq!(ring.visible, ring.rect, "scale {scale}: nothing round it clips the ring");
        assert!((stop.rect[0] - ring.rect[0] - 1.5).abs() < 1e-3, "scale {scale}: 1.5 points outside the disc");
        let wedges: Vec<_> = all.iter().filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("stop-beam-wedge-"))).collect();
        assert_eq!(wedges.len(), STEPS);
        for w in &wedges {
            assert_eq!(w.visible, w.rect, "scale {scale}: nothing clips {:?}", w.key);
            assert!(inside(w.rect, [0.0, 0.0, 760.0, 800.0]), "scale {scale}: {:?} is inside the window", w.key);
            assert!((w.rect[2] - CANVAS_SIZE).abs() < 1e-3 && (w.rect[0] - (ring.rect[0] - SLACK)).abs() < 1e-3, "{:?}: {:?}", w.key, w.rect);
        }
    }
    let c = CANVAS_SIZE / 2.0;
    for k in 0..STEPS {
        for [x, y] in wedge_points(CANVAS_SIZE, k) {
            let r = ((x - c).powi(2) + (y - c).powi(2)).sqrt();
            assert!(r <= RING_SIZE / 2.0 + 1e-3, "wedge {k} ends at the ring's 21.5 points, not {r}");
            assert!(c - r >= 0.5, "wedge {k} keeps half a point or more inside its canvas: {}", c - r);
        }
    }
}
