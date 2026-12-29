//! `rune::settled_generation`: it stands still only for a commit a poll alone asked for and vouched for.
use rune::{Cx, El, Env, Runtime, Tx, el, row, text};

#[derive(Default)]
struct App { arrived: u32, more: bool, vouch: bool, clicks: u32, tall: f32, vouch_place: bool, places: u32 }

fn view(s: &App, _: &mut Cx<App>) -> El {
    row().child(el().key("press").size(60.0, 20.0).on_press(|s: &mut App| s.clicks += 1))
        .child(text(format!("{} {}", s.arrived, s.clicks)))
        .child(el().size(10.0, 10.0 + s.tall).on_layout_tx(|s: &mut App, _, tx| {
            s.places += 1;
            if s.vouch_place { tx.only_arrived(); }
        }))
}

fn poll(s: &mut App, _now: f64, tx: &mut Tx) -> bool {
    if !std::mem::take(&mut s.more) { return false; }
    s.arrived += 1;
    if s.vouch { tx.only_arrived(); }
    true
}

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::default(), view, (400.0, 200.0), Env::new(true, 1.0));
    rt.poll = Some(poll);
    for _ in 0..5 { rt.frame(0.016); }
    rt
}

/// The two generations' steps over one frame in which words arrive, `beside` having happened just before it.
fn arrival(vouch: bool, beside: impl FnOnce(&mut Runtime<App>)) -> (bool, bool) {
    let mut rt = window();
    rt.state.more = true;
    rt.state.vouch = vouch;
    let arrived = rt.state.arrived;
    let before = (rune::non_text_edit_generation(), rune::settled_generation());
    beside(&mut rt);
    rt.frame(0.016);
    assert_eq!(rt.state.arrived, arrived + 1);
    (rune::non_text_edit_generation() != before.0, rune::settled_generation() != before.1)
}

#[test]
fn an_arrival_a_poll_vouched_for_leaves_what_is_settled() {
    assert_eq!(arrival(true, |_| {}), (true, false));
    assert_eq!(arrival(false, |_| {}), (true, true), "a poll that says nothing changed everything");
}

#[test]
fn anything_else_in_the_same_frame_changes_everything() {
    assert_eq!(arrival(true, |rt| rt.invalidate()), (true, true), "a change from outside");
    assert_eq!(arrival(true, |rt| rt.update(|s, _| s.clicks += 1)), (true, true), "an update");
    assert_eq!(arrival(true, |rt| {
        let (x, y) = rt.find("press").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }), (true, true), "a press");
    assert_eq!(arrival(true, |rt| rt.set_viewport((500.0, 200.0), 1.0)), (true, true), "a new size");
}

/// Words that make something taller: the frame after them hears where it is now.
fn growth(vouch_place: bool) -> bool {
    let mut rt = window();
    (rt.state.more, rt.state.vouch, rt.state.vouch_place, rt.state.tall) = (true, true, vouch_place, 5.0);
    let (places, before) = (rt.state.places, rune::settled_generation());
    for _ in 0..3 { rt.frame(0.016); }
    assert_eq!(rt.state.places, places + 1);
    rune::settled_generation() != before
}

#[test]
fn a_place_a_layout_handler_vouched_for_leaves_what_is_settled() {
    assert!(!growth(true));
    assert!(growth(false), "a layout handler that says nothing changed everything");
}

#[test]
fn a_vouched_arrival_does_not_vouch_for_the_next_one() {
    let mut rt = window();
    (rt.state.more, rt.state.vouch) = (true, true);
    rt.frame(0.016);
    let before = rune::settled_generation();
    (rt.state.more, rt.state.vouch) = (true, false);
    rt.frame(0.016);
    assert_ne!(rune::settled_generation(), before);
}
