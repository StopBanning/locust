//! `HelpLook::fade_in`: a tooltip a view draws in its own look fades in over the time given, as a web tooltip's
//! `opacity` transition does, from the moment its delay is due, asking for frames only while it fades. Without it the
//! tooltip shows whole at once, as Rune always drew it.
use rune::{col, el, Easing, Env, HelpLook, Runtime};

const STEP: f64 = 1.0 / 60.0;

fn window(fade: Option<f32>) -> Runtime<Option<f32>> {
    let mut rt = Runtime::new(
        fade,
        |fade, cx| {
            let look = HelpLook::system(true);
            cx.help_look(match *fade {
                Some(seconds) => look.fade_in(seconds, Easing::EASE),
                None => look,
            });
            col().padding(40.0).child(el().key("help").size(100.0, 40.0).help("Copy"))
        },
        (300.0, 200.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

/// Rests on the element until its tooltip shows; returns the frames that drew it as it faded, then the first still one.
fn rest(rt: &mut Runtime<Option<f32>>) -> Vec<f32> {
    rt.pointer_move(90.0, 60.0);
    rt.frame(STEP);
    let left = rt.wake_deadline().expect("one wake for the delay") - rt.clock;
    rt.frame(left);
    let mut seen = vec![rt.help_tooltip_opacity().expect("shown at the delay")];
    // Each frame that draws it still fading asks for the next; the one that draws it whole asks for none.
    let mut fading = seen[0] < 1.0;
    while fading {
        fading = rt.frame(STEP);
        seen.push(rt.help_tooltip_opacity().unwrap());
        assert!(seen.len() < 120, "still fading after two seconds");
    }
    seen
}

// case: a 100 ms fade on `ease`: clear when due, rising every frame, whole after 100 ms, then no frame asked for.
#[test]
fn a_fading_tooltip_rises_over_its_time_and_then_asks_for_no_frame() {
    let mut rt = window(Some(0.1));
    let seen = rest(&mut rt);
    assert!(seen[0] < 0.01, "clear on the frame it is due: {seen:?}");
    assert!(seen.windows(2).all(|w| w[1] > w[0]), "rises every frame: {seen:?}");
    assert_eq!(*seen.last().unwrap(), 1.0);
    let frames = seen.len() - 1;
    assert!((5..=7).contains(&frames), "about 100 ms of frames at 60 Hz: {frames} ({seen:?})");
    // `ease` is ahead of linear at its middle.
    assert!(seen[3] > 0.5, "on ease, past half by 50 ms: {seen:?}");
    assert!(!rt.frame(STEP));
    assert_eq!(rt.wake_deadline(), None);
}

// case: the fade follows the time it is given.
#[test]
fn a_longer_fade_takes_longer() {
    let short = rest(&mut window(Some(0.1))).len();
    let long = rest(&mut window(Some(0.3))).len();
    assert!(long >= 2 * short, "0.3 s against 0.1 s: {long} frames against {short}");
}

// case: a look with no fade shows its tooltip whole at once and asks for no frame (every other window unchanged).
#[test]
fn without_a_fade_the_tooltip_shows_whole_at_once() {
    let mut rt = window(None);
    assert_eq!(rest(&mut rt), vec![1.0]);
}

// case: what the tooltip paints fades with it: its ground is drawn at its opacity.
#[test]
fn the_tooltips_ground_is_painted_at_its_opacity() {
    let mut rt = window(Some(0.1));
    rt.pointer_move(90.0, 60.0);
    rt.frame(STEP);
    let left = rt.wake_deadline().unwrap() - rt.clock;
    rt.frame(left);
    rt.frame(0.04);
    let (_, b) = rt.help_tooltip().unwrap();
    let opacity = rt.help_tooltip_opacity().unwrap();
    assert!(opacity > 0.2 && opacity < 0.9, "part way: {opacity}");
    let ground = rt
        .instances
        .iter()
        .find(|i| (0..4).all(|k| (i.rect[k] - b[k]).abs() < 0.75) && i.fill[3] > 0.0)
        .expect("the ground on the tooltip's box")
        .fill;
    assert!((ground[3] - opacity).abs() < 0.01, "an opaque ground at the tooltip's opacity: {ground:?} at {opacity}");
}
