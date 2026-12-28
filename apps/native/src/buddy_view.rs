//! The buddy's overlay: the pet in its corner, the bubble beside it, and the list or the setup panel on the side away
//! from the screen's edge. The root has no fill, so whatever the parts leave clear stays transparent; only the parts
//! are hit regions, so clicks anywhere else reach the apps underneath.
use crate::buddy::{self, Choice, Panel, PetSheet, Shown, State, ASK_LINES, CARD_BUTTON_H, CARD_GAP, BUBBLE_H, BUBBLE_W, PILL_W, GAP, PET_HEADROOM, PET_SIDE_ROOM, GHOST_HUE, GHOST_PLUSH, GHOST_SHAPE, GHOST_SLOT, LIST_MAX_H, PANEL_PAD, PET, PET_KEY, ROW_H, SETUP_H};
use crate::look::bot_stage::{FaceDrawing, LifeAsk, PresenceDot};
use crate::look::bots::bot_body::lit_bot_placed;
use crate::look::bots::{draw_bot_face_shape, draw_bot_shape, BotDrawSpec};
use crate::look::{shape, type_};
use crate::Palette;
use locust_core::bot_rig::{BotMotionLevel, FaceActivity};
use locust_core::bot_spec::BotFace;
use locust_core::buddy::hook_setup::{self, Status};
use locust_core::buddy::settings::{Corner, Look};
use locust_core::buddy::{row_state, BuddyState, Key};
use locust_core::buddy::answer::Buttons;
use rune::{canvas, canvas_live, col, el, row, spacer, text, Color, Cx, El, ScrollSpec, TextStyle};

#[cfg(test)]
thread_local! {
    /// What the ghost was last drawn with on this thread, and whether its face was a screen, for the buddy's own tests.
    static DRAWN_GHOST: std::cell::RefCell<Option<(FaceDrawing, bool)>> = const { std::cell::RefCell::new(None) };
}

/// How far apart the resting ghost's moments come, in seconds (least, most).
pub(crate) const GHOST_MOMENTS_EVERY_S: (f64, f64) = (30.0, 60.0);

/// What the ghost was last drawn with on this thread, and whether its face was a screen; `None` when it was not drawn.
#[cfg(test)]
pub(crate) fn drawn_ghost() -> Option<(FaceDrawing, bool)> {
    DRAWN_GHOST.with(|drawn| drawn.borrow().clone())
}

/// The bubble's words, as Larynx's pill sets them (14-point medium), the name a step bolder, and Open's label.
const PILL_WORDS: TextStyle = type_::BUDDY_PILL_WORDS;
const PILL_NAME: TextStyle = type_::BUDDY_PILL_NAME;
const PILL_OPEN: TextStyle = type_::BUDDY_PILL_OPEN;

/// The setup panel's block of exact lines.
const MONO: TextStyle = type_::LABEL.family(rune::Family::Named("Geist Mono"));

/// Each state's colour, the menu bar dot's too.
fn state_colour(state: BuddyState) -> Color {
    let [r, g, b] = crate::buddy_dot::dot_colour(state);
    let channel = |v: u8| rune::color::srgb_decode(f32::from(v) / 255.0);
    Color { r: channel(r), g: channel(g), b: channel(b), a: 1.0 }
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    s.note_reduced_motion(cx.is_reduced_motion());
    s.bot_stage.begin_frame();
    #[cfg(test)]
    DRAWN_GHOST.with(|drawn| drawn.borrow_mut().take());
    let p = Palette::new(cx.system_dark());
    let bottom = matches!(s.settings.corner, Corner::BottomRight | Corner::BottomLeft);
    let right = matches!(s.settings.corner, Corner::BottomRight | Corner::TopRight);

    // The pet sits in the corner and the bubble beside it, on the inner side.
    let pet = (s.settings.look == Look::Pet).then(|| pet(s, !cx.system_dark()));
    let bubble = s.bubble.as_ref().map(|shown| match buddy::held(s, &shown.key) {
        Some(held) => ask_card(shown, held, &p, cx.system_dark()),
        None => bubble(shown, &p, cx.system_dark()),
    });
    let desk = s.desk_now().map(|desk| crate::buddy_desk::draw(s, &desk, right, !cx.system_dark()));
    let mut line = row().key("buddy-line").gap(GAP);
    let bubble = match (desk, bubble) {
        // Over the desk; at a top corner under it. Either way the pet and the desk stand on one ground.
        (Some(desk), Some(bubble)) => {
            line = if bottom { line.items_end() } else { line.items_start() };
            let both = col().gap(GAP);
            let both = if right { both.items_end() } else { both.items_start() };
            Some(if bottom { both.child(bubble).child(desk) } else { both.child(crate::buddy_desk::on_the_ground(desk)).child(bubble) })
        }
        (Some(desk), None) => {
            line = line.items_end();
            Some(desk)
        }
        // The pet's slot has room above it for a hop (`PET_HEADROOM`); the same room above the bubble keeps it level
        // with the ghost's middle, as a word said beside it.
        (None, bubble) => {
            line = line.center_y();
            bubble.map(|b| if pet.is_some() { col().pt(PET_HEADROOM).child(b) } else { b })
        }
    };
    let parts = if right { [bubble, pet] } else { [pet, bubble] };
    let mut has_line = false;
    for part in parts.into_iter().flatten() {
        line = line.child(part);
        has_line = true;
    }
    let panel = match s.panel {
        Panel::None => None,
        Panel::List => Some(list(s, &p, cx.system_dark())),
        Panel::Setup => Some(setup(s, &p)),
    };

    let mut stack = col().key("buddy").w_full().h_full().gap(GAP);
    stack = if bottom { stack.justify_end() } else { stack };
    stack = if right { stack.items_end() } else { stack.items_start() };
    // A panel opens away from the screen's edge.
    let line = has_line.then_some(line);
    let ordered = if bottom { [panel, line] } else { [line, panel] };
    for part in ordered.into_iter().flatten() {
        stack = stack.child(part);
    }
    stack
}

/// How often the ghost's rig steps, its float with it (`step_ghost`): 30 a second, Electron's
/// own drawing beat for its faces (Bot.tsx `DRAWING_BEAT`). At 15 it looked choppy, but what read as choppy was the
/// pixel snapping (see `pet`); unsnapped, 30 glides, at half the cost of 60.
pub(crate) const FLOAT_FPS: f32 = 30.0;

/// `@keyframes lcBotFloat` (shell.css:5387 at 3f8b2e0b2), sampled every 10% as Electron steps it, drawn smooth: the
/// same curve as Home's cover ghost (home_panel.rs `FLOAT_CURVE`).
pub(crate) const FLOAT_CURVE: &[[f32; 2]] = &[
    [0.0, 0.0], [0.1, 0.095], [0.2, 0.345], [0.3, 0.655], [0.4, 0.905], [0.5, 1.0],
    [0.6, 0.905], [0.7, 0.655], [0.8, 0.345], [0.9, 0.095], [1.0, 0.0],
];

/// The chosen pet playing the top state, or Locust's ghost with the computer face in the top state's mood.
fn pet(s: &State, light_theme: bool) -> El {
    let buddy = match &s.sheet {
        PetSheet::Buddy(poses) => s.buddy_stance_now().map(|stance| crate::buddy_pixel::draw(poses, &stance)),
        PetSheet::Ascii(id) => s.buddy_stance_now().and_then(|stance| crate::buddy_ascii::draw(id, &stance)),
        _ => None,
    };
    let drawing = buddy.unwrap_or_else(|| match (s.pet_image(), s.ghost_activity()) {
        (Some(image), _) => hung(s, el().size(PET, PET).pixels_fit(image.pixels(), rune::SurfaceFit::Fit)),
        (None, Some(activity)) => hung(s, ghost(s, activity, light_theme)),
        (None, None) => el().size(PET, PET),
    });
    // The ghost hops and flips up into the room above it; only the pet itself is pressed, so a click on the empty
    // room goes to whatever is under it.
    // The ghost moves a fraction of a pixel a frame (the float, the rig's bob and tilt): snapped to whole device pixels
    // it stepped one pixel every six or seven frames, which read as ~9 frames a second (Colin, 2 Dec: "it doesn't even
    // look like it's at 15 frames"). Unsnapped it glides, as Electron's canvas draws it.
    let slot = col().size(PET + 2.0 * PET_SIDE_ROOM, PET + PET_HEADROOM).justify_end().items_center().pixel_snap(false).child(el().key(PET_KEY).size(PET, PET).live_offset(&s.float_offset).child(drawing).label("Locust Buddy").hit().on_press(buddy::pet_clicked).on_drag(buddy::pet_dragged).on_hover_change(buddy::pet_hovered).on_pointer_move_local(buddy::pet_pointed_at));
    slot.children(hearts(s)).children(zs(s))
}

/// `drawing`, swinging from its head as it is carried.
fn hung(s: &State, drawing: El) -> El {
    el().size(PET, PET).origin(0.5, 0.2).rotate((s.hand_tilt_now() as f32).to_radians()).instant_changes().child(drawing)
}

/// The z's of a dozing pixel buddy, rising from beside its head.
fn zs(s: &State) -> Option<El> {
    zs_of(s.buddy_zs_now())
}

pub(crate) fn zs_of(zs: Vec<locust_core::buddy::play::Heart>) -> Option<El> {
    if zs.is_empty() {
        return None;
    }
    let (w, h) = (PET + 2.0 * PET_SIDE_ROOM, PET + PET_HEADROOM);
    let mut shape = rune::Shape::new();
    for z in zs {
        let r = 5.0 * z.size as f32;
        let (x, y) = ((w / 2.0 + z.x as f32 * w / 2.0).min(w - r - 2.0), 62.0 + (r + 2.0 - 62.0) * z.up as f32);
        let letter = vec![[x - r, y - r], [x + r, y - r], [x - r, y + r], [x + r, y + r]];
        // Light, with a dark edge, so it reads on any wallpaper.
        shape = shape.stroke_with(letter.clone(), false, 4.0, rune::LineCap::Round, Color::BLACK.alpha(0.5 * (z.alpha * z.alpha) as f32));
        shape = shape.stroke_with(letter, false, 1.9, rune::LineCap::Round, Color::WHITE.alpha(z.alpha as f32));
    }
    Some(canvas(shape).key("buddy-zs").size(w, h).absolute(0.0, 0.0).a11y_hidden())
}

/// The hearts a pat sends up from the pet's head, over it and never pressed; `None` with none in the air.
fn hearts(s: &State) -> Option<El> {
    let hearts = s.hearts();
    if hearts.is_empty() {
        return None;
    }
    let (w, h) = (PET + 2.0 * PET_SIDE_ROOM, PET + PET_HEADROOM);
    let mut shape = rune::Shape::new();
    for heart in hearts {
        let r = HEART_R * heart.size as f32;
        // From its forehead to the top of the window, kept whole inside it.
        let x = (w / 2.0 + heart.x as f32 * w * 0.42).clamp(HEART_R, w - HEART_R);
        let y = HEART_FROM + (HEART_R + 1.0 - HEART_FROM) * heart.up as f32;
        shape = shape.fill_path(&heart_path(x, y, r), HEART.alpha(heart.alpha as f32));
    }
    Some(canvas(shape).key("buddy-hearts").size(w, h).absolute(0.0, 0.0).a11y_hidden())
}

/// Half a heart's width at its fullest, in points, and how far down the window they start.
const HEART_R: f32 = 8.0;
const HEART_FROM: f32 = 66.0;
/// A warm pink that reads on a light and a dark wallpaper.
const HEART: Color = Color { r: 1.0, g: 0.13, b: 0.29, a: 1.0 };

fn heart_path(x: f32, y: f32, r: f32) -> rune::Path {
    let at = |dx: f32, dy: f32| [x + dx * r, y + dy * r];
    rune::Path::new()
        .move_to(at(0.0, 0.9))
        .cubic_to(at(-0.6, 0.45), at(-1.0, 0.05), at(-1.0, -0.35))
        .cubic_to(at(-1.0, -0.95), at(-0.25, -1.05), at(0.0, -0.45))
        .cubic_to(at(0.25, -1.05), at(1.0, -0.95), at(1.0, -0.35))
        .cubic_to(at(1.0, 0.05), at(0.6, 0.45), at(0.0, 0.9))
        .close()
}

/// The ghost on the bot rig, its face a screen: the stage steps it and redraws the drawing the window shows, so a
/// moving ghost rebuilds nothing. A waiting face's amber ring is a teammate face's (`TeammateBot`); it wears no
/// presence dot. It moves as Electron's face does (`State::ghost_still`), its hops a gentle bob unless it needs you.
fn ghost(s: &State, activity: FaceActivity, light_theme: bool) -> El {
    // No presence dot: a teammate face's dot is sized for Locust's small faces, and on the buddy's ghost it was a big
    // white disc (Colin, 2 Dec: "What's the big ass white dot for?"). The face already says it: `>▮` working, red ✕
    // stuck; a waiting ghost keeps its amber ring, the one that should catch the eye.
    let presence: Option<PresenceDot> = None;
    let ring = activity == FaceActivity::Waiting;
    // At rest, as Electron's teammate face: still between its moments (faceState.ts MOTIONLESS), no breathing drift.
    // Colin, 2 Dec, on the always-live face: "he also has this like breathing motion where he's like throbbing".
    // Its moments come every 30-60 s instead of Electron's 7-14: each runs the whole rig for about 3 s, and at rest,
    // where the buddy spends most of the day, they were most of its cost (~1.5% CPU). Colin, 4 Dec: rarer moments.
    let life = LifeAsk { size: PET, hears: false, live: false, moments_every: Some(GHOST_MOMENTS_EVERY_S) };
    let snap = s.bot_stage.snapshot_bot_living(GHOST_SLOT, GHOST_SHAPE, activity, None, BotMotionLevel::Full, true, GHOST_PLUSH, s.ghost_still(), life);
    let face = BotFace::Eyes;
    let spec = BotDrawSpec { shape: GHOST_SHAPE, face, hue: GHOST_HUE, size: PET, light_theme, presence, ring, snap: &snap };
    let with = FaceDrawing::Bot { shape: GHOST_SHAPE.to_owned(), face, hue: GHOST_HUE.to_owned(), size: PET, light_theme, presence, ring };
    #[cfg(test)]
    DRAWN_GHOST.with(|drawn| *drawn.borrow_mut() = Some((with.clone(), snap.screen)));
    // As a teammate's face (`faces::bot_face_with_look`): the screen and marks are drawn over the body lit like
    // Electron's (bot-avatars plush fur), whose picture the stage keeps and re-warps only when the pose moves.
    match s.bot_stage.live_face(GHOST_SLOT, with, draw_bot_face_shape(&spec)) {
        Some(live) => {
            let face = canvas_live(&live).key("buddy-ghost").size(PET, PET).a11y_hidden();
            // The body's picture is painted only as the head turns; the GPU moves, squashes and tilts it each frame.
            match s.bot_stage.live_body_placed(GHOST_SLOT, &spec) {
                Some((body, place)) => lit_bot_placed(&body, place, face, PET),
                None => face,
            }
        }
        // No stage for it: the whole vector drawing, body and all.
        None => canvas(draw_bot_shape(&spec)).key("buddy-ghost").size(PET, PET).a11y_hidden(),
    }
}

/// A list row's Open: a quiet capsule on the glass, as the bubble's Open is.
fn row_open_button(ink: Color, key: Key) -> El {
    row()
        .h(28.0)
        .px(12.0)
        .center_y()
        .radius(shape::BUDDY_ROW_OPEN_CORNER)
        .fill(ink.alpha(0.14))
        .hover(ink.alpha(0.24))
        .child(text("Open").font(type_::LABEL).color(ink))
        .on_press(move |s: &mut State| {
            buddy::open_session(s, &key);
        })
}

/// Open, the bubble's one button: it brings the session forward and closes the bubble (`open_pressed`).
fn open_button(p: &Palette, dark: bool, key: Key) -> El {
    let ink = if dark { Color::WHITE } else { p.text };
    row()
        .key("buddy-open")
        .h(BUBBLE_H - shape::BUDDY_OPEN_INSET)
        .px(14.0)
        .center_y()
        .radius(shape::disc_radius(BUBBLE_H - shape::BUDDY_OPEN_INSET))
        .fill(ink.alpha(0.16))
        .hover(ink.alpha(0.26))
        .child(text("Open").font(PILL_OPEN).color(ink))
        .on_press(move |s: &mut State| {
            buddy::open_session(s, &key);
        })
}

/// The bubble: one line of liquid glass, as Larynx's pill is (`Pill.swift`: a 44-point capsule of clear glass, 14-point
/// medium words). The session's name in bold, what it wants after it, and Open. Native glass shows only in the running
/// helper; the light wash and rim stand in for it elsewhere and tint it there.
fn bubble(shown: &Shown, p: &Palette, dark: bool) -> El {
    let ink = if dark { Color::WHITE } else { p.text };
    // One line has no room for the runtime's name: Claude Code is the only one the buddy hears, so the line starts at
    // the folder ("now-coding needs you").
    let title = shown.bubble.title.strip_prefix("Claude Code · ").unwrap_or(&shown.bubble.title).to_owned();
    let mut words = row().key("buddy-bubble-words").gap(8.0).center_y().shrink().min_w(0.0)
        .child(text(title).font(PILL_NAME).color(ink).single_line());
    if !shown.bubble.body.is_empty() {
        words = words.child(text(shown.bubble.body.clone()).font(PILL_WORDS).color(ink.alpha(0.72)).single_line().truncate().shrink().min_w(0.0));
    }
    row()
        .key("buddy-bubble")
        .h(BUBBLE_H)
        .max_w(PILL_W)
        .pl(18.0)
        .pr(6.0)
        .gap(10.0)
        .center_y()
        .radius(shape::disc_radius(BUBBLE_H))
        .system_material(rune::SystemMaterial::Glass)
        .fill(ink.alpha(if dark { 0.10 } else { 0.18 }))
        .border(1.0, Color::WHITE.alpha(if dark { 0.22 } else { 0.5 }))
        .shadow(6.0, 22.0, Color::BLACK.alpha(0.22))
        .hit()
        .child(words)
        .child(open_button(p, dark, shown.key.clone()))
}

/// The command's words on the card: monospaced, as Claude Code shows it, so what is allowed is read exactly.
const ASK_MONO: TextStyle = type_::BUDDY_ASK_MONO;

/// One of the card's buttons. `strong` is the one that lets Claude go on.
fn card_button(key: String, label: &str, ink: Color, strong: bool, press: impl Fn(&mut State) + 'static) -> El {
    row()
        .key(key)
        .h(CARD_BUTTON_H)
        .px(14.0)
        .center_y()
        .radius(shape::disc_radius(CARD_BUTTON_H))
        .fill(ink.alpha(if strong { 0.30 } else { 0.12 }))
        .hover(ink.alpha(if strong { 0.40 } else { 0.22 }))
        .child(text(label.to_owned()).font(PILL_OPEN).color(ink).single_line().truncate().shrink().min_w(0.0))
        .on_press(press)
}

/// The bubble grown into a card for an ask Claude Code is waiting on (spec 6.3): who asks, the exact command or file, and
/// Allow once and Deny; or the question and its options. Open still hands it back to Claude Code. Mouse only: the
/// overlay never takes key focus, so no key press can answer for the person.
fn ask_card(shown: &Shown, held: &buddy::Held, p: &Palette, dark: bool) -> El {
    let ink = if dark { Color::WHITE } else { p.text };
    let title = shown.bubble.title.strip_prefix("Claude Code · ").unwrap_or(&shown.bubble.title).to_owned();
    let key = shown.key.clone();
    let open = {
        let key = key.clone();
        card_button("buddy-card-open".into(), "Open", ink, false, move |s: &mut State| buddy::open_session(s, &key))
    };
    let head = row().key("buddy-card-head").gap(8.0).center_y()
        .child(text(title).font(PILL_NAME).color(ink).single_line().truncate().shrink().min_w(0.0))
        .child(spacer())
        .child(open);
    let mut card = col()
        .key("buddy-card")
        .w(PILL_W)
        .padding(14.0)
        .gap(10.0)
        .radius(shape::BUDDY_CARD_CORNER)
        .system_material(rune::SystemMaterial::Glass)
        .fill(ink.alpha(if dark { 0.10 } else { 0.18 }))
        .border(1.0, Color::WHITE.alpha(if dark { 0.22 } else { 0.5 }))
        .shadow(6.0, 22.0, Color::BLACK.alpha(0.22))
        .hit()
        .child(head);
    match &held.buttons {
        Buttons::Approve => {
            let what = col().key("buddy-card-what").padding(8.0).radius(shape::BUDDY_CARD_WHAT_CORNER).fill(ink.alpha(0.08))
                .child(text(held.what()).font(ASK_MONO).color(ink).max_lines(ASK_LINES).truncate());
            let (deny_key, allow_key) = (key.clone(), key.clone());
            let buttons = row().key("buddy-card-buttons").gap(8.0).justify_end()
                .child(card_button("buddy-card-deny".into(), "Deny", ink, false, move |s: &mut State| buddy::answer_pressed(s, &deny_key, Choice::Deny)))
                .child(card_button("buddy-card-allow".into(), "Allow once", ink, true, move |s: &mut State| buddy::answer_pressed(s, &allow_key, Choice::Allow)));
            card = card.child(what).child(buttons);
        }
        Buttons::Choose { question, options } => {
            card = card.child(text(question.clone()).font(PILL_WORDS).color(ink.alpha(0.85)).max_lines(2).truncate());
            let mut list = col().key("buddy-card-options").gap(CARD_GAP);
            for (i, label) in options.iter().enumerate() {
                let (key, chosen) = (key.clone(), label.clone());
                // Every option looks the same: the bubble never leans the person toward one.
                list = list.child(card_button(format!("buddy-card-option-{i}"), label, ink, false, move |s: &mut State| {
                    buddy::answer_pressed(s, &key, Choice::Option(chosen.clone()))
                }));
            }
            card = card.child(list);
        }
    }
    card
}

fn panel(key: &str, p: &Palette) -> El {
    col().key(key.to_owned()).w(BUBBLE_W).padding(PANEL_PAD).gap(2.0).radius(shape::BUDDY_PANEL_CORNER).fill(p.raised).border(1.0, p.hairline).shadow(4.0, 16.0, Color::BLACK.alpha(0.18)).hit()
}

/// A list row's session name: the label size, a step bolder.
const ROW_NAME: TextStyle = type_::BUDDY_ROW_NAME;

/// The list as the bubble is: liquid glass (Colin, 2 Dec: "This part should be liquid glass").
fn glass_panel(key: &str, ink: Color, dark: bool) -> El {
    col()
        .key(key.to_owned())
        .w(BUBBLE_W)
        .padding(PANEL_PAD)
        .gap(2.0)
        .radius(shape::BUDDY_GLASS_PANEL_CORNER)
        .system_material(rune::SystemMaterial::Glass)
        .fill(ink.alpha(if dark { 0.10 } else { 0.18 }))
        .border(1.0, Color::WHITE.alpha(if dark { 0.22 } else { 0.5 }))
        .shadow(6.0, 22.0, Color::BLACK.alpha(0.22))
        .hit()
}

fn list(s: &State, p: &Palette, dark: bool) -> El {
    let ink = if dark { Color::WHITE } else { p.text };
    let mut rows = col().key("buddy-rows").w_full().gap(2.0).shrink().scroll(ScrollSpec { stick_bottom: false });
    let sessions = s.board.rows();
    if sessions.is_empty() {
        rows = rows.child(row().w_full().h(ROW_H).px(8.0).center_y().child(text("No Claude Code sessions yet").font(type_::LABEL).color(ink.alpha(0.62))));
    }
    // The chat's own title (the Claude app's), so two sessions in one folder read apart; then what it is doing, quieter.
    for session in sessions {
        let dot = el().size(shape::BUDDY_STATE_DOT, shape::BUDDY_STATE_DOT).radius(shape::disc_radius(shape::BUDDY_STATE_DOT)).fill(state_colour(session.state));
        let words = row().gap(6.0).center_y().grow(1.0).shrink().min_w(0.0)
            .child(text(buddy::session_name(s, session)).font(ROW_NAME).color(ink).single_line().truncate().shrink().min_w(0.0))
            .child(text(row_state(session)).font(type_::LABEL).color(ink.alpha(0.62)).single_line().truncate().shrink().min_w(0.0));
        rows = rows.child(row().w_full().h(ROW_H).px(8.0).gap(8.0).center_y().child(dot).child(words).child(row_open_button(ink, session.key.clone())));
    }
    let setup_label = match s.hooks {
        Status::Present { .. } => "Remove from Claude Code…",
        Status::Outdated { .. } => "Update Claude Code…",
        _ => "Set up Claude Code…",
    };
    let setup_row = row()
        .key("buddy-setup-row")
        .w_full()
        .h(ROW_H)
        .px(8.0)
        .center_y()
        .radius(shape::BUDDY_SETUP_ROW_CORNER)
        .hover(ink.alpha(0.12))
        .child(text(setup_label).font(type_::LABEL).color(ink.alpha(0.72)))
        .on_press(buddy::setup_pressed);
    glass_panel("buddy-list", ink, dark).max_h(LIST_MAX_H).child(rows).child(setup_row)
}

fn plain_button(p: &Palette, key: &str, label: &str) -> El {
    row().key(key.to_owned()).h(28.0).px(12.0).center_y().radius(shape::BUDDY_PLAIN_BUTTON_CORNER).fill(p.selected).hover(p.hairline).child(text(label.to_owned()).font(type_::LABEL).color(p.text))
}

/// The setup panel: exactly what would be added, where, and the one press that adds it. Mouse only; the overlay takes no
/// key focus.
fn setup(s: &State, p: &Palette) -> El {
    let present = matches!(s.hooks, Status::Present { .. } | Status::Partly);
    let usable = match buddy::setup_blocker(&s.paths) {
        Some(blocker) => Err(blocker),
        None => hook_setup::header_file_is_usable(&s.paths.header_file),
    };
    let shown = match &usable {
        Ok(()) => text(hook_setup::shown_to_the_person(s.settings.port, &s.paths.header_file)).font(MONO).color(p.secondary).w_full().wrap_anywhere().selectable(true),
        Err(error) => text(error.clone()).font(type_::LABEL).color(p.red).w_full().wrap(),
    };
    // An older buddy's lines are replaced whole by Add: the new ones let the bubble answer an everyday ask.
    let outdated = matches!(s.hooks, Status::Outdated { .. });
    let title = if present { "Remove from Claude Code" } else if outdated { "Update Claude Code's lines" } else { "Set up Claude Code" };
    let mut panel = panel("buddy-setup", p)
        .h(SETUP_H)
        .gap(8.0)
        .child(text(title).font(type_::TITLE).color(p.text))
        .child(col().key("buddy-setup-lines").w_full().grow(1.0).shrink().scroll(ScrollSpec { stick_bottom: false }).child(shown))
        .child(text(format!("Settings file: {}", s.paths.settings.display())).font(type_::LABEL).color(p.muted).w_full().wrap_anywhere())
        .child(text(buddy::CLOUD_LINE).font(type_::LABEL).color(p.secondary).w_full().wrap());
    if let Some(error) = &s.setup_error {
        panel = panel.child(text(error.clone()).key("buddy-setup-error").font(type_::LABEL).color(p.red).w_full().wrap());
    }
    let cancel = plain_button(p, "buddy-setup-cancel", "Cancel").disabled(s.setup_busy).on_press(buddy::back_pressed);
    let mut buttons = row().w_full().justify_end().gap(8.0).child(cancel);
    if present {
        buttons = buttons.child(plain_button(p, "buddy-setup-remove", if s.setup_busy { "Removing…" } else { "Remove them" }).disabled(s.setup_busy).on_press(buddy::remove_pressed));
    } else if usable.is_ok() {
        buttons = buttons.child(plain_button(p, "buddy-setup-add", if s.setup_busy { "Saving…" } else if outdated { "Replace with these lines" } else { "Add these lines" }).disabled(s.setup_busy).on_press(buddy::add_pressed));
    }
    panel.child(buttons)
}
