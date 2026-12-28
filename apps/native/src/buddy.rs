//! Locust Buddy: a small always-on helper that tells the person when a Claude Code session needs them. `--buddy` (or
//! a binary named `locust-buddy`) runs it as an accessory: no Dock icon, no window, one overlay in a corner of the
//! screen that never takes key focus. The pet there plays what the most urgent session is doing; a bubble beside it
//! says who needs the person and what for, with one **Open**; clicking the pet lists every session.
//!
//! The top of this file is the helper's state and what each event or press does to it, with no window and no I/O, so
//! it is tested headless. The window, the listener and the background jobs are wired up at the bottom (`run`).
use locust_core::bot_rig::{FaceActivity, BOT_FRAMES_PER_SECOND};
use locust_core::bot_spec::PetSource;
use locust_core::buddy::hook_setup::{self, Status};
use locust_core::buddy::listener::socket_beside;
use locust_core::buddy::settings::{self, Corner, Look};
use locust_core::buddy::moves::{self, Doing, Stance, Swing};
use locust_core::buddy::play::{carried_face, Around, Heart, Play, TRICK};
use locust_core::buddy::spot::{self, Area, PetBox, Spot};
use locust_core::buddy::answer::{self, Buttons};
use locust_core::buddy::{
    bubble as bubble_for, changes_from_hook, may_pop, may_speak, new_token, speak, spoken_line, start_holding, start_private, voice_clip, Answer, Ask, AskKind,
    Board, Bubble, BuddySettings, BuddyState, Change, Key, StartError, SWEEP_EVERY_MS,
};
use locust_core::login_item::{HostLoginItemSettings, LoginItem, LoginItemHost, LoginItemQuery};
use locust_core::pets::PetState;
use locust_core::pet_motion::{pet_cell_on, pet_next_change_on, pet_state_for, PetCell};
use crate::buddy_desk::{self, Desk};
use crate::buddy_open;
use crate::look::bot_stage::BotStage;
use crate::buddy_dot::{session_of, ROW, dot_colour, dot_menu_named, dot_picked, dot_tooltip, DotEffect, DotHost, DotItem};
use rune::{
    App, AppSpec, ImageCache, KeyPolicy, Latest, OverlayHandle, OverlayInput, OverlayOptions, OverlayPlacement, OverlaySpec, RunOptions, ScreenEdge, Tx, Waker,
    WindowSpec,
};
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The pet's element key: tests and tools find the pet by it.
pub const PET_KEY: &str = "buddy-pet";
/// The pet, square, in points. 96, not 64 (Colin, 1 Dec: "a lil small"): the ghost is vector and its lit body is
/// lit for the size it is drawn at, so it stays sharp at any size.
pub const PET: f32 = 96.0;
/// Room above the pet for the ghost's hops and flips (the rig lifts it up to ~29 units of its 100) and the float: the
/// window was the pet's own size, and a hop cut the ghost's head off flat at its top edge (2 Dec). Nothing is drawn
/// or pressed there; the bubble beside it gets the same room, so the two stay level.
pub const PET_HEADROOM: f32 = 36.0;
/// Room either side of the pet for a lean or a tilt, which the window's sides cut off the same way.
pub const PET_SIDE_ROOM: f32 = 12.0;
/// With no pet drawn, the buddy is Locust's own ghost with the computer face (Teammates > Look: the ghost, its face on
/// Screen), stepped by the same rig and stage as a teammate's face.
pub const GHOST_SHAPE: &str = "ghost";
/// The ghost's one hue: pearl, the white ghost Colin asked for (30 Nov), worn plush (`GHOST_PLUSH`).
pub const GHOST_HUE: &str = "pearl";
/// The ghost is drawn plush, the soft toy look of Settings > Plush, whatever the main app's setting is.
pub const GHOST_PLUSH: bool = true;
/// The stage's slot for the ghost.
pub const GHOST_SLOT: &str = "buddy-ghost";
/// The float's period and rise (`.lc-bot.is-floating`, shell.css:5381-5420 at 3f8b2e0b2): 3.8 s up 6% of the face and back.
/// The rise is a fraction of the face: Rune slides in fractions of the node's own size, never pixels.
pub const FLOAT_PERIOD_S: f64 = 3.8;
pub const FLOAT_RISE: f32 = 0.06;
/// One step of the ghost's rig while it moves, in milliseconds: the rig's full rate, as the face you are talking to has
/// in the main app (Electron `DRAWING_BEAT`, 30 a second; the side faces' 15 read choppy at the buddy's size).
const GHOST_STEP_MS: u64 = (1000.0 / BOT_FRAMES_PER_SECOND) as u64;
/// How long a finish shows its happy eyes before the ghost rests (and blinks) again.
pub(crate) const DONE_SHOW_MS: u64 = 6_000;
/// The bubble's and the panels' width, in points.
pub const BUBBLE_W: f32 = 320.0;
/// The bubble's widest: one line of glass hugs its words up to this, and they are cut short past it.
pub const PILL_W: f32 = 400.0;
/// The bubble's height: one line of glass, a capsule as Larynx's pill is (Colin, 1 Dec: style A, no close button; Open
/// opens the session and closes the bubble).
pub const BUBBLE_H: f32 = 44.0;
/// The ask card (a bubble grown for buttons): the most lines of a command it shows, its buttons' height, the gap between
/// options, and its height for an approve or for a question with `n` options. A command too long for these lines never
/// gets buttons (`answer::SHOWN_MAX`).
pub const ASK_LINES: usize = 3;
pub const CARD_BUTTON_H: f32 = 32.0;
pub const CARD_GAP: f32 = 6.0;
pub const APPROVE_CARD_H: f32 = 14.0 * 2.0 + CARD_BUTTON_H * 2.0 + 10.0 * 2.0 + 16.0 + ASK_LINES as f32 * 17.0;
pub fn choose_card_h(n: usize) -> f32 {
    14.0 * 2.0 + CARD_BUTTON_H + 10.0 * 2.0 + 2.0 * 19.0 + n as f32 * (CARD_BUTTON_H + CARD_GAP)
}
pub const GAP: f32 = 8.0;
/// One row of the list.
pub const ROW_H: f32 = 40.0;
pub const PANEL_PAD: f32 = 8.0;
pub const LIST_MAX_H: f32 = 420.0;
pub const SETUP_H: f32 = 400.0;
/// How far the overlay sits in from the screen's edges.
const EDGE_MARGIN: f32 = 16.0;
/// How the pet sits in its slot, from its middle: the slot's sides, the hop room above it, and its own bottom.
pub const PET_BOX: PetBox = PetBox { side: PET / 2.0 + PET_SIDE_ROOM, above: PET / 2.0 + PET_HEADROOM, below: PET / 2.0 };
/// How far a press on the pet travels before it is a drag and not a click, in points.
const DRAG_FROM: f32 = 3.0;
/// The scenes' canvas: room for the pet, a bubble beside it, and a panel above.
pub const SCENE_SIZE: (f32, f32) = (PET + GAP + BUBBLE_W, 480.0);
/// The file in the store's root that holds the hooks' `Authorization` line.
pub const HEADER_FILE: &str = "buddy-hook-header";
/// The folder in the store's root where a copy of Claude Code's settings is kept before the buddy changes them.
pub const BACKUPS_DIR: &str = "buddy-backups";
/// The line the setup panel always shows: hooks in a settings file do not reach sessions that run in the cloud.
pub const CLOUD_LINE: &str = "Cloud sessions are not covered: they do not read this file.";

/// The three places setting up Claude Code touches. Tests pass their own, in a temp folder.
#[derive(Debug, Clone, PartialEq)]
pub struct SetupPaths {
    /// Claude Code's settings file.
    pub settings: PathBuf,
    /// The hooks' header file, with the login token.
    pub header_file: PathBuf,
    /// Where the settings' original is copied before every change.
    pub backups: PathBuf,
}

impl SetupPaths {
    /// The real ones: Claude Code's own settings (it honours `CLAUDE_CONFIG_DIR`), and the buddy's files in the store's
    /// root. Without a store the files are relative, which the setup panel refuses to use.
    fn production(store_root: Option<&Path>) -> SetupPaths {
        let settings = locust_core::home_folder::path()
            .map(|home| hook_setup::settings_path(&home, std::env::var("CLAUDE_CONFIG_DIR").ok().as_deref()))
            .unwrap_or_else(|| PathBuf::from("settings.json"));
        let root = store_root.unwrap_or_else(|| Path::new(""));
        SetupPaths { settings, header_file: root.join(HEADER_FILE), backups: root.join(BACKUPS_DIR) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    None,
    List,
    Setup,
}

/// The bubble on show: the session, the state it popped for, and its words as they were when it popped.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub key: Key,
    pub state: BuddyState,
    pub bubble: Bubble,
}

/// An ask Claude Code is waiting on the bubble to answer (spec 6.3): which buttons it gets, the hook's own payload, and
/// the way back to the hook still waiting on it. Dropped unanswered, the hook hears nothing and Claude Code asks as usual.
pub struct Held {
    pub key: Key,
    pub buttons: Buttons,
    event: Value,
    answer: Answer,
    /// The ask as the board recorded it: the hold lasts while the session still waits on exactly this.
    ask: Option<Ask>,
}

impl Held {
    /// What the person is allowing, exactly as Claude Code asked: the whole command, or the file it changes.
    pub fn what(&self) -> String {
        let input = self.event.get("tool_input");
        let field = |name: &str| input.and_then(|i| i.get(name)).and_then(Value::as_str);
        field("command").or_else(|| field("file_path")).or_else(|| field("notebook_path")).unwrap_or_default().to_owned()
    }
}

/// The person's answer from the bubble.
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    Allow,
    Deny,
    Option(String),
}

/// A pet sheet cut into cells: (row, column) to its pixels' size and bytes, how many rows it has, and its in-betweens.
type Cells = (Vec<((u32, u32), u32, u32, Vec<u8>)>, u8, u8);

/// The chosen pet's cells, ready to draw; `None` draws the plain round face.
/// A pet the menu's avatar item can switch to: how the settings name it, and its name in the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetChoice {
    pub source: String,
    pub id: String,
    pub name: String,
}

pub enum PetSheet {
    None,
    Ready { cells: HashMap<(u32, u32), rune::Image>, rows: u8, tweens: u8 },
    /// A pixel buddy's poses (`buddy_pixel`), moved by `buddy::moves`.
    Buddy(Vec<rune::Pixels>),
    /// A buddy in characters (`buddy_ascii`), by its drawing's name, moved the same way.
    Ascii(String),
}

impl PetSheet {
    /// Whether `buddy::moves` moves it.
    fn moves(&self) -> bool {
        matches!(self, PetSheet::Buddy(_) | PetSheet::Ascii(_))
    }
}

/// What the sweep needs to know from outside, gathered off the UI thread: which pids are still running, and when each
/// waiting session's transcript was last written (milliseconds since the Unix epoch).
struct Facts {
    alive: HashMap<(locust_core::buddy::Key,i32,u64),locust_core::process_identity::Observation>,
    modified: HashMap<PathBuf, Option<u64>>,
}

type RestartListener = Box<dyn Fn(&str) -> Result<(), String> + Send>;

struct SetupAnswer {
    restart: Option<RestartListener>,
    result: Result<Status, String>,
}

pub struct State {
    pub board: Board,
    pub settings: BuddySettings,
    pub bubble: Option<Shown>,
    pub panel: Panel,
    pub sheet: PetSheet,
    /// The pets installed on this computer, in the pet library's order: what the avatar item steps through.
    pub pets: Vec<PetChoice>,
    /// Whether Claude Code's settings hold the buddy's hooks.
    pub hooks: Status,
    /// The files setting up Claude Code reads and writes, named in the setup panel.
    pub paths: SetupPaths,
    /// What the last press of Add or Remove said went wrong, shown in the setup panel.
    pub setup_error: Option<String>,
    /// Restarts the listener with a new token: the running helper's wiring. `None` where there is no listener.
    pub restart_listener: Option<RestartListener>,
    setup_job: Latest<SetupAnswer>,
    setup_gate: Arc<Mutex<bool>>,
    pub(crate) setup_busy: bool,
    quit_after_setup: bool,
    #[cfg(test)]
    setup_hold: Option<Box<dyn FnOnce() + Send>>,
    /// Which app is in front and which owns a session's pid, as `(front, owner)`: asked only when a finish arrives, the
    /// one event it matters for. The running helper sets it; a [`Moment`] that already knows them wins.
    pub app_lookup: Option<Box<dyn Fn(Option<i32>) -> (Option<i32>, Option<i32>) + Send>>,
    /// Counts the setting-up presses, so an older read of Claude Code's settings cannot undo what one did.
    hooks_gen: u64,
    /// The system's reduced-motion setting as the last view read it.
    reduced_motion: Cell<bool>,
    /// Milliseconds since the Unix epoch at the last poll: the pet's clock.
    now_ms: u64,
    /// The top state the pet is playing, and when it began.
    pet_since: (BuddyState, u64),
    /// When the next sweep is due, while anything is live.
    sweep_due_ms: Option<u64>,
    // What only the running helper has: its overlay, the size last given to it (None while hidden), and its jobs.
    overlay: Option<OverlayHandle<State>>,
    applied: Option<(f32, f32)>,
    images: Option<Arc<ImageCache>>,
    sweep_job: Latest<Facts>,
    titles_job: Latest<HashMap<String, String>>,
    /// The Claude app's titles for the sessions on the board, by session id: what the list calls each one, so two
    /// sessions in one folder are told apart. Read off the UI thread when the list opens.
    pub chat_titles: HashMap<String, String>,
    sheet_job: Latest<Option<Cells>>,
    hooks_job: Latest<(u64, Status)>,
    open_jobs: Vec<Opening>,
    /// The menu bar dot and what it last showed: its colour and tooltip, and its menu.
    dot: Option<Box<dyn DotHost>>,
    dot_shown: Option<([u8; 3], String)>,
    dot_menu_shown: Option<Vec<DotItem>>,
    /// Start at login: `None` unless run from its app, where the menu offers it.
    pub login: Option<LoginSwitch>,
    /// The person's own recorded lines (`<store>/buddy-voice`), if the running helper has a store; and which of them is next.
    pub voice: Option<PathBuf>,
    voice_turn: usize,
    /// Steps the ghost's rig while it moves, and holds it still once it settles.
    pub(crate) bot_stage: BotStage,
    /// The ghost's slow float, in points: bound to the ghost's node (`El::live_offset`), so a float step only redraws.
    /// Moved by the stage, it rebuilt and laid out the whole window 30 times a second at rest (Colin, 2 Dec: "5% is
    /// still too much").
    pub(crate) float_offset: rune::Live<[f32; 2]>,
    /// The overlay window whose layer Core Animation floats, while the ghost is alone on screen (`buddy_float`).
    float_layer: Option<u32>,
    /// The asks Claude Code is waiting on the bubble for: at most one a session.
    pub holds: Vec<Held>,
    /// The screens' visible areas, the main screen first: the Mac's in the running helper, a test's own in tests.
    pub screens: fn() -> Vec<Area>,
    /// What it does for its own sake: petting, a startle, a look at a long tool, a doze.
    pub play: Play,
    /// How long the person has been away: the Mac's own count in the running helper, a test's own in tests.
    pub idle_ms: fn() -> Option<u64>,
    /// The placement last given to the overlay.
    placed: Option<OverlayPlacement>,
    /// A drag of the pet under way.
    drag: Option<PetDrag>,
    /// The pet was just dragged, so the press its release also makes opens nothing.
    dragged: bool,
    /// How a carried pet hangs, when that was last worked out and where the pointer was; and when it was put down.
    swing: Swing,
    swung_ms: u64,
    held_x: f32,
    landed_ms: Option<u64>,
    /// When the desk came (`buddy_desk`); how it last looked and when it was cleared.
    pub(crate) desk_since: Option<u64>,
    pub(crate) desk_was: Option<(Desk, u64)>,
    desk_drawn: Option<Desk>,
    /// The chosen pixel buddy as the helpers wear it.
    pub(crate) minis: crate::buddy_pixel::Minis,
}

/// A drag of the pet: where on the pet it was grabbed (from its middle), where the pointer was pressed, and where the
/// pet sat before, put back if the drag is cancelled.
#[derive(Debug, Clone, Copy)]
struct PetDrag {
    grab: (f32, f32),
    pressed: (f32, f32),
    before: (Option<Spot>, Corner),
}

impl State {
    /// A helper with nothing on its board. Reads nothing: `run` loads the settings and passes them in.
    pub fn new(settings: BuddySettings) -> Self {
        State {
            board: Board::new(),
            settings,
            bubble: None,
            panel: Panel::None,
            sheet: PetSheet::None,
            pets: Vec::new(),
            hooks: Status::Absent,
            paths: SetupPaths { settings: PathBuf::from("settings.json"), header_file: PathBuf::from(HEADER_FILE), backups: PathBuf::from(BACKUPS_DIR) },
            setup_error: None,
            restart_listener: None,
            setup_job: Latest::default().own_workers(),
            setup_gate: Arc::new(Mutex::new(false)),
            setup_busy: false,
            quit_after_setup: false,
            #[cfg(test)]
            setup_hold: None,
            app_lookup: None,
            hooks_gen: 0,
            reduced_motion: Cell::new(false),
            now_ms: 0,
            pet_since: (BuddyState::Idle, 0),
            sweep_due_ms: None,
            overlay: None,
            applied: None,
            images: None,
            sweep_job: Latest::default(),
            titles_job: Latest::default(),
            chat_titles: HashMap::new(),
            sheet_job: Latest::default(),
            hooks_job: Latest::default(),
            open_jobs: Vec::new(),
            dot: None,
            dot_shown: None,
            dot_menu_shown: None,
            voice: None,
            voice_turn: 0,
            login: None,
            bot_stage: BotStage::default(),
            float_offset: rune::Live::new([0.0, 0.0]),
            float_layer: None,
            holds: Vec::new(),
            screens: crate::buddy_place::screens,
            play: Play::default(),
            idle_ms: crate::buddy_place::idle_ms,
            placed: None,
            drag: None,
            dragged: false,
            swing: Swing::default(),
            swung_ms: 0,
            held_x: 0.0,
            landed_ms: None,
            desk_since: None,
            desk_was: None,
            desk_drawn: None,
            minis: crate::buddy_pixel::Minis::default(),
        }
    }

    /// Any pet while it is carried, or just put down, and for how long it has been.
    pub(crate) fn in_hand(&self, now_ms: u64) -> Option<(Doing, u64)> {
        if self.settings.look != Look::Pet {
            return None;
        }
        if self.drag.is_some() && self.dragged {
            return Some((Doing::Carried { tilt: self.swing.tilt }, 0));
        }
        self.landed_ms.map(|at| now_ms.saturating_sub(at)).filter(|t| *t < moves::LANDED_MS).map(|t| (Doing::Landed, t))
    }

    /// How far a pet in hand tilts about its head, in degrees: its swing, which dies out as it lands.
    fn hand_tilt(&self, now_ms: u64) -> f64 {
        match self.in_hand(now_ms) {
            _ if self.still() => 0.0,
            Some((Doing::Landed, t)) => self.swing.tilt * (1.0 - t as f64 / moves::LANDED_MS as f64),
            Some(_) => self.swing.tilt,
            None => 0.0,
        }
    }

    pub(crate) fn hand_tilt_now(&self) -> f64 {
        self.hand_tilt(self.now_ms)
    }

    /// What a pixel buddy does at `now_ms` and for how long already; `None` when none is drawn. The hand that carries
    /// it comes first, then a pat or another act, then what the sessions are at.
    pub(crate) fn buddy_doing(&self, now_ms: u64) -> Option<(Doing, u64)> {
        if self.settings.look != Look::Pet || !self.sheet.moves() {
            return None;
        }
        if let Some(doing) = self.in_hand(now_ms).or_else(|| self.play.doing(now_ms)) {
            return Some(doing);
        }
        let top = self.mood(now_ms);
        let mood = match top {
            BuddyState::NeedsYou => Doing::Asking,
            BuddyState::Blocked => Doing::Stuck,
            BuddyState::Ready => Doing::Finished,
            BuddyState::Working => Doing::Working,
            BuddyState::Idle => Doing::Resting,
        };
        Some((mood, if self.pet_since.0 == top { now_ms.saturating_sub(self.pet_since.1) } else { 0 }))
    }

    pub(crate) fn buddy_stance(&self, now_ms: u64) -> Option<Stance> {
        let stance = self.buddy_doing(now_ms).map(|(doing, t)| moves::stance(doing, t, self.still()))?;
        let tilt = self.hand_tilt(now_ms);
        Some(if tilt == 0.0 { stance } else { Stance { tilt, hung: true, ..stance } })
    }

    /// What the pet acts out: the board's most urgent state, but work goes on before a finish it has already been happy
    /// about.
    pub(crate) fn mood(&self, now_ms: u64) -> BuddyState {
        self.board.mood(now_ms, DONE_SHOW_MS)
    }

    #[cfg(test)]
    pub(crate) fn set_now(&mut self, now_ms: u64) {
        self.now_ms = now_ms;
    }

    /// The desk as the view draws it now.
    pub(crate) fn desk_now(&self) -> Option<Desk> {
        Desk::at(self, self.now_ms)
    }

    /// An installed pet's picture for a helper in `pose`; `None` when the pet is not one.
    pub(crate) fn mini_image(&self, pose: moves::Pose) -> Option<rune::Image> {
        let PetSheet::Ready { cells, rows, tweens } = &self.sheet else { return None };
        let state = match pose {
            moves::Pose::Joy => PetState::Jumping,
            moves::Pose::WaveLow | moves::Pose::WaveHigh => PetState::Waving,
            _ => PetState::Running,
        };
        let step = self.now_ms - self.now_ms % locust_core::buddy::desk_art::STEP_MS;
        let cell = pet_cell_on(state, (step % 60_000) as f64, *rows, *tweens, self.still());
        cells.get(&(cell.row, cell.column)).or_else(|| cells.get(&(0, 0))).cloned()
    }

    /// The z's over a dozing pixel buddy at `now_ms`.
    pub(crate) fn buddy_zs(&self, now_ms: u64) -> Vec<Heart> {
        match self.buddy_doing(now_ms) {
            Some((Doing::Act("doze"), t)) if !self.still() => moves::zs(t - t % 100),
            _ => Vec::new(),
        }
    }

    /// The pixel buddy as the view draws it now.
    pub(crate) fn buddy_stance_now(&self) -> Option<Stance> {
        self.buddy_stance(self.now_ms)
    }

    pub(crate) fn buddy_zs_now(&self) -> Vec<Heart> {
        self.buddy_zs(self.now_ms)
    }

    /// Whether a pixel buddy has nothing to do, so it may doze off.
    fn buddy_rests(&self, now_ms: u64) -> bool {
        self.settings.look == Look::Pet && self.sheet.moves() && match self.mood(now_ms) {
            BuddyState::Idle => true,
            top @ BuddyState::Ready => self.pet_since.0 == top && now_ms.saturating_sub(self.pet_since.1) >= DONE_SHOW_MS,
            _ => false,
        }
    }

    /// Whether the pet stands still: the system asks for less motion.
    pub fn still(&self) -> bool {
        self.reduced_motion.get()
    }

    pub(crate) fn note_reduced_motion(&self, reduced: bool) {
        self.reduced_motion.set(reduced);
    }

    /// The hearts in the air now, hanging still when the person asked for less motion.
    pub(crate) fn hearts(&self) -> Vec<Heart> {
        self.play.hearts(self.now_ms, !self.still())
    }

    /// The cell the pet shows now, when a pet sheet is ready.
    fn drawn_cell(&self) -> Option<PetCell> {
        let PetSheet::Ready { rows, tweens, .. } = &self.sheet else { return None };
        let top = self.mood(self.now_ms);
        // Petted, it waves, or jumps for the trick; then it is back at what it was doing.
        if let Some((since, trick)) = self.play.petted(self.now_ms).filter(|_| !self.still()) {
            let state = if trick { PetState::Jumping } else { PetState::Waving };
            return Some(pet_cell_on(state, self.now_ms.saturating_sub(since) as f64, *rows, *tweens, false));
        }
        let elapsed = if self.pet_since.0 == top { self.now_ms.saturating_sub(self.pet_since.1) } else { 0 };
        Some(pet_cell_on(pet_state_for(face_for(top)), elapsed as f64, *rows, *tweens, self.still()))
    }

    /// What the ghost plays, or `None` when a pet is drawn in its place (or no pet look at all). The ghost stands in for
    /// a chosen pet until its sheet is ready, as a teammate's bot does. It plays the top state's activity, as Electron's
    /// face does (faceState.ts), except that a finish shows Done's happy eyes for `DONE_SHOW_MS` and then rests. Colin,
    /// 2 Dec, on the eyes never moving: he nearly always has a session working or finished, and both held still.
    pub(crate) fn ghost_activity_at(&self, now_ms: u64) -> Option<FaceActivity> {
        if self.settings.look != Look::Pet || self.drawn_cell().is_some() || self.sheet.moves() {
            return None;
        }
        let top = self.mood(now_ms);
        Some(match top {
            BuddyState::Ready if self.pet_since.0 == top && now_ms.saturating_sub(self.pet_since.1) >= DONE_SHOW_MS => FaceActivity::Idle,
            _ => face_for(top),
        })
    }

    /// When a finish's happy eyes give way to the resting face, if they are showing now.
    pub(crate) fn done_ends_at(&self, now_ms: u64) -> Option<u64> {
        (self.pet_since.0 == BuddyState::Ready && self.ghost_activity_at(now_ms) == Some(FaceActivity::Done)).then(|| self.pet_since.1 + DONE_SHOW_MS)
    }


    /// Whether the ghost is drawn still: while a session is stuck (Electron's blocked face is motionless), and always
    /// when the person asked for less motion. Otherwise it lives as Electron's face does: it jumps while a session
    /// needs the person, bobs and looks about while one works, and at rest blinks and looks about with a moment now and
    /// then (Colin, 2 Dec, comparing it with Electron's ghost: "the other one used to look around").
    pub(crate) fn ghost_still_at(&self, now_ms: u64) -> bool {
        self.still() || match self.ghost_activity_at(now_ms) {
            None => true,
            // Stuck, it still answers a pat.
            Some(activity) => activity == FaceActivity::Blocked && self.play.face(now_ms).is_none(),
        }
    }

    /// Whether the ghost floats on a slow bob, as Home's cover ghost does (`lcBotFloat`): in every mood but a waiting
    /// one, which jumps instead, and never when the person asked for less motion. Colin, 1 Dec: "I don't want it to be
    /// completely still ... just sitting there kind of latently alive, not bouncing around".
    pub(crate) fn ghost_floats(&self) -> bool {
        !self.still() && self.ghost_activity_at(self.now_ms).is_some_and(|a| a != FaceActivity::Waiting)
    }

    /// Until when the ghost may come alive on its own (`useAwake`): always while it moves at all, since the buddy has
    /// no window to leave; never otherwise.
    pub(crate) fn ghost_awake_until(&self) -> Option<f64> {
        (!self.ghost_still()).then_some(f64::INFINITY)
    }

    /// Whether the ghost is drawn still now, on the pet's clock.
    pub(crate) fn ghost_still(&self) -> bool {
        self.ghost_still_at(self.now_ms)
    }

    /// What the ghost plays now, on the pet's clock.
    pub(crate) fn ghost_activity(&self) -> Option<FaceActivity> {
        self.ghost_activity_at(self.now_ms)
    }

    /// The chosen pet's picture for now; `None` draws the ghost.
    pub(crate) fn pet_image(&self) -> Option<rune::Image> {
        let cell = self.drawn_cell()?;
        let PetSheet::Ready { cells, .. } = &self.sheet else { return None };
        cells.get(&(cell.row, cell.column)).or_else(|| cells.get(&(0, 0))).cloned()
    }
}

impl Default for State {
    fn default() -> Self {
        State::new(BuddySettings::default())
    }
}

/// The time an event is handled at. `front_app` is the frontmost app's pid, and `owner_app` the app that owns the
/// session the event is about; each is `None` when not known (and not looked up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moment {
    pub now_ms: u64,
    pub minute_of_day: u16,
    pub front_app: Option<i32>,
    pub owner_app: Option<i32>,
}

impl Moment {
    /// `now_ms` (milliseconds since the Unix epoch), with its minute of the local day.
    pub fn at(now_ms: u64) -> Moment {
        use chrono::{TimeZone, Timelike};
        let local = i64::try_from(now_ms).ok().and_then(|ms| chrono::Local.timestamp_millis_opt(ms).single());
        let minute_of_day = local.map_or(0, |t| (t.hour() * 60 + t.minute()) as u16);
        Moment { now_ms, minute_of_day, front_app: None, owner_app: None }
    }
}

/// What the caller must do after an event: say a line aloud.
#[derive(Debug, Default, PartialEq)]
pub struct Effects {
    pub speak: Option<String>,
    /// A line from the person's own voice folder, played instead of `speak` when there is one for the state.
    pub clip: Option<PathBuf>,
}

/// The launch agent's label, and so its file's name in the person's LaunchAgents folder: its own, beside Locust's.
pub const LOGIN_LABEL: &str = "lol.locust.buddy";

/// A launch agent that opens the helper at login with no arguments: the executable's name, `locust-buddy`, is what
/// makes it the buddy (`wanted`), so Locust's own `--background` is left off.
pub struct BuddyAgent(pub crate::os_hosts::LaunchAgent);

impl LoginItemHost for BuddyAgent {
    fn set_login_item_settings(&mut self, open_at_login: bool, _query: Option<&LoginItemQuery>) {
        let bare = LoginItemQuery { path: String::new(), args: Vec::new() };
        self.0.set_login_item_settings(open_at_login, Some(&bare));
    }
    fn get_login_item_settings(&self, query: Option<&LoginItemQuery>) -> HostLoginItemSettings {
        self.0.get_login_item_settings(query)
    }
}

/// Whether the helper starts at login, and the one way to change it: the person's pick in the menu.
pub struct LoginSwitch {
    item: LoginItem<Box<dyn LoginItemHost>>,
    on: bool,
}

impl LoginSwitch {
    /// Reads where the host stands now. Sets nothing.
    pub fn new(host: Box<dyn LoginItemHost>) -> Self {
        let item = LoginItem::new(host, true, "", "darwin");
        let on = item.read().open_at_login;
        LoginSwitch { item, on }
    }

    pub fn on(&self) -> bool {
        self.on
    }

    /// Turns it the other way and shows what the host now says.
    pub fn toggle(&mut self) {
        self.on = self.item.set(!self.on).open_at_login;
    }
}

/// The buddy is asked for with `--buddy`, or by running a binary named `locust-buddy`.
pub fn wanted(args: &[String], exe_name: Option<&str>) -> bool {
    args.get(1).map(String::as_str) == Some("--buddy") || exe_name == Some("locust-buddy")
}

/// What the pet plays for the most urgent state on the board.
pub fn face_for(state: BuddyState) -> FaceActivity {
    match state {
        BuddyState::NeedsYou => FaceActivity::Waiting,
        BuddyState::Blocked => FaceActivity::Blocked,
        BuddyState::Ready => FaceActivity::Done,
        BuddyState::Working => FaceActivity::Working,
        BuddyState::Idle => FaceActivity::Idle,
    }
}

/// The pet's cell `elapsed_ms` after the board's top state became `state`, on an 8-wide sheet of `rows` rows.
#[cfg(test)]
pub fn pet_cell(state: BuddyState, elapsed_ms: f64, rows: u8, still: bool) -> PetCell {
    locust_core::pet_motion::pet_cell_at(pet_state_for(face_for(state)), elapsed_ms, rows, still)
}

/// Applies one hook post. A change worth a bubble pops one, unless it is quiet; it is said aloud only when that is
/// switched on too.
pub fn on_event(s: &mut State, body: Value, pid: Option<i32>, at: &Moment) -> Effects {
    on_event_held(s, body, pid, at, None)
}

/// [`on_event`] for a hook that waits on the bubble, with the way back to it. Any newer event from the same session lets
/// go of what that session was holding (the person answered in Claude Code, or it moved on), except the permission
/// prompt's own Notification, which only repeats the ask. A held everyday ask keeps its way back for the buttons; any
/// other is let go of at once, so Claude Code asks as it always does. A held question is an ask of its own: Claude Code
/// sends it as a tool starting, so it is raised here.
pub fn on_event_held(s: &mut State, body: Value, pid: Option<i32>, at: &Moment, answer: Option<Answer>) -> Effects {
    let key = body.get("session_id").and_then(Value::as_str).filter(|id| !id.is_empty()).map(|id| Key { source: locust_core::buddy::Source::ClaudeCode, id: id.to_owned() });
    let mut held = match (key, answer, answer::buttons_for(&body)) {
        (Some(key), Some(answer), Some(buttons)) => Some(Held { key, buttons, event: body.clone(), answer, ask: None }),
        _ => None,
    };
    let mut changes = changes_from_hook(&body, pid);
    if let Some(Held { key, buttons: Buttons::Choose { question, .. }, .. }) = &held {
        changes.push(Change::Asked { key: key.clone(), ask: Ask { kind: AskKind::Question, what: question.clone() } });
    }
    let desk_key = body.get("session_id").and_then(Value::as_str).map(|id| Key { source: locust_core::buddy::Source::ClaudeCode, id: id.to_owned() });
    let effects = on_changes(s, changes, pid, at);
    if let Some(key) = desk_key {
        s.board.at_desk(&key, &body, at.now_ms);
    }
    let working = s.board.top() == BuddyState::Working;
    s.play.heard(&body, working, at.now_ms);
    if let Some(new) = &mut held {
        // A newer held ask from the session takes the place of the one before it.
        s.holds.retain(|old| old.key != new.key);
        new.ask = s.board.get(&new.key).and_then(|session| session.ask.clone());
    }
    // Held only while its bubble shows it: a quiet hour, or a bubble that did not pop, lets go at once.
    s.holds.extend(held.filter(|held| s.bubble.as_ref().is_some_and(|shown| shown.key == held.key)));
    let_go_of_finished_asks(s);
    effects
}

/// Lets go of every hold whose session no longer waits on that very ask: it was answered in Claude Code, refused, a
/// newer ask or turn took its place, or the session ended; and of one whose bubble gave way to another session's, since
/// its buttons are nowhere then and Claude Code would wait for them until the hook gave up. What counts as an answer is the board's call (another tool
/// finishing, or the question's second hook, is not one); Claude Code then asks as it always does.
fn let_go_of_finished_asks(s: &mut State) {
    let (board, bubble) = (&s.board, &s.bubble);
    s.holds.retain(|held| bubble.as_ref().is_some_and(|shown| shown.key == held.key) && board.get(&held.key).is_some_and(|session| session.state == BuddyState::NeedsYou && session.ask == held.ask));
}

fn on_changes(s: &mut State, changes: Vec<Change>, pid: Option<i32>, at: &Moment) -> Effects {
    let mut popped = None;
    for change in changes {
        if let Some(pop) = s.board.apply(change, at.now_ms) {
            popped = Some(pop);
        }
    }
    let mut effects = Effects::default();
    if let Some(pop) = popped.filter(|_| may_pop(&s.settings, at.minute_of_day))
        && let Some(session) = s.board.get(&pop.key)
    {
        // A finish does not pop while its own app is in front. Only the app is known, not which tab or window of it, so
        // an ask or a stuck turn always pops: missing one is worse than one bubble too many.
        let seen_already = pop.state == BuddyState::Ready && {
            let (front, owner) = match (at.front_app, at.owner_app, &s.app_lookup) {
                (None, None, Some(lookup)) => lookup(pid.or(session.pid)),
                _ => (at.front_app, at.owner_app),
            };
            owner.is_some() && owner == front
        };
        if !seen_already && let Some(bubble) = bubble_for(session, at.now_ms) {
            if may_speak(&s.settings, at.minute_of_day) {
                match s.voice.as_deref().and_then(|dir| voice_clip(dir, &pop.state, s.voice_turn)) {
                    Some(clip) => {
                        s.voice_turn += 1;
                        effects.clip = Some(clip);
                    }
                    None => effects.speak = Some(spoken_line(&bubble)),
                }
            }
            s.bubble = Some(Shown { key: pop.key, state: pop.state, bubble });
        }
    }
    keep_bubble_current(s);
    effects
}

/// A bubble stays until it is pressed or its own session's state changes.
fn keep_bubble_current(s: &mut State) {
    if let Some(shown) = &s.bubble
        && s.board.get(&shown.key).is_none_or(|session| session.state != shown.state)
    {
        s.bubble = None;
    }
}

/// The buttons the bubble shows for `key`'s held ask, if it holds one.
pub fn held<'a>(s: &'a State, key: &Key) -> Option<&'a Held> {
    s.holds.iter().find(|held| &held.key == key)
}

/// The person answered `key`'s held ask from the bubble: the reply goes to the hook once, and the ask is let go of either
/// way. The bubble goes and the session counts as answered; what Claude does next shows on the board.
pub fn answer_pressed(s: &mut State, key: &Key, choice: Choice) {
    let Some(at) = s.holds.iter().position(|held| &held.key == key) else { return };
    let held = s.holds.remove(at);
    let reply = match (&choice, &held.buttons) {
        (Choice::Allow, Buttons::Approve) => Some(answer::allow_reply()),
        (Choice::Deny, Buttons::Approve) => Some(answer::deny_reply()),
        (Choice::Option(label), Buttons::Choose { .. }) => answer::choice_reply(&held.event, label),
        _ => None,
    };
    let Some(reply) = reply else { return };
    held.answer.send(reply);
    s.board.apply(Change::Answered { key: key.clone(), ask: held.ask.clone() }, s.now_ms);
    if s.bubble.as_ref().is_some_and(|shown| &shown.key == key) {
        s.bubble = None;
    }
    keep_bubble_current(s);
}

/// The person pressed Open for `key`: a finished or stuck session has been seen, and its bubble goes. A held ask is let
/// go of, so Claude Code asks there as usual. Gives the pid to bring forward.
pub fn open_pressed(s: &mut State, key: &Key) -> Option<i32> {
    s.holds.retain(|held| &held.key != key);
    let pid = s.board.get(key)?.pid;
    s.board.dismiss(key);
    if s.bubble.as_ref().is_some_and(|shown| &shown.key == key) {
        s.bubble = None;
    }
    keep_bubble_current(s);
    pid
}

/// The person pressed the bubble away: it hides, and a finished or stuck session counts as seen.
pub fn bubble_pressed(s: &mut State) {
    if let Some(shown) = s.bubble.take() {
        s.holds.retain(|held| held.key != shown.key);
        s.board.dismiss(&shown.key);
    }
}

/// A click on the pet, as Rune reports it.
pub fn pet_clicked(s: &mut State) {
    pet_clicked_at(s, epoch_ms());
}

/// Two quick clicks pet it. One opens or closes the list, once no second has come (`Play::list_due`). The press a
/// drag's release makes does neither.
pub fn pet_clicked_at(s: &mut State, now_ms: u64) {
    if !std::mem::take(&mut s.dragged) {
        s.play.click(now_ms);
        s.now_ms = s.now_ms.max(now_ms);
    }
}

/// Steps what the pet does for its own sake to `now_ms`. True when the view must be built again for it.
pub(crate) fn step_play(s: &mut State, now_ms: u64) -> bool {
    let listed = s.play.list_due(now_ms);
    if listed {
        pet_pressed(s);
    }
    let flying = !s.hearts().is_empty();
    // Only the ghost and the pixel buddies have a sleeping face; asked for less motion, or with another pet drawn,
    // nobody looks whether you are there.
    let resting = (s.ghost_activity_at(now_ms) == Some(FaceActivity::Idle) || s.buddy_rests(now_ms)) && !s.still();
    let idle_ms = if resting { (s.idle_ms)() } else { None };
    s.play.step(now_ms, Around { working: s.mood(now_ms) == BuddyState::Working, resting, idle_ms });
    listed || flying || !s.play.hearts(now_ms, !s.still()).is_empty()
}

/// Steps the desk to `now`: helpers that have left are let go, and it is noted when the desk came and went. True when it
/// looks different.
pub(crate) fn step_desk(s: &mut State, now: u64) -> bool {
    let before = s.desk_drawn.take();
    s.board.prune(now);
    let busy = s.settings.desk && s.settings.look == Look::Pet && s.board.screen(s.mood(now), now, DONE_SHOW_MS).is_some();
    if busy {
        s.desk_since.get_or_insert(now);
        s.desk_was = None;
    } else if s.desk_since.take().is_some() {
        s.desk_was = before.clone().map(|desk| (desk, now));
    }
    s.desk_drawn = Desk::at(s, now);
    if s.desk_drawn.is_none() {
        s.desk_was = None;
    }
    s.desk_drawn != before
}

/// A lone click on the pet opens or closes the list; opening it checks for sessions that ended unannounced.
pub fn pet_pressed(s: &mut State) {
    if s.panel == Panel::List {
        s.panel = Panel::None;
    } else {
        s.panel = Panel::List;
        request_sweep(s);
        request_titles(s);
    }
}

/// A press on the pet began, `grab` points from its middle, the pointer at `pointer` (global points).
pub fn pet_drag_began(s: &mut State, grab: (f32, f32), pointer: (f32, f32)) {
    s.drag = Some(PetDrag { grab, pressed: pointer, before: (s.settings.spot, s.settings.corner) });
    s.dragged = false;
    (s.swing, s.held_x) = (Swing::default(), pointer.0);
}

/// The pointer moved with the pet held: once past the click distance the pet follows it, kept whole on the screen it is
/// over (or the nearest one), its bubble opening toward that screen's middle.
pub fn pet_drag_moved(s: &mut State, pointer: (f32, f32)) {
    let Some(drag) = s.drag else { return };
    if !s.dragged && (pointer.0 - drag.pressed.0).hypot(pointer.1 - drag.pressed.1) < DRAG_FROM {
        return;
    }
    let held = Spot { x: pointer.0 - drag.grab.0, y: pointer.1 - drag.grab.1 };
    let screens = (s.screens)();
    let Some(area) = spot::screen_of(held, &screens).or_else(|| spot::nearest(held, &screens)) else { return };
    let at = spot::kept_on(held, area, PET_BOX);
    s.dragged = true;
    s.swing.pulled(f64::from(pointer.0 - s.held_x));
    s.held_x = pointer.0;
    s.settings.spot = Some(at);
    s.settings.corner = spot::corner_on(at, area);
    apply_window(s);
}

/// The press let go: a drop is saved; a cancelled drag puts the pet back where it was.
pub fn pet_drag_ended(s: &mut State, cancelled: bool, store: Option<&locust_core::store::Store>) {
    let Some(drag) = s.drag.take() else { return };
    if !s.dragged {
        return;
    }
    s.landed_ms = Some(s.now_ms);
    if cancelled {
        (s.settings.spot, s.settings.corner) = drag.before;
        s.dragged = false;
        apply_window(s);
        return;
    }
    if let Some(store) = store
        && let Err(error) = settings::save(store, &s.settings)
    {
        eprintln!("Locust Buddy could not save its settings: {error}");
    }
}

/// The pet's drag, as Rune reports it: the pointer read in global points from the system, since the overlay moves under
/// it and its window points stand still.
pub fn pet_dragged(s: &mut State, d: &mut rune::Drag, _tx: &mut Tx) {
    let Some(pointer) = crate::buddy_place::pointer() else { return };
    match d.phase {
        rune::Phase::Down => pet_drag_began(s, (d.x - PET / 2.0, d.y - PET / 2.0), pointer),
        rune::Phase::Move => pet_drag_moved(s, pointer),
        rune::Phase::Up => {
            if !d.cancelled() {
                pet_drag_moved(s, pointer);
            }
            let store = locust_core::native::store();
            pet_drag_ended(s, d.cancelled(), store.as_ref());
        }
    }
}

/// The pointer came over the pet, or left it: the ghost notices, and looks at it (`BotStage::set_hover`).
pub fn pet_hovered(s: &mut State, over: bool, tx: &mut Tx) {
    s.bot_stage.set_hover(GHOST_SLOT, over);
    tx.wake_after(Duration::from_millis(GHOST_STEP_MS));
}

/// The pointer moved over the pet, to `at` in its own points: the ghost's eyes and head follow.
pub fn pet_pointed_at(s: &mut State, at: rune::PointerEvent, tx: &mut Tx) {
    look_at(s, (f64::from(at.x), f64::from(at.y)));
    tx.wake_after(Duration::from_millis(GHOST_STEP_MS));
}

/// Turns the ghost to (`x`, `y`) in the pet's own points. He sees the pointer only while it is over him, so it counts for
/// more than its distance: by his own edge he looks all the way to that side.
fn look_at(s: &State, (x, y): (f64, f64)) {
    const REACH: f64 = 2.4;
    let size = f64::from(PET);
    // His eyes sit a little below the middle of his box (`pointer_pull`).
    let (middle, eyes) = (size / 2.0, size * 0.6);
    s.bot_stage.point_at(GHOST_SLOT, middle + (x - middle) * REACH, eyes + (y - eyes) * REACH, size);
}

/// Open, in the session's own app: the app that owns the session's process is brought forward, and the session counts
/// as opened ([`open_pressed`]). When there is no pid, no app, or the app would not come forward, the session stays as
/// it was and a bubble on show for it gains a line saying which folder it is in; with no bubble, a press marks it seen. A second press on the same bubble does too.
/// `owner` and `bring` are the real ones in the running helper. Whether an app came forward.
#[cfg(test)]
pub fn open_in_app(s: &mut State, key: &Key, owner: &dyn Fn(i32) -> Option<i32>, bring: &dyn Fn(i32) -> bool) -> bool {
    let session = s.board.get(key);
    let folder = session.map(|session| session.folder.display().to_string()).unwrap_or_default();
    let brought = session.and_then(|session| session.pid).and_then(owner).is_some_and(bring);
    finish_open(s, key, &folder, brought)
}

fn finish_open(s: &mut State, key: &Key, folder: &str, brought: bool) -> bool {
    if brought {
        open_pressed(s, key);
        return true;
    }
    let line = format!("In {folder}");
    // The first press says where the session is; pressing again (or having nothing to say) opens it as seen, so Open is
    // never a dead button.
    let told = folder.is_empty() || s.bubble.as_ref().is_some_and(|shown| &shown.key == key && shown.bubble.body.lines().any(|existing| existing == line));
    match s.bubble.as_mut().filter(|shown| &shown.key == key && !told) {
        Some(shown) => shown.bubble.body = if shown.bubble.body.is_empty() { line } else { format!("{}\n{line}", shown.bubble.body) },
        None => {
            open_pressed(s, key);
        }
    }
    false
}

struct Opening {
    session: locust_core::buddy::Session,
    held_event: Option<Value>,
    job: Latest<bool>,
}

#[cfg(test)]
type OpenTest = Arc<dyn Fn(&str, i32) -> bool + Send + Sync>;
#[cfg(test)]
thread_local! { static TEST_OPEN_SESSION: std::cell::RefCell<Option<OpenTest>> = const { std::cell::RefCell::new(None) }; }

/// Open can traverse the Claude app's chat tree and wait for a child
/// process. The Buddy overlay keeps listening while that lookup is out.
pub fn open_session(s: &mut State, key: &Key) {
    if s.open_jobs.iter().any(|asked| &asked.session.key == key) { return; }
    let Some(session) = s.board.get(key).cloned() else { return };
    let Some(pid) = session.pid else {
        finish_open(s, key, &session.folder.to_string_lossy(), false);
        return;
    };
    let held_event = held(s, key).map(|ask| ask.event.clone());
    let job = s.hooks_job.sibling().own_workers();
    let id = key.id.clone();
    #[cfg(test)]
    let stand_in = TEST_OPEN_SESSION.with(|slot| slot.borrow().clone());
    job.request((id, pid), move |(id, pid)| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if let Some(open) = stand_in { return open(&id, pid); }
            // A session in Claude's Code tab opens its own chat. A terminal
            // session brings its owning app forward, as before.
            let bring = |pid| buddy_open::chat_link(&id).is_some_and(|link| buddy_open::open_link(&link)) || buddy_open::bring_forward(pid);
            buddy_open::owner_of(pid).is_some_and(bring)
        })).unwrap_or(false)
    });
    s.open_jobs.push(Opening { session, held_event, job });
}

fn poll_open(s: &mut State) -> bool {
    let mut changed = false;
    let mut at = 0;
    while at < s.open_jobs.len() {
        let Some(brought) = s.open_jobs[at].job.take() else { at += 1; continue };
        let opened = s.open_jobs.remove(at);
        let old = opened.session;
        // The app may already have come forward, but the old press cannot
        // dismiss a new ask or finish that arrived during its file lookup.
        let still_this = s.board.get(&old.key).is_some_and(|now| {
            now.pid == old.pid && now.folder == old.folder && now.since_ms == old.since_ms
                && now.state == old.state && now.ask == old.ask && now.turn_began_ms == old.turn_began_ms
        }) && held(s, &old.key).map(|ask| &ask.event) == opened.held_event.as_ref();
        if still_this {
            finish_open(s, &old.key, &old.folder.to_string_lossy(), brought);
            changed = true;
        }
    }
    changed
}

/// The list's last row: what setting up Claude Code adds, for the person to read. Nothing is written. Where Claude
/// Code's settings stand is read again, off the UI thread, for the panel's buttons.
pub fn setup_pressed(s: &mut State) {
    if s.setup_busy || s.quit_after_setup { return; }
    s.panel = Panel::Setup;
    s.setup_error = None;
    if s.overlay.is_some() {
        request_hook_status(s);
    }
}

/// The buddy cannot hear Claude Code, or not all of it: said in the panel where that is put right.
fn say_deaf(s: &mut State, trouble: String) {
    setup_pressed(s);
    s.setup_error = Some(trouble);
}

/// Reads where Claude Code's settings stand, off the UI thread, tagged with the press count it was asked at.
fn request_hook_status(s: &mut State) {
    let (generation, settings) = (s.hooks_gen, s.paths.settings.clone());
    s.hooks_job.request(settings, move |settings| (generation, read_hook_status(&settings)));
}

/// Takes a finished read of the settings, unless a press of Add or Remove has happened since it was asked for: that
/// press already read the file, and this older answer would undo it. Whether it was taken.
fn hooks_read_done(s: &mut State, generation: u64, status: Status) -> bool {
    let current = generation == s.hooks_gen;
    if current {
        s.hooks = status;
    }
    current
}

/// Writes `text` to `path` for its owner only (mode 0600 where the system has modes), through a temp file and a rename,
/// so a reader never sees half of it.
fn write_owner_only(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(folder) = path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder)?;
    }
    let temp = path.with_extension(format!("tmp-{}", locust_core::invariants::unique_nanos()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options.open(&temp).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    let done = written.and_then(|()| std::fs::rename(&temp, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

/// Gives the header file its earlier text back, or removes it when there was none, and points the listener at the
/// token that text holds. Says so when the listener could not be pointed back.
fn put_header_file_back(restart: Option<&RestartListener>, header_file: &Path, earlier: Option<&str>, repoint_listener: bool) -> Option<String> {
    match earlier {
        Some(text) => {
            let _ = write_owner_only(header_file, text);
        }
        None => {
            let _ = std::fs::remove_file(header_file);
        }
    }
    let token = earlier.and_then(|text| text.trim().strip_prefix("Authorization: Bearer "))?.trim();
    if !repoint_listener {
        return None;
    }
    let restart = restart?;
    restart(token).err().map(|error| format!(" Hooks already set up may not reach the buddy until it is started again: {error}"))
}

/// Restarts a listener with `new_token`. `live` holds the token the listener runs with; if the new one cannot be bound
/// (the old listener is already stopped by then), the old token is listened on again before this says no, so a failed
/// restart never leaves the helper deaf. `stop` and `start` are the real ones in the running helper.
fn restart_with(live: &Mutex<String>, new_token: &str, stop: &dyn Fn(), start: &dyn Fn(&str) -> Result<(), String>) -> Result<(), String> {
    stop();
    let Err(error) = start(new_token) else {
        *live.lock().unwrap() = new_token.to_owned();
        return Ok(());
    };
    let old = live.lock().unwrap().clone();
    match start(&old) {
        Ok(()) => Err(format!("{error} The buddy is still listening with its old login token.")),
        Err(again) => Err(format!("{error} The buddy could not go back to its old listener either ({again}), so it is not listening until it is started again.")),
    }
}

/// Why setting up or removing cannot go ahead with these paths, in plain words. Claude Code's settings must be a full
/// path: with no home folder the path is relative and would be a file in whatever folder the helper runs from.
pub fn setup_blocker(paths: &SetupPaths) -> Option<String> {
    if !paths.settings.is_absolute() {
        return Some("The buddy cannot find Claude Code's settings file: this computer has no home folder set. Nothing was changed.".to_owned());
    }
    None
}

fn add_hooks(restart: Option<&RestartListener>, paths: &SetupPaths, now: &str) -> Result<(), String> {
    if let Some(blocker) = setup_blocker(paths) {
        return Err(blocker);
    }
    hook_setup::header_file_is_usable(&paths.header_file)?;
    let earlier = std::fs::read_to_string(&paths.header_file).ok();
    let token = new_token()?;
    write_owner_only(&paths.header_file, &hook_setup::header_file_text(&token)).map_err(|error| format!("The buddy could not write its header file: {error}. Nothing was changed."))?;
    if let Some(restart) = restart
        && let Err(error) = restart(&token)
    {
        // The restart put the old listener back itself; only the header file has to be as it was.
        let _ = put_header_file_back(Some(restart), &paths.header_file, earlier.as_deref(), false);
        return Err(error);
    }
    if let Err(error) = hook_setup::install(&paths.settings, &paths.header_file, &paths.backups, now) {
        let note = put_header_file_back(restart, &paths.header_file, earlier.as_deref(), true).unwrap_or_default();
        return Err(format!("{error}{note}"));
    }
    Ok(())
}

/// The person pressed **Add these lines**: a fresh token goes in the header file and the listener, then the lines go
/// into Claude Code's settings (the original copied first). On an error the panel stays and says it, the header file
/// is as it was, and nothing in the settings changed.
#[cfg(test)]
pub fn setup_confirmed(s: &mut State, paths: &SetupPaths, now: &str) -> Result<(), String> {
    let result = add_hooks(s.restart_listener.as_ref(), paths, now);
    finish_setup(s, paths, &result);
    result
}

/// The person pressed **Remove them**: exactly the buddy's lines leave the settings, the original copied first, and the
/// header file goes.
fn remove_hooks(paths: &SetupPaths, now: &str) -> Result<(), String> {
    match setup_blocker(paths) {
        Some(blocker) => Err(blocker),
        None => hook_setup::remove(&paths.settings, &paths.backups, now).map(|()| {
            let _ = std::fs::remove_file(&paths.header_file);
        }),
    }
}

#[cfg(test)]
pub fn removal_confirmed(s: &mut State, paths: &SetupPaths, now: &str) -> Result<(), String> {
    let result = remove_hooks(paths, now);
    finish_setup(s, paths, &result);
    result
}

#[cfg(test)]
fn finish_setup(s: &mut State, paths: &SetupPaths, result: &Result<(), String>) {
    match result {
        Ok(()) => {
            s.setup_error = None;
            s.panel = Panel::List;
            s.hooks_gen += 1;
            s.hooks = read_hook_status(&paths.settings);
        }
        Err(error) => s.setup_error = Some(error.clone()),
    }
}

fn stamp() -> String {
    chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string()
}

/// The settings, header and listener are one transaction. Keep the restart
/// callback with the worker until the status of that transaction is known.
fn request_setup(s: &mut State, add: bool) {
    if s.setup_busy || s.quit_after_setup { return; }
    s.setup_busy = true;
    s.hooks_gen += 1;
    s.hooks_job.cancel();
    let paths = s.paths.clone();
    let restart = s.restart_listener.take();
    let gate = s.setup_gate.clone();
    #[cfg(test)]
    let hold = s.setup_hold.take();
    s.setup_job.request((), move |()| {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let closed = gate.lock().unwrap_or_else(|poison|poison.into_inner());
            if *closed { return Err("Locust Buddy is closing. Nothing was changed.".into()); }
            // Holding the guard through the transaction also keeps the OS
            // quit hook from returning while a write or rollback is begun.
            #[cfg(test)]
            if let Some(hold) = hold { hold(); }
            if add { add_hooks(restart.as_ref(), &paths, &stamp())?; }
            else { remove_hooks(&paths, &stamp())?; }
            let status = read_hook_status(&paths.settings);
            drop(closed);
            Ok(status)
        })).unwrap_or_else(|_| Err("Locust Buddy could not confirm the settings change. Check the settings before trying again.".into()));
        SetupAnswer { restart, result }
    });
}

fn poll_setup(s: &mut State) -> bool {
    let Some(answer) = s.setup_job.take() else { return false };
    s.setup_busy = false;
    s.restart_listener = answer.restart;
    match answer.result {
        Ok(status) => {
            s.hooks = status;
            s.setup_error = None;
            s.panel = Panel::List;
        }
        Err(error) => s.setup_error = Some(error),
    }
    true
}

/// **Add these lines**, in the running helper.
pub fn add_pressed(s: &mut State) { request_setup(s, true); }

/// **Remove them**, in the running helper.
pub fn remove_pressed(s: &mut State) { request_setup(s, false); }

/// Back from setup, but not halfway through its accepted write.
pub fn back_pressed(s: &mut State) {
    if !s.setup_busy { s.panel = Panel::List; }
}

/// Quit can wait for an accepted Add/Remove without blocking the overlay
/// or tearing down its listener midway through a rollback.
pub(crate) fn quit_ready(s: &mut State) -> bool {
    if s.setup_busy { s.quit_after_setup = true; false } else { true }
}

/// Whether the overlay shows anything: the pet, or in the dot look only a bubble or a panel.
pub fn overlay_shown(s: &State) -> bool {
    s.settings.look == Look::Pet || s.bubble.is_some() || s.panel != Panel::None
}

/// The overlay's size for what it shows: the pet in its corner, the bubble beside it, a panel above (or below, at a
/// top corner). Generous rather than tight: the view leaves what it does not use transparent.
pub fn overlay_size(s: &State) -> (f32, f32) {
    let pet = s.settings.look == Look::Pet;
    let bubble = s.bubble.is_some();
    let desk = s.desk_now().map(|desk| desk.room());
    let beside = desk.map_or(0.0, |(w, _)| w).max(if bubble { PILL_W } else { 0.0 });
    let line_w = if pet { PET + 2.0 * PET_SIDE_ROOM } else { 0.0 } + if beside > 0.0 { beside + if pet { GAP } else { 0.0 } } else { 0.0 };
    let bubble_h = match s.bubble.as_ref().and_then(|shown| held(s, &shown.key)).map(|held| &held.buttons) {
        Some(Buttons::Approve) => APPROVE_CARD_H,
        Some(Buttons::Choose { options, .. }) => choose_card_h(options.len()),
        None => BUBBLE_H,
    };
    let room = if pet { PET_HEADROOM } else { 0.0 };
    let bottom = matches!(s.settings.corner, Corner::BottomRight | Corner::BottomLeft);
    let line_h = match desk {
        // The bubble goes over the desk; at a top corner under it, so the pet stays where it is.
        Some((_, h)) if bubble && bottom => (h + GAP + bubble_h).max(PET + room),
        Some(_) if bubble => PET + room + GAP + bubble_h,
        _ => if bubble { bubble_h + room } else { 0.0 }.max(if pet { PET + room } else { 0.0 }),
    };
    let panel_h = match s.panel {
        Panel::None => 0.0,
        // Every session, the empty-list line when there are none, and the setup row.
        Panel::List => (PANEL_PAD * 2.0 + (s.board.rows().len().max(1) + 1) as f32 * ROW_H).min(LIST_MAX_H),
        Panel::Setup => SETUP_H,
    };
    let panel_w = if panel_h > 0.0 { BUBBLE_W } else { 0.0 };
    let between = if line_h > 0.0 && panel_h > 0.0 { GAP } else { 0.0 };
    (line_w.max(panel_w).max(1.0), (line_h + between + panel_h).max(1.0))
}

/// When the helper next has anything to do, or `None` when nothing is live and the pet has settled: at rest it runs no
/// timer at all.
pub fn next_wake_ms(s: &State, now_ms: u64) -> Option<u64> {
    let sweep = s.board.live().then(|| s.sweep_due_ms.unwrap_or(now_ms + SWEEP_EVERY_MS));
    let tweens = if let PetSheet::Ready { tweens, .. } = &s.sheet { *tweens } else { 1 };
    let pet = s.drawn_cell().filter(|_| s.settings.look == Look::Pet).and_then(|_| {
        let top = s.mood(now_ms);
        let elapsed = now_ms.saturating_sub(s.pet_since.1);
        pet_next_change_on(pet_state_for(face_for(top)), elapsed as f64, tweens, s.still()).map(|ms| now_ms + (ms.ceil() as u64).max(1))
    });
    // A ghost that jumps (waiting) moves all the time, so it asks for its next step; so does one the view floats (the
    // bubble or a panel showing), as an idle ghost's stage would otherwise wake only for its moments. Floating alone,
    // Core Animation moves it and it asks for nothing (`buddy_float`). Drawn still, nothing.
    let in_view = s.ghost_floats() && s.float_layer.is_none();
    let moving = s.ghost_activity_at(now_ms).is_some_and(|a| a == FaceActivity::Waiting || in_view) && !s.ghost_still_at(now_ms);
    let ghost = moving.then_some(now_ms + GHOST_STEP_MS);
    let done = s.done_ends_at(now_ms).map(|at| at.max(now_ms + 1));
    let play = s.play.next_wake(now_ms, !s.still(), GHOST_STEP_MS).filter(|_| s.settings.look == Look::Pet);
    // A petted sheet pet steps through its wave.
    let waving = (s.drawn_cell().is_some() && !s.still() && s.play.petted(now_ms).is_some()).then_some(now_ms + GHOST_STEP_MS);
    // A pixel buddy says itself how long it holds still.
    let buddy = s.buddy_stance(now_ms).and_then(|stance| stance.holds_ms).map(|ms| now_ms + ms.max(GHOST_STEP_MS));
    // Any pet swings while it is carried and gives as it lands.
    let hand = s.in_hand(now_ms).filter(|_| !s.still()).map(|_| now_ms + GHOST_STEP_MS);
    // With no desk, only a finish that gives way to another session's work changes anything by itself.
    let working = || s.board.rows().iter().any(|session| session.state == BuddyState::Working);
    let desk = buddy_desk::next_change(s, now_ms).or_else(|| s.board.next_change(now_ms, DONE_SHOW_MS).filter(|_| working()));
    [sweep, pet, ghost, done, play, waving, buddy, hand, desk].into_iter().flatten().min()
}

/// Where the overlay sits for a corner: the screen's top or bottom edge, at its start or end.
pub fn placement(corner: Corner) -> OverlayPlacement {
    let (edge, align) = match corner {
        Corner::BottomRight => (ScreenEdge::Bottom, rune::Align::End),
        Corner::BottomLeft => (ScreenEdge::Bottom, rune::Align::Start),
        Corner::TopRight => (ScreenEdge::Top, rune::Align::End),
        Corner::TopLeft => (ScreenEdge::Top, rune::Align::Start),
    };
    OverlayPlacement::Edge { edge, margin: EDGE_MARGIN, align, inset: EDGE_MARGIN }
}

/// Where the overlay of `size` sits now: at the pet's spot while that is on a screen, else in its corner of the main
/// screen (the spot's screen unplugged; the spot is kept for when it is back).
pub fn placement_for(s: &State, size: (f32, f32)) -> OverlayPlacement {
    let on_screen = s.settings.spot.and_then(|at| spot::screen_of(at, &(s.screens)()).map(|area| (at, area)));
    match on_screen {
        Some((at, area)) => {
            let [x, y, width, height] = spot::frame_at(at, area, s.settings.corner, size, PET_BOX);
            OverlayPlacement::Rect { x, y, width, height }
        }
        None => placement(s.settings.corner),
    }
}

// ---- scenes: the helper drawn headless, for snapshots ----

fn scene_event(s: &mut State, event: &str, extra: Value, at_ms: u64) {
    let mut body = json!({
        "session_id": "scene-1",
        "cwd": "/Users/you/now-coding",
        "hook_event_name": event,
    });
    if let (Some(body), Value::Object(extra)) = (body.as_object_mut(), extra) {
        body.extend(extra);
    }
    on_event(s, body, None, &Moment { now_ms: at_ms, minute_of_day: 12 * 60, front_app: None, owner_app: None });
}

fn idle_scene(_: &mut State) {}

/// Petted a moment ago, its hearts halfway up.
fn petted_scene(s: &mut State) {
    s.play.click(1_000);
    s.play.click(1_100);
    s.now_ms = 1_650;
}

/// Carried briskly to the right.
fn carried_scene(s: &mut State) {
    s.screens = || vec![[0.0, 0.0, 4_000.0, 4_000.0]];
    pet_drag_began(s, (0.0, 0.0), (500.0, 500.0));
    for step in 1..=12 {
        pet_drag_moved(s, (500.0 + 14.0 * step as f32, 500.0));
        s.swing.step(16);
    }
}

fn asking_scene(s: &mut State) {
    scene_event(s, "UserPromptSubmit", json!({}), 1_000);
    scene_event(s, "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "npm test -- --watch=false" } }), 5_000);
}

/// A scene's held hook: the reply end is kept for the life of the process, so the card stays held.
fn scene_held(s: &mut State, event: &str, extra: Value, at_ms: u64) {
    let mut body = json!({ "session_id": "scene-1", "cwd": "/Users/you/now-coding", "hook_event_name": event, "transcript_path": "" });
    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        body.extend(extra.clone());
    }
    let (answer, rx) = Answer::channel();
    std::mem::forget(rx);
    on_event_held(s, body, None, &Moment { now_ms: at_ms, minute_of_day: 12 * 60, front_app: None, owner_app: None }, Some(answer));
}

fn allow_scene(s: &mut State) {
    scene_event(s, "UserPromptSubmit", json!({}), 1_000);
    scene_held(s, "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "cargo test --release -p locust-core -- buddy" } }), 5_000);
}

fn question_scene(s: &mut State) {
    scene_event(s, "UserPromptSubmit", json!({}), 1_000);
    scene_held(s, "PreToolUse", json!({ "tool_name": "AskUserQuestion", "tool_input": { "questions": [{ "question": "Which test runner should the new suite use?", "header": "Runner", "multiSelect": false,
        "options": [{ "label": "cargo nextest", "description": "" }, { "label": "cargo test", "description": "" }, { "label": "Both, nextest in CI", "description": "" }] }] } }), 5_000);
}

fn finished_scene(s: &mut State) {
    scene_event(s, "UserPromptSubmit", json!({}), 1_000);
    scene_event(s, "Stop", json!({ "last_assistant_message": "All 42 tests pass, and the fix is in src/board.rs." }), 1_000 + 4 * 60_000);
}

fn list_scene(s: &mut State) {
    asking_scene(s);
    let other = json!({ "session_id": "scene-2", "cwd": "/Users/you/locust", "hook_event_name": "UserPromptSubmit" });
    on_event(s, other, None, &Moment { now_ms: 2_000, minute_of_day: 12 * 60, front_app: None, owner_app: None });
    bubble_pressed(s);
    s.panel = Panel::List;
}

/// A turn running a command, with `helpers` sent off; the last of `asking` of them wait for a yes.
fn desk_scene(s: &mut State, tool: &str, helpers: usize, asking: usize) {
    scene_event(s, "UserPromptSubmit", json!({}), 1_000);
    for n in 0..helpers {
        scene_event(s, "SubagentStart", json!({ "agent_id": format!("h{n}"), "agent_type": "general-purpose" }), 2_000);
    }
    for n in helpers - asking..helpers {
        scene_event(s, "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "npm test" }, "agent_id": format!("h{n}") }), 3_000);
    }
    scene_event(s, "PreToolUse", json!({ "tool_name": tool, "tool_use_id": "t", "tool_input": {} }), 3_100);
    let now = 7_060;
    (s.now_ms, s.desk_since) = (now, Some(1_000));
    s.pet_since = (s.mood(now), 1_000);
}

fn wear(s: &mut State, id: &str, ascii: bool) {
    s.settings.pet = (id != crate::buddy_ascii::FURRY).then(|| (crate::buddy_pixel::SOURCE.to_owned(), id.to_owned()));
    s.settings.ascii = ascii;
    pet_changed(s, None);
}

fn desk_command_scene(s: &mut State) {
    desk_scene(s, "Bash", 0, 0);
}

fn desk_team_scene(s: &mut State) {
    desk_scene(s, "Agent", 3, 0);
}

fn desk_asks_scene(s: &mut State) {
    desk_scene(s, "Edit", 2, 1);
}

fn desk_crowd_scene(s: &mut State) {
    desk_scene(s, "Agent", 8, 0);
}

fn desk_pixel_scene(s: &mut State) {
    wear(s, "cat", false);
    desk_scene(s, "Edit", 4, 0);
}

fn desk_pixel_asks_scene(s: &mut State) {
    wear(s, "robot", false);
    desk_scene(s, "Edit", 3, 1);
}

fn desk_ascii_scene(s: &mut State) {
    wear(s, crate::buddy_ascii::FURRY, true);
    desk_scene(s, "Bash", 3, 0);
}

fn desk_finished_scene(s: &mut State) {
    finished_scene(s);
    let now = 1_000 + 4 * 60_000 + 1_500;
    (s.now_ms, s.desk_since, s.pet_since) = (now, Some(1_000), (BuddyState::Ready, now - 1_500));
}

fn setup_scene(s: &mut State) {
    s.paths = SetupPaths {
        settings: PathBuf::from("/Users/you/.claude/settings.json"),
        header_file: PathBuf::from("/Users/you/Library/Application Support/Locust/native").join(HEADER_FILE),
        backups: PathBuf::from("/Users/you/Library/Application Support/Locust/native").join(BACKUPS_DIR),
    };
    s.panel = Panel::Setup;
}

pub fn scenes() -> AppSpec<State> {
    AppSpec {
        scenes: &[
            ("buddy-idle", idle_scene),
            ("buddy-petted", petted_scene),
            ("buddy-carried", carried_scene),
            ("buddy-asking", asking_scene),
            ("buddy-allow", allow_scene),
            ("buddy-question", question_scene),
            ("buddy-finished", finished_scene),
            ("buddy-list", list_scene),
            ("buddy-setup", setup_scene),
            ("buddy-desk", desk_command_scene),
            ("buddy-desk-team", desk_team_scene),
            ("buddy-desk-asks", desk_asks_scene),
            ("buddy-desk-crowd", desk_crowd_scene),
            ("buddy-desk-pixel", desk_pixel_scene),
            ("buddy-desk-pixel-asks", desk_pixel_asks_scene),
            ("buddy-desk-ascii", desk_ascii_scene),
            ("buddy-desk-finished", desk_finished_scene),
        ],
        fonts: crate::look::BASE_FONTS,
        families: crate::look::FAMILIES,
        ..AppSpec::new("Locust Buddy", SCENE_SIZE, State::default, crate::buddy_view::view)
    }
}

// ---- the running helper: overlay, listener and background jobs ----

fn epoch_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The token in the hooks' header file (`Authorization: Bearer <token>`), when it is one the listener can match: 64
/// lowercase hex characters, as `new_token` makes. Anything else counts as no token, the same as a missing file.
pub fn token_in_header_file(header_file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(header_file).ok()?;
    let token = text.trim().strip_prefix("Authorization: Bearer ")?.trim();
    (token.len() == 64 && token.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then(|| token.to_owned())
}

/// The listener's token: the header file's, so hooks already set up reach this buddy; else a new one, kept in memory.
fn listener_token(header_file: &Path) -> Result<String, String> {
    token_in_header_file(header_file).map_or_else(new_token, Ok)
}

/// Where Claude Code's settings say the buddy's hooks are.
fn read_hook_status(path: &Path) -> Status {
    settings_in(path).map_or(Status::Absent, |settings| hook_setup::status(&settings))
}

fn settings_in(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn source_name(source: PetSource) -> &'static str {
    match source {
        PetSource::Gallery => "gallery",
        PetSource::Codex => "codex",
        PetSource::Bundled => "bundled",
    }
}

/// Every pet the library has, as the avatar item offers them.
pub(crate) fn installed_pets(library: &locust_core::pet_library::PetLibrary) -> Vec<PetChoice> {
    library.list().into_iter().map(|pet| PetChoice { source: source_name(pet.source).to_owned(), id: pet.id, name: pet.display_name }).collect()
}

/// What the menu offers beside the furry ghost: the pixel buddies, then every pet installed on this computer.
pub(crate) fn pet_choices(library: Option<&locust_core::pet_library::PetLibrary>) -> Vec<PetChoice> {
    let mut pets = crate::buddy_pixel::choices();
    pets.extend(library.map(installed_pets).unwrap_or_default());
    pets
}

/// The chosen pet changed: the ghost stands in until the new sheet is read, and the ghost itself drops any read
/// still on its way.
pub(crate) fn pet_changed(s: &mut State, library: Option<locust_core::pet_library::PetLibrary>) {
    s.sheet = PetSheet::None;
    s.sheet_job.cancel();
    s.float_offset.set([0.0, 0.0]);
    // In characters: the furry ghost and the pixel buddies have a drawing.
    let drawing = match &s.settings.pet {
        None => Some(crate::buddy_ascii::FURRY),
        Some((source, id)) => (source == crate::buddy_pixel::SOURCE).then_some(id.as_str()),
    };
    if let Some(name) = drawing.filter(|name| s.settings.ascii && locust_core::buddy::ascii::lines(name, moves::Pose::Stand).is_some()) {
        s.sheet = PetSheet::Ascii(name.to_owned());
        return;
    }
    // A pixel buddy is in the app and small, so it is there at once.
    if let Some((_, id)) = s.settings.pet.as_ref().filter(|(source, _)| source == crate::buddy_pixel::SOURCE) {
        s.minis = crate::buddy_pixel::Minis::of(id);
        s.sheet = crate::buddy_pixel::poses(id).map_or(PetSheet::None, PetSheet::Buddy);
        return;
    }
    let chosen = s.settings.pet.as_ref().and_then(|(source, id)| Some((pet_source(source)?, id.clone())));
    if let (Some((source, id)), Some(library)) = (chosen, library) {
        s.sheet_job.request((), move |()| read_sheet(&library, source, &id));
    }
}

fn pet_source(name: &str) -> Option<PetSource> {
    match name {
        "gallery" => Some(PetSource::Gallery),
        "codex" => Some(PetSource::Codex),
        "bundled" => Some(PetSource::Bundled),
        _ => None,
    }
}

/// The chosen pet's sheet, read and cut into cells (off the UI thread).
fn read_sheet(library: &locust_core::pet_library::PetLibrary, source: PetSource, id: &str) -> Option<Cells> {
    let (bytes, rows) = library.sheet(source, id).ok()?;
    let (width, height, rgba) = crate::pet_picks::decode_webp(&bytes)?;
    Some((crate::pet_faces::cut_sheet(width, height, &rgba, rows), rows, crate::pet_faces::sheet_tweens(width, height, rows)))
}

fn modified_ms(path: &Path) -> Option<u64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    modified.duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as u64)
}

/// Reads the Claude app's chat titles for the board's sessions, off the UI thread.
fn request_titles(s: &mut State) {
    if s.overlay.is_none() || s.titles_job.is_pending() {
        return;
    }
    let ids: Vec<String> = s.board.rows().iter().map(|session| session.key.id.clone()).collect();
    s.titles_job.request(ids, |ids| buddy_open::chat_titles(&ids));
}

/// What the list and the menu call a session: the Claude app's chat title when it has one, else its folder's name.
pub fn session_name(s: &State, session: &locust_core::buddy::Session) -> String {
    s.chat_titles.get(&session.key.id).cloned().unwrap_or_else(|| locust_core::buddy::folder_name(session))
}

/// Asks, off the UI thread, what the sweep needs to know. Only the running helper sweeps.
fn request_sweep(s: &mut State) {
    if s.overlay.is_none() || s.sweep_job.is_pending() {
        return;
    }
    let rows = s.board.rows();
    let pids: Vec<_> = rows.iter().filter_map(|session| session.pid.map(|pid|(session.key.clone(),pid,session.process_visit))).collect();
    let transcripts: Vec<PathBuf> = rows.iter().filter(|session| session.state == BuddyState::NeedsYou).filter_map(|session| session.transcript.clone()).collect();
    s.sweep_job.request((pids, transcripts), |(pids, transcripts)| Facts {
        alive: pids.into_iter().map(|key| {let status=locust_core::process_identity::observe(key.1 as u32);(key,status)}).collect(),
        modified: transcripts
            .into_iter()
            .map(|path| {
                let at = modified_ms(&path);
                (path, at)
            })
            .collect(),
    });
}

fn apply_sweep(s: &mut State, now_ms: u64, facts: &Facts) -> bool {
    // A session that arrived after the facts were gathered is left alone this time.
    let changed = locust_core::buddy::sweep_observed(&mut s.board, now_ms, &|row| row.pid.and_then(|pid|facts.alive.get(&(row.key.clone(),pid,row.process_visit)).copied()), &|path| facts.modified.get(path).copied().flatten());
    if changed {
        keep_bubble_current(s);
        let_go_of_finished_asks(s);
    }
    changed
}

/// Shows, hides and resizes the overlay to what the state shows; nothing when that has not changed.
fn apply_window(s: &mut State) {
    sync_float_layer(s);
    let Some(overlay) = &s.overlay else { return };
    let want = overlay_shown(s).then(|| overlay_size(s));
    let place = want.map(|size| placement_for(s, size));
    if want == s.applied && (place.is_none() || place == s.placed) {
        return;
    }
    if let Some(place) = place.filter(|place| Some(*place) != s.placed) {
        overlay.set_placement(Some(place));
        s.placed = Some(place);
    }
    match want {
        Some(size) => {
            overlay.resize(size);
            if s.applied.is_none() {
                overlay.show();
            }
        }
        None => overlay.hide(),
    }
    s.applied = want;
}

/// Whether the ghost floats on its layer (Core Animation) or in the view: on the layer while it floats alone, since the
/// whole layer moves, so with the bubble or a panel showing the view floats the ghost instead.
fn sync_float_layer(s: &mut State) {
    let window = s.overlay.as_ref().and_then(|overlay| overlay.window_number());
    let alone = s.bubble.is_none() && s.panel == Panel::None && s.desk_drawn.is_none();
    let want = window.filter(|_| alone && s.ghost_floats());
    if want == s.float_layer {
        return;
    }
    if let Some(old) = s.float_layer.take() {
        crate::buddy_float::set_on_layer(old, false);
    }
    if let Some(window) = want {
        if crate::buddy_float::set_on_layer(window, true) {
            s.float_layer = Some(window);
        }
    }
}

/// Shows the dot and its menu as the state now has them, and only what changed.
fn refresh_dot(s: &mut State) {
    let Some(dot) = s.dot.as_mut() else { return };
    let shown = (dot_colour(s.board.top()), dot_tooltip(&s.board));
    if s.dot_shown.as_ref() != Some(&shown) {
        dot.show(shown.0, &shown.1);
        s.dot_shown = Some(shown);
    }
    let menu = dot_menu_named(&s.board, &s.settings, s.login.as_ref().map(LoginSwitch::on), &s.hooks, &s.chat_titles, &s.pets);
    if s.dot_menu_shown.as_ref() != Some(&menu) {
        dot.set_menu(&menu);
        s.dot_menu_shown = Some(menu);
    }
}

/// The overlay the dot's menu acts on, for picks that arrive from the system's menu.
static PICKS: OnceLock<OverlayHandle<State>> = OnceLock::new();

/// The hook listeners, kept where a quit can stop them before the process exits: the private line, and the port of hooks
/// an older buddy set up.
static LISTENING: Mutex<Vec<locust_core::buddy::Listening>> = Mutex::new(Vec::new());

// This is the separate accessory process (main.rs selects --buddy before
// starting the Locust window). An OS-initiated quit runs its host quit hook
// even when the overlay will no longer be polled.
static SETUP_QUIT: OnceLock<Arc<Mutex<bool>>> = OnceLock::new();
fn close_setup_gate(gate: &Mutex<bool>) {
    *gate.lock().unwrap_or_else(|poison|poison.into_inner()) = true;
}
fn close_setup_on_quit(_: &mut (), _: &mut Tx) {
    if let Some(gate) = SETUP_QUIT.get() { close_setup_gate(gate); }
}

/// Stops the listeners that are still up.
fn stop_listening() {
    for listening in LISTENING.lock().map(|mut held| std::mem::take(&mut *held)).unwrap_or_default() {
        listening.stop();
    }
}

/// A pick from the dot's menu, on the UI thread.
fn dot_pick(s: &mut State, id: &str) {
    // A session's row brings its own app forward; the menu's logic alone only marks it seen.
    if id.starts_with(ROW) {
        if let Some(key) = session_of(s, id) {
            open_session(s, &key);
        }
        keep_bubble_current(s);
        apply_window(s);
        refresh_dot(s);
        return;
    }
    let store = locust_core::native::store();
    match dot_picked(s, id, store.as_ref()) {
        DotEffect::Quit => {
            stop_listening();
            std::process::exit(0)
        }
        // `apply_window` below places it, at the new corner.
        DotEffect::Moved(_) => {}
        DotEffect::Nothing => {}
    }
    keep_bubble_current(s);
    apply_window(s);
    refresh_dot(s);
}

/// Says `line` aloud off the UI thread, and waits for it so no finished process is left behind.
fn say(line: String) {
    std::thread::spawn(move || {
        if let Some(mut command) = speak::speak_command(std::env::consts::OS, &line)
            && let Ok(mut child) = command.spawn()
        {
            let _ = child.wait();
        }
    });
}

/// Plays one of the person's recorded lines off the UI thread, and waits for it so no finished process is left behind.
fn play(clip: PathBuf, gain: f32) {
    std::thread::spawn(move || {
        if let Some(mut command) = speak::play_command(std::env::consts::OS, &clip, gain)
            && let Ok(mut child) = command.spawn()
        {
            let _ = child.wait();
        }
    });
}

fn setup(s: &mut State, waker: Waker) {
    s.sweep_job.set_waker(waker.clone());
    s.titles_job.set_waker(waker.clone());
    s.sheet_job.set_waker(waker.clone());
    s.hooks_job.set_waker(waker.clone());
    s.setup_job.set_waker(waker.clone());
    s.images = Some(Arc::new(ImageCache::new(waker)));
    request_hook_status(s);
    match crate::buddy_dot::mac_dot(|id| {
        if let Some(overlay) = PICKS.get() {
            let id = id.to_owned();
            overlay.update(move |s, _| dot_pick(s, &id));
        }
    }) {
        Ok(dot) => s.dot = Some(dot),
        Err(error) => eprintln!("Locust Buddy has no menu bar dot: {error}"),
    }
    refresh_dot(s);
    // The pixel buddies are in the app, so they are offered even with no store to read the installed pets from.
    let library = locust_core::native::store().as_ref().map(crate::pet_picks::library_for);
    s.pets = pet_choices(library.as_ref());
    pet_changed(s, library);
}

fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    poll_at(s, epoch_ms(), clock, tx)
}

/// [`poll`] at `now`, in milliseconds since 1970.
fn poll_at(s: &mut State, now: u64, clock: f64, tx: &mut Tx) -> bool {
    let mut changed = poll_open(s) | poll_setup(s);
    if s.quit_after_setup && !s.setup_busy { stop_listening(); std::process::exit(0); }
    if let Some(cut) = s.sheet_job.take() {
        if let (Some((cells, rows, tweens)), Some(images)) = (cut, s.images.as_ref()) {
            let cells = cells.into_iter().map(|(at, width, height, rgba)| (at, images.rgba(width, height, rgba))).collect();
            s.sheet = PetSheet::Ready { cells, rows, tweens };
        }
        changed = true;
    }
    if let Some((generation, status)) = s.hooks_job.take() {
        changed |= hooks_read_done(s, generation, status);
    }
    if let Some(titles) = s.titles_job.take() {
        changed |= titles != s.chat_titles;
        s.chat_titles = titles;
    }
    if let Some(facts) = s.sweep_job.take() {
        changed |= apply_sweep(s, now, &facts);
    }
    if s.board.live() {
        let due = *s.sweep_due_ms.get_or_insert(now + SWEEP_EVERY_MS);
        if now >= due {
            request_sweep(s);
            s.sweep_due_ms = Some(now + SWEEP_EVERY_MS);
        }
    } else {
        s.sweep_due_ms = None;
    }
    let before = (s.drawn_cell(), s.ghost_activity());
    let (stance, zs, tilt) = (s.buddy_stance(s.now_ms), s.buddy_zs(s.now_ms), s.hand_tilt(s.now_ms));
    changed |= step_play(s, now);
    if s.drag.is_some() {
        s.swing.step(now.saturating_sub(s.swung_ms));
    }
    s.swung_ms = now;
    s.now_ms = now;
    let top = s.mood(now);
    if s.pet_since.0 != top {
        s.pet_since = (top, now);
    }
    changed |= step_desk(s, now);
    changed |= (s.drawn_cell(), s.ghost_activity()) != before;
    changed |= match (&stance, &s.buddy_stance(now)) {
        (Some(before), Some(after)) => !before.looks_like(after),
        (before, after) => before.is_some() != after.is_some(),
    } || zs != s.buddy_zs(now) || tilt != s.hand_tilt(now);
    // The ghost's rig steps on the window's clock. The overlay never takes key focus, so it counts as focused; the
    // stage asks for frames only while the ghost moves or settles, and none once it rests.
    if s.ghost_activity().is_some() {
        changed |= step_ghost(s, clock, tx);
    }
    apply_window(s);
    refresh_dot(s);
    if let Some(at) = next_wake_ms(s, now) {
        tx.wake_after(Duration::from_millis(at.saturating_sub(now)));
    }
    changed
}

/// Steps the ghost's rig on the window's clock, awake to have its moments, its hops a gentle bob unless it needs you.
/// True when it drew anything.
/// How high the float holds the ghost at `clock` seconds, in points: `lcBotFloat`'s curve (`FLOAT_CURVE`), up
/// `FLOAT_RISE` of the ghost and back over `FLOAT_PERIOD_S`.
pub(crate) fn float_lift(clock: f64) -> f32 {
    let curve = crate::buddy_view::FLOAT_CURVE;
    let phase = (clock / FLOAT_PERIOD_S).rem_euclid(1.0) as f32;
    let at = curve.windows(2).find(|w| phase <= w[1][0]).unwrap_or(&curve[curve.len() - 2..]);
    let ([t0, v0], [t1, v1]) = (at[0], at[1]);
    let k = if t1 > t0 { ((phase - t0) / (t1 - t0)).clamp(0.0, 1.0) } else { 0.0 };
    (v0 + (v1 - v0) * k) * FLOAT_RISE * PET
}

pub(crate) fn step_ghost(s: &mut State, clock: f64, tx: &mut rune::Tx) -> bool {
    s.bot_stage.set_awake(s.ghost_awake_until());
    // 30 steps a second, Electron's drawing beat (`FLOAT_FPS`).
    s.bot_stage.step_at(crate::buddy_view::FLOAT_FPS as f64);
    // Only a ghost that needs you jumps; in every other mood its hops are a gentle bob.
    // A pat's bounce or flip leaves the ground too.
    let act = s.play.act(s.now_ms);
    let leaps = act.is_some_and(|act| act.leaps);
    s.bot_stage.set_grounded(GHOST_SLOT, !leaps && s.ghost_activity() != Some(FaceActivity::Waiting));
    // Carried, he looks on wide-eyed; put down, his body gives.
    let hand = s.in_hand(s.now_ms).filter(|_| !s.ghost_still());
    let face = if matches!(hand, Some((Doing::Carried { .. }, _))) { Some(carried_face()) } else { s.play.face(s.now_ms) };
    s.bot_stage.wear(GHOST_SLOT, face.filter(|_| !s.still()), act == Some(TRICK));
    s.bot_stage.set_pressed(GHOST_SLOT, match hand {
        Some((Doing::Landed, t)) => moves::stance(Doing::Landed, t, false).tall,
        _ => 1.0,
    });
    // The slow float: Core Animation's while the ghost is alone (`buddy_float`); else set on the rig's own step, so the
    // two land on the same frame (as a loop of its own at the same rate they took turns, a big step then a small one),
    // as a live offset that alone only redraws. Both on Core Animation's clock, so the hand-over never jumps.
    sync_float_layer(s);
    let in_view = s.ghost_floats() && s.float_layer.is_none();
    let lift = if in_view { float_lift(crate::buddy_float::media_now().unwrap_or(clock)) } else { 0.0 };
    s.float_offset.set([0.0, -lift]);
    s.bot_stage.poll(clock, s.ghost_still(), true, tx)
}

/// Listens for the hooks on the private line, and on the port of hooks an older buddy set up while Claude Code's settings
/// still hold those. Each post is queued on the overlay, in the order it arrived, and applied on the UI thread one at a
/// time; which app is in front and which owns the session are looked up there, as the event is handled. Gives what the
/// person has to know when that older port is another program's.
fn listen(paths: &SetupPaths, token: &str, feed: &OverlayHandle<State>) -> Result<Option<String>, StartError> {
    let heard = || {
        let feed = feed.clone();
        move |body: Value, pid: Option<i32>, answer: Option<Answer>| {
            let at = Moment::at(epoch_ms());
            feed.update(move |s, _| {
                let effects = on_event_held(s, body, pid, &at, answer);
                if let Some(clip) = effects.clip {
                    play(clip, s.settings.volume.gain());
                } else if let Some(line) = effects.speak {
                    say(line);
                }
                apply_window(s);
                refresh_dot(s);
            });
        }
    };
    let mut up = vec![start_private(&socket_beside(&paths.header_file), token, heard())?];
    let mut trouble = None;
    if let Some(port) = settings_in(&paths.settings).as_ref().and_then(hook_setup::old_port) {
        match start_holding(port, token, heard()) {
            Ok(listening) => up.push(listening),
            Err(_) => trouble = Some(OLD_PORT_TAKEN.to_owned()),
        }
    }
    LISTENING.lock().unwrap_or_else(|poison| poison.into_inner()).extend(up);
    Ok(trouble)
}

/// Said when hooks an older buddy set up post to a port that another program has.
const OLD_PORT_TAKEN: &str = "Another program is listening where Claude Code's older lines send their messages, so it gets them instead of the buddy. Reconnect to end that.";

/// Runs the helper until it is quit. Exits quietly when another buddy already listens.
pub fn run() {
    if rune::is_headless() {
        rune::run(scenes());
        return;
    }
    let store = locust_core::native::store();
    let settings = store.as_ref().map(settings::load).unwrap_or_default();
    let paths = SetupPaths::production(store.as_ref().map(|store| store.root()));
    let token = match listener_token(&paths.header_file) {
        Ok(token) => token,
        Err(message) => {
            eprintln!("{message}");
            return;
        }
    };

    let host = AppSpec { fonts: crate::look::BASE_FONTS, families: crate::look::FAMILIES, ..AppSpec::new("Locust Buddy", (1.0, 1.0), || (), |_, _| rune::el()) };
    let mut app = App::new(host).args(Vec::new()).windowless().on_quit(close_setup_on_quit);
    let voice = store.as_ref().map(|store| store.root().join(locust_core::buddy::VOICE_DIR));
    let state = State { paths: paths.clone(), voice, ..State::new(settings) };
    let setup_gate = state.setup_gate.clone();
    let _ = SETUP_QUIT.set(setup_gate.clone());
    // Opens where it was dropped last time, not in a corner first.
    let at = placement_for(&state, overlay_size(&state));
    let options = OverlayOptions { placement: Some(at), input: OverlayInput::Regions, keys: KeyPolicy::None, ..OverlayOptions::default() };
    let spec = OverlaySpec::new("Locust Buddy", (PET, PET), crate::buddy_view::view).options(options).setup(setup).poll(poll);
    let overlay = app.overlay(spec, state);

    let trouble = match listen(&paths, &token, &overlay) {
        Ok(trouble) => trouble,
        Err(StartError::InUse) => std::process::exit(0),
        Err(StartError::Other(error)) => Some(format!("The buddy cannot hear Claude Code: {error}.")),
    };
    // Setting up Claude Code gives the listener a new token; it is restarted through this.
    let restarting = overlay.clone();
    let live = Mutex::new(token);
    let restart = move |token: &str| -> Result<(), String> {
        let start = |token: &str| match listen(&paths, token, &restarting) {
            // A port another program has is no trouble here: the lines that post to it are about to be replaced.
            Ok(_) => Ok(()),
            Err(StartError::InUse) => Err("Another buddy is already listening.".to_owned()),
            Err(StartError::Other(error)) => Err(format!("The buddy could not listen: {error}.")),
        };
        restart_with(&live, token, &stop_listening, &start)
    };
    let _ = PICKS.set(overlay.clone());
    let own = overlay.clone();
    overlay.update(move |s, tx| {
        // One poll at start: the ghost's stage and the sweep ask for their own wakes only from a poll, so an idle
        // ghost with no hook yet would otherwise never take its first step.
        tx.wake_after(Duration::ZERO);
        s.overlay = Some(own);
        s.restart_listener = Some(Box::new(restart));
        // Offered only from the app (a bare binary has no bundle to open at login). Reading it sets nothing.
        if crate::os_hosts::packaged() {
            s.login = crate::os_hosts::LaunchAgent::named(LOGIN_LABEL).map(|agent| LoginSwitch::new(Box::new(BuddyAgent(agent))));
        }
        if let Some(trouble) = trouble {
            say_deaf(s, trouble);
        }
        s.app_lookup = Some(Box::new(|pid| (buddy_open::front_app(), pid.and_then(buddy_open::owner_of))));
        apply_window(s);
    });
    rune::run_windows_with_args(RunOptions { accessory: true }, Vec::<String>::new(), move |_| vec![WindowSpec::from_app("buddy", app)]);
    close_setup_gate(&setup_gate);
    stop_listening();
}

#[cfg(test)]
#[path = "buddy_tests.rs"]
mod buddy_tests;

#[cfg(test)]
#[path = "the_buddy_is_locusts_ghost_with_the_computer_face_tests.rs"]
mod the_buddy_is_locusts_ghost_with_the_computer_face_tests;

#[cfg(test)]
#[path = "the_furry_ghost_reacts_to_the_hand_tests.rs"]
mod the_furry_ghost_reacts_to_the_hand_tests;

#[cfg(test)]
#[path = "the_bubble_answers_an_everyday_ask_tests.rs"]
mod the_bubble_answers_an_everyday_ask_tests;

#[cfg(test)]
#[path = "the_buddy_lives_through_a_long_night_tests.rs"]
mod the_buddy_lives_through_a_long_night_tests;
