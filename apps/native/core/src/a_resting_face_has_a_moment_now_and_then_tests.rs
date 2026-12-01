//! A RESTING FACE HAS A MOMENT NOW AND THEN, AND LISTENS WHILE YOU TYPE (faceLife.ts `useIdleMoment`, `useListening`).
//!
//! The clocks alone, stepped by hand: when each moment comes, how long it shows, what turning it off does, and how long a
//! face listens after the last key.

use super::*;
use crate::bot_rig::{BotMotionLevel, IDLE_MOMENTS, moment_every, seeded};

const SEED: f64 = 0.618_034;
const EVERY: (f64, f64) = (18.0, 36.0);

fn gap(count: u32) -> f64 {
    EVERY.0 + (EVERY.1 - EVERY.0) * seeded(SEED, count, 0)
}

fn at(clock: &mut MomentClock, now: f64) -> Option<IdleMoment> {
    clock.at(now, true, SEED, EVERY, idle_pick)
}

#[test]
fn the_first_moment_comes_a_gap_after_the_face_is_at_rest_never_as_it_gets_there() {
    // case: faceLife.ts:182 -- `(least + (most - least) * seeded(seed, at)) * 1000` after the face is at rest (153).
    let mut clock = MomentClock::default();
    assert_eq!(
        at(&mut clock, 100.0),
        None,
        "a moment came as the face got to rest"
    );
    assert_eq!(clock.next_change(), Some(100.0 + gap(0)));
    assert_eq!(at(&mut clock, 100.0 + gap(0) - 0.01), None);
    // Control: at the gap it comes.
    assert!(at(&mut clock, 100.0 + gap(0)).is_some());
    assert_eq!(
        MomentClock::default().next_change(),
        None,
        "a clock never stepped is due nowhere"
    );
    assert_eq!(moment_every(BotMotionLevel::Subtle), EVERY);
}

#[test]
fn a_moment_shows_for_its_seconds_then_settles_and_the_next_is_a_gap_from_its_end() {
    // case: faceLife.ts:177-180 -- `setTimeout(() => { setMoment(undefined); next() }, chosen.seconds * 1000)`.
    let mut clock = MomentClock::default();
    at(&mut clock, 0.0);
    let start = gap(0);
    let moment = at(&mut clock, start).expect("the first moment");
    let end = start + moment.seconds;
    assert_eq!(clock.next_change(), Some(end));
    assert_eq!(at(&mut clock, end - 0.01), Some(moment), "it ended early");
    assert_eq!(at(&mut clock, end), None, "it did not settle at its end");
    // The second is the count's own gap from that end: count 1.
    assert_eq!(clock.next_change(), Some(end + gap(1)));
    // Control: and it does come there.
    assert!(at(&mut clock, end + gap(1)).is_some());
}

#[test]
fn turned_off_it_forgets_when_the_next_was_due_and_on_again_waits_a_whole_gap() {
    // case: faceLife.ts:164-166 -- `if (!enabled || !awake) { setMoment(undefined); return }`; `count` is a ref, kept.
    let mut clock = MomentClock::default();
    at(&mut clock, 0.0);
    let first = at(&mut clock, gap(0)).expect("the first moment");
    assert_eq!(
        clock.at(gap(0) + 0.5, false, SEED, EVERY, idle_pick),
        None,
        "a moment stayed while off"
    );
    assert_eq!(clock.next_change(), None, "it was still due while off");
    let back = gap(0) + 60.0;
    assert_eq!(
        at(&mut clock, back),
        None,
        "an overdue moment came the instant it was on again"
    );
    // On again, the gap is count 1's: the count was kept, so its choices go on and never start over.
    assert_eq!(clock.next_change(), Some(back + gap(1)));
    let second = at(&mut clock, back + gap(1)).expect("the second moment");
    // Control: the one it had before it was off is not had again next.
    assert_ne!(second.name, first.name);
}

#[test]
fn it_never_has_the_moment_it_had_last() {
    // case: faceLife.ts:140 -- `IDLE_MOMENTS.filter((moment) => moment.name !== last)`.
    let mut clock = MomentClock::default();
    let mut now = 0.0;
    let mut names = Vec::new();
    while names.len() < 40 {
        // Stepped only when it changes, it starts a moment and ends it in turn: each Some is a new one.
        if let Some(moment) = at(&mut clock, now) {
            names.push(moment.name);
        }
        now = clock.next_change().unwrap();
    }
    assert!(names.windows(2).all(|pair| pair[0] != pair[1]), "{names:?}");
    // Control: it goes round more than two of them.
    let kinds: std::collections::HashSet<_> = names.iter().collect();
    assert!(
        kinds.len() >= 3 && kinds.len() <= IDLE_MOMENTS.len(),
        "{kinds:?}"
    );
}

#[test]
fn a_pets_own_pick_chooses_its_moments() {
    // case: faceLife.ts:146-147, 155 -- `pick: MomentPick = momentFor`; Codex Buddy's is petRoutines.ts's `buddyMoment`.
    let mut clock = MomentClock::default();
    clock.at(0.0, true, SEED, EVERY, buddy_pick);
    let his = clock
        .at(gap(0), true, SEED, EVERY, buddy_pick)
        .expect("his first moment");
    assert_eq!(his, crate::buddy_moves::buddy_moment(SEED, 0));
    // Control: a bot's own pick, at the same seed and count, is momentFor's.
    let mut bot = MomentClock::default();
    at(&mut bot, 0.0);
    assert_eq!(
        at(&mut bot, gap(0)),
        Some(crate::bot_rig::moment_for(SEED, 0, None))
    );
    // At work, a face's beats come round in turn (workingBeatFor).
    assert_eq!(
        beat_pick(SEED, 3, Some("think")),
        crate::bot_rig::working_beat_for(SEED, 3)
    );
}

#[test]
fn a_face_listens_for_four_seconds_after_the_last_key_and_only_while_it_hears() {
    // case: faceLife.ts:87 -- `timer = setTimeout(() => setListening(false), LISTEN_HOLD_MS)` after each key.
    let mut hold = ListenHold::default();
    assert!(!hold.listening(0.0, true));
    hold.hear(10.0);
    assert!(hold.listening(13.9, true));
    hold.hear(13.0);
    assert!(
        hold.listening(16.9, true),
        "a later key did not hold it longer"
    );
    assert_eq!(hold.next_change(16.9), Some(17.0));
    assert!(
        !hold.listening(17.0, true),
        "it listened past LISTEN_HOLD_MS"
    );
    assert_eq!(hold.next_change(17.0), None);
    // case: faceLife.ts:79-81 -- a face that stops hearing stops listening, and a key it did not hear is not held.
    hold.hear(20.0);
    assert!(!hold.listening(20.5, false));
    // Control: hearing again, that earlier key is gone.
    assert!(!hold.listening(21.0, true));
}
