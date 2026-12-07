//! A disclosure opens inside its own drawn rect (Big Brother, 6 Dec, M5): the thread's "Checking the fixture" step line
//! (the `thread-rich` scene, the live turn Big Brother watched) opens over about 170 ms while the live row under it
//! glides down. Its opened rows land in their places at once, so for the first frames they drew across that live row.
//! Clipped to the height the step has reached (`opens_inside`), they show only as far as it has grown.
//!
//! Electron's `.lc-steps` opens in one frame, with no height in between to clip; the glide is Rune's.
use super::*;
use rune::{Env, Runtime};

const STEP: f64 = 1.0 / 60.0;
const GROUP: &str = "synthetic-ledger/group/thought:3";
/// The rows the step opens onto, by the words they draw: the thought's words, the command's line, the helper's line.
const OPENED: [&str; 3] = ["Compare the synthetic input with the expected result.", "Check the fixture", "Review the fixture"];
const LIVE: &str = "live-step-label";

fn window(dark: bool) -> Runtime<State> {
    window_with(dark, true)
}

/// The scene with its turn still live (the row under the step is the live line), or finished.
fn window_with(dark: bool, live: bool) -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::thread_rich_scene(&mut s);
    s.appearance = Some(dark);
    if !live {
        s.own_turn = None;
        if let Some(pane) = s.ledger.as_mut() {
            pane.snapshot.live = None;
        }
    }
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    let mut rt = Runtime::with_text(s, crate::view, (1215.0, 800.0), Env::new(dark, 1.0), fonts);
    for _ in 0..30 {
        rt.frame(STEP);
    }
    rt
}

fn info(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("the window drew {key}"))
}

fn press_fold(rt: &mut Runtime<State>) {
    let r = info(rt, &format!("fold/{GROUP}")).rect;
    let (x, y) = (r[0] + 10.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(STEP);
    rt.pointer_up(x, y);
}

fn cut(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

/// The window-space rect (x0 y0 x1 y1, scale 1) each painted glyph of the opened rows shows through: its quad cut by
/// its own clip and by the clip of every layer it is drawn in (a row fading in draws in an opacity layer, which carries
/// the clip of what holds it).
fn opened_glyphs(rt: &Runtime<State>) -> Vec<[f32; 4]> {
    let boxes: Vec<[f32; 4]> = rt
        .elements()
        .into_iter()
        .filter(|e| e.text.as_deref().is_some_and(|t| OPENED.iter().any(|w| t.starts_with(w))))
        .map(|e| e.rect)
        .collect();
    // The live row's own glyphs, which can sit inside an opened row's final box while it slides past.
    let live: Vec<[f32; 4]> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.key.as_deref().is_some_and(|k| k.starts_with("live-step") || k.starts_with("thread-face-live")))
        .map(|e| e.rect)
        .collect();
    let inside = |b: &[f32; 4], x: f32, y: f32| x >= b[0] && x <= b[0] + b[2] && y >= b[1] && y <= b[1] + b[3];
    let mut layers: Vec<[f32; 4]> = Vec::new();
    let mut shown = Vec::new();
    for i in &rt.instances {
        let kind = i.params[1];
        if kind == rune::render::KIND_LAYER {
            layers.push(i.clip);
            continue;
        }
        if kind == rune::render::KIND_LAYER_END {
            layers.pop();
            continue;
        }
        if kind != rune::render::KIND_GLYPH || i.fill[3] <= 0.0 {
            continue;
        }
        let (cx, cy) = (i.rect[0] + i.rect[2] / 2.0, i.rect[1] + i.rect[3] / 2.0);
        if !boxes.iter().any(|b| inside(b, cx, cy)) || live.iter().any(|b| inside(b, cx, cy)) {
            continue;
        }
        let quad = [i.rect[0], i.rect[1], i.rect[0] + i.rect[2], i.rect[1] + i.rect[3]];
        let v = layers.iter().fold(cut(quad, i.clip), |v, c| cut(v, *c));
        if v[2] > v[0] && v[3] > v[1] {
            shown.push(v);
        }
    }
    shown
}

// case: tree rects frame by frame as "Checking the fixture" opens, in both themes. Every glyph of the opened rows shows
// only inside the step's drawn rect (let out by its 4 pt of room) as it grows; the live row under it moves down every
// frame, never stands still under them, and the step's top and the line's place do not move.
#[test]
fn the_opened_rows_stay_inside_the_growing_step_and_the_live_row_moves_down() {
    for dark in [true, false] {
        let mut rt = window(dark);
        let line = info(&rt, &format!("fold/{GROUP}")).rect;
        let closed = info(&rt, GROUP).rect;
        let mut live = info(&rt, LIVE).rect[1];
        press_fold(&mut rt);
        let (mut frames, mut cut) = (0, 0);
        loop {
            let moving = rt.frame(STEP);
            let clip = info(&rt, &format!("opens-inside/{GROUP}")).rect;
            let bottom = clip[1] + clip[3];
            let glyphs = opened_glyphs(&rt);
            for g in &glyphs {
                assert!(g[3] <= bottom + 0.5, "dark {dark}, frame {frames}: an opened row shows at {g:?}, past the step's bottom {bottom}");
            }
            let now = info(&rt, LIVE).rect[1];
            if frames < 6 {
                assert!(now > live, "dark {dark}, frame {frames}: the live row moves down ({live} to {now})");
                cut += usize::from(info(&rt, GROUP).rect[3] < info(&rt, GROUP).target[3] - 1.0);
            }
            assert!(now >= live, "dark {dark}, frame {frames}: the live row never moves back up");
            assert!(now >= bottom, "dark {dark}, frame {frames}: the live row {now} is never under the step (bottom {bottom})");
            live = now;
            assert_eq!(info(&rt, &format!("fold/{GROUP}")).rect, line, "dark {dark}: the line stays put");
            assert_eq!(info(&rt, GROUP).rect[1], closed[1], "dark {dark}: the step's top stays put");
            frames += 1;
            if !moving {
                break;
            }
            assert!(frames < 60, "dark {dark}: still opening after a second");
        }
        assert!(cut >= 3, "dark {dark}: the step was still growing for its first frames ({cut})");
        assert!(frames >= 6, "dark {dark}: it opened over frames, not at once ({frames})");
        let open = info(&rt, GROUP).rect;
        assert!(open[3] > closed[3] + 60.0, "dark {dark}: opened onto its rows: {closed:?} to {open:?}");
        assert!(!opened_glyphs(&rt).is_empty(), "dark {dark}: the opened rows draw once open");
    }
}

// case: shutting it again is the same motion backwards: the leaving rows fade inside the shrinking step, never across
// the live row coming back up.
#[test]
fn shutting_the_step_keeps_its_leaving_rows_inside_it() {
    let mut rt = window(true);
    press_fold(&mut rt);
    while rt.frame(STEP) {}
    press_fold(&mut rt);
    for frame in 0..60 {
        let moving = rt.frame(STEP);
        let clip = info(&rt, &format!("opens-inside/{GROUP}")).rect;
        let bottom = clip[1] + clip[3];
        // Leaving rows are exiting elements: find them among every element, not only those staying.
        for g in opened_glyphs(&rt) {
            assert!(g[3] <= bottom + 0.5, "frame {frame}: a leaving row shows at {g:?}, past the step's bottom {bottom}");
        }
        assert!(info(&rt, LIVE).rect[1] >= bottom, "frame {frame}: the live row is never under the step");
        if !moving {
            return;
        }
    }
    panic!("still shutting after a second");
}

// case: the window draws nothing at rest. With the turn finished (a live turn's orb and clock keep drawing), opening
// asks for frames only until the step, and the thread following its bottom as it grows (about 0.7 s), have landed,
// and none after; the same for shutting.
#[test]
fn no_frame_is_asked_for_once_the_step_has_opened_or_shut() {
    let mut rt = window_with(true, false);
    assert!(!rt.frame(STEP), "at rest before the press");
    for what in ["opening", "shutting"] {
        press_fold(&mut rt);
        let mut t = 0.0;
        while rt.frame(STEP) {
            t += STEP;
            assert!(t < 1.0, "{what}: still asking for frames at {t:.2} s");
        }
        assert!(t > 0.1, "{what}: it moved over frames ({t:.2} s)");
        // The plan's pulsing dot and the title bar's working dot keep their own wakes; between them, nothing draws.
        for _ in 0..30 {
            assert!(!rt.frame(STEP), "{what}: at rest once landed");
        }
    }
}



// case: a step that is only a thought's headline (a static line, nothing to open) sits in the same clip as a step
// that opens, so a live step that later gains a row opens in place inside its own rect instead of swapping shape.
#[test]
fn a_headline_only_step_is_drawn_inside_its_own_clip_too() {
    let items = vec![ledger::Item::Thought { id: "th1".into(), text: "**Waiting for script output**".into(), duration_ms: None }];
    let key = format!("conv/group/{}", activity_id(&items[0]));
    let mut rt = rune::Runtime::new(
        (State::default(), items),
        |(s, items), _| activity_group(items, &Palette::new(true), s, "conv"),
        (600.0, 200.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let all = rt.elements();
    let clip = all.iter().find(|e| e.key.as_deref() == Some(format!("opens-inside/{key}").as_str())).expect("the static step has its clip");
    let line = all.iter().find(|e| e.key.as_deref() == Some(format!("fold/{key}").as_str())).expect("the static line");
    let (c, l) = (clip.rect, line.rect);
    assert!(l[0] >= c[0] && l[1] >= c[1] && l[0] + l[2] <= c[0] + c[2] + 0.5 && l[1] + l[3] <= c[1] + c[3] + 0.5, "{l:?} inside {c:?}");
}
