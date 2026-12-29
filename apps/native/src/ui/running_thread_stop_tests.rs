//! Composer Stop button and stale-press guard (`Composer.tsx:2315-2333`, `App.tsx:757-759` `markedCancelling`,
//! `a-stop-on-a-finished-run-changes-nothing.test.ts`, `shell.css:22155-22174` at `3f8b2e0b2`).
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");

fn px(selector: &str, name: &str) -> f32 {
    let start = SHELL_CSS
        .rfind(&format!("\n{selector} {{"))
        .unwrap_or_else(|| panic!("no rule {selector}"));
    let rule = SHELL_CSS[start..].split('}').next().unwrap();
    rule.lines()
        .map(str::trim)
        .find_map(|l| l.strip_prefix(&format!("{name}:")))
        .unwrap_or_else(|| panic!("no {name} in {selector}"))
        .trim()
        .trim_end_matches(';')
        .trim_end_matches("px")
        .parse()
        .unwrap()
}

fn live_own_turn() -> State {
    let mut s = State::default();
    crate::scenes::thread_rich_scene(&mut s);
    s.demo = false;
    // Debounce the stop request in unit tests so the background worker does not race to finish
    // (failing or hitting a real local door) before `rt.frame(0.016)` returns.
    s.stopping = rune::Latest::default().debounce(std::time::Duration::from_secs(60));
    s
}

fn mounted(s: State) -> Box<Runtime<State>> {
    Box::new(Runtime::new(s, crate::view, (1215.0, 800.0), Env::new(true, 1.0)))
}

fn draw(s: State) -> Box<Runtime<State>> {
    let mut rt = mounted(s);
    rt.frame(0.0);
    rt.frame(0.016);
    rt
}

// case: marks a running run cancelling, clearing its error
#[test]
fn marks_a_running_run_cancelling_clearing_its_error() {
    // 1. Starting turn (before a mission id lands): pressing Stop clears composer_note and remembers the stop.
    let mut starting = State::default();
    crate::scenes::empty_scene(&mut starting);
    starting.demo = false;
    starting.composer_note = Some("old error".into());
    starting.flight = Some(Flight {
        teammate_id: "codec".into(),
        conversation_id: None,
        header: Some(starting.teammates[0].clone()),
        after_tip: None,
        message: Some("Check the build".into()),
    });
    let mut rt = draw(starting);
    let (x, y) = rt.find("send").expect("Stop button drawn for starting run");
    let els: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    let send = els.iter().find(|e| e.key.as_deref() == Some("send")).unwrap();
    assert_eq!(send.label.as_deref(), Some("Stop the running reply"));
    let sq = els.iter().find(|e| e.key.as_deref() == Some("stop-square")).expect("stop square");
    assert_eq!(
        [sq.rect[2], sq.rect[3]],
        [
            px(".lc-composer__controls .lc-stopsquare", "width"),
            px(".lc-composer__controls .lc-stopsquare", "height"),
        ]
    );
    assert_eq!(sq.radius, px(".lc-composer__controls .lc-stopsquare", "border-radius"));

    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.composer_note, None, "Stop press clears transient error");
    assert_eq!(rt.state.stop_when_named.as_deref(), Some("pending:codec"), "Stop press remembered");
    assert_eq!(rt.state.status, "Stopping…");

    // 2. Named running turn: pressing Stop clears composer_note, marks stopped_by_you and enters stopping.
    let mut running = live_own_turn();
    running.composer_note = Some("transient failure".into());
    let mut rt = draw(running);
    let (x, y) = rt.find("send").expect("Stop button drawn for running turn");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.composer_note, None, "Stop press clears transient error on named run");
    assert_eq!(rt.state.stopped_by_you, ["synthetic-ledger".to_owned()].into_iter().collect::<std::collections::HashSet<_>>());
    // Not `stopping.is_pending()`: its answer may be back already.
    assert!(rt.state.stopping_receipt_pending, "Stop press starts cancellation");
    rt.state.stopping.cancel();
}

// case: leaves a run that has already finished exactly as it was
#[test]
fn stop_press_after_the_turn_ended_before_the_next_frame_does_nothing() {
    // Draw while running so the composer's "send" hit target still holds the Stop button and its on_press handler.
    let mut rt = draw(live_own_turn());
    let (x, y) = rt.find("send").expect("Stop button drawn while running");
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some("stop-square")),
        "Stop square is on screen before the turn ends"
    );

    // The turn ends AFTER the draw and BEFORE the next frame (no rt.frame() between state change and pointer press!).
    rt.state.flight = None;
    rt.state.own_turn = None;
    if let Some(pane) = rt.state.ledger.as_mut() {
        pane.snapshot.running = false;
        pane.snapshot.live = None;
    }
    rt.state.composer_note = Some("kept".into());
    rt.state.status = "Ready".into();

    // Press the stale Stop button from the previous frame, then step a frame to dispatch the queued Action::Press.
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);

    assert_eq!(rt.state.composer_note.as_deref(), Some("kept"), "stale Stop leaves error untouched");
    assert_eq!(rt.state.status, "Ready", "stale Stop leaves status untouched");
    assert!(!rt.state.stopping.is_pending(), "stale Stop never starts cancellation");
    assert_eq!(rt.state.stop_when_named, None, "stale Stop never queues a pending cancel");
    assert!(rt.state.stopped_by_you.is_empty(), "stale Stop never marks stopped_by_you");

    // Second stale scenario: snapshot.running flipped false while flight/own_turn are still present, before next frame.
    let mut rt2 = draw(live_own_turn());
    let (x2, y2) = rt2.find("send").expect("Stop button drawn while running");
    if let Some(pane) = rt2.state.ledger.as_mut() {
        pane.snapshot.running = false;
    }
    rt2.state.composer_note = Some("kept-2".into());
    rt2.pointer_down(x2, y2);
    rt2.pointer_up(x2, y2);
    rt2.frame(0.016);
    assert_eq!(rt2.state.composer_note.as_deref(), Some("kept-2"));
    assert!(!rt2.state.stopping.is_pending());
    assert!(rt2.state.stopped_by_you.is_empty());
}

#[test]
fn synthetic_running_scene_draws_stop_disc_without_allowing_demo_stop() {
    let mut s = State::default();
    crate::scenes::thread_rich_scene(&mut s);
    assert!(s.demo && !crate::can_stop(&s));
    let mut rt = draw(s);
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.key.as_deref() == Some("stop-square")),
        "thread_rich_scene draws the Stop disc in the composer"
    );
    let (x, y) = rt.find("send").expect("Stop button");
    rt.state.composer_note = Some("demo note".into());
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
    assert_eq!(rt.state.composer_note.as_deref(), Some("demo note"), "demo Stop press does nothing");
    assert!(!rt.state.stopping.is_pending());
}

// case: composer draws the Stop disc while a send is in flight (`starting`), including in a synthetic running scene (`stopPress.ts:6-9, 37-39`, `App.tsx:463, 7176`, `Composer.tsx:2315`)
#[test]
fn demo_running_scene_with_send_in_flight_still_draws_stop_disc() {
    let mut s = State::default();
    crate::scenes::thread_rich_scene(&mut s);
    s.sending = rune::Latest::default().debounce(std::time::Duration::from_secs(60));
    s.sending.request((), |_| Err("unused".into()));
    assert!(s.demo && s.sending.is_pending() && !crate::can_stop(&s));
    let rt = draw(s);
    let els: Vec<_> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
    let send = els.iter().find(|e| e.key.as_deref() == Some("send")).expect("composer send/stop button");
    assert_eq!(send.label.as_deref(), Some("Stop the running reply"));
    assert!(
        els.iter().any(|e| !e.exiting && e.key.as_deref() == Some("stop-square")),
        "a synthetic running scene with a send in flight still draws the Stop disc"
    );
    rt.state.sending.cancel();
}
