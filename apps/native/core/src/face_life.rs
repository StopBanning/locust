//! A FACE THAT IS ALIVE IN EVERYDAY USE (Electron's `faceLife.ts`: `useIdleMoment`, `useListening`).
//!
//! What a face shows is `bot_rig::everyday_face`; these are the two clocks that feed it. Both are plain state stepped by
//! the caller's clock and answer when they next change, so a face at rest asks for one wake at that time and draws
//! nothing until then.

use crate::bot_rig::{IdleMoment, LISTEN_HOLD_MS, moment_for, seeded, working_beat_for};
use crate::buddy_moves::buddy_moment;

/// How a face picks its `count`th moment, given the last it had (`MomentPick`): `moment_for`, or a pet's own.
pub type MomentPick = fn(f64, u32, Option<&str>) -> IdleMoment;

/// A resting face's own moments (faceLife.ts's `momentFor`), as a `MomentPick`.
pub fn idle_pick(seed: f64, count: u32, last: Option<&str>) -> IdleMoment {
    moment_for(seed, count, last)
}

/// A face's beats at work (`workingBeatFor`, TeammateBot.tsx:422): all of them in turn, whatever came last.
pub fn beat_pick(seed: f64, count: u32, _last: Option<&str>) -> IdleMoment {
    working_beat_for(seed, count)
}

/// Codex Buddy's moments (petRoutines.ts `buddyMoment`), as a `MomentPick`: his go round in turn, whatever came last.
pub fn buddy_pick(seed: f64, count: u32, _last: Option<&str>) -> IdleMoment {
    buddy_moment(seed, count)
}

/// The moment a resting face is having now (`useIdleMoment`): one now and then, `every` seconds apart give or take,
/// while it is enabled. The first comes a gap after the face is at rest, never as it gets there.
#[derive(Debug, Clone, Default)]
pub struct MomentClock {
    /// How many moments it has had (Electron's `count` ref): kept while it is off, so it never repeats its choices.
    count: u32,
    /// The last one's name (`last` ref), so the next is another.
    last: Option<&'static str>,
    /// When the next comes, once armed.
    due_s: Option<f64>,
    /// The one showing, and when it ends.
    showing: Option<(IdleMoment, f64)>,
}

impl MomentClock {
    /// The gap before the `count`th moment (faceLife.ts:182).
    fn gap(seed: f64, count: u32, (least, most): (f64, f64)) -> f64 {
        least + (most - least) * seeded(seed, count, 0)
    }

    /// Steps the clock to `now_s` and answers the moment showing. Off (`enabled` false), it shows none and forgets when
    /// the next was due; on again, the next comes a whole gap later (faceLife.ts:164-166, 185).
    pub fn at(
        &mut self,
        now_s: f64,
        enabled: bool,
        seed: f64,
        every: (f64, f64),
        pick: MomentPick,
    ) -> Option<IdleMoment> {
        if !enabled {
            self.stop();
            return None;
        }
        if let Some((moment, until)) = self.showing {
            if now_s < until {
                return Some(moment);
            }
            // It settles, and the next is a gap from when it ended (faceLife.ts:177-180).
            self.showing = None;
            self.due_s = Some(until + Self::gap(seed, self.count, every));
        }
        let due = *self
            .due_s
            .get_or_insert_with(|| now_s + Self::gap(seed, self.count, every));
        if now_s < due {
            return None;
        }
        let chosen = pick(seed, self.count, self.last);
        self.count += 1;
        self.last = Some(chosen.name);
        self.due_s = None;
        self.showing = Some((chosen, now_s + chosen.seconds));
        Some(chosen)
    }

    /// Off: no moment showing, and none due (faceLife.ts:164-166, 187-188). It keeps its count and its last.
    pub fn stop(&mut self) {
        self.due_s = None;
        self.showing = None;
    }

    /// When the clock next changes: the showing moment's end, or the next one's start. None while it is off.
    pub fn next_change(&self) -> Option<f64> {
        self.showing.map(|(_, until)| until).or(self.due_s)
    }
}

/// Whether a face that hears the composer is listening (`useListening`): from a key pressed until LISTEN_HOLD_MS after
/// the last. Keys pressed while it does not hear are not heard.
#[derive(Debug, Clone, Copy, Default)]
pub struct ListenHold {
    until_s: Option<f64>,
}

impl ListenHold {
    /// A key pressed in the composer (`noteTyping`), heard by a face that hears it.
    pub fn hear(&mut self, now_s: f64) {
        self.until_s = Some(now_s + LISTEN_HOLD_MS as f64 / 1000.0);
    }

    /// Whether it listens at `now_s`; a face that stops hearing stops listening, and forgets (faceLife.ts:79-81).
    pub fn listening(&mut self, now_s: f64, hears: bool) -> bool {
        if !hears {
            self.until_s = None;
        }
        self.until_s.is_some_and(|until| now_s < until)
    }

    /// When it stops listening, while it does.
    pub fn next_change(&self, now_s: f64) -> Option<f64> {
        self.until_s.filter(|until| now_s < *until)
    }
}

#[cfg(test)]
#[path = "a_resting_face_has_a_moment_now_and_then_tests.rs"]
mod a_resting_face_has_a_moment_now_and_then_tests;
