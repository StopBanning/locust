//! What the buddy does for its own sake: it answers being petted, startles when a tool fails, looks over at a tool that
//! runs long, and dozes while the person is away. Pure logic: callers pass the time in, in milliseconds since the Unix
//! epoch. What a session needs always comes first: only petting covers a waiting face, and only for a moment.
use super::moves::Doing;
use crate::bot_rig::{seeded, BotAvatarState, BotMood, EverydayFace, Glance};
use serde_json::Value;
use std::collections::HashMap;

/// A second click this soon after the first pets the buddy; with none by then, the first opens its list.
pub const DOUBLE_CLICK_MS: u64 = 280;
/// This soon after a pat every click is another pat, so petting it on never opens the list.
pub const PETTING_GOES_ON_MS: u64 = 1_500;
/// How long a pat squeezes the eyes shut, before the move it gets.
pub const SQUEEZE_MS: u64 = 350;
/// How long a pat's hearts fly.
pub const HEARTS_MS: u64 = 1_200;
/// Every this many pats in a row the move is the flip.
pub const PATS_A_TRICK: u32 = 4;
/// The most pats whose hearts fly at once.
const MOST_PATS: usize = 8;
/// A tool failing startles it at most this often: a turn often tries things that fail.
pub const STARTLE_EVERY_MS: u64 = 30_000;
/// A tool running this long gets a look, and another each `PEEK_EVERY_MS` after.
pub const PEEK_AFTER_MS: u64 = 45_000;
pub const PEEK_EVERY_MS: u64 = 120_000;
/// The person has been away this long (no key, no pointer) when it dozes off.
pub const DOZE_AFTER_MS: u64 = 5 * 60_000;
/// How often it looks for them while it dozes.
pub const BACK_CHECK_MS: u64 = 3_000;

/// One thing it does: its eyes and body, for `ms`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Act {
    pub name: &'static str,
    pub eyes: [&'static str; 2],
    pub mood: Option<BotMood>,
    pub state: BotAvatarState,
    pub glance: Option<Glance>,
    pub ms: u64,
    /// Whether its body really leaves the ground; otherwise a hop is only a gentle bob.
    pub leaps: bool,
}

const fn act(name: &'static str, eyes: [&'static str; 2], mood: Option<BotMood>, glance: Option<Glance>, ms: u64) -> Act {
    Act { name, eyes, mood, state: BotAvatarState::Default, glance, ms, leaps: false }
}

/// What a pat gets, after the squeeze.
pub const PET_MOVES: [Act; 5] = [
    act("nuzzle", ["^", "^"], Some(BotMood::Curious), None, 1_500),
    act("lean-left", ["^", "^"], None, Some(Glance { x: -1.0, y: 0.3 }), 1_400),
    act("lean-right", ["^", "^"], None, Some(Glance { x: 1.0, y: 0.3 }), 1_400),
    act("melt", ["c", "c"], None, Some(Glance { x: 0.0, y: 0.8 }), 1_700),
    Act { leaps: true, ..act("bounce", ["^", "^"], Some(BotMood::Glad), None, 1_500) },
];
/// What every `PATS_A_TRICK`th pat in a row gets.
pub const TRICK: Act = Act { leaps: true, ..act("flip", ["^", "^"], Some(BotMood::Glad), None, 1_600) };
const STARTLE: Act = act("startle", ["o", "o"], Some(BotMood::Perked), None, 1_200);
pub const PEEK_MS: u64 = 2_200;
const PEEK: Act = act("peek", ["o", "o"], Some(BotMood::Curious), Some(Glance { x: 1.0, y: 0.2 }), PEEK_MS);
const BACK: Act = act("back", ["^", "^"], Some(BotMood::Glad), None, 1_600);
const DOZE: Act = Act { state: BotAvatarState::Sleeping, ..act("doze", ["c", "c"], None, None, 0) };

/// The wide eyes of a ghost picked up and carried.
pub fn carried_face() -> EverydayFace {
    EverydayFace { eyes: Some(["o", "o"]), mood: Some(BotMood::Perked), key: "carried".into(), state: Some(BotAvatarState::Default), glance: None, lively: true }
}

/// A pat, and what its hearts are scattered by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pat {
    pub at: u64,
    pub count: u32,
}

/// One heart now: its middle across the pet (-1 to 1) and up (0 at its face, 1 at the top of its flight), its size and
/// how much of it shows (both 0 to 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heart {
    pub x: f64,
    pub up: f64,
    pub size: f64,
    pub alpha: f64,
}

/// What the board and the person are doing, for a step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Around {
    pub working: bool,
    pub resting: bool,
    /// How long since the last key or pointer move; `None` where that is not known, and it never dozes.
    pub idle_ms: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Play {
    /// A first click, waiting to see whether a second comes.
    clicked: Option<u64>,
    pats: Vec<Pat>,
    pat_count: u32,
    /// Pats in a row, for the trick.
    in_a_row: u32,
    last_move: Option<&'static str>,
    /// What it does now and until when, and how many acts there have been.
    acting: Option<(Act, u64, u64)>,
    acts: u32,
    startled: Option<u64>,
    /// The tools running now, by their use's id: their session, and when they next get a look.
    tools: HashMap<String, (String, u64)>,
    dozing: bool,
    dozed_at: u64,
    /// When to look again at whether the person is there.
    look_at: Option<u64>,
}

impl Play {
    /// A click on the pet. True when it was a pat; a first click waits (`list_due`).
    pub fn click(&mut self, now: u64) -> bool {
        let petting = self.pats.last().is_some_and(|pat| now.saturating_sub(pat.at) < PETTING_GOES_ON_MS);
        let second = self.clicked.is_some_and(|at| now.saturating_sub(at) < DOUBLE_CLICK_MS);
        if petting || second {
            self.clicked = None;
            self.pat(now);
            return true;
        }
        self.clicked = Some(now);
        false
    }

    /// Whether a lone click's wait is over: it opens or closes the list, once.
    pub fn list_due(&mut self, now: u64) -> bool {
        self.clicked.take_if(|at| now >= *at + DOUBLE_CLICK_MS).is_some()
    }

    fn pat(&mut self, now: u64) {
        if self.pats.last().is_none_or(|last| now.saturating_sub(last.at) >= PETTING_GOES_ON_MS) {
            self.in_a_row = 0;
        }
        self.pats.retain(|pat| now.saturating_sub(pat.at) < HEARTS_MS);
        if self.pats.len() >= MOST_PATS {
            self.pats.remove(0);
        }
        self.pats.push(Pat { at: now, count: self.pat_count });
        self.pat_count = self.pat_count.wrapping_add(1);
        self.in_a_row += 1;
        let next = if self.in_a_row.is_multiple_of(PATS_A_TRICK) {
            TRICK
        } else {
            let others: Vec<Act> = PET_MOVES.into_iter().filter(|m| Some(m.name) != self.last_move).collect();
            others[((seeded(0.37, self.pat_count, 11) * others.len() as f64) as usize).min(others.len() - 1)]
        };
        self.last_move = Some(next.name);
        self.dozing = false;
        self.start(next, now, SQUEEZE_MS);
    }

    fn start(&mut self, act: Act, now: u64, lead_ms: u64) {
        self.acts = self.acts.wrapping_add(1);
        self.acting = Some((act, now + lead_ms, now + lead_ms + act.ms));
    }

    /// A hook's event, for the tools it starts and ends. `working` is whether a session at work is what the buddy shows.
    pub fn heard(&mut self, body: &Value, working: bool, now: u64) {
        let text = |field: &str| body.get(field).and_then(Value::as_str).unwrap_or_default();
        let (session, tool) = (text("session_id"), text("tool_use_id"));
        match text("hook_event_name") {
            "PreToolUse" if !tool.is_empty() => {
                self.tools.insert(tool.to_owned(), (session.to_owned(), now + PEEK_AFTER_MS));
            }
            "PostToolUse" => {
                self.tools.remove(tool);
            }
            "PostToolUseFailure" => {
                self.tools.remove(tool);
                let rested = self.startled.is_none_or(|at| now.saturating_sub(at) >= STARTLE_EVERY_MS);
                if working && rested && self.acting.is_none() {
                    self.startled = Some(now);
                    self.start(STARTLE, now, 0);
                }
            }
            // A refused tool says nothing more, so whatever a session was running ends with its turn.
            "UserPromptSubmit" | "Stop" | "StopFailure" | "Interrupt" | "SessionEnd" => self.tools.retain(|_, (of, _)| of != session),
            _ => {}
        }
    }

    /// Steps to `now`: ends what is over, and begins a look at a long tool, a doze, or a welcome back.
    pub fn step(&mut self, now: u64, around: Around) {
        self.acting.take_if(|(_, _, until)| now >= *until);
        self.pats.retain(|pat| now.saturating_sub(pat.at) < PETTING_GOES_ON_MS);
        for (_, due) in self.tools.values_mut() {
            if now >= *due {
                *due = now + PEEK_EVERY_MS;
                if around.working && self.acting.is_none() {
                    self.acts = self.acts.wrapping_add(1);
                    self.acting = Some((PEEK, now, now + PEEK.ms));
                }
            }
        }
        let Some(idle) = around.idle_ms.filter(|_| around.resting) else {
            (self.dozing, self.look_at) = (false, None);
            return;
        };
        let away = idle >= DOZE_AFTER_MS;
        if away && !self.dozing && self.acting.is_none() {
            (self.dozing, self.dozed_at) = (true, now);
            self.acts = self.acts.wrapping_add(1);
        } else if !away && self.dozing {
            self.dozing = false;
            self.start(BACK, now, 0);
        }
        self.look_at = Some(now + if away { BACK_CHECK_MS } else { DOZE_AFTER_MS - idle });
    }

    /// When it next has anything to do; `moving` is whether its hearts may fly (not when less motion is asked for).
    pub fn next_wake(&self, now: u64, moving: bool, frame_ms: u64) -> Option<u64> {
        let hearts = self.pats.iter().map(|pat| pat.at + HEARTS_MS).filter(|end| now < *end).max();
        let hearts = if moving { hearts.map(|_| now + frame_ms) } else { hearts };
        let act = self.acting.map(|(_, begins, until)| if now < begins { begins } else { until });
        let peek = self.tools.values().map(|(_, due)| *due).min();
        [self.clicked.map(|at| at + DOUBLE_CLICK_MS), hearts, act, peek, self.look_at].into_iter().flatten().min().map(|at| at.max(now + 1))
    }

    /// The act it plays now, past any squeeze.
    pub fn act(&self, now: u64) -> Option<Act> {
        match self.acting {
            Some((act, begins, until)) if now >= begins && now < until => Some(act),
            Some(_) => None,
            None => self.dozing.then_some(DOZE),
        }
    }

    /// The face it wears now in place of its everyday one.
    pub fn face(&self, now: u64) -> Option<EverydayFace> {
        let squeezed = self.acting.is_some_and(|(_, begins, _)| now < begins);
        if squeezed {
            return Some(EverydayFace {
                eyes: Some([">", "<"]),
                mood: None,
                key: format!("act:{}:squeeze", self.acts),
                state: Some(BotAvatarState::Default),
                glance: None,
                lively: true,
            });
        }
        let act = self.act(now)?;
        Some(EverydayFace {
            eyes: Some(act.eyes),
            mood: act.mood,
            key: format!("act:{}:{}", self.acts, act.name),
            state: Some(act.state),
            glance: act.glance,
            // A doze is held still, so a night of it draws nothing.
            lively: act != DOZE,
        })
    }

    /// What a pixel buddy plays now, and for how long already: the squeeze of a pat, an act, or its doze.
    pub fn doing(&self, now: u64) -> Option<(Doing, u64)> {
        match self.acting {
            Some((_, begins, _)) if now < begins => Some((Doing::Squeezed, SQUEEZE_MS.saturating_sub(begins - now))),
            Some((act, begins, until)) if now < until => Some((Doing::Act(act.name), now - begins)),
            Some(_) => None,
            None => self.dozing.then(|| (Doing::Act(DOZE.name), now.saturating_sub(self.dozed_at))),
        }
    }

    /// Since when it has been petted, for a pet drawn from a sheet: it waves, or jumps for the trick.
    pub fn petted(&self, now: u64) -> Option<(u64, bool)> {
        let pat = self.pats.last()?;
        let (act, _, until) = self.acting?;
        (now < until).then_some((pat.at, act == TRICK))
    }

    /// The hearts in the air now, `moving` or (less motion asked for) hanging still.
    pub fn hearts(&self, now: u64, moving: bool) -> Vec<Heart> {
        let mut hearts = Vec::new();
        for (nth, pat) in self.pats.iter().enumerate() {
            let t = now.saturating_sub(pat.at) as f64 / HEARTS_MS as f64;
            if t >= 1.0 {
                continue;
            }
            // The first pat of a run gets the most; quick ones after it add a couple each.
            let count = if !moving { 1 } else if nth == 0 && self.in_a_row == 1 { 5 } else { 3 };
            for i in 0..count {
                let roll = |salt: u32| seeded(0.61, pat.count.wrapping_mul(8).wrapping_add(i), salt);
                if !moving {
                    hearts.push(Heart { x: 0.0, up: 0.8, size: 1.0, alpha: 1.0 });
                    continue;
                }
                let late = 0.22 * roll(1);
                let own = ((t - late) / (1.0 - late)).clamp(0.0, 1.0);
                if own <= 0.0 {
                    continue;
                }
                let spread = (f64::from(i) + 0.5) / f64::from(count) * 2.0 - 1.0;
                let sway = 0.10 * (own * std::f64::consts::TAU + roll(2) * 6.0).sin();
                hearts.push(Heart {
                    x: (spread * 0.75 + (roll(3) - 0.5) * 0.3 + sway).clamp(-1.0, 1.0),
                    up: (1.0 - (1.0 - own).powi(2)) * (0.75 + 0.25 * roll(4)),
                    size: (own / 0.15).min(1.0) * (0.65 + 0.35 * roll(5)),
                    alpha: ((1.0 - own) / 0.4).min(1.0),
                });
            }
        }
        hearts
    }
}

#[cfg(test)]
#[path = "the_buddy_answers_a_pat_tests.rs"]
mod the_buddy_answers_a_pat_tests;
