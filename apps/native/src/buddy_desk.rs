//! What stands beside the pet while Claude works: a computer whose screen shows what is going on (`desk_art`), and one
//! small buddy of the pet's own kind for each helper (subagent), at its own laptop. All of it steps on one slow clock,
//! so a busy desk redraws five or six times a second, and with nothing going on there is none.
use crate::buddy::{PetSheet, State, PET, PET_HEADROOM};
use crate::look::bots::bot_body::{lit_bot, static_bot_body, BODY_SCALE};
use crate::look::bots::static_bot_face_shape;
use crate::look::{shape, type_};
use locust_core::bot_spec::BotFace;
use locust_core::buddy::desk::{Screen, LEAVES_MS};
use locust_core::buddy::desk_art::{self, Ink, Px, STEP_MS};
use locust_core::buddy::moves::{Pose, Stance};
use locust_core::buddy::settings::Look;
use rune::{canvas, col, el, row, text, Color, El, Shape};

/// One pixel of the computer, in points.
const DOT: f32 = 2.0;
/// The computer in its own pixels: a case round the screen, a foot under it.
const CASE: (i32, i32) = (desk_art::WIDTH + 6, desk_art::HEIGHT + 9);
const FOOT: i32 = 4;
pub(crate) const COMPUTER: (f32, f32) = (CASE.0 as f32 * DOT, (CASE.1 + FOOT) as f32 * DOT);
/// A small buddy's square, and how far apart they stand: a little closer than they are wide.
pub(crate) const MINI: f32 = PET / 2.0;
const MINI_STEP: f32 = 44.0;
/// Room above a small buddy, for its hop and its question mark.
const MINI_ROOM: f32 = 18.0;
/// The most small buddies drawn; more are a number.
pub(crate) const MINIS: usize = 5;
const MORE_W: f32 = 24.0;
const MORE_H: f32 = 16.0;
const BESIDE: f32 = 6.0;
/// How long the desk and each small buddy take to come and to go.
pub(crate) const COMES_MS: u64 = 220;
/// A frame of what glides, in milliseconds.
const FRAME_MS: u64 = 33;

/// The furs of small furry ghosts, and the colour of each small buddy's laptop, by the helper's number.
const FURS: [&str; 6] = ["blue", "butter", "teal", "rose", "violet", "lime"];
pub(crate) const LIDS: [Ink; 6] = [[94, 155, 240], [240, 196, 84], [84, 199, 181], [240, 132, 168], [169, 139, 232], [150, 204, 72]];

const EDGE: Ink = [52, 38, 48];
const SHELL: Ink = [238, 229, 212];
const SHADE: Ink = [202, 189, 172];

/// One small buddy at one moment.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Mini {
    pub id: String,
    pub name: String,
    pub number: u32,
    pub pose: Pose,
    /// How far off the ground, in points.
    pub up: f32,
    pub size: f32,
    pub asks: bool,
    pub leaves: bool,
}

/// The desk at one moment: equal desks are drawn alike.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Desk {
    pub screen: Screen,
    /// How long the screen has been up, in whole steps of the desk's clock.
    pub t: u64,
    pub helpers: usize,
    pub minis: Vec<Mini>,
    /// From nothing to all of it, as it comes and goes.
    pub size: f32,
}

/// Coming in with a small spring: past its size and back.
fn comes(ms: u64) -> f32 {
    if ms >= COMES_MS {
        return 1.0;
    }
    let k = ms as f32 / COMES_MS as f32 - 1.0;
    1.0 + 2.7 * k * k * k + 1.7 * k * k
}

fn goes(ms: u64) -> f32 {
    let k = (ms as f32 / COMES_MS as f32).min(1.0);
    1.0 - k * k
}

impl Desk {
    /// The desk of `s` at `now`; `None` with nothing going on, switched off, or no pet to stand beside.
    pub(crate) fn at(s: &State, now: u64) -> Option<Desk> {
        if !s.settings.desk || s.settings.look != Look::Pet {
            return None;
        }
        let still = s.still();
        let Some((screen, since)) = s.board.screen(s.mood(now), now, crate::buddy::DONE_SHOW_MS) else {
            // Nothing any more: what was there last packs away.
            let (last, at) = s.desk_was.as_ref()?;
            let gone = now.saturating_sub(*at);
            return (!still && gone < COMES_MS).then(|| Desk { size: goes(gone), minis: Vec::new(), ..last.clone() });
        };
        // Every part moves on the same steps, so the desk never redraws twice for one.
        let step = now / STEP_MS;
        let t = if still { 12 } else { step.saturating_sub(since / STEP_MS) } * STEP_MS;
        let all = s.board.helpers();
        // One that waits is never among those left out, and everyone keeps their place in line.
        let mut seen: Vec<_> = all.iter().take(MINIS).copied().collect();
        seen.sort_by_key(|helper| (helper.began_ms, helper.number));
        let minis = seen.into_iter().map(|helper| {
            let beat = step + u64::from(helper.number) * 3;
            let (mut pose, mut up) = match (helper.asks, helper.done_ms) {
                (_, Some(_)) => (Pose::Joy, 0.0),
                (true, _) => if beat % 4 < 2 { (Pose::WaveHigh, 2.0) } else { (Pose::WaveLow, 0.0) },
                // Types in bursts, with a look up now and then.
                _ if beat % 23 > 19 => (Pose::Blink, 0.0),
                _ => (if beat % 2 == 0 { Pose::TypeLeft } else { Pose::TypeRight }, if beat % 4 < 2 { 0.0 } else { 0.5 }),
            };
            let mut size = comes(now.saturating_sub(helper.began_ms));
            if let Some(done) = helper.done_ms {
                let gone = now.saturating_sub(done);
                // Two hops for joy, and off.
                let hop = (gone % 420) as f32 / 420.0;
                up = if gone < 840 { 4.0 * 9.0 * hop * (1.0 - hop) } else { 0.0 };
                size = goes(gone.saturating_sub(LEAVES_MS - COMES_MS));
            }
            if still {
                (up, size) = (0.0, 1.0);
                pose = match pose { Pose::WaveLow => Pose::WaveHigh, Pose::Blink | Pose::TypeRight => Pose::TypeLeft, pose => pose };
            }
            Mini { id: helper.id.clone(), name: helper.name.clone(), number: helper.number, pose, up, size, asks: helper.asks, leaves: helper.done_ms.is_some() }
        });
        let size = if still { 1.0 } else { comes(now.saturating_sub(s.desk_since.unwrap_or(now))) };
        Some(Desk { screen, t, helpers: all.len(), minis: minis.collect(), size })
    }

    /// The room it takes, whatever it is in the middle of: the window is not resized as it comes and goes.
    pub(crate) fn room(&self) -> (f32, f32) {
        let minis = self.minis.len();
        let more = if self.helpers > MINIS && minis > 0 { MORE_W } else { 0.0 };
        let crowd = if minis == 0 { 0.0 } else { BESIDE + MINI + (minis - 1) as f32 * MINI_STEP + more };
        (COMPUTER.0 + crowd, COMPUTER.1)
    }
}

/// When the desk next looks different.
pub(crate) fn next_change(s: &State, now: u64) -> Option<u64> {
    let desk = Desk::at(s, now)?;
    let board = s.board.next_change(now, crate::buddy::DONE_SHOW_MS);
    if s.still() {
        return board;
    }
    let glides = desk.size != 1.0 || s.board.helpers().iter().take(MINIS).any(|h| h.done_ms.is_some() || now.saturating_sub(h.began_ms) < COMES_MS);
    if glides {
        return Some(now + FRAME_MS);
    }
    let this_step = now / STEP_MS * STEP_MS;
    let screen = desk_art::holds_ms(desk.screen, desk.t).map(|ms| this_step + ms);
    let minis = (!desk.minis.is_empty()).then_some(this_step + STEP_MS);
    [screen, minis, board].into_iter().flatten().min().map(|at| at.max(now + 1))
}

fn ink([r, g, b]: Ink) -> Color {
    let channel = |v: u8| rune::color::srgb_decode(f32::from(v) / 255.0);
    Color { r: channel(r), g: channel(g), b: channel(b), a: 1.0 }
}

/// A rectangle of pixels, `dot` points each.
fn block(shape: Shape, dot: f32, (x, y, w, h): (i32, i32, i32, i32), colour: Ink) -> Shape {
    let (x0, y0, x1, y1) = (x as f32 * dot, y as f32 * dot, (x + w) as f32 * dot, (y + h) as f32 * dot);
    shape.fill(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], ink(colour))
}

/// A box with its corner pixels off and a dark line round it.
fn cased(shape: Shape, dot: f32, (x, y, w, h): (i32, i32, i32, i32), fill: Ink) -> Shape {
    let shape = block(shape, dot, (x + 1, y, w - 2, h), EDGE);
    let shape = block(shape, dot, (x, y + 1, w, h - 2), EDGE);
    block(shape, dot, (x + 1, y + 1, w - 2, h - 2), fill)
}

fn computer(desk: &Desk) -> El {
    let (w, h) = CASE;
    let mut shape = Shape::new();
    // The foot, then the case over it, its underside in shade.
    shape = cased(shape, DOT, (w / 2 - 9, h, 18, FOOT), SHADE);
    shape = block(shape, DOT, (w / 2 - 4, h - 1, 8, 3), SHADE);
    shape = cased(shape, DOT, (0, 0, w, h), SHELL);
    shape = block(shape, DOT, (1, h - 2, w - 2, 1), SHADE);
    shape = block(shape, DOT, (2, 2, desk_art::WIDTH + 2, desk_art::HEIGHT + 2), EDGE);
    for Px { x, y, w, h, ink } in desk_art::picture(desk.screen, desk.t, desk.helpers) {
        shape = block(shape, DOT, (x + 3, y + 3, w, h), ink);
    }
    let chin = desk_art::HEIGHT + 5;
    shape = block(shape, DOT, (4, chin, 6, 1), SHADE);
    shape = block(shape, DOT, (w - 6, chin, 2, 1), desk_art::light(desk.screen));
    canvas(shape).size(COMPUTER.0, COMPUTER.1)
}

/// The computer in characters, for the ASCII look.
fn ascii_computer(desk: &Desk) -> El {
    let [a, b, c] = desk_art::lines(desk.screen, desk.t, desk.helpers);
    let rule = "-".repeat(desk_art::COLUMNS + 1);
    let lines = [format!(".{rule}."), format!("|{a} |"), format!("|{b} |"), format!("|{c} |"), format!("'{rule}'"), "    _|___|_".to_owned()];
    let colour = match desk.screen {
        Screen::Asking => ink([255, 190, 70]),
        Screen::Stuck => ink([255, 120, 120]),
        Screen::Done => ink([130, 230, 150]),
        _ => ink([190, 225, 255]),
    };
    let block = crate::buddy_ascii::print(&lines, type_::BUDDY_ASCII_SCREEN, (COMPUTER.0, COMPUTER.1 / lines.len() as f32), colour);
    el().size(COMPUTER.0, COMPUTER.1).child(block)
}

/// The laptop a small buddy sits behind, seen from its back.
fn laptop(number: u32) -> El {
    let lid = LIDS[number as usize % LIDS.len()];
    let mut shape = cased(Shape::new(), 1.0, (1, 0, 24, 14), lid);
    shape = block(shape, 1.0, (11, 5, 4, 4), SHELL);
    shape = cased(shape, 1.0, (0, 12, 26, 4), SHADE);
    canvas(shape).size(26.0, 16.0)
}

/// The question mark over a small buddy that waits for a yes.
fn question() -> El {
    let mut shape = cased(Shape::new(), 1.0, (0, 0, 13, 13), [255, 182, 56]);
    for (x, y, w, h) in [(4, 3, 5, 2), (7, 4, 2, 3), (6, 6, 2, 2), (6, 9, 2, 2)] {
        shape = block(shape, 1.0, (x, y, w, h), EDGE);
    }
    canvas(shape).size(13.0, 13.0)
}

fn mini(s: &State, mini: &Mini, light_theme: bool) -> El {
    let stance = Stance { pose: mini.pose, across: 0.0, up: 0.0, wide: 1.0, tall: 1.0, tilt: 0.0, hung: false, holds_ms: None };
    let types = matches!(mini.pose, Pose::TypeLeft | Pose::TypeRight | Pose::Blink);
    let square = || el().size(MINI, MINI);
    let body = match &s.sheet {
        // Its own drawing holds a laptop, but not while it looks up.
        PetSheet::Buddy(_) if types => {
            let pose = if mini.pose == Pose::TypeRight { Pose::TypeRight } else { Pose::TypeLeft };
            s.minis.get(mini.number as usize % LIDS.len(), pose).map_or_else(square, |pixels| crate::buddy_pixel::small(pixels, MINI))
        }
        PetSheet::Buddy(poses) => crate::buddy_pixel::small(&poses[mini.pose as usize], MINI),
        PetSheet::Ascii(id) => {
            let pose = if mini.pose == Pose::Blink { Pose::TypeLeft } else { mini.pose };
            crate::buddy_ascii::small(id, &Stance { pose, ..stance }, MINI, ink(LIDS[mini.number as usize % LIDS.len()])).unwrap_or_else(square)
        }
        PetSheet::Ready { .. } | PetSheet::None => {
            let drawing = match s.mini_image(mini.pose) {
                Some(image) => square().pixels_fit(image.pixels(), rune::SurfaceFit::Fit),
                None => {
                    let fur = FURS[mini.number as usize % FURS.len()];
                    let body = static_bot_body(crate::buddy::GHOST_SHAPE, fur, MINI, crate::buddy::GHOST_PLUSH, light_theme, BODY_SCALE);
                    let face = canvas(static_bot_face_shape(crate::buddy::GHOST_SHAPE, BotFace::Eyes, fur, MINI, true, crate::buddy::GHOST_PLUSH, light_theme)).size(MINI, MINI);
                    lit_bot(&body, face, MINI)
                }
            };
            let laptop = types.then(|| laptop(mini.number).absolute((MINI - 26.0) / 2.0, MINI - 16.0));
            square().child(drawing).children(laptop)
        }
    };
    let badge = mini.asks.then(|| question().absolute(MINI / 2.0 - 6.5, 2.0));
    let doing = if mini.asks { "needs you" } else { "working" };
    el().key(format!("buddy-mini-{}", mini.id))
        .size(MINI, MINI + MINI_ROOM)
        .label(format!("Helper: {}, {doing}", if mini.name.is_empty() { "subagent" } else { &mini.name }))
        .child(body.absolute(0.0, MINI_ROOM - mini.up).origin(0.5, 1.0).scale(mini.size).instant_changes())
        .children(badge)
}

/// The desk, its feet level with the pet's, everything beyond the computer going away from the pet: to the left when
/// the pet is on the right.
pub(crate) fn draw(s: &State, desk: &Desk, pet_on_right: bool, light_theme: bool) -> El {
    let (w, h) = desk.room();
    let ascii = matches!(s.sheet, PetSheet::Ascii(_));
    let place = |x: f32, own: f32| if pet_on_right { w - x - own } else { x };
    let computer = if ascii { ascii_computer(desk) } else { computer(desk) };
    let mut all = el().key("buddy-desk").size(w, h).child(
        computer.key("buddy-computer").absolute(place(0.0, COMPUTER.0), 0.0).origin(0.5, 1.0).scale(desk.size).instant_changes().label(says(desk.screen)),
    );
    // As one goes, those beyond it move up into its place.
    let mut x = COMPUTER.0 + BESIDE;
    for one in &desk.minis {
        all = all.child(mini(s, one, light_theme).absolute(place(x, MINI), h - MINI - MINI_ROOM));
        x += MINI_STEP * if one.leaves { one.size } else { 1.0 };
    }
    if desk.helpers > MINIS && !desk.minis.is_empty() {
        let more = text(format!("+{}", desk.helpers - MINIS)).font(type_::BUDDY_ASCII).color(Color::WHITE);
        let pill = row().size(MORE_W, MORE_H).center().radius(shape::disc_radius(MORE_H)).fill(Color::BLACK.alpha(0.6)).child(more);
        all = all.child(pill.absolute(place(w - MORE_W, MORE_W), h - 20.0));
    }
    all
}

/// The desk set on the pet's ground: under as much room as the pet has over it.
pub(crate) fn on_the_ground(desk: El) -> El {
    col().h(PET + PET_HEADROOM).justify_end().child(desk)
}

fn says(screen: Screen) -> &'static str {
    match screen {
        Screen::Thinking => "Claude is thinking",
        Screen::Command => "Claude is running a command",
        Screen::Edit => "Claude is changing a file",
        Screen::Read => "Claude is reading",
        Screen::Web => "Claude is on the web",
        Screen::Tool => "Claude is using a tool",
        Screen::Team => "Claude's helpers are working",
        Screen::Packing => "Claude is compacting the conversation",
        Screen::Asking => "Claude needs you",
        Screen::Stuck => "Claude is stuck",
        Screen::Done => "Claude finished",
    }
}

#[cfg(test)]
#[path = "the_desk_stands_beside_the_buddy_tests.rs"]
mod the_desk_stands_beside_the_buddy_tests;
