//! speed-3 row 3: a live room's running answer clocks ("asked · 12s") change once a second, and the room's poll keeps
//! one wake a second for them, just after each second begins. It asked a wake 500 ms on from every poll, so every frame
//! something else drew started a chain of wakes of its own. The room's poll reads a fixed wall clock here: the window's
//! own clock from the room's start.
use super::*;
use rune::{Env, Runtime};

const START: &str = "2026-09-13T17:56:55.000Z";
const TIMER_FRAME: f64 = 0.016_667;

fn start_ms() -> i64 {
    DateTime::parse_from_rfc3339(START).unwrap().timestamp_millis()
}

/// The room's own poll, on the wall clock `START` plus the window's clock.
fn room_poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    poll_at(s, tx, start_ms() + (now * 1000.0).round() as i64)
}

/// A live room open: one post whose answer is still running.
fn live_room() -> Runtime<State> {
    let room = PublicRoom {
        room_id: "room_live".into(),
        name: "Live".into(),
        teammate_ids: vec!["tm_wren".into()],
        created_at: START.into(),
        posts: vec![RoomPost {
            post_id: "post_1".into(),
            text: "A fruit, please.".into(),
            at: START.into(),
            missions: BTreeMap::from([("tm_wren".into(), "m1".into())]),
            queued: Vec::new(),
            starting: Vec::new(),
            refused: BTreeMap::new(),
            to: Vec::new(),
        }],
        tasks: Vec::new(),
    };
    let mut s = State::default();
    crate::pages::show(&mut s, crate::pages::Page::Rooms);
    s.rooms.active = RoomView::Room(room.room_id.clone());
    s.rooms.rooms = vec![room];
    s.rooms.transcripts.insert("m1".into(), RoomTranscriptView {
        phase: "running".into(),
        answer_text: String::new(),
        note_error: None,
        started_at: START.into(),
        runtime: "opencode".into(),
        model: "free".into(),
        live: None,
    });
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1100.0, 820.0), Env::new(true, 1.0));
    rt.poll = Some(room_poll);
    rt.frame(0.0);
    rt
}

#[test]
fn a_live_rooms_answer_clocks_wake_the_window_once_a_second() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    let mut rt = live_room();
    let mut clock = 0.0;
    // A burst: twenty frames in one second, as a hover or a landing reply draws them.
    for _ in 0..20 {
        clock += 0.05;
        rt.frame(0.05);
    }
    let start = clock;
    let (mut frames, mut seconds, mut animating) = (Vec::new(), Vec::new(), false);
    while clock - start < 10.0 {
        let at = if animating {
            clock + 1.0 / 60.0
        } else {
            match rt.wake_deadline() {
                Some(wake) => wake.max(clock + TIMER_FRAME),
                None => break,
            }
        };
        animating = rt.frame(at - clock);
        if animating && std::env::var_os("WAKE_WHY").is_some() {
            println!("why {:.3} {:?} {:?}", at - start, rt.wake_audit_animations(),
                rt.elements().iter().filter(|e| e.moving).map(|e| e.key.clone().unwrap_or_else(|| e.path.clone())).collect::<Vec<_>>());
        }
        clock = at;
        frames.push(clock);
        seconds.push(rt.state.rooms.answer_clock_ms.expect("the room is live").div_euclid(1000));
    }
    let per_second: Vec<usize> =
        (0..10).map(|n| frames.iter().filter(|&&t| t >= start + n as f64 && t < start + n as f64 + 1.0).count()).collect();
    println!("room-wake frames_per_second_after_the_burst={per_second:?}");
    for (n, count) in per_second.iter().enumerate() {
        assert!(*count <= 2, "second {} after the burst framed the window {count} times ({per_second:?})", n + 1);
    }
    // The clocks read every second of the ten.
    seconds.dedup();
    let first = (start_ms() + (start * 1000.0) as i64).div_euclid(1000);
    for second in first + 1..first + 10 {
        assert!(seconds.contains(&second), "the answer clocks missed second {}: {seconds:?}", second - first);
    }
}

#[test]
fn job259_unknown_room_answer_has_no_clock_even_with_a_stale_presentation_alias(){
    let _engine=locust_core::native::hooks::no_saved_rules();
    let mut rt=live_room();
    assert!(rt.state.rooms.answer_clock_ms.is_some());
    rt.update(|s,tx|{
        s.rooms.transcripts.get_mut("m1").unwrap().phase="unknown".into();
        s.seen_live.push("m1".into());
        room_poll(s,90.0,tx);
    });
    rt.frame(0.016);
    assert!(rt.elements().iter().any(|e|e.key.as_deref()==Some("room-answer-phase-post_1-tm_wren")&&e.text.as_deref()==Some("unknown")&&!e.exiting));
    assert!(rt.state.rooms.answer_clock_ms.is_none(),"a stale presentation alias must not keep the room clock running");
}
