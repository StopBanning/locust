//! Which rig a face runs on, when it hops, looks and blinks, and whose rig it is (TeammateBot.tsx `botMotion`, Bot.tsx's
//! step), each through the stage as the window steps it.
use super::*;
use locust_core::bot_rig::BotAvatarState::{Default as Rest, Working as Hopping};

const KEY: &str = "face";

struct Face {
    stage: BotStage,
    now: f64,
    id: &'static str,
    screen: bool,
    motion: BotMotionLevel,
    reduced: bool,
}

impl Face {
    fn new(motion: BotMotionLevel, screen: bool) -> Self {
        Self { stage: BotStage::default(), now: 0.0, id: "tm_wren", screen, motion, reduced: false }
    }

    /// One picture 1/30 s on: the view asks for the face, then the stage steps it.
    fn step(&mut self, activity: FaceActivity, glance: Option<GlanceSide>) -> BotSnapshot {
        self.now += 1.0 / 30.0;
        self.stage.begin_frame();
        self.stage.snapshot_bot(KEY, self.id, activity, glance, self.motion, self.screen, false, self.reduced);
        self.stage.poll(self.now, self.reduced, true, &mut Tx::default());
        self.stage.snapshot_bot(KEY, self.id, activity, glance, self.motion, self.screen, false, self.reduced)
    }

    fn run(&mut self, activity: FaceActivity, seconds: f64) -> Vec<BotSnapshot> {
        (0..(seconds * 30.0) as usize).map(|_| self.step(activity, None)).collect()
    }

    fn rig(&self) -> (BotAvatarSim, bool) {
        self.stage.rig(KEY).unwrap()
    }
}

// TeammateBot.tsx:118-125: a face beside a name works on the resting rig, never flips, and bounces as a whole; only the
// face you talk to runs the rig that hops.
#[test]
fn only_the_face_you_talk_to_hops_at_work() {
    for activity in [FaceActivity::Working, FaceActivity::Thinking, FaceActivity::Responding] {
        let mut side = Face::new(BotMotionLevel::Subtle, true);
        side.run(activity, 1.0);
        assert_eq!(side.stage.rig_state(KEY), Some(Rest), "{activity:?} beside a name");
        assert!(side.stage.bounces(KEY), "{activity:?} bounces there");
        assert_eq!(side.rig().0.jump().every, 0.0, "and never flips");
        let mut head = Face::new(BotMotionLevel::Full, true);
        head.run(activity, 1.0);
        assert_eq!(head.stage.rig_state(KEY), Some(Hopping), "{activity:?} in the conversation");
        assert!(!head.stage.bounces(KEY));
    }
}

// Bot.tsx 2325-2330, 2487-2507: a finished turn is one jump with no turn in it, on the rig, and it lands again.
#[test]
fn a_finished_turn_hops_once_leaves_the_ground_and_lands() {
    let mut face = Face::new(BotMotionLevel::Subtle, false);
    face.run(FaceActivity::Working, 1.0);
    let mut began = 0;
    let mut hopping = false;
    let mut highest = 0.0_f64;
    for _ in 0..54 {
        let snap = face.step(FaceActivity::Done, None);
        let now = face.rig().1;
        if now && !hopping {
            began += 1;
            assert_eq!(face.rig().0.jump().spin, 0, "it does not turn round");
        }
        hopping = now;
        highest = highest.min(snap.pose.y);
    }
    assert_eq!(began, 1, "one hop for one finished turn");
    assert!(highest < -5.0, "the body left the ground: {highest}");
    assert!(!face.stage.inner.borrow().bots[KEY].hop_wanted, "and it asks for no second one, which would keep its clock on");
    face.run(FaceActivity::Idle, 3.0);
    let (rig, hopping) = face.rig();
    assert!(!hopping && rig.jump().spin != 0, "it landed, and its own turn is back");
    // Control: work alone asks for no hop.
    let mut busy = Face::new(BotMotionLevel::Subtle, false);
    busy.run(FaceActivity::Working, 1.0);
    assert!(!busy.rig().1);
}

// TeammateBot.tsx:455: `paused` is false while a glance is given.
#[test]
fn a_face_at_rest_turns_to_what_it_is_shown_and_rests_again() {
    for screen in [false, true] {
        let mut face = Face::new(BotMotionLevel::Subtle, screen);
        face.run(FaceActivity::Idle, 2.0);
        let mut turned = 0.0_f64;
        for _ in 0..40 {
            let snap = face.step(FaceActivity::Idle, Some(GlanceSide::Right));
            turned = turned.max(snap.pose.look_x.abs().max(snap.pose.yaw.abs()));
        }
        assert!(turned > 0.05, "screen {screen}: it turned to look: {turned}");
        let last = (0..90).map(|_| face.step(FaceActivity::Idle, Some(GlanceSide::Right))).last().unwrap();
        assert!(last.pose.yaw.abs() < 0.01 && last.pose.look_x.abs() < 0.01, "and rested again: {:?}", last.pose);
    }
}

// Bot.tsx 2317-2319: a face with no screen blinks for a change of what it does.
#[test]
fn bare_eyes_shut_for_a_change_and_a_screens_do_not() {
    for (screen, blinks) in [(false, true), (true, false)] {
        let mut face = Face::new(BotMotionLevel::Subtle, screen);
        face.run(FaceActivity::Working, 0.5);
        let before = face.rig().0.pose;
        assert!(before.blink_l.max(before.blink_r) < 0.01, "not blinking by itself just then");
        let shut = face.run(FaceActivity::Waiting, 0.3).iter().map(|s| s.pose.blink_l.max(s.pose.blink_r)).fold(0.0, f64::max);
        assert_eq!(shut > 0.5, blinks, "screen {screen}: {shut}");
    }
}

// Bot.tsx 1460-1472: only up and down, by the change of speed; a turn right round is no kick at all.
#[test]
fn a_whole_turn_never_kicks_the_eyes_and_a_hop_leaves_a_screens_behind() {
    let mut face = Face::new(BotMotionLevel::Full, true);
    let mut trailed = 0.0_f64;
    for _ in 0..90 {
        face.step(FaceActivity::Working, None);
        let lag = face.stage.lag(KEY).unwrap();
        assert_eq!(lag.x, 0.0, "never sideways");
        trailed = trailed.max(lag.y.abs());
    }
    assert!(trailed > 0.05, "the hop leaves them behind: {trailed}");
    let mut bare = Face::new(BotMotionLevel::Full, false);
    for _ in 0..90 {
        bare.step(FaceActivity::Working, None);
        assert_eq!(bare.stage.lag(KEY), Some(LAG_REST), "bare eyes ride on the rig");
    }
}

// Bot.tsx's effects: Reduce motion and Terminal faces make the conductor again under a face that stays.
#[test]
fn a_mounted_face_takes_up_reduce_motion_and_terminal_faces_as_they_change() {
    let mut face = Face::new(BotMotionLevel::Full, true);
    face.reduced = true;
    face.run(FaceActivity::Working, 0.5);
    face.reduced = false;
    let moved = face.run(FaceActivity::Working, 1.0).iter().map(|s| s.pose.y.abs()).fold(0.0, f64::max);
    assert!(moved > 3.0, "it moves again once motion is back: {moved}");
    face.screen = false;
    face.run(FaceActivity::Working, 0.5);
    let mut fresh = Face::new(BotMotionLevel::Full, false);
    fresh.stage = face.stage;
    fresh.now = face.now;
    let shown = fresh.step(FaceActivity::Working, None);
    assert_eq!(shown.pose.look_x, fresh.rig().0.pose.look_x, "bare eyes look where the rig does, not as a screen turns");
}

// Bot.tsx 2261-2262: `new BotAvatarSim(seed, state)` for the teammate, `setTurn(outline.turn)` for its shape.
#[test]
fn another_teammate_in_the_same_place_has_a_rig_of_its_own_and_every_shape_its_own_turn() {
    let mut face = Face::new(BotMotionLevel::Full, false);
    face.stage.set_visible(KEY, true);
    face.run(FaceActivity::Working, 1.0);
    face.stage.set_visible(KEY, false);
    face.id = "tm_abc";
    face.step(FaceActivity::Working, None);
    {
        let inner = face.stage.inner.borrow();
        let slot = &inner.bots[KEY];
        assert_eq!((slot.id.as_str(), slot.seed), ("tm_abc", seed_of("tm_abc")));
        assert!(!slot.visible, "still out of sight, so still no clock of its own");
    }
    face.stage.turn_as(KEY, "swarm");
    assert_eq!(face.rig().0.turn(), outline_of("swarm").turn);
    assert_ne!(outline_of("swarm").turn, outline_of("clover").turn);
    let before = face.rig().0.t;
    face.stage.set_visible(KEY, true);
    face.step(FaceActivity::Working, None);
    assert!(face.rig().0.t > before, "the same teammate keeps its rig");
}
