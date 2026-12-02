//! The buddy's overlay: the pet in its corner, the bubble beside it, and the list or the setup panel on the side away
//! from the screen's edge. The root has no fill, so whatever the parts leave clear stays transparent; only the parts
//! are hit regions, so clicks anywhere else reach the apps underneath.
use crate::buddy::{self, Choice, Panel, Shown, State, ASK_LINES, CARD_BUTTON_H, CARD_GAP, BUBBLE_H, BUBBLE_W, PILL_W, GAP, FLOAT_PERIOD_S, FLOAT_RISE, PET_HEADROOM, PET_SIDE_ROOM, GHOST_HUE, GHOST_PLUSH, GHOST_SHAPE, GHOST_SLOT, LIST_MAX_H, PANEL_PAD, PET, PET_KEY, ROW_H, SETUP_H};
use crate::look::bot_stage::{FaceDrawing, LifeAsk, PresenceDot};
use crate::look::bots::bot_body::lit_bot_placed;
use crate::look::bots::{draw_bot_face_shape, draw_bot_shape, BotDrawSpec};
use crate::look::type_;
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

/// What the ghost was last drawn with on this thread, and whether its face was a screen; `None` when it was not drawn.
#[cfg(test)]
pub(crate) fn drawn_ghost() -> Option<(FaceDrawing, bool)> {
    DRAWN_GHOST.with(|drawn| drawn.borrow().clone())
}

/// The bubble's words, as Larynx's pill sets them (14-point medium), the name a step bolder, and Open's label.
const PILL_WORDS: TextStyle = TextStyle::new(14.0, 500.0);
const PILL_NAME: TextStyle = TextStyle::new(14.0, 600.0);
const PILL_OPEN: TextStyle = TextStyle::new(13.0, 600.0);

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
    // The pet's slot has room above it for a hop (`PET_HEADROOM`); the same room above the bubble keeps it level.
    let bubble = bubble.map(|b| if pet.is_some() { col().pt(PET_HEADROOM).child(b) } else { b });
    let mut line = row().key("buddy-line").gap(GAP);
    // The glass line sits level with the ghost's middle, as a word said beside it.
    line = line.center_y();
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

/// How often the overlay draws the float: 60 a second. At 15 it looked choppy to Colin (2 Dec: "why does this still
/// feel so low frame so choppy"); 60 is the main screen's rate, and a 240 Hz screen does not get four times the work.
pub(crate) const FLOAT_FPS: f32 = 60.0;

/// `@keyframes lcBotFloat` (shell.css:5387 at 3f8b2e0b2), sampled every 10% as Electron steps it, drawn smooth: the
/// same curve as Home's cover ghost (home_panel.rs `FLOAT_CURVE`).
pub(crate) const FLOAT_CURVE: &[[f32; 2]] = &[
    [0.0, 0.0], [0.1, 0.095], [0.2, 0.345], [0.3, 0.655], [0.4, 0.905], [0.5, 1.0],
    [0.6, 0.905], [0.7, 0.655], [0.8, 0.345], [0.9, 0.095], [1.0, 0.0],
];

/// The chosen pet playing the top state, or Locust's ghost with the computer face in the top state's mood.
fn pet(s: &State, light_theme: bool) -> El {
    let drawing = match (s.pet_image(), s.ghost_activity()) {
        (Some(image), _) => el().size(PET, PET).pixels_fit(image.pixels(), rune::SurfaceFit::Fit),
        // One fixed key on the floating node, so a rebuild never restarts the float at phase 0.
        (None, Some(activity)) if s.ghost_floats() => el()
            .key("buddy-float")
            .size(PET, PET)
            .child(ghost(s, activity, light_theme))
            .looping(rune::LoopSpec::slide(FLOAT_PERIOD_S, [0.0, 0.0], [0.0, -FLOAT_RISE]).easing(rune::Easing::Piecewise(FLOAT_CURVE)).max_fps(FLOAT_FPS)),
        (None, Some(activity)) => ghost(s, activity, light_theme),
        (None, None) => el().size(PET, PET),
    };
    // The ghost hops and flips up into the room above it; only the pet itself is pressed, so a click on the empty
    // room goes to whatever is under it.
    // The ghost moves a fraction of a pixel a frame (the float, the rig's bob and tilt): snapped to whole device pixels
    // it stepped one pixel every six or seven frames, which read as ~9 frames a second (Colin, 2 Dec: "it doesn't even
    // look like it's at 15 frames"). Unsnapped it glides, as Electron's canvas draws it.
    col().size(PET + 2.0 * PET_SIDE_ROOM, PET + PET_HEADROOM).justify_end().items_center().pixel_snap(false).child(el().key(PET_KEY).size(PET, PET).child(drawing).label("Locust Buddy").hit().on_press(buddy::pet_pressed))
}

/// The ghost on the bot rig, its face a screen: the stage steps it and redraws the drawing the window shows, so a
/// moving ghost rebuilds nothing. Its presence dot and a waiting face's amber ring are a teammate face's
/// (`TeammateBot`). Its motion is full, as the face you talk to in the main app, but it moves only while a session
/// needs the person, and has a moment now and then with nothing to do (`State::ghost_still`); every other mood is still.
fn ghost(s: &State, activity: FaceActivity, light_theme: bool) -> El {
    let presence = match s.ghost_dot().unwrap_or(activity) {
        FaceActivity::Working => Some(PresenceDot::Working),
        FaceActivity::Waiting => Some(PresenceDot::Waiting),
        FaceActivity::Blocked => Some(PresenceDot::Blocked),
        _ => None,
    };
    let ring = activity == FaceActivity::Waiting;
    // A presence at its size: at rest it keeps still between a resting teammate face's moments (faceLife.ts), each one a
    // single wake of the stage's, as Locust's own faces do.
    // At rest, as Electron's teammate face: still between its moments (faceState.ts MOTIONLESS), no breathing drift.
    // Colin, 2 Dec, on the always-live face: "he also has this like breathing motion where he's like throbbing".
    let life = LifeAsk { size: PET, hears: false, live: false };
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
        .radius(14.0)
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
        .h(BUBBLE_H - 12.0)
        .px(14.0)
        .center_y()
        .radius((BUBBLE_H - 12.0) / 2.0)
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
        .radius(BUBBLE_H / 2.0)
        .system_material(rune::SystemMaterial::Glass)
        .fill(ink.alpha(if dark { 0.10 } else { 0.18 }))
        .border(1.0, Color::WHITE.alpha(if dark { 0.22 } else { 0.5 }))
        .shadow(6.0, 22.0, Color::BLACK.alpha(0.22))
        .hit()
        .child(words)
        .child(open_button(p, dark, shown.key.clone()))
}

/// The command's words on the card: monospaced, as Claude Code shows it, so what is allowed is read exactly.
const ASK_MONO: TextStyle = TextStyle::new(12.5, 450.0).mono();

/// One of the card's buttons. `strong` is the one that lets Claude go on.
fn card_button(key: String, label: &str, ink: Color, strong: bool, press: impl Fn(&mut State) + 'static) -> El {
    row()
        .key(key)
        .h(CARD_BUTTON_H)
        .px(14.0)
        .center_y()
        .radius(CARD_BUTTON_H / 2.0)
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
        .radius(20.0)
        .system_material(rune::SystemMaterial::Glass)
        .fill(ink.alpha(if dark { 0.10 } else { 0.18 }))
        .border(1.0, Color::WHITE.alpha(if dark { 0.22 } else { 0.5 }))
        .shadow(6.0, 22.0, Color::BLACK.alpha(0.22))
        .hit()
        .child(head);
    match &held.buttons {
        Buttons::Approve => {
            let what = col().key("buddy-card-what").padding(8.0).radius(8.0).fill(ink.alpha(0.08))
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
    col().key(key.to_owned()).w(BUBBLE_W).padding(PANEL_PAD).gap(2.0).radius(14.0).fill(p.raised).border(1.0, p.hairline).shadow(4.0, 16.0, Color::BLACK.alpha(0.18)).hit()
}

/// A list row's session name: the label size, a step bolder.
const ROW_NAME: TextStyle = TextStyle::new(13.0, 600.0);

/// The list as the bubble is: liquid glass (Colin, 2 Dec: "This part should be liquid glass").
fn glass_panel(key: &str, ink: Color, dark: bool) -> El {
    col()
        .key(key.to_owned())
        .w(BUBBLE_W)
        .padding(PANEL_PAD)
        .gap(2.0)
        .radius(18.0)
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
        let dot = el().size(8.0, 8.0).radius(4.0).fill(state_colour(session.state));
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
        .radius(8.0)
        .hover(ink.alpha(0.12))
        .child(text(setup_label).font(type_::LABEL).color(ink.alpha(0.72)))
        .on_press(buddy::setup_pressed);
    glass_panel("buddy-list", ink, dark).max_h(LIST_MAX_H).child(rows).child(setup_row)
}

fn plain_button(p: &Palette, key: &str, label: &str) -> El {
    row().key(key.to_owned()).h(28.0).px(12.0).center_y().radius(8.0).fill(p.selected).hover(p.hairline).child(text(label.to_owned()).font(type_::LABEL).color(p.text))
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
    let cancel = plain_button(p, "buddy-setup-cancel", "Cancel").on_press(buddy::back_pressed);
    let mut buttons = row().w_full().justify_end().gap(8.0).child(cancel);
    if present {
        buttons = buttons.child(plain_button(p, "buddy-setup-remove", "Remove them").on_press(buddy::remove_pressed));
    } else if usable.is_ok() {
        buttons = buttons.child(plain_button(p, "buddy-setup-add", if outdated { "Replace with these lines" } else { "Add these lines" }).on_press(buddy::add_pressed));
    }
    panel.child(buttons)
}
