//! How a pixel buddy moves: which of its twelve drawn poses it holds, and how that picture is lifted, squashed and
//! tilted, at any moment of any mood. Pure: a mood and how long it has lasted give one `Stance`, and the stance says how
//! long it holds, so a buddy that is standing still costs nothing until its next blink.
use super::play::PEEK_MS;
use crate::bot_rig::seeded;

/// The poses, in the order a buddy's sheet draws them (six across, two down).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    Stand,
    Blink,
    Joy,
    Sleep,
    WaveLow,
    WaveHigh,
    Jump,
    Sad,
    TypeLeft,
    TypeRight,
    Ask,
    Think,
}

pub const POSES: usize = 12;

/// What the buddy is doing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Doing {
    Resting,
    Working,
    /// A session needs the person.
    Asking,
    /// A session just finished: it jumps for joy, then rests.
    Finished,
    Stuck,
    /// A pat, before the move it gets.
    Squeezed,
    /// One of `play`'s acts, by its name.
    Act(&'static str),
    /// Held by the pointer, hanging at `tilt` degrees.
    Carried { tilt: f64 },
    Landed,
}

/// One moment of it. Lengths are in units of the pet's own size, `up` from the ground; `wide` and `tall` stretch it
/// about its feet; `tilt` is degrees, clockwise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stance {
    pub pose: Pose,
    pub across: f64,
    pub up: f64,
    pub wide: f64,
    pub tall: f64,
    pub tilt: f64,
    /// It hangs by its head from the hand, so it tilts about its head and its feet trail.
    pub hung: bool,
    /// How long it stays exactly like this: 0 while it moves, `None` for good.
    pub holds_ms: Option<u64>,
}

impl Stance {
    /// Whether both are drawn alike.
    pub fn looks_like(&self, other: &Stance) -> bool {
        Stance { holds_ms: None, ..*self } == Stance { holds_ms: None, ..*other }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ease {
    Both,
    /// Quick, then slowing: a leap going up, a squash.
    Out,
    /// Slow, then quickening: a fall.
    In,
    Even,
}

/// A moment of a script. The pose changes at the key; everything else eases there from the key before.
#[derive(Debug, Clone, Copy)]
struct Key {
    at: u64,
    pose: Pose,
    across: f64,
    up: f64,
    tall: f64,
    tilt: f64,
    ease: Ease,
}

const fn key(at: u64, pose: Pose) -> Key {
    Key { at, pose, across: 0.0, up: 0.0, tall: 1.0, tilt: 0.0, ease: Ease::Both }
}

impl Key {
    const fn tall(self, tall: f64) -> Key {
        Key { tall, ease: Ease::Out, ..self }
    }
    const fn up(self, up: f64) -> Key {
        Key { up, ease: Ease::Out, ..self }
    }
    /// Lands: the fall into this key quickens.
    const fn falls(self) -> Key {
        Key { ease: Ease::In, ..self }
    }
    const fn tilt(self, tilt: f64) -> Key {
        Key { tilt, ..self }
    }
    const fn across(self, across: f64) -> Key {
        Key { across, ..self }
    }
    const fn even(self) -> Key {
        Key { ease: Ease::Even, ..self }
    }
    fn stance(&self, holds_ms: Option<u64>) -> Stance {
        // What it loses in height it gains, mostly, in width.
        Stance { pose: self.pose, across: self.across, up: self.up, wide: 1.0 + (1.0 - self.tall) * 0.7, tall: self.tall, tilt: self.tilt, hung: false, holds_ms }
    }
}

/// The script `t` ms in; past its end, its last key for good.
fn play(script: &[Key], t: u64) -> Stance {
    let last = script.len() - 1;
    let Some(i) = (0..last).find(|&i| t < script[i + 1].at) else { return script[last].stance(None) };
    let (from, to) = (script[i], script[i + 1]);
    let same = from.across == to.across && from.up == to.up && from.tall == to.tall && from.tilt == to.tilt;
    if same {
        return from.stance(Some(to.at - t));
    }
    let k = t.saturating_sub(from.at) as f64 / (to.at - from.at) as f64;
    let k = match to.ease {
        Ease::Both => k * k * (3.0 - 2.0 * k),
        Ease::Out => 1.0 - (1.0 - k) * (1.0 - k),
        Ease::In => k * k,
        Ease::Even => k,
    };
    let mix = |a: f64, b: f64| a + (b - a) * k;
    Key { at: t, pose: from.pose, across: mix(from.across, to.across), up: mix(from.up, to.up), tall: mix(from.tall, to.tall), tilt: mix(from.tilt, to.tilt), ease: Ease::Even }.stance(Some(0))
}

use Pose::*;

// What it does now and then while it rests. Each starts and ends standing, inside one `REST_BEAT_MS`.
const LOOK_ABOUT: &[Key] = &[
    key(0, Stand), key(90, Think).tall(0.94), key(230, Think).tilt(-2.0), key(1_150, Think).tilt(-2.0), key(1_500, Think).tilt(3.0),
    key(2_300, Think).tilt(3.0), key(2_420, Stand).tall(0.95), key(2_600, Stand),
];
const SWAY: &[Key] = &[
    key(0, Stand), key(420, Stand).tilt(-4.0), key(980, Blink).tilt(4.0), key(1_540, Blink).tilt(-4.0), key(2_100, Stand).tilt(3.0), key(2_600, Stand),
];
const LITTLE_HOP: &[Key] = &[
    key(0, Stand), key(140, Stand).tall(0.88), key(300, Jump).up(0.13), key(450, Stand).falls(), key(540, Stand).tall(0.9), key(700, Stand).tall(1.02), key(840, Stand),
];
const HELLO: &[Key] = &[
    key(0, Stand), key(90, WaveLow).tall(0.95), key(230, WaveHigh).tilt(2.0), key(420, WaveLow).tilt(-1.0), key(610, WaveHigh).tilt(2.0),
    key(800, WaveLow).tilt(-1.0), key(990, WaveHigh).tilt(2.0), key(1_300, WaveHigh).tilt(2.0), key(1_420, Stand).tall(0.95), key(1_600, Stand),
];
const STRETCH: &[Key] = &[
    key(0, Stand), key(260, Blink).tall(0.9), key(620, Blink).tall(1.08), key(1_250, Blink).tall(1.08), key(1_480, Stand).tall(0.96), key(1_700, Stand),
];
const MOMENTS: [&[Key]; 5] = [LOOK_ABOUT, SWAY, LITTLE_HOP, HELLO, STRETCH];

/// A pause in the work: it looks up from the laptop, thinking.
const PONDER: &[Key] = &[
    key(0, TypeLeft), key(110, Think).tall(0.92), key(270, Think).tilt(2.5), key(1_500, Think).tilt(2.5), key(1_900, Think).tilt(-2.0), key(2_700, Think).tilt(-2.0),
    key(2_830, TypeLeft).tall(0.92), key(3_000, TypeLeft),
];
/// Two hops with its hand up, then it waits, waggling the hand.
const ASKING: &[Key] = &[
    key(0, Ask), key(130, Ask).tall(0.86), key(310, Ask).up(0.2), key(490, Ask).falls(), key(570, Ask).tall(0.87), key(740, Ask).up(0.14), key(890, Ask).falls(),
    key(970, Ask).tall(0.91), key(1_130, Ask), key(1_500, Ask), key(1_650, Ask).tilt(5.0), key(1_850, Ask).tilt(-4.0), key(2_050, Ask).tilt(5.0),
    key(2_250, Ask).tilt(-3.0), key(2_450, Ask), key(3_600, Ask),
];
const HOORAY: &[Key] = &[
    key(0, Joy), key(140, Joy).tall(0.82), key(350, Jump).up(0.3), key(430, Jump).up(0.3), key(620, Joy).falls(), key(700, Joy).tall(0.82), key(890, Jump).up(0.22),
    key(1_060, Joy).falls(), key(1_140, Joy).tall(0.86), key(1_300, Joy).tall(1.04), key(1_440, Joy).tilt(-5.0), key(1_700, Joy).tilt(5.0), key(1_960, Joy).tilt(-4.0),
    key(2_200, Joy), key(2_700, Joy), key(2_800, Stand).tall(0.94), key(HOORAY_MS, Stand),
];
const HOORAY_MS: u64 = 2_980;
/// Its shoulders drop with a sigh, and it shakes its head.
const STUCK: &[Key] = &[
    key(0, Sad), key(2_200, Sad), key(2_700, Sad).tall(1.03), key(3_500, Sad).tall(0.94), key(4_300, Sad), key(5_000, Sad), key(5_250, Sad).tilt(-3.0),
    key(5_650, Sad).tilt(3.0), key(6_000, Sad).tilt(-2.0), key(6_300, Sad), key(9_000, Sad),
];

const SQUEEZED: &[Key] = &[key(0, Joy), key(90, Joy).tall(0.8), key(200, Joy).tall(0.9), key(350, Joy).tall(0.86)];
const NUZZLE: &[Key] = &[
    key(0, Joy).tall(0.86), key(180, Joy).tilt(-7.0).across(-0.03), key(420, Joy).tilt(7.0).across(0.03), key(660, Joy).tilt(-7.0).across(-0.03),
    key(900, Joy).tilt(7.0).across(0.03), key(1_140, Joy).tilt(-4.0), key(1_350, Joy), key(1_500, Joy),
];
const LEAN_LEFT: &[Key] = &[key(0, Joy).tall(0.86), key(280, Joy).tilt(-10.0).across(-0.05), key(1_000, Joy).tilt(-10.0).across(-0.05), key(1_250, Joy).tilt(2.0), key(1_400, Joy)];
const LEAN_RIGHT: &[Key] = &[key(0, Joy).tall(0.86), key(280, Joy).tilt(10.0).across(0.05), key(1_000, Joy).tilt(10.0).across(0.05), key(1_250, Joy).tilt(-2.0), key(1_400, Joy)];
const MELT: &[Key] = &[key(0, Joy).tall(0.86), key(200, Sleep).tall(0.84), key(520, Sleep).tall(0.93), key(900, Sleep).tall(0.88), key(1_350, Sleep).tall(0.93), key(1_700, Sleep)];
const BOUNCE: &[Key] = &[
    key(0, Jump).tall(0.86), key(170, Jump).up(0.24), key(340, Joy).falls(), key(410, Joy).tall(0.84), key(580, Jump).up(0.18), key(730, Joy).falls(),
    key(800, Joy).tall(0.87), key(950, Jump).up(0.11), key(1_070, Joy).falls(), key(1_140, Joy).tall(0.92), key(1_300, Joy), key(1_500, Joy),
];
/// Over once in the air, and a proud little hop after it.
const FLIP: &[Key] = &[
    key(0, Joy).tall(0.86), key(130, Joy).tall(0.76), key(330, Jump).up(0.3).tilt(90.0).even(), key(500, Jump).up(0.34).tilt(180.0).even(), key(670, Jump).up(0.27).tilt(270.0).even(),
    key(840, Joy).tilt(360.0).even(), key(841, Joy).even(), key(920, Joy).tall(0.76), key(1_080, Joy).tall(1.07), key(1_200, Jump).up(0.1), key(1_310, Joy).falls(),
    key(1_380, Joy).tall(0.92), key(1_500, Joy), key(1_600, Joy),
];
const STARTLED: &[Key] = &[
    key(0, Sad).tall(1.06), key(110, Sad).up(0.17).tall(1.08), key(250, Sad).falls(), key(320, Sad).tall(0.88), key(400, Sad).across(-0.025), key(460, Sad).across(0.025),
    key(520, Sad).across(-0.02), key(580, Sad).across(0.02), key(640, Sad).across(-0.01), key(700, Sad), key(1_200, Sad),
];
const WELCOME_BACK: &[Key] = &[
    key(0, Sleep), key(140, Stand).tall(0.86), key(360, Joy).tall(1.1), key(560, Joy), key(640, WaveLow), key(780, WaveHigh).tilt(3.0), key(940, WaveLow).tilt(-2.0),
    key(1_100, WaveHigh).tilt(3.0), key(1_260, WaveLow).tilt(-2.0), key(1_420, WaveHigh).tilt(3.0), key(1_600, WaveHigh),
];
const LANDED: &[Key] = &[key(0, Jump).tall(1.05), key(90, Joy).tall(0.74), key(230, Joy).tall(1.09), key(360, Stand).tall(0.94), key(LANDED_MS, Stand)];
pub const LANDED_MS: u64 = 480;

/// A rest is told in beats this long: most hold a blink or two, every fourth something more.
const REST_BEAT_MS: u64 = 3_600;
const REST_MOMENT_EVERY: u64 = 4;
const BLINK_MS: u64 = 130;
/// Work, in beats: a burst of typing and a breath, and every fifth beat a look up.
const WORK_BEAT_MS: u64 = 4_200;
const WORK_PONDER_EVERY: u64 = 5;

fn roll(beat: u64, salt: u32) -> f64 {
    seeded(0.43, beat as u32, salt)
}

/// `stance` held no longer than the beat it is in.
fn within(stance: Stance, left_ms: u64) -> Stance {
    Stance { holds_ms: Some(stance.holds_ms.map_or(left_ms, |ms| ms.min(left_ms))), ..stance }
}

fn resting(t: u64) -> Stance {
    let (beat, at) = (t / REST_BEAT_MS, t % REST_BEAT_MS);
    let left = REST_BEAT_MS - at;
    if beat % REST_MOMENT_EVERY == REST_MOMENT_EVERY - 1 {
        // Never the same one twice running.
        let nth = beat / REST_MOMENT_EVERY;
        let step = |n: u64| 1 + (roll(n, 5) * (MOMENTS.len() - 1) as f64) as usize;
        let pick = (0..=nth % 64).map(step).sum::<usize>() % MOMENTS.len();
        return within(play(MOMENTS[pick], at), left);
    }
    let first = 300 + (roll(beat, 1) * 2_600.0) as u64;
    let second = (roll(beat, 2) > 0.72).then_some(first + 2 * BLINK_MS);
    for open in [Some(first), second].into_iter().flatten() {
        if at < open {
            return key(at, Stand).stance(Some(open - at));
        }
        if at < open + BLINK_MS {
            return key(at, Blink).stance(Some(open + BLINK_MS - at));
        }
    }
    key(at, Stand).stance(Some(left))
}

fn working(t: u64) -> Stance {
    let (beat, at) = (t / WORK_BEAT_MS, t % WORK_BEAT_MS);
    let left = WORK_BEAT_MS - at;
    if beat % WORK_PONDER_EVERY == WORK_PONDER_EVERY - 1 {
        return within(play(PONDER, at), left);
    }
    // Keys at an uneven patter, its body dipping a touch with every other one, then a breath.
    let burst = 2_700 + (roll(beat, 3) * 800.0) as u64;
    let (mut from, mut stroke) = (0u64, 0u32);
    while from < burst {
        let next = from + 85 + (seeded(0.71, stroke, beat as u32) * 95.0) as u64;
        if at < next {
            let pose = if stroke.is_multiple_of(2) { TypeLeft } else { TypeRight };
            let tall = if stroke % 4 < 2 { 1.0 } else { 0.982 };
            return key(at, pose).tall(tall).stance(Some(next - at));
        }
        (from, stroke) = (next, stroke + 1);
    }
    key(at, TypeLeft).stance(Some(left))
}

/// The breaths of a doze it takes before it lies still for the night.
const DOZE_BREATH_MS: u64 = 3_600;
pub const DOZE_BREATHES_MS: u64 = 17 * DOZE_BREATH_MS;

fn dozing(t: u64) -> Stance {
    if t >= DOZE_BREATHES_MS {
        return key(0, Sleep).stance(None);
    }
    // Ten drawings a second are plenty for a breath.
    let left = 100 - t % 100;
    let t = t - t % 100;
    let breath = (t % DOZE_BREATH_MS) as f64 / DOZE_BREATH_MS as f64;
    let tall = 1.0 + 0.012 * (1.0 - (breath * std::f64::consts::TAU).cos());
    key(0, Sleep).tall(tall).stance(Some(left))
}

/// A sleeping buddy's z's `t` ms into its doze: across the pet (-1 to 1), up (0 at its head, 1 at the top), size and how
/// much shows. None once it lies still.
pub fn zs(t: u64) -> Vec<super::play::Heart> {
    if t >= DOZE_BREATHES_MS {
        return Vec::new();
    }
    const EACH_MS: u64 = 2_400;
    (0..3)
        .filter_map(|i| {
            let own = t.checked_sub(i * EACH_MS / 3)?;
            // The last breath's z's go out before it lies still.
            (t - own % EACH_MS + EACH_MS <= DOZE_BREATHES_MS).then_some(())?;
            let k = (own % EACH_MS) as f64 / EACH_MS as f64;
            Some(super::play::Heart { x: 0.34 + 0.4 * k + 0.05 * (k * 9.0).sin(), up: k, size: 0.55 + 0.45 * k, alpha: (k / 0.15).min(1.0) * ((1.0 - k) / 0.35).min(1.0) })
        })
        .collect()
}

/// How long a new mood's little give in the knees lasts: it covers the change of pose.
const SETTLE_MS: u64 = 260;

fn settled(stance: Stance, t: u64) -> Stance {
    if t >= SETTLE_MS {
        return stance;
    }
    let k = t as f64 / SETTLE_MS as f64;
    let tall = stance.tall * (1.0 - 0.11 * (k * std::f64::consts::PI * 1.5).cos() * (1.0 - k));
    Stance { tall, wide: 1.0 + (1.0 - tall) * 0.7, holds_ms: Some(0), ..stance }
}

/// The buddy `t` ms into what it is doing. `still`, when the person asked for less motion: the mood's pose alone.
pub fn stance(doing: Doing, t: u64, still: bool) -> Stance {
    if still {
        let pose = match doing {
            Doing::Resting | Doing::Finished | Doing::Landed => Stand,
            Doing::Working => TypeLeft,
            Doing::Asking => Ask,
            Doing::Stuck | Doing::Act("startle") => Sad,
            Doing::Act("peek") => Think,
            Doing::Act("doze") => Sleep,
            Doing::Act("back") => WaveHigh,
            Doing::Squeezed | Doing::Act(_) => Joy,
            Doing::Carried { .. } => Jump,
        };
        return key(0, pose).stance(None);
    }
    let looped = |script: &[Key]| {
        let whole = script[script.len() - 1].at;
        within(play(script, t % whole), whole - t % whole)
    };
    match doing {
        Doing::Resting => settled(resting(t), t),
        Doing::Working => settled(working(t), t),
        Doing::Asking => looped(ASKING),
        Doing::Finished if t < HOORAY_MS => play(HOORAY, t),
        Doing::Finished => resting(t - HOORAY_MS),
        Doing::Stuck => settled(looped(STUCK), t),
        Doing::Squeezed => play(SQUEEZED, t),
        Doing::Act("nuzzle") => play(NUZZLE, t),
        Doing::Act("lean-left") => play(LEAN_LEFT, t),
        Doing::Act("lean-right") => play(LEAN_RIGHT, t),
        Doing::Act("melt") => play(MELT, t),
        Doing::Act("bounce") => play(BOUNCE, t),
        Doing::Act("flip") => play(FLIP, t),
        Doing::Act("startle") => play(STARTLED, t),
        Doing::Act("peek") => {
            let turn = 260.min(PEEK_MS);
            play(&[key(0, Think).tall(0.93), key(turn, Think).tilt(5.0).across(0.04), key(PEEK_MS - 260, Think).tilt(5.0).across(0.04), key(PEEK_MS, Think)], t)
        }
        Doing::Act("back") => play(WELCOME_BACK, t),
        Doing::Act("doze") => settled(dozing(t), t),
        Doing::Act(_) => key(0, Joy).stance(None),
        Doing::Carried { tilt } => Stance { tilt, hung: true, ..key(0, Jump).stance(Some(0)) },
        Doing::Landed => play(LANDED, t),
    }
}

/// How a carried pet hangs from the pointer: it swings out behind a quick move and settles back.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Swing {
    pub tilt: f64,
    speed: f64,
}

/// The furthest it swings out, in degrees: its feet stay inside the pet's window.
pub const SWING_MOST: f64 = 16.0;

impl Swing {
    /// The hand moved `dx` points across.
    pub fn pulled(&mut self, dx: f64) {
        self.speed += dx * 5.0;
    }

    /// `ms` pass: gravity brings it back, the air slows it.
    pub fn step(&mut self, ms: u64) {
        // Short steps, so a late frame swings no further than two on time.
        for _ in 0..ms.min(200) / 4 {
            let dt = 0.004;
            self.speed += (-130.0 * self.tilt - 9.0 * self.speed) * dt;
            self.tilt = (self.tilt + self.speed * dt).clamp(-SWING_MOST, SWING_MOST);
        }
    }

    pub fn at_rest(&self) -> bool {
        self.tilt.abs() < 0.2 && self.speed.abs() < 2.0
    }
}

#[cfg(test)]
#[path = "a_pixel_buddy_moves_like_a_living_thing_tests.rs"]
mod a_pixel_buddy_moves_like_a_living_thing_tests;
