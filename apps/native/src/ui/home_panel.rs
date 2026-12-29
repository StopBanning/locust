//! Area 13 surfaces: Home, Board, first-launch/boot, away, What's new splash.

use super::*;
use crate::away::{self, AWAY_MINIMUM_MS, AwaySummary};
use crate::boot_view::{self, BootState, BootView};
use crate::changelog::{self, ChangelogEntry};
use crate::conversation_board::{
    self, ALLOW_ONCE, ANSWER, BOARD_CLEAR, BOARD_CLEAR_LINE, ConversationBoardFacts,
    ConversationBoardKey, DENY, REVIEW, WAITING_ON_YOU, WANTS_TO_RUN, WORKING,
};
use crate::folders::{self, CHOOSE_FOLDER, FOLDER_LEDE, MADE_FOLDER, NO_FOLDER_CHOSEN};
#[cfg(test)]
use locust_core::named_folder::{self, NamedFolderContext, RealFiles};
use crate::starters::{
    self, COMPARE, COMPARE_MODELS, COVER_CLAIM, NEW_TEAMMATE,
    START_A_CONVERSATION, START_FROM_ISSUE, START_WITH_A_TEAM, TEAM_FROM_IMAGE, TEAM_TEMPLATES,
    YOUR_TEAM,
};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Panel {
    /// The Board narrowed to one teammate's conversations (the rail card's "All of Scout's conversations").
    pub board_teammate: Option<String>,
    pub splash_open: bool,
    pub folder_path: Option<String>,
    pub folder_invented: bool,
    pub boot: BootState,
    pub boot_view: Option<BootView>,
    // Real startup only; the tooling scenes mount their own deterministic receipt.
    pub(super) boot_started: Option<std::time::Instant>,
    boot_next: Option<crate::pages::Page>,
    pub away: Option<AwaySummary>,
    /// What each away row's run came to, read once when the summary is (AwayList's saidOf).
    pub away_said: HashMap<String, String>,
    away_job: Latest<AwayRead>,
    away_requested: Option<(std::path::PathBuf, Vec<away::AwayRow>, Vec<String>)>,
    /// Home came on screen before any history had been read, as it does when the window opens.
    away_waits: bool,
    #[cfg(test)]
    away_test_read: Option<crate::attention_watch::RecordReader>,
    pub to_look_at: HashSet<String>,
    /// `to_look_at` has been read from the data folder (once, on the first finish or open of the session).
    pub unseen_loaded: bool,
    /// Team roster finishes are cleared by looking at any conversation of that teammate (App.tsx finishedUnseen).
    pub teammates_unseen: HashSet<String>,
    pub asks: HashMap<String, BoardAsk>,
    pub waiting_for: HashMap<String, String>,
    pub changelog: Vec<ChangelogEntry>,
    pub changelog_shown: usize,
    /// The changelog has been read (WhatsNew.tsx's `changelog !== undefined`): until then the page says it is reading,
    /// after it an empty one says the build shipped without it.
    pub changelog_read: bool,
    pub splash_entries: Vec<ChangelogEntry>,
    /// Loaded once for this window; keep the original comparison range while a splash is on screen.
    pub seen_version: Option<String>,
    seen_version_loaded: bool,
    pub(super) changelog_marked: bool,
    splash_closed: bool,
    pub current_version: String,
    pub first_launch_done: bool,
    /// The cover's parts' clock (coverScript.ts): runs while the cover plays, banked while it is held.
    pub cover_clock: locust_core::cover_script::CoverClock,
    /// What Home last measured of itself, and what that decided (FirstLaunch.tsx's measure step).
    pub fit: HomeMeasure,
    /// The reader's last scroll on this Home visit (FirstLaunch.tsx:329–348).
    /// A layout alone is never a choice to follow the end. Scroll offset
    /// observers only write the cell; actual size changes use a layout Tx.
    follow_end: std::rc::Rc<std::cell::Cell<(u64, bool)>>,
    /// Show all, pressed on the folded accounts line: the whole list stays open (FirstLaunch.tsx `agentsOpen`).
    pub agents_open: bool,
    /// StarterList shows the brief only in its single-column window mode (shell.css:6554–6561).
    pub(super) starter_single_column: std::cell::Cell<bool>,
    // Visibility follows row hover or focus-within; the Compare stroke follows row hover or its own keyboard focus.
    starter_pointer_row: Option<String>,
    starter_pointer_compare: Option<String>,
    /// Whole-window short Home rules (shell.css:23992–24026), not measured from the scroll pane itself.
    pub(super) short_window: std::cell::Cell<bool>,
    /// The accounts' usage folds by the separate 740px window query (shell.css:23955–23963).
    pub(super) usage_chip: std::cell::Cell<bool>,
    hovered_agent_mark: Option<String>,
    focused_agent_mark: Option<String>,
    /// The cover's sleeping Hopper wakefulness (HomeCover.tsx `hopperWakes`).
    pub cover_sleeper: locust_core::home_cover::Wakefulness,
    cover_sleeper_box: Option<locust_core::home_cover::CoverBox>,
    cover_face_boxes: [Option<locust_core::home_cover::CoverBox>; 3],
    cover_pointer_at: Option<[f64; 2]>,
    // Boxed: a rig is large, and Home's State is copied by value in tests.
    cover_bots: std::cell::RefCell<[Option<Box<crate::look::cover_bots::CoverBotMotion>>; 3]>,
    cover_bot_wake: Option<i64>,
    cover_last_beats: std::cell::Cell<Option<(&'static str, &'static str)>>,
    cover_was_playing: bool,
    // None until the mounted cover reports its actual window intersection.
    cover_on_screen: Option<bool>,
    cover_pleased_at: Option<f64>,
    cover_pane_origin: [f32; 2],
    cover_had_focus: bool,
    cover_lit_at: Option<f64>,
    /// The lighting playing and its frame at the faces' 30 a second, or `None` at rest (PoweredLockup.tsx `lighting`).
    cover_power_frame: Option<(crate::look::lockup::Lighting, u32)>,
    cover_power_paint: CoverPowerPaint,
    /// The frame step of the cover's clock its lighting has a wake for (`working_shimmer::next_grid_wake`).
    cover_frame_wake: Option<i64>,
    cover_lighting_kind: Option<crate::look::lockup::Lighting>,
    /// When the next relight is due on the cover's clock: set as a lighting ends, only while Full relights and the
    /// window is in front (PoweredLockup.tsx's 7-10 s timer).
    cover_relight_at: Option<f64>,
    /// How many times the cover glass has lit, and how many times a click asked to replay it (PoweredLockup.tsx).
    pub cover_lit_count: u32,
    pub cover_replays: u32,
    /// The sleeper's z's, where the poll last put them (`lcCoverZzz`).
    pub cover_zzz: CoverZzz,
    /// The deferred-agents button pressed while nothing is connected (FirstLaunch.tsx `othersOpen`).
    pub others_open: bool,
    /// The team card under the pointer (`.lc-hometeam__card:hover`), whose way-in chevron slides in.
    pub hovered_card: Option<String>,
    template_job: Option<(&'static str, std::path::PathBuf, Latest<TemplateReceipt>)>,
    template_problem: Option<String>,
    #[cfg(test)]
    template_test_save: Option<std::sync::Arc<TemplateSave>>,
}

struct CoverPowerPaint {
    ink: rune::Live<f32>,
    lit: rune::Live<f32>,
    tube: rune::Live<f32>,
    sweep: rune::Live<[f32; 4]>,
    /// The mounted tube's width and sweep height in layout points.
    sweep_size: std::cell::Cell<[f32; 2]>,
}

impl Default for CoverPowerPaint {
    fn default() -> Self {
        Self {
            ink: rune::Live::new(1.0),
            lit: rune::Live::new(0.0),
            tube: rune::Live::new(0.0),
            sweep: rune::Live::new([0.0; 4]),
            sweep_size: std::cell::Cell::default(),
        }
    }
}

impl CoverPowerPaint {
    fn publish(&self, frame: crate::look::lockup::LockupFrame) {
        self.ink.set(frame.ink);
        self.lit.set(frame.lit);
        self.tube.set(frame.tube);
        let [w, h] = self.sweep_size.get();
        self.sweep.set([0.0, frame.sweep * h, w, h]);
    }
}

/// The sleeper's three z's as drawn: each one's opacity and offset in points, on live values the poll sets from the
/// cover's clock (`home_cover::zzz_frame`), and the clock's reading when they appeared, as the CSS animation starts when
/// the z's mount.
pub(super) struct CoverZzz {
    pub opacity: [rune::Live<f32>; 3],
    pub offset: [rune::Live<[f32; 2]>; 3],
    pub since: Option<f64>,
}

impl Default for CoverZzz {
    fn default() -> Self {
        Self { opacity: std::array::from_fn(|_| rune::Live::new(0.0)), offset: std::array::from_fn(|_| rune::Live::new([0.0; 2])), since: None }
    }
}

/// Home's own measure: the pane it scrolls in, the cover's card, the column as drawn, and what they decided.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct HomeMeasure {
    pub pane_height: Option<f64>,
    pub card_width: Option<f64>,
    /// The column's height as drawn, and what in it does not move with the cover, at the spacing it was drawn at.
    pub column: Option<(f64, f64, usize, bool)>,
    pub seen: locust_core::home_cover::HomeSpacingSeen,
    pub tight: bool,
    /// The cover's growth into spare height; `None` before a measure (drawn as 1).
    pub grow: Option<f64>,
}

impl HomeMeasure {
    /// Decides again from what was measured. Changes nothing until the pane, the card and the column are all known.
    fn decide(&mut self) {
        let (Some(pane), Some(card), Some((_, sections, count, tight_now))) = (self.pane_height, self.card_width, self.column) else {
            return;
        };
        let (seen, fit) = locust_core::home_cover::home_fit(self.seen, count, sections, tight_now, card, pane);
        self.seen = seen;
        self.tight = fit.tight;
        self.grow = Some(fit.grow);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BoardAsk {
    pub approval_id: String,
    pub kind: String,
    pub command: Option<String>,
    pub where_: Option<String>,
    pub shown: std::time::Instant,
}

fn button(label: impl Into<String>, p: &Palette) -> El {
    text(label.into())
        .font(type_::LABEL)
        .color(p.secondary)
        .padding(7.0)
}

pub(super) fn open_home(s: &mut State) {
    // Electron's Home press deselects the teammate and the shown conversation (App.tsx onHome: setSelectedTeammateId and
    // setShownKey to undefined), so Home's message box starts a new conversation. Leaving the conversation open behind
    // Home sent a message typed there into it as a follow-up (Colin, 4 Dec: it went to an old lane's conversation).
    // A turn still running is let go of the same way, and goes on (App.tsx onHome asks nothing about one): held on to,
    // the next message waited behind it.
    fresh_conversation(s);
    show_home(s);
    // Home draws the AI agents (first, when none is installed): ask for them if nothing has answered yet.
    if s.settings_panel.agents.is_none() {
        crate::agents_section::request(s);
    }
}

/// Home, and everything it reads but the AI agents, which a window asks for as it starts.
pub(super) fn show_home(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Home);
    s.home.away_waits = s.recent.is_empty();
    sync_board_asks(s);
    refresh_away(s);
    refresh_changelog(s);
    crate::usage_line::request(s);
    crate::scout_cards::request_refresh_state(s);
}

pub(super) fn open_board(s: &mut State) {
    s.home.board_teammate = None;
    crate::pages::show(s, crate::pages::Page::Board);
    sync_board_asks(s);
}

pub(super) fn open_boot(s: &mut State) {
    crate::pages::show(s, crate::pages::Page::Boot);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    s.home.boot = boot_view::path_discovery_sweep(now);
    s.home.boot_view = Some(boot_view::boot_view(
        &s.home.boot,
        boot_view::BootPhase::Probing,
        now,
    ));
}

/// SplashApp.tsx:31–43 and main/index.ts (3f8b2e0b2):11222–11261.
/// The boot pane observes the startup discovery already going on, never a second PATH/probe sweep.
pub(super) fn begin_startup_boot(s: &mut State, background: bool) {
    if background || s.settings_panel.settings.tube == "off" {
        return;
    }
    s.home.boot_started = Some(std::time::Instant::now());
    s.home.boot_next = Some(s.page);
    s.home.boot = BootState { started_at: Some(0), phase: boot_view::BootPhase::Probing, ..BootState::default() };
    s.home.boot_view = Some(boot_view::boot_view(&s.home.boot, boot_view::BootPhase::Probing, 0));
    crate::pages::show(s, crate::pages::Page::Boot);
}

pub(super) fn finish_boot(s: &mut State) {
    s.home.boot_started = None;
    let next = s.home.boot_next.take().unwrap_or(crate::pages::Page::Conversation);
    crate::pages::show(s, next);
}

fn update_startup_boot(s: &mut State, now: u64) -> bool {
    use locust_core::agents::Probe;
    use boot_view::{BootPhase, BootProbe};
    // Electron main/index.ts:1475–1478,11245–11261 bounds a silent probe.
    const CAP_MS: u64 = 12_000;
    if now >= CAP_MS {
        finish_boot(s);
        return true;
    }
    if s.home.boot.finished.is_none() {
        if let Some(agents) = s.settings_panel.agents.as_deref() {
            let mut ready = 0;
            let mut needs_you = 0;
            s.home.boot.probes = agents.iter().filter_map(|agent| {
                let (_, bin, product) = boot_view::PROBE_RUNTIME.iter().find(|(id, _, _)| *id == agent.id)?;
                let outcome = if agent.checking {
                    None
                } else if agent.ready {
                    ready += 1;
                    Some("ready")
                } else {
                    needs_you += 1;
                    Some(match agent.status {
                        Probe::AuthRequired => "needs-signin",
                        Probe::Missing => "missing",
                        _ => "error",
                    })
                };
                Some(BootProbe { id: agent.id.clone(), bin: (*bin).into(), product: (*product).into(),
                    at: 0, outcome, version: agent.version.clone() })
            }).collect();
            if s.home.boot.probes.iter().all(|probe| probe.outcome.is_some()) {
                s.home.boot.finished = Some((now, ready, needs_you));
            }
        }
    }
    let phase = s.home.boot.finished.map_or(BootPhase::Probing, |(at, _, _)| boot_view::phase_at(at, now));
    if phase == BootPhase::Gone {
        finish_boot(s);
        return true;
    }
    let next = boot_view::boot_view(&s.home.boot, phase, now);
    if s.home.boot_view.as_ref() == Some(&next) { return false; }
    s.home.boot_view = Some(next);
    true
}

pub(super) fn poll_startup_boot(s: &mut State, tx: &mut Tx) -> bool {
    let Some(started) = s.home.boot_started else { return false };
    if !crate::pages::is(s, crate::pages::Page::Boot) {
        s.home.boot_started = None;
        s.home.boot_next = None;
        return false;
    }
    let changed = update_startup_boot(s, started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64);
    if s.home.boot_started.is_some() {
        // SplashApp.tsx:45–48 samples the clock at this cadence. Data discovery already has its own waker.
        tx.paint_after(std::time::Duration::from_millis(100));
    }
    changed
}

#[cfg(test)]
#[path = "startup_boot_173_tests.rs"]
mod startup_boot_173_tests;

pub(super) fn refresh_changelog(s: &mut State) {
    let executable = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let resources = if executable.file_name().is_some_and(|part| part == "MacOS") {
        executable.join("..").join("Resources")
    } else {
        executable.clone()
    };
    let paths = changelog::changelog_paths(&resources, &executable);
    s.home.changelog = changelog::read_changelog(&paths).as_deref().map(changelog::entries).unwrap_or_default();
    s.home.changelog_read = true;
    if s.home.changelog_shown == 0 {
        s.home.changelog_shown = changelog::WHATS_NEW_PAGE;
    }
    if s.home.current_version.is_empty() {
        // main/index.ts:9442: the app's own version, never the newest heading in the file.
        s.home.current_version = env!("CARGO_PKG_VERSION").to_owned();
    }
    if !s.home.seen_version_loaded {
        if s.home.seen_version.is_none() {
            s.home.seen_version = s.data.as_ref().and_then(|store| previous_seen(store.root()));
        }
        s.home.seen_version_loaded = true;
    }
    let splash = changelog::splash_entries(
        &s.home.changelog,
        s.home.seen_version.as_deref(),
        &s.home.current_version,
    );
    s.home.splash_entries = splash.into_iter().cloned().collect();
}

/// Just this profile's one-line receipt, not a seeded copy from Electron (main/index.ts:9438,9445,9486).
const SEEN_VERSION_FILE: &str = "seen-version.json";
pub(super) fn save_seen_version(store: &crate::store::Store, version: &str) -> Result<(), String> {
    store.save_json(SEEN_VERSION_FILE, &serde_json::json!({ "version": version }))
}


fn previous_seen(folder: &std::path::Path) -> Option<String> {
    use std::io::Read;
    let path = folder.join(SEEN_VERSION_FILE);
    if !std::fs::symlink_metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(path).ok()?.take(4096).read_to_string(&mut text).ok()?;
    serde_json::from_str::<serde_json::Value>(&text).ok()?["version"].as_str().map(str::to_owned)
}

fn changelog_workroom(s: &State) -> bool {
    matches!(s.page, crate::pages::Page::Home | crate::pages::Page::Conversation)
}

/// App.tsx:8969–8970: after discovery, a ready system account or added account is enough.
fn ready_for_changelog(s: &State) -> bool {
    s.settings_panel.agents.as_ref().is_some_and(|agents| {
        agents.iter().any(|a| a.ready && a.status == locust_core::agents::Probe::Ready)
            || s.agent_accounts.accounts.iter().any(|a| a.state == locust_core::agent_accounts::AccountState::Ready)
    })
}

/// App.tsx:8905–8906,9954–9964: a chosen teammate is still a
/// recipient when no agent is ready, but the idle workroom shows Home until
/// a ready agent appears. An opened transcript or a first send owns its
/// workroom regardless of discovery. Some callers have an independently
/// ready route before a discovery request exists; a missing answer is not
/// evidence against it.
pub(super) fn workroom_home(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Home)
        || (crate::pages::is(s, crate::pages::Page::Conversation)
            && s.load_error.is_none() && !crate::terminal_panel::has_shown_run(s)
            && selected_conversation(s).is_some_and(|(_, conversation)| conversation.turns.is_empty())
            && (s.settings_panel.agents.is_some() || s.settings_panel.agents_job.is_pending()
                || s.settings_panel.agents_discovery_error || !s.selected_ready)
            && !ready_for_changelog(s))
}

/// App.tsx:8987–8988. An open dialog remains open through the seen write until the person closes it.
pub(super) fn splash_shown(s: &State) -> bool {
    // Explicit demo fixtures mount the same component without a profile/read receipt.
    if s.home.splash_open && !s.home.seen_version_loaded {
        return true;
    }
    !s.home.splash_closed && !s.home.splash_entries.is_empty() && changelog_workroom(s)
        && ready_for_changelog(s) && !terminal_panel::has_shown_run(s)
}

pub(super) fn update_whats_new(s: &mut State, tx: &Tx) -> bool {
    if !s.home.seen_version_loaded || s.demo {
        return false;
    }
    let open = splash_shown(s);
    let changed = s.home.splash_open != open;
    s.home.splash_open = open;
    // App.tsx:8994–9007: never spend the receipt while reading, signed out, outside the
    // workroom, or while a big update is waiting for this window to return to Home.
    if tx.shown() && !s.home.changelog_marked && changelog_workroom(s) && ready_for_changelog(s)
        && s.home.seen_version.as_deref() != Some(s.home.current_version.as_str())
        && (s.home.splash_entries.is_empty() || open)
    {
        s.home.changelog_marked = true;
        if let Some(store) = &s.data {
            let _ = save_seen_version(store, &s.home.current_version);
        }
    }
    changed
}

struct AwayRead {
    root: std::path::PathBuf,
    summary: Option<AwaySummary>,
    said: HashMap<String, String>,
}

/// Lands an answer about what happened while the person was away, for tests of what a poll says it changed.
#[cfg(test)]
pub(crate) fn answer_away(s: &State, said: HashMap<String, String>) {
    let root = s.data.as_ref().expect("a store").root().to_path_buf();
    s.home.away_job.request((), move |()| AwayRead { root, summary: None, said });
    while s.home.away_job.is_pending() { std::thread::yield_now(); }
}

pub(super) fn set_away_waker(s: &State, wake: Waker) {
    s.home.away_job.set_waker(wake);
}

/// App.tsx:8599–8612 derives the list and said lines from previously received
/// records, not from disk in render. On the native window the mark and the
/// actual ledger reads belong on its worker. Keep the last card until the
/// whole answer has arrived; a repeated Home press joins the same read.
fn refresh_away(s: &mut State) {
    let Some(store) = s.data.clone() else {
        s.home.away_job.cancel();
        s.home.away_requested = None;
        s.home.away = None;
        s.home.away_said.clear();
        return;
    };
    let rows = recent_as_missions(s)
        .into_iter()
        .map(|r| away::AwayRow {
            mission_id: r.mission_id,
            title: r.title,
            phase: r.phase,
            last_at: r.last_at,
            owner_id: r.owner_id,
            routine_id: None,
            member_ids: r.member_ids,
            root_id: r.root_id,
        })
        .collect::<Vec<_>>();
    let mut needs: Vec<_> = s.home.asks.keys().cloned().collect();
    needs.sort();
    let requested = (store.root().to_path_buf(), rows, needs);
    if s.home.away_requested.as_ref() == Some(&requested) { return; }
    s.home.away_requested = Some(requested.clone());
    let now_ms = chrono::Utc::now().timestamp_millis();
    #[cfg(test)]
    let read = s.home.away_test_read.clone().unwrap_or_else(|| std::sync::Arc::new(native::turn_records));
    #[cfg(not(test))]
    let read: crate::attention_watch::RecordReader = std::sync::Arc::new(native::turn_records);
    s.home.away_job.request((store, requested, now_ms), move |(store, (root, rows, needs), now_ms)| {
        let summary = away::read_attention_mark(&store)
            .filter(|mark| away::was_away(Some(mark), now_ms, AWAY_MINIMUM_MS).is_some())
            .and_then(|mark| away::since_you_were_away(&mark, &rows, &away_routines(&store), &needs.into_iter().collect()));
        let said = summary.as_ref().map(|summary| away_said_for(summary, |id| {
            read(id).filter(|turn| turn.metadata["missionId"].as_str() == Some(id)).map(|turn| turn.events)
        })).unwrap_or_default();
        AwayRead { root, summary, said }
    });
}

/// The saved routines, for the times each one missed while the computer was off (App.tsx hands them to the same reader).
fn away_routines(store: &store::Store) -> Vec<away::AwayRoutine> {
    let file = locust_core::routines::list(store).unwrap_or_default();
    let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_owned();
    let mut routines = Vec::new();
    for routine in file["routines"].as_array().into_iter().flatten() {
        let mut history = Vec::new();
        for miss in routine["history"].as_array().into_iter().flatten() {
            let (Some(due_at), Some(recorded_at)) = (miss["dueAt"].as_str(), miss["recordedAt"].as_str()) else { continue };
            history.push(away::AwayRoutineMiss {
                due_at: due_at.to_owned(),
                recorded_at: recorded_at.to_owned(),
                hook_calls: miss["hookCalls"].as_u64().map(|count| count as u32),
            });
        }
        routines.push(away::AwayRoutine { routine_id: text(&routine["routineId"]), name: text(&routine["name"]), history });
    }
    routines
}

/// A routine was missed, or moved on: what Home says of the time away may have changed. The first check of the schedule
/// writes the misses, and can come after Home's own first read. Going to Home asks anyway.
pub(super) fn routines_moved(s: &mut State) {
    if !crate::pages::is(s, crate::pages::Page::Home) { return; }
    // A read already on its way may be from before.
    s.home.away_requested = None;
    refresh_away(s);
}

/// The conversations have been read: "While you were away" is said of them, if Home was waiting to say it.
pub(super) fn history_landed(s: &mut State) {
    if s.home.away_waits && !s.recent.is_empty() {
        s.home.away_waits = false;
        refresh_away(s);
    }
}

/// The answer is global to the Home/tray receipt, as Electron's awaySummary
/// is. A newer request or Got it cancels the old answer, never resurrects it.
pub(super) fn poll_away(s: &mut State) -> bool {
    if s.home.away_job.is_pending() { return false; }
    let Some(answer) = s.home.away_job.take() else {
        s.home.away_requested = None;
        return false;
    };
    s.home.away_requested = None;
    if s.data.as_ref().is_none_or(|store| store.root() != answer.root.as_path()) { return false; }
    let changed = s.home.away != answer.summary || s.home.away_said != answer.said;
    s.home.away = answer.summary;
    s.home.away_said = answer.said;
    changed
}

/// What each finished or failed row's run came to, from its record's events.
pub(super) fn away_said_for(summary: &AwaySummary, events_of: impl Fn(&str) -> Option<Vec<serde_json::Value>>) -> HashMap<String, String> {
    summary
        .ran
        .iter()
        .chain(summary.failed.iter())
        .filter_map(|item| Some((item.mission_id.clone(), away::said_of(&events_of(&item.mission_id)?)?)))
        .collect()
}

pub(super) fn sync_board_asks(s: &mut State) -> bool {
    let Some(answer) = crate::read_engine_presentation(s) else { return false };
    update_board_asks(s, &answer.waiting)
}

fn update_board_asks(s: &mut State, waiting: &[approval::Request]) -> bool {
    let old = std::mem::take(&mut s.home.asks);
    s.home.waiting_for.clear();
    for req in waiting {
        if s.approval_delivered.contains(&req.approval_id) { continue; }
        s.home.waiting_for.insert(
            req.mission_id.clone(),
            if req.summary.is_empty() {
                WAITING_ON_YOU.into()
            } else {
                req.summary.clone()
            },
        );
        // The oldest card for each conversation is answered first, as in Electron.
        s.home
            .asks
            .entry(req.mission_id.clone())
            .or_insert_with(|| BoardAsk {
                approval_id: req.approval_id.clone(),
                kind: req.kind.as_str().into(),
                command: (req.kind == approval::Kind::Command).then(|| {
                    if req.detail.is_empty() {
                        req.summary.clone()
                    } else {
                        req.detail.clone()
                    }
                }),
                where_: req.cwd.clone(),
                shown: old
                    .get(&req.mission_id)
                    .filter(|ask| ask.approval_id == req.approval_id)
                    .map(|ask| ask.shown)
                    .unwrap_or_else(std::time::Instant::now),
            });
    }
    old != s.home.asks
}

fn answer_board(s: &mut State, approval_id: &str, approve: bool) {
    let Some(ask) = s
        .home
        .asks
        .values()
        .find(|ask| ask.approval_id == approval_id)
    else {
        return;
    };
    if approve && ask.shown.elapsed().as_millis() < 500 {
        return;
    }
    let decision = if approve {
        approval::Decision::ApproveOnce
    } else {
        approval::Decision::Deny
    };
    crate::approval_card::reply_on_worker(s, approval_id, move |id| {
        let api = locust_core::engine_api::api();
        api.decide(&id, decision, None)
    });
}

/// The same delivered approval can be seen in the conversation and on the
/// Board. A refusal retains its row, even if another card is in view.
pub(super) fn board_reply_finished(s: &mut State, id: &str, answer: &Result<(), String>) -> bool {
    let Some(mission) = s.home.asks.iter()
        .find(|(_, ask)| ask.approval_id == id).map(|(mission, _)| mission.clone()) else { return false };
    match answer {
        Ok(()) => {
            s.home.asks.remove(&mission);
            s.home.waiting_for.remove(&mission);
            s.approval_notice = None;
        }
        Err(words) => s.approval_notice = Some(words.clone()),
    }
    true
}

fn workroom_visible(s: &State) -> bool {
    matches!(crate::page_shown(s), crate::pages::Page::Conversation | crate::pages::Page::Missions)
}

/// Like App.tsx's screen effect: returning to the workroom clears that teammate's roster mark.
pub(super) fn mark_seen_if_looking(s: &mut State) -> bool {
    if !workroom_visible(s) { return false; }
    let owner = selected_conversation(s).map(|(mate, _)| mate.id.clone());
    owner.is_some_and(|id| s.home.teammates_unseen.remove(&id))
}

/// Where the conversations that finished while nobody had them open are kept, so the sidebar's dot outlives the window
/// (Big Brother's review of 26 Nov, change 3). Electron's `finishedUnseen` is in memory only.
const UNSEEN_FILE: &str = "unseen_finishes.json";
/// The most the file keeps: a finish nobody looked at in a month is not news.
const MAX_UNSEEN: usize = 500;

/// Read the unseen finishes from the data folder, once per window; what this window already recorded stays.
pub(super) fn load_unseen(s: &mut State) {
    if s.home.unseen_loaded {
        return;
    }
    let Some(store) = &s.data else { return };
    s.home.unseen_loaded = true;
    if let Ok(raw) = std::fs::read_to_string(store.root().join(UNSEEN_FILE))
        && let Ok(serde_json::Value::Array(ids)) = serde_json::from_str::<serde_json::Value>(&raw)
    {
        let ids: Vec<String> = ids.into_iter().filter_map(|v| v.as_str().map(str::to_owned)).take(MAX_UNSEEN).collect();
        s.home.to_look_at.extend(ids);
    }
}

fn save_unseen(s: &State) {
    let Some(store) = &s.data else { return };
    let mut ids: Vec<&String> = s.home.to_look_at.iter().collect();
    ids.sort();
    ids.truncate(MAX_UNSEEN);
    let list: Vec<serde_json::Value> = ids.into_iter().cloned().map(serde_json::Value::String).collect();
    let _ = store.save_json(UNSEEN_FILE, &serde_json::Value::Array(list));
}

pub(super) fn record_finishes(s: &mut State, next: &[ConversationRow]) {
    load_unseen(s);
    let before = s.home.to_look_at.len();
    let in_workroom = workroom_visible(s);
    let looking = if in_workroom { selected_conversation(s).and_then(|(_, c)| c.conversation_id.clone()) } else { None };
    let looking_owner = if in_workroom { selected_conversation(s).map(|(mate, _)| mate.id.clone()) } else { None };
    for row in next {
        if matches!(row.state.as_str(), "completed" | "failed")
            && s.recent.iter().any(|old| old.id == row.id && old.state == "running")
        {
            if looking.as_deref() != Some(row.id.as_str()) {
                s.home.to_look_at.insert(row.id.clone());
            }
            if let Some(owner) = s.people_panel.team["missionOwners"][&row.id].as_str()
                && looking_owner.as_deref() != Some(owner)
            {
                s.home.teammates_unseen.insert(owner.to_owned());
            }
        }
    }
    if s.home.to_look_at.len() != before {
        save_unseen(s);
    }
}

pub(super) fn opened(s: &mut State, id: &str) {
    if let Some(owner) = s.people_panel.team["missionOwners"][id].as_str() { s.home.teammates_unseen.remove(owner); }
    let keys = recent_as_missions(s)
        .iter()
        .find(|row| {
            conversation_list::conversation_keys(row)
                .iter()
                .any(|key| key == id)
        })
        .map(conversation_list::conversation_keys)
        .unwrap_or_else(|| vec![id.to_owned()]);
    load_unseen(s);
    let mut seen = false;
    for key in keys {
        seen |= s.home.to_look_at.remove(&key);
    }
    if seen {
        save_unseen(s);
    }
    if workroom_home(s) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    if crate::pages::is(s, crate::pages::Page::Board) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
    if crate::pages::is(s, crate::pages::Page::Boot) {
        crate::pages::show(s, crate::pages::Page::Conversation);
    }
}

pub(super) fn save_attention(s: &mut State) {
    if let Some(store) = &s.data {
        let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        if let Err(error) = away::write_attention_mark(store, &at) {
            s.status = error;
            s.status_tone = StatusTone::Amber;
        }
    }
}

fn mark_away_seen(s: &mut State) {
    let Some(store) = s.data.clone() else {
        return;
    };
    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let path = store.root().join(away::AWAY_FILE);
    if !away::attention_path_is_native(&store, &path) {
        s.status = "Away mark refused outside the native data folder.".into();
        s.status_tone = StatusTone::Amber;
        return;
    }
    if let Err(error) = away::write_attention_mark(&store, &at) {
        s.status = error;
        s.status_tone = StatusTone::Amber;
        return;
    }
    let _ = away::away_counts_from(&serde_json::json!({"ran":0,"failed":0,"missed":0,"waiting":0}));
    s.home.away_job.cancel();
    s.home.away_requested = None;
    s.home.away = None;
    s.home.away_said.clear();
}

/// App.tsx:10104–10107. Open the picker for the person's own comparison without filling the box.
fn compare_own_words(s: &mut State) {
    if !home_starters_shown(s) { return; }
    s.compare.composer_mode = crate::compare_view::CompareComposerMode::Compare;
    crate::compare_view::open_checklist(s);
}

/// App.tsx:10135–10146. Stage the words and picks on Home; nothing sends here.
fn compare_starter(s: &mut State, prompt: &str, changes: bool) {
    if !home_starters_shown(s) { return; }
    s.compare.composer_mode = crate::compare_view::CompareComposerMode::Compare;
    s.compare.changes = changes;
    s.draft.replace_text(prompt.to_owned());
    crate::compare_view::prepare_starter_picks(s);
}

fn apply_starter(s: &mut State, starter_id: &str, prompt: &str, mode: Option<&str>, tx: &mut Tx) {
    if !home_starters_shown(s) { return; }
    // App.tsx:10108–10116: select through the full teammate route before filling that box.
    s.compare.composer_mode = crate::compare_view::CompareComposerMode::Direct;
    let team = s.teammates.iter().map(|t| (t.id.clone(), t.role.clone())).collect::<Vec<_>>();
    if let Some(id) = starters::teammate_for_starter(starter_id, &team) {
        crate::select_teammate(s, &id, tx);
    }
    if let Some(mode) = mode {
        crate::pick_composer_mode(s, mode.to_owned());
    }
    s.draft.replace_text(prompt.to_owned());
}

/// Retain the legacy folder-recognition probe for its existing regression test.
/// Starting from an Electron starter now only stages the prompt and its route.
#[cfg(test)]
pub(super) fn maybe_switch_named_folder(s: &mut State, text: &str, tx: &mut Tx) {
    let Some(store) = s.data.clone() else {
        return;
    };
    let current = s
        .home
        .folder_path
        .clone()
        .unwrap_or_else(|| store.root().display().to_string());
    let current_path = std::path::PathBuf::from(&current);
    let root = store.root().to_path_buf();
    let is_no = move |p: &std::path::Path| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        name == ".claude" || name == "Locust" || p == root.as_path()
    };
    let same = |a: &std::path::Path, b: &std::path::Path| {
        a == b || folders::same_as(&store, a).ok().as_deref() == Some(b.to_string_lossy().as_ref())
    };
    let files = RealFiles;
    let ctx = NamedFolderContext {
        current: &current_path,
        is_no_project: &is_no,
        same: &same,
        windows: cfg!(windows),
        files: &files,
    };
    if let Some(project) = named_folder::project_named_in(text, &ctx) {
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let _ = crate::pages::open_project_folder(s, &project, &now, tx);
    }
    let _ = folders::list(&store);
    let _ = folders::path_of(&store, "ws_missing");
    let _ = folders::recover_folder_path("ws_missing", text);
    let _ = folders::same_folder_at_start(&store.root().join(folders::FOLDERS_FILE), &current_path);
    let _ = folders::learn(&store, &[]);
    let _ = folders::move_folder(&store, "ws_missing", &current_path);
    let _ = folders::UNKNOWN_FOLDER;
    let _ = folders::CHOOSE_EXISTING;
    let _ = named_folder::paths_named_in(text, cfg!(windows));
    let _ = named_folder::checkout_of(&current_path, &files);
    let _ = named_folder::repository_of(&current_path, &files);
}

/// FirstLaunch.tsx:309,430–432: don't offer a new team until discovery and the empty roster are known.
fn templates_reachable(s: &State) -> bool {
    s.settings_panel.agents.is_some()
        && s.teammates.is_empty()
        && !s.org.teammates_org_unreadable
}

type TemplateSave = dyn Fn(&store::Store, serde_json::Value) -> Result<(), String> + Send + Sync;
struct TemplateReceipt {
    roster: Option<(Vec<Teammate>, serde_json::Value)>,
    problem: Option<String>,
}

fn template_avatar(id: &str, mate: &starters::TemplateTeammate) -> locust_core::bot_spec::AvatarSpec {
    use locust_core::bot_spec::{BotFace, BotSpec, seed_avatar};
    let mut avatar = seed_avatar(&format!("template_{id}_{}", mate.name));
    avatar.bot = Some(BotSpec {
        shape: mate.bot.0.into(),
        face: BotFace::from_str(mate.bot.1).unwrap_or(BotFace::Eyes),
        screen: None,
    });
    avatar
}

/// App.tsx:6643–6676: make ordinary teammates in order; there is no rollback or retry on a refusal.
fn make_template(store: &store::Store, template: &starters::TeamTemplate, save: &TemplateSave) -> TemplateReceipt {
    let parse = |raw: serde_json::Value| native::parse_roster(&raw.to_string()).map(|team| (team, raw));
    match people::team(store).and_then(parse) {
        Ok((team, raw)) if !team.is_empty() => return TemplateReceipt { roster: Some((team, raw)), problem: None },
        Ok(_) => {}
        Err(why) => return TemplateReceipt { roster: None, problem: Some(why) },
    }
    let mut problem = None;
    for mate in template.teammates {
        let mut entry = serde_json::json!({
            "name": mate.name,
            "role": mate.role,
            "instructions": "",
            "hue": mate.hue,
            "starters": mate.starters,
            "avatar": locust_core::look_picker::avatar_json(&template_avatar(template.template_id, mate)),
        });
        if let Some(title) = mate.role_title {
            entry["roleTitle"] = serde_json::json!(title);
        }
        if let Err(why) = save(store, entry) {
            problem = Some(why);
            break;
        }
    }
    let roster = match people::team(store).and_then(parse) {
        Ok(roster) => Some(roster),
        Err(why) => {
            if problem.is_none() { problem = Some(why); }
            None
        }
    };
    TemplateReceipt { roster, problem }
}

fn apply_template(s: &mut State, template_id: &str) {
    // A press painted just before another press, discovery change or roster refresh has to ask again.
    if !workroom_home(s) || !templates_reachable(s) || s.home.template_job.is_some() {
        return;
    }
    let Some(template) = starters::template_by_id(template_id) else { return };
    s.home.template_problem = None;
    let Some(store) = s.data.clone() else {
        s.home.template_problem = Some("That team could not be made here.".into());
        return;
    };
    let root = store.root().to_path_buf();
    let job = s.team.sibling();
    #[cfg(test)]
    let test_save = s.home.template_test_save.clone();
    job.request(store, move |store| {
        #[cfg(test)]
        if let Some(save) = test_save { return make_template(&store, template, save.as_ref()); }
        make_template(&store, template, &people::save_teammate)
    });
    s.home.template_job = Some((template.template_id, root, job));
}

pub(super) fn poll_templates(s: &mut State) -> bool {
    let Some((_, root, job)) = s.home.template_job.as_ref() else { return false };
    let Some(receipt) = job.take() else { return false };
    let same_store = s.data.as_ref().is_some_and(|store| store.root() == root.as_path());
    s.home.template_job = None;
    if same_store {
        s.home.template_problem = receipt.problem;
        if let Some((team, raw)) = receipt.roster {
            if !team.is_empty() {
                let status = (s.status.clone(), s.status_tone);
                s.home.first_launch_done = true;
                s.engine = Some(Kind::Native);
                crate::apply_team_loaded(s, team, raw);
                (s.status, s.status_tone) = status;
            }
        }
    }
    true
}

/// TeamTemplates.tsx:40–101: the three choices share a section, and each whole card is one button.
fn team_templates(s: &State, l: &crate::look::controls::Look) -> El {
    let make = s.home.template_job.as_ref().map(|(id, _, _)| *id);
    // The grid listens to its section's width, not the containing window (shell.css:7291–7295).
    let stack = rune::memo::layout_with("home-templates", |r| r[2] <= 600.0).unwrap_or(false);
    let short = window_short();
    // The template is also a Home card (shell.css:7353): both edges use the existing 140ms ease.
    let hover_ms = l.t.raw("motion-hover").trim_end_matches("ms").parse()
        .unwrap_or(crate::look::motion::HOME_TEAM_HOVER_FALLBACK_MS);
    let ease = rune::Curve::tween(crate::look::motion::seconds_from_millis(hover_ms), rune::Easing::EASE);
    let tight = s.home.fit.tight;
    let gap = l.t.px("space-3");
    let import = chip_button(l,TEAM_FROM_IMAGE).key("home-team-from-image").cursor(rune::Cursor::Pointer);
    let import = if crate::people_panel::team_import_busy(s) { import.disabled(true).hit() } else {
        import.on_press_tx(|s:&mut State,tx:&mut Tx| {
            if crate::pages::is(s,crate::pages::Page::Home) && templates_reachable(s) {
                crate::people_panel::import_team_from_image(s,tx);
            }
        })
    };
    let header = row().key("home-templates-top").w_full().gap(l.t.px("space-4")).center_y()
        .child(text(START_WITH_A_TEAM).key("home-templates-heading").role("heading").level(2)
            .font(type_::HOME_SECTION_HEAD.lh(type_::HOME_SECTION_HEAD.size * type_::LEADING))
            .color(l.c("text-secondary")).grow(1.0))
        .child(import)
        // TeamTemplates.tsx:48–50 and shell.css:22373–22375: the icon is not part of the button's name.
        .child(chip_surface(l, NEW_TEAMMATE).key("home-templates-new-teammate").ml(gap).cursor(rune::Cursor::Pointer)
            .child(crate::look::controls::glyph(l, &crate::look::icons::PLUS, 13.0, Some(l.c("chip-text")))
                .key("home-templates-new-plus").a11y_hidden())
            .child(text(NEW_TEAMMATE).font(type_::CHIP_BUTTON).color(l.c("chip-text")))
            .on_press(|s: &mut State| {
                if workroom_home(s) && templates_reachable(s) {
                    crate::people_panel::open_home_new(s);
                }
            }));
    let choices = if stack { col() } else { row() };
    let choices = choices.w_full().gap(gap).children(TEAM_TEMPLATES.iter().map(|template| {
        use crate::look::faces::{BotFaceOpts, bot_face_with_look};
        use locust_core::bot_rig::{BotMotionLevel, FaceActivity};
        let id = template.template_id;
        let working = make == Some(id);
        let disabled = make.is_some();
        let names = || template.teammates.iter().map(|mate| mate.name);
        let activity = if working { FaceActivity::Working } else { FaceActivity::Idle };
        let faces = row().key(format!("home-template-faces-{id}")).gap(gap).center_y()
            .a11y_hidden().children(template.teammates.iter().map(|mate| {
                let avatar = template_avatar(id, mate);
                let look = native::FaceLook {
                    hue: mate.hue.to_owned(),
                    parts: Some([avatar.headwear, avatar.accessory, avatar.mouth]),
                    bot: Some((mate.bot.0.to_owned(), mate.bot.1.to_owned())),
                    ..Default::default()
                };
                let face_key = format!("home-template-{id}-{}", mate.name);
                // TeamTemplates.tsx:76–82 leaves out name and teammateId, so TeammateBot.tsx:375 seeds the rig by shape.
                // Keep the slot distinct so previews of one shape never share the same stage.
                bot_face_with_look(s, &face_key, mate.bot.0, Some(&look), 30.0,
                    BotFaceOpts { activity, motion: BotMotionLevel::Subtle, ..Default::default() }, l)
            }));
        let title = text(if working { "Adding the team…" } else { template.title })
            .key(format!("home-template-title-{id}"))
            .font(card_line(type_::TEAMMATE_NAME)).color(l.c("text-name")).wrap();
        let title = if working { title.live_region(rune::LiveRegion::Polite) } else { title };
        // shell.css:7339–7353,7409–7415,23856–23860,24007–24011: tight wins on the
        // vertical inset and minimum; the short-window rule still sets the lateral inset.
        let pad_y = if tight { 8.0 } else if short { 6.0 } else { 14.0 };
        let (left, right) = if short { (12.0, 10.0) } else { (14.0, 14.0) };
        let height = if tight { 66.0 } else if short { 0.0 } else { 76.0 };
        let card = col().min_w(0.0).min_h(height).gap(10.0).py(pad_y).pl(left).pr(right)
            .radius(l.t.px("radius-card")).fill(l.c("bg-raised")).border(1.0, l.c("border-card")).border_layout()
            .key(format!("home-template-{id}")).role("button")
            .label(format!("Start with the {} team: {}", template.title, names().collect::<Vec<_>>().join(", ")))
            .focusable(!disabled).disabled(disabled).a11y_busy(working)
            // Electron's card :hover applies even while disabled; the cursor and press do not.
            .hover(l.c("hover-surface")).hover_border(l.c("hover-border")).hover_motion(ease, ease)
            .child(faces)
            .child(col().gap(l.t.px("space-1")).child(title)
                .child(text(template.line).key(format!("home-template-line-{id}"))
                    .font(type_::BODY.lh(type_::BODY.size * 1.45)).color(l.c("text-secondary")).wrap())
                .child(text(names().collect::<Vec<_>>().join(" · ")).key(format!("home-template-names-{id}"))
                    .font(card_line(type_::HOME_ROUTE)).color(l.c("text-muted")).truncate()));
        let card = if stack { card.w_full() } else { card.w(0.0).grow(1.0) };
        if disabled {
            // shell.css:7429–7436: keep the working card undimmed; the other two cannot be used.
            if working { card } else { card.opacity(0.55) }
        } else {
            card.cursor(rune::Cursor::Pointer).focus_ring(2.0, 2.0, l.c("lime-border-strong"))
                .on_press(move |s: &mut State| apply_template(s, id))
                .on_key(move |s: &mut State, event, tx| {
                    if event.key != rune::Key::Enter || event.mods != rune::Mods::default() { return false; }
                    if !tx.key_repeat() { apply_template(s, id); }
                    true
                })
        }
    }));
    col().w_full().gap(gap).key("home-templates").role("region").label(START_WITH_A_TEAM)
        .child(header).child(choices)
        .children(s.home.template_problem.as_ref().map(|why|
            text(why.clone()).key("home-templates-problem").role("alert")
                .font(type_::BODY).color(l.c("amber-text")).pretty_lines()))
        .child(text(TEMPLATES_NOTE).key("home-templates-note").font(type_::BODY).color(l.c("text-muted")).pretty_lines())
}

// StarterList.tsx:89–97: the page is a browser window with a headline, not a file.
static STARTER_PAGE: rune::Icon = rune::Icon {
    name: "starter-page",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="M3 8.5h18 M7 12.5h10 M7 15.5h6"/></g>"#,
};

/// The icon StarterList.tsx gives each starter.
fn starter_icon(label: &str) -> &'static rune::Icon {
    use crate::look::icons;
    match label {
        "Plan before building" | "Plan before making" => &icons::ROUTE,
        "Debug an issue" => &icons::TARGET,
        "Review my changes" | "Check a document" => &icons::EYE,
        "Build a landing page" => &STARTER_PAGE,
        "Research a question" => &icons::SEARCH,
        "Work out the numbers" => &icons::GRID,
        "Ask the whole team" => &icons::USERS,
        "Put it on a schedule" => &icons::CLOCK,
        "Write a first draft" => &icons::PENCIL,
        "Make a design" => &icons::PALETTE,
        "Edit for clarity" => &icons::CHECK,
        _ => &icons::SPARK,
    }
}

/// Home's banner: the Locust lockup and its line on the boot screen's dark glass, dark in both themes as Electron's.
/// HomeCover.tsx's glass line while work runs (0.610): who waits on you, then who is working, by the same facts the
/// cards below say (`teammate_status`). None: the glass keeps its claim.
fn cover_status(s: &State, work: &HashMap<&str, TeammateWork<'_>>) -> Option<String> {
    let (mut working, mut waiting) = (Vec::new(), Vec::new());
    for mate in &s.teammates {
        let runtime = work[mate.id.as_str()].runtime.resolve(mate.runtime.as_deref());
        match teammate_status_for_runtime(s, &mate.id, mate.busy, runtime, &mate.role).status {
            "working" => working.push(mate.name.as_str()),
            "approval-needed" => waiting.push(mate.name.as_str()),
            _ => {}
        }
    }
    locust_core::home_cover::glass_status(&working, &waiting)
}

#[cfg(test)]
thread_local! {
    /// A test's frozen cover clock: the age a test sets is the age the next frame draws, however long the machine
    /// takes to get there (the lockup read 0.39 at "age 0" under a full gate's load).
    pub(super) static COVER_CLOCK: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
    // Headless reference for the same lighting rendered through a whole Home build.
    static COVER_STATIC_LIGHTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static HOME_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    /// Each cover bot drawn over a lit body, in order, with whether it wore the plush (a test clears it first).
    pub(super) static COVER_LIT_BODIES: std::cell::RefCell<Vec<(&'static str, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Whether each cover bot drew the face-only shape over its lit body (never the vector bot with its own body).
    pub(super) static COVER_FACE_SHAPES: std::cell::RefCell<Vec<(&'static str, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The exact viewbox and shape handed to the mounted Home canvas, before compositor-local placement.
    static DRAWN_COVER_SCAN: std::cell::RefCell<Option<([f32; 2], rune::Shape)>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Every frame wake the cover's lighting asked on this thread (the window's own tests).
    pub(super) static COVER_FRAME_WAKES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Seconds on the cover's own clock: from the first time Home asked, so every reading shares one origin.
fn cover_now() -> f64 {
    #[cfg(test)]
    if let Some(frozen) = COVER_CLOCK.with(std::cell::Cell::get) {
        return frozen;
    }
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}

/// The cover is on once the agents have answered: the moment the loading screen's work is done (HomeCover `ready`).
fn cover_ready(s: &State) -> bool {
    s.settings_panel.agents.is_some()
}

/// The parts' clock runs only while the cover is on, in front, and not asked to hold still.
fn cover_playing(s: &State) -> bool {
    cover_ready(s) && s.home.cover_on_screen != Some(false) && s.window_focused && !s.reduced_motion.get() && !crate::cover_watch::away(s, s.frame_clock)
}

#[cfg(test)]
const COVER_POWER_SECONDS: f64 = 2.6;

fn cover_lighting(s: &State) -> locust_core::home_cover::LightingPlan {
    locust_core::home_cover::lighting_plan(&s.settings_panel.settings.tube, s.reduced_motion.get())
}

fn light_cover_first(s: &mut State, now: f64) -> bool {
    use locust_core::home_cover::LightingPlan;
    if !cover_ready(s) || cover_lighting(s) == LightingPlan::None || s.home.cover_lit_count != 0 {
        return false;
    }
    s.home.cover_lit_count = 1;
    light_cover(s, crate::look::lockup::Lighting::Power, now);
    true
}

/// Starts a lighting on the cover's clock; the poll steps it from there.
fn light_cover(s: &mut State, kind: crate::look::lockup::Lighting, now: f64) {
    s.home.cover_lit_at = Some(now);
    s.home.cover_lighting_kind = Some(kind);
    s.home.cover_relight_at = None;
}

/// The lighting playing now, if one is.
fn cover_lighting_now(s: &State, now: f64) -> Option<(crate::look::lockup::Lighting, f64)> {
    let kind = s.home.cover_lighting_kind?;
    let age = now - s.home.cover_lit_at?;
    (0.0..kind.seconds()).contains(&age).then_some((kind, age))
}

fn lockup_frame(frame: Option<(crate::look::lockup::Lighting, u32)>) -> Option<crate::look::lockup::LockupFrame> {
    let (kind, step) = frame?;
    crate::look::lockup::lockup_frame(kind, f64::from(step) / 30.0)
}

/// The pointer in Home's pane is measured against the sleeper's drawn box, in window coordinates.
fn cover_pointer(s: &mut State, pointer: Option<rune::PointerEvent>, tx: &mut Tx) {
    use locust_core::home_cover::{DOZE_AFTER_MS, hopper_wakes, widths_from};

    if !cover_ready(s) {
        tx.live_only();
        return;
    }
    let now = cover_now();
    let lit = pointer.is_some() && light_cover_first(s, now);
    if lit {
        tx.wake_after(Duration::ZERO);
    }
    s.home.cover_pointer_at = pointer.map(|at| {
        let [x, y] = s.home.cover_pane_origin;
        [f64::from(x + at.x), f64::from(y + at.y)]
    });
    let distance = s.home.cover_pointer_at.zip(s.home.cover_sleeper_box)
        .map(|([x, y], sleeper)| widths_from(sleeper, x, y));
    let held = s.home.cover_sleeper;
    let next = hopper_wakes(held, distance, (now * 1_000.0) as u64);
    if next == held && !lit {
        tx.live_only();
        return;
    }
    s.home.cover_sleeper = next;
    if next.away_since.is_some() && held.away_since.is_none() {
        tx.wake_after(Duration::from_millis(DOZE_AFTER_MS + crate::look::motion::HOME_COVER_DOZE_WAKE_PAD_MS));
    }
}

/// Rune's deadlines ask the window to poll; a new frame is drawn only when the cover changes.
pub(super) fn poll_cover(s: &mut State, tx: &mut Tx) -> bool {
    use locust_core::home_cover::{DOZE_AFTER_MS, LightingPlan, hopper_wakes};

    if !workroom_home(s) || crate::pages::is(s, crate::pages::Page::Boot) || crate::pages::is(s, crate::pages::Page::Board) || !cover_ready(s) {
        s.home.cover_clock.set_playing(false, cover_now());
        s.home.cover_pointer_at = None;
        return false;
    }
    if !tx.shown() || s.home.cover_on_screen == Some(false) {
        // No owner for the cover's data or paint cadence. Keep its banked
        // clock and clear only the request markers so re-entry can wake once.
        s.home.cover_clock.set_playing(false, cover_now());
        s.home.cover_pointer_at = None;
        s.home.cover_frame_wake = None;
        s.home.cover_bot_wake = None;
        return std::mem::take(&mut s.home.cover_was_playing);
    }
    let now = cover_now();
    crate::cover_watch::observe(s, s.frame_clock, rune::last_input());
    let playing = cover_playing(s);
    let presence_changed = s.home.cover_was_playing != playing;
    s.home.cover_was_playing = playing;
    s.home.cover_clock.set_playing(playing, now);
    let now_ms = (now * 1_000.0) as u64;
    if s.window_focused {
        light_cover_first(s, now);
    }
    let previous = s.home.cover_sleeper;
    // HomeCover.tsx:387–400: the click's green carets last for exactly the Pleased beat.
    let previous_pleased = s.home.cover_pleased_at;
    if previous_pleased.is_some_and(|at| now - at >= locust_core::cover_script::PLEASED.seconds) {
        s.home.cover_pleased_at = None;
    }
    if (s.home.cover_had_focus && !s.window_focused) || previous.away_since.is_some() {
        s.home.cover_sleeper = hopper_wakes(previous, None, now_ms);
    }
    s.home.cover_had_focus = s.window_focused;
    if let Some(since) = s.home.cover_sleeper.away_since {
        let remaining = DOZE_AFTER_MS.saturating_sub(now_ms.saturating_sub(since));
        tx.wake_after(Duration::from_millis(remaining + crate::look::motion::HOME_COVER_DOZE_WAKE_PAD_MS));
    }

    let plan = cover_lighting(s);
    // Full relights 7 to 10 s after each lighting ends, while someone can see it: a resting cover starts none, and the
    // wait starts again when it wakes. Between lightings the cover asks for one wake, at the relight, never a frame.
    // Resting is the cover's own rule (PoweredLockup.tsx `resting`, HomeCover's `!awake`): behind other windows, or 45 s
    // with no input or work. Gated on focus alone, a Home nobody touched relit for good (O108: 7.4% of a core).
    let resting = crate::cover_watch::away(s, s.frame_clock);
    if plan == LightingPlan::Repeat && s.home.cover_lit_count > 0 && cover_lighting_now(s, now).is_none() && s.window_focused && !resting {
        let due = *s.home.cover_relight_at.get_or_insert_with(|| {
            now + crate::look::lockup::next_lighting_delay(crate::look::lockup::clock_draw()) as f64 / 1_000.0
        });
        if now >= due {
            s.home.cover_lit_count += 1;
            light_cover(s, crate::look::lockup::Lighting::Relight, now);
        } else {
            tx.wake_after(Duration::from_secs_f64(due - now));
        }
    } else if !s.window_focused || plan != LightingPlan::Repeat || resting {
        s.home.cover_relight_at = None;
    }
    let frame = cover_lighting_now(s, now)
        .filter(|_| plan != LightingPlan::None)
        // A wake lands on the step's own instant; a hair of slack keeps float error there from reading the step before.
        .map(|(kind, age)| (kind, (age * 30.0 + 1e-6) as u32));
    // The lighting's next frame, once a frame at the faces' 30 a second on the cover's clock (speed-3 row 4): a wake
    // 36 ms on from every poll started a chain of its own at every frame something else drew.
    if frame.is_some()
        && let Some(wake) = crate::working_shimmer::next_grid_wake(now, crate::look::motion::HOME_COVER_LIGHTING_FRAME_FPS, &mut s.home.cover_frame_wake)
    {
        tx.paint_after(wake);
        #[cfg(test)]
        COVER_FRAME_WAKES.with(|n| n.set(n.get() + 1));
    }
    let old_frame = s.home.cover_power_frame;
    let mut lighting_changed = false;
    if frame != old_frame {
        let lighting = lockup_frame(frame);
        // Mount and remove the lighting layers as before. The steps within a
        // lighting update only the paint properties of the mounted layers.
        let was_lit = old_frame.is_some_and(|(kind, step)| f64::from(step) / 30.0 < kind.seconds());
        lighting_changed = lighting.is_some() != was_lit;
        if let Some(lit) = lighting {
            s.home.cover_power_paint.publish(lit);
        }
        s.home.cover_power_frame = frame;
    }
    let changed = presence_changed || lighting_changed || previous != s.home.cover_sleeper || previous_pleased != s.home.cover_pleased_at;
    step_zzz(s, now, tx);
    changed | step_cover_bots(s, now, tx)
}

/// Bot.tsx steps the rigs and paints at most 30 times a second while they are visible.
/// A beat change rebuilds the view once to hand the new expression or hop to the same rig.
fn step_cover_bots(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    use locust_core::bot_rig::{BOT_AVATAR_RISE, BOT_FRAMES_PER_SECOND, face_box, pointer_pull};
    if !cover_playing(s) {
        return false;
    }
    let elapsed = s.home.cover_clock.elapsed(now);
    let (worker, thinker, _) = locust_core::cover_script::cover_beats(elapsed);
    let changed = s.home.cover_last_beats.get() != Some((worker.name, thinker.name));
    // The cover's paused clock already supplies its existing pose samples.
    // Keep that exact cadence: moving the grid changed the actual cover
    // paint at the same wall times. Only the redundant wake is removed.
    let Some(wake) = crate::working_shimmer::next_grid_wake(elapsed, BOT_FRAMES_PER_SECOND, &mut s.home.cover_bot_wake) else {
        return changed;
    };
    // This same paint frame also samples the sleeping marks. Their
    // authored CSS steps are sampled on every actual frame, not capped
    // here: the existing 30Hz wake is only their floor.
    tx.paint_after(wake);
    let pane_top = f64::from(s.home.cover_pane_origin[1]);
    let pane_bottom = s.home.fit.pane_height.map_or(f64::INFINITY, |height| pane_top + height);
    for (motion, box_) in s.home.cover_bots.get_mut().iter_mut().zip(s.home.cover_face_boxes) {
        if let (Some(motion), Some(box_)) = (motion, box_) {
            let mut canvas = face_box(box_.width);
            canvas.left += box_.x;
            canvas.top += box_.y - BOT_AVATAR_RISE * box_.width;
            if canvas.top + canvas.height >= pane_top && canvas.top <= pane_bottom {
                let pull = s.home.cover_pointer_at.map(|[x, y]| pointer_pull(canvas, x, y));
                motion.step(elapsed, pull);
            }
        }
    }
    changed
}

/// Puts the sleeper's z's where `lcCoverZzz` has them on the cover's clock
/// at every paint, including other owners' frames. The cover's shared
/// paint wake provides the same nominal 30Hz it had before.
fn step_zzz(s: &mut State, now: f64, _tx: &mut Tx) {
    use locust_core::home_cover::zzz_frame;
    // The z's are drawn only over a ready cover's sleeper (`asleep` in `cover`): while the cover lights, nothing moves.
    if s.home.cover_sleeper.awake || !cover_ready(s) {
        s.home.cover_zzz.since = None;
        return;
    }
    let elapsed = s.home.cover_clock.elapsed(now);
    let age = elapsed - *s.home.cover_zzz.since.get_or_insert(elapsed);
    let k = cover_placed(s).0.drawn;
    let reduced = s.reduced_motion.get();
    for i in 0..3 {
        let z = zzz_frame(i, age, reduced);
        s.home.cover_zzz.opacity[i].set(z.opacity as f32);
        s.home.cover_zzz.offset[i].set([(z.dx * k) as f32, (z.dy * k) as f32]);
    }
}

/// What one bot on the cover was drawn as, for the window's own tests (HomeCover's `data-*` attributes).
#[cfg(test)]
#[derive(Clone, Debug, PartialEq)]
pub(super) struct CoverDrawn {
    pub key: &'static str,
    pub bot: &'static str,
    pub hue: Option<&'static str>,
    pub state: &'static str,
    pub beat: &'static str,
    pub eyes: Option<[String; 2]>,
    pub screen: bool,
    pub pose: locust_core::bot_rig::BotAvatarPose,
    pub tone: locust_core::bot_spec::Phosphor,
    pub floating: bool,
    pub zzz: bool,
    pub face_paint: rune::Shape,
}

/// What the cover's lockup was set in, for the window's own tests (shell.css's `.lc-lockup__*` rules).
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct LockupDrawn {
    pub name: Option<rune::TextStyle>,
    pub claim: Option<rune::TextStyle>,
    pub scan: Option<Color>,
    pub sweep: Option<Color>,
}

#[cfg(test)]
thread_local! {
    pub(super) static DRAWN_LOCKUP: std::cell::Cell<LockupDrawn> = const { std::cell::Cell::new(LockupDrawn { name: None, claim: None, scan: None, sweep: None }) };
}

#[cfg(test)]
thread_local! {
    pub(super) static DRAWN_COVER: std::cell::RefCell<Vec<CoverDrawn>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The sleeper's z's (`.lc-cover__zzz`, shell.css:5183-5234 at 3f8b2e0b2): a box `right:-4%; top:6%`, 34% by 40% of
/// the face, its three z's standing on its bottom-left corner at 12, 15 and 18 cover pixels in mono 700 cyan, each with
/// its own glow (`text-shadow: 0 0 6k`). Where each one is on its rise is the poll's (`poll_cover`), set on live values
/// from the cover's clock, so the z's move with no rebuild and hold with it when the cover rests.
fn cover_zzz(s: &State, size: f32, k: f32) -> El {
    use locust_core::home_cover::ZZZ_SIZES;
    let ink = crate::look::bots::color_from_css("hsl(190, 100%, 80%)", 1.0);
    let glow = crate::look::bots::color_from_css("hsla(192, 100%, 58%, 0.75)", 0.75);
    let (w, h) = (0.34 * size, 0.40 * size);
    let mut zzz = col().absolute(size + 0.04 * size - w, 0.06 * size).w(w).h(h).key("home-cover-zzz").a11y_hidden();
    for (i, px) in ZZZ_SIZES.iter().enumerate() {
        let px = *px as f32 * k;
        let z = |color: Color| {
            text("z")
                .font(type_::cover_zzz(px))
                .color(color)
                .absolute(0.0, h - px)
                .live_offset(&s.home.cover_zzz.offset[i])
                .live_opacity(&s.home.cover_zzz.opacity[i])
        };
        // The glow: the same z in `hsla(192, 100%, 58%, .75)`, blurred by half the 6k radius (CSS blur is 2 sigma).
        zzz = zzz.child(z(glow).blur(3.0 * k).key(format!("home-cover-z-{i}-glow"))).child(z(ink).key(format!("home-cover-z-{i}")));
    }
    zzz
}

/// HomeCover.tsx, drawn to the column: the boot screen's bezel and glass, the lockup and the claim on the glass under
/// its scanlines, and the three standing on its top edge, each playing its part. Everything is placed on the cover's
/// own grid and drawn at the card's width's scale, grown into the room Home measured (`home_cover::cover_place`).
fn cover(s: &State, l: &crate::look::controls::Look, status: Option<String>) -> El {
    use locust_core::cover_script::{self as script, CoverBeat};
    use locust_core::home_cover::{claim_size, CoverPart, COVER_CAST};
    let (at, fit) = cover_placed(s);
    let k = at.drawn as f32;
    let ready = cover_ready(s);
    let playing = cover_playing(s);
    // HomeCover's rest (`is-paused`, `is-resting`): a cover that is on but not playing holds its motion.
    let resting = ready && !playing;
    let still = !ready || s.reduced_motion.get();
    let now = cover_now();
    let elapsed = s.home.cover_clock.elapsed(now);
    // The lighting's frame, which the poll keeps only while the plan lights: reduced motion and Off draw none, so the
    // lockup is the still, lit one.
    let lighting = lockup_frame(s.home.cover_power_frame.filter(|_| ready));
    let (worker, thinker, _) = script::cover_beats(elapsed);
    s.home.cover_last_beats.set(Some((worker.name, thinker.name)));
    let beat_of = |part: CoverPart| -> CoverBeat {
        match part {
            CoverPart::Worker if still => script::STILL_WORKER,
            CoverPart::Worker => worker,
            CoverPart::Thinker if still => script::STILL_THINKER,
            CoverPart::Thinker => thinker,
            // The sleeper wakes when a pointer comes near (`hopper_wakes`) and watches until it dozes off again.
            CoverPart::Sleeper if !s.home.cover_sleeper.awake => script::SLEEPING,
            CoverPart::Sleeper if s.home.cover_pleased_at.is_some_and(|at| now - at < script::PLEASED.seconds) => script::PLEASED,
            CoverPart::Sleeper => script::WATCHING,
        }
    };

    let ink = l.c("boot-ink");
    let line = status.clone().unwrap_or_else(|| COVER_CLAIM.to_owned());
    let mark_w = 100.0 * k;
    let mark_h = mark_w * 176.39 / 306.89;
    let name_size = 48.0 * k;
    let m = at.machine;
    // The claim on the glass at its floor size, its spacing taken in to sit inside a clean margin, and stepping aside
    // only when even the tightest spacing would not (`home_cover::claim_tracking`). Measured as it will be set, with the
    // window's own fonts, so it never runs into the bezel as Electron's stale measure lets it.
    // Both borders occupy layout room, including the short-window transform (shell.css:5102–5127,23978–23985).
    let rim = fit as f32;
    let bezel_inset = 9.0 * k + rim;
    let glass_w = m.width as f32 - 2.0 * bezel_inset;
    let glass_h = m.height as f32 - 2.0 * bezel_inset;
    let tube_w = glass_w - 2.0 * rim;
    let tube_h = glass_h - 2.0 * rim;
    let power_paint = lighting.map(|lit| {
        let paint = &s.home.cover_power_paint;
        paint.sweep_size.set([glass_w, 0.46 * glass_h]);
        paint.publish(lit);
        paint
    });
    #[cfg(test)]
    let power_paint = power_paint.filter(|_| !COVER_STATIC_LIGHTING.with(std::cell::Cell::get));
    // The 10.5 floor is the stylesheet's, and the scale takes it down with the rest.
    let claim_px = (claim_size(at.drawn / fit) * fit) as f32;
    let shout = line.to_uppercase();
    let claim_at = |em: f64| rune::TextStyle::new(claim_px, 400.0).mono().tracking(em as f32 * claim_px);
    let room = f64::from(tube_w) - 2.0 * locust_core::home_cover::CLAIM_INSET * at.drawn;
    let tracking = locust_core::home_cover::claim_tracking(
        f64::from(rune::text::measure(&shout, &[], claim_at(locust_core::home_cover::CLAIM_TRACKING), None).0),
        f64::from(rune::text::measure(&shout, &[], claim_at(0.0), None).0),
        room,
    );
    let claim_fits = tracking.is_some();
    let claim_style = claim_at(tracking.unwrap_or(locust_core::home_cover::CLAIM_TRACKING));
    #[cfg(test)]
    DRAWN_LOCKUP.with(|d| d.set(LockupDrawn { name: Some(lockup_name(name_size)), claim: Some(claim_style), scan: None, sweep: None }));
    let mut claim = text(shout)
        .font(claim_style)
        .color(if claim_fits { l.c("boot-ink-muted") } else { l.c("boot-ink-muted").alpha(0.0) })
        .key("home-cover-line");
    if !claim_fits {
        claim = claim.absolute(0.0, 0.0);
    }
    // The traced mark beside the name in live type, set as the cover sets it: Figtree 700 capitals at the title
    // tracking, the trailing tracking taken back so the lockup ends on the T (`.lc-lockup__name`).
    let lockup = |ink| row()
        .gap(18.0 * k)
        .center_y()
        .child(rune::icon(&crate::look::icons::LOCUST_MARK, mark_w).color(ink).my(-(mark_w - mark_h) / 2.0).a11y_hidden())
        .child(
            text("LOCUST")
                .font(lockup_name(name_size))
                .color(ink)
                .mr(-0.14 * name_size)
                .a11y_hidden(),
        );
    let frame = lighting.unwrap_or(crate::look::lockup::STILL);
    // One image named Locust; the mark, the name and the lit copy inside it are hidden from a screen reader.
    let mut lockup_layer = col()
        .opacity(frame.ink)
        .instant_changes()
        .role("img")
        .label("Locust")
        .key("home-cover-lockup-img")
        .child(lockup(ink).key("home-cover-lockup"));
    if let Some(lit) = lighting {
        // The tube catches in the lime, holds, then cools back to the glass's ink (`.lc-lockup__lit`).
        let mut glow = lockup(l.c("lime"))
            .absolute(0.0, 0.0)
            .shadow(0.0, 24.0, l.c("boot-glow-soft"))
            .opacity(lit.lit)
            .transition(rune::Transition::none())
            .key(format!("home-cover-power-{}", s.home.cover_replays))
            .a11y_hidden();
        if let Some(paint) = power_paint {
            lockup_layer = lockup_layer.live_opacity(&paint.ink);
            glow = glow.live_opacity(&paint.lit);
        }
        lockup_layer = lockup_layer.child(glow);
    }
    let screen = col().center().gap(16.0 * k).child(lockup_layer).child(claim);
    // `.lc-cover__scan` (shell.css:5131–5142 at 3f8b2e0b2): boot-scan from 0 to 1px, clear through 3px,
    // over both the lockup and the claim. It is drawn after them, as the CSS z-index requires.
    let scan = rune::canvas({
        let (w, h) = (tube_w, tube_h);
        let mut shape = rune::Shape::new().view_box(w, h);
        let ink = l.c("boot-scan");
        let mut y = 0.0;
        while y < h {
            shape = shape.fill(vec![[0.0, y], [w, y], [w, y + rim], [0.0, y + rim]], ink);
            y += 3.0 * rim;
        }
        #[cfg(test)]
        DRAWN_COVER_SCAN.with(|drawn| drawn.replace(Some(([w, h], shape.clone()))));
        shape
    })
    // CSS absolute inset:0 is inside the glass's 1px cold border, not at its outer edge.
    .pin(Some(rim), Some(rim), Some(rim), Some(rim))
    .key("home-cover-scan")
    .a11y_hidden();
    // `.lc-cover__glass` (shell.css:5112 at 3f8b2e0b2): a radial tube, 130% by 100% of the glass, centred at 50% 40%,
    // hot to mid at 58% to cold at the edge; inside it a 1px glow-soft ring and a cold 14px shadow 2px down.
    let glass = col()
        .w_full()
        .h_full()
        .center()
        .radius(crate::look::shape::HOME_PANEL_COVER_GLASS * k)
        .fill(l.c("boot-screen-mid"))
        .radial_gradient(
            [(rim + 0.5 * tube_w) / glass_w, (rim + 0.4 * tube_h) / glass_h],
            [1.3 * tube_w, tube_h],
            [(0.0, l.c("boot-screen-hot")), (0.58, l.c("boot-screen-mid")), (1.0, l.c("boot-screen-cold"))],
        )
        .border(rim, l.c("boot-screen-cold"))
        .box_shadow(rune::Shadow { spread: rim, color: l.c("boot-glow-soft"), inset: true, ..rune::Shadow::default() })
        .box_shadow(rune::Shadow { y: 2.0 * rim, blur: 14.0 * rim, color: l.c("boot-screen-cold"), inset: true, ..rune::Shadow::default() })
        .clip_rounded(crate::look::shape::HOME_PANEL_COVER_HOME_COVER_GLASS * k)
        .key("home-cover-glass")
        .on_press_tx(|s: &mut State, tx: &mut Tx| {
            let now = cover_now();
            if cover_ready(s)
                && locust_core::home_cover::replays_on_ask(cover_lighting(s), s.home.cover_lit_count)
                && cover_lighting_now(s, now).is_none()
            {
                s.home.cover_lit_count += 1;
                s.home.cover_replays += 1;
                light_cover(s, crate::look::lockup::Lighting::Power, now);
                tx.wake_after(Duration::ZERO);
            }
        })
        .child(screen)
        .child(scan)
        .children(lighting.map(|lit| lockup_tube(l, lit, glass_w, glass_h, power_paint)));
    let machine = col()
        .absolute(m.x as f32, m.y as f32)
        .w(m.width as f32)
        .h(m.height as f32)
        .padding(bezel_inset)
        .radius(crate::look::shape::HOME_PANEL_COVER_MACHINE * k)
        // `.lc-cover__machine` (shell.css:5102 at 3f8b2e0b2): the bezel lit from the top, `linear-gradient(170deg,
        // --lc-boot-bezel-hi 8%, --lc-boot-bezel-lo 100%)`, standing off the page on `--lc-shadow-window`.
        .fill(l.c("boot-bezel-hi"))
        .linear_gradient(170f32.to_radians(), [(0.08, l.c("boot-bezel-hi")), (1.0, l.c("boot-bezel-lo"))])
        .border(rim, l.c("border-hairline"))
        .key("home-cover-machine")
        .child(glass)
        .role("img")
        .label(format!("Locust. {line}"));
    let machine = l.t.shadows("shadow-window").into_iter().fold(machine, El::box_shadow);

    // The beam travels round the machine while the agents are being found, and goes out when they answer.
    let beam = cover_beam(m, k, !ready && !s.reduced_motion.get());
    let mut card = col()
        .w_full()
        .h(at.height as f32)
        .mt(at.reach as f32)
        .key("home-cover")
        .on_intersection(|s: &mut State, on, tx| {
            if s.home.cover_on_screen.replace(on) != Some(on) {
                tx.paint_after(Duration::ZERO);
            }
            tx.live_only();
        })
        .on_layout_tx(|s: &mut State, [_, _, w, _], tx| {
            let w = f64::from(w);
            if s.home.fit.card_width == Some(w) {
                tx.live_only();
                return;
            }
            s.home.fit.card_width = Some(w);
            s.home.fit.decide();
        })
        .child(beam)
        .child(machine);
    #[cfg(test)]
    DRAWN_COVER.with(|d| d.borrow_mut().clear());
    for (index, (mate, place)) in COVER_CAST.iter().zip(at.faces).enumerate() {
        let beat = beat_of(mate.part);
        let size = place.width as f32;
        let sleeper = mate.part == CoverPart::Sleeper;
        let state = if ready && !(sleeper && s.home.cover_sleeper.awake) { mate.state } else { "default" };
        let pose_state = locust_core::bot_rig::BotAvatarState::from_str(state);
        let outline = locust_core::bot_spec::outline_of(mate.bot);
        // HomeCover asks for screens. Bot.tsx gives that choice to Terminal faces, except on a built-in screen.
        let screen = outline.screen || s.settings_panel.settings.terminal_faces;
        let eyes = screen.then(|| beat.eyes.unwrap_or(locust_core::bot_rig::SCREEN_RESTING_EYES).map(str::to_owned));
        let seed = 0.2 + index as f64 * 0.3;
        let mut motions = s.home.cover_bots.borrow_mut();
        let held = &mut motions[index];
        if !held.as_ref().is_some_and(|motion| motion.matches(screen, s.settings_panel.settings.plush, still, size)) {
            let snap = crate::look::bot_stage::BotSnapshot {
                pose: locust_core::bot_rig::BotAvatarSim::new(seed, pose_state).pose,
                eyes: eyes.clone(),
                tone: beat.phosphor,
                flash: None,
                flash_progress: 1.0,
                power_on: None,
                shut: 0.0,
                lag_y: 0.0,
                screen,
                plush: s.settings_panel.settings.plush,
                s_seconds: 0.0,
            };
            let mut next = crate::look::cover_bots::CoverBotMotion::new(seed, outline.turn, pose_state, snap, elapsed, still, size);
            if let Some(old) = held.take() {
                next.adopt(*old);
            }
            *held = Some(Box::new(next));
        }
        let motion = held.as_mut().expect("the cover bot has a rig");
        motion.ask(pose_state, beat, locust_core::bot_rig::ShownFace { pair: eyes.clone(), tone: beat.phosphor, key: None }, playing, elapsed);
        let face = if screen { locust_core::bot_spec::BotFace::Eyes } else { outline.face };
        let (body, live, rect, _shape) = motion.paint(crate::look::bot_stage::FaceDrawing::Bot {
            shape: mate.bot.to_owned(), face, hue: mate.hue.unwrap_or("").to_owned(), size, light_theme: !l.k.dark,
            presence: None, ring: false,
        });
        #[cfg(test)]
        COVER_LIT_BODIES.with(|d| d.borrow_mut().push((mate.key, motion.snapshot().plush)));
        #[cfg(test)]
        COVER_FACE_SHAPES.with(|d| d.borrow_mut().push((mate.key, _shape == crate::look::bots::draw_bot_face_shape(&crate::look::bots::BotDrawSpec {
            shape: mate.bot, face, hue: mate.hue.unwrap_or(""), size, light_theme: !l.k.dark, presence: None, ring: false,
            snap: motion.snapshot(),
        }))));
        let beat_name = if ready { beat.name } else { "still" };
        let floating = ready && mate.floats;
        // React keeps the floating canvas keyed "bot" through its part. Keep the same node and CSS phase.
        let bot_key = if floating { script::STILL_THINKER.name } else { beat_name };
        let mut bot = crate::look::bots::bot_body::lit_bot_rolled(&body, &rect, rune::canvas_live(&live).size(size, size), size)
            .key(format!("home-cover-bot-{}-{bot_key}", mate.key))
            .transition(rune::Transition::none()) // The float may already be paused.
            .instant_changes()
            .a11y_hidden();
        if floating && !s.reduced_motion.get() {
            bot = bot.looping(crate::look::cover_bots::ghost_float())
                .time_scale(if resting { 0.0 } else { 1.0 });
        }
        let asleep = ready && sleeper && !s.home.cover_sleeper.awake;
        let mut slot = col().absolute(place.x as f32, place.y as f32).w(size).h(size).key(format!("home-cover-face-{}", mate.key)).child(bot);
        slot = slot.on_layout_tx(move |s: &mut State, rect, tx| {
            let [x, y, width, height] = rect.map(f64::from);
            let box_ = locust_core::home_cover::CoverBox { x, y, width, height };
            s.home.cover_face_boxes[index] = Some(box_);
            if sleeper {
                s.home.cover_sleeper_box = Some(box_);
            }
            tx.live_only();
        });
        if ready && (!sleeper || s.home.cover_sleeper.awake) {
            slot = slot.on_press_tx(move |s: &mut State, tx: &mut Tx| {
                if !workroom_home(s)
                    || !cover_ready(s) || (sleeper && !s.home.cover_sleeper.awake)
                {
                    tx.live_only();
                    return;
                }
                if let Some(motion) = s.home.cover_bots.get_mut()[index].as_mut() {
                    motion.poke();
                }
                if sleeper {
                    s.home.cover_pleased_at = Some(cover_now());
                    tx.wake_after(Duration::from_secs_f64(locust_core::cover_script::PLEASED.seconds));
                }
            });
        }
        if asleep {
            slot = slot.child(cover_zzz(s, size, k));
        }
        #[cfg(test)]
        DRAWN_COVER.with(|d| d.borrow_mut().push(CoverDrawn {
            key: mate.key, bot: mate.bot, hue: mate.hue, state: if ready { state } else { "still" }, beat: beat_name, eyes, screen, pose: motion.snapshot().pose, tone: beat.phosphor, floating, zzz: asleep, face_paint: _shape,
        }));
        card = card.child(slot);
    }
    // The parts' clock: an empty mark keyed by the beats and whether the cover plays. Each new key is laid out once,
    // and that is where the clock is started or held and the one wake is asked for, at the next change of beat. The
    // cover is drawn again only then, never on a tick.
    let clock_key = format!("home-cover-clock-{playing}-{}-{}", worker.name, thinker.name);
    card.child(
        row()
            .absolute(0.0, 0.0)
            .w(0.0)
            .h(0.0)
            .key(clock_key)
            .a11y_hidden()
            .on_layout_tx(move |s: &mut State, _, tx| {
                // The exiting pane may still get layout while its replacement is on screen.
                // Do not restart the unmounted canvas clock (the-home-cover-rests-after-inactivity.test.ts:120).
                if !workroom_home(s) {
                    return;
                }
                let now = cover_now();
                let playing = cover_playing(s);
                s.home.cover_clock.set_playing(playing, now);
                if playing {
                    let (_, _, left) = locust_core::cover_script::cover_beats(s.home.cover_clock.elapsed(now));
                    tx.wake_after(std::time::Duration::from_secs_f64(left + crate::look::motion::HOME_COVER_BEAT_WAKE_PAD_SECONDS));
                }
            }),
    )
}

/// The quiet mono beam round the machine (HomeCover's `<Beam active={!ready}>`, `.lc-coverbeam__light`): a light that
/// travels the machine's edge once every 4 s while it is `active`. Drawn behind the machine, 1.5px larger, so only its
/// rim shows; the turn is the renderer's own loop, so it costs no view. Inactive, the wrapper stays and the light is gone.
fn cover_beam(m: locust_core::home_cover::CoverBox, k: f32, active: bool) -> El {
    const RIM: f32 = 1.5;
    let (w, h) = (m.width as f32 + 2.0 * RIM, m.height as f32 + 2.0 * RIM);
    let radius = 18.0 * k + RIM;
    let mut beam = col()
        .absolute(m.x as f32 - RIM, m.y as f32 - RIM)
        .w(w)
        .h(h)
        .radius(radius)
        .clip_rounded(radius)
        .key("home-cover-beam")
        .a11y_hidden();
    if active {
        let side = 2.0 * w;
        beam = beam.child(
            rune::canvas(beam_light(side))
                .size(side, side)
                .absolute((w - side) / 2.0, (h - side) / 2.0)
                .looping(rune::LoopSpec::rotation(crate::look::motion::HOME_COVER_SPINNER_TURN_SECONDS).max_fps(crate::look::motion::SLOW_LOOP_FPS))
                .key("home-cover-beam-light"),
        );
    }
    beam
}

/// The light's conic gradient at the beam's strength (0.85): clear to 54% of the turn, white at 0.08, 0.45 and 0.75 by
/// 60, 66 and 70%, clear again by 78%.
fn beam_light(side: f32) -> rune::Shape {
    const STOPS: [(f32, f32); 5] = [(0.54, 0.0), (0.60, 0.08), (0.66, 0.45), (0.70, 0.75), (0.78, 0.0)];
    let alpha_at = |at: f32| {
        STOPS.windows(2).find(|w| at <= w[1].0).map_or(0.0, |w| w[0].1 + (w[1].1 - w[0].1) * (at - w[0].0) / (w[1].0 - w[0].0))
    };
    let (c, r) = (side / 2.0, side * 0.75);
    // 0 is straight up, clockwise, as CSS's `from 0deg` is.
    let point = |turn: f32| {
        let a = turn * std::f32::consts::TAU;
        [c + r * a.sin(), c - r * a.cos()]
    };
    let mut shape = rune::Shape::new().view_box(side, side);
    const STEPS: usize = 48;
    for i in 0..STEPS {
        let a0 = 0.54 + 0.24 * i as f32 / STEPS as f32;
        let a1 = 0.54 + 0.24 * (i + 1) as f32 / STEPS as f32;
        let alpha = alpha_at((a0 + a1) / 2.0) * 0.85;
        shape = shape.fill(vec![[c, c], point(a0), point(a1)], rune::Color::WHITE.alpha(alpha));
    }
    shape
}

/// The name's type on the cover: Figtree 700 at 48 on the cover's grid, capitals at the title tracking.
fn lockup_name(size: f32) -> rune::TextStyle {
    rune::TextStyle::new(size, 700.0).tracking(0.14 * size).lh(size)
}

/// The boot screen's tube laid over the glass while the lockup lights: its scanlines, and one sweep down it
/// (`.lc-lockup__tube`, `__scan`, `__sweep`). Drawn only while a lighting plays.
fn lockup_tube(l: &crate::look::controls::Look, lit: crate::look::lockup::LockupFrame, w: f32, h: f32, paint: Option<&CoverPowerPaint>) -> El {
    let scan_ink = l.c("boot-scan");
    let scan = rune::canvas({
        let mut shape = rune::Shape::new().view_box(w, h);
        let mut y = 0.0;
        while y < h {
            shape = shape.fill(vec![[0.0, y], [w, y], [w, y + 1.0], [0.0, y + 1.0]], scan_ink);
            y += 3.0;
        }
        shape
    })
    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
    .key("home-cover-lockup-scan");
    let sweep_h = 0.46 * h;
    let glow = l.c("boot-glow-soft");
    #[cfg(test)]
    DRAWN_LOCKUP.with(|d| d.set(LockupDrawn { scan: Some(scan_ink), sweep: Some(glow), ..d.get() }));
    let mut sweep = col()
        .absolute(0.0, lit.sweep * sweep_h)
        .w(w)
        .h(sweep_h)
        .linear_gradient(std::f32::consts::PI, [(0.0, glow.alpha(0.0)), (0.5, glow), (1.0, glow.alpha(0.0))])
        .key("home-cover-lockup-sweep");
    let mut tube = col()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .opacity(lit.tube)
        .instant_changes()
        .transition(rune::Transition::none())
        .key("home-cover-lockup-tube")
        .a11y_hidden();
    if let Some(paint) = paint {
        sweep = sweep.live_rect(&paint.sweep);
        tube = tube.live_opacity(&paint.tube);
    }
    tube.child(scan).child(sweep)
}

/// Use the latest discovery answer without turning a pending probe into a sign-in wall.
pub(super) fn runtime_blocked_label(s: &State, runtime: Option<&str>) -> Option<&'static str> {
    if let Some(agents) = &s.settings_panel.agents {
        return locust_core::teammate_reach::blocked_label(
            runtime.and_then(|id| agents.iter().find(|a| a.id == id)),
            locust_core::teammate_reach::runtime_reach(agents, true),
        );
    }
    // Before richer discovery answers, keep the boot sweep's proven outcomes only.
    s.home.boot.probes.iter().find(|p| Some(p.id.as_str()) == runtime)
        .and_then(|p| match p.outcome { Some("missing") => Some("AI agent not installed"), Some("needs-signin") => Some("Sign-in needed"), _ => None })
}

#[derive(Default)]
struct RuntimeChoice<'a> {
    running: Option<&'a ledger::Summary>,
    named: Option<&'a ledger::Summary>,
}

impl<'a> RuntimeChoice<'a> {
    fn record(&mut self, mission: &'a ledger::Summary) {
        fn prefers(mission: &ledger::Summary, previous: Option<&ledger::Summary>) -> bool {
            previous.is_none_or(|prev| mission.updated > prev.updated
                || (mission.updated == prev.updated && mission.mission_id < prev.mission_id))
        }
        if mission.running && prefers(mission, self.running) {
            self.running = Some(mission);
        }
        if !mission.runtime.is_empty() && prefers(mission, self.named) {
            self.named = Some(mission);
        }
    }

    fn resolve(&self, route: Option<&'a str>) -> Option<&'a str> {
        self.running.filter(|m| !m.runtime.is_empty()).or(self.named)
            .map(|m| m.runtime.as_str())
            .or(route)
    }
}

#[cfg(test)]
thread_local! {
    static HOME_SUMMARY_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn summaries_for_runtime(s: &State) -> impl Iterator<Item = &ledger::Summary> {
    let summaries = s.ledger_summaries.values();
    #[cfg(test)]
    let summaries = summaries.inspect(|_| HOME_SUMMARY_VISITS.with(|n| n.set(n.get() + 1)));
    summaries
}

#[derive(Default)]
struct TeammateWork<'a> {
    runtime: RuntimeChoice<'a>,
    last_worked: Option<&'a str>,
}

/// One projection shared by the cover caption and all the cards on this build.
fn home_teammate_work(s: &State) -> HashMap<&str, TeammateWork<'_>> {
    let mut work: HashMap<_, TeammateWork<'_>> =
        s.teammates.iter().map(|mate| (mate.id.as_str(), TeammateWork::default())).collect();
    if work.is_empty() {
        return work;
    }
    let owners = &s.people_panel.team["missionOwners"];
    for mission in summaries_for_runtime(s) {
        if let Some(entry) = owners[mission.mission_id.as_str()].as_str().and_then(|id| work.get_mut(id)) {
            entry.runtime.record(mission);
        }
    }
    crate::teammate_faces::visit_last_worked(s, |id| owners[id].as_str(), |owner, at| {
        if let Some(entry) = work.get_mut(owner) {
            entry.last_worked = entry.last_worked.max(Some(at));
        }
    });
    work
}

/// The live mission's runtime, then the newest recorded runtime, then the saved route.
/// Owners come from the cached roster record, so drawing never reads the store.
pub(super) fn runtime_of_teammate<'a>(s: &'a State, id: &str, route: Option<&'a str>) -> Option<&'a str> {
    let owners = &s.people_panel.team["missionOwners"];
    let mut choice = RuntimeChoice::default();
    for mission in summaries_for_runtime(s) {
        if owners[mission.mission_id.as_str()].as_str() == Some(id) {
            choice.record(mission);
        }
    }
    choice.resolve(route)
}

/// The same projected state supplies both roster surfaces and the board group.
pub(super) fn teammate_status(s: &State, id: &str, busy: bool, runtime: Option<&str>, role: &str) -> locust_core::teammate_reach::StatusView {
    teammate_status_for_runtime(s, id, busy, runtime_of_teammate(s, id, runtime), role)
}

fn teammate_status_for_runtime(s: &State, id: &str, busy: bool, runtime: Option<&str>, role: &str) -> locust_core::teammate_reach::StatusView {
    use locust_core::teammate_reach::{Reach, runtime_reach, status_view};
    let owns = |mission: &str| s.people_panel.team["missionOwners"][mission].as_str() == Some(id);
    let approvals = s.home.waiting_for.keys().filter(|key| owns(key)).count();
    let running = busy || s.flight.as_ref().is_some_and(|f| f.teammate_id == id)
        || s.ledger.as_ref().is_some_and(|p| p.header.id == id && p.snapshot.running);
    if let Some(agents) = &s.settings_panel.agents {
        return status_view(runtime.and_then(|id| agents.iter().find(|a| a.id == id)), runtime_reach(agents, true), running, approvals, role);
    }
    let mut view = status_view(None, Reach::default(), running, approvals, role);
    if let Some(label) = runtime_blocked_label(s, runtime) {
        view = locust_core::teammate_reach::StatusView { status: "blocked", label: label.into(), tone: "red", presence: "blocked" };
    }
    view
}
pub(super) fn teammate_status_color(view: &locust_core::teammate_reach::StatusView, p: &Palette) -> Color {
    match view.tone { "red" => p.red, "amber" => p.amber, "live" => p.green, _ => p.muted }
}
/// Use recorded owner ids, never matching a person's display name.
pub(super) fn teammate_section(s: &State, id: &str, busy: bool, runtime: Option<&str>) -> crate::team_board::Section {
    use crate::team_board::{Status, board_section_of};
    let view = teammate_status(s, id, busy, runtime, "");
    board_section_of(Some(match view.status { "approval-needed" => Status::ApprovalNeeded, "blocked" => Status::Blocked,
        "working" => Status::Working, _ => Status::Idle }), s.home.teammates_unseen.contains(id))
}

/// FirstLaunch.tsx's `lc-intro`: one line under the machine, centred on it (Colin, 2026-09-24: "text is way off
/// center"), for a first run only, which lasts until the first conversation. Said once discovery has answered. Its
/// second sentence is a promise about OpenCode's price list, withdrawn only on evidence (`free_start_still_free`).
fn intro_line(s: &State) -> Option<String> {
    let found = s.settings_panel.agents.as_ref()?;
    if !(s.teammates.is_empty() || s.recent.is_empty()) {
        return None;
    }
    let opencode_ready = found.iter().any(|f| f.id == locust_core::agents::FREE_START_RUNTIME && f.status == locust_core::agents::Probe::Ready);
    let listed = s.models.values().flatten().filter(|a| a.runtime == locust_core::agents::FREE_START_RUNTIME).flat_map(|a| a.models.iter().map(|m| m.id.as_str()));
    Some(match locust_core::home_order::free_start_still_free(opencode_ready, listed) {
        locust_core::home_order::FreeStart::No => boot_view::INTRO,
        _ => boot_view::INTRO_WITH_FREE,
    }.to_owned())
}

fn home_free_choice(s: &State) -> Option<(String, String)> {
    use locust_core::{agents, connectors_off, home_order};
    let runtime = agents::FREE_START_RUNTIME;
    let target = composer_target(s)?;
    if target.page != crate::pages::Page::Home
        || target.pick(s).and_then(|p| p.runtime.as_deref()).or(target.teammate.runtime.as_deref())
            .unwrap_or_else(|| default_composer_runtime(s)) == runtime
    {
        return None;
    }
    let catalogue = s.models.get(&target.teammate.id).or_else(|| s.models.get(CARRY_TARGET))?;
    let entries = &catalogue.iter().find(|agent| agent.runtime == runtime)?.models;
    let ready = s.settings_panel.agents.as_ref()?.iter().any(|f| f.id == runtime && agents::connected(f));
    if home_order::free_start_still_free(ready, entries.iter().map(|m| m.id.as_str())) != home_order::FreeStart::Yes {
        return None;
    }
    let now = s.scene_live_now_ms.unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
    let history: Vec<_> = s.ledger_summaries.values().filter_map(connectors_off::RetiredMission::from_summary).collect();
    let down = connectors_off::down_free_models(&history, now);
    let answered = crate::thread_view::free_models_answered_here(s);
    let model = connectors_off::free_start_model(runtime, entries, &answered, &down)?;
    Some((target.teammate.id.clone(), model))
}

fn use_home_free_choice(s: &mut State, drawn: &(String, String)) {
    if intro_line(s).is_some() && home_free_choice(s).as_ref() == Some(drawn) {
        pick_composer_model(s, &drawn.0, TurnPick {
            model: drawn.1.clone(), effort: None,
            runtime: Some(locust_core::agents::FREE_START_RUNTIME.into()), account: Some(None),
        });
    }
}

fn home_intro(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    let mut words = intro_line(s)?;
    let link = home_free_choice(s);
    const FREE: &str = "Use a free model"; // FirstLaunch.tsx:947–953.
    if link.is_some() {
        words.push(' ');
        words.push_str(FREE);
    }
    // Read the resulting .lc-empty p cascade (shell.css:5776–5781,6427–6435):
    // its 13px muted pretty-wrap wins, while the centered 66ch measure and 1.7 leading remain.
    let style = type_::BODY.lh(type_::BODY.size * type_::INTRO_LEADING);
    let range = words.len().saturating_sub(FREE.len())..words.len();
    let mut caption = text(words).font(style).color(l.c("text-muted")).pretty_lines()
        .max_w(rune::text::advance("0", style) * 66.0).shrink().align(Align::Center).key("home-intro");
    if let Some(drawn) = link {
        // shell.css:4029–4037. This is a button in the prose, not an outbound link.
        let ink = l.c("lime");
        caption = caption
            .spans(vec![rune::Span::new(range.start, range.end).color(ink).underline(ink)])
            .link(rune::Link::new(range, FREE).role("button"))
            .on_link(move |s: &mut State, name, _| {
                if name == FREE { use_home_free_choice(s, &drawn); }
            });
    }
    Some(row().w_full().justify_center().child(caption))
}

fn home_discovery_claim(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    // FirstLaunch.tsx:891–897. A failed first discovery is different from a pending
    // discovery. A later failure keeps the last true list, so no claim replaces it.
    s.settings_panel.agents.is_none().then(|| {
        let words = if s.settings_panel.agents_discovery_error {
            "Locust could not look for AI agents — nothing of yours was read"
        } else {
            "looking for the AI agents on this machine"
        };
        row().w_full().justify_center().child(text(words)
            .font(type_::HOME_DISCOVERY_CLAIM).color(l.c("text-muted")).pretty_lines()
            .align(Align::Center).shrink().key("home-discovery-claim"))
    })
}

/// `waitingLine` for the card a teammate's conversation waits on (`home_team_state::waiting_line`): the question as
/// asked, the command it wants to run, or the approval it asks for. Owners are recorded ids, never names.
fn waiting_line_for(s: &State, teammate: &str) -> Option<String> {
    use locust_core::home_team_state::{Waiting, waiting_line};
    let owners = &s.people_panel.team["missionOwners"];
    let (mission, ask) = s.home.asks.iter().filter(|(m, _)| owners[m.as_str()].as_str() == Some(teammate)).min_by_key(|(_, a)| a.shown)?;
    let summary = s.home.waiting_for.get(mission).map(String::as_str).unwrap_or_default();
    waiting_line(match ask.kind.as_str() {
        "question" => Waiting::Approval { what: summary, asking: true, command: false },
        "command" => Waiting::Approval { what: ask.command.as_deref().unwrap_or(summary), asking: false, command: true },
        _ => Waiting::Approval { what: summary, asking: false, command: false },
    })
}

/// App.tsx:10098–10102: the active run's own held action, not a
/// generic working badge or Missions' formatted register/label/detail.
fn live_line_for(s: &State, teammate: &str) -> Option<String> {
    s.seen_live.iter()
        .filter(|mission| {
            s.mission_owners.get(mission.as_str()).map(String::as_str)
                .or_else(|| s.people_panel.team["missionOwners"][mission.as_str()].as_str()) == Some(teammate)
        })
        .find_map(|mission| crate::missions_screen::held_live_action(s, mission))
        .flatten()
        .map(str::to_owned)
}

/// When a teammate last worked: the newest conversation recorded as theirs (by owner id), or, newer still, the newest
/// event of a run of theirs the window watched end (a-teammate-who-just-finished-last-worked-just-now).
#[cfg(test)]
pub(super) fn last_worked_at(s: &State, teammate: &str) -> Option<String> {
    home_teammate_work(s).get(teammate)?.last_worked.map(str::to_owned)
}

/// Home's AI agents: the whole list, or, once they are all ready (`agents_fold`), one line -- "Connected accounts",
/// how many are ready, their marks and Show all -- so a returning Home fits its team on one screen (FirstLaunch.tsx).
fn home_agents(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let shown = shown_home_agents(s);
    let folded = home_agents_folded(s, &shown);
    let head = if folded { folded_home_accounts(s, &l, &shown) } else { crate::agents_section::home_section(s, p) };
    // FirstLaunch.tsx:657–696,701–864: usage belongs to the accounts block, not to the team.
    col().key("home-agents").w_full().gap(if s.home.fit.tight { 2.0 } else { l.t.px("space-2") })
        .child(head).children(crate::usage_line::line(s, &l))
}

fn shown_home_agents(s: &State) -> Vec<&locust_core::agents::Found> {
    use locust_core::agents::{Integration, integration_of};
    s.settings_panel.agents.as_deref().unwrap_or_default().iter()
        .filter(|f| integration_of(&f.id) != Integration::Planned).collect()
}

fn home_agents_folded(s: &State, shown: &[&locust_core::agents::Found]) -> bool {
    let rows = shown.iter().map(|f| locust_core::home_order::AgentRow {
        installed: f.installed,
        ready: locust_core::agents::connected(f),
        checking: f.checking && !s.settings_panel.agents_gave_up,
    }).collect::<Vec<_>>();
    !s.agents_install_job.is_pending()
        && locust_core::home_order::agents_fold(&rows, s.teammates.len(), s.home.agents_open)
}

fn home_starters_shown(s: &State) -> bool {
    // FirstLaunch.tsx:646–652,871–873. The same decision folds accounts and mounts starters.
    workroom_home(s) && home_agents_folded(s, &shown_home_agents(s))
}

fn folded_home_accounts(s: &State, l: &crate::look::controls::Look, shown: &[&locust_core::agents::Found]) -> El {
    use locust_core::agents::connected;
    let ready: Vec<_> = shown.iter().copied().filter(|f| connected(f)).collect();
    let checking: Vec<_> = shown.iter().copied().filter(|f| f.installed && f.checking && !connected(f)).collect();
    let caption = type_::HOME_ACCOUNTS_NOTE;
    // shell.css:6467–6495,6756–6764,23836–23838,26060–26063.
    let mut line = row().key("home-agents-folded").w_full().flex_wrap().gaps(6.0, 9.0)
        .mt(l.t.px("space-2")).pt(if s.home.fit.tight { l.t.px("space-4") } else { l.t.px("space-5") })
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout().center_y()
        .child(text("Connected accounts").font(type_::HOME_SECTION_HEAD.lh(type_::HOME_SECTION_HEAD.size * type_::LEADING))
            .color(l.c("text-secondary")).key("home-agents-title"))
        .child(text(format!("{} ready", ready.len())).font(caption).color(l.c("green-text")).key("home-agents-ready"));
    match checking.as_slice() {
        [] => {}
        [one] => line = line.child(text(format!("· checking {}", one.display_name)).font(caption).color(l.c("text-muted"))),
        many => line = line.child(text(format!("· checking {} more", many.len())).font(caption).color(l.c("text-muted"))),
    }
    let hover = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    let mut marks = row().gap(l.t.px("space-3")).center_y();
    for f in ready {
        // AgentMark.tsx:43–49; shell.css:6791–6808. The glyph is 15 in a grid seat with 3px on each side.
        if let Some(mark) = crate::look::controls::agent_mark(l, &f.id, 15.0, l.c("text-secondary")) {
            let key = format!("home-agents-mark-{}", f.id);
            let over = f.id.clone();
            let focus = f.id.clone();
            let shown = s.home.hovered_agent_mark.as_deref()
                .or(s.home.focused_agent_mark.as_deref()) == Some(f.id.as_str());
            let (said, card) = crate::agent_card_ui::home_mark(s, l, f, &key, shown);
            marks = marks.child(el().padding(3.0).center().child(mark).role("img").label(said)
                .focusable(true).focus_ring(1.5, 0.0, l.c("focus-edge")).radius(l.t.px("radius-control"))
                .hover(l.c("hover-surface")).hover_motion(hover, hover)
                .on_hover_change(move |s: &mut State, inside, _| {
                    if inside { s.home.hovered_agent_mark = Some(over.clone()); }
                    else if s.home.hovered_agent_mark.as_ref() == Some(&over) { s.home.hovered_agent_mark = None; }
                })
                .on_focus_change(move |s: &mut State, within, _| {
                    if within { s.home.focused_agent_mark = Some(focus.clone()); }
                    else if s.home.focused_agent_mark.as_ref() == Some(&focus) { s.home.focused_agent_mark = None; }
                })
                .key(key))
                .children(card);
        }
    }
    // shell.css:7029–7044. Show all changes both label ink and background as it eases.
    line.child(marks).children(crate::usage_line::chip(s, l)).child(rune::spacer()).child(
        row().key("home-agents-show-all").role("button").label("Show all").focusable(true)
            .focus_ring(2.0, 2.0, l.c("focus-ring")).radius(l.t.px("radius-control"))
            .px(l.t.px("space-4")).py(3.0)
            .hover(l.c("hover-surface")).hover_group().hover_motion(hover, hover)
            .child(text("Show all").font(type_::BODY).color(l.c("text-secondary")).group_color(l.c("text-primary")))
            .on_press(|s: &mut State| {
                if workroom_home(s) { s.home.agents_open = true; }
            }),
    )
}

pub(super) fn home_folder_strip(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    let (label, lede, missing) = match (&s.home.folder_path, s.home.folder_invented) {
        (None, _) => (NO_FOLDER_CHOSEN, FOLDER_LEDE.to_owned(), true),
        (Some(path), true) => (MADE_FOLDER, folders::made_folder_note(path), false),
        (Some(_), false) => return None,
    };
    // FirstLaunch.tsx:449–460,485–496; shell.css:3423–3463,25913–25953.
    let mut path_line = text(lede).font(type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING))
        .color(l.c("text-primary")).wrap_anywhere().key("home-folder-path");
    if let Some(path) = &s.home.folder_path {
        path_line = path_line.help(path.clone());
    }
    Some(row().key("home-folder-strip").w_full().center_y().gap(l.t.px("space-4"))
        .px(l.t.px("space-4")).py(l.t.px("space-3"))
        .border(1.0, l.c(if missing { "amber-border" } else { "border-card" })).border_layout()
        .radius(l.t.px("radius-card")).fill(l.c(if missing { "amber-tint" } else { "bg-raised" }))
        .child(col().grow(1.0).min_w(0.0).shrink().gap(l.t.px("space-1"))
            .child(text(label).font(type_::GROUP_LABEL.lh(type_::GROUP_LABEL.size * type_::LEADING))
                .color(l.c("text-secondary")).wrap().key("home-folder-label"))
            .child(path_line))
        .child(crate::look::controls::button(l, CHOOSE_FOLDER, crate::look::controls::Tone::Neutral, false)
            .border_layout().key("home-choose-folder").on_press_tx(|s: &mut State, tx: &mut Tx| {
                if workroom_home(s) && (s.home.folder_path.is_none() || s.home.folder_invented) {
                    crate::restored_folders_card::choose_workspace(s, tx);
                }
            })))
}

/// `@media (max-height: 860px)` (shell.css:23992): the window is this tall or less. False before it is measured.
pub(super) fn window_short() -> bool {
    rune::memo::layout_with("app-window", |r| r[3] <= SHORT_WINDOW_HEIGHT).unwrap_or(false)
}

/// A team card's minimum height, vertical padding and left padding (shell.css:7339, the tight rule at 23856 and the
/// short window's at 24007): the tight rule is the more specific, so it keeps its height and padding; the short
/// window's rule still gives the left padding its 12.
pub(super) fn card_box(short: bool, tight: bool) -> (f32, f32, f32) {
    let left = if short { 12.0 } else { 14.0 };
    match (tight, short) {
        (true, _) => (66.0, 8.0, left),
        (false, true) => (0.0, 6.0, left),
        (false, false) => (76.0, 12.0, left),
    }
}

/// What three runs of text can gain on one line by each being rounded up to a whole pixel, at one pixel to the point.
const ROUNDED_UP: f32 = 3.0;

/// A card's lines in a short window sit on `line-height: 1.2` (shell.css:24010), as the card's own text inherits.
fn card_line(style: rune::TextStyle) -> rune::TextStyle {
    if window_short() { style.lh(style.size * 1.2) } else { style }
}

/// The media rule's height and the factor its `--lc-cover-fit` draws the cover at (shell.css:23992-23999).
const SHORT_WINDOW_HEIGHT: f32 = 860.0;
const COVER_FIT: f64 = 0.86;

/// HomeCover measures the integer clientWidth, then rounds the machine and face boxes at the untransformed scale
/// (HomeCover.tsx:435–453,487–495,511–528). The short-window rule scales those already placed boxes around the card's
/// top centre and hands back their unused height (shell.css:23978–23985).
fn cover_placed(s: &State) -> (locust_core::home_cover::CoverPlace, f64) {
    use locust_core::home_cover::{CoverBox, cover_place};
    let width = s.home.fit.card_width.unwrap_or(HOME_COLUMN_FLOOR as f64);
    let at = cover_place(width.round(), s.home.fit.grow.unwrap_or(1.0));
    if !window_short() {
        return (at, 1.0);
    }
    let inset = width * (1.0 - COVER_FIT) / 2.0;
    let fit_box = |b: CoverBox| CoverBox {
        x: inset + b.x * COVER_FIT,
        y: b.y * COVER_FIT,
        width: b.width * COVER_FIT,
        height: b.height * COVER_FIT,
    };
    let fitted = locust_core::home_cover::CoverPlace {
        drawn: at.drawn * COVER_FIT,
        origin_x: inset + at.origin_x * COVER_FIT,
        machine: fit_box(at.machine),
        faces: at.faces.map(fit_box),
        height: at.height * COVER_FIT,
        reach: at.reach * COVER_FIT,
        ..at
    };
    (fitted, COVER_FIT)
}

/// `--lc-thread-max-width: clamp(760px, 68vw, 840px)`: the floor, for a window not measured yet.
const HOME_COLUMN_FLOOR: f32 = 760.0;

/// The same permanent symmetric scrollbar seat on FirstLaunch and IdleTeammate.
/// shell.css:3342–3379 (space-6 and stable both-edges),18074–18085 (10px track).
pub(super) fn empty_side_inset(l: &crate::look::controls::Look) -> f32 {
    l.t.px("space-6") + crate::look::content_scrollbar(l.dark).strip()
}

/// Home's column at this window width (tokens.css:679).
fn home_column_width(window: f32) -> f32 {
    (window * 0.68).clamp(HOME_COLUMN_FLOOR, 840.0)
}

/// FirstLaunch.tsx:972–977 and shell.css:20725–20749,5776–5781.
fn home_roster_notice(l: &crate::look::controls::Look) -> El {
    row().w_full().justify_center().child(col().key("home-roster-notice").role("status")
        .w_full().max_w(760.0).gap(l.t.px("space-2")).py(l.t.px("space-2")).pl(l.t.px("space-5"))
        .border_sides([0.0, 0.0, 0.0, 2.0], l.c("amber-border")).border_layout()
        .child(text(ROSTER_UNREADABLE).font(type_::BODY).color(l.c("text-muted")).pretty_lines().key("home-roster-happened"))
        .child(text(ROSTER_SAFE).font(type_::BODY.mono()).color(l.c("text-muted")).pretty_lines().key("home-roster-safe")))
}

/// HomeTeam.tsx's section (main 3f8b2e0b2): "Your team" and its count over one grid of cards, three to a row (one when
/// the section is 600 wide or less), New teammate as the chip in the head. Every size and colour is shell.css's
/// `.lc-hometeam*` rules (7276-7600, the 0.862 group rule at 25913 and Home's 13px at 26060).
fn home_team(s: &State, l: &crate::look::controls::Look, p: &Palette, work: &HashMap<&str, TeammateWork<'_>>) -> El {
    // `.lc-hometeam__top`: the head, and New teammate at the far end (`justify-content: space-between`).
    let head = row()
        .w_full()
        .center_y()
        .gap(l.t.px("space-4"))
        .key("home-team-top")
        .child(
            row()
                .center_y()
                .key("home-team-head")
                .child(text(YOUR_TEAM.to_owned()).font(type_::HOME_SECTION_HEAD).color(l.c("text-secondary")))
                // `.lc-hometeam__count`: 10px after the words, muted, in the head's own type.
                .child(text(s.teammates.len().to_string()).font(type_::HOME_SECTION_HEAD).color(l.c("text-muted")).ml(10.0).key("home-team-count")),
        )
        .child(rune::spacer())
        .child(chip_surface(l, NEW_TEAMMATE).key("home-new-teammate")
            .child(crate::look::controls::glyph(l, &crate::look::icons::PLUS, 13.0, Some(l.c("chip-text")))
                .key("home-new-teammate-plus").a11y_hidden())
            .child(text(NEW_TEAMMATE).font(type_::CHIP_BUTTON).color(l.c("chip-text")))
            .on_press(|s: &mut State| {
            if workroom_home(s) {
                crate::people_panel::open_home_new(s);
            }
        }));
    // `.lc-hometeam__grid`: `repeat(3, minmax(0, 1fr))` with a `--lc-space-3` gap; one column at 600px of section or
    // less (`@container (max-width: 600px)`). The section is the column the cover's card spans.
    let narrow = s.home.fit.card_width.is_some_and(|w| w <= 600.0);
    let gap = l.t.px("space-3");
    let grid = || col().w_full().equal_columns(if narrow { 1 } else { 3 }).gap(gap);
    let faces = crate::teammate_faces::views(s);
    // `.lc-hometeam`: a column with a `--lc-space-3` gap between the head and the grid.
    let section = col().w_full().gap(gap).key("home-team").role("group").label(YOUR_TEAM).child(head);
    // HomeTeam.tsx:102: Home's team is one grid, every teammate in it whatever they are doing; the urgency sections
    // (Working, Needs you, Ready) are the Team roster's (Screens.tsx `teamBoard`), not Home's.
    let mut one = grid().key("home-team-grid");
    for mate in &s.teammates {
        one = one.child(home_team_card(s, l, p, mate, &faces, &work[mate.id.as_str()]));
    }
    if crate::scout_cards::invite_offer_active(s) {
        one = one.child(crate::scout_cards::invite_team_tile(s, l));
    }
    section.child(one)
}

/// `.lc-chipbutton` (shell.css:21846-21876): Home's New teammate, the composer's chip outside the composer -- 36 high,
/// a pill on `--lc-chip-bg` with its inner ring and top highlight, the icon first (`padding: 0 14px 0 11px; gap: 6px`),
/// `--lc-chip-text` at 12px on a 14px line, `--lc-chip-bg-hover` under the pointer, a 2px lime ring on focus.
/// The team's head uses its own 13px plus icon (HomeTeam.tsx:97).
fn chip_button(l: &crate::look::controls::Look, words: &str) -> El {
    chip_surface(l, words)
        .child(text(words.to_owned()).font(type_::CHIP_BUTTON).color(l.c("chip-text")))
}

fn chip_surface(l: &crate::look::controls::Look, words: &str) -> El {
    let ring = rune::Shadow { spread: 1.0, color: l.c("chip-ring"), inset: true, ..rune::Shadow::default() };
    let highlight = rune::Shadow { y: 1.0, color: l.c("chip-highlight"), inset: true, ..rune::Shadow::default() };
    row()
        .h(36.0)
        .pl(11.0)
        .pr(14.0)
        .gap(6.0)
        .center_y()
        .radius(crate::look::shape::HOME_PANEL_CHIP_BUTTON_PILL)
        .fill(l.c("chip-bg"))
        .box_shadow(ring)
        .box_shadow(highlight)
        .hover(over_fill(l.c("chip-bg"), l.c("chip-bg-hover")))
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("lime-border-strong"))
        .role("button")
        .label(words.to_owned())
}

/// The colour that, drawn over `under`, shows `want` (Rune's hover paints over the fill; CSS's `:hover` replaces it).
/// Exact when the two share their hue and differ in alpha, as the chip's rest and hover do.
fn over_fill(under: Color, want: Color) -> Color {
    if under.a >= 1.0 || want.a <= under.a {
        return want;
    }
    let a = (want.a - under.a) / (1.0 - under.a);
    let ch = |w: f32, u: f32| ((w * want.a - u * under.a * (1.0 - a)) / a).clamp(0.0, 1.0);
    Color { r: ch(want.r, under.r), g: ch(want.g, under.g), b: ch(want.b, under.b), a }
}

/// BoardScreen.tsx:193–196: a pet-aware face on a Board card.
fn card_face(
    s: &State,
    mate: &Teammate,
    slot: impl FnOnce() -> String,
    size: f32,
    activity: locust_core::bot_rig::FaceActivity,
    l: &crate::look::controls::Look,
) -> El {
    let look = s.looks.get(&mate.id);
    if look.is_some_and(|look| look.pet.is_some()) {
        crate::look::faces::bot_face_with_look(s, &slot(), &mate.id, look, size,
            crate::look::faces::BotFaceOpts { activity, ..Default::default() }, l)
    } else {
        // The existing vector drawing for plain cards stays untouched.
        crate::look::faces::face(s.image_cache.as_deref(), &mate.id, &mate.name, look, size, s.settings_panel.settings.terminal_faces, l)
    }
}

/// One teammate's card (`.lc-hometeam__card`): the tile, the name with its state pill, what they do (or wait on), and
/// the model they run on, with the way-in chevron at the right; pressing it is talking to them.
fn home_team_card(
    s: &State,
    l: &crate::look::controls::Look,
    p: &Palette,
    mate: &Teammate,
    faces: &HashMap<String, locust_core::face_status::StatusView>,
    work: &TeammateWork<'_>,
) -> El {
    // main shell.css:7339–7351,23856–23860,24001–24011, in cascade order.
    let runtime = mate.runtime.as_deref().unwrap_or("codex");
    let oc_models = s
        .models
        .get(&mate.id)
        .or_else(|| s.models.get(CARRY_TARGET))
        .and_then(|agents| agents.iter().find(|a| a.runtime == "opencode"))
        .map(|a| a.models.as_slice())
        .unwrap_or(&[]);
    let dropped = locust_core::connectors_off::dropped_free_model(runtime, mate.model.as_deref(), oc_models);
    // HomeTeam.tsx (0.384): the mark says the runtime, the words say the model, as the chip names it -- the account's
    // own default by its runtime -- and the whole route is the line's hover. A model of the person's own has no mark.
    // No agent of its own: no line (0.723). A trailing Free is its own tag (0.848), said in the line's voice (25586).
    let route = home_route_for(s, mate);
    let muted = l.c("text-muted");
    // `.lc-hometeam__route` (12px, 25961) muted; `.is-dropped` amber.
    let route_ink = if dropped { l.c("amber-text") } else { muted };
    let mut agent = row().gap(5.0).center_y().min_w(0.0);
    if let Some(route) = &route {
        agent = agent.key(format!("home-card-route-{}", mate.id)).help(if dropped {
            format!("OpenCode no longer offers {}. Open {} to switch.", route.model, mate.name)
        } else {
            route.route.clone()
        });
        if let Some(mark) = route.runtime.as_deref().and_then(|r| crate::look::controls::agent_mark(l, r, 11.0, muted)) {
            agent = agent.child(mark.key(format!("home-card-mark-{}", mate.id)));
        }
    }
    let (model_name, free) = locust_core::route_rows::free_tag_of(route.as_ref().map_or("", |r| r.model.as_str()));
    if route.is_some() {
        agent = agent.child(text(model_name).font(card_line(type_::HOME_ROUTE)).color(route_ink).truncate().shrink().key(format!("home-card-model-{}", mate.id)));
    }
    if free && route.is_some() {
        // `.lc-hometeam__free` as overridden (25586-25596): no box, muted, `--lc-text-description`, a "·" before it
        // with `--lc-space-2` after, and `--lc-space-2` from the name.
        let space = l.t.px("space-2");
        // Rune rounds each run of text up to a whole pixel, and this line has three; the browser rounds none. Without
        // the points that takes, "DeepSeek V4.1 Flash" lost its end on a card that Electron fits it on.
        agent = agent.mr(-ROUNDED_UP).child(
            row()
                .ml(space - 5.0)
                .gap(space)
                .center_y()
                .child(text("·").font(card_line(type_::BODY)).color(muted).a11y_hidden().key(format!("home-card-free-dot-{}", mate.id)))
                .child(text("Free").font(card_line(type_::BODY)).color(muted).key(format!("home-card-free-{}", mate.id))),
        );
    }
    let looked = crate::scout_cards::looked_line_for_teammate(s, &mate.id);
    let live = live_line_for(s, &mate.id);
    let recorded_runtime = work.runtime.resolve(mate.runtime.as_deref());
    let status = teammate_status_for_runtime(s, &mate.id, mate.busy || live.is_some(), recorded_runtime, &mate.role);
    // HomeTeam.tsx (0.606/0.609/0.610): the state beside the name, the same fact the sidebar face draws; while they
    // wait, what on, under the name in the role's place; idle, what they last did on hover.
    let activity = faces.get(&mate.id).map_or(locust_core::bot_rig::FaceActivity::Idle, |v| v.activity);
    let state = locust_core::home_team_state::team_card_state(Some(&status), activity);
    let doing = state.as_ref().filter(|st| st.tone != "red")
        .and_then(|_| waiting_line_for(s, &mate.id).or(live));
    let looked_line = looked.as_ref().map(|(line, _)| line.clone());
    let busy_line = doing.is_some();
    let watch_line = doing.is_none() && looked_line.is_some();
    let sub_text = doing.or(looked_line).unwrap_or_else(|| mate.role.clone());
    // `.lc-hometeam__name`: `--lc-text-teammate-name` at 600 in `--lc-text-name`, 7px to the pill.
    let mut name_row = row()
        .gap(7.0)
        .center_y()
        .min_w(0.0)
        .child(text(mate.name.clone()).font(card_line(type_::TEAMMATE_NAME)).color(l.c("text-name")).truncate().shrink().key(format!("home-card-name-{}", mate.id)));
    if let Some(st) = &state {
        name_row = name_row.child(state_pill(l, st).key(format!("home-card-state-{}", mate.id)));
    }
    // `.lc-hometeam__role` 13px secondary; `.is-doing` primary.
    let mut role = text(sub_text.clone()).font(card_line(type_::BODY)).color(if busy_line { l.c("text-primary") } else { l.c("text-secondary") }).truncate().key(format!("home-card-role-{}", mate.id));
    if busy_line {
        // HomeTeam.tsx:141: the whole active/waiting text is also its title.
        role = role.help(sub_text);
    } else if watch_line {
        // Scout's watch takes its role's place on its own card; the role is still the line's hover.
        role = role.help(mate.role.clone()).key("home-card-watch");
        if !s.scout.looking {
            role = crate::scout_cards::timed_watch(s, crate::scout_cards::WATCH_TEAM, role);
        }
    }
    let hovered = s.home.hovered_card.as_deref() == Some(mate.id.as_str());
    let reduced = s.reduced_motion.get();
    // `transition: … var(--lc-motion-hover) var(--lc-ease)` (7353): 140ms ease.
    let hover_ms = l
        .t
        .raw("motion-hover")
        .trim_end_matches("ms")
        .parse()
        .unwrap_or(crate::look::motion::HOME_TEAM_HOVER_FALLBACK_MS);
    let ease = rune::Curve::tween(crate::look::motion::seconds_from_millis(hover_ms), rune::Easing::EASE);
    // `.lc-hometeam__go`: a 13px chevron in muted, shown only where the pointer is -- opacity 0 to 1, from 3px left.
    let go = row()
        .center()
        .key(format!("home-card-go-{}", mate.id))
        .a11y_hidden()
        .group_opacity(0.0, 1.0)
        .offset(if hovered || reduced { 0.0 } else { -3.0 }, 0.0)
        .offset_motion(if reduced { rune::Curve::Instant } else { ease })
        .child(crate::look::controls::glyph(l, &crate::look::icons::CHEVRON_RIGHT, 13.0, Some(muted)));
    let tone = state.as_ref().map(|st| st.tone);
    // `.is-live` stands forward on `--lc-border-strong`; `.is-waiting` is amber: 45% amber in the card border, 5% on
    // the raised ground (7519-7525).
    let raised = l.c("bg-raised");
    let (edge, ground) = match tone {
        Some("live") => (l.c("border-strong"), raised),
        Some("amber") => (l.c("border-card").mix(l.c("amber-text"), 0.45), crate::look::controls::mix_in(raised, l.c("amber-text").alpha(1.0), 0.05)),
        _ => (l.c("border-card"), raised),
    };
    let id = mate.id.clone();
    let message = mate.id.clone();
    let (min_h, pad_y, pad_l) = card_box(window_short(), s.home.fit.tight);
    let mut card = row()
        .gap(12.0)
        .center_y()
        // `minmax(0, 1fr)`: a card's own content never widens its column.
        .min_w(0.0)
        .min_h(min_h)
        .pt(pad_y)
        .pb(pad_y)
        .pr(10.0)
        .pl(pad_l)
        .radius(l.t.px("radius-card"))
        .fill(ground)
        .border(1.0, edge)
        .border_layout()
        .hover_motion(ease, ease)
        .hover_group_focus()
        .focusable(true)
        .focus_ring(2.0, 2.0, l.c("lime-border-strong"))
        .on_hover_change(move |s: &mut State, inside, _tx| {
            if inside {
                s.home.hovered_card = Some(id.clone());
            } else if s.home.hovered_card.as_deref() == Some(id.as_str()) {
                s.home.hovered_card = None;
            }
        })
        .child(crate::look::faces::tile(&mate.id, s.looks.get(&mate.id), l,
            // HomeTeam.tsx:123–125: the same 34px TeammateBot in idle and working states, not a still for plain bots.
            crate::look::faces::bot_face(s, &format!("home-card-face-{}", mate.id), &mate.id, 34.0,
                crate::look::faces::BotFaceOpts {
                    activity: if mate.busy { locust_core::bot_rig::FaceActivity::Working } else { locust_core::bot_rig::FaceActivity::Idle },
                    ..Default::default()
                }, l)))
        .child(col().gap(2.0).grow(1.0).shrink().min_w(0.0).child(name_row)
            // No presence dot: the state is said beside the name (HomeTeam.tsx:127-141).
            .child(row().min_w(0.0).child(role.shrink()))
            .child(agent))
        .child(go)
        // HomeTeam.tsx `onClick={() => onMessage(mate.teammateId)}`: pressing the card is talking to them (App.tsx
        // `selectTeammate`: their conversation, on their route).
        .on_press_tx(move |s: &mut State, tx: &mut Tx| select_teammate(s, &message, tx))
        .key(format!("home-card-{}", mate.id))
        .role("button")
        .label(home_card_label(&mate.name, &mate.role, state.as_ref().map(|st| st.spoken.as_str()), mate.busy, route.as_ref().map(|r| r.route.as_str())));
    // shell.css:7394–7402 and 7588–7593: focus reveals the chevron and keeps its ring.
    // Only pointer hover on the card itself paints its wash and border.
    if hovered {
        card = card.hover(l.c("hover-surface")).hover_border(l.c("hover-border"));
    }
    if state.is_none() {
        let last_worked = locust_core::home_team_state::last_worked_phrase(work.last_worked, chrono::Utc::now());
        card = card.help(last_worked);
    }
    let _ = p;
    let Some((_, looking)) = looked else { return card };
    // `.lc-hometeam__look` (7357-7392): Look now as the eye in the card's own top-right corner, 6px in -- 22 square,
    // radius 6, a 13px eye in muted, the hover surface and primary under the pointer, half strength while it looks.
    let mut eye = row()
        .w(22.0)
        .h(22.0)
        .center()
        .radius(crate::look::shape::HOME_PANEL_HOME_TEAM_CARD_EYE)
        .role("button")
        .label(format!("{}: look now", mate.name))
        .help(if looking { "Looking…" } else { "Look now" })
        .key("scout-look-now")
        // HomeTeam.tsx:187–190 and shell.css:7384–7392: a separate keyboard button, not a decorative eye.
        .focusable(!looking).focus_ring(2.0, 1.0, l.c("lime-border-strong"))
        .child(crate::look::controls::glyph(l, &crate::look::icons::EYE, 13.0, Some(muted)));
    if looking {
        eye = eye.opacity(0.5).disabled(true);
    } else {
        eye = eye.hover(l.c("hover-surface")).group_color(l.c("text-primary")).hover_group().hover_alone().on_press(|s: &mut State| crate::scout_cards::look_now(s));
    }
    col().min_w(0.0).key(format!("home-slot-{}", mate.id)).child(card).child(eye.pin(None, Some(6.0), Some(6.0), None))
}

/// `.lc-hometeam__state` (7467-7500): the state beside the name as a pill -- `padding: 1px 8px`, radius 999, 11px/16 at
/// 500; live in primary on `--lc-hover-surface-strong` after a 6px green dot (gap 5), amber and red in their text colour
/// on a 14% tint of it.
fn state_pill(l: &crate::look::controls::Look, st: &locust_core::home_team_state::TeamCardState) -> El {
    let (ink, ground) = match st.tone {
        "red" => (l.c("red-text"), l.c("red-text").alpha(l.c("red-text").a * 0.14)),
        "amber" => (l.c("amber-text"), l.c("amber-text").alpha(l.c("amber-text").a * 0.14)),
        _ => (l.c("text-primary"), l.c("hover-surface-strong")),
    };
    let mut pill = row().gap(5.0).center_y().px(8.0).py(1.0).radius(crate::look::shape::HOME_PANEL_STATE_PILL_PILL).fill(ground).min_w(0.0).shrink();
    if st.tone == "live" {
        pill = pill.child(row().w(6.0).h(6.0).radius(crate::look::shape::HOME_PANEL_STATE_PILL_HOME_CARD_STATE_DOT).fill(l.c("green")).key("home-card-state-dot"));
    }
    pill.child(text(st.word.clone()).font(type_::STATE_PILL).color(ink).truncate().label(st.spoken.clone()))
}

/// AwayList.tsx:58-92 and shell.css:7171-7264: each row has its own dot, a flexible
/// title/said column, and a right-aligned, nonwrapping timestamp column.
fn away_entry(l: &crate::look::controls::Look, key: &str, dot: &str, title: &str, said: Option<&str>, who: Option<&str>, when: String) -> El {
    const DOT: f32 = 8.0; // Electron shell.css:7206–7210, including the 50% radius.
    let description = said.map_or_else(|| title.to_owned(), |said| format!("{title}\n{said}"));
    // shell.css:7234–7239 at the referee: the two text lines truncate independently.
    let mut words = col().key(format!("away-words-{key}")).grow(1.0).shrink().min_w(0.0).gap(2.0)
        .child(text(title.to_owned()).key(format!("away-title-{key}")).font(type_::AWAY_WAITING).color(l.c("text-primary")).truncate());
    if let Some(said) = said {
        words = words.child(text(said.to_owned()).key(format!("away-said-{key}")).font(type_::BODY).color(l.c("text-secondary")).truncate());
    }
    let mut meta = row().center_y().gap(l.t.px("space-3"));
    if let Some(who) = who {
        meta = meta.child(text(who.to_owned()).key(format!("away-who-{key}")).font(type_::AWAY_LINE).color(l.c("text-primary")));
    }
    let meta = meta.child(text(when).key(format!("away-when-{key}")).font(type_::AWAY_LINE).color(l.c("text-muted")));
    // shell.css:7180–7223: 8px circular mark (radius 4); 6px block padding; a selected-surface hover / keyboard focus wash.
    row().w_full().min_w(0.0).center_y().gap(l.t.px("space-3")).py(6.0).px(l.t.px("space-2"))
        .radius(l.t.px("radius-control")).hover(l.c("bg-selected")).hover_group_focus()
        .focusable(true).no_focus_ring().role("button").help(description)
        .child(row().key(format!("away-dot-{key}")).size(DOT, DOT).radius(crate::look::shape::disc_radius(DOT)).fill(l.c(dot)).a11y_hidden())
        .child(words).child(meta)
}

/// Chromium button rows activate on Return as well as Space (AwayList.tsx:63,79,102; BoardScreen.tsx:185).
/// Rune's ordinary button takes Space; use the same open/seen action for its Return key path.
fn away_or_board_button(el: El, activate: impl Fn(&mut State) + Clone + 'static) -> El {
    let by_key = activate.clone();
    el.on_press(activate).on_key(move |s: &mut State, ev, tx| {
        if ev.key != rune::Key::Enter || ev.mods != rune::Mods::default() { return false; }
        if !tx.key_repeat() { by_key(s); }
        true
    })
}

fn away_rows(s: &State, summary: &AwaySummary, l: &crate::look::controls::Look, now_ms: i64) -> El {
    // shell.css:7171–7178: rows are separated by 2px, not the card's outer gap.
    let mut list = col().key("home-away-list").w_full().gap(2.0);
    let run_row = |item: &away::AwayItem, kind: &str, dot: &str| -> El {
        let mission_id = item.mission_id.clone();
        let when = away::when_label(&item.at, now_ms);
        let who = item.owner_id.as_deref().and_then(|id| s.teammates.iter().find(|mate| mate.id == id)).map(|mate| mate.name.as_str());
        let said = s.home.away_said.get(&mission_id).map(String::as_str);
        let entry = away_entry(l, &mission_id, dot, &item.title, said, who, format!("{kind} {when}"))
            .key(format!("away-row-{mission_id}"));
        away_or_board_button(entry, move |s: &mut State| {
            // Opened as a pressed notification is (main.rs open_pressed_notification): the row, or its conversation's tip.
            s.open_when_listed = Some((mission_id.clone(), std::time::Instant::now() + std::time::Duration::from_secs(10)));
            if workroom_home(s) {
                crate::pages::show(s, crate::pages::Page::Conversation);
            }
        })
    };
    for item in summary.failed.iter().take(AWAY_SHOWN) {
        list = list.child(run_row(item, "failed", "red"));
    }
    for item in summary.missed.iter().take(AWAY_SHOWN) {
        let when = away::when_label(&item.due_at, now_ms);
        let key = format!("{}-{}", item.routine_id, item.due_at);
        let entry = away_entry(l, &key, "amber", &item.name, None, None, format!("missed, due {when}"))
            .key(format!("away-missed-{key}"))
            .help(format!("{}: due {when}, Locust was closed", item.name));
        list = list.child(away_or_board_button(entry, |s: &mut State| {
            crate::routines_panel::open(s);
            if workroom_home(s) {
                crate::pages::show(s, crate::pages::Page::Conversation);
            }
        }));
    }
    for item in summary.ran.iter().take(AWAY_SHOWN) {
        list = list.child(run_row(item, "finished", "green"));
    }
    list
}

fn away_card(s: &State, summary: &AwaySummary, l: &crate::look::controls::Look, now_ms: i64) -> El {
    let counts = away::away_counts(summary);
    let line = away::away_line(Some(counts)).unwrap_or_default().replacen(
        "Since you were away: ",
        "",
        1,
    );
    // `.lc-away` (shell.css:7122): `padding: var(--lc-space-3) var(--lc-space-4)`, a `--lc-space-2` gap, a hairline
    // edge at `--lc-radius-card` on raised. Its head (7132): the heading, the counts, Got it, `--lc-space-3` apart.
    let heading_ink = l.c("text-secondary");
    let heading = row()
        .key("home-away-heading")
        .gap(l.t.px("space-2"))
        .center_y()
        // AwayList.tsx:99 `<Icon name="clock" size={13} />` before the words, in the heading's own colour.
        .child(crate::look::controls::glyph(l, &crate::look::icons::CLOCK, 13.0, Some(heading_ink)).key("home-away-clock"))
        .child(text(away::HEADING.to_owned()).font(type_::GROUP_LABEL).color(heading_ink));
    let mut card = col()
        .key("home-away")
        .w_full()
        .gap(l.t.px("space-2"))
        .py(l.t.px("space-3"))
        .px(l.t.px("space-4"))
        .border(1.0, l.c("border-hairline"))
        .border_layout()
        .radius(l.t.px("radius-card"))
        .fill(l.c("bg-raised"))
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .center_y()
                .gap(l.t.px("space-3"))
                .child(heading)
                // shell.css:7151 .lc-away__line: one muted mono line with ellipsis.
                .child(text(line).key("home-away-line").font(type_::AWAY_LINE).color(l.c("text-muted")).truncate().grow(1.0).shrink().min_w(0.0))
                // AwayList.tsx:102 .lc-ghostbutton lc-away__seen.
                .child(away_or_board_button(crate::look::controls::ghost_button(l, away::GOT_IT).key("home-away-seen"), mark_away_seen)),
        );
    // AwayList.tsx:106-112: waiting, the optional list, and the optional overflow are siblings.
    if let Some(blurb) = away::waiting_blurb(counts.waiting) {
        // Home nests this paragraph in .lc-empty: shell.css:5776–5781 wins over :7165–7169.
        card = card.child(text(blurb).key("home-away-waiting").font(type_::BODY).color(l.c("text-muted")).pretty_lines());
    }
    let rows = away_rows(s, summary, l, now_ms);
    let shown = summary.failed.len().min(AWAY_SHOWN) + summary.missed.len().min(AWAY_SHOWN) + summary.ran.len().min(AWAY_SHOWN);
    if shown > 0 {
        card = card.child(rows);
    }
    let more = summary.failed.len() + summary.missed.len() + summary.ran.len() - shown;
    if more > 0 {
        // AwayList.tsx:112 is a paragraph: .lc-empty p (shell.css:5776–5781) overrides
        // the standalone 10.5px size at :7266–7270, without replacing the mono face.
        card = card.child(text(format!("and {more} more in the sidebar")).key("away-more").font(type_::BODY.mono()).color(l.c("text-muted")).pretty_lines());
    }
    card
}

pub(super) fn home_view(s: &State, p: &Palette) -> El {
    #[cfg(test)]
    HOME_BUILDS.with(|n| n.set(n.get() + 1));
    let l = crate::look::controls::Look::of(p);
    let work = home_teammate_work(s);
    // Home's spacing: normal, or tight when even the smallest cover does not fit (FirstLaunch.tsx `homeIsShort`).
    let (pad, gap) = locust_core::home_cover::home_spacing(s.home.fit.tight);
    // The sections in an inner column that is only as tall as they are: in the window, the scroll pane stretches its
    // content to its own height, so the outer column read as the pane's height and Home was always short.
    let mut body = HomeColumn { el: col().w_full().gap(gap as f32), count: 0 };
    // FirstLaunch.tsx: Home opens on the cover; it has no close button of its own (the rail and the sidebar leave it).
    body = body.child(cover(s, &l, cover_status(s, &work)));
    if let Some(claim) = home_discovery_claim(s, &l) {
        body = body.child(claim);
    }
    if let Some(intro) = home_intro(s, &l) {
        body = body.child(intro);
    }
    // FirstLaunch.tsx `accountsLead`: with nothing installed, the press that makes a team runnable comes before the
    // teams and the folder; once anything is installed, after them, so a returning Home never reorders.
    let installed: Option<Vec<bool>> = s.settings_panel.agents.as_ref().map(|found| found.iter().map(|f| f.installed).collect());
    let accounts_lead = locust_core::home_order::accounts_lead(installed.as_deref());
    // home-fits-one-screen (0.799): with a team, the accounts sit between the cover and the team, and the starters
    // after it, so a returning Home reads cover, accounts, team, what to start.
    let accounts_above = accounts_lead || !s.teammates.is_empty();
    if accounts_above && s.settings_panel.agents.is_some() {
        body = body.child(home_agents(s, p));
    }

    // Away
    if let Some(summary) = &s.home.away {
        let now_ms = s.scene_live_now_ms.unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
        body = body.child(away_card(s, summary, &l, now_ms));
    }

    // The first conversation can't start without a folder, so with an agent ready and no team yet that step comes first
    // (docs/KNOWN-DIFFERENCES.md, 29 Dec). Every other time the strip follows the team, as in Electron.
    let folder_first = s.home.folder_path.is_none() && templates_reachable(s) && ready_for_changelog(s);
    if folder_first && let Some(strip) = home_folder_strip(s, &l) {
        body = body.child(strip);
    }
    // Team / templates
    if s.teammates.is_empty() && s.org.teammates_org_unreadable {
        // Show the reader's failure instead of asking the person to replace their team.
        body = body.child(home_roster_notice(&l));
    } else if templates_reachable(s) {
        body = body.child(team_templates(s, &l));
    } else if !s.teammates.is_empty() {
        if let Some(scout) = crate::scout_cards::home_section(s, &l) {
            body = body.child(scout);
        }
        body = body.child(home_team(s, &l, p, &work));
    }

    // FirstLaunch.tsx:972-985: the folder strip is part of `teamAndFolder`, drawn after the team (and its roster notice).
    if !folder_first && let Some(strip) = home_folder_strip(s, &l) {
        body = body.child(strip);
    }

    if !accounts_above && s.settings_panel.agents.is_some() {
        body = body.child(home_agents(s, p));
    } else if s.settings_panel.agents.is_none() {
        // A retained ledger total remains useful while a new discovery answer is pending.
        if let Some(usage) = crate::usage_line::line(s, &l) {
            body = body.child(usage);
        }
    }

    if home_starters_shown(s) {
        let (head, list) = home_starters(s, &l);
        // StarterList.tsx:112–155 and shell.css:6503–6507: one measured section, a 4px gap inside.
        body = body.child(col().w_full().gap(l.t.px("space-2")).key("home-starters-section").child(head).child(list));
    }

    // What in the column does not move with the cover: the sections' own height as drawn, less the gaps between them
    // and the cover's footprint as drawn. Measured from itself, so a cover that grows never shrinks the room it was
    // given. The column's height kept beside it is the sections and the padding: the page as tall as it is drawn.
    let count = body.count;
    let tight_now = s.home.fit.tight;
    let (place, _) = cover_placed(s);
    let footprint = place.height + place.reach;
    let sections_el = body.el.key("home-sections").on_layout_tx(move |s: &mut State, [_, _, _, h], tx| {
        let h = f64::from(h);
        let sections = (h - gap * count.saturating_sub(1) as f64 - footprint).max(0.0);
        let measured = Some((h + 2.0 * pad, sections, count, tight_now));
        if s.home.fit.column == measured {
            tx.live_only();
            return;
        }
        s.home.fit.column = measured;
        s.home.fit.decide();
        follow_home_end(s, tx);
    });
    // `.lc-empty__inner { max-width: var(--lc-thread-max-width) }`: the window's, not the pane's, 68% (tokens.css:679).
    let width = rune::memo::layout_with("app-body", |r| home_column_width(r[2])).unwrap_or(HOME_COLUMN_FLOOR);
    let column = col().w_full().max_w(width).key("home-column").pt(pad as f32).pb(pad as f32).child(sections_el);
    // A centred column, as Home's `max-width` holds it in Electron. It fills the window's column and scrolls inside
    // it: without `grow` and `min_h(0)` the pane grew to its content, nothing scrolled, and what fell below the
    // window could not be pressed (Scout's Send, when the accounts came above the team).
    let follow_end = s.home.follow_end.clone();
    let visit = s.page_visit;
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(empty_side_inset(&l))
        .items_center()
        // `.lc-empty__inner { margin-top: auto; margin-bottom: auto }` (shell.css:5003): centred when there is room,
        // and when there is none the spacers are nothing and the page scrolls from its top.
        .child(col().key("home-room-above").grow(1.0).min_h(0.0))
        .child(column)
        .child(col().key("home-room-below").grow(1.0).min_h(0.0))
        .scroll(ScrollSpec { stick_bottom: false })
        .key("home-pane")
        .on_scroll_offset(move |at| {
            if follow_end.get().0 != visit { follow_end.set((visit, false)); }
            // FirstLaunch.tsx:335–339 sets atEnd on a real scroll,
            // not when a measuring observer discovers that content fits.
            if rune::scroll_watch_state().0 {
                follow_end.set((visit, at.max[1] - at.offset[1] < 4.0));
            }
        })
        .on_pointer_move_local(|s: &mut State, at, tx| cover_pointer(s, Some(at), tx))
        .on_hover_change(|s: &mut State, over, tx| {
            if !over {
                cover_pointer(s, None, tx);
            }
        })
        .on_layout_tx(|s: &mut State, [x, y, _, h], tx| {
            s.home.cover_pane_origin = [x, y];
            let h = f64::from(h);
            if s.home.fit.pane_height == Some(h) {
                tx.live_only();
                return;
            }
            s.home.fit.pane_height = Some(h);
            s.home.fit.decide();
            follow_home_end(s, tx);
        })
}

/// FirstLaunch.tsx:340–348 observes the pane and its content. On their
/// size changes only, follow the reader's own choice of the end.
fn follow_home_end(s: &State, tx: &mut Tx) {
    if s.home.follow_end.get() == (s.page_visit, true) {
        tx.scroll_to_bottom_instant("home-pane");
    }
}

/// StarterList.tsx:121–132 / shell.css:6643–6668: unfilled links, not composer chips.
fn starter_head_link(l: &crate::look::controls::Look, key: &str, label: &'static str, icon: &'static rune::Icon, leading: bool) -> El {
    let secondary = l.c("text-secondary");
    let primary = l.c("text-primary");
    let hover = starter_hover_motion();
    let mark = crate::look::controls::glyph(l, icon, 12.0, Some(secondary)).group_color(primary);
    let words = text(label).font(type_::BODY).color(secondary).group_color(primary);
    row().key(key.to_owned()).center_y().gap(if leading { 6.0 } else { 4.0 })
        .pl(8.0).py(4.0).hover_group_focus().hover_motion(hover, hover)
        .role("button").label(label).focusable(true)
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(if leading { mark.clone() } else { words.clone() })
        .child(if leading { words } else { mark })
}

fn starter_hover_motion() -> rune::Curve {
    rune::Curve::tween(crate::look::motion::HOME_STARTER_HOVER_SECONDS, rune::Easing::EASE)
}

fn home_starters(s: &State, l: &crate::look::controls::Look) -> (El, El) {
    use crate::look::{controls, icons};
    let single = s.home.starter_single_column.get();
    let roles = s.teammates.iter().map(|t| t.role.as_str()).collect::<Vec<_>>();
    // shell.css:6509–6516,6647–6649,25939–25966,26074–26077.
    let mut head = row().w_full().center_y().gap(l.t.px("space-4")).key("home-starters-head")
        .child(text(START_A_CONVERSATION).font(type_::HOME_SECTION_HEAD.lh(type_::HOME_SECTION_HEAD.size * type_::LEADING))
            .color(l.c("text-secondary")))
        .child(rune::spacer());
    // With the issue link present, the heading's 8px flex gap and the compare link's space-5 margin add up.
    let mut links = row().gap(l.t.px("space-4") + l.t.px("space-5"));
    if crate::issue_list::offered(s) {
        links = links.child(
            starter_head_link(l, "home-start-from-issue", START_FROM_ISSUE, &icons::INBOX, true)
                .help("An open GitHub issue in this folder, with its text and pictures. Choosing one fills the box; nothing is sent until you press Send.")
                .on_press(|s: &mut State| { if home_starters_shown(s) { crate::issue_list::open_list(s); } }),
        );
    }
    links = links.child(
        starter_head_link(l, "home-compare-models", COMPARE_MODELS, &icons::CHEVRON_RIGHT, false)
            .help("Ask two or three models anything and see the answers side by side")
            .on_press(compare_own_words),
    );
    head = head.child(links);
    // Horizontal gutter only (shell.css:6518–6524; tokens.css:579). Rune's gaps() takes row then column.
    let mut list = col().equal_columns(if single { 1 } else { 2 }).gaps(0.0, l.t.px("space-7"))
        .key("home-starters").w_full();
    let starters = starters::starters_for_roles(&roles);
    let last = starters.len().saturating_sub(1);
    for (idx, starter) in starters.into_iter().enumerate() {
        let id = starter.id.clone();
        let prompt = starter.prompt;
        let mode = starter.mode;
        let changes = starter.compare_changes;
        let mode_help = match mode { Some("plan") => ", in Plan mode", Some(_) => ", in Ask mode", None => "" };
        let help = format!("{}. Puts the words in the box for your teammate{mode_help}. Nothing is sent until you press Send.", starter.line);
        let compare_help = if changes {
            "Two models do this side by side, each in its own copy; you keep the one you like"
        } else {
            "Two models answer this side by side"
        };
        // shell.css:6563–6598 and :23862–23865: the 18px icon seat and normal/tight padding.
        let hover = starter_hover_motion();
        let radius = l.t.px("radius-control");
        let wash = l.c("hover-surface-strong");
        let start = row().grow(1.0).min_w(0.0).gap(12.0).center_y()
            .px(8.0).py(if s.home.fit.tight { 4.0 } else { 6.0 }).radius(radius)
            .hover_group_focus().hover_motion(hover, hover)
            .child(rune::el().a11y_hidden().key("starter-main-wash")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .radius(radius).fill(wash).group_opacity(0.0, 1.0))
            .child(row().size(18.0, 18.0).center()
                .child(controls::glyph(l, starter_icon(starter.label), 16.0, Some(l.c("text-secondary")))))
            .child(text(starter.label)
                .font(type_::HOME_STARTER_LABEL.lh(type_::HOME_STARTER_LABEL.size * type_::LEADING))
                .color(l.c("text-primary")).shrink_weight(0.0))
            .children(single.then(|| text(starter.line).font(type_::BODY)
                .color(l.c("text-muted")).min_w(0.0).shrink().truncate()))
            .role("button").label(starter.label).focusable(true).help(help)
            .focus_ring(2.0, 2.0, l.c("focus-ring"))
            .key(format!("home-start-button-{id}"))
            .on_press_tx(move |s: &mut State, tx: &mut Tx| apply_starter(s, &id, prompt, mode, tx));
        // shell.css:6610–6636,25588–25597. The button takes the same space when its ink is hidden.
        // The ancestor hover selector has higher specificity than Compare:hover. Capture confirms that
        // the visible border stays card-edge and the ink stays secondary on direct pointer hover.
        let edge = l.c("border-card");
        let row_pointer = s.home.starter_pointer_row.as_deref() == Some(starter.id.as_str());
        let on_compare = s.home.starter_pointer_compare.as_deref() == Some(starter.id.as_str());
        let secondary = l.c("text-secondary");
        let words_ink = if row_pointer { secondary } else { l.c("text-muted") };
        let compare_radius = crate::look::shape::HOME_STARTER_COMPARE_CORNER;
        let compare_edge = 1.0;
        let compare_id = starter.id.clone();
        let compare = row().gap(6.0).center_y().px(10.0).py(3.0).shrink_weight(0.0)
            .radius(compare_radius).fill(if on_compare { wash } else { Color::TRANSPARENT })
            .border(compare_edge, if row_pointer { edge } else { Color::TRANSPARENT }).border_layout()
            .hover_group_focus().hover_motion(hover, hover)
            .children((!row_pointer).then(|| rune::el().a11y_hidden().key("starter-compare-keyboard-edge")
                // Rune pins to the padding box; draw CSS's retained one-pixel border at the actual edge.
                .pin(Some(-compare_edge), Some(-compare_edge), Some(-compare_edge), Some(-compare_edge))
                .radius(compare_radius).border(compare_edge, edge).group_opacity(0.0, 1.0)))
            .child(controls::glyph(l, &icons::COLUMNS, 13.0, Some(words_ink)).group_color(secondary))
            .child(text(COMPARE).font(type_::BODY).color(words_ink).group_color(secondary))
            .role("button").label(format!("Compare models on: {}", starter.label))
            .focusable(true).help(compare_help).key(format!("starter-compare-{}", starter.id))
            .focus_ring(2.0, 2.0, l.c("focus-ring")).group_opacity(0.0, 1.0)
            .on_hover_change(move |s: &mut State, over, tx| {
                if over { s.home.starter_pointer_compare = Some(compare_id.clone()); }
                else if s.home.starter_pointer_compare.as_ref() == Some(&compare_id) { s.home.starter_pointer_compare = None; }
                tx.motion_curve(starter_hover_motion());
            })
            .on_press(move |s: &mut State| compare_starter(s, prompt, changes));
        let row_id = starter.id.clone();
        let last_row = if single { idx == last } else { idx / 2 == last / 2 };
        let line = row().w_full().min_w(0.0).gap(l.t.px("space-4")).center_y()
            .border_sides([0.0, 0.0, if last_row { 0.0 } else { 1.0 }, 0.0], l.c("border-hairline"))
            .border_layout().hover_group_focus_within().hover_motion(hover, hover)
            .on_hover_change(move |s: &mut State, over, tx| {
                if over { s.home.starter_pointer_row = Some(row_id.clone()); }
                else if s.home.starter_pointer_row.as_ref() == Some(&row_id) { s.home.starter_pointer_row = None; }
                tx.motion_curve(starter_hover_motion());
            })
            .child(start).child(compare);
        list = list.child(line.key(format!("starter-{}", starter.id)));
    }
    (head, list)
}

struct HomeColumn {
    el: El,
    count: usize,
}

impl HomeColumn {
    fn child(mut self, child: El) -> Self {
        self.count += 1;
        self.el = self.el.child(child);
        self
    }
}

/// The Board with one teammate's conversations only (Electron opens their list from the rail card).
pub(super) fn open_board_for(s: &mut State, teammate: &str) {
    open_board(s);
    s.home.board_teammate = Some(teammate.to_owned());
}

#[cfg(test)]
pub(super) fn board_view(s: &State, p: &Palette) -> El {
    board_view_with_viewport(s, p, 0.0)
}

pub(super) fn board_view_with_viewport(s: &State, p: &Palette, viewport_height: f32) -> El {
    let l = crate::look::controls::Look::of(p);
    // The runs Electron never lists: Scout's own, a judge's, a question on the side, a panel's run (App.tsx:2016
    // `isHiddenRun`).
    let mut missions = conversation_board::without_hidden_runs(&recent_as_missions(s), |id| {
        s.ledger_summaries.get(id).and_then(|m| m.started_by_kind.clone())
    });
    if let Some(name) = &s.home.board_teammate {
        missions.retain(|m| {
            std::iter::once(&m.mission_id).chain(m.member_ids.iter()).any(|id| s.recent.iter().any(|r| &r.id == id && &r.teammate == name))
        });
    }
    let facts = ConversationBoardFacts {
        needs_you: s.home.asks.keys().cloned().collect(),
        to_look_at: s.home.to_look_at.clone(),
    };
    let scout_waits = crate::scout_cards::board_waiting_cards(s);
    // Routines whose copy waits for Keep or Discard, from the same list the title bar's Waiting for you reads
    // (App.tsx `boardWaits`), after the Scout cards.
    let routine_waits: Vec<(String, String)> = crate::rail::needs_you_items(s)
        .into_iter()
        .filter_map(|item| match item {
            locust_core::needs_you::NeedsYouItem::Routine { routine_id, name, .. } => Some((routine_id, name)),
            _ => None,
        })
        .collect();
    let waits = scout_waits.len() + routine_waits.len();
    // App.tsx:9547–9552 passes the same rooms as the sidebar. BoardScreen.tsx:120 and
    // conversationBoard.ts:110–115 fold those room answers out before splitting the columns.
    let rooms: Vec<_> = s.rooms.rooms.iter().map(|room| conversation_board::BoardRoom {
        room_id: room.room_id.clone(),
        mission_ids: room.posts.iter().flat_map(|post| post.missions.values().cloned()).collect(),
    }).collect();
    let board = conversation_board::conversation_board_with_extra(
        &missions,
        &rooms,
        &HashSet::new(),
        &facts,
        waits,
    );
    let meta = conversation_board::board_meta_with_extra(board.as_deref(), waits);
    // Row 8 (docs/REVIEW-ui-changes and apps/native/notes/PAGES-NOTES.md "Row 41"): the header is "Board" with its meta
    // beside it and no Close, above the scroll; the columns stand side by side (`BoardScreen.tsx`, `.lc-teamboard`).
    let mut body = col().w_full().gap(16.0).px(24.0).py(20.0);
    if let Some(name) = &s.home.board_teammate {
        body = body.child(
            row()
                .key("board-narrowed")
                .w_full()
                .gap(10.0)
                .center_y()
                .child(text(format!("Only {name}'s conversations")).font(type_::LABEL).color(p.secondary))
                .child(button("Show everyone's", p).key("board-everyone").on_press(|s: &mut State| s.home.board_teammate = None)),
        );
    }

    // BoardScreen.tsx: a quiet board (nothing waiting, working or to look at) says so in a note and still lists what is
    // done, the first twelve, under a Done column counting them all; with nothing done either it is the empty state.
    let quiet: Vec<conversation_board::ConversationCard> = if board.is_none() {
        missions
            .iter()
            .filter(|m| conversation_board::conversation_column(m, &facts) == ConversationBoardKey::Done)
            .map(|m| conversation_board::ConversationCard { row: m.clone(), parent_id: m.nested_under.clone() })
            .collect()
    } else {
        Vec::new()
    };
    let quiet_count = quiet.len();
    let is_quiet = board.is_none();
    if is_quiet {
        // shell.css:4758–4766,11666–11671: the empty/note branch follows the screen's scroll insets.
        body = body.gap(0.0).pt(14.0).pb(22.0);
    }
    let board = match board {
        None if quiet.is_empty() => {
            body = body.child(board_empty(&l, viewport_height));
            None
        }
        None => {
            body = body.child(board_quiet_note(&l));
            Some(vec![conversation_board::ConversationBoardSection {
                key: ConversationBoardKey::Done,
                title: ConversationBoardKey::Done.title(),
                members: quiet.into_iter().take(12).collect(),
            }])
        }
        sections => sections,
    };
    let now = s.scene_live_now_ms.and_then(chrono::DateTime::from_timestamp_millis).unwrap_or_else(chrono::Utc::now);
    if let Some(sections) = board {
        let mut columns: Vec<El> = Vec::new();
        for section in sections {
            let count = if section.key == ConversationBoardKey::NeedsYou {
                section.members.len() + waits
            } else if quiet_count > 0 {
                quiet_count
            } else {
                section.members.len()
            };
            let mut cards: Vec<(String, El)> = Vec::new();
            if section.key == ConversationBoardKey::NeedsYou {
                for card in &scout_waits {
                    cards.push((format!("scout:{}", card.card_id), crate::scout_cards::board_wait_card(s, card, &l)));
                }
                for (id, name) in &routine_waits {
                    cards.push((format!("routine:{id}"), crate::routines_panel::board_wait_card(s, id, name, &l)));
                }
            }
            for card in section.members {
                let id = card.row.mission_id.clone();
                cards.push((id, board_card(s, &l, &missions, section.key, card, now)));
            }
            columns.push(conversation_board::board_column(&l, section.key, count, cards));
        }
        body = body.child(conversation_board::board_columns(columns));
    }
    col()
        .w_full()
        .h_full()
        .gap(if is_quiet { l.t.px("space-3") } else { 0.0 })
        .child(conversation_board::board_header(&l, &meta))
        .child(body.key("board-scroll").scroll(ScrollSpec { stick_bottom: false }).grow(1.0))
}

// BoardScreen.tsx:311–316; shell.css:11564–11601, shared centered empty treatment.
fn board_empty(l: &crate::look::controls::Look, viewport_height: f32) -> El {
    conversation_board::empty_state(l, "board-empty", &crate::look::icons::COLUMNS, BOARD_CLEAR, BOARD_CLEAR_LINE, viewport_height)
}

// BoardScreen.tsx:317–320 and shell.css:11605–11612; the anonymous text is the second item of the flex row.
// The paragraph's default bottom margin is 1em of the description size.
fn board_quiet_note(l: &crate::look::controls::Look) -> El {
    let muted = l.c("text-muted");
    row().key("board-quiet-note").w_full().center_y().gap(l.t.px("space-3"))
        .mt(l.t.px("space-6")).mb(type_::BODY.size)
        .child(crate::look::controls::glyph(l, &crate::look::icons::COLUMNS, 12.0, Some(muted)).key("board-quiet-columns").shrink())
        .child(text(BOARD_CLEAR_LINE).key("board-quiet-description").font(type_::BODY)
            .color(muted).wrap().min_w(0.0).shrink())
}

/// One conversation on the Board: Electron's two-line card (`conversation_board::conv_card`), its teammate's face at 20
/// beside the title and the one line `Who · under … · state`; a request the conversation is making keeps its words and
/// its buttons inside the same card, as `lc-boardwait` draws them (`answer_board` is the approval path).
fn board_card(
    s: &State,
    l: &crate::look::controls::Look,
    missions: &[crate::conversation_list::SidebarMission],
    column: ConversationBoardKey,
    card: conversation_board::ConversationCard,
    now: chrono::DateTime<chrono::Utc>,
) -> El {
    let mission_id = card.row.mission_id.clone();
    let under = card.parent_id.as_ref().and_then(|parent| {
        missions.iter().find(|m| m.mission_id == *parent).map(|m| conversation_board::under_title(&m.title))
    });
    let ask = s.home.asks.get(&mission_id).cloned().or_else(|| card.row.member_ids.iter().find_map(|id| s.home.asks.get(id).cloned()));
    let state_line = match column {
        ConversationBoardKey::NeedsYou => s.home.waiting_for.get(&mission_id).cloned().unwrap_or_else(|| WAITING_ON_YOU.into()),
        ConversationBoardKey::Working => WORKING.into(),
        // BoardScreen.tsx stateOf: the word for how it ended, then how long ago.
        key => {
            let word = match card.row.phase.as_str() {
                "completed" if key == ConversationBoardKey::ToLookAt => "finished",
                "completed" => "done",
                "failed" => "failed",
                "running" => WORKING,
                _ => "stopped",
            };
            match card.row.last_at.as_deref().and_then(|at| locust_core::home_team_state::ago_label(at, now)) {
                Some(ago) => format!("{word} \u{b7} {ago}"),
                None => word.to_owned(),
            }
        }
    };
    let who = s.recent.iter().find(|r| r.id == mission_id).map(|r| r.teammate.clone()).filter(|name| !name.is_empty());
    let mate = who.as_ref().and_then(|name| s.teammates.iter().find(|t| &t.name == name));
    // BoardScreen.tsx:195 and botSizes.ts:41: conversationOwner's face, with its own slot per row.
    let face = mate.map(|mate| card_face(s, mate, || format!("board-card-face-{mission_id}"), 20.0, locust_core::bot_rig::FaceActivity::Idle, l));
    // BoardScreen.tsx:186-192: no teammate, but a runtime and a model not of your own: its RuntimeMark (13, named), by the
    // sidebar's own rule (`row_runtime`), in the face's 20.
    let face = face.or_else(|| {
        let runtime = crate::sidebar::row_runtime(s, &card.row)?;
        crate::look::controls::agent_mark(l, runtime, 13.0, l.c("text-muted")).map(|mark| {
            row().size(20.0, 20.0).center().child(mark).key(format!("board-card-runtime-{mission_id}"))
                .role("img").label(locust_core::inspector::runtime_display_name(runtime))
        })
    });
    let Some(ask) = ask else {
        let meta = (who.as_deref(), under.as_deref(), state_line.as_str());
        return open_from_board(conversation_board::conv_card(l, column, &mission_id, face, &card.row.title, meta).help(card.row.title.clone()), &mission_id);
    };
    // BoardScreen.tsx:153-182: one card holds the conversation, what it asks and the answers.
    let state = if ask.command.is_some() { WANTS_TO_RUN } else { state_line.as_str() };
    let open = open_from_board(conversation_board::wait_open(l, &mission_id, face, &card.row.title, who.as_deref(), state)
        .key(format!("board-card-{mission_id}")).help(card.row.title.clone()), &mission_id);
    let name = who.as_deref().unwrap_or("This conversation");
    let mut said = Vec::new();
    let acts = if let Some(command) = &ask.command {
        said.push(conversation_board::wait_command(l, &ask.approval_id, crate::approval_card::command_text("", command)));
        if let Some(where_) = &ask.where_ {
            said.push(conversation_board::wait_where(l, &ask.approval_id, where_));
        }
        let (allow_id, deny_id) = (ask.approval_id.clone(), ask.approval_id.clone());
        let busy = s.approval_replies.contains_key(&ask.approval_id);
        let allow = crate::look::controls::primary_button_wrapped(l, ALLOW_ONCE, busy).label(format!("Allow {name} to run this once"))
            .key(format!("board-allow-{mission_id}"));
        let deny = crate::look::controls::ghost_button_wrapped(l, DENY).label(format!("Deny {name} this command"))
            .key(format!("board-deny-{mission_id}"));
        if busy {
            // Both answers belong to the same in-flight request, not to the
            // conversation's newer card. Their existing labels stay readable.
            vec![allow, deny.disabled(true).focusable(false).opacity(0.5)]
        } else {
            vec![allow.on_press(move |s: &mut State| answer_board(s, &allow_id, true)),
                deny.on_press(move |s: &mut State| answer_board(s, &deny_id, false))]
        }
    } else {
        let label = if ask.kind == "question" { ANSWER } else { REVIEW };
        vec![open_from_board(conversation_board::wait_boxed(l, label).key(format!("board-review-{mission_id}")), &mission_id)]
    };
    conversation_board::wait_card(l, format!("board-request-{}", ask.approval_id), open, said, acts)
}

/// A press that opens this conversation from the Board, as a pressed notification does (main.rs
/// `open_pressed_notification`): the row, or its conversation's tip. It is also what takes a finish out of Ready to look at.
fn open_from_board(el: El, mission_id: &str) -> El {
    let open_id = mission_id.to_owned();
    away_or_board_button(el, move |s: &mut State| {
        s.open_when_listed = Some((open_id.clone(), std::time::Instant::now() + std::time::Duration::from_secs(10)));
        load_unseen(s);
        if s.home.to_look_at.remove(&open_id) {
            save_unseen(s);
        }
        if crate::pages::is(s, crate::pages::Page::Board) {
            crate::pages::show(s, crate::pages::Page::Conversation);
        }
    })
}

#[path = "boot_screen.rs"]
mod boot_screen;

pub(super) fn boot_view_ui(s: &State, p: &Palette) -> El {
    let fallback;
    let view = if let Some(view) = &s.home.boot_view {
        view
    } else {
        let now = s.home.boot.finished.map(|(at, _, _)| at + 800).or(s.home.boot.started_at).unwrap_or(0);
        let phase = s.home.boot.finished.map_or(s.home.boot.phase, |(at, _, _)| boot_view::phase_at(at, now));
        fallback = boot_view::boot_view(&s.home.boot, phase, now);
        &fallback
    };
    boot_screen::view(s, p, view)
}

/// A teammate's route as Home's card says it (routeName.ts `homeRouteOf`, 0.384/0.386): the whole route, runtime and
/// level and all, for the card's hover and accessible name; the model alone for the line; and the runtime whose mark
/// the line wears, none for a model of the person's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HomeRoute {
    pub route: String,
    pub model: String,
    pub runtime: Option<String>,
}

/// The catalogue's entry a route stands on (routeName.ts `modelFamily`): its own id, or for Cursor the family whose
/// level the id carries ("grok-4.7-medium" is Grok 4.7 at Medium), with that level.
fn route_family<'a>(runtime: &str, model: &str, catalog: &'a [engine::Model]) -> Option<(&'a engine::Model, Option<String>)> {
    if let Some(found) = catalog.iter().find(|m| m.id == model) {
        return Some((found, None));
    }
    if runtime != "cursor" {
        return None;
    }
    let (family, level) = locust_core::models::split_cursor_model_id(model);
    catalog
        .iter()
        .find(|m| locust_core::models::split_cursor_model_id(&m.id).0 == family && !m.efforts.is_empty() && level.as_ref().is_none_or(|l| m.efforts.contains(l)))
        .map(|m| (m, level))
}

/// routeName.ts `routeEffortOf`: the level chosen for the route; else the one a Cursor id carries; else the model's
/// default. Only for a model the catalogue lists with levels: before it answers, no level is guessed.
pub(super) fn route_effort_of(runtime: &str, model: &str, effort: Option<&str>, catalog: &[engine::Model]) -> Option<String> {
    let (family, of_id) = route_family(runtime, model, catalog)?;
    if family.efforts.is_empty() {
        return None;
    }
    effort.map(str::to_owned).or(of_id).or_else(|| locust_core::effort_levels::default_effort(&family.efforts, None))
}

/// routeName.ts `homeRouteOf`: the model by the name it runs as (a Cursor family by the family), the level in the whole
/// route only, and the account's own default by its runtime's name.
pub(super) fn home_route_of(runtime: &str, model: &str, effort: Option<&str>, catalog: &[engine::Model]) -> HomeRoute {
    let family = route_family(runtime, model, catalog).filter(|(m, of_id)| runtime == "cursor" && (of_id.is_some() || !m.efforts.is_empty()));
    let name = locust_core::teammate_tooltip::route_model_name(runtime, family.map_or(model, |(m, _)| m.name.as_str()));
    let with_level = match route_effort_of(runtime, model, effort, catalog) {
        Some(level) => {
            let (base, fast) = locust_core::effort_levels::split_effort(&level);
            format!("{name} · {}{}", locust_core::effort_levels::effort_name(base), if fast { " · Fast" } else { "" })
        }
        None => name.clone(),
    };
    let shown = if model == locust_core::models::ACCOUNT_DEFAULT && name.to_lowercase() == "account default" {
        locust_core::teammate_tooltip::short_runtime_name(runtime).to_owned()
    } else {
        name
    };
    HomeRoute {
        route: locust_core::teammate_tooltip::route_chrome(runtime, model, &with_level, " · "),
        model: shown,
        runtime: (!locust_core::own_models::is_own_route_model(model)).then(|| runtime.to_owned()),
    }
}

/// A teammate's route on Home (App.tsx: `homeRouteOf(mate.route, resolvedModels, models)`), from the catalogue and
/// level Locust read for them; none for a teammate with no agent of its own.
fn home_route_for(s: &State, mate: &Teammate) -> Option<HomeRoute> {
    let runtime = mate.runtime.as_deref()?;
    let model = mate.model.as_deref().filter(|m| !m.is_empty()).unwrap_or(locust_core::models::ACCOUNT_DEFAULT);
    let agent = s.models.get(&mate.id).and_then(|agents| agents.iter().find(|a| a.runtime == runtime));
    Some(home_route_of(runtime, model, agent.and_then(|a| a.effort.as_deref()), agent.map_or(&[][..], |a| a.models.as_slice())))
}

/// HomeTeam.tsx's card label: who, their role, where they stand (or working now), and the whole route.
fn home_card_label(name: &str, role: &str, spoken: Option<&str>, working: bool, route: Option<&str>) -> String {
    let stands = match spoken {
        Some(spoken) => format!(", {spoken}"),
        None if working => ", working now".into(),
        None => String::new(),
    };
    format!("Message {name}, {role}{stands}{}", route.map_or(String::new(), |r| format!(", on {r}")))
}

/// FirstLaunch.tsx's roster notice, when the teammates file would not read.
const ROSTER_UNREADABLE: &str = "Your teammates file could not be read, so your team is not shown.";
const ROSTER_SAFE: &str = "Nothing was changed. The file is kept as it is and nothing is saved over it until it reads again.";
/// TeamTemplates.tsx's note under the teams.
const TEMPLATES_NOTE: &str = "Each is an ordinary teammate: rename them, change their face or model, or remove them. They run on the model you pick.";

/// AwayList's `SHOWN`: rows of each kind drawn before the rest are counted.
const AWAY_SHOWN: usize = 6;

/// Screens.tsx:3810–3815, shell.css:25628–25637,25727–25733,25743–25759.
pub(super) fn changelog_section(s: &State, p: &Palette, key: &str) -> El {
    let l = crate::look::controls::Look::of(p);
    let version = if s.home.current_version.is_empty() { "the one running" } else { &s.home.current_version };
    let lede = format!("Every version of Locust, newest first. This is {version}.");
    // The lede's bottom margin and its next block's top margin collapse in CSS.
    // Account for the list's own 8px margin; the note paragraph's 1em is 12px.
    let after_lede = if s.home.changelog.is_empty() { type_::WHATS_NEW_NOTE.size } else { 10.0 - l.t.px("space-4") };
    crate::settings_panel::components::settings_box(&l, key, col().w_full()
        .child(text("Changelog").role("heading").level(2).font(rune::TextStyle { weight: 600.0, ..type_::BODY })
            .color(l.c("text-primary")).mb(l.t.px("space-2")))
        .child(changelog_note(&l, &lede).key("settings-changelog-lede").mb(after_lede))
        .child(whats_new_settings(s, p)))
}

fn whats_new_settings(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    if !s.home.changelog_read && s.home.changelog.is_empty() {
        return changelog_note(&l, changelog::READING);
    }
    if s.home.changelog.is_empty() {
        // .lc-settings__note (shell.css:12872–12876).
        return changelog_note(&l, changelog::EMPTY);
    }
    // .lc-whatsnew (shell.css:6045–6049).
    let mut body = col().key("whats-new-list").w_full().mt(8.0);
    for (index, entry) in s.home.changelog.iter().take(s.home.changelog_shown).enumerate() {
        body = body.child(release_notes(entry, p, index == 0, &s.settings_panel.settings.reply_size));
    }
    if s.home.changelog_shown < s.home.changelog.len() {
        body = body.child(changelog_button(s, &l, "whats-new-older", changelog::SHOW_OLDER)
            .self_start().mt(l.t.px("space-6")).on_press(|s: &mut State| {
                s.home.changelog_shown =
                    (s.home.changelog_shown + changelog::WHATS_NEW_MORE).min(s.home.changelog.len());
            }));
    }
    body
}

/// shell.css:686–707: :hover replaces even an opaque rest fill, so the translucent token
/// shows the surface behind it instead of lightening the rest fill.
fn changelog_button(s: &State, l: &crate::look::controls::Look, key: &'static str, words: &str) -> El {
    let over = s.hover.is_open(key);
    let hover = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    crate::look::controls::button(l, words, crate::look::controls::Tone::Neutral, false)
        .key(key).hover(rune::Color::TRANSPARENT)
        .fill(l.c(if over { "hover-surface" } else { "bg-control" }))
        .border(1.0, l.c(if over { "hover-border" } else { "border-control" }))
        .on_hover_change(move |s: &mut State, on, tx| {
            s.hover.set(key, on);
            tx.motion_curve(hover);
        })
}

fn changelog_note(l: &crate::look::controls::Look, note: &str) -> El {
    let family = type_::WHATS_NEW_NOTE;
    let measure = crate::look::controls::ch_width(family,58.0);
    text(note.to_owned()).key("whats-new-note").font(family).color(l.c("text-secondary"))
        .self_start().w_full().max_w(measure).pretty_lines()
}

/// WhatsNew.tsx ReleaseNotes; shell.css:6051–6104 and the label override at 25947–25952.
fn release_notes(entry: &ChangelogEntry, p: &Palette, first: bool, reply_size: &str) -> El {
    let l = crate::look::controls::Look::of(p);
    let version = entry.version.clone();
    let heading = entry
        .date
        .as_deref()
        .and_then(changelog::changelog_date)
        .unwrap_or_else(|| format!("Version {version}"));
    let mut notes = col().w_full().gap(8.0).pt(if first { 8.0 } else { 25.0 }).pb(24.0)
        .key(format!("release-{version}"));
    if !first {
        notes = notes.border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"));
    }
    // shell.css:6071–6075: the prose-size token follows the chosen reply scale, in the UI face.
    let size = type_::prose_px(reply_size);
    let release_date = rune::TextStyle { size, ..type_::WHATS_NEW_TITLE }.lh(size * type_::LEADING);
    notes = notes.child(
        row().key(format!("release-head-{version}")).w_full().gap(l.t.px("space-6")).items_baseline().justify_between()
            .child(text(heading).font(release_date)
                .color(l.c("text-primary")).wrap().shrink().key(format!("release-date-{version}")))
            .child(text(version.clone()).font(type_::BODY.mono()).color(l.c("text-secondary"))
                .px(7.0).py(3.0).radius(l.t.px("radius-control"))
                .fill(l.c("bg-raised")).border(1.0, l.c("border-card")).key(format!("release-version-{version}"))),
    );
    for (index, group) in entry.groups.iter().enumerate() {
        let mut section = col().gap(4.0).w_full();
        if let Some(label) = &group.label {
            section = section.child(text(label.clone()).font(type_::FACT_LABEL.lh(12.0 * type_::LEADING)).color(l.c("text-secondary"))
                .mt(4.0).key(format!("release-label-{version}-{index}")));
        }
        // AgentText is outside a reply column here: paragraphs retain the browser's
        // one-em margins, but .lc-list has zero margin and outside markers everywhere
        // (WhatsNew.tsx:49–51, ThreadItems.tsx:392–407, shell.css:16327–16343).
        let body = type_::BODY_INHERITED.lh(type_::BODY_INHERITED.size * type_::LEADING);
        let style = markdown_style(p)
            .text(l.c("text-secondary"))
            .body_font(body)
            .list(20.0, l.t.px("space-2"))
            .list_markers_outside(true)
            .list_marker_font(type_::REPLY_LIST_MARKER)
            .inline_code_text(l.c("text-secondary"))
            .list_bullet_dot(type_::REPLY_LIST_BULLET[0], type_::REPLY_LIST_BULLET[1])
            .block_flow(rune_kit::markdown::BlockFlow {
                para: [body.size; 2],
                list: [0.0; 2],
                heading: [4.0, 0.0],
                ..Default::default()
            });
        notes = notes.child(section.child(rune_kit::Markdown::new(group.text.clone())
            .selectable(true).render(&style).w_full()));
    }
    notes
}

/// shell.css:10661–10670,10705–10717: the titlebar stays outside the blurred scrim.
pub(super) fn splash_layer(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let clearance = l.t.px("space-8") / 2.0;
    let scrim = col().key("dialog-scrim-splash")
        .pin(Some(0.0), Some(crate::window_glass::titlebar_height(s)), Some(0.0), Some(0.0))
        .padding(clearance).fill(l.c("overlay-scrim"))
        .backdrop_blur(l.t.px("scrim-blur")).center()
        .child(crate::look::motion::rises_in(splash_view(s, p), s.reduced_motion.get()).modal(true, close_whats_new));
    crate::look::motion::dims_in(scrim, s.reduced_motion.get())
}

fn splash_view(s: &State, p: &Palette) -> El {
    use crate::look::controls;
    let l = crate::window_glass::dialog_look(s, p.dark);
    // The later .lc-dialog wins the width over .lc-whatsnew__splash at equal specificity
    // (shell.css:6112–6114,10705–10717). The 1px edge consumes layout space in CSS.
    let radius = crate::look::shape::HOME_PANEL_SPLASH_WHATS_NEW_SPLASH;
    let mut panel = col().key("whats-new-splash").role("dialog").label(changelog::SPLASH_TITLE)
        .w_full().max_w(560.0).shrink().min_h(0.0).padding(1.0).radius(radius)
        .fill(l.c("bg-raised-2")).border(1.0, l.c("dialog-edge"))
        .box_shadow(rune::Shadow { y: 1.0, color: l.c("dialog-highlight"), inset: true, ..Default::default() });
    for shadow in l.t.shadows("shadow-palette") {
        panel = panel.box_shadow(shadow);
    }
    let close = row().key("whats-new-close").label("Close").role("button").focusable(true)
        .size(28.0, 28.0).center().radius(l.t.px("radius-button"))
        .fill(rune::Color::TRANSPARENT) // shell.css:10763.
        .hover(l.c("hover-surface-strong")) // shell.css:10776–10779.
        .press(controls::over_to(l.c("hover-surface-strong"), l.c("lime-tint-strong")))
        .hover_motion(rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE),
            rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE))
        .hover_group()
        .focus_ring(2.0, 2.0, l.c("focus-ring")) // tokens.css:1007–1015.
        .child(controls::glyph(&l, &crate::look::icons::CLOSE, 14.0, Some(l.c("text-muted")))
            .group_color(l.c("text-primary")))
        .on_press(close_whats_new);
    let head = row().key("whats-new-head").w_full().min_h(56.0).pl(20.0).pr(12.0).py(12.0)
        .gap(10.0).center_y().justify_between().border_sides([0.0, 0.0, 1.0, 0.0], l.c("border-hairline"))
        .child(text(changelog::SPLASH_TITLE.to_owned()).font(
            type_::WHATS_NEW_TITLE.tracking(-0.01 * type_::WHATS_NEW_TITLE.size),
        )
            .color(l.c("text-name")).shrink().wrap())
        .child(close);
    let body = col().key("whats-new-body").w_full().padding(18.0).gap(18.0).min_h(0.0).shrink()
        .scroll(ScrollSpec { stick_bottom: false })
        .children(s.home.splash_entries.iter().enumerate().map(|(index, entry)| release_notes(entry, p, index == 0, &s.settings_panel.settings.reply_size)));
    let foot = row().key("whats-new-foot").w_full().gap(10.0).pl(20.0).pr(16.0).pt(13.0).pb(12.0).center_y()
        .fill(l.c("bg-raised")).border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline"))
        .child(changelog_button(s, &l, "whats-new-all", changelog::SEE_EVERY)
            .on_press(|s: &mut State| {
                close_whats_new(s);
                crate::settings_panel::open(s);
                s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::WhatsNew);
            }))
        .child(controls::primary_button(&l, changelog::GOT_IT, false).key("whats-new-got-it").on_press(close_whats_new));
    crate::window_glass::frosted_surface(s, p.dark, panel).child(col().w_full().shrink().min_h(0.0).clip_rounded(radius)
        .child(head).child(body).child(foot))
}

pub(super) fn close_whats_new(s: &mut State) {
    s.home.splash_open = false;
    s.home.splash_closed = true;
}

pub(super) fn home_scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    crate::pages::show(s, crate::pages::Page::Home);
    s.home = Panel {
        current_version: "0.1.0".into(),
        seen_version: Some("0.0.1".into()),
        changelog: changelog::entries(changelog::NATIVE_CHANGELOG),
        changelog_shown: changelog::WHATS_NEW_PAGE,
        folder_path: None,
        ..Panel::default()
    };
    // Force splash for the scene from the embedded big mark.
    s.home.splash_entries = changelog::splash_entries(
        &s.home.changelog,
        s.home.seen_version.as_deref(),
        &s.home.current_version,
    )
    .into_iter()
    .cloned()
    .collect();
    s.home.splash_open = !s.home.splash_entries.is_empty();
}

/// The public `--scene home` used by the parity gate keeps the existing
/// Home fixture's presentation, but reads the paired fixture's saved route.
pub(super) fn home_parity_scene(s: &mut State) {
    home_scene(s);
    seed_saved_home_route(s);
}

fn seed_saved_home_route(s: &mut State) {
    // electron-refs.mjs home has newChat: 'codec': the saved new-chat route is Codec's
    // model, not the route of an addressed teammate (App.tsx:3880–3884).
    let codec = &s.teammates[s.selected];
    s.saved_home_setup = crate::read_saved_home_setup(&serde_json::json!({ "settings": {
        "newChatRoute": { "runtime": codec.runtime, "model": codec.model, "mode": "accept-edits" }
    }}));
}

pub(super) fn home_reference_scene(s: &mut State) {
    team_scene(s);
    s.teammates[s.selected].runs_in = "accept-edits".into();
    seed_saved_home_route(s);
    crate::scenes::seed_picture_agents(s);
    crate::pages::show(s, crate::pages::Page::Home);
}

pub(super) fn home_light_scene(s: &mut State) {
    home_scene(s);
    s.appearance = Some(false);
}

pub(super) fn board_scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    crate::pages::show(s, crate::pages::Page::Board);
    // Demo board rows.
    s.recent = vec![
        ConversationRow {
            id: "m_live".into(),
            teammate: "Codec".into(),
            title: "Wire the board".into(),
            started_by: "the person".into(),
            state: "running".into(),
            updated: "2026-11-10T12:00:00.000Z".into(),
        },
        ConversationRow {
            id: "m_ask".into(),
            teammate: "Codec".into(),
            title: "Needs a say-so".into(),
            started_by: "the person".into(),
            state: "running".into(),
            updated: "2026-11-10T12:05:00.000Z".into(),
        },
        ConversationRow {
            id: "m_done".into(),
            teammate: "Codec".into(),
            title: "Finished earlier".into(),
            started_by: "the person".into(),
            state: "completed".into(),
            updated: "2026-11-10T11:00:00.000Z".into(),
        },
    ];
    s.pending_approvals = vec![approval::Request {
        approval_id: "ask_demo".into(),
        mission_id: "m_ask".into(),
        runtime: "codex".into(),
        kind: approval::Kind::Command,
        summary: "Run a command".into(),
        detail: "ls -la".into(),
        cwd: Some("/tmp/demo".into()),
        requested_at: "2026-11-10T12:05:00.000Z".into(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        skippable: false, answer_in: None, claude_input: None,
        questions: Vec::new(),
    }];
    s.home.to_look_at.insert("m_done".into());
    update_board_asks(
        s,
        &s.pending_approvals.clone(),
    );
}

pub(super) fn board_light_scene(s: &mut State) {
    board_scene(s);
    s.appearance = Some(false);
}

pub(super) fn boot_scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    open_boot(s);
    // Deterministic demo rows for snaps (no live PATH dependence in the picture).
    s.home.boot = BootState {
        phase: boot_view::BootPhase::Probing,
        started_at: Some(0),
        context: Some(boot_view::BootContext {
            version: "0.1.0".into(),
            platform: "darwin".into(),
            workspace: "native".into(),
            branch: Some("exec/native".into()),
            clean: Some(true),
            ledger_path: "/Users/colin/Library/Application Support/Locust-native/mission-ledger"
                .into(),
            ledger_ok: true,
        }),
        probes: vec![
            boot_view::BootProbe {
                id: "codex".into(),
                bin: "codex".into(),
                product: "Codex".into(),
                at: 0,
                outcome: Some("ready"),
                version: Some("0.50.0".into()),
            },
            boot_view::BootProbe {
                id: "claude".into(),
                bin: "claude".into(),
                product: "Claude Code".into(),
                at: 0,
                outcome: Some("missing"),
                version: None,
            },
            boot_view::BootProbe {
                id: "opencode".into(),
                bin: "opencode".into(),
                product: "OpenCode".into(),
                at: 0,
                outcome: Some("ready"),
                version: None,
            },
        ],
        finished: Some((100, 2, 1)),
    };
    s.home.boot_view = Some(boot_view::boot_view(
        &s.home.boot,
        boot_view::BootPhase::Settled,
        800,
    ));
}

pub(super) fn boot_light_scene(s: &mut State) {
    boot_scene(s);
    s.appearance = Some(false);
}

pub(super) fn away_scene(s: &mut State) {
    home_scene(s);
    s.home.splash_open = false;
    s.home.away = Some(AwaySummary {
        since: "2026-11-10T01:00:00.000Z".into(),
        ran: vec![away::AwayItem {
            mission_id: "m1".into(),
            title: "Overnight polish".into(),
            at: "2026-11-10T06:12:00.000Z".into(),
            owner_id: None,
            routine_id: None,
        }],
        failed: vec![away::AwayItem {
            mission_id: "m2".into(),
            title: "Deploy check".into(),
            at: "2026-11-10T05:00:00.000Z".into(),
            owner_id: None,
            routine_id: None,
        }],
        missed: vec![],
        waiting: 1,
    });
    s.home.away_said = HashMap::from([
        ("m1".to_owned(), "Fixed 6 checks that had gone stale and found one real bug; the fixes wait in a copy for you to keep.".to_owned()),
        ("m2".to_owned(), "OpenCode's service refused the free model, so OpenCode stopped.".to_owned()),
    ]);
}

pub(super) fn away_light_scene(s: &mut State) {
    away_scene(s);
    s.appearance = Some(false);
}

pub(super) fn whatsnew_scene(s: &mut State) {
    team_scene(s);
    s.appearance = Some(true);
    // Both ends of the splash window must exist. This older entry is demo data only.
    let notes = format!(
        "{}\n## 0.0.1 - 2026-11-09\n\nEarlier preview.\n",
        changelog::NATIVE_CHANGELOG
    );
    s.home.changelog = changelog::entries(&notes);
    s.home.changelog_shown = changelog::WHATS_NEW_PAGE;
    // Settings shell only: the scene is a synthetic value and needs no data reads.
    crate::pages::show(s, crate::pages::Page::Settings);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::WhatsNew);
    s.home.seen_version = Some("0.0.1".into());
    s.home.current_version = "0.1.0".into();
    s.home.splash_entries = changelog::splash_entries(
        &s.home.changelog,
        s.home.seen_version.as_deref(),
        &s.home.current_version,
    )
    .into_iter()
    .cloned()
    .collect();
    s.home.splash_open = !s.home.splash_entries.is_empty();
}

pub(super) fn whatsnew_light_scene(s: &mut State) {
    whatsnew_scene(s);
    s.appearance = Some(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_open_expected_surfaces() {
        let mut s = State::default();
        home_scene(&mut s);
        assert!(crate::pages::is(&s, crate::pages::Page::Home));
        board_scene(&mut s);
        assert!(crate::pages::is(&s, crate::pages::Page::Board));
        assert!(s.home.asks.contains_key("m_ask"));
        boot_scene(&mut s);
        assert!(crate::pages::is(&s, crate::pages::Page::Boot));
        assert!(s.home.boot_view.is_some());
        whatsnew_scene(&mut s);
        assert!(s.home.splash_open);
        assert_eq!(s.home.splash_entries.len(), 1);
        assert!(s.settings_panel.error.is_empty());
    }

    #[test]
    fn board_allow_once_words() {
        assert_eq!(ALLOW_ONCE, "Allow once");
        assert_eq!(DENY, "Deny");
    }
}

#[cfg(test)]
#[path = "request_answered_on_board_tests.rs"]
mod request_answered_on_board_tests;

#[cfg(test)]
mod review_tests {
    use super::*;

    #[test]
    fn board_answers_all_conversations_through_channel_once_and_never_automatically() {
        let root = { static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0); let root = std::env::temp_dir().join(format!("home-board-channel-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))); let _ = std::fs::remove_dir_all(&root); root };
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        let _hook = native::hooks::install(store, None);
        let channel = native::approvals_channel();
        let handles: Vec<_> = ["board_one", "board_two"]
            .into_iter()
            .map(|mission| {
                let channel = channel.clone();
                std::thread::spawn(move || {
                    channel.ask_codex(
                        "review",
                        mission,
                        "item/commandExecution/requestApproval",
                        &serde_json::json!({"command":"echo synthetic"}),
                        serde_json::json!(1),
                        &|| false,
                    )
                })
            })
            .collect();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let waiting = loop {
            let waiting: Vec<_> = channel
                .waiting()
                .into_iter()
                .filter(|r| r.mission_id.starts_with("board_"))
                .collect();
            if waiting.len() == 2 {
                break waiting;
            }
            if std::time::Instant::now() >= deadline {
                let all: Vec<_> = channel.waiting().into_iter().map(|r| r.mission_id).collect();
                let got: Vec<String> = handles.into_iter().filter(|h| h.is_finished()).map(|h| format!("{:?}", h.join())).collect();
                panic!("two cards were not raised; waiting={all:?} finished={got:?}");
            }
            std::thread::yield_now();
        };
        let mut s = State::default();
        assert!(update_board_asks(&mut s, &waiting));
        assert!(!update_board_asks(&mut s, &waiting));
        assert!(s.pending_approvals.is_empty());
        let id = waiting[0].approval_id.clone();
        answer_board(&mut s, &id, true);
        assert_eq!(
            channel
                .waiting()
                .iter()
                .filter(|r| r.mission_id.starts_with("board_"))
                .count(),
            2
        );
        s.home.asks.get_mut(&waiting[0].mission_id).unwrap().shown -=
            std::time::Duration::from_secs(1);
        answer_board(&mut s, &id, true);
        answer_board(&mut s, &id, false);
        answer_board(&mut s, &waiting[1].approval_id, false);
        let decisions: Vec<_> = handles
            .into_iter()
            .map(|h| h.join().unwrap().unwrap())
            .collect();
        assert!(decisions.iter().any(|v| v["decision"] == "accept"));
        assert!(decisions.iter().any(|v| v["decision"] == "decline"));
        for mission in ["board_one", "board_two"] {
            assert_eq!(channel.take_recorded_for(mission).len(), 1);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// App.tsx:8599–8612, FirstLaunch.tsx:964–965. Opening Home retains
    /// the previous list and its answer until the real record work returns.
    #[test]
    fn job211_home_away_read_holds_its_previous_card_and_accepts_input() {
        use std::sync::mpsc;
        use std::time::Duration;
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!("fixture-away-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(root.clone());
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        away::write_attention_mark(&store, "2026-01-01T00:00:00Z").unwrap();
        let mut s = State::default();
        board_scene(&mut s);
        s.data = Some(store);
        s.browser.initialized = true;
        // A returning Home has an installed runtime and the normal message
        // box, rather than the no-agent first-launch layout.
        crate::scenes::seed_picture_agents(&mut s);
        s.engine_presentation_poll = true;
        s.engine_presentation_known = true;
        s.engine_presentation = Some(Arc::new(locust_core::engine_api::PresentationReads::default()));
        s.home.away = Some(AwaySummary {
            since: "2026-01-01T00:00:00Z".into(),
            ran: vec![away::AwayItem { mission_id: "m_done".into(), title: "Finished earlier".into(),
                at: "2026-11-10T11:00:00Z".into(), owner_id: None, routine_id: None }],
            failed: vec![], missed: vec![], waiting: 0,
        });
        s.home.away_said.insert("m_done".into(), "Earlier reading is still here.".into());
        let (called, calls) = mpsc::channel();
        let (released, release) = mpsc::channel();
        let release = Arc::new(std::sync::Mutex::new(release));
        s.home.away_test_read = Some(Arc::new(move |id| {
            called.send(id.to_owned()).unwrap();
            release.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
            Some(native::TurnRecords {
                path: Default::default(), metadata: serde_json::json!({"missionId":id}),
                events: vec![serde_json::json!({"type":"message.delta","payload":{"itemId":"m","operation":"replace","text":"New saved answer.","final":true}})],
                checkpoints: 0, incomplete: false,
            })
        }));
        let (wake, woke) = mpsc::channel();
        set_away_waker(&s, Arc::new(move || { let _ = wake.send(()); }));
        let mut rt = rune::Runtime::new(s, crate::view, (1440.0, 1500.0), rune::Env::new(true, 1.0));
        rt.set_system_reduced_motion(true);
        rt.poll = Some(|s, _, _| poll_away(s));
        rt.frame(0.0);
        let nav = if rt.find("sidebar-home-button").is_some() { "sidebar-home-button" } else { "rail-home-button" };
        assert!(rt.accessibility_action(nav, rune::accesskit::Action::Click, None));
        rt.frame(0.0);
        assert_eq!(calls.recv_timeout(Duration::from_secs(30)).unwrap(), "m_done");
        let shown = |rt: &rune::Runtime<State>, words: &str| rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(words));
        assert!(shown(&rt, "Earlier reading is still here."));
        assert!(!shown(&rt, "New saved answer."));
        assert!(rt.accessibility_action(nav, rune::accesskit::Action::Click, None));
        rt.frame(0.0);
        assert!(calls.try_recv().is_err(), "another Home press joins the same outstanding read");
        // Let the Home column settle its measured cover and footer before
        // clicking the drawn input. A real pointer press gets its own frame
        // (focus and caret are delivered there), then the keyboard speaks.
        for _ in 0..4 { rt.frame(0.1); }
        let (x,y) = rt.find("composer").expect("Home's composer remains mounted");
        assert!(rt.element_at(x,y).is_some_and(|hit| hit.key() == Some("composer") || hit.path().contains("/composer/")), "the drawn composer is reachable at its centre");
        rt.pointer_down(x,y);
        rt.pointer_up(x,y);
        rt.frame(0.016);
        assert!(rt.elements().iter().any(|e| !e.exiting && e.focused && e.key.as_deref() == Some("composer")), "the pointer focused the real input");
        rt.key(rune::Key::Text("While the reading waits".into()).into());
        rt.frame(0.0);
        assert_eq!(rt.state.draft.text, "While the reading waits");
        assert!(shown(&rt, "Earlier reading is still here."));
        assert!(woke.try_recv().is_err(), "no repeating worker wake");
        released.send(()).unwrap();
        woke.recv_timeout(Duration::from_secs(30)).expect("the reading wakes the window by itself");
        rt.frame(0.0);
        assert!(shown(&rt, "New saved answer."));
        assert!(!shown(&rt, "Earlier reading is still here."));
        assert_eq!(rt.state.draft.text, "While the reading waits");
        assert!(calls.try_recv().is_err(), "one record read for this visit");
    }

    /// The window opens on Home before any history is read. What ended while the person was away is said as soon as it
    /// is, not at their next press of Home (App.tsx:8609-8612 works it out whenever the list changes).
    #[test]
    fn home_opened_before_the_history_says_what_ended_once_the_history_lands() {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!("home-away-waits-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        away::write_attention_mark(&store, "2026-01-01T00:00:00Z").unwrap();
        let mut s = State::default();
        board_scene(&mut s);
        s.data = Some(store);
        let mut rows = std::mem::take(&mut s.recent);
        for row in &mut rows { row.state = "completed".into(); }
        let (wake, woke) = std::sync::mpsc::channel();
        set_away_waker(&s, Arc::new(move || { let _ = wake.send(()); }));
        s.home.away_test_read = Some(Arc::new(|_| None));
        let read = |s: &mut State| {
            woke.recv_timeout(std::time::Duration::from_secs(30)).expect("the away reading wakes its window");
            poll_away(s);
        };
        show_home(&mut s);
        read(&mut s);
        assert!(s.home.away.as_ref().is_none_or(|said| said.ran.is_empty()), "nothing is known to have ended yet");
        history_landed(&mut s);
        assert!(!s.home.away_job.is_pending(), "no history has landed: nothing to read again");
        s.recent = rows;
        history_landed(&mut s);
        read(&mut s);
        assert!(!s.home.away.as_ref().expect("said without another press of Home").ran.is_empty());
        history_landed(&mut s);
        assert!(!s.home.away_job.is_pending(), "once is enough");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A routine that missed its time is news by itself, and the check that writes it down can come after Home's read.
    #[test]
    fn home_says_a_routine_was_missed_as_soon_as_the_miss_is_written() {
        let root = std::env::temp_dir().join(format!("home-away-missed-{}-{}", std::process::id(), locust_core::invariants::unique_nanos()));
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        away::write_attention_mark(&store, "2026-01-01T00:00:00Z").unwrap();
        let save = |history: serde_json::Value| {
            let routine = serde_json::json!({
                "routineId": "rt_digest", "teammateId": "codec", "steps": ["Read"], "runs": 0, "learnedFrom": [],
                "route": {"runtime": "codex", "mode": "ask"}, "name": "Morning digest",
                "schedule": {"kind": "daily", "at": "08:00"}, "createdAt": "2025-12-01T00:00:00.000Z", "paused": false,
                "history": history,
            });
            std::fs::write(store.root().join("routines.json"), serde_json::json!({"schemaVersion": 1, "routines": [routine]}).to_string()).unwrap();
        };
        save(serde_json::json!([]));
        let mut s = State::default();
        s.data = Some(store.clone());
        let (wake, woke) = std::sync::mpsc::channel();
        set_away_waker(&s, Arc::new(move || { let _ = wake.send(()); }));
        s.home.away_test_read = Some(Arc::new(|_| None));
        let read = |s: &mut State| {
            woke.recv_timeout(std::time::Duration::from_secs(30)).expect("the away reading wakes its window");
            poll_away(s);
        };
        show_home(&mut s);
        read(&mut s);
        assert!(s.home.away.is_none(), "nothing is missed yet");
        save(serde_json::json!([{"kind": "missed", "dueAt": "2026-01-02T08:00:00.000Z", "recordedAt": "2026-01-03T09:00:00.000Z"}]));
        routines_moved(&mut s);
        read(&mut s);
        let missed = &s.home.away.as_ref().expect("the miss is news on its own").missed;
        assert_eq!((missed.len(), missed[0].name.as_str()), (1, "Morning digest"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn away_counts_conversations_once_across_continued_turns() {
        let root = { static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0); let root = std::env::temp_dir().join(format!("home-away-grouping-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))); let _ = std::fs::remove_dir_all(&root); root };
        let store = store::Store::new(root.join("native"), root.join("electron")).unwrap();
        away::write_attention_mark(&store, "2026-01-01T00:00:00Z").unwrap();
        let mut s = State::default();
        board_scene(&mut s);
        s.data = Some(store);
        s.recent[0].state = "completed".into();
        s.recent[1].state = "completed".into();
        s.ledger_summaries.insert(
            "m_ask".into(),
            ledger::Summary {
                parent: Some("m_live".into()),
                words: String::new(),
                mission_id: "m_ask".into(),
                title: String::new(),
                runtime: "codex".into(),
                model: String::new(),
                created_at: "2026-11-10T12:05:00Z".into(),
                running: false,
                failed: false,
                updated: "2026-11-10T12:05:00Z".into(),
                ..Default::default()
            },
        );
        let (wake, woke) = std::sync::mpsc::channel();
        set_away_waker(&s, std::sync::Arc::new(move || { let _ = wake.send(()); }));
        s.home.away_test_read = Some(Arc::new(|_| None));
        refresh_away(&mut s);
        woke.recv_timeout(std::time::Duration::from_secs(30)).expect("Home's away reading wakes its window");
        poll_away(&mut s);
        let summary = s.home.away.as_ref().unwrap();
        assert_eq!(summary.ran.len(), 2);
        assert_eq!(summary.waiting, 1);
        s.sidebar_query.text = "no matches".into();
        assert_eq!(recent_as_missions(&s).len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod finish_review_tests {
    use super::*;
    #[test]
    fn finishes_while_elsewhere_wait_and_opening_clears_the_mark() {
        let mut s = State::default();
        board_scene(&mut s);
        s.home.to_look_at.clear();
        let mut next = s.recent.clone();
        next[0].state = "completed".into();
        next[1].state = "cancelled".into();
        record_finishes(&mut s, &next);
        assert_eq!(s.home.to_look_at, HashSet::from(["m_live".into()]));
        s.recent = next;
        opened(&mut s, "m_live");
        assert!(s.home.to_look_at.is_empty());
        assert!(!crate::pages::is(&s, crate::pages::Page::Board));
    }
}

/// The system's own folder dialog; the folder chosen becomes the one Locust has open (Home's Choose folder, and the
/// message box's + menu).
pub(super) fn choose_folder(tx: &mut Tx) {
    let options = rune::FileDialogOptions { title: "Choose a project folder".into(), ..Default::default() };
    tx.open_folder(options, |s: &mut State, answer, tx| {
        s.workspace_notice=None;
        let path=match answer {
            Ok(Some(path))=>path,
            Ok(None)=>return,
            Err(_)=>{
                s.workspace_notice=Some("The folder could not be chosen. The workspace is unchanged.".into());
                return;
            }
        };
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        if let Err(e) = crate::pages::open_project_folder(s, &path, &now, tx) {
            s.workspace_notice=Some(e);
        }
    });
}

/// App.tsx:10796–10802 and shell.css:4977–4985,10609–10617.
/// The picker failure keeps the same words in the main column; only a
/// project-less window needs the direct Choose folder retry.
pub(super) fn workspace_notice_view(s:&State,p:&Palette)->Option<El>{
    let words=s.workspace_notice.as_ref()?;
    let l=crate::look::controls::Look::of(p);
    let amber=l.c("amber-text");
    let mut notice=row().key("workspace-picker-notice").w_full().min_w(0.0).center_y().gap(l.t.px("space-3"))
        .pl(l.t.px("space-4")).border_sides([0.0,0.0,0.0,2.0],l.c("border-card")).border_layout()
        .role("alert").child(crate::look::controls::glyph(&l,&crate::look::icons::SHIELD,12.0,Some(amber)).a11y_hidden())
        .child(text(words.clone()).font(type_::BODY).color(amber).grow(1.0).shrink().min_w(0.0).wrap_anywhere());
    if s.home.folder_path.is_none(){
        notice=notice.child(crate::look::controls::button(&l,"Choose folder",crate::look::controls::Tone::Neutral,false)
            .key("workspace-picker-retry").shrink_weight(0.0)
            .on_press_tx(|s:&mut State,tx:&mut Tx|{
                if s.home.folder_path.is_none() && s.workspace_notice.is_some() {
                    crate::restored_folders_card::choose_workspace(s,tx);
                }
            }));
    }
    Some(notice)
}

#[cfg(test)]
mod renderer_runtime_tests {
    use super::*;
    #[test]
    fn is_judged_by_the_route_it_is_set_to_use() {
        assert_eq!(runtime_of_teammate(&State::default(), "tm_wisp", Some("claude")), Some("claude"));
    }
    fn with_missions(missions: &[(&str, &str)]) -> State {
        let mut s = State::default();
        for (i, (phase, runtime)) in missions.iter().enumerate() {
            let id = format!("mission_{i}");
            s.people_panel.team["missionOwners"][&id] = serde_json::json!("tm_wisp");
            s.ledger_summaries.insert(id.clone(), ledger::Summary { mission_id:id,
                runtime:(*runtime).into(), running:*phase == "running", updated:format!("2026-09-14T00:00:0{}Z", 9-i), ..Default::default() });
        }
        s
    }
    #[test]
    fn still_prefers_a_running_mission_then_a_past_one_over_the_route() {
        for (missions, expected) in [
            (vec![("running", "codex")], "codex"),
            (vec![("completed", "cursor")], "cursor"),
            (vec![("completed", "cursor"), ("running", "opencode")], "opencode"),
        ] {
            assert_eq!(runtime_of_teammate(&with_missions(&missions), "tm_wisp", Some("claude")), Some(expected));
        }
    }
    #[test]
    fn is_judged_by_nothing_when_it_has_neither_missions_nor_a_route() {
        assert_eq!(runtime_of_teammate(&State::default(), "tm_wisp", None), None);
    }
    #[test]
    fn home_and_team_judge_the_recorded_runtime_before_the_saved_route() {
        use locust_core::agents::{Found, Auth, Probe};
        for home in [true, false] {
            let mut s = with_missions(&[("completed", "codex")]);
            crate::team_scene(&mut s);
            s.teammates.truncate(1);
            s.teammates[0].id = "tm_wisp".into();
            s.teammates[0].name = "Wisp".into();
            s.teammates[0].runtime = Some("claude".into());
            s.teammates[0].busy = false;
            s.people_panel.team["teammates"] = serde_json::json!([{
                "teammateId":"tm_wisp", "name":"Wisp", "role":"Docs & QA", "route":{"runtime":"claude"}
            }]);
            s.settings_panel.agents = Some([("claude", false), ("codex", true)].into_iter().map(|(id, ready)| Found {
                id:id.into(), display_name:id.into(), installed:true, version:Some("1.0.0".into()),
                auth:if ready {Auth::Authenticated} else {Auth::Unauthenticated}, ready,
                status:if ready {Probe::Ready} else {Probe::AuthRequired}, unsupported_note:None,
                through_cli:false, checking:false,
            }).collect());
            let mut rt = rune::Runtime::new((s,home), |(s,home),_| if *home { home_view(s,&Palette::new(true)) }
                else { crate::people_panel::view(s,&Palette::new(true)) }, (1200.0,1800.0),rune::Env::new(true,1.0));
            rt.frame(0.0);
            let shown = rt.elements().into_iter().filter_map(|e|e.text).collect::<Vec<_>>().join("\n");
            assert!(shown.contains("Wisp"), "home={home}: {shown}");
            assert!(!shown.contains("Sign-in needed"), "home={home}: {shown}");
            assert!(!shown.contains("Needs you"), "home={home}: {shown}");
        }
    }
    #[test]
    fn runtime_ownership_uses_ids_even_when_another_teammate_has_the_same_name() {
        let s = with_missions(&[("running", "codex")]);
        assert_eq!(runtime_of_teammate(&s, "tm_other", Some("claude")), Some("claude"));
    }

    #[test]
    fn home_caption_and_cards_share_one_summary_pass() {
        let mut s = State::default();
        crate::team_scene(&mut s);
        for (id, owner, updated, running, runtime) in [
            ("a", "codec", "2", true, "claude"),
            ("b", "codec", "2", true, "opencode"),
            ("c", "codec", "3", false, "cursor"),
            ("d", "argon", "4", true, ""),
            ("e", "argon", "3", true, "codex"),
            ("f", "argon", "5", false, "cursor"),
            ("g", "someone_else", "9", true, "codex"),
        ] {
            s.people_panel.team["missionOwners"][id] = serde_json::json!(owner);
            s.ledger_summaries.insert(id.into(), ledger::Summary {
                mission_id: id.into(),
                updated: updated.into(),
                runtime: runtime.into(),
                running,
                ..Default::default()
            });
        }
        s.recent = [("a", "4"), ("d", "2"), ("e", "6")].into_iter().map(|(id, updated)| ConversationRow {
            id: id.into(),
            updated: updated.into(),
            teammate: String::new(),
            title: String::new(),
            started_by: String::new(),
            state: "completed".into(),
        }).collect();
        s.mission_owners.insert("a".into(), "codec".into());
        s.mission_owners.insert("e".into(), "scout".into());
        s.live_faces.last_at_by_mission.insert("a".into(), "5".into());
        s.live_faces.last_at_by_mission.insert("e".into(), "3".into());

        let work = home_teammate_work(&s);
        assert_eq!(work["codec"].runtime.resolve(None), Some("claude"), "the lower id wins the running tie");
        assert_eq!(work["argon"].runtime.resolve(None), Some("cursor"), "an unnamed newest run falls back to the newest named record");
        assert_eq!(work["scout"].runtime.resolve(Some("opencode")), Some("opencode"));
        assert_eq!(work["codec"].last_worked, Some("5"), "the live event wins over the list");
        assert_eq!(work["argon"].last_worked, Some("6"), "a listed owner still gets the row");
        assert_eq!(work["scout"].last_worked, Some("6"), "the live owner also gets that row");

        let summaries = s.ledger_summaries.len();
        let mut rt = rune::Runtime::new(s, |s, _| home_view(s, &Palette::new(true)), (1200.0, 1800.0), rune::Env::new(true, 1.0));
        HOME_SUMMARY_VISITS.with(|n| n.set(0));
        HOME_BUILDS.with(|n| n.set(0));
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("home-card-codec").is_some() && rt.find("home-card-argon").is_some() && rt.find("home-card-scout").is_some());
        let builds = HOME_BUILDS.with(std::cell::Cell::get);
        assert!(builds > 0);
        assert_eq!(HOME_SUMMARY_VISITS.with(std::cell::Cell::get), summaries * builds);
    }
    #[test]
    fn home_and_team_draw_the_signed_out_warning_and_presence_from_the_same_status() {
        use locust_core::agents::{Found, Auth, Probe};
        for home in [true, false] {
            let mut s = State::default();
            crate::team_scene(&mut s);
            s.teammates.truncate(1);
            let mate = &mut s.teammates[0];
            mate.id = "tm_wisp".into(); mate.name = "Wisp".into(); mate.role = "Docs & QA".into();
            mate.runtime = Some("claude".into()); mate.busy = false;
            s.people_panel.team = serde_json::json!({"teammates":[{"teammateId":"tm_wisp","name":"Wisp","role":"Docs & QA","route":{"runtime":"claude"}}]});
            s.settings_panel.agents = Some([("claude", false), ("codex", true)].into_iter().map(|(id, ready)| Found {
                id:id.into(), display_name:id.into(), installed:true, version:None,
                auth:if ready {Auth::Authenticated} else {Auth::Unauthenticated}, ready,
                status:if ready {Probe::Ready} else {Probe::AuthRequired}, unsupported_note:None, through_cli:false, checking:false,
            }).collect());
            let v = teammate_status(&s, "tm_wisp", false, Some("claude"), "Docs & QA");
            assert_eq!(v.status, "blocked");
            assert_eq!(teammate_status_color(&v, &Palette::new(true)), Palette::new(true).red);
            let mut rt = rune::Runtime::new((s,home), |(s,home),_| if *home { home_view(s,&Palette::new(true)) }
                else { crate::people_panel::view(s,&Palette::new(true)) }, (1200.0,1800.0),rune::Env::new(true,1.0));
            rt.frame(0.0);
            let elements = rt.elements();
            // Home's card says it beside the name, mid-line (HomeTeam.tsx, homeTeamState `lowerFirst`); Team says it as a line.
            let said = if home { "sign-in needed" } else { "Sign-in needed" };
            assert!(elements.iter().any(|e| e.text.as_deref() == Some(said)), "home={home}");
            // Home's card has no presence dot (HomeTeam.tsx:112-141): its name says the state, and Team's face keeps its mark.
            let blocked = elements.iter().any(|e| e.label.as_deref() == Some("blocked"));
            if home {
                assert!(!blocked, "no dot before the role");
                assert!(elements.iter().any(|e| e.key.as_deref() == Some("home-card-tm_wisp") && e.label.as_deref().is_some_and(|name| name.to_lowercase().contains("sign-in needed"))));
            } else {
                assert!(blocked);
            }
            assert!(!elements.iter().any(|e| e.text.as_ref().is_some_and(|t| t.contains("Docs & QA · idle"))), "home={home}");
        }
    }

    #[test]
    fn approval_presence_uses_cached_owner_ids_and_stays_distinct_from_a_sign_in_wall() {
        let mut s = State::default();
        s.people_panel.team = serde_json::json!({"missionOwners":{"m1":"tm_wisp","m2":"tm_other"}});
        s.home.waiting_for.insert("m1".into(), "A decision".into());
        let v = teammate_status(&s, "tm_wisp", true, Some("codex"), "Builder");
        assert_eq!(v.status, "approval-needed");
        assert_eq!(v.label, "Builder · waiting on you");
        assert_eq!(v.presence, "approval");
        assert_eq!(teammate_status_color(&v, &Palette::new(true)), Palette::new(true).amber);
        assert_eq!(teammate_section(&s, "tm_wisp", true, Some("codex")), crate::team_board::Section::NeedsYou);
        let other = teammate_status(&s, "tm_other", false, Some("codex"), "Docs & QA");
        assert_eq!(other.status, "idle");
        assert_eq!(other.presence, "none");
        assert_eq!(teammate_section(&s, "tm_other", false, Some("codex")), crate::team_board::Section::Ready);
    }

}

#[cfg(test)]
#[path = "whats_new_tests.rs"]
mod whats_new_tests;

#[cfg(test)]
#[path = "home_install_first_tests.rs"]
mod home_install_first_tests;

#[cfg(test)]
#[path = "home_cover_status_tests.rs"]
mod home_cover_status_tests;

#[cfg(test)]
#[path = "home_team_cards_tests.rs"]
mod home_team_cards_tests;

#[cfg(test)]
#[path = "cover_ink_tests.rs"]
mod cover_ink_tests;
#[cfg(test)]
#[path = "home_cover_ported_tests.rs"]
mod home_cover_ported_tests;

#[cfg(test)]
#[path = "home_cover_tests.rs"]
mod home_cover_tests;

#[cfg(test)]
#[path = "home_team_one_grid_tests.rs"]
mod home_team_one_grid_tests;

#[cfg(test)]
#[path = "home_agents_fold_tests.rs"]
mod home_agents_fold_tests;

#[cfg(test)]
#[path = "home_panel_notice_tests.rs"]
mod cover_notice_tests;

#[cfg(test)]
#[path = "home_lockup_tests.rs"]
mod home_lockup_tests;

#[cfg(test)]
#[path = "cover_lighting_wake_tests.rs"]
mod cover_lighting_wake_tests;

#[cfg(test)]
#[path = "home_lockup_power_tests.rs"]
mod home_lockup_power_tests;

#[cfg(test)]
#[path = "home_cover_rest_tests.rs"]
mod home_cover_rest_tests;

#[cfg(test)]
#[path = "home_beam_tests.rs"]
mod home_beam_tests;

#[cfg(test)]
#[path = "whats_new_reads_tests.rs"]
mod whats_new_reads_tests;

#[cfg(test)]
#[path = "away_on_home_tests.rs"]
mod away_on_home_tests;

#[cfg(test)]
#[path = "home_free_tag_tests.rs"]
mod home_free_tag_tests;

#[cfg(test)]
#[path = "home_names_the_model_tests.rs"]
mod home_names_the_model_tests;

#[cfg(test)]
#[path = "home_leads_with_the_team_tests.rs"]
mod home_leads_with_the_team_tests;

#[cfg(test)]
#[path = "empty_home_team_tests.rs"]
mod empty_home_team_tests;

#[cfg(test)]
#[path = "changelog_reads_tests.rs"]
mod changelog_reads_tests;

#[cfg(test)]
#[path = "board_drawn_tests.rs"]
mod board_drawn_tests;

#[cfg(test)]
#[path = "board_window_tests.rs"]
mod board_window_tests;
#[cfg(test)]
#[path = "board_card_runtime_mark_tests.rs"]
mod board_card_runtime_mark_tests;

#[cfg(test)]
#[path = "page_starter_tests.rs"]
mod page_starter_tests;

#[cfg(test)]
#[path = "home_starter_compares_tests.rs"]
mod home_starter_compares_tests;

#[cfg(test)]
#[path = "home_starters_job111_tests.rs"]
mod home_starters_job111_tests;

#[cfg(test)]
mod home_issue_starter_tests {
    use super::*;
    use std::path::PathBuf;

    // case: offers Start from an issue on Home only when the folder has issues to read
    #[test]
    fn offers_start_from_an_issue_on_home_only_when_the_folder_has_issues_to_read() {
        let make_state = |ready: bool| {
            let mut s = State::default();
            crate::pages::show(&mut s, crate::pages::Page::Home);
            s.teammates = vec![locust_core::engine::Teammate {
                id: "tm_wren".into(),
                name: "Wren".into(),
                role: "Code & Migrations".into(),
                runtime: Some("codex".into()),
                model: None,
                account: None,
                busy: false,
                runs_in: "ask".into(),
                folder: Some("/tmp/acme-hearth".into()),
            }];
            crate::scenes::seed_picture_agents(&mut s);
            if ready {
                s.issues.ready = Some((PathBuf::from("/tmp/acme-hearth"), true));
            }
            s
        };

        let mut rt_absent = rune::Runtime::new(
            make_state(false),
            |s, _| home_view(s, &Palette::new(true)),
            (1200.0, 1400.0),
            rune::Env::new(true, 1.0),
        );
        rt_absent.frame(0.0);
        let absent_words: String = rt_absent.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
        assert!(!absent_words.contains("Start from an issue"), "{absent_words}");
        assert!(rt_absent.find("home-start-from-issue").is_none());

        let mut rt_present = rune::Runtime::new(
            make_state(true),
            |s, _| home_view(s, &Palette::new(true)),
            (1200.0, 1400.0),
            rune::Env::new(true, 1.0),
        );
        rt_present.frame(0.0);
        let present_words: String = rt_present.elements().into_iter().filter_map(|e| e.text).collect::<Vec<_>>().join("\n");
        assert!(present_words.contains("Start from an issue"), "{present_words}");
        assert!(!present_words.contains("Compare models on: Start from an issue"));
        let (x, y) = rt_present.find("home-start-from-issue").expect("Start from an issue chip");
        rt_present.pointer_down(x, y);
        rt_present.pointer_up(x, y);
        rt_present.frame(0.0);
        // App.tsx:10117,3037–3045 opens the issue list on Home, without choosing a conversation.
        assert!(crate::pages::is(&rt_present.state, crate::pages::Page::Home));
        // The press was this chip's own, not a starter's beside it: no prompt was put in the box, no compare opened.
        assert!(rt_present.state.draft.text.is_empty(), "the issue chip puts nothing in the message box");
        assert!(rt_present.state.compare.picks.is_empty(), "and opens no comparison");
    }

    // Opening the Board takes Home's place: Home closes as the Board opens (merge check, Leftovers 1).
    #[test]
    fn opening_the_board_closes_home() {
        let mut s = State::default();
        crate::pages::show(&mut s, crate::pages::Page::Home);
        open_board(&mut s);
        assert!(crate::pages::is(&s, crate::pages::Page::Board), "the Board is open");
        assert!(!crate::pages::is(&s, crate::pages::Page::Home), "and Home is not drawn over it");
    }

    #[test]
    fn board_request_command_uses_the_code_face() {
        let mut s = State::default();
        crate::pages::show(&mut s, crate::pages::Page::Board);
        s.recent = vec![ConversationRow {
            id: "m_cmd".into(),
            teammate: String::new(),
            title: "Check files".into(),
            started_by: "native".into(),
            state: "running".into(),
            updated: chrono::Utc::now().to_rfc3339(),
        }];
        s.home.asks.insert(
            "m_cmd".into(),
            BoardAsk {
                approval_id: "ap_cmd".into(),
                kind: "command".into(),
                command: Some("ls -la".into()),
                where_: Some("apps/native".into()),
                shown: std::time::Instant::now(),
            },
        );
        let mut rt = rune::Runtime::new(
            s,
            |s, _| board_view(s, &Palette::new(true)),
            (1200.0, 1200.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let el = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("board-command-ap_cmd"))
            .expect("board command element");
        assert_eq!(el.text.as_deref().map(|t| t.replace('\u{2060}', "")).as_deref(), Some("ls -la"));
        // shell.css:12121 `font: var(--lc-text-mono-caption) / 1.5 var(--lc-font-mono)`: one line of it is that tall.
        assert_eq!(type_::BOARD_COMMAND.family, rune::Family::Mono, "board request command uses the code face (lc-mono)");
        assert!((el.rect[3] - type_::BOARD_COMMAND.line_height).abs() < 0.6, "{:?}", el.rect);
    }
}

#[cfg(test)]
#[path = "home_folder_strip_tests.rs"]
mod home_folder_strip_tests;

#[cfg(test)]
#[path = "free_promise_window_tests.rs"]
mod free_promise_window_tests;

#[cfg(test)]
#[path = "home_account_marks_case_tests.rs"]
mod home_account_marks_case_tests;

#[cfg(test)]
#[path = "home_ready_count_tests.rs"]
mod home_ready_count_tests;

#[cfg(test)]
#[path = "home_team_ported_tests.rs"]
mod home_team_ported_tests;

#[cfg(test)]
#[path = "away_board_ported_tests.rs"]
mod away_board_ported_tests;

#[cfg(test)]
#[path = "whats_new_port_tests.rs"]
mod whats_new_port_tests;

#[cfg(test)]
mod first_launch_tests {
    use super::*;
    use locust_core::agents::{Auth, Found, Probe};
    use rune::{ElementInfo, Env, FontSmoothing, Runtime};

    fn first_launch_state() -> State {
        let mut s = State::default();
        s.browser.initialized = true;
        s.scene_live_now_ms = Some(1_700_000_000_000);
        crate::pages::show(&mut s, crate::pages::Page::Home);
        s
    }

    fn ready(id: &str, name: &str) -> Found {
        Found {
            id: id.to_owned(), display_name: name.to_owned(), installed: true, version: Some("2.1.0".into()),
            auth: Auth::NotApplicable, ready: true, status: Probe::Ready, unsupported_note: None,
            through_cli: false, checking: false,
        }
    }

    fn draw(s: State, dark: bool, smoothing: FontSmoothing, view: fn(&State, &mut rune::Cx<State>) -> El) -> Runtime<State> {
        let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(smoothing);
        let mut rt = Runtime::with_text(s, view, (1215.0, 2400.0), Env::new(dark, 1.0), fonts);
        rt.frame(0.0);
        rt
    }

    fn launch(s: State, dark: bool, smoothing: FontSmoothing) -> Runtime<State> {
        draw(s, dark, smoothing, |s, cx| home_view(s, &Palette::new(cx.system_dark())))
    }

    fn visible(rt: &Runtime<State>, key: &str) -> ElementInfo {
        rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("FirstLaunch must draw {key}"))
    }

    fn close_to(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.2, "{actual}pt did not match {expected}pt");
    }

    fn click(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no control {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    }

    #[test]
    fn a_folded_home_starts_at_the_hairline_and_show_all_opens_its_accounts() {
        // case: FirstLaunch.tsx:657–696 and shell.css:6467–6496,6756–6764,7029–7044,26060–26063.
        for dark in [true, false] {
            for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
                let mut s = first_launch_state();
                s.settings_panel.agents = Some(vec![ready("opencode", "OpenCode")]);
                let mut rt = launch(s, dark, smoothing);
                let l = crate::look::controls::Look::new(dark);
                let head = visible(&rt, "home-agents-folded");
                let title = visible(&rt, "home-agents-title");
                let note = visible(&rt, "home-agents-ready");
                let show = visible(&rt, "home-agents-show-all");
                close_to(head.border_width, 1.0);
                assert_eq!(head.border, l.c("border-hairline"));
                close_to(show.rect[1] - head.rect[1], 13.0);
                close_to(title.rect[3], 13.0 * 1.55);
                close_to(note.rect[3], 11.0 * 1.55);
                let mark = visible(&rt, "home-agents-mark-opencode");
                assert_eq!(mark.rect[2..], [21.0, 21.0]);
                assert!(mark.focusable);
                assert_eq!(title.text_color, Some(l.c("text-secondary")));
                assert_eq!(note.text_color, Some(l.c("green-text")));
                assert_eq!(show.label.as_deref(), Some("Show all"));
                assert!(show.focusable);
                click(&mut rt, "home-agents-show-all");
                assert!(rt.state.home.agents_open, "the actual Show all press opens the list");
                assert!(rt.find("home-agents-show-all").is_none());
            }
        }
    }

    #[test]
    fn a_show_all_press_that_lands_after_home_is_left_opens_nothing() {
        // case: FirstLaunch.tsx:657–696: Show all exists only on Home, so a press drawn there and landing after the
        // page changed (a page change between the frame and the press) must not open Home's accounts.
        let mut s = first_launch_state();
        s.settings_panel.agents = Some(vec![ready("opencode", "OpenCode")]);
        let mut rt = launch(s, true, FontSmoothing::Off);
        let (x, y) = rt.find("home-agents-show-all").expect("Show all is drawn on Home");
        crate::pages::show(&mut rt.state, crate::pages::Page::Conversation);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016); // the press is queued and runs on this frame, on the handler drawn on Home
        assert!(!rt.state.home.agents_open, "a press on the old Home frame changes nothing once Home is gone");
    }

    #[test]
    fn folded_show_all_eases_and_stops_without_waking_the_cover() {
        // case: shell.css:7029–7044 — scope just the real accounts fold so the independent moving cover cannot hold a frame.
        let mut s = first_launch_state();
        s.settings_panel.agents = Some(vec![ready("opencode", "OpenCode")]);
        let mut rt = draw(s, true, FontSmoothing::Off, |s, cx| home_agents(s, &Palette::new(cx.system_dark())));
        let (x, y) = rt.find("home-agents-show-all").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.0);
        rt.frame(f64::from(crate::look::motion::CONTROL_HOVER_SECONDS) / 2.0);
        let mid = visible(&rt, "home-agents-show-all").hover;
        assert!(mid > 0.0 && mid < 1.0, "Show all should cross an intermediate hover frame, got {mid}");
        for _ in 0..16 { rt.frame(0.02); }
        assert_eq!(visible(&rt, "home-agents-show-all").hover, 1.0);
        assert!(!rt.frame(0.02), "folded accounts is idle at the end of hover");
        rt.pointer_move(2.0, 130.0);
        for _ in 0..16 { rt.frame(0.02); }
        assert_eq!(visible(&rt, "home-agents-show-all").hover, 0.0);
        assert!(!rt.frame(0.02), "folded accounts is idle once the pointer leaves");
    }

    #[test]
    fn no_folder_is_an_amber_horizontal_receipt_and_choose_opens_the_folder_picker() {
        // case: FirstLaunch.tsx:449–461,485–497 and shell.css:3423–3463,25913–25953.
        for dark in [true, false] {
            for smoothing in [FontSmoothing::On, FontSmoothing::Off] {
                let mut rt = launch(first_launch_state(), dark, smoothing);
                let l = crate::look::controls::Look::new(dark);
                let card = visible(&rt, "home-folder-strip");
                let head = visible(&rt, "home-folder-label");
                let path = visible(&rt, "home-folder-path");
                let button = visible(&rt, "home-choose-folder");
                assert_eq!((card.border, card.fill), (l.c("amber-border"), l.c("amber-tint")));
                assert_eq!(head.text.as_deref(), Some("No folder chosen"));
                assert_eq!(head.text_color, Some(l.c("text-secondary")));
                assert_eq!(path.text_color, Some(l.c("text-primary")));
                close_to(head.rect[3], 12.0 * 1.55);
                close_to(path.rect[1] - head.rect[1] - head.rect[3], 2.0);
                close_to(button.rect[1] + button.rect[3] * 0.5, card.rect[1] + card.rect[3] * 0.5);
                assert!(button.rect[0] > head.rect[0] + head.rect[2], "Choose folder is at the right, not below");
                click(&mut rt, "home-choose-folder");
                assert_eq!(rt.file_dialog().expect("Choose folder requests the host picker").0, rune::FileDialogKind::Folder);
                let mut made = first_launch_state();
                made.home.folder_path = Some("/fixture/Locust".into());
                made.home.folder_invented = true;
                let rt = launch(made, dark, smoothing);
                let card = visible(&rt, "home-folder-strip");
                assert_eq!((card.border, card.fill), (l.c("border-card"), l.c("bg-raised")));
                assert_eq!(visible(&rt, "home-folder-path").help.as_deref(), Some("/fixture/Locust"));
            }
        }
    }

    #[test]
    fn the_loading_sentence_leaves_when_the_first_discovery_arrives() {
        // case: FirstLaunch.tsx:890–915 and shell.css:5767–5781 — one centered mono claim before the answer.
        for dark in [true, false] {
            let mut rt = launch(first_launch_state(), dark, FontSmoothing::Off);
            let claim = visible(&rt, "home-discovery-claim");
            assert_eq!(claim.text.as_deref(), Some("looking for the AI agents on this machine"));
            assert_eq!(claim.text_color, Some(crate::look::tokens(dark).color("text-muted")));
            close_to(claim.rect[3], 13.0 * 1.7);
            assert!(rt.find("home-agents").is_none());
            rt.update(|s, tx| {
                tx.instant();
                s.settings_panel.agents = Some(vec![ready("opencode", "OpenCode")]);
            });
            rt.frame(0.0);
            assert!(rt.find("home-discovery-claim").is_none());
            assert!(rt.find("home-intro").is_some());
            assert!(rt.find("home-agents").is_some());
        }
    }

    // FirstLaunch.tsx:891–897; App.tsx:3748–3765. Drive the real discovery
    // request and receipt, not a painted fixture's error flag.
    #[test]
    fn failed_first_discovery_says_so_and_later_failures_keep_the_true_list() {
        use locust_core::discovery_service::{DiscoveryService, Seams};
        use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
        use std::time::{Duration, Instant};

        let true_list = vec![ready("opencode", "OpenCode")];
        for dark in [true, false] {
            let calls = Arc::new(AtomicUsize::new(0));
            let worker_calls = calls.clone();
            let worker_list = true_list.clone();
            let service = crate::agents_section::use_discovery(DiscoveryService::new(Seams {
                probe: Box::new(move || {
                    if worker_calls.fetch_add(1, Ordering::SeqCst) == 1 {
                        worker_list.clone()
                    } else {
                        panic!("synthetic discovery error")
                    }
                }),
                now: Box::new(|| 0),
                ttl_ms: 10_000,
                held: Box::new(|| None),
            }));
            let mut rt = launch(first_launch_state(), dark, FontSmoothing::Off);
            let ask = |rt: &mut Runtime<State>, failed: bool| {
                service.invalidate();
                rt.update(|s, _| crate::agents_section::request(s));
                let until = Instant::now() + Duration::from_secs(30);
                loop {
                    rt.update(|s, _| { crate::agents_section::poll(s); });
                    if rt.state.settings_panel.agents_discovery_error == failed
                        && !rt.state.settings_panel.agents_job.is_pending()
                    {
                        break;
                    }
                    assert!(Instant::now() < until, "discovery receipt did not land");
                    std::thread::sleep(Duration::from_millis(2));
                }
                rt.frame(0.0);
            };
            ask(&mut rt, true);
            assert!(rt.state.settings_panel.agents.is_none());
            let claim = visible(&rt, "home-discovery-claim");
            assert_eq!(claim.text.as_deref(), Some("Locust could not look for AI agents — nothing of yours was read"));
            assert_eq!(claim.text_color, Some(crate::look::tokens(dark).color("text-muted")));

            ask(&mut rt, false);
            assert_eq!(rt.state.settings_panel.agents.as_ref(), Some(&true_list));
            assert!(rt.find("home-discovery-claim").is_none());
            assert!(rt.find("home-agents").is_some());

            ask(&mut rt, true);
            assert_eq!(rt.state.settings_panel.agents.as_ref(), Some(&true_list));
            assert!(rt.find("home-discovery-claim").is_none());
            assert!(rt.find("home-agents").is_some());
            assert_eq!(calls.load(Ordering::SeqCst), 3);
        }
    }

    #[test]
    fn the_inline_free_button_only_picks_the_home_composer_model() {
        // case: FirstLaunch.tsx:915–955, App.tsx:10055–10060,6382–6403, shell.css:4029–4037,5776–5781,6427–6435.
        let mut s = first_launch_state();
        s.settings_panel.agents = Some(vec![ready("claude", "Claude Code"), ready("opencode", "OpenCode")]);
        let id = "launch-fixture";
        let model = "opencode/test-free";
        s.teammates = vec![Teammate { id: id.into(), name: "Mira".into(), role: "Code".into(),
            runtime: Some("claude".into()), model: None, account: None, busy: false, runs_in: "ask".into(), folder: None }];
        s.selected = 0;
        s.models.insert(crate::LEDGER_TARGET.into(), vec![locust_core::engine::Models {
            teammate: None, runtime: "opencode".into(), model: None, effort: None,
            models: vec![locust_core::engine::Model { id: model.into(), name: "Free fixture".into(), efforts: vec![] }],
        }]);
        let mut rt = launch(s, true, FontSmoothing::Off);
        let intro = visible(&rt, "home-intro");
        assert!(intro.text.as_deref().is_some_and(|t| t.ends_with(" Use a free model")));
        assert_eq!(intro.text_color, Some(crate::look::tokens(true).color("text-muted")));
        close_to(intro.rect[3], 13.0 * 1.7);
        click(&mut rt, "Use a free model");
        let chosen = &rt.state.page_picks[&(crate::pages::Page::Home, crate::LEDGER_TARGET.into())];
        assert_eq!((chosen.runtime.as_deref(), chosen.model.as_str()), (Some("opencode"), model));
        assert!(rt.state.picks.is_empty());
        assert!(rt.state.flight.is_none() && !rt.state.sending.is_pending(), "choosing never sends");
        assert!(rt.find("Use a free model").is_none(), "the choice cannot be pressed when already on OpenCode");
    }

    #[test]
    fn an_opencode_that_is_not_ready_offers_no_free_model_even_with_one_listed() {
        // case: status.ts:1626-1638 (freeStartStillFree: not ready = unknown) and FirstLaunch.tsx:942-950 (the
        // button only on 'yes'): OpenCode installed but not signed in says it works without an account, with no button.
        let mut s = first_launch_state();
        let mut opencode = ready("opencode", "OpenCode");
        opencode.ready = false;
        opencode.status = Probe::AuthRequired;
        s.settings_panel.agents = Some(vec![ready("claude", "Claude Code"), opencode]);
        let id = "launch-fixture";
        s.teammates = vec![Teammate { id: id.into(), name: "Mira".into(), role: "Code".into(),
            runtime: Some("claude".into()), model: None, account: None, busy: false, runs_in: "ask".into(), folder: None }];
        s.selected = 0;
        s.models.insert(crate::LEDGER_TARGET.into(), vec![locust_core::engine::Models {
            teammate: None, runtime: "opencode".into(), model: None, effort: None,
            models: vec![locust_core::engine::Model { id: "opencode/test-free".into(), name: "Free fixture".into(), efforts: vec![] }],
        }]);
        let rt = launch(s, true, FontSmoothing::Off);
        let intro = visible(&rt, "home-intro");
        assert!(intro.text.as_deref().is_some_and(|t| t.ends_with("OpenCode works without one.")), "{:?}", intro.text);
        assert!(rt.find("Use a free model").is_none(), "no free choice until OpenCode answers ready");
    }

    #[test]
    fn a_real_unreadable_roster_reports_the_unchanged_file_under_its_rule() {
        // case: an-empty-home-offers-a-team.test.tsx, FirstLaunch.tsx:972–977 and shell.css:20725–20749,5776–5781.
        // The real store read fails, with no fake setter for the result used by the window.
        let id = locust_core::native::uuid_v4().unwrap();
        let path = std::env::temp_dir().join(format!("locust-launch-roster-{id}"));
        std::fs::create_dir(&path).unwrap();
        struct RosterDir(std::path::PathBuf);
        impl Drop for RosterDir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let fixture = RosterDir(path);
        let data = crate::store::Store::new(fixture.0.join("native"), fixture.0.join("electron")).unwrap();
        let roster = data.root().join("teammates.json");
        std::fs::create_dir_all(roster.parent().unwrap()).unwrap();
        std::fs::write(&roster, "{not a roster").unwrap();
        let mut s = first_launch_state();
        s.org = crate::org::load_org(&data);
        assert!(s.org.teammates_org_unreadable);
        let rt = launch(s, false, FontSmoothing::Off);
        let card = visible(&rt, "home-roster-notice");
        let happened = visible(&rt, "home-roster-happened");
        let safe = visible(&rt, "home-roster-safe");
        assert_eq!(card.role, "status");
        assert_eq!(card.border_width, 2.0);
        assert_eq!(happened.text.as_deref(), Some(ROSTER_UNREADABLE));
        assert_eq!(safe.text.as_deref(), Some(ROSTER_SAFE));
        assert_eq!(happened.text_color, Some(crate::look::tokens(false).color("text-muted")));
        close_to(safe.rect[1] - happened.rect[1] - happened.rect[3], 4.0);
        assert!(rt.find("home-templates-top").is_none());
        assert_eq!(std::fs::read_to_string(roster).unwrap(), "{not a roster");
    }
}

#[cfg(test)]
#[path = "away_board_job101_tests.rs"]
mod away_board_job101_tests;

#[cfg(test)]
#[path = "home_team_templates_job111_tests.rs"]
mod home_team_templates_job111_tests;

#[cfg(test)]
#[path = "home_first_hour_tests.rs"]
mod home_first_hour_tests;

#[cfg(test)]
#[path = "home_look_cast_tests.rs"]
mod home_look_cast_tests;

#[cfg(test)]
#[path = "home_cover_motion_window_tests.rs"]
mod home_cover_motion_window_tests;

#[cfg(test)]
#[path = "home_cover_size_tests.rs"]
mod home_cover_size_tests;

#[cfg(test)]
#[path = "home_team_template_126_cases.rs"]
mod home_team_template_126_cases;

#[cfg(test)]
#[path = "home_board_pet_tests.rs"]
mod home_board_pet_tests;

#[cfg(test)]
#[path = "team_templates_parity_tests.rs"]
mod team_templates_parity_tests;

#[cfg(test)]
mod away_when_history_lands_tests {
    use super::*;

    /// Home opens before any history is read, so "since you were away" has nothing to count; the window's own look
    /// takes it up once the first conversations are in, and only once.
    #[test]
    fn the_away_line_is_read_again_when_the_first_history_lands() {
        let mut s = State::default();
        crate::home_panel::home_reference_scene(&mut s);
        s.demo = false;
        let rows = std::mem::take(&mut s.recent);
        assert!(!rows.is_empty(), "the scene has conversations");
        show_home(&mut s);
        assert!(s.home.away_waits);
        let mut rt = Box::new(rune::Runtime::new(s, crate::view, (1219.0, 800.0), rune::Env::new(true, 1.0)));
        rt.update(|s, tx| { crate::poll(s, 0.0, tx); });
        rt.frame(0.0);
        assert!(rt.state.home.away_waits, "nothing has landed yet");
        rt.update(move |s, tx| { s.recent = rows; crate::poll(s, 0.1, tx); });
        rt.frame(0.016);
        assert!(!rt.state.home.away_waits, "the window's look takes it up");
    }
}
