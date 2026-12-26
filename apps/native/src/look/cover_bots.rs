//! Motion for the three cover characters. The shared rig and face conductor
//! carry Bot.tsx's poses, eye changes, glances and hops.
use super::bot_stage::{BotSnapshot, FaceDrawing};
use super::bots::{BotDrawSpec, bot_body, draw_cover_bot_face_shape};
use locust_core::bot_rig::{
    BodyConductor, BodyWants, BotAvatarSim, BotAvatarState, FaceChanges, GLAD_HOP, JumpSpec, Pull,
    ShownFace,
};
use locust_core::cover_script::{CoverBeat, Glance};
use rune::{Easing, Live, LiveShape, LoopSpec, Pixels};
use std::sync::OnceLock;

/// Bot.tsx's deliberate glance and non-spinning hop (GLANCE_HOLD_MS, HOP_MS).
const GLANCE_SECONDS: f64 = 1.5;
const GLANCE_DOWN: f64 = 0.15;
const HOP_SECONDS: f64 = 1.5;
const RIG_MAX_STEP: f64 = 0.05;
const GLYPH_SEED_OFFSET: f64 = 17.0;
const NO_IDLE_JUMPS: f64 = 0.0;

/// shell.css's lcBotFloat. CSS applies steps(11, jump-end) within each
/// keyframe interval. Repeated stops give Rune the same discontinuities.
pub(crate) fn ghost_float() -> LoopSpec {
    const STOPS: [[f32; 2]; 11] = [
        [0.0, 0.0],
        [0.1, 0.0057],
        [0.2, 0.0207],
        [0.3, 0.0393],
        [0.4, 0.0543],
        [0.5, 0.06],
        [0.6, 0.0543],
        [0.7, 0.0393],
        [0.8, 0.0207],
        [0.9, 0.0057],
        [1.0, 0.0],
    ];
    const STEPS: u16 = 11;
    static CURVE: OnceLock<Vec<[f32; 2]>> = OnceLock::new();
    let curve = CURVE.get_or_init(|| {
        let mut points = vec![STOPS[0]];
        for pair in STOPS.windows(2) {
            let [[start, from], [end, to]] = [pair[0], pair[1]];
            for step in 1..=STEPS {
                let t = f32::from(step) / f32::from(STEPS);
                let at = start + (end - start) * t;
                points.push([
                    at,
                    from + (to - from) * (f32::from(step - 1) / f32::from(STEPS)),
                ]);
                // At the CSS keyframe edge the next interval starts at
                // exactly this authored value, not a one-bit lerp residue
                // that would turn its next plateau into a tiny slope.
                points.push([at, if step == STEPS { to } else { from + (to - from) * t }]);
            }
        }
        points
    });
    let period = super::motion::HOME_COVER_BOT_FLOAT_SECONDS;
    LoopSpec::slide(period, [0.0, 0.0], [0.0, -1.0]).easing(Easing::Piecewise(curve))
}

/// A canvas mounted once for a cast member. The poll moves its face and places its body on the drawing beat without
/// rebuilding the Home view, and paints the body's picture again only when the head turns or the tilt moves a step
/// (`bot_body::rolled_key`): a repaint at every step cost 3 to 10 ms a bot in a debug build.
pub(crate) struct CoverBotMotion {
    rig: BotAvatarSim,
    change: FaceChanges,
    body: BodyConductor,
    with: Option<FaceDrawing>,
    live: Option<LiveShape>,
    picture: Pixels,
    body_at: Option<(i64, i64, i64, bool)>,
    rect: Live<[f32; 4]>,
    #[cfg(test)]
    paints: u32,
    frame: BotSnapshot,
    wanted: ShownFace,
    beat: &'static str,
    glance: Option<(Glance, f64)>,
    hop: bool,
    spin_back: Option<f64>,
    rig_time: f64,
    started: f64,
    glyph_offset: f64,
    last: f64,
    still: bool,
    size: f32,
}

impl CoverBotMotion {
    pub(crate) fn new(
        seed: f64,
        turn: f64,
        state: BotAvatarState,
        snap: BotSnapshot,
        elapsed: f64,
        still: bool,
        size: f32,
    ) -> Self {
        let mut rig = BotAvatarSim::new(seed, state);
        rig.set_turn(turn);
        rig.set_jump(JumpSpec {
            every: NO_IDLE_JUMPS,
            ..JumpSpec::default()
        });
        let wanted = ShownFace {
            pair: snap.eyes.clone(),
            tone: snap.tone,
            key: None,
        };
        Self {
            rig,
            change: FaceChanges::new(wanted.clone()),
            body: BodyConductor::new(seed, snap.screen, still, false),
            with: None,
            live: None,
            picture: Pixels::new(),
            body_at: None,
            rect: Live::new([0.0; 4]),
            #[cfg(test)]
            paints: 0,
            frame: snap,
            wanted,
            beat: "",
            glance: None,
            hop: false,
            spin_back: None,
            rig_time: 0.0,
            started: elapsed,
            glyph_offset: seed * GLYPH_SEED_OFFSET,
            last: elapsed,
            still,
            size,
        }
    }

    /// Takes over the drawing `old` made, so a rig started again (the cover turning ready, say) keeps the body it
    /// painted: the picture is painted again only when what it is painted for differs (`paint`).
    pub(crate) fn adopt(&mut self, old: Self) {
        self.with = old.with;
        self.live = old.live;
        self.picture = old.picture;
        self.body_at = old.body_at;
        self.rect = old.rect;
        #[cfg(test)]
        {
            self.paints = old.paints;
        }
    }

    pub(crate) fn matches(&self, screen: bool, plush: bool, still: bool, size: f32) -> bool {
        self.frame.screen == screen
            && self.frame.plush == plush
            && self.still == still
            && self.size == size
    }

    pub(crate) fn ask(
        &mut self,
        state: BotAvatarState,
        beat: CoverBeat,
        wanted: ShownFace,
        playing: bool,
        elapsed: f64,
    ) {
        self.rig.set_state(state);
        if self.beat != beat.name {
            self.beat = beat.name;
            self.hop = playing && beat.hop;
            self.glance = beat.glance.map(|glance| (glance, elapsed));
        }
        let changed = self.wanted != wanted;
        self.wanted = wanted;
        if changed && !playing {
            // Bot.tsx's atOnce draws a changed face even when presence cannot request a frame.
            self.frame.eyes = self.wanted.pair.clone();
            self.frame.tone = self.wanted.tone;
            self.frame.shut = 0.0;
            self.change.at(0.0, self.wanted.clone(), None, None, 0.0);
        }
    }

    /// The face, the body's picture and where it lands, for the view; the shape is the face as drawn now.
    pub(crate) fn paint(&mut self, drawing: FaceDrawing) -> (Pixels, LiveShape, Live<[f32; 4]>, rune::Shape) {
        if self.with.as_ref() != Some(&drawing) {
            self.body_at = None;
            self.with = Some(drawing);
        }
        let shape = self.draw().expect("Home's cover is drawn by Bot");
        let live = self.live.get_or_insert_with(|| LiveShape::new(shape.clone())).clone();
        live.set(shape.clone());
        (self.picture.clone(), live, self.rect.clone(), shape)
    }

    /// Draws the held frame: the face, the body's picture when its turn or tilt moved a step, and the body's place.
    fn draw(&mut self) -> Option<rune::Shape> {
        let Some(FaceDrawing::Bot { shape, face, hue, size, light_theme, presence, ring }) = &self.with else {
            return None;
        };
        let spec = BotDrawSpec {
            shape,
            face: *face,
            hue,
            size: *size,
            light_theme: *light_theme,
            presence: *presence,
            ring: *ring,
            snap: &self.frame,
        };
        let drawn = draw_cover_bot_face_shape(&spec);
        let key = bot_body::rolled_key(&spec);
        if self.body_at != Some(key) {
            let rolled = bot_body::rolled_only(&spec);
            bot_body::paint_bot_body(&self.picture, &BotDrawSpec { snap: &rolled, ..spec.clone() }, bot_body::BODY_SCALE);
            self.body_at = Some(key);
            #[cfg(test)]
            {
                self.paints += 1;
                PICTURES_PAINTED.with(|n| n.set(n.get() + 1));
            }
        }
        self.rect.set(bot_body::rolled_rect(&spec));
        Some(drawn)
    }

    pub(crate) fn poke(&mut self) {
        self.rig.poke();
    }

    pub(crate) fn step(&mut self, elapsed: f64, pull: Option<Pull>) {
        let dt = (elapsed - self.last).clamp(0.0, RIG_MAX_STEP);
        if dt == 0.0 {
            return;
        }
        self.last = elapsed;
        let held = self.glance.filter(|(_, at)| elapsed - at < GLANCE_SECONDS);
        let pull = held
            .map(|(glance, _)| Pull {
                x: if glance == Glance::Left { -1.0 } else { 1.0 },
                y: GLANCE_DOWN,
                strength: 1.0,
            })
            .or(pull)
            .unwrap_or(Pull {
                x: 0.0,
                y: 0.0,
                strength: 0.0,
            });
        self.rig.set_pointer(pull.x, pull.y, pull.strength);
        self.rig.update(dt);
        self.rig_time += dt;
        if self.spin_back.is_some_and(|at| self.rig_time >= at) {
            self.spin_back = None;
            self.rig.set_jump(JumpSpec {
                every: NO_IDLE_JUMPS,
                ..JumpSpec::default()
            });
        }
        let seconds = elapsed - self.started;
        let change = self
            .change
            .at(seconds, self.wanted.clone(), None, None, 0.0);
        let body = self.body.frame(
            seconds,
            &change,
            self.rig.pose,
            Some(self.rig.heading()),
            BodyWants {
                mood: None,
                hop: self.hop,
                glancing: held.is_some(),
                resting: false,
            },
        );
        if body.changed {
            self.rig.blink_now(body.blink);
        }
        if body.hop {
            self.hop = false;
            self.rig.set_jump(JumpSpec {
                every: NO_IDLE_JUMPS,
                ..GLAD_HOP
            });
            self.rig.poke();
            self.spin_back = Some(self.rig_time + HOP_SECONDS);
        }
        self.frame.pose = body.pose;
        self.frame.eyes = change.eyes;
        self.frame.tone = self.change.shown().tone;
        self.frame.shut = change.shut;
        self.frame.s_seconds = elapsed + self.glyph_offset;
        if let (Some(shape), Some(live)) = (self.draw(), &self.live) {
            live.set(shape);
        }
    }

    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> &BotSnapshot {
        &self.frame
    }
}

#[cfg(test)]
thread_local! {
    /// Pictures painted on this thread, for the window's own tests.
    pub(crate) static PICTURES_PAINTED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
#[path = "cover_bots_motion_tests.rs"]
mod cover_bots_motion_tests;
