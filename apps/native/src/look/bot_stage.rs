//! Frame scheduler and animation state for rig-drawn bots and Codex Buddy.
//!
//! Zero UI toolkit rendering logic here: this module advances pure `locust_core::bot_rig`
//! and `locust_core::buddy_moves` rigs for visible bot slots and asks `rune::Tx` for the
//! next frame **only** when a visible bot is actively working or finishing a transition.
//! Resting bots stay settled with zero wakeups.

use locust_core::bot_rig::{
    bot_motion, crt_rule, everyday_face, face_box, flash_fade, flash_for, is_motionless, moment_every,
    phosphor_for, power_on_light, rest_pose, step_lag, worn_activity, working_lead, BodyConductor, BodyWants,
    BotAvatarPose, BotAvatarSim, BotAvatarState, BotMood, BotMotionLevel, CrtKind, EverydayFace, EverydayFaceLife,
    FaceActivity, FaceChanges, FrameBeat, GlanceHold, GlanceSide, Lag, PowerOnLight, Pull, ShownFace,
    BOT_FRAMES_PER_SECOND, CRT_FLICK_S, GLAD_HOP, HOP_MS, JumpSpec, LAG_REST, NOTICE_DWELL_MS, POWER_ON_S, PRESENCE_MIN, RECEIVED_GLANCE_MS,
};
use locust_core::face_life::{beat_pick, idle_pick, ListenHold, MomentClock, MomentPick};
use locust_core::bot_rig::pointer_pull;
use locust_core::bot_spec::{outline_of, seed_of, Phosphor};
use locust_core::buddy_moves::{
    glance_look, screen_face_for, OldTweensCleanup, PetScreenAsk, PetScreenConductor, ScreenRectF, CODEX_BUDDY,
};
use locust_core::buddy_rig::{BuddyPose, REST_POSE};
use locust_core::bot_spec::BotFace;
use rune::Tx;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

const FULL_STEP_MS: u64 = crate::look::motion::BOT_STAGE_FULL_FRAME_MS;
const SUBTLE_STEP_MS: u64 = crate::look::motion::BOT_STAGE_SUBTLE_FRAME_MS;
/// How many steps a second a working row's shimmer takes.
const BAND_RATE: i64 = 1000 / crate::working_shimmer::FRAME_MS as i64;
const HOVER_PEEK_S: f64 = crate::look::motion::BOT_STAGE_HOVER_PEEK_SECONDS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresenceDot {
    Working,
    Waiting,
    Blocked,
}

#[derive(Debug, Clone)]
pub struct BotSnapshot {
    pub pose: BotAvatarPose,
    pub eyes: Option<[String; 2]>,
    pub tone: Phosphor,
    pub flash: Option<(Phosphor, f64)>,
    pub flash_progress: f64,
    pub power_on: Option<PowerOnLight>,
    pub shut: f64,
    pub lag_y: f64,
    pub screen: bool,
    pub plush: bool,
    pub s_seconds: f64,
}

#[derive(Debug, Clone)]
pub struct BuddySnapshot {
    pub pose: BuddyPose,
    pub look: f64,
    pub eyes: [String; 2],
    pub tone: Phosphor,
    pub flash: Option<(Phosphor, f64)>,
    pub flash_progress: f64,
    pub power_on: Option<PowerOnLight>,
    pub shut: f64,
    pub glass: Option<ScreenRectF>,
    pub screen: bool,
    pub s_seconds: f64,
}

/// The parts of a face's drawing the view chooses: `BotDrawSpec` or `BuddyDrawSpec` without the pose, which the stage
/// steps itself.
#[derive(Debug, Clone, PartialEq)]
pub enum FaceDrawing {
    Bot { shape: String, face: BotFace, hue: String, size: f32, light_theme: bool, presence: Option<PresenceDot>, ring: bool },
    Buddy { hue: String, size: f32, light_theme: bool, presence: Option<PresenceDot>, ring: bool },
}

/// What the view last drew a face with, and the drawing the window shows for it (`rune::LiveShape`). A face the view
/// handed over in its last build moves by poll drawing its next pose into `live`, with no rebuild (speed-2 row 1).
/// `this_build` is cleared by `begin_frame` and set again when the view hands the face over (`live_face`); a slot the
/// view drew some other way (a puppet) keeps asking for a rebuild.
#[derive(Default)]
struct Drawn {
    with: Option<FaceDrawing>,
    live: Option<rune::LiveShape>,
    this_build: bool,
    /// A bot's lit body (`bot_body`), behind `live`, and the pose and finish it was last warped for.
    body: Option<rune::Pixels>,
    body_at: Option<([u64; 8], bool)>,
    /// How many times the body was warped: a face at rest warps none.
    warps: u64,
    /// The body is placed by the GPU (`live_body_placed`): its picture is painted for the head's turn alone, and
    /// only when that turn moves a step.
    placed: bool,
    turn_at: Option<(i64, i64, bool)>,
    /// Where the view last placed it: a step that moves it has the view built again.
    place_at: Option<super::bots::bot_body::BodyPlace>,
}

impl Drawn {
    fn hand_over(&mut self, with: FaceDrawing, shape: rune::Shape) -> rune::LiveShape {
        if self.with.as_ref() != Some(&with) {
            self.body_at = None;
            self.turn_at = None;
        }
        self.with = Some(with);
        self.this_build = true;
        match &self.live {
            Some(live) => {
                live.set(shape);
                live.clone()
            }
            None => self.live.insert(rune::LiveShape::new(shape)).clone(),
        }
    }

    /// The lit body for `spec`, warped again only when its pose or finish moved since the last time.
    fn body_for(&mut self, spec: &super::bots::BotDrawSpec<'_>) -> rune::Pixels {
        let pixels = self.body.get_or_insert_with(rune::Pixels::new).clone();
        let at = (super::bots::bot_body::body_pose_key(spec), spec.snap.plush);
        if self.body_at != Some(at) {
            super::bots::bot_body::paint_bot_body(&pixels, spec, super::bots::bot_body::BODY_SCALE);
            self.body_at = Some(at);
            self.warps += 1;
        }
        pixels
    }

    /// The body's picture for `spec`'s head turn (`bot_body::turn_only`), painted again only when the turn moved a
    /// `TURN_STEP`, and where the GPU puts it this frame.
    fn turned_body(&mut self, spec: &super::bots::BotDrawSpec<'_>) -> (rune::Pixels, super::bots::bot_body::BodyPlace) {
        use super::bots::bot_body;
        self.placed = true;
        let pixels = self.body.get_or_insert_with(rune::Pixels::new).clone();
        let key = bot_body::turn_key(spec);
        if self.turn_at != Some(key) {
            let snap = bot_body::turn_only(spec);
            let turned = super::bots::BotDrawSpec { snap: &snap, ..*spec };
            bot_body::paint_bot_body(&pixels, &turned, bot_body::BODY_SCALE);
            self.turn_at = Some(key);
            self.warps += 1;
        }
        let place = bot_body::body_place(spec);
        self.place_at = Some(place);
        (pixels, place)
    }

    /// Draws `snap` into the window's drawing; false when the view must draw it (nothing handed over this build).
    fn publish_bot(&mut self, _slot_key: &str, snap: &BotSnapshot) -> bool {
        let (true, Some(FaceDrawing::Bot { shape, face, hue, size, light_theme, presence, ring }), Some(live)) =
            (self.this_build, self.with.clone(), self.live.clone())
        else {
            return false;
        };
        let spec = super::bots::BotDrawSpec { shape: &shape, face, hue: &hue, size, light_theme, presence, ring, snap };
        let drawn = super::bots::draw_bot_face_shape(&spec);
        #[cfg(test)]
        super::faces::note_drawn(_slot_key, &drawn);
        live.set(drawn);
        // A placed body is painted and placed when the view builds (`turned_body`): a step that moves or turns it
        // has the view built again; one that moves only the face's marks draws through the live shape alone.
        if self.placed {
            use super::bots::bot_body;
            return self.place_at == Some(bot_body::body_place(&spec)) && self.turn_at == Some(bot_body::turn_key(&spec));
        }
        self.body_for(&spec);
        true
    }

    fn publish_buddy(&self, _slot_key: &str, snap: &BuddySnapshot) -> bool {
        let (true, Some(FaceDrawing::Buddy { hue, size, light_theme, presence, ring }), Some(live)) =
            (self.this_build, &self.with, &self.live)
        else {
            return false;
        };
        let drawn = super::bots::draw_buddy_shape(&super::bots::BuddyDrawSpec {
            hue,
            size: *size,
            light_theme: *light_theme,
            presence: *presence,
            ring: *ring,
            snap,
        });
        #[cfg(test)]
        super::faces::note_drawn(_slot_key, &drawn);
        live.set(drawn);
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DesiredState {
    activity: FaceActivity,
    glance: Option<GlanceSide>,
    motion: BotMotionLevel,
    screen: bool,
    plush: bool,
}

/// What a view says about a face's everyday life (TeammateBot.tsx 417-422): its size, and whether it is the face you are
/// typing to (`hears`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LifeAsk {
    pub size: f32,
    pub hears: bool,
    /// Keeps the face stepping while the app is awake and motion is not reduced, idle or not, as a `<Bot>` that is not
    /// `paused` does (Bot.tsx 2005-2045): it blinks, drifts and looks about between its moments. False rests as before.
    pub live: bool,
    /// How far apart its moments at rest come, in seconds (least, most), in place of the motion level's own
    /// (`moment_every`). The buddy spaces them out: each moment runs the whole rig for a few seconds, and a pet that
    /// sits on screen all day paid about 1.5% CPU for one every 7-14 s (Colin, 4 Dec: rarer moments).
    pub moments_every: Option<(f64, f64)>,
}

/// A face's everyday life (faceLife.ts): its moments at rest, its beats at work, whether it listens, and the face they
/// make (`everyday_face`).
struct FaceLife {
    /// From PRESENCE_MIN a face is a presence, the teammate itself: it has its moments (TeammateBot.tsx 287-292).
    presence: bool,
    hears: bool,
    /// `LifeAsk::live`: steps on while awake (`live_now`).
    live: bool,
    /// `LifeAsk::moments_every`.
    moments_every: Option<(f64, f64)>,
    pick: MomentPick,
    moments: MomentClock,
    beats: MomentClock,
    listen: ListenHold,
    /// Until when the app is awake for a face's own life (`useAwake`), as the stage was last told; None while it rests.
    awake_until: Option<f64>,
    /// A face it wears in place of its everyday one, whatever its activity (`BotStage::wear`).
    worn: Option<EverydayFace>,
    /// Whether the worn face came with a flip, drawn head over heels.
    tumbles: bool,
    face: EverydayFace,
}

impl FaceLife {
    fn new(ask: LifeAsk, activity: FaceActivity) -> Self {
        Self {
            presence: ask.size >= PRESENCE_MIN,
            hears: ask.hears,
            live: ask.live,
            moments_every: ask.moments_every,
            pick: idle_pick,
            moments: MomentClock::default(),
            beats: MomentClock::default(),
            listen: ListenHold::default(),
            awake_until: None,
            worn: None,
            tumbles: false,
            face: everyday_face(worn_activity(activity), EverydayFaceLife::default()),
        }
    }
}

struct BotSlot {
    /// Whose face it is: another teammate in the same place gets a rig of its own.
    id: String,
    seed: f64,
    life: FaceLife,
    desired: DesiredState,
    sim: BotAvatarSim,
    changes: FaceChanges,
    conductor: BodyConductor,
    lag: Lag,
    /// The body's height and its speed at the last step, which a screen's eyes trail (Bot.tsx 1460-1472).
    body: Option<(f64, f64)>,
    /// The rig's own clock, the seconds it has been stepped (Bot.tsx `rigTime`).
    rig_time: f64,
    /// Whether it was last asked to hop, and whether that hop is still to come (Bot.tsx `hopWanted`).
    hops_asked: bool,
    hop_wanted: bool,
    /// When a hop's held-back turn returns, on the rig's clock (Bot.tsx `spinBackAt`).
    spin_back: Option<f64>,
    start_s: f64,
    last_step_s: f64,
    last_change_count: u32,
    boot_at: Option<f64>,
    boot_span: f64,
    hovered: bool,
    hover_started_s: Option<f64>,
    hover_noticed_s: Option<f64>,
    hover_until_s: Option<f64>,
    /// The handoff glance and when it was given (Bot.tsx `aim.glance`, `glancedAt`).
    glance: GlanceHold,
    /// Where the pointer pulls the gaze while it is over the face (Bot.tsx `pointerPull`), once it has moved there.
    pull: Option<Pull>,
    seen_this_frame: bool,
    // The actual face intersects the viewport and is outside active modal coverage.
    visible: bool,
    settled: bool,
    cached: BotSnapshot,
    bounces: bool,
    drawn: Drawn,
    /// Hops flattened to a gentle bob (`set_grounded`).
    grounded: bool,
    /// How tall it stands of its own height (`set_pressed`): 1 but for the give of a landing.
    pressed: f64,
}

struct BuddySlot {
    id: String,
    seed: f64,
    desired: DesiredState,
    /// The handoff glance and when it was given (PetSprite.tsx `glanced`).
    glance: GlanceHold,
    conductor: PetScreenConductor,
    start_s: f64,
    last_step_s: f64,
    hovered: bool,
    hover_started_s: Option<f64>,
    hover_noticed_s: Option<f64>,
    hover_until_s: Option<f64>,
    seen_this_frame: bool,
    // The actual face intersects the viewport and is outside active modal coverage.
    visible: bool,
    settled: bool,
    cached: BuddySnapshot,
    drawn: Drawn,
}

struct StageInner {
    now_s: f64,
    /// Until when the app is awake for faces' own lives (`set_awake`).
    awake_until: Option<f64>,
    /// A key was pressed in the composer since the last poll (`note_typing`).
    typed: bool,
    /// Every wake asked for a face at rest, as the time it was asked for.
    #[cfg(test)]
    rest_asks: Vec<f64>,
    beat_full: FrameBeat,
    beat_subtle: FrameBeat,
    /// The side faces' beat while a working row's shimmer moves: the shimmer's own, so one picture serves both.
    beat_with_band: FrameBeat,
    /// How often a fully moving face steps, in ms (`FULL_STEP_MS` unless `step_every_frame`).
    full_step_ms: u64,
    bots: HashMap<String, BotSlot>,
    buddies: HashMap<String, BuddySlot>,
    reduced_snap_pending: bool,
    /// When the faces last stepped (ms), so every poll asks for the same next step.
    stepped_ms: f64,
    /// The shared 15/30Hz grid slot this stage has already requested. A
    /// different cadence (or a sleeping stage) must not borrow an old slot.
    paint_step: Option<(u32, i64)>,
    wake_count: u64,
    old_tweens: OldTweensCleanup,
    #[cfg(test)]
    old_tweens_removed: Vec<String>,
}

impl Default for StageInner {
    fn default() -> Self {
        Self {
            now_s: 0.0,
            awake_until: None,
            typed: false,
            #[cfg(test)]
            rest_asks: Vec::new(),
            beat_full: FrameBeat::new(BOT_FRAMES_PER_SECOND),
            beat_subtle: FrameBeat::new(BOT_FRAMES_PER_SECOND / 2.0),
            beat_with_band: FrameBeat::new(BAND_RATE as f64),
            full_step_ms: FULL_STEP_MS,
            bots: HashMap::new(),
            buddies: HashMap::new(),
            reduced_snap_pending: false,
            stepped_ms: f64::NEG_INFINITY,
            paint_step: None,
            wake_count: 0,
            old_tweens: OldTweensCleanup::new(),
            #[cfg(test)]
            old_tweens_removed: Vec::new(),
        }
    }
}

pub struct BotStage {
    inner: RefCell<StageInner>,
}

impl Default for BotStage {
    fn default() -> Self {
        Self {
            inner: RefCell::new(StageInner::default()),
        }
    }
}

#[cfg(test)]
fn shown_face_for(activity: FaceActivity, screen: bool) -> ShownFace {
    shown_face_from(&everyday_face(activity, EverydayFaceLife::default()), activity, screen)
}

/// The change a face makes for `face` (Bot's `eyes`, `phosphor` and `blinkKey`): its eyes only on a screen.
fn shown_face_from(face: &EverydayFace, worn: FaceActivity, screen: bool) -> ShownFace {
    ShownFace {
        pair: face.eyes.filter(|_| screen).map(|[a, b]| [a.to_owned(), b.to_owned()]),
        tone: if screen { phosphor_for(worn) } else { Phosphor::Cyan },
        key: Some(face.key.clone()),
    }
}

/// Whether a live face steps on now: asked to (`LifeAsk::live`) and the app is awake. Reduced motion is the caller's.
fn live_now(life: &FaceLife, now_s: f64) -> bool {
    life.live && life.awake_until.is_some_and(|until| now_s < until)
}

/// Steps the face's life to `now_s` (TeammateBot.tsx 417-423) and answers whether the face it makes changed. At rest it
/// listens while you type to it, and otherwise has a moment now and then; at work, a beat of another face between the
/// leads. Only a presence, only while the app is awake, and never while you point at it.
fn refresh_face(slot: &mut BotSlot, now_s: f64) -> bool {
    let worn = worn_activity(slot.desired.activity);
    let noticed = follows(slot);
    let motion = slot.desired.motion;
    let life = &mut slot.life;
    let awake = life.awake_until.is_some_and(|until| now_s < until);
    let at_rest = worn == FaceActivity::Idle;
    let listening = life.listen.listening(now_s, life.hears && at_rest);
    let moment = life.moments.at(
        now_s,
        at_rest && life.presence && !noticed && !listening && awake,
        slot.seed,
        life.moments_every.unwrap_or_else(|| moment_every(motion)),
        life.pick,
    );
    let beat = life.beats.at(
        now_s,
        worn == FaceActivity::Working && life.presence && !noticed && awake,
        slot.seed,
        working_lead(motion),
        beat_pick,
    );
    let face = life.worn.clone().unwrap_or_else(|| everyday_face(worn, EverydayFaceLife { noticed, listening, moment, beat }));
    let changed = face != life.face;
    life.face = face;
    changed
}

/// When a resting face's life next changes: a moment's start or end, a beat's, or the end of its listening. A time past
/// when the app rests is never asked for.
fn next_life_change(slot: &BotSlot, now_s: f64) -> Option<f64> {
    let life = &slot.life;
    // Listening ends on its own clock, awake or not (faceLife.ts:87).
    [life.moments.next_change(), life.beats.next_change()]
        .into_iter()
        .flatten()
        .filter(|at| life.awake_until.is_some_and(|until| *at < until))
        .chain(life.listen.next_change(now_s))
        .reduce(f64::min)
}

/// TeammateBot's `follows`: the pointer rested on the face long enough to be noticed, and is still on it.
fn follows(slot: &BotSlot) -> bool {
    slot.hovered && slot.hover_noticed_s.is_some()
}

fn build_bot_snapshot(
    slot: &mut BotSlot,
    now_s: f64,
    dt_s: f64,
    reduced_motion: bool,
    hover_notice: bool,
) -> BotSnapshot {
    build_bot_frame(slot, now_s, dt_s, reduced_motion, hover_notice, false)
}

/// `pose` with its hops and flips flattened into a gentle bob: a fifth of the lift, a third of the squash, the rest as
/// it was (it still tilts, leans and looks about). The buddy's ghost, which jumps only when it needs you (Colin, 2 Dec:
/// "Jumping is usually something you do when you try to get someone's attention").
fn grounded(pose: BotAvatarPose) -> BotAvatarPose {
    BotAvatarPose {
        y: pose.y * GROUNDED_LIFT,
        sx: 1.0 + (pose.sx - 1.0) * GROUNDED_SQUASH,
        sy: 1.0 + (pose.sy - 1.0) * GROUNDED_SQUASH,
        ..pose
    }
}

/// `pose` pressed to `tall` of its height with its hem where it was, a little wider for it.
fn pressed(pose: BotAvatarPose, tall: f64) -> BotAvatarPose {
    /// From the body's middle to its hem, in the pose's own units.
    const TO_HEM: f64 = 38.0;
    BotAvatarPose { y: pose.y + (1.0 - tall) * TO_HEM, sx: pose.sx * (1.0 + (1.0 - tall) * 0.7), sy: pose.sy * tall, ..pose }
}

const GROUNDED_LIFT: f64 = 0.2;
const GROUNDED_SQUASH: f64 = 0.33;

/// A new bot's first picture: Bot.tsx draws once before its clock's first step (`draw()`, 2007), so the face shows the
/// rig as it was made, upright, not a step taken at no time. That step would show a working bot's hop at phase 0, its
/// landing squash (1.16 wide, 0.82 high), which flattened the ghost's hem in the picker's preview.
fn first_bot_snapshot(slot: &mut BotSlot, now_s: f64, reduced_motion: bool) -> BotSnapshot {
    build_bot_frame(slot, now_s, 0.0, reduced_motion, false, true)
}

fn build_bot_frame(
    slot: &mut BotSlot,
    now_s: f64,
    dt_s: f64,
    reduced_motion: bool,
    hover_notice: bool,
    first: bool,
) -> BotSnapshot {
    let desired = slot.desired;
    refresh_face(slot, now_s);
    let face = slot.life.face.clone();
    let worn = worn_activity(desired.activity);
    // A face answering you or having a moment moves though its activity would keep it still (EverydayFace `lively`).
    // A live face steps on while awake (Bot.tsx's unpaused `<Bot>`), so it is never still then.
    let still = reduced_motion || (is_motionless(worn) && !face.lively && !live_now(&slot.life, now_s));
    let motion = bot_motion(worn, desired.motion);
    let target_state = face.state.unwrap_or(motion.state);
    slot.sim.set_state(target_state);
    slot.conductor.set_ways(desired.screen, reduced_motion);
    // How often it flips by itself (Bot.tsx 2454-2456). The desk buddy, which spaces its moments out, keeps the rig's own.
    let flips_every = motion.jump_every.filter(|_| slot.life.moments_every.is_none()).unwrap_or(JumpSpec::default().every);
    slot.sim.set_jump(JumpSpec { every: flips_every, ..slot.sim.jump() });
    if slot.hops_asked != motion.hops {
        slot.hops_asked = motion.hops;
        slot.hop_wanted = motion.hops && !reduced_motion;
    }
    // Bot.tsx 2393-2400, in its order: a glance while it holds, then the pointer for a face that has noticed it
    // (TeammateBot `follows`: the pointer rested NOTICE_DWELL_MS on it and has not left), then nothing.
    // A moment's or a beat's own glance comes after a handoff's (TeammateBot.tsx 466: `glance ?? face.glance`).
    let held = slot.glance.aim(now_s).or(face.glance);
    let follows = follows(slot);
    if !still || hover_notice || held.is_some() || follows {
        if let Some(glance) = held {
            slot.sim.set_pointer(glance.x, glance.y, 1.0);
        } else if follows && let Some(pull) = slot.pull {
            slot.sim.set_pointer(pull.x, pull.y, pull.strength);
        } else {
            slot.sim.set_pointer(0.0, 0.0, 0.0);
        }
        if !first {
            slot.sim.update(dt_s.min(0.1));
        }
    } else {
        slot.sim.set_pointer(0.0, 0.0, 0.0);
        if reduced_motion {
            slot.sim.pose = rest_pose(target_state);
        } else if !first {
            slot.sim.update(dt_s.min(0.1));
        }
    }

    if !first && !reduced_motion {
        // The rig lives at most 0.05 s a step, however late the step comes.
        slot.rig_time += dt_s.min(0.05);
        if slot.spin_back.is_some_and(|at| slot.rig_time >= at) {
            slot.spin_back = None;
            slot.sim.set_jump(JumpSpec { every: flips_every, ..JumpSpec::default() });
        }
    }

    let rel_s = (now_s - slot.start_s).max(0.0);
    let sample_s = if reduced_motion { 0.0 } else { rel_s };
    let wanted = shown_face_from(&face, worn, desired.screen);
    let flash = if desired.screen {
        flash_for(worn)
    } else {
        None
    };
    let prev_key = slot.changes.shown().key.clone();
    let change = slot
        .changes
        .at(sample_s, wanted, flash, slot.boot_at, slot.boot_span);
    if change.count != slot.last_change_count {
        slot.last_change_count = change.count;
        if sample_s > 0.0
            && desired.screen
            && let Some(kind) = crt_rule(slot.seed, prev_key.as_deref(), Some(&face.key), change.count)
        {
            slot.boot_at = Some(sample_s);
            slot.boot_span = match kind {
                CrtKind::On => POWER_ON_S,
                CrtKind::Flick => CRT_FLICK_S,
            };
        }
    }

    let mood = face.mood.or(if hover_notice {
        Some(BotMood::Curious)
    } else {
        None
    });
    // A beat eases the body off the hop (TeammateBot.tsx 327-335: its state is the rig's default).
    let beat = face.key.starts_with("working:") || slot.life.worn.is_some();
    slot.bounces = motion.bounces && !beat && !still;
    let body_wants = BodyWants {
        mood,
        hop: slot.hop_wanted && !still,
        // Bot.tsx's `paused` is false while a glance is given: a face at rest turns to look, then rests again.
        resting: still && !hover_notice && held.is_none(),
        glancing: held.is_some() || hover_notice,
    };
    let rig_pose = if reduced_motion {
        rest_pose(BotAvatarState::Default)
    } else {
        slot.sim.pose
    };
    let frame = slot.conductor.frame(
        sample_s,
        &change,
        rig_pose,
        Some(slot.sim.heading()),
        body_wants,
    );

    if frame.changed && !first && !reduced_motion {
        slot.sim.blink_now(frame.blink);
    }
    if frame.hop {
        slot.hop_wanted = false;
        // The library's own jump with no turn in it (Bot.tsx 2325-2330); its turn comes back once it has landed.
        if !slot.grounded {
            slot.sim.set_jump(JumpSpec { every: flips_every, ..GLAD_HOP });
            slot.sim.poke();
            slot.spin_back = Some(slot.rig_time + HOP_MS as f64 / 1000.0);
        }
    }

    // A screen's eyes trail the body's rise and fall, by its change of speed (Bot.tsx 1460-1472). The rig carries bare eyes.
    if reduced_motion || !desired.screen {
        slot.lag = LAG_REST;
        slot.body = None;
    } else if dt_s > 0.0 {
        let y = frame.pose.y;
        let speed = match slot.body {
            Some((at, speed)) if dt_s <= 0.1 => {
                let now = (y - at) / dt_s;
                slot.lag = step_lag(slot.lag, dt_s, 0.0, now - speed);
                now
            }
            _ => {
                slot.lag = LAG_REST;
                0.0
            }
        };
        slot.body = Some((y, speed));
    }

    let active_flash = slot.changes.flash();
    let flash_progress = active_flash
        .map(|(_, at)| flash_fade((sample_s - at).max(0.0)))
        .unwrap_or(1.0);
    let power_on = slot.boot_at.and_then(|start| {
        if sample_s >= start && sample_s < start + slot.boot_span {
            let phase = (sample_s - start) / slot.boot_span;
            Some(power_on_light(phase))
        } else {
            None
        }
    });

    let active_eyes = change.eyes.or_else(|| slot.changes.shown().pair.clone());

    slot.settled =
        reduced_motion || (still && !hover_notice && held.is_none() && !follows && frame.settled && power_on.is_none()
            && slot.spin_back.is_none() && !slot.hop_wanted);

    let mut pose = if slot.grounded { grounded(frame.pose) } else { frame.pose };
    // Only a flip asked for through `wear` tumbles: every other jump keeps the ghost upright (Colin, 2 Dec).
    if slot.life.tumbles && !slot.grounded {
        pose.roll += slot.sim.poked_tumble();
    }
    if slot.pressed != 1.0 {
        pose = pressed(pose, slot.pressed);
    }
    BotSnapshot {
        pose,
        eyes: active_eyes,
        tone: slot.changes.shown().tone,
        flash: active_flash,
        flash_progress,
        power_on,
        shut: change.shut,
        lag_y: slot.lag.y,
        screen: desired.screen,
        plush: desired.plush,
        s_seconds: sample_s,
    }
}

fn build_buddy_snapshot(
    slot: &mut BuddySlot,
    now_s: f64,
    reduced_motion: bool,
    hover_notice: bool,
) -> BuddySnapshot {
    let desired = slot.desired;
    let rel_s = if reduced_motion {
        0.0
    } else {
        (now_s - slot.start_s).max(0.0)
    };
    let still = reduced_motion || (is_motionless(desired.activity) && !hover_notice);
    // A glance holds GLANCE_HOLD_MS from when it was given, then his eyes come back (ScreenPet 779-784).
    let held = slot.glance.side_now(now_s);
    let mut ask = PetScreenAsk::from_activity(
        if hover_notice {
            "receiving"
        } else {
            desired.activity.as_str()
        },
        if hover_notice {
            FaceActivity::Receiving
        } else {
            desired.activity
        },
        held.and_then(glance_look),
        desired.motion,
    );
    if !desired.screen {
        ask.eyes = None;
        ask.flash = None;
    }
    let turned = if hover_notice && held.is_none() { Some(GlanceSide::Right) } else { held };
    let seed = slot.seed;
    let crt_cb = move |from: Option<&str>, to: &str, count: u32| crt_rule(seed, from, Some(to), count);
    let frame = slot.conductor.frame(
        rel_s,
        &ask,
        turned,
        if desired.screen { Some(&crt_cb) } else { None },
    );
    let (pose, look) = if reduced_motion {
        (REST_POSE, 0.0)
    } else {
        (frame.rig.pose, frame.rig.look)
    };
    slot.settled = reduced_motion || (still && frame.settled && frame.booting.is_none());

    BuddySnapshot {
        pose,
        look,
        eyes: frame.pair,
        tone: if desired.screen {
            phosphor_for(desired.activity)
        } else {
            Phosphor::Cyan
        },
        flash: slot.conductor.active_flash(),
        flash_progress: slot.conductor.active_flash()
            .map_or(1.0, |(_, at)| flash_fade((rel_s - at).max(0.0))),
        power_on: frame.booting.map(power_on_light),
        shut: frame.squash,
        glass: frame.glass,
        screen: desired.screen,
        s_seconds: rel_s,
    }
}

impl BotStage {
    pub fn begin_frame(&self) {
        let mut inner = self.inner.borrow_mut();
        for slot in inner.bots.values_mut() {
            slot.seen_this_frame = false;
            slot.drawn.this_build = false;
        }
        for slot in inner.buddies.values_mut() {
            slot.seen_this_frame = false;
            slot.drawn.this_build = false;
        }
    }

    /// The view drew the face in `slot_key` with `with`, as `shape`: the drawing the window shows it by
    /// (`rune::canvas_live`), which poll redraws as the face moves, so a moving face rebuilds nothing. None when the
    /// stage has no such face (its snapshot was not asked for this build): draw `shape` as it is.
    pub fn live_face(&self, slot_key: &str, with: FaceDrawing, shape: rune::Shape) -> Option<rune::LiveShape> {
        let mut inner = self.inner.borrow_mut();
        let drawn = match with {
            FaceDrawing::Bot { .. } => &mut inner.bots.get_mut(slot_key)?.drawn,
            FaceDrawing::Buddy { .. } => &mut inner.buddies.get_mut(slot_key)?.drawn,
        };
        Some(drawn.hand_over(with, shape))
    }

    /// The lit body behind the bot face in `slot_key` (`live_face` handed it over this build): the stage keeps it and
    /// warps it again only as the face's pose moves.
    pub fn live_body(&self, slot_key: &str, spec: &super::bots::BotDrawSpec<'_>) -> Option<rune::Pixels> {
        let mut inner = self.inner.borrow_mut();
        let drawn = &mut inner.bots.get_mut(slot_key)?.drawn;
        Some(drawn.body_for(spec))
    }

    /// The rig pose `slot_key`'s face was last drawn in.
    #[cfg(test)]
    pub fn drawn_pose(&self, slot_key: &str) -> Option<BotAvatarPose> {
        self.inner.borrow().bots.get(slot_key).map(|slot| slot.cached.pose)
    }

    /// The material of the last drawn rig, for a mounted window witness.
    #[cfg(test)]
    pub fn drawn_plush(&self, slot_key: &str) -> Option<bool> {
        self.inner.borrow().bots.get(slot_key).map(|slot| slot.cached.plush)
    }

    /// `live_body`, placed by the GPU: the picture is painted for the head's turn alone (`bot_body::turn_only`) and
    /// only when it turns a step, and the returned place shifts, stretches and tilts it (`bot_body::lit_bot_placed`).
    pub fn live_body_placed(&self, slot_key: &str, spec: &super::bots::BotDrawSpec<'_>) -> Option<(rune::Pixels, super::bots::bot_body::BodyPlace)> {
        let mut inner = self.inner.borrow_mut();
        let drawn = &mut inner.bots.get_mut(slot_key)?.drawn;
        Some(drawn.turned_body(spec))
    }

    /// How many times the body behind `slot_key`'s face has been warped.
    #[cfg(test)]
    pub fn body_warps(&self, slot_key: &str) -> u64 {
        self.inner.borrow().bots.get(slot_key).map_or(0, |slot| slot.drawn.warps)
    }

    pub fn set_hover(&self, key: &str, hovered: bool) {
        let mut inner = self.inner.borrow_mut();
        let now_s = inner.now_s;
        if let Some(slot) = inner.bots.get_mut(key) {
            slot.hovered = hovered;
            if hovered {
                slot.hover_started_s = Some(now_s);
                slot.hover_until_s = Some(now_s + HOVER_PEEK_S);
                slot.settled = false;
            } else {
                slot.hover_started_s = None;
                slot.hover_noticed_s = None;
                slot.hover_until_s = None;
                slot.pull = None;
                slot.settled = false;
            }
        }
        if let Some(slot) = inner.buddies.get_mut(key) {
            slot.hovered = hovered;
            if hovered {
                slot.hover_started_s = Some(now_s);
                slot.hover_until_s = Some(now_s + HOVER_PEEK_S);
                slot.settled = false;
            } else {
                slot.hover_started_s = None;
                slot.hover_noticed_s = None;
                slot.hover_until_s = None;
                slot.settled = false;
            }
        }
    }

    /// The pointer moved to (`x`, `y`) in the face's own points, on a face drawn `size` square (Bot.tsx's
    /// `pointermove` and `pointerPull`, measured from the face's overscanned box).
    pub fn point_at(&self, key: &str, x: f64, y: f64, size: f64) {
        let mut inner = self.inner.borrow_mut();
        if let Some(slot) = inner.bots.get_mut(key) {
            slot.pull = Some(pointer_pull(face_box(size), x, y));
            if follows(slot) {
                slot.settled = false;
            }
        }
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn snapshot_bot(
        &self,
        slot_key: &str,
        id: &str,
        activity: FaceActivity,
        glance: Option<GlanceSide>,
        motion: BotMotionLevel,
        screen: bool,
        plush: bool,
        reduced_motion: bool,
    ) -> BotSnapshot {
        self.snapshot_rig(slot_key, id, activity, glance, motion, screen, plush, reduced_motion, true, LifeAsk::default())
    }

    /// `snapshot_bot` for a face that lives its everyday life (faceLife.ts): at `life.size`, hearing the composer when
    /// `life.hears`.
    #[allow(clippy::too_many_arguments)]
    pub fn snapshot_bot_living(
        &self,
        slot_key: &str,
        id: &str,
        activity: FaceActivity,
        glance: Option<GlanceSide>,
        motion: BotMotionLevel,
        screen: bool,
        plush: bool,
        reduced_motion: bool,
        life: LifeAsk,
    ) -> BotSnapshot {
        self.snapshot_rig(slot_key, id, activity, glance, motion, screen, plush, reduced_motion, true, life)
    }

    /// A worn puppet's rig (`PetPuppet.tsx`): a bot's, with a screen (its conductor answers as a screen's), and no
    /// shape's turn, since a drawing has none (PetPuppet makes its `BotAvatarSim` without `setTurn`).
    #[allow(clippy::too_many_arguments)]
    pub fn snapshot_puppet(
        &self,
        slot_key: &str,
        id: &str,
        activity: FaceActivity,
        glance: Option<GlanceSide>,
        motion: BotMotionLevel,
        plush: bool,
        reduced_motion: bool,
        life: LifeAsk,
    ) -> BotSnapshot {
        self.snapshot_rig(slot_key, id, activity, glance, motion, true, plush, reduced_motion, false, life)
    }

    #[allow(clippy::too_many_arguments)]
    fn snapshot_rig(
        &self,
        slot_key: &str,
        id: &str,
        activity: FaceActivity,
        glance: Option<GlanceSide>,
        motion: BotMotionLevel,
        screen: bool,
        plush: bool,
        reduced_motion: bool,
        turned: bool,
        life: LifeAsk,
    ) -> BotSnapshot {
        let mut inner = self.inner.borrow_mut();
        let now_s = inner.now_s;
        let awake_until = inner.awake_until;
        let desired = DesiredState {
            activity,
            glance,
            motion,
            screen,
            plush,
        };
        let fresh = || {
            let seed = seed_of(id);
            let mut face_life = FaceLife::new(life, activity);
            face_life.awake_until = awake_until;
            let shown = shown_face_from(&face_life.face, worn_activity(activity), screen);
            let resting_at_start = (is_motionless(activity) && !live_now(&face_life, now_s)) || reduced_motion;
            let motion_now = bot_motion(worn_activity(activity), motion);
            let mut sim = BotAvatarSim::new(seed, face_life.face.state.unwrap_or(motion_now.state));
            // Bot.tsx: `sim.setTurn(outline.turn)` once, when the rig is made.
            if turned {
                sim.set_turn(outline_of(id).turn);
            }
            let changes = FaceChanges::new(shown);
            let conductor = BodyConductor::new(seed, screen, reduced_motion, resting_at_start);
            let pose = sim.pose;
            let cached = BotSnapshot {
                pose,
                eyes: changes.shown().pair.clone(),
                tone: changes.shown().tone,
                flash: None,
                flash_progress: 1.0,
                power_on: None,
                shut: 0.0,
                lag_y: 0.0,
                screen,
                plush,
                s_seconds: 0.0,
            };
            let mut slot = BotSlot {
                id: id.to_owned(),
                seed,
                life: face_life,
                desired,
                sim,
                changes,
                conductor,
                lag: LAG_REST,
                body: None,
                rig_time: 0.0,
                hops_asked: false,
                hop_wanted: false,
                spin_back: None,
                start_s: now_s,
                last_step_s: now_s,
                last_change_count: 0,
                boot_at: None,
                boot_span: POWER_ON_S,
                hovered: false,
                hover_started_s: None,
                hover_noticed_s: None,
                hover_until_s: None,
                glance: GlanceHold::default(),
                pull: None,
                seen_this_frame: true,
                visible: true,
                settled: resting_at_start,
                cached,
                drawn: Drawn::default(),
                grounded: false,
                pressed: 1.0,
                bounces: false,
            };
            if slot.glance.give(glance, now_s) {
                slot.settled = false;
            }
            slot.cached = first_bot_snapshot(&mut slot, now_s, reduced_motion);
            slot
        };
        // Another teammate where this one was: a rig of its own, in the place, under the pointer and in the drawing it had.
        if let Some(held) = inner.bots.get_mut(slot_key).filter(|slot| slot.id != id) {
            let old = std::mem::replace(held, fresh());
            held.visible = old.visible;
            held.hovered = old.hovered;
            held.hover_started_s = old.hover_started_s;
            held.hover_noticed_s = old.hover_noticed_s;
            held.hover_until_s = old.hover_until_s;
            held.pull = old.pull;
            held.grounded = old.grounded;
            held.pressed = old.pressed;
            held.drawn = old.drawn;
        }
        let entry = inner.bots.entry(slot_key.to_owned()).or_insert_with(fresh);
        entry.seen_this_frame = true;
        let presence = life.size >= PRESENCE_MIN;
        if (entry.life.presence, entry.life.hears, entry.life.live) != (presence, life.hears, life.live) {
            entry.life.presence = presence;
            entry.life.hears = life.hears;
            entry.life.live = life.live;
            entry.settled = false;
        }
        entry.life.moments_every = life.moments_every;
        // A new glance wakes a face at rest (Bot.tsx 2476-2481: `wake.current?.()`).
        let glanced = entry.glance.give(glance, now_s);
        if glanced {
            entry.settled = false;
        }
        if entry.desired != desired {
            let changed_activity = entry.desired.activity != desired.activity;
            entry.desired = desired;
            if changed_activity || glanced || !is_motionless(desired.activity) {
                entry.settled = false;
            }
            let hover_notice = entry
                .hover_noticed_s
                .zip(entry.hover_until_s)
                .is_some_and(|(_, u)| now_s < u);
            entry.cached = build_bot_snapshot(entry, now_s, 0.0, reduced_motion, hover_notice);
        }
        if reduced_motion && !entry.settled {
            entry.cached = build_bot_snapshot(entry, now_s, 0.0, true, false);
        }
        entry.cached.clone()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn snapshot_buddy(
        &self,
        slot_key: &str,
        id: &str,
        activity: FaceActivity,
        glance: Option<GlanceSide>,
        motion: BotMotionLevel,
        screen: bool,
        plush: bool,
        reduced_motion: bool,
    ) -> BuddySnapshot {
        let mut inner = self.inner.borrow_mut();
        let mut forgotten_name: Option<String> = None;
        let _ = inner.old_tweens.forget_once(|name| {
            forgotten_name = Some(name.to_owned());
        });
        #[cfg(test)]
        if let Some(name) = forgotten_name {
            inner.old_tweens_removed.push(name);
        }
        #[cfg(not(test))]
        let _ = forgotten_name;
        let now_s = inner.now_s;
        let desired = DesiredState {
            activity,
            glance,
            motion,
            screen,
            plush,
        };
        let fresh = || {
            let seed = seed_of(id);
            let ask = PetScreenAsk::from_activity(
                activity.as_str(),
                activity,
                glance.and_then(glance_look),
                motion,
            );
            let face = screen_face_for(CODEX_BUDDY.id).expect("codex-buddy screen table");
            let conductor = PetScreenConductor::new(face, seed, &ask);
            let resting_at_start = is_motionless(activity) || reduced_motion;
            let cached = BuddySnapshot {
                pose: REST_POSE,
                look: 0.0,
                eyes: ["|".to_owned(), "|".to_owned()],
                tone: Phosphor::Cyan,
                flash: None,
                flash_progress: 1.0,
                power_on: None,
                shut: 0.0,
                glass: None,
                screen,
                s_seconds: 0.0,
            };
            let mut slot = BuddySlot {
                id: id.to_owned(),
                seed,
                desired,
                glance: GlanceHold::default(),
                conductor,
                start_s: now_s,
                last_step_s: now_s,
                hovered: false,
                hover_started_s: None,
                hover_noticed_s: None,
                hover_until_s: None,
                seen_this_frame: true,
                visible: true,
                settled: resting_at_start,
                cached,
                drawn: Drawn::default(),
            };
            slot.glance.give(glance, now_s);
            slot.cached = build_buddy_snapshot(&mut slot, now_s, reduced_motion, false);
            slot
        };
        // Another teammate where this one was, as in `snapshot`: its own animation, in the place it had.
        if let Some(held) = inner.buddies.get_mut(slot_key).filter(|slot| slot.id != id) {
            let old = std::mem::replace(held, fresh());
            held.visible = old.visible;
            held.hovered = old.hovered;
            held.hover_started_s = old.hover_started_s;
            held.hover_noticed_s = old.hover_noticed_s;
            held.hover_until_s = old.hover_until_s;
            held.drawn = old.drawn;
        }
        let entry = inner.buddies.entry(slot_key.to_owned()).or_insert_with(fresh);
        entry.seen_this_frame = true;
        // The hold starts when a glance is given (ScreenPet 738-742). A new glance is also a new `desired`, so the
        // pet is rebuilt and woken below, and its conductor is not settled while he is turned.
        entry.glance.give(glance, now_s);
        if entry.desired != desired {
            let changed_activity = entry.desired.activity != desired.activity;
            entry.desired = desired;
            if changed_activity || !is_motionless(desired.activity) {
                entry.settled = false;
            }
            let hover_notice = entry
                .hover_noticed_s
                .zip(entry.hover_until_s)
                .is_some_and(|(_, u)| now_s < u);
            entry.cached = build_buddy_snapshot(entry, now_s, reduced_motion, hover_notice);
        }
        if reduced_motion && !entry.settled {
            entry.cached = build_buddy_snapshot(entry, now_s, true, false);
        }
        entry.cached.clone()
    }

    /// Whether the app is awake for faces' own lives (`useAwake`, the cover's rule), and until when: None while it rests.
    /// Asked before each `poll`.
    /// Flattens the hops of the bot in `slot_key` into a gentle bob (`grounded`), or lets it hop again.
    pub fn set_grounded(&self, slot_key: &str, grounded: bool) {
        if let Some(slot) = self.inner.borrow_mut().bots.get_mut(slot_key) {
            slot.grounded = grounded;
        }
    }

    /// How far the bot in `slot_key` turns when it looks about: its own shape's (`sim.setTurn(outline.turn)`).
    pub fn turn_as(&self, slot_key: &str, shape: &str) {
        if let Some(slot) = self.inner.borrow_mut().bots.get_mut(slot_key) {
            slot.sim.set_turn(outline_of(shape).turn);
        }
    }

    /// Presses the bot in `slot_key` to `tall` of its height, its hem where it was: the buddy put down after a carry.
    pub fn set_pressed(&self, slot_key: &str, tall: f64) {
        if let Some(slot) = self.inner.borrow_mut().bots.get_mut(slot_key)
            && slot.pressed != tall
        {
            slot.pressed = tall;
            slot.settled = false;
        }
    }

    /// Steps a fully moving face `per_second` times a second instead of the bot beat's 30: the buddy's ghost, whose
    /// float moves on every display frame, stepped at 30 its body moved on alternate frames to the float, and juddered.
    pub fn step_at(&self, per_second: f64) {
        let mut inner = self.inner.borrow_mut();
        let step_ms = (1000.0 / per_second).floor() as u64;
        if inner.full_step_ms != step_ms {
            inner.beat_full = FrameBeat::new(per_second);
            inner.full_step_ms = step_ms;
        }
    }

    /// Puts `face` on a bot in place of its everyday one until told otherwise (`None`), and flips it once as the face
    /// goes on if `flip`: the buddy's answer to a pat. Said again on every step, only a new face changes anything.
    pub fn wear(&self, slot_key: &str, face: Option<EverydayFace>, flip: bool) {
        if let Some(slot) = self.inner.borrow_mut().bots.get_mut(slot_key)
            && slot.life.worn != face
        {
            slot.life.worn = face;
            slot.life.tumbles = flip;
            if flip {
                slot.sim.poke();
            }
        }
    }

    /// The mounted canvas reports its own intersection. Keep the rig and
    /// pose, but a clipped or covered slot is not an animation clock owner.
    pub(super) fn set_visible(&self, key: &str, visible: bool) -> bool {
        let mut inner = self.inner.borrow_mut();
        let now = inner.now_s;
        if let Some(slot) = inner.bots.get_mut(key) {
            if slot.visible == visible { return false; }
            slot.visible = visible;
            slot.last_step_s = now;
            if !visible {
                slot.life.moments.stop(); slot.life.beats.stop();
                slot.pull = None;
                slot.hovered = false; slot.hover_started_s = None;
                slot.hover_noticed_s = None; slot.hover_until_s = None;
            }
            return true;
        }
        if let Some(slot) = inner.buddies.get_mut(key) {
            if slot.visible == visible { return false; }
            slot.visible = visible;
            slot.last_step_s = now;
            if !visible {
                slot.hovered = false; slot.hover_started_s = None;
                slot.hover_noticed_s = None; slot.hover_until_s = None;
            }
            return true;
        }
        false
    }

    pub fn set_awake(&self, until: Option<f64>) {
        self.inner.borrow_mut().awake_until = until;
    }

    /// A key pressed in the composer (`noteTyping`): the face you are typing to listens, from the next poll.
    pub fn note_typing(&self) {
        self.inner.borrow_mut().typed = true;
    }

    pub fn poll(&self, now_s: f64, reduced_motion: bool, focused: bool, tx: &mut Tx) -> bool {
        self.poll_with_band(now_s, reduced_motion, focused, false, tx)
    }

    /// The main window's working band shares the clock with the face stage.
    /// Detached Buddy retains its own cadence, and callers with no band pass
    /// false. This changes requested paint times, not the sampled pose math.
    pub fn poll_with_band(&self, now_s: f64, reduced_motion: bool, focused: bool, band: bool, tx: &mut Tx) -> bool {
        let mut inner = self.inner.borrow_mut();
        inner.now_s = now_s;
        let awake_until = inner.awake_until;
        let typed = std::mem::take(&mut inner.typed);
        inner.bots.retain(|_, slot| slot.seen_this_frame);
        inner.buddies.retain(|_, slot| slot.seen_this_frame);

        if reduced_motion {
            inner.paint_step = None;
            if inner.reduced_snap_pending {
                inner.reduced_snap_pending = false;
                for slot in inner.bots.values_mut() {
                    slot.cached = build_bot_snapshot(slot, now_s, 0.0, true, false);
                }
                for slot in inner.buddies.values_mut() {
                    slot.cached = build_buddy_snapshot(slot, now_s, true, false);
                }
                return true;
            }
            return false;
        }
        inner.reduced_snap_pending = true;

        if !focused {
            inner.paint_step = None;
            return false;
        }

        let dwell_s = (NOTICE_DWELL_MS as f64) / 1000.0;
        let received_s = (RECEIVED_GLANCE_MS as f64) / 1000.0;
        let mut any_full = false;
        let mut any_subtle = false;
        let mut rest_wake: Option<f64> = None;

        for slot in inner.bots.values_mut() {
            if !slot.visible { continue; }
            // The app rested since the last poll (the time it was awake until has passed): its timers stopped then,
            // so on waking the next moment is a whole gap away (faceLife.ts:164-166), never one long overdue.
            if slot.life.awake_until.is_some_and(|until| now_s >= until) {
                slot.life.moments.stop();
                slot.life.beats.stop();
            }
            slot.life.awake_until = awake_until;
            if typed && slot.life.hears {
                slot.life.listen.hear(now_s);
            }
            // Its life moved on: a moment came or went, it began or stopped listening. That change is drawn.
            if refresh_face(slot, now_s) {
                slot.settled = false;
            }
            if slot.hovered
                && slot.hover_noticed_s.is_none()
                && slot
                    .hover_started_s
                    .is_some_and(|start| now_s - start >= dwell_s)
            {
                slot.hover_noticed_s = Some(now_s);
                slot.hover_until_s = Some(now_s + received_s);
                slot.settled = false;
            }
            let hover_active = slot
                .hover_until_s
                .is_some_and(|until| now_s < until)
                || slot.hovered;
            // A live face steps on while awake though it is idle and settled (Bot.tsx's unpaused `<Bot>`); made while the
            // app rested, it settled at once, so waking must unsettle it here or it would never step again.
            let live = live_now(&slot.life, now_s);
            if live {
                slot.settled = false;
            }
            let active = !is_motionless(slot.desired.activity) || !slot.settled || hover_active;
            if active {
                if slot.desired.motion == BotMotionLevel::Full {
                    any_full = true;
                } else {
                    any_subtle = true;
                }
            } else if let Some(at) = next_life_change(slot, now_s) {
                rest_wake = Some(rest_wake.map_or(at, |soonest: f64| soonest.min(at)));
            }
        }
        for slot in inner.buddies.values_mut() {
            if !slot.visible { continue; }
            if slot.hovered
                && slot.hover_noticed_s.is_none()
                && slot
                    .hover_started_s
                    .is_some_and(|start| now_s - start >= dwell_s)
            {
                slot.hover_noticed_s = Some(now_s);
                slot.hover_until_s = Some(now_s + received_s);
                slot.settled = false;
            }
            let hover_active = slot
                .hover_until_s
                .is_some_and(|until| now_s < until)
                || slot.hovered;
            let active = !is_motionless(slot.desired.activity) || !slot.settled || hover_active;
            if active {
                if slot.desired.motion == BotMotionLevel::Full {
                    any_full = true;
                } else {
                    any_subtle = true;
                }
            }
        }

        if !any_full && !any_subtle {
            inner.paint_step = None;
            // Every face rests: nothing is drawn, and the one wake asked for is when a face's life next changes
            // (faceLife.ts's timers). Asked again by every poll until then, it is the same deadline (`wake_after`).
            if let Some(at) = rest_wake {
                tx.wake_after(Duration::from_secs_f64((at - now_s).max(0.0)));
                #[cfg(test)]
                inner.rest_asks.push(at);
            }
            return false;
        }

        let now_ms = now_s * 1000.0;
        let step_due = if any_full {
            inner.beat_full.due(now_ms)
        } else if band {
            inner.beat_with_band.due(now_ms)
        } else {
            inner.beat_subtle.due(now_ms)
        };
        let step_ms = if any_full {
            inner.full_step_ms
        } else {
            SUBTLE_STEP_MS
        };
        // The next step comes `step_ms` after the last one, whatever woke this poll. Asked `step_ms` from every poll,
        // each frame something else drew (a hover, a reply) started another chain of wakes beside the steps' own, and
        // the chains piled up to a frame every vsync for a face that steps 30 times a second (speed-2 row 1).
        if step_due {
            inner.stepped_ms = now_ms;
        }
        if any_full && inner.full_step_ms != FULL_STEP_MS {
            // The ghost's deliberately faster full-frame presentation is
            // not part of the window's ordinary 15/20/30 shared rhythm.
            inner.paint_step = None;
            let next_ms = (inner.stepped_ms + step_ms as f64 - now_ms).clamp(1.0, step_ms as f64);
            tx.paint_after(Duration::from_secs_f64(next_ms / 1000.0));
            inner.wake_count += 1;
        } else {
            // 15 steps a second beside the shimmer's 20 made 30 pictures a second. On its beat a side face moves a
            // little more often, and the window draws a third less.
            let rate = if any_full { 30 } else if band { BAND_RATE as u32 } else { 15 };
            let next = crate::working_shimmer::grid_step(now_s, f64::from(rate)) + 1;
            // At a common grid point the band owns the wake. It has the
            // same target (not another frame a few nanoseconds later).
            // An unscheduled slot remains unscheduled in this stage so it
            // can be taken here if the band disappears in the meantime.
            if !(band && (next * BAND_RATE).rem_euclid(i64::from(rate)) == 0)
                && inner.paint_step != Some((rate, next))
            {
                inner.paint_step = Some((rate, next));
                tx.paint_after(Duration::from_secs_f64((next as f64 / f64::from(rate) - now_s).max(0.0)));
                inner.wake_count += 1;
            }
        }

        if !step_due {
            return false;
        }

        // Bot.tsx:2012–2029: a face beside a name is drawn on half the
        // full drawing beat even when a full face in the same window is
        // stepping every beat. Keep its simulation on that existing beat;
        // hold the presented snapshot (including across unrelated builds).
        let draw_subtle = !any_full || inner.beat_subtle.due(now_ms);
        // A face the view handed over is drawn here, into the drawing the window shows; any other needs the view.
        let mut redrawn = false;
        for (key, slot) in inner.bots.iter_mut() {
            if !slot.visible { continue; }
            let hover_notice = slot
                .hover_noticed_s
                .zip(slot.hover_until_s)
                .is_some_and(|(_, u)| now_s < u);
            let hover_active = hover_notice || slot.hovered;
            if is_motionless(slot.desired.activity) && slot.settled && !hover_active {
                slot.last_step_s = now_s;
                continue;
            }
            let dt = (now_s - slot.last_step_s).clamp(0.0, 0.1);
            slot.last_step_s = now_s;
            let was_bouncing = slot.bounces;
            let sample = build_bot_snapshot(slot, now_s, dt, false, hover_notice);
            redrawn |= was_bouncing != slot.bounces;
            if slot.desired.motion == BotMotionLevel::Full || draw_subtle {
                slot.cached = sample;
                redrawn |= !slot.drawn.publish_bot(key, &slot.cached);
            } else {
                // A transition may have finished on an undrawn step. Keep
                // its final frame owed until it is actually presented.
                slot.settled = false;
            }
        }
        for (key, slot) in inner.buddies.iter_mut() {
            if !slot.visible { continue; }
            let hover_notice = slot
                .hover_noticed_s
                .zip(slot.hover_until_s)
                .is_some_and(|(_, u)| now_s < u);
            let hover_active = hover_notice || slot.hovered;
            if is_motionless(slot.desired.activity) && slot.settled && !hover_active {
                slot.last_step_s = now_s;
                continue;
            }
            slot.last_step_s = now_s;
            let sample = build_buddy_snapshot(slot, now_s, false, hover_notice);
            if slot.desired.motion == BotMotionLevel::Full || draw_subtle {
                slot.cached = sample;
                redrawn |= !slot.drawn.publish_buddy(key, &slot.cached);
            } else {
                slot.settled = false;
            }
        }
        redrawn
    }

    /// The window time of the newest face drawing shown.
    #[cfg(test)]
    pub fn newest_drawing_s(&self) -> f64 {
        self.inner.borrow().bots.values().map(|slot| slot.cached.s_seconds).fold(0.0, f64::max)
    }

    #[cfg(test)]
    pub fn wake_count(&self) -> u64 {
        self.inner.borrow().wake_count
    }

    /// Whether the snapshot wants a working wrapper's bounce, not the body rig's hop.
    pub(super) fn bounces(&self, slot_key: &str) -> bool {
        self.inner.borrow().bots.get(slot_key).is_some_and(|slot| slot.bounces)
    }

    pub fn active_count(&self) -> usize {
        let inner = self.inner.borrow();
        let bots = inner
            .bots
            .values()
            .filter(|s| s.seen_this_frame && s.visible && (!is_motionless(s.desired.activity) || !s.settled))
            .count();
        let buddies = inner
            .buddies
            .values()
            .filter(|s| s.seen_this_frame && s.visible && (!is_motionless(s.desired.activity) || !s.settled))
            .count();
        bots + buddies
    }

    /// What a bot was last asked to show, for the window's own tests.
    #[cfg(test)]
    pub fn desired_activity(&self, key: &str) -> Option<FaceActivity> {
        self.inner.borrow().bots.get(key).map(|slot| slot.desired.activity)
    }

    /// Whether the mounted caller gave the face renderer a terminal screen.
    #[cfg(test)]
    pub fn desired_screen(&self, key: &str) -> Option<bool> {
        self.inner.borrow().bots.get(key).map(|slot| slot.desired.screen)
    }

    /// Where a bot's gaze is pulled now, (x, y, strength), for the window's own tests.
    /// The seed the face in `key` was made with (`seedOf` of the teammate it was drawn for).
    #[cfg(test)]
    pub fn seed(&self, key: &str) -> Option<f64> {
        self.inner.borrow().bots.get(key).map(|slot| slot.seed)
    }

    #[cfg(test)]
    pub fn pointer_target(&self, key: &str) -> Option<(f64, f64, f64)> {
        self.inner.borrow().bots.get(key).map(|slot| slot.sim.pointer_target())
    }

    #[cfg(test)]
    pub fn rig_state(&self, key: &str) -> Option<BotAvatarState> {
        self.inner.borrow().bots.get(key).map(|slot| slot.sim.state)
    }

    /// The rig itself, and whether a hop is under way on it.
    #[cfg(test)]
    pub fn rig(&self, key: &str) -> Option<(BotAvatarSim, bool)> {
        self.inner.borrow().bots.get(key).map(|slot| (slot.sim.clone(), slot.spin_back.is_some()))
    }

    /// How far a screen's eyes trail the body.
    #[cfg(test)]
    pub fn lag(&self, key: &str) -> Option<Lag> {
        self.inner.borrow().bots.get(key).map(|slot| slot.lag)
    }

    /// Whether a bot's last drawn frame had its eyes mid-blink (the rig's `blink_l`/`blink_r`, past half shut), for the
    /// window's own tests. `BotSnapshot::blinking` is something else: the face-change blink of a face with no screen.
    #[cfg(test)]
    pub fn last_blinking(&self, key: &str) -> Option<bool> {
        self.inner.borrow().bots.get(key).map(|slot| slot.cached.pose.blink_l.max(slot.cached.pose.blink_r) > 0.5)
    }

    /// Every wake asked for while every face rested, as the time it was asked for.
    #[cfg(test)]
    pub fn rest_asks(&self) -> Vec<f64> {
        self.inner.borrow().rest_asks.clone()
    }

    /// When a bot's screen last switched on, in the stage's time, and for how long (a flick is CRT_FLICK_S).
    #[cfg(test)]
    pub fn boot(&self, key: &str) -> Option<(f64, f64)> {
        let inner = self.inner.borrow();
        let slot = inner.bots.get(key)?;
        slot.boot_at.map(|at| (slot.start_s + at, slot.boot_span))
    }

    /// The key of the face a bot shows now (TeammateBot's EverydayFace `key`).
    #[cfg(test)]
    pub fn face_key(&self, key: &str) -> Option<String> {
        self.inner.borrow().bots.get(key).map(|slot| slot.life.face.key.clone())
    }

    #[cfg(test)]
    pub fn slot_count(&self) -> usize {
        let inner = self.inner.borrow();
        inner.bots.len() + inner.buddies.len()
    }
}

#[cfg(test)]
mod renderer_eye_tests {
    use super::*;

    // a-teammates-eyes-say-what-it-is-doing.test.ts, through the actual stage face projection.
    // apps/desktop/src/renderer/src/a-teammates-eyes-say-what-it-is-doing.test.ts:28
    // case: is a prompt and a block cursor at work, round eyes in thought, carets when done, `> <` when stuck, `o o` on you
    #[test]
    fn is_a_prompt_and_a_block_cursor_at_work_round_eyes_in_thought_carets_when_done_and_eyes_on_you() {
        use FaceActivity::*;
        let all = [Thinking, Working, Delegating, Responding, Waiting, Receiving, Blocked, Done, Idle];
        let shown: Vec<_> = all.into_iter().map(|activity| {
            shown_face_for(activity, true).pair.map(|p| p.concat()).unwrap_or("own".into())
        }).collect();
        assert_eq!(shown, ["••", ">▮", ">▮", "oo", "oo", "oo", "><", "^^", "own"]);
    }

    // apps/desktop/src/renderer/src/a-teammates-eyes-say-what-it-is-doing.test.ts:43
    // case: is drawn on a screen only (0.562): a face with no screen keeps its own eyes
    #[test]
    fn is_drawn_on_a_screen_only_a_face_with_no_screen_keeps_its_own_eyes() {
        assert_eq!(shown_face_for(FaceActivity::Working, true).pair, Some([">".into(), "▮".into()]));
        assert_eq!(shown_face_for(FaceActivity::Working, false).pair, None);
    }
}

#[cfg(test)]
mod first_frame_tests {
    use super::*;

    // Bot.tsx 2007: `draw()` before the clock's first step, so a new bot shows the rig as BotAvatarSim made it (sx = sy =
    // 1). Stepping it at no time gave a working bot its hop's landing squash, and the picker's 64-point ghost lost its hem.
    #[test]
    fn a_new_working_bot_is_first_drawn_upright_as_its_rig_was_made() {
        let stage = BotStage::default();
        let snap = stage.snapshot_bot("k", "ghost", FaceActivity::Working, None, BotMotionLevel::Full, false, false, false);
        assert_eq!((snap.pose.sx, snap.pose.sy), (1.0, 1.0));
    }

    #[test]
    fn its_clock_then_steps_it_into_the_hop() {
        let stage = BotStage::default();
        stage.snapshot_bot("k", "ghost", FaceActivity::Working, None, BotMotionLevel::Full, false, false, false);
        let mut inner = stage.inner.borrow_mut();
        let slot = inner.bots.get_mut("k").unwrap();
        let next = build_bot_snapshot(slot, 0.016, 0.016, false, false);
        assert!(next.pose.sx > 1.1 && next.pose.sy < 0.9, "landing squash on the first step: {:?}", (next.pose.sx, next.pose.sy));
    }
}

#[cfg(test)]
mod head_turn_tests {
    use super::*;

    fn stage_after(id: &str, glance: Option<GlanceSide>, frames: usize) -> BotStage {
        let stage = BotStage::default();
        for _ in 0..frames {
            stage.snapshot_bot("k", id, FaceActivity::Working, glance, BotMotionLevel::Full, false, false, false);
        }
        stage
    }

    // Bot.tsx:2262 sets the turn once from the shape; every library shape has 1 (every-bot-is-drawn-by-the-rig.test.ts:29).
    #[test]
    fn a_bot_keeps_its_shapes_head_turn_through_every_frame() {
        for id in ["clover", "droid", "hopper", "swarm"] {
            let stage = stage_after(id, None, 10);
            let inner = stage.inner.borrow();
            assert_eq!(inner.bots["k"].sim.turn(), outline_of(id).turn, "{id}");
        }
        let stage = stage_after("clover", None, 10);
        assert_eq!(stage.inner.borrow().bots["k"].sim.turn(), 1.0);
    }

    // TeammateBot.tsx:128-133 with Bot.tsx:2393-2395: a side is a pointer at full strength, and it never touches the turn.
    fn glanced(side: GlanceSide) -> (f64, f64, f64, f64) {
        let stage = stage_after("clover", Some(side), 3);
        let inner = stage.inner.borrow();
        let sim = &inner.bots["k"].sim;
        let (x, y, strength) = sim.pointer_target();
        (x, y, strength, sim.turn())
    }

    #[test]
    fn a_glance_to_the_left_points_the_gaze_left_and_leaves_the_turn_alone() {
        assert_eq!(glanced(GlanceSide::Left), (-1.0, 0.0, 1.0, 1.0));
    }

    #[test]
    fn a_glance_to_the_right_points_the_gaze_right_and_leaves_the_turn_alone() {
        assert_eq!(glanced(GlanceSide::Right), (1.0, 0.0, 1.0, 1.0));
    }

    #[test]
    fn a_glance_up_points_the_gaze_up_and_leaves_the_turn_alone() {
        assert_eq!(glanced(GlanceSide::Up), (0.0, -1.0, 1.0, 1.0));
    }

    #[test]
    fn a_glance_down_points_the_gaze_down_and_leaves_the_turn_alone() {
        assert_eq!(glanced(GlanceSide::Down), (0.0, 1.0, 1.0, 1.0));
    }

    /// The stage's own clock, driven as the window drives it: a snapshot each frame, then `poll` at `now_s`.
    fn frame(stage: &BotStage, activity: FaceActivity, glance: Option<GlanceSide>, now_s: f64) {
        let mut tx = rune::Tx::default();
        stage.begin_frame();
        stage.snapshot_bot("k", "clover", activity, glance, BotMotionLevel::Full, false, false, false);
        stage.poll(now_s, false, true, &mut tx);
    }

    fn target(stage: &BotStage) -> (f64, f64, f64) {
        stage.inner.borrow().bots["k"].sim.pointer_target()
    }

    // Bot.tsx:2394 and GLANCE_HOLD_MS (1.5 s): the glance holds from when it is given, then the eyes come back,
    // though the handoff that asked for it is still there.
    #[test]
    fn a_glance_lets_go_one_and_a_half_seconds_after_it_was_given() {
        let stage = BotStage::default();
        frame(&stage, FaceActivity::Working, None, 0.0);
        let mut t = 0.0;
        while t < 2.0 {
            t += 0.05;
            frame(&stage, FaceActivity::Working, Some(GlanceSide::Right), t);
            if t < 0.05 + 1.45 {
                assert_eq!(target(&stage), (1.0, 0.0, 1.0), "still held at {t:.2} s");
            }
        }
        assert_eq!(target(&stage), (0.0, 0.0, 0.0), "let go by 2 s, 1.95 s after it was given");
        // A different glance starts the hold again.
        frame(&stage, FaceActivity::Working, Some(GlanceSide::Left), t + 0.05);
        assert_eq!(target(&stage), (-1.0, 0.0, 1.0));
    }

    // Bot.tsx 2476-2481 wakes the face for a glance: a teammate at rest turns too, and comes to rest again.
    #[test]
    fn a_face_at_rest_wakes_for_a_glance_and_rests_again_once_it_lets_go() {
        let stage = BotStage::default();
        frame(&stage, FaceActivity::Idle, None, 0.0);
        frame(&stage, FaceActivity::Idle, Some(GlanceSide::Up), 0.05);
        frame(&stage, FaceActivity::Idle, Some(GlanceSide::Up), 0.1);
        assert_eq!(target(&stage), (0.0, -1.0, 1.0));
        assert!(!stage.inner.borrow().bots["k"].settled);
        let mut t = 0.1;
        while t < 6.0 {
            t += 0.05;
            frame(&stage, FaceActivity::Idle, Some(GlanceSide::Up), t);
        }
        assert_eq!(target(&stage), (0.0, 0.0, 0.0));
        assert!(stage.inner.borrow().bots["k"].settled, "at rest again");
    }

    // TeammateBot `follows` (NOTICE_DWELL_MS, then until the pointer leaves) and Bot.tsx:2396-2398 `pointerPull`
    // over the face's overscanned box: at 96 points, a pointer 48 points right of the head is looked at straight on,
    // full strength (every-bot-is-drawn-by-the-rig.test.ts:59-64).
    #[test]
    fn a_face_that_has_noticed_the_pointer_looks_toward_it_and_lets_go_when_it_leaves() {
        let stage = BotStage::default();
        frame(&stage, FaceActivity::Working, None, 0.0);
        stage.set_hover("k", true);
        // The head of a 96-point face sits 9.6 points below its middle.
        stage.point_at("k", 48.0 + 48.0, 48.0 + 9.6, 96.0);
        frame(&stage, FaceActivity::Working, None, 0.1);
        assert_eq!(target(&stage), (0.0, 0.0, 0.0), "not noticed before NOTICE_DWELL_MS");
        frame(&stage, FaceActivity::Working, None, 0.4);
        frame(&stage, FaceActivity::Working, None, 0.45);
        let (x, y, strength) = target(&stage);
        assert!((x - 0.5).abs() < 1e-9 && y.abs() < 1e-9 && strength == 1.0, "{x} {y} {strength}");
        stage.point_at("k", 48.0 - 96.0, 48.0 + 9.6, 96.0);
        frame(&stage, FaceActivity::Working, None, 0.5);
        let (x, _, strength) = target(&stage);
        assert!((x + 1.0).abs() < 1e-9 && strength == 1.0, "it follows the pointer to the left: {x} {strength}");
        stage.set_hover("k", false);
        frame(&stage, FaceActivity::Working, None, 0.55);
        assert_eq!(target(&stage), (0.0, 0.0, 0.0));
    }
}

/// The pet that takes another one's place in the window begins its own animation, as every other face does.
#[cfg(test)]
#[test]
fn another_pet_in_the_same_place_begins_afresh() {
    let stage = BotStage::default();
    let draw = |who: &str, now_s: f64| {
        stage.begin_frame();
        stage.snapshot_buddy("p", who, FaceActivity::Working, None, BotMotionLevel::Full, true, false, false);
        stage.poll(now_s, false, true, &mut rune::Tx::default());
    };
    for n in 0..=30 { draw("pip", f64::from(n) / 10.0); }
    let now = |stage: &BotStage| { let inner = stage.inner.borrow(); let slot = &inner.buddies["p"]; (slot.start_s, slot.seed, slot.visible) };
    let first = now(&stage);
    draw("pip", 3.1);
    assert_eq!(now(&stage), first, "the same pet goes on");
    draw("moss", 3.2);
    let second = now(&stage);
    assert!(second.0 >= 3.0 && second.1 == seed_of("moss"), "{second:?}");
    assert_eq!(second.2, first.2, "in the place the other had");
}

/// A pet's glance (PetSprite.tsx 117-120 and 183-187; ScreenPet 738-742 and 779-784): it holds `GLANCE_HOLD_MS` from
/// when it is given, then his eyes come back, though the handoff that asked for it is still there.
#[cfg(test)]
mod pet_glance_tests {
    use super::*;

    /// The stage's own clock, driven as the window drives it: a snapshot each frame, then `poll` at `now_s`.
    fn frame(stage: &BotStage, activity: FaceActivity, glance: Option<GlanceSide>, now_s: f64) {
        let mut tx = rune::Tx::default();
        stage.begin_frame();
        stage.snapshot_buddy("p", "pip", activity, glance, BotMotionLevel::Full, true, false, false);
        stage.poll(now_s, false, true, &mut tx);
    }

    /// Frames every 50 ms from `from` until `until`, asking for `glance` each time; the time reached.
    fn run(stage: &BotStage, activity: FaceActivity, glance: Option<GlanceSide>, from: f64, until: f64) -> f64 {
        let mut t = from;
        while t < until {
            t += 0.05;
            frame(stage, activity, glance, t);
        }
        t
    }

    fn look(stage: &BotStage) -> f64 {
        stage.inner.borrow().buddies["p"].cached.look
    }

    fn settled(stage: &BotStage) -> bool {
        stage.inner.borrow().buddies["p"].settled
    }

    #[test]
    fn a_pets_glance_holds_one_and_a_half_seconds_then_his_eyes_come_back() {
        let stage = BotStage::default();
        frame(&stage, FaceActivity::Working, None, 0.0);
        let t = run(&stage, FaceActivity::Working, Some(GlanceSide::Left), 0.0, 1.0);
        assert!(look(&stage) < -0.9, "looking left at {t:.2} s: {}", look(&stage));
        let t = run(&stage, FaceActivity::Working, Some(GlanceSide::Left), t, 1.5);
        assert!(look(&stage) < -0.9, "still held at {t:.2} s: {}", look(&stage));
        let t = run(&stage, FaceActivity::Working, Some(GlanceSide::Left), t, 3.0);
        assert!(look(&stage).abs() < 0.02, "back by {t:.2} s though still asked: {}", look(&stage));
    }

    #[test]
    fn a_different_glance_starts_a_pets_hold_again() {
        let stage = BotStage::default();
        frame(&stage, FaceActivity::Working, None, 0.0);
        let t = run(&stage, FaceActivity::Working, Some(GlanceSide::Left), 0.0, 3.0);
        assert!(look(&stage).abs() < 0.02, "let go: {}", look(&stage));
        let t = run(&stage, FaceActivity::Working, Some(GlanceSide::Right), t, t + 0.7);
        assert!(look(&stage) > 0.9, "looking right at {t:.2} s: {}", look(&stage));
    }

    #[test]
    fn a_pet_at_rest_wakes_for_a_glance_and_rests_again_once_it_lets_go() {
        let stage = BotStage::default();
        let t = run(&stage, FaceActivity::Idle, None, -0.05, 8.0);
        assert!(settled(&stage), "at rest before the glance");
        let t = run(&stage, FaceActivity::Idle, Some(GlanceSide::Right), t, t + 0.05);
        assert!(!settled(&stage), "woken by the glance");
        let t = run(&stage, FaceActivity::Idle, Some(GlanceSide::Right), t, t + 0.65);
        assert!(look(&stage) > 0.9, "turned at {t:.2} s: {}", look(&stage));
        let t = run(&stage, FaceActivity::Idle, Some(GlanceSide::Right), t, t + 8.0);
        assert!(look(&stage).abs() < 0.02, "back at {t:.2} s: {}", look(&stage));
        assert!(settled(&stage), "at rest again");
    }

    // case: are removed from this computer, once a launch, the store they were kept in by name
    #[test]
    fn codex_buddy_forgets_old_tweens_once_per_launch_when_drawn() {
        let stage = BotStage::default();
        frame(&stage, FaceActivity::Working, None, 0.0);
        frame(&stage, FaceActivity::Working, None, 0.05);
        assert_eq!(stage.inner.borrow().old_tweens_removed, vec!["locust-pet-tweens"]);
    }
}


#[cfg(test)]
#[path = "window_focus_faces_sweep_tests.rs"]
mod window_focus_faces_sweep_tests;

#[cfg(test)]
#[path = "full_face_sweep_tests.rs"]
mod full_face_sweep_tests;

#[cfg(test)]
#[path = "a_live_face_keeps_its_eyes_alive_while_awake_tests.rs"]
mod a_live_face_keeps_its_eyes_alive_while_awake_tests;
#[cfg(test)]
#[path = "a_resting_face_draws_nothing_between_its_moments_tests.rs"]
mod a_resting_face_draws_nothing_between_its_moments_tests;

#[cfg(test)]
mod job236_shared_paint_tests {
    use super::*;

    #[test]
    #[cfg_attr(not(debug_assertions), ignore = "names the wake source (the release build omits it)")]
    fn job236_stage_shares_band_slots_without_changing_a_sampled_pose() {
        let separate = BotStage::default();
        let shared = BotStage::default();
        let mut alone_asks = 0;
        let mut shared_asks = 0;
        for n in 0..180 {
            let now = f64::from(n) / 60.0;
            for (stage, band, count) in [(&separate, false, &mut alone_asks), (&shared, true, &mut shared_asks)] {
                stage.begin_frame();
                stage.snapshot_bot("job236-face", "job236-face", FaceActivity::Working, None,
                    BotMotionLevel::Full, false, false, false);
                let (_, asks) = Tx::audit_wakes(|| stage.poll_with_band(now, false, true, band, &mut Tx::default()));
                *count += asks.iter().filter(|(_,_,paint,_)| *paint).count();
            }
            // All authored state, including the eyes, flash, pose, lag and life
            // clock remains identical when presented at the same timestamp.
            assert_eq!(
                format!("{:?}", separate.inner.borrow().bots["job236-face"].cached),
                format!("{:?}", shared.inner.borrow().bots["job236-face"].cached),
                "presentation at {now}"
            );
        }
        assert!(alone_asks > 60 && alone_asks < 110, "one request per actual 30Hz slot: {alone_asks}");
        assert!(shared_asks > 40 && shared_asks < alone_asks,
            "shared deadlines are not requested again: {shared_asks}/{alone_asks}");
    }
}

#[cfg(test)]
mod job240_mixed_drawing_beat_tests {
    use super::*;

    fn frame(stage: &BotStage, time: f64) {
        stage.begin_frame();
        stage.snapshot_bot("full", "atlas", FaceActivity::Working, None, BotMotionLevel::Full, true, false, false);
        stage.snapshot_bot("side", "wren", FaceActivity::Working, None, BotMotionLevel::Subtle, true, false, false);
        stage.snapshot_buddy("buddy", "pip", FaceActivity::Working, None, BotMotionLevel::Subtle, true, false, false);
        stage.poll(time, false, true, &mut Tx::default());
    }

    #[test]
    fn a_side_face_steps_with_the_shimmer_while_it_runs_and_alone_on_its_own_beat() {
        // Two seconds at 60 polls a second: (steps drawn, wakes asked for).
        let counted = |band: bool| {
            let stage = BotStage::default();
            let (mut steps, mut asked, mut last) = (0, 0, -1.0);
            for n in 0..120 {
                let now = f64::from(n) / 60.0;
                stage.begin_frame();
                stage.snapshot_bot("side", "wren", FaceActivity::Working, None, BotMotionLevel::Subtle, true, false, false);
                let before = stage.inner.borrow().wake_count;
                let (_, asks) = Tx::audit_wakes(|| stage.poll_with_band(now, false, true, band, &mut Tx::default()));
                let counted = stage.inner.borrow().wake_count - before;
                // Rune records the asks in a debug build only; the Mac's tests are built as a release is.
                if cfg!(debug_assertions) {
                    assert_eq!(asks.iter().filter(|(_, _, paint, _)| *paint).count() as u64, counted);
                }
                asked += counted;
                let at = stage.inner.borrow().bots["side"].cached.s_seconds;
                steps += usize::from(at != last);
                last = at;
            }
            (steps, asked)
        };
        let (with_band, asked) = counted(true);
        assert!((38..=41).contains(&with_band), "20 a second with the shimmer: {with_band}");
        assert_eq!(asked, 0, "the shimmer's own wake serves the face");
        let (alone, asked) = counted(false);
        assert!((29..=31).contains(&alone), "15 a second alone: {alone}");
        assert!((29..=31).contains(&asked), "one wake a step alone: {asked}");
    }

    #[test]
    fn job240_mixed_stage_keeps_both_side_snapshots_on_half_beat() {
        // The same simulation step still occurs on the intermediate frame.
        // Keep the last presented sample, so an unrelated view build cannot
        // redraw a side face from an off-beat sample.
        let stage = BotStage::default();
        frame(&stage, 0.0);
        frame(&stage, 1.0 / 30.0);
        let separate = |key: &str| stage.inner.borrow().bots[key].cached.s_seconds;
        assert_eq!(separate("full"), 1.0 / 30.0);
        assert_eq!(separate("side"), 0.0);
        assert_eq!(stage.inner.borrow().buddies["buddy"].cached.s_seconds, 0.0);
        assert_eq!(stage.inner.borrow().bots["side"].last_step_s, 1.0 / 30.0);
        assert_eq!(stage.inner.borrow().buddies["buddy"].last_step_s, 1.0 / 30.0);
        frame(&stage, 2.0 / 30.0);
        assert_eq!(separate("side"), 2.0 / 30.0);
        assert_eq!(stage.inner.borrow().buddies["buddy"].cached.s_seconds, 2.0 / 30.0);
    }

    #[test]
    fn job240_side_final_settled_sample_still_owes_one_draw() {
        let stage = BotStage::default();
        let draw = |time| {
            stage.begin_frame();
            stage.snapshot_bot("full", "atlas", FaceActivity::Working, None, BotMotionLevel::Full, true, false, false);
            stage.snapshot_bot("side", "wren", FaceActivity::Idle, None, BotMotionLevel::Subtle, false, false, false);
            stage.snapshot_buddy("buddy", "pip", FaceActivity::Idle, None, BotMotionLevel::Subtle, false, false, false);
            stage.poll(time, false, true, &mut Tx::default());
        };
        // Let both idle rigs actually settle first. The full rig keeps the
        // full clock turning. Establish an owed last sample deterministically
        // on its offbeat rather than race a finite transition.
        for n in 0..=300 { draw(f64::from(n) / 30.0); }
        {
            let mut inner = stage.inner.borrow_mut();
            assert!(inner.bots["side"].settled && inner.buddies["buddy"].settled);
            inner.bots.get_mut("side").unwrap().settled = false;
            inner.buddies.get_mut("buddy").unwrap().settled = false;
        }
        draw(301.0 / 30.0);
        {
            let inner = stage.inner.borrow();
            assert!(!inner.bots["side"].settled, "the bot still owes the undrawn final sample");
            assert!(!inner.buddies["buddy"].settled, "Buddy still owes the undrawn final sample");
        }
        draw(302.0 / 30.0);
        let inner = stage.inner.borrow();
        assert!(inner.bots["side"].settled && inner.buddies["buddy"].settled);
        assert_eq!(inner.bots["side"].cached.s_seconds, 302.0 / 30.0);
        assert_eq!(inner.buddies["buddy"].cached.s_seconds, 302.0 / 30.0);
    }
}

#[cfg(test)]
#[path = "faces_move_as_electrons_do_tests.rs"]
mod faces_move_as_electrons_do_tests;
