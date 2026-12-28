//! Retained Quick Ask panel. All engine and ledger I/O stays off the UI thread.
//!
//! A send goes out through Engine::start. Once that returns a conversation_id, the
//! panel follows the conversation through ledger::Session, the way main.rs's
//! ledger_tick does, so the answer streams in as it is written. Engine::reply is
//! only the fallback, used when the ledger folder cannot be read.
use crate::engine::{self, Engine, Reply, Started, Teammate};
use crate::ledger::{self, Item};
use crate::{Palette, markdown_style};
use crate::look::type_;
use rune::{
    Align, App, AppHandle, AppSpec, Chrome, Cx, DisplayTarget, El, Key, KeyEvent, Latest,
    OverlayPlacement, RunOptions, ScreenEdge, ScrollSpec, Shortcut, TextEdit, Tx, Waker,
    WindowOptions, WindowSpec, col, el, row, text, text_input,
};
use rune_kit::Markdown;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

const WIDTH: f32 = 680.0;
const MAX_HEIGHT: f32 = 520.0;
const UNAVAILABLE: &str = "Locust isn't running, or 'Let your other AI apps use Locust' is off.";
const MAX_FLIGHT_AGE: Duration = Duration::from_secs(30 * 60);
const STOPPED: &str = "Stopped watching after 30 minutes; the turn goes on in Locust";

// Same cadence as main.rs's ledger_tick (now + 0.25) while the panel is drawn.
const LEDGER_VISIBLE: Duration = Duration::from_millis(250);
// Hidden, nobody sees the text grow; only the end matters.
const LEDGER_HIDDEN: Duration = Duration::from_secs(2);
// Hidden, a running tip does not need the folder listed again (that only finds follow-up
// files, which Quick Ask never makes): at most one scan per this long. A finished tip is
// always rescanned by Session, and that ends the flight anyway.
const HIDDEN_RESCAN: Duration = Duration::from_secs(30);
// start_conversation has returned, but the ledger file may not be flushed yet.
const LEDGER_FIRST: Duration = Duration::from_millis(400);
// A missing ledger file this soon after the follow began is "starting", not an error.
const LEDGER_STARTING: Duration = Duration::from_secs(3);
// The ledger has no event we can read as "an approval or question is pending", so a turn
// that has not ended but wrote nothing for this long is shown as quiet.
const QUIET_WAITING: Duration = Duration::from_secs(60);
// Re-ask pace while quiet or waiting for the person (3 s shown, 15 s hidden), for both follow modes.
const WAITING_VISIBLE: Duration = Duration::from_secs(3);
const WAITING_HIDDEN: Duration = Duration::from_secs(15);
// After a failed ledger read, retry at this pace whether shown or hidden.
const LEDGER_ERROR_RETRY: Duration = Duration::from_secs(1);
// A readable folder that still cannot give us this conversation (no file, bad
// read) for this long counts as "ledger unavailable" and we fall back to reply.
const LEDGER_GRACE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq)]
enum Activity {
    Working,
    WaitingForYou,
    // The turn has not ended and has said nothing for QUIET_WAITING: a long command, or a card waiting in Locust. The
    // ledger does not say which.
    Quiet,
}

// How the answer of a flight is being followed.
enum Follow {
    // The send has not returned a conversation_id yet.
    Starting,
    // Streaming from the ledger (the normal path).
    Ledger(Box<LedgerFollow>),
    // Fallback: Engine::reply polling, with the Retry machinery below.
    Reply,
}

struct LedgerFollow {
    // None while a background job owns the Session; its landing hands it back
    // (main.rs does the same, so the Session's byte offsets and header cache survive).
    session: Option<ledger::Session>,
    // Last time a read succeeded (or the follow began). Drives the grace period.
    healthy: Instant,
    // When the follow began; a missing file is only "starting" for LEDGER_STARTING after it.
    begun: Instant,
    // When the last poll landed; None until the first one.
    last: Option<Instant>,
    // True after a failed read, to retry at LEDGER_ERROR_RETRY.
    erred: bool,
}

struct Flight {
    teammate_id: String,
    name: String,
    conversation_id: Option<String>,
    // Tags the send's result, so a result of an older flight never lands in a newer one.
    serial: u64,
    started_at: Instant,
    unsent: Option<String>,
    follow: Follow,
}

#[derive(Clone, Copy)]
enum RetryKind {
    Immediate,
    Working,
    Approval,
}

#[derive(Clone, Copy)]
struct Retry {
    since: Instant,
    kind: RetryKind,
}

// Why a ledger read failed. Decided on the worker thread, from what Session::poll already
// found out, so nothing lists the folder a second time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadFail {
    // The folder itself could not be listed (or the id is unusable): use Engine::reply.
    Unreadable,
    // The folder is fine but this conversation's file is not there (yet).
    Missing,
    // Anything else (a bad read of the file).
    Other,
}

// Both outcomes return the Session so a transient error never rebuilds it
// (as main.rs's LedgerAnswer).
type StreamAnswer = Result<(ledger::Session, ledger::Snapshot), Box<(ledger::Session, ReadFail)>>;
// Tagged with the flight serial (send) or the conversation id (reply) they were asked for.
type StartAnswer = (u64, Result<Started, String>);
type ReplyAnswer = (String, Result<Reply, String>);

// Public only because scenes() returns AppSpec<State>; its fields stay private.
pub struct State {
    app: Option<AppHandle<State>>,
    // Last visibility requested by this module; native visibility is read for toggles.
    visible: bool,
    demo: bool,
    appearance: Option<bool>,
    font_settings: locust_core::workspace_settings::WorkspaceSettings,
    font_job: Latest<Option<locust_core::workspace_settings::WorkspaceSettings>>,
    top: f32,
    teammates: Vec<Teammate>,
    selected: usize,
    draft: TextEdit,
    // The field holds the words of a send that failed: showing the window again keeps them.
    restored: bool,
    question: String,
    answer: Option<String>,
    answer_name: String,
    // A failed turn (or a failed send). Only a new send clears it.
    error: Option<String>,
    // list_teammates failures. Kept apart so reloading the team never touches `error`/`notice`.
    team_error: Option<String>,
    notice: Option<String>,
    next_serial: u64,
    retry: Option<Retry>,
    // Reads of the reply in a row that could not reach Locust.
    reply_misses: u8,
    activity: Activity,
    flight: Option<Flight>,
    team: Latest<Result<(Engine, bool, Vec<Teammate>), String>>,
    // The Locust the team came from, and whether it is the native engine (its ledgers are in the native folder).
    engine: Option<(Engine, bool)>,
    sending: Latest<StartAnswer>,
    waiting: Latest<ReplyAnswer>,
    stream: Latest<StreamAnswer>,
    /// The system's reduced-motion setting as the last view read it: the working word stands still under it.
    reduced_motion: std::cell::Cell<bool>,
    /// This window's clock at its last poll, in seconds, taken to the start of its step: where the working word's sweep
    /// stands.
    frame_clock: f64,
    /// The sweep's next step this window has a wake for (`working_shimmer::next_step_wake`).
    sweep_wake: Option<i64>,
    /// Where the working word's sweep stands, painted with no rebuild (`working_shimmer::Peaks`).
    peaks: crate::working_shimmer::Peaks,
}

impl Default for State {
    fn default() -> Self {
        Self {
            app: None,
            visible: false,
            demo: false,
            appearance: None,
            font_settings: Default::default(),
            font_job: Latest::default(),
            top: 160.0,
            teammates: Vec::new(),
            selected: 0,
            draft: TextEdit::new(""),
            restored: false,
            question: String::new(),
            answer: None,
            answer_name: String::new(),
            error: None,
            team_error: None,
            notice: None,
            next_serial: 0,
            retry: None,
            reply_misses: 0,
            activity: Activity::Working,
            flight: None,
            team: Latest::default(),
            engine: None,
            sending: Latest::default().own_workers(),
            waiting: Latest::default(),
            stream: Latest::default(),
            reduced_motion: std::cell::Cell::new(false),
            frame_clock: 0.0,
            sweep_wake: None,
            peaks: Default::default(),
        }
    }
}

fn setup(s: &mut State, waker: Waker) {
    s.team.set_waker(waker.clone());
    s.font_job.set_waker(waker.clone());
    s.sending.set_waker(waker.clone());
    s.waiting.set_waker(waker.clone());
    s.stream.set_waker(waker);
    // The hidden launcher's prepared first frame must not contact the engine.
}

fn begin_show(s: &mut State) {
    begin_show_at(s, Instant::now());
}

fn begin_show_at(s: &mut State, now: Instant) {
    s.visible = true;
    if !s.restored { s.draft.clear(); }
    s.draft.focused = true;
    expire(s, now);
    if !s.demo && !s.font_job.is_pending() {
        s.font_job.request((), |()| locust_core::native::store().and_then(|store| locust_core::workspace_settings::load(&store).ok()));
    }

    // Fix: a re-show never restarts a pending load or reloads an active flight.
    if s.flight.is_none() && !s.team.is_pending() {
        // Only the team-load error: a failed turn or the 30-minute notice stays visible.
        s.team_error = None;
        if !s.demo {
            s.team.request((), |()| reach());
        }
    }
    // Keep the previous exchange and any timeout notice until a new send.
}

fn stop_watching(s: &mut State) {
    s.sending.cancel();
    s.waiting.cancel();
    // A cancelled Latest never lands, so a late ledger result cannot revive a stopped flight.
    s.stream.cancel();
    s.flight = None;
    s.retry = None;
}

fn expire(s: &mut State, now: Instant) -> bool {
    if s.flight
        .as_ref()
        .is_some_and(|f| now.saturating_duration_since(f.started_at) >= MAX_FLIGHT_AGE)
    {
        // Fix: a watchdog also ends requests that never return, without stopping Locust.
        stop_watching(s);
        s.notice = Some(STOPPED.into());
        return true;
    }
    false
}

fn hide(s: &mut State) {
    // Fix: chord and blur share this path; both keep observing the active exchange.
    s.visible = false;
    s.draft.focused = false;
    if let Some(app) = &s.app {
        app.hide();
    }
}

fn toggle(s: &mut State, tx: &mut Tx) {
    // Fix: query Rune's published native visibility instead of trusting the requested flag.
    let shown = s
        .app
        .as_ref()
        .map(|app| app.is_visible())
        .unwrap_or(s.visible);
    if shown {
        hide(s);
        return;
    }

    begin_show(s);
    // Showing shortens the poll interval (2 s hidden -> 250 ms), so re-arm the timer
    // now instead of waiting out a wake that was scheduled while hidden.
    arm_deadline(s, Instant::now(), tx);
    if let Some(app) = &s.app {
        app.place(
            DisplayTarget::Primary,
            OverlayPlacement::Edge {
                edge: ScreenEdge::Top,
                margin: s.top,
                align: Align::Center,
                inset: 0.0,
            },
        );
        // Fix: queue a show in either path. Keep activate last: Rune coalesces requests,
        // and activate itself is Open(token), so a later tokenless open would lose the token.
        app.show();
        if let Some(token) = tx.activation_token() {
            app.activate(token);
        } else {
            app.open();
        }
    }
}

fn cycle(s: &mut State, backwards: bool) {
    // Fix: the header and composer stay attached to the teammate still answering.
    if s.flight.is_some() {
        return;
    }
    let count = s.teammates.len();
    if count == 0 {
        return;
    }
    let current = s.selected.min(count - 1);
    s.selected = if backwards {
        if current == 0 { count - 1 } else { current - 1 }
    } else if current + 1 == count {
        0
    } else {
        current + 1
    };
    s.draft.focused = true;
}

fn error_words(words: String) -> String {
    // Fix: Engine returns String errors. Match only its exact local/transport failures;
    // HTTP refusals, malformed responses, and tool refusals retain Locust's own words.
    if words == engine::NOT_ON
        || words == "Locust's data folder could not be found on this computer."
        || words
            == "Locust isn't running, or isn't taking requests from other apps right now. Open Locust and try again."
    {
        UNAVAILABLE.into()
    } else {
        words
    }
}

// A failed turn (or send): ends the flight and shows why.
fn show_failure(s: &mut State, words: String) {
    stop_watching(s);
    s.notice = None;
    s.error = Some(error_words(words));
}

// A failed team load: touches nothing else, so it cannot wipe a turn's failure or notice.
/// Which Locust Quick Ask asks, chosen as the window chooses (native::choose): Electron's door when it answers; else
/// the native window's own door when it is open, so the turn runs in that window and can be stopped there; else this
/// panel runs the turn itself with the native engine. Returns whether the one chosen is the native engine.
pub(crate) fn reach() -> Result<(Engine, bool, Vec<Teammate>), String> {
    use locust_core::{door::Door, native};
    if !native::forced() {
        match Engine::local().and_then(|engine| engine.teammates().map(|team| (engine, team))) {
            Ok((engine, team)) => return Ok((engine, false, team)),
            Err(words) if !native::door_unreachable(&words) => return Err(words),
            Err(_) => {}
        }
    }
    if let Some(connection) = Door::native_connection().filter(|path| path.exists()) {
        let engine = Engine::new(connection);
        match engine.teammates() {
            Ok(team) => return Ok((engine, true, team)),
            Err(words) if !native::door_unreachable(&words) => return Err(words),
            Err(_) => {}
        }
    }
    // Joined to the one engine, a turn this panel starts runs there: its card shows in the window and is answered
    // there, in the teammate's own mode. Only when the engine cannot be joined does a turn run in this process, where
    // nothing can show a card: then it runs in Ask, and a card it still raises is refused at once (deny_own_cards).
    crate::join_engine(false)?;
    let shared = locust_core::engine_api::shared();
    let engine = Engine::direct(Door::native_tools(!shared)?);
    let team = engine.teammates()?;
    Ok((engine, true, team))
}

/// What a card raised by a turn this panel runs itself is refused with.
pub(crate) const QUICK_DENY: &str = "Quick Ask ran this turn on its own and cannot show approvals. Ask from the Locust window to allow actions.";

/// Refuses every card waiting in this process: each belongs to a turn Quick Ask ran itself, and nothing can show it.
fn deny_own_cards(s: &mut State) -> bool {
    let waiting = locust_core::engine_api::api().waiting();
    for card in &waiting {
        let _ = locust_core::engine_api::api().decide(&card.approval_id, locust_core::approval::Decision::Deny, Some(QUICK_DENY.into()));
    }
    if waiting.is_empty() {
        return false;
    }
    s.notice = Some(QUICK_DENY.into());
    true
}

fn show_team_failure(s: &mut State, words: String) {
    s.team_error = Some(error_words(words));
}

fn land_team(s: &mut State, result: Result<Vec<Teammate>, String>) {
    // Fix: a load started before sending may land afterward; ignore it during the flight.
    // In particular, a failed refresh cannot replace the team or end observation.
    if s.flight.is_some() {
        return;
    }
    match result {
        Ok(team) if !team.is_empty() => {
            let selected_id = s.teammates.get(s.selected).map(|t| t.id.clone());
            s.selected = selected_id
                .as_deref()
                .and_then(|id| team.iter().position(|t| t.id == id))
                .or_else(|| team.iter().position(|t| t.name == "Codec"))
                .unwrap_or(0);
            s.teammates = team;
            s.team_error = None;
        }
        Ok(_) => {
            s.teammates.clear();
            s.selected = 0;
            // A reachable engine with no teammates is not a connection failure.
            show_team_failure(s, "No teammates are available in Locust.".into());
        }
        Err(words) => show_team_failure(s, words),
    }
}

fn send(s: &mut State, tx: &mut Tx) {
    send_at(s, tx, Instant::now());
}

fn send_at(s: &mut State, tx: &mut Tx, now: Instant) {
    expire(s, now);
    if let Some(flight) = &s.flight {
        // Fix: Enter explains why it cannot send and leaves all new typing intact.
        s.notice = Some(format!(
            "{} is still answering. Esc stops watching.",
            flight.name,
        ));
        tx.scroll_to_bottom("quick-messages");
        return;
    }
    if s.demo || s.draft.text.trim().is_empty() {
        return;
    }
    let Some(teammate) = s.teammates.get(s.selected) else {
        if s.team.is_pending() {
            s.notice = Some("Loading teammates… Press Enter again when ready.".into());
        } else {
            show_team_failure(s, "No teammates are available in Locust.".into());
        }
        return;
    };

    // Existing loaded teammates remain usable while a refresh is pending.
    let id = teammate.id.clone();
    let name = teammate.name.clone();
    let message = s.draft.text.clone();

    let serial = start_flight(s, id.clone(), name, message.clone(), now);
    let engine = s.engine.as_ref().map(|(e, _)| e.clone());
    s.sending
        .request((id, message, serial), move |(id, message, serial)| {
            let engine = match engine {
                Some(engine) => Ok(engine),
                None => reach().map(|(engine, _, _)| engine),
            };
            (serial, engine.and_then(|engine| engine.start(&id, &message, None, None)))
        });
    arm_deadline(s, now, tx);
}

// The state change of a send, apart from dispatching it. Whatever was watched before is
// stopped first, so no handle of an older flight can land into this one.
fn start_flight(
    s: &mut State,
    teammate_id: String,
    name: String,
    message: String,
    now: Instant,
) -> u64 {
    stop_watching(s);
    s.next_serial += 1;
    let serial = s.next_serial;
    s.question = message.clone();
    s.answer = None;
    s.answer_name.clear();
    s.error = None;
    s.team_error = None;
    s.notice = None;
    s.activity = Activity::Working;
    s.flight = Some(Flight {
        teammate_id,
        name,
        conversation_id: None,
        serial,
        started_at: now,
        unsent: Some(message),
        follow: Follow::Starting,
    });
    s.draft.clear();
    s.restored = false;
    s.reply_misses = 0;
    serial
}

fn restore_failed_draft(s: &mut State, message: String) {
    // Fix: prepend failed text without discarding anything typed after dispatch.
    let draft = if s.draft.text.is_empty() {
        message
    } else {
        format!("{message}\n\n{}", s.draft.text)
    };
    s.draft.replace_text(draft);
    s.restored = true;
}

fn land_started(s: &mut State, tag: u64, result: Result<Started, String>, now: Instant) {
    if expire(s, now) {
        return;
    }
    // Only the flight this send belongs to, and only while it is still waiting for its id.
    let current = s
        .flight
        .as_ref()
        .is_some_and(|f| f.serial == tag && matches!(f.follow, Follow::Starting));
    if !current {
        return;
    }
    match result {
        Ok(started) => {
            if let Some(flight) = s.flight.as_mut() {
                flight.conversation_id = Some(started.conversation_id);
                flight.unsent = None;
            }
            // A native turn's ledger is in the native folder; Electron's in Electron's (crate::ledger_dir).
            let dir = if s.engine.as_ref().is_some_and(|(_, native)| *native) {
                locust_core::native::store().and_then(|store| store.ledger_dir().ok())
            } else {
                crate::ledger_dir()
            };
            begin_follow(s, dir, now);
        }
        Err(words) => {
            let unsent = s.flight.as_mut().and_then(|f| f.unsent.take());
            if let Some(message) = unsent {
                restore_failed_draft(s, message);
            }
            show_failure(s, words);
        }
    }
}

// Choose how to follow the conversation. `dir` is injected so tests can use a temp
// folder; production passes crate::ledger_dir(). Readability is NOT probed here: that
// would touch the disk on the UI thread. The first job reports it instead.
fn begin_follow(s: &mut State, dir: Option<PathBuf>, now: Instant) {
    let Some(flight) = s.flight.as_mut() else {
        return;
    };
    let id = flight.conversation_id.clone().unwrap_or_default();
    match dir {
        // Session::poll would refuse an unsafe id with InvalidInput; skip the pointless poll.
        Some(dir) if ledger::safe_id(&id) => {
            let session = ledger::Session::new(dir, id);
            flight.follow = Follow::Ledger(Box::new(LedgerFollow {
                session: Some(session),
                healthy: now,
                begun: now,
                last: None,
                erred: false,
            }));
            s.retry = None;
        }
        _ => fall_back_to_reply(s, now),
    }
}

// Engine::reply is kept only for this: the ledger folder (or id) cannot be used.
fn fall_back_to_reply(s: &mut State, now: Instant) {
    if let Some(flight) = s.flight.as_mut() {
        flight.follow = Follow::Reply;
    }
    // Engine::reply reports its own activity; do not carry the ledger's over.
    s.activity = Activity::Working;
    s.retry = Some(Retry {
        since: now,
        kind: RetryKind::Immediate,
    });
}

fn retry_due(s: &State) -> Option<Instant> {
    let retry = s.retry?;
    let delay = match retry.kind {
        RetryKind::Immediate => Duration::ZERO,
        RetryKind::Working => Duration::from_millis(500),
        // Fix: visibility changes adjust an already scheduled approval retry too.
        RetryKind::Approval => {
            if s.visible {
                WAITING_VISIBLE
            } else {
                WAITING_HIDDEN
            }
        }
    };
    Some(retry.since + delay)
}

fn ledger_interval(visible: bool, waiting: bool) -> Duration {
    match (visible, waiting) {
        (true, false) => LEDGER_VISIBLE,
        (false, false) => LEDGER_HIDDEN,
        (true, true) => WAITING_VISIBLE,
        (false, true) => WAITING_HIDDEN,
    }
}

// When the next ledger read is due. Computed from the last landing and the CURRENT
// visibility, so showing or hiding moves an already scheduled poll (like Approval above).
// None while a job owns the Session: its landing wakes us through the Latest waker.
fn ledger_due(s: &State) -> Option<Instant> {
    let Follow::Ledger(f) = &s.flight.as_ref()?.follow else {
        return None;
    };
    f.session.as_ref()?;
    Some(match f.last {
        // The file may not be flushed the instant start_conversation returns.
        None => f.healthy + LEDGER_FIRST,
        Some(last) => {
            last + if f.erred {
                LEDGER_ERROR_RETRY
            } else {
                ledger_interval(s.visible, matches!(s.activity, Activity::WaitingForYou | Activity::Quiet))
            }
        }
    })
}

fn request_reply(s: &mut State) {
    // Engine::reply belongs to the fallback only; any other mode has nothing to re-ask.
    if !s
        .flight
        .as_ref()
        .is_some_and(|f| matches!(f.follow, Follow::Reply))
    {
        s.retry = None;
        return;
    }
    let Some(id) = s
        .flight
        .as_ref()
        .and_then(|f| f.conversation_id.clone())
        .filter(|id| !id.is_empty())
    else {
        show_failure(s, "No active conversation ID; stopped watching".into());
        return;
    };
    s.retry = None;
    let engine = s.engine.as_ref().map(|(e, _)| e.clone());
    s.waiting.request(id, move |id| {
        let engine = match engine {
            Some(engine) => Ok(engine),
            None => reach().map(|(engine, _, _)| engine),
        };
        let result = engine.and_then(|engine| engine.reply(&id, 20));
        (id, result)
    });
}

// Move the Session onto a worker for one poll (as main.rs does with ledger_job).
fn request_stream(s: &mut State) {
    // Hidden, a running tip is not re-listed more than every HIDDEN_RESCAN.
    let rescan = if s.visible {
        ledger::RESCAN
    } else {
        HIDDEN_RESCAN
    };
    let taken = match s.flight.as_mut().map(|f| &mut f.follow) {
        Some(Follow::Ledger(f)) => f.session.take(),
        _ => None,
    };
    let Some(mut session) = taken else { return };
    session.set_rescan(rescan);
    s.stream.request((), move |()| match session.poll() {
        Ok(snapshot) => Ok((session, snapshot)),
        Err(error) => {
            // Session::poll already listed the folder (or failed to); do not list it again.
            let fail = if !session.dir_listed() {
                ReadFail::Unreadable
            } else if error.kind() == std::io::ErrorKind::NotFound {
                ReadFail::Missing
            } else {
                ReadFail::Other
            };
            Err(Box::new((session, fail)))
        }
    });
}

// The assistant text of THIS turn: everything after the last user message, joined.
// Session also yields earlier turns of a continued chain; Quick Ask never continues one,
// but the cut keeps that safe. Tool, plan and note items are left out of the answer.
fn streamed_text(items: &[Item]) -> String {
    let from = items
        .iter()
        .rposition(|i| matches!(i, Item::User(_)))
        .map_or(0, |i| i + 1);
    items
        .iter()
        .skip(from)
        .filter_map(|i| match i {
            Item::Assistant { text, .. } if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

// Locust's own words for a failed run: the ledger's last error note.
fn failure_words(items: &[Item], name: &str) -> String {
    items
        .iter()
        .rev()
        .find_map(|i| match i {
            Item::Note { level, text } if level == "error" && !text.trim().is_empty() => {
                Some(text.clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| format!("{name} stopped before finishing."))
}

// The conversation ended in the ledger: show the final text (or the failure) and stop.
fn finish_stream(s: &mut State, snapshot: &ledger::Snapshot, tx: &mut Tx) {
    let name = s
        .flight
        .as_ref()
        .map(|f| f.name.clone())
        .unwrap_or_default();
    let body = streamed_text(&snapshot.items);
    stop_watching(s);
    s.answer_name = name.clone();
    s.notice = None;
    s.answer = (!body.is_empty()).then_some(body);
    s.error = if snapshot.failed {
        // A failed run keeps whatever text streamed before it failed.
        Some(failure_words(&snapshot.items, &name))
    } else if s.answer.is_none() {
        Some(format!(
            "{name} finished without an answer. Open Locust to see the conversation.",
        ))
    } else {
        None
    };
    tx.scroll_to_bottom("quick-messages");
}

// True when a turn that has not ended has been silent for QUIET_WAITING. It may be a long
// command or a card waiting for the person: ledger.rs reads no event for a pending approval
// or question (its types are message.delta, tool/step.*, plan.updated, adapter.diagnostic,
// route.limit_detected and run.*), so the window claims neither.
fn quiet_after(quiet: Option<Duration>) -> bool {
    quiet.is_some_and(|quiet| quiet >= QUIET_WAITING)
}

// Returns whether anything drawn changed, so an unchanged poll does not redraw.
fn land_stream(s: &mut State, result: StreamAnswer, tx: &mut Tx, now: Instant) -> bool {
    if expire(s, now) {
        return true;
    }
    // Same guard as main.rs: a result for another conversation, or for a flight that has
    // since fallen back or ended, is dropped.
    let anchor = match &result {
        Ok((session, _)) => session.anchor().to_owned(),
        Err(error) => error.0.anchor().to_owned(),
    };
    let current = s.flight.as_ref().and_then(|f| match &f.follow {
        Follow::Ledger(_) => f.conversation_id.clone(),
        _ => None,
    });
    if current.as_deref() != Some(anchor.as_str()) {
        return false;
    }

    let (session, snapshot) = match result {
        Ok(read) => read,
        Err(error) => {
            let (session, fail) = *error;
            return land_read_failure(s, session, fail, now);
        }
    };
    // Snapshot::running also turns false when the file merely goes quiet for 15 minutes.
    // Only the ledger's own run.completed / run.failed / run.cancelled ends the flight
    // here; a quiet turn goes on until the 30-minute watchdog (expire) stops it.
    if session.tip_ended() {
        finish_stream(s, &snapshot, tx);
        return true;
    }

    let activity = if quiet_after(session.tip_quiet(SystemTime::now())) {
        Activity::Quiet
    } else {
        Activity::Working
    };
    let body = streamed_text(&snapshot.items);
    if let Some(flight) = s.flight.as_mut() {
        s.answer_name = flight.name.clone();
        if let Follow::Ledger(f) = &mut flight.follow {
            f.session = Some(session);
            f.last = Some(now);
            f.healthy = now;
            f.erred = false;
        }
    }
    let answer = (!body.is_empty()).then_some(body);
    // stick_bottom on quick-messages follows the growing text; no explicit scroll.
    let changed = s.answer != answer || s.activity != activity;
    s.activity = activity;
    s.answer = answer;
    changed
}

// A failed ledger read. Returns false: nothing drawn changed.
fn land_read_failure(
    s: &mut State,
    session: ledger::Session,
    fail: ReadFail,
    now: Instant,
) -> bool {
    let (stale, starting) = s
        .flight
        .as_ref()
        .map_or((false, false), |f| match &f.follow {
            Follow::Ledger(l) => (
                now.saturating_duration_since(l.healthy) >= LEDGER_GRACE,
                now.saturating_duration_since(l.begun) < LEDGER_STARTING,
            ),
            _ => (false, false),
        });
    if fail == ReadFail::Unreadable || stale {
        // The ledger cannot be read: this is the one case that uses Engine::reply.
        fall_back_to_reply(s, now);
    } else if let Some(Follow::Ledger(f)) = s.flight.as_mut().map(|f| &mut f.follow) {
        // Keep the Session (as main.rs does) and retry soon; the file may simply not
        // exist yet right after start. Within LEDGER_STARTING that is not an error, so it
        // keeps the normal pace instead of the one-second error retry.
        f.session = Some(session);
        f.last = Some(now);
        f.erred = !(fail == ReadFail::Missing && starting);
    }
    false
}

fn land_reply(s: &mut State, tag: &str, result: Result<Reply, String>, tx: &mut Tx, now: Instant) {
    if expire(s, now) {
        return;
    }
    // Same guard as land_stream: only the flight this reply was asked for, and only while
    // it is following by Engine::reply. Anything else is dropped without a trace.
    let current = s.flight.as_ref().is_some_and(|f| {
        matches!(f.follow, Follow::Reply) && f.conversation_id.as_deref() == Some(tag)
    });
    if !current {
        return;
    }
    match result {
        Ok(Reply::Working(_)) => {
            s.reply_misses = 0;
            s.activity = Activity::Working;
            s.retry = Some(Retry {
                since: now,
                kind: RetryKind::Working,
            });
        }
        Ok(Reply::WaitingForYou(_)) => {
            s.reply_misses = 0;
            s.activity = Activity::WaitingForYou;
            s.retry = Some(Retry {
                since: now,
                kind: RetryKind::Approval,
            });
        }
        Ok(Reply::Answer(answer)) => {
            // Fix: use the answering flight's identity at landing, not a dispatch-time label.
            let name = s
                .flight
                .as_ref()
                .map(|f| f.name.clone())
                .unwrap_or_default();
            stop_watching(s);
            s.answer_name = name;
            s.answer = Some(answer);
            s.notice = None;
            s.error = None;
            tx.scroll_to_bottom("quick-messages");
        }
        Ok(Reply::Failed(words)) => {
            stop_watching(s);
            s.notice = None;
            s.error = Some(words);
        }
        // One read that did not reach Locust does not end the wait: the turn runs on. A refusal is shown at once.
        Err(words) if s.reply_misses < 3 && error_words(words.clone()) == UNAVAILABLE => {
            s.reply_misses += 1;
            s.retry = Some(Retry {
                since: now,
                kind: RetryKind::Working,
            });
        }
        Err(words) => show_failure(s, words),
    }
}

fn arm_deadline(s: &State, now: Instant, tx: &mut Tx) {
    if let Some(flight) = &s.flight {
        let expires = flight.started_at + MAX_FLIGHT_AGE;
        // Whichever follow mode is active has at most one of these set.
        let due = [retry_due(s), ledger_due(s)].into_iter().flatten().min();
        let next = due.map(|due| due.min(expires)).unwrap_or(expires);
        // Rune runs due poll timers while hidden; no sleeping worker or periodic UI timer.
        tx.wake_after(next.saturating_duration_since(now));
    }
}

fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let stood = s.frame_clock;
    s.frame_clock = crate::working_shimmer::on_step(clock);
    let changed = poll_at(s, tx, Instant::now());
    // The working word's sweep moves on the main window's steps (main.rs, `working_shimmer::next_step_wake`): one wake
    // a step, and a rebuild only when the step moved.
    if sweeping(s) {
        if let Some(wake) = crate::working_shimmer::next_step_wake(clock, &mut s.sweep_wake) {
            tx.wake_after(wake);
        }
        // The sweep moves where it stands, repainted with no rebuild.
        if s.frame_clock != stood {
            s.peaks.stand(s.frame_clock);
        }
        return changed;
    }
    changed
}

fn poll_at(s: &mut State, tx: &mut Tx, now: Instant) -> bool {
    if s.demo {
        return false;
    }
    let mut changed = expire(s, now);
    if s.engine.as_ref().is_some_and(|(engine, _)| engine.is_direct()) && !locust_core::engine_api::shared() {
        changed |= deny_own_cards(s);
    }

    if let Some(Some(settings)) = s.font_job.take() {
        if s.font_settings != settings { s.font_settings = settings; changed = true; }
    }
    if let Some(result) = s.team.take() {
        changed = true;
        // The flight in the air keeps the Locust it was sent to.
        let result = result.map(|(engine, native, team)| {
            if s.flight.is_none() {
                s.engine = Some((engine, native));
            }
            team
        });
        land_team(s, result);
    }
    if let Some((tag, result)) = s.sending.take() {
        changed = true;
        land_started(s, tag, result, now);
    }
    if let Some((tag, result)) = s.waiting.take() {
        changed = true;
        land_reply(s, &tag, result, tx, now);
    }
    if let Some(result) = s.stream.take() {
        changed |= land_stream(s, result, tx, now);
    }
    if s.flight.is_some() && retry_due(s).is_some_and(|due| due <= now) {
        request_reply(s);
        changed = true;
    }
    // One ledger job at a time; landing hands the Session back before the next is due.
    if !s.stream.is_pending() && ledger_due(s).is_some_and(|due| due <= now) {
        request_stream(s);
    }
    arm_deadline(s, now, tx);
    changed
}

fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape {
        if s.flight.is_some() {
            stop_watching(s);
        }
        s.notice = None;
        hide(s);
        return true;
    }
    if event.key == Key::Tab && !event.mods.cmd && !event.mods.ctrl && !event.mods.alt {
        cycle(s, event.mods.shift);
        return true;
    }
    if event.key == Key::Enter && event.mods.cmd {
        // TODO: offer opening this answered exchange in the main app.
        return true;
    }
    if event.key == Key::Enter
        && !event.mods.shift
        && !event.mods.alt
        && !event.mods.ctrl
        && !event.mods.cmd
    {
        send(s, tx);
        return true;
    }
    // Shift+Enter reaches Rune's multiline editor. IME composition runs before this hook.
    false
}

fn focus(s: &mut State, focused: bool, _: &mut Tx) {
    if !focused && s.visible {
        // Blur hides without cancelling observation, so the answer can finish offscreen.
        hide(s);
    }
}

fn close(s: &mut State, _: &mut Tx) {
    s.visible = false;
    s.team.cancel();
    s.font_job.cancel();
    stop_watching(s);
}

/// The face the working line wears: the main window's live line's (messages.rs, `thread_face(s, "live", 34.0, p)`).
const LIVE_FACE: f32 = 34.0;

/// The working line, as the main window's live line draws a working turn (Thread.tsx `LiveStepCard`): the teammate's
/// face, then the swept word, `sweepText('working')` ("Working…") in `.lc-sweep`. Who is working is the face and the
/// line's name, "Codec is working…", which the word keeps as its hover title.
fn working_line(flight: &Flight, p: &Palette, reduced: bool, seconds: f64, peaks: &crate::working_shimmer::Peaks) -> El {
    #[cfg(test)]
    WORD_STANDS_STILL.with(|still| still.set(Some(reduced)));
    let l = crate::look::controls::Look::new(p.dark);
    let said = format!("{} is working…", flight.name);
    let word = locust_core::thread_view::sweep_text("working");
    row()
        .key("quick-working")
        .w_full()
        .center_y()
        .label(said.clone())
        .child(
            row()
                .key("quick-working-face")
                .child(crate::look::faces::face(None, &flight.teammate_id, &flight.name, None, LIVE_FACE, false, &l)),
        )
        .child(el().w(8.0))
        .child(
            crate::working_shimmer::live_word(&word, seconds, p.muted, l.c("text-name"), reduced, peaks)
                .key("quick-working-word")
                .shrink()
                .truncate()
                .help(said),
        )
}

// What the working word was last drawn with: its sweep's spans are not in Rune's ElementInfo, so a test reads this.
#[cfg(test)]
thread_local! {
    static WORD_STANDS_STILL: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// The working line is on screen and its word should move: shown, a turn working, and motion wanted.
fn sweeping(s: &State) -> bool {
    !s.demo && s.visible && s.flight.is_some() && s.activity == Activity::Working && !s.reduced_motion.get()
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    crate::look::configure_fonts(&s.font_settings, false);
    s.reduced_motion.set(cx.is_reduced_motion());
    let p = Palette::new(s.appearance.unwrap_or_else(|| cx.system_dark()));
    let teammate = if let Some(flight) = &s.flight {
        s.teammates.iter().find(|t| t.id == flight.teammate_id)
    } else {
        s.teammates.get(s.selected)
    };
    let name = s
        .flight
        .as_ref()
        .map(|f| f.name.as_str())
        .or_else(|| teammate.map(|t| t.name.as_str()))
        .unwrap_or("Locust");
    let face_id = s.flight.as_ref().map(|f| f.teammate_id.as_str())
        .or_else(|| teammate.map(|t| t.id.as_str())).unwrap_or("quick-locust");
    let l = crate::look::controls::Look::new(p.dark);

    let header = row()
        .key("quick-header")
        .w_full()
        .center_y()
        .gap(10.0)
        .child(
            // The same teammate's face as working_line, not its initial.
            row().key("quick-header-face").child(crate::look::faces::face(None, face_id, name, None, 22.0, false, &l)),
        )
        .child(
            text(name)
                .font(type_::TITLE)
                .color(p.text)
                .max_w(100.0)
                .truncate(),
        )
        .child(
            text_input(&s.draft, type_::BODY)
                .key("quick-composer")
                // The same spoken message seat as Composer.tsx:2239.
                .label("Message")
                .placeholder(format!("Ask {name}…"), p.muted)
                .color(p.text)
                .grow(1.0)
                .shrink()
                .min_h(48.0)
                .max_h(112.0)
                .padding(12.0)
                .radius(crate::look::shape::QUICK_CORNER)
                .fill(p.field)
                .border(1.0, p.hairline)
                .on_edit(|s: &mut State| &mut s.draft)
                .on_input_key(key)
                .on_submit(send),
        );

    let mut panel = col()
        .key("quick-panel")
        .w_full()
        .max_h(MAX_HEIGHT)
        .padding(16.0)
        .gap(12.0)
        .radius(crate::look::shape::QUICK_PANEL)
        .fill(p.bg)
        .border(1.0, p.hairline)
        .child(header);
    let mut output = col().key("quick-output").w_full().gap(12.0);

    if !s.question.is_empty() {
        output = output.child(
            text(s.question.clone())
                .font(type_::BODY.prose())
                .color(p.secondary)
                .w_full()
                .wrap_anywhere()
                .selectable(true),
        );
    }
    if let Some(error) = s.error.as_ref().or(s.team_error.as_ref()) {
        output = output.child(
            text(error.clone())
                .font(type_::BODY)
                .color(p.red)
                .w_full()
                .wrap_anywhere()
                .selectable(true),
        );
    } else if let Some(flight) = &s.flight {
        match s.activity {
            Activity::Working => output = output.child(working_line(flight, &p, s.reduced_motion.get(), s.frame_clock, &s.peaks)),
            Activity::WaitingForYou => {
                output = output.child(
                    text(format!("{} is waiting for you in Locust", flight.name))
                        .font(type_::LABEL)
                        .color(p.muted)
                        .w_full()
                        .wrap(),
                );
            }
            Activity::Quiet => {
                output = output.child(
                    text(format!("Nothing new from {} for a minute. If there is a question for you, it is in Locust.", flight.name))
                        .font(type_::LABEL)
                        .color(p.muted)
                        .w_full()
                        .wrap(),
                );
            }
        }
    } else if s.team.is_pending() {
        output = output.child(text("Loading teammates…").font(type_::LABEL).color(p.muted));
    }

    if let Some(notice) = &s.notice {
        output = output.child(
            text(notice.clone())
                .font(type_::LABEL)
                .color(p.muted)
                .w_full()
                .wrap_anywhere()
                .selectable(true),
        );
    }

    if let Some(answer) = &s.answer {
        output = output
            .child(
                text(s.answer_name.clone())
                    .font(type_::LABEL)
                    .color(p.muted),
            )
            .child(
                // An answer shown during a flight is still growing; main.rs passes
                // !final the same way. After the flight ends it is complete.
                Markdown::new(answer.clone())
                    .streaming(s.flight.is_some())
                    .selectable(true)
                    .render(&markdown_style(&p).prose_family())
                    .key("quick-answer")
                    .w_full(),
            );
    }

    if !s.question.is_empty()
        || s.error.is_some()
        || s.team_error.is_some()
        || s.notice.is_some()
        || s.flight.is_some()
        || s.answer.is_some()
        || s.team.is_pending()
    {
        // Measure natural output, then cap only its viewport; the editor remains visible.
        let header_h = cx.layout_size("quick-header").map(|r| r[1]).unwrap_or(48.0);
        let output_h = cx.layout_size("quick-output").map(|r| r[1]).unwrap_or(80.0);
        let available = (MAX_HEIGHT - 32.0 - 12.0 - header_h).max(1.0);

        panel = panel.child(
            col()
                .key("quick-messages")
                .w_full()
                .h(output_h.min(available))
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: true })
                .child(output),
        );
    } else {
        // An empty panel says how to drive it; Tab only matters with more than one teammate.
        let hint = if s.teammates.len() > 1 {
            "Tab switches teammate · Enter sends · Esc hides"
        } else {
            "Enter sends · Esc hides"
        };
        panel = panel.child(text(hint).font(type_::LABEL).color(p.muted));
    }

    panel
}

fn sample(s: &mut State) {
    s.demo = true;
    s.visible = true;
    s.appearance = Some(true);
    s.teammates = [
        ("codec", "Codec", "codex", "gpt-6.1-sol"),
        ("scout", "Scout", "opencode", "deepseek-v4.1-flash-free"),
    ]
    .into_iter()
    .map(|(id, name, runtime, model)| Teammate {
        id: id.into(),
        name: name.into(),
        role: "Quick Ask".into(),
        runtime: Some(runtime.into()),
        model: Some(model.into()),
        account: None,
        busy: false,
        runs_in: "ask".into(),
        folder: None,
    })
    .collect();
}

fn empty_scene(s: &mut State) {
    sample(s);
}

fn working_scene(s: &mut State) {
    sample(s);
    s.question = "What should I check before shipping?".into();
    s.flight = Some(Flight {
        teammate_id: "codec".into(),
        name: "Codec".into(),
        conversation_id: Some("sample".into()),
        serial: 0,
        started_at: Instant::now(),
        unsent: None,
        // Demo scenes never poll (poll_at returns early); Reply keeps the old test shape.
        follow: Follow::Reply,
    });
}

fn answer_scene(s: &mut State) {
    sample(s);
    s.question = "What should I check before shipping?".into();
    s.answer_name = "Codec".into();
    s.answer = Some(
        "### Three checks\n\n- Run the focused tests.\n- Check the empty and error states.\n- Try one real exchange.\n\nKeep the change **small** and record what remains unverified.".into(),
    );
}

fn answer_light_scene(s: &mut State) {
    answer_scene(s);
    s.appearance = Some(false);
}

/// A separate typed spec lets main route quick snapshots without changing its own state.
pub fn scenes() -> AppSpec<State> {
    AppSpec {
        min_size: Some((WIDTH, 0.0)),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(key),
        scenes: &[
            ("quick-empty", empty_scene),
            ("quick-working", working_scene),
            ("quick-answer", answer_scene),
            ("quick-answer-light", answer_light_scene),
        ],
        fonts: crate::look::BASE_FONTS,
        families: crate::look::FAMILIES,
        ..AppSpec::new("Locust", (WIDTH, 420.0), State::default, view)
    }
}

pub fn run() {
    if rune::is_headless() {
        rune::run(scenes());
        return;
    }
    if !cfg!(target_os = "macos") {
        eprintln!("Quick Ask currently requires macOS.");
        std::process::exit(1);
    }

    let chord = std::env::var("LOCUST_QUICK_CHORD").unwrap_or_else(|_| "alt+space".into());
    let shortcut: Shortcut = match chord.parse() {
        Ok(shortcut) => shortcut,
        Err(error) => {
            eprintln!("Quick Ask shortcut {chord}: {error}; holder: unknown");
            std::process::exit(1);
        }
    };

    rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
        let top = displays
            .iter()
            .find(|d| d.primary)
            .or_else(|| displays.first())
            .map(|d| (d.size.1 as f64 / d.scale / 6.0) as f32)
            .unwrap_or(160.0);

        let app = App::new(scenes())
            .windowless()
            .keep_running()
            .fit_content_height()
            .configured_options(
                WindowOptions::launcher_panel()
                    .macos(|native| native.corner_radius(crate::look::shape::QUICK_ASK_NATIVE_WINDOW).shadow(true)),
            )
            // This replaces only portable limits, retaining the preset's native launcher.
            .window_options(WindowOptions {
                visible: false,
                transparent: true,
                borderless: true,
                resizable: false,
                always_on_top: true,
                min_size: Some((WIDTH, 0.0)),
                max_size: Some((WIDTH, MAX_HEIGHT)),
                ..WindowOptions::default()
            })
            .font_smoothing(crate::look::type_::SMOOTHING)
            .chrome(Chrome {
                full_size_content: false,
                traffic_lights: None,
                drag_regions: false,
            })
            .on_focus(focus)
            .on_close(close);

        let handle = app.handle();
        let state_handle = handle.clone();
        let mut registered = false;

        let app = app
            .init(move || State {
                app: Some(state_handle),
                top,
                ..State::default()
            })
            .on_ready(move |_| {
                // A launcher prepares a hidden native frame before this callback.
                // Runtime registration avoids the builder's additional error logging.
                if registered {
                    return;
                }
                registered = true;
                if let Err(error) = handle.register_shortcut(shortcut.clone(), toggle) {
                    let holder = handle
                        .shortcut_owner(&shortcut)
                        .unwrap_or_else(|| "unknown".into());
                    eprintln!("Quick Ask shortcut {chord}: {error}; holder: {holder}");
                    std::process::exit(1);
                }
            });

        vec![WindowSpec::from_app("quick", app)]
    });
}

#[cfg(test)]
mod tests {
    // Earlier tests are kept. Edited only where the new signatures or decisions force it:
    // land_reply/land_started take a tag; the first ledger poll is LEDGER_FIRST after the
    // follow begins; a missing file in the first LEDGER_STARTING keeps the normal pace;
    // a team-load failure lands in `team_error`, not `error`. New tests are at the end.
    use super::*;
    use serde_json::{Value, json};
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn job229_quick_composer_has_the_messages_spoken_name() {
        let mut s=State::default();empty_scene(&mut s);
        let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
        let mut rt=Box::new(rune::Runtime::with_text(s,view,(560.0,340.0),rune::Env::new(true,1.0),
            rune::text::TextSystem::new(crate::look::BASE_FONTS,crate::look::FAMILIES)));
        rt.frame(0.016);rt.settle_all();rt.frame(0.016);
        assert!(rt.accessibility_tree().nodes.iter().any(|(_,n)|n.author_id()==Some("quick-composer")
            &&n.label()==Some("Message")&&matches!(n.role(),rune::accesskit::Role::TextInput|rune::accesskit::Role::MultilineTextInput)));
    }

    fn working(now: Instant) -> State {
        let mut s = State::default();
        working_scene(&mut s);
        if let Some(flight) = s.flight.as_mut() {
            flight.started_at = now;
        }
        s
    }

    // ---- synthetic ledger helpers: JSONL in a temp dir only ----
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "locust-quick-test-{}-{nanos}-{n}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn created(id: &str) -> Value {
        json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
            "missionId":id,"prompt":"Synthetic question","runtime":"codex",
            "model":"sample","createdAt":"2026-01-01T00:00:00Z"}})
    }
    fn ev(seq: u64, kind: &str, payload: Value) -> Value {
        json!({"schemaVersion":27,"recordType":"mission.event","event":{
            "sequence":seq,"occurredAt":"2026-01-01T00:00:01Z",
            "type":kind,"payload":payload}})
    }
    fn delta(seq: u64, piece: &str, last: bool) -> Value {
        ev(
            seq,
            "message.delta",
            json!({
            "itemId":"answer","operation":"append","text":piece,"final":last}),
        )
    }
    fn append(dir: &Path, id: &str, records: &[Value]) {
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(format!("{id}.jsonl")))
            .unwrap();
        for r in records {
            writeln!(f, "{r}").unwrap();
        }
    }

    // A flight that has just returned its conversation_id "conv1", following `dir`.
    // demo is turned off because poll_at returns early for demo scenes.
    fn streaming(dir: &Path, now: Instant) -> State {
        let mut s = State::default();
        working_scene(&mut s);
        s.demo = false;
        if let Some(f) = s.flight.as_mut() {
            f.started_at = now;
            f.conversation_id = Some("conv1".into());
            f.follow = Follow::Starting;
        }
        begin_follow(&mut s, Some(dir.to_path_buf()), now);
        s
    }

    fn mode(s: &State) -> &'static str {
        match s.flight.as_ref().map(|f| &f.follow) {
            Some(Follow::Starting) => "starting",
            Some(Follow::Ledger(_)) => "ledger",
            Some(Follow::Reply) => "reply",
            None => "none",
        }
    }

    // Same wait-for-the-worker pattern as main.rs's tests.
    fn wait(s: &State) {
        let end = Instant::now() + Duration::from_secs(5);
        while s.stream.is_pending() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!s.stream.is_pending(), "ledger job did not land");
    }

    // One full cycle at the synthetic time `now`: dispatch if due, wait, land.
    // Only used while following the ledger, so it never reaches Engine::reply.
    fn pump(s: &mut State, now: Instant) -> bool {
        let mut tx = Tx::default();
        let first = poll_at(s, &mut tx, now);
        wait(s);
        poll_at(s, &mut tx, now) | first
    }

    #[test]
    fn tab_cycles_both_directions_and_wraps_when_idle() {
        let mut s = State::default();
        sample(&mut s);
        let mut tx = Tx::default();
        let tab = KeyEvent {
            key: Key::Tab,
            mods: rune::Mods::default(),
        };
        assert!(key(&mut s, &tab, &mut tx));
        assert_eq!(s.selected, 1);
        assert!(key(&mut s, &tab, &mut tx));
        assert_eq!(s.selected, 0);

        let back = KeyEvent {
            key: Key::Tab,
            mods: rune::Mods {
                shift: true,
                ..Default::default()
            },
        };
        assert!(key(&mut s, &back, &mut tx));
        assert_eq!(s.selected, 1);

        s.teammates.clear();
        assert!(key(&mut s, &tab, &mut tx));
    }

    #[test]
    fn escape_during_flight_stops_watching_and_hides() {
        let mut s = working(Instant::now());
        let escape = KeyEvent {
            key: Key::Escape,
            mods: rune::Mods::default(),
        };
        assert!(key(&mut s, &escape, &mut Tx::default()));
        assert!(s.flight.is_none() && s.retry.is_none());
        assert!(!s.visible);
        assert!(!s.sending.is_pending() && !s.waiting.is_pending() && !s.stream.is_pending());
    }

    #[test]
    fn showing_resets_field_but_keeps_the_last_exchange() {
        let mut s = State::default();
        answer_scene(&mut s);
        let question = s.question.clone();
        let answer = s.answer.clone();
        s.draft.replace_text("old draft");

        hide(&mut s);
        begin_show(&mut s);

        assert!(s.visible && s.draft.focused);
        assert!(s.draft.text.is_empty());
        assert_eq!(s.question, question);
        assert_eq!(s.answer, answer);
    }

    #[test]
    fn words_given_back_by_a_failed_send_are_there_when_shown_again() {
        let now = Instant::now();
        let mut s = working(now);
        if let Some(flight) = s.flight.as_mut() {
            flight.unsent = Some("unsent question".into());
            flight.follow = Follow::Starting;
        }
        s.draft.clear();
        land_started(&mut s, 0, Err("Nothing was started.".into()), now);
        hide(&mut s);
        begin_show(&mut s);
        assert_eq!(s.draft.text, "unsent question");

        // Once sent, the field starts empty again.
        start_flight(&mut s, "t".into(), "Codec".into(), "unsent question".into(), now);
        s.draft.replace_text("half a thought");
        hide(&mut s);
        begin_show(&mut s);
        assert!(s.draft.text.is_empty());
    }

    #[test]
    fn one_missed_read_of_the_reply_does_not_end_the_wait() {
        let now = Instant::now();
        let mut s = working(now);
        let mut tx = Tx::default();
        land_reply(&mut s, "sample", Err(engine::NOT_ON.into()), &mut tx, now);
        assert!(s.flight.is_some() && s.error.is_none() && s.retry.is_some());
        land_reply(&mut s, "sample", Ok(Reply::Answer("done".into())), &mut tx, now);
        assert_eq!(s.answer.as_deref(), Some("done"));

        // A Locust that has gone is still said, after three more tries.
        let mut s = working(now);
        for _ in 0..4 {
            land_reply(&mut s, "sample", Err(engine::NOT_ON.into()), &mut tx, now);
        }
        assert!(s.flight.is_none());
        assert_eq!(s.error.as_deref(), Some(UNAVAILABLE));
    }

    #[test]
    fn hidden_approval_waits_fifteen_seconds_and_hidden_answers_survive_show() {
        let now = Instant::now();
        let mut s = working(now);
        let mut tx = Tx::default();
        land_reply(
            &mut s,
            "sample",
            Ok(Reply::WaitingForYou("approve".into())),
            &mut tx,
            now,
        );
        assert_eq!(retry_due(&s), Some(now + Duration::from_secs(3)));

        toggle(&mut s, &mut tx);
        assert!(!s.visible && s.flight.is_some());
        assert_eq!(retry_due(&s), Some(now + Duration::from_secs(15)));

        begin_show_at(&mut s, now + Duration::from_secs(1));
        assert_eq!(retry_due(&s), Some(now + Duration::from_secs(3)));

        focus(&mut s, false, &mut tx);
        assert!(!s.visible && s.flight.is_some());
        assert_eq!(retry_due(&s), Some(now + Duration::from_secs(15)));

        land_reply(
            &mut s,
            "sample",
            Ok(Reply::Answer("finished while hidden".into())),
            &mut tx,
            now + Duration::from_secs(2),
        );
        assert!(!s.visible);

        begin_show_at(&mut s, now + Duration::from_secs(3));
        assert_eq!(s.answer.as_deref(), Some("finished while hidden"));
    }

    #[test]
    fn watchdog_stops_at_thirty_minutes_and_discards_late_results() {
        let now = Instant::now();
        let mut s = working(now);
        hide(&mut s);

        assert!(!expire(
            &mut s,
            now + MAX_FLIGHT_AGE - Duration::from_secs(1)
        ));
        assert!(expire(&mut s, now + MAX_FLIGHT_AGE));
        assert!(s.flight.is_none() && s.retry.is_none());
        assert_eq!(s.notice.as_deref(), Some(STOPPED));

        land_reply(
            &mut s,
            "sample",
            Ok(Reply::Answer("late".into())),
            &mut Tx::default(),
            now + MAX_FLIGHT_AGE + Duration::from_secs(1),
        );
        assert!(s.answer.is_none());
        assert_eq!(s.notice.as_deref(), Some(STOPPED));
    }

    #[test]
    fn busy_enter_preserves_draft_and_failed_reload_does_not_end_flight() {
        let now = Instant::now();
        let mut s = working(now);
        let team = s.teammates.clone();

        begin_show_at(&mut s, now);
        assert!(!s.team.is_pending());
        s.draft.replace_text("my next question");
        send_at(&mut s, &mut Tx::default(), now);

        assert_eq!(s.draft.text, "my next question");
        assert_eq!(
            s.notice.as_deref(),
            Some("Codec is still answering. Esc stops watching."),
        );
        land_team(&mut s, Err(engine::NOT_ON.into()));
        assert_eq!(s.teammates, team);
        assert!(s.flight.is_some());
        assert!(s.error.is_none() && s.team_error.is_none());
    }

    #[test]
    fn tab_is_locked_during_flight_and_answer_label_comes_from_flight() {
        let now = Instant::now();
        let mut s = working(now);
        let tab = KeyEvent {
            key: Key::Tab,
            mods: rune::Mods::default(),
        };
        assert!(key(&mut s, &tab, &mut Tx::default()));
        assert_eq!(s.selected, 0);

        if let Some(flight) = s.flight.as_mut() {
            flight.name = "Codec renamed".into();
        }
        s.answer_name = "stale".into();
        land_reply(
            &mut s,
            "sample",
            Ok(Reply::Answer("answer".into())),
            &mut Tx::default(),
            now,
        );
        assert_eq!(s.answer_name, "Codec renamed");
    }

    #[test]
    fn failed_send_restores_text_and_keeps_locust_refusal_words() {
        let now = Instant::now();
        let mut s = working(now);
        if let Some(flight) = s.flight.as_mut() {
            flight.unsent = Some("unsent question".into());
            // land_started only accepts a flight still waiting for its conversation id.
            flight.follow = Follow::Starting;
        }
        s.draft.replace_text("new typing");
        let refusal = "Choose a teammate with an AI agent. Nothing was started.";
        land_started(&mut s, 0, Err(refusal.into()), now);

        assert_eq!(s.draft.text, "unsent question\n\nnew typing");
        assert_eq!(s.error.as_deref(), Some(refusal));
        assert!(s.flight.is_none());
    }

    #[test]
    fn only_local_connection_errors_become_unavailable() {
        assert_eq!(error_words(engine::NOT_ON.into()), UNAVAILABLE);
        assert_eq!(
            error_words("Locust's data folder could not be found on this computer.".into()),
            UNAVAILABLE,
        );
        assert_eq!(
            error_words(
                "Locust isn't running, or isn't taking requests from other apps right now. Open Locust and try again.".into(),
            ),
            UNAVAILABLE,
        );

        let refusal = "Locust refused the request (403).";
        assert_eq!(error_words(refusal.into()), refusal);

        let now = Instant::now();
        let mut s = working(now);
        land_reply(
            &mut s,
            "sample",
            Err(refusal.into()),
            &mut Tx::default(),
            now,
        );
        assert_eq!(s.error.as_deref(), Some(refusal));

        // A team-load failure has its own slot (decision 2): the turn error stays.
        land_team(&mut s, Ok(Vec::new()));
        assert_eq!(s.error.as_deref(), Some(refusal));
        assert_eq!(
            s.team_error.as_deref(),
            Some("No teammates are available in Locust."),
        );
    }

    // ---- new: live streaming from the ledger ----

    #[test]
    fn streams_growing_text_across_two_polls_then_finishes() {
        let temp = TempDir::new();
        let t0 = Instant::now();
        append(
            &temp.0,
            "conv1",
            &[created("conv1"), delta(1, "Hello", false)],
        );
        let mut s = streaming(&temp.0, t0);
        assert_eq!(mode(&s), "ledger");
        // The first poll waits LEDGER_FIRST after the follow began.
        let t1 = t0 + LEDGER_FIRST;

        // First poll: partial text shows while the flight is still running.
        assert!(pump(&mut s, t1));
        assert_eq!(s.answer.as_deref(), Some("Hello"));
        assert_eq!(s.answer_name, "Codec");
        assert!(s.flight.is_some() && s.error.is_none());
        assert_eq!(ledger_due(&s), Some(t1 + LEDGER_VISIBLE));

        // Second poll: the same text grew; it is replaced, not duplicated.
        append(&temp.0, "conv1", &[delta(2, " world", false)]);
        assert!(pump(&mut s, t1 + Duration::from_millis(300)));
        assert_eq!(s.answer.as_deref(), Some("Hello world"));

        // A poll that finds nothing new reports no change (no pointless redraw).
        assert!(!pump(&mut s, t1 + Duration::from_millis(600)));
        assert_eq!(s.answer.as_deref(), Some("Hello world"));

        // The run ends: final text stays, the flight is released, nothing used Engine::reply.
        append(
            &temp.0,
            "conv1",
            &[delta(3, "!", true), ev(4, "run.completed", json!({}))],
        );
        assert!(pump(&mut s, t1 + Duration::from_secs(1)));
        assert_eq!(s.answer.as_deref(), Some("Hello world!"));
        assert!(s.flight.is_none() && s.retry.is_none() && s.error.is_none());
        assert!(!s.waiting.is_pending() && !s.stream.is_pending());
    }

    #[test]
    fn hiding_mid_stream_keeps_the_turn_going_but_polls_slowly() {
        let temp = TempDir::new();
        let t0 = Instant::now();
        append(
            &temp.0,
            "conv1",
            &[created("conv1"), delta(1, "Hello", false)],
        );
        let mut s = streaming(&temp.0, t0);
        assert!(s.visible);
        let t1 = t0 + LEDGER_FIRST;
        pump(&mut s, t1);
        assert_eq!(s.answer.as_deref(), Some("Hello"));
        assert_eq!(ledger_due(&s), Some(t1 + LEDGER_VISIBLE));

        // Hiding keeps the flight and moves the already scheduled poll out to 2 s.
        hide(&mut s);
        assert!(!s.visible && s.flight.is_some());
        assert_eq!(ledger_due(&s), Some(t1 + LEDGER_HIDDEN));

        // New text on disk is NOT read at +300 ms while hidden...
        append(&temp.0, "conv1", &[delta(2, " world", false)]);
        pump(&mut s, t1 + Duration::from_millis(300));
        assert_eq!(s.answer.as_deref(), Some("Hello"));
        // ...but is read once the slow interval has passed.
        pump(&mut s, t1 + LEDGER_HIDDEN);
        assert_eq!(s.answer.as_deref(), Some("Hello world"));

        // Showing again (flight active, so no team reload) brings the fast pace back.
        begin_show_at(&mut s, t1 + Duration::from_millis(2100));
        assert_eq!(ledger_due(&s), Some(t1 + LEDGER_HIDDEN + LEDGER_VISIBLE));

        // Finishing while hidden still lands the final answer; the panel stays hidden.
        hide(&mut s);
        append(
            &temp.0,
            "conv1",
            &[delta(3, "!", true), ev(4, "run.completed", json!({}))],
        );
        pump(&mut s, t0 + Duration::from_secs(5));
        assert!(!s.visible && s.flight.is_none());
        assert_eq!(s.answer.as_deref(), Some("Hello world!"));
    }

    #[test]
    fn missing_ledger_folder_falls_back_to_engine_reply() {
        let t0 = Instant::now();

        // No data folder at all: straight to the Engine::reply path.
        let mut s = streaming(Path::new("unused"), t0);
        if let Some(f) = s.flight.as_mut() {
            f.follow = Follow::Starting;
        }
        begin_follow(&mut s, None, t0);
        assert_eq!(mode(&s), "reply");
        assert_eq!(retry_due(&s), Some(t0));
        assert!(ledger_due(&s).is_none());

        // A folder that does not exist: the first job reports it unreadable and we fall back.
        // land_stream is called directly so the test never dispatches a real Engine::reply.
        let temp = TempDir::new();
        let mut s = streaming(&temp.0.join("nope"), t0);
        request_stream(&mut s);
        wait(&s);
        let result = s.stream.take().expect("job result");
        assert!(!land_stream(&mut s, result, &mut Tx::default(), t0));
        assert_eq!(mode(&s), "reply");
        assert_eq!(retry_due(&s), Some(t0));
        assert!(ledger_due(&s).is_none());
        assert!(s.flight.is_some() && s.error.is_none());
        assert!(!s.waiting.is_pending());
    }

    #[test]
    fn a_late_ledger_file_is_waited_for_before_falling_back() {
        let temp = TempDir::new(); // readable folder, but conv1.jsonl is not there yet
        let t0 = Instant::now();
        let mut s = streaming(&temp.0, t0);
        let mut tx = Tx::default();

        request_stream(&mut s);
        wait(&s);
        let result = s.stream.take().expect("job result");
        land_stream(&mut s, result, &mut tx, t0);
        assert_eq!(mode(&s), "ledger");
        // Within LEDGER_STARTING a missing file is "starting": normal pace, no error pace.
        assert_eq!(ledger_due(&s), Some(t0 + LEDGER_VISIBLE));

        // Still nothing once the grace period is over: now the fallback applies.
        request_stream(&mut s);
        wait(&s);
        let result = s.stream.take().expect("job result");
        land_stream(&mut s, result, &mut tx, t0 + LEDGER_GRACE);
        assert_eq!(mode(&s), "reply");
    }

    // ---- new: one test per finding of argon-review-5 ----

    fn follow(s: &State) -> &LedgerFollow {
        match s.flight.as_ref().map(|f| &f.follow) {
            Some(Follow::Ledger(f)) => f,
            _ => panic!("not following the ledger"),
        }
    }

    // Make the ledger file look as if it was last written `ago` ago.
    fn age(dir: &Path, id: &str, ago: Duration) {
        let file = OpenOptions::new()
            .write(true)
            .open(dir.join(format!("{id}.jsonl")))
            .unwrap();
        file.set_times(fs::FileTimes::new().set_modified(SystemTime::now() - ago))
            .unwrap();
    }

    // One ledger read at `now` that is expected to fail, landed directly.
    fn fail_once(s: &mut State, now: Instant) {
        request_stream(s);
        wait(s);
        let result = s.stream.take().expect("job result");
        assert!(result.is_err());
        land_stream(s, result, &mut Tx::default(), now);
    }

    // A job that finishes later; stop_watching must make it never land.
    fn slow_start(s: &mut State) {
        s.sending.request((), |()| {
            std::thread::sleep(Duration::from_millis(60));
            (0, Err("late".to_string()))
        });
    }
    fn slow_reply(s: &mut State) {
        s.waiting.request((), |()| {
            std::thread::sleep(Duration::from_millis(60));
            ("sample".to_string(), Ok(Reply::Working("late".into())))
        });
    }
    fn nothing_lands(s: &mut State) {
        std::thread::sleep(Duration::from_millis(200));
        assert!(s.sending.take().is_none() && s.waiting.take().is_none());
    }

    // A quiet turn is not finished at 15 minutes, is said to be quiet and not to be waiting for
    // the person (a long command is quiet too), re-asks at 3 s / 15 s, and is stopped only by the
    // 30-minute watchdog.
    #[test]
    fn a_quiet_unfinished_turn_waits_until_the_watchdog_and_says_it_is_quiet() {
        let temp = TempDir::new();
        let t0 = Instant::now();
        append(
            &temp.0,
            "conv1",
            &[created("conv1"), delta(1, "Partial", false)],
        );
        age(&temp.0, "conv1", Duration::from_secs(20 * 60));
        let mut s = streaming(&temp.0, t0);
        let t1 = t0 + LEDGER_FIRST;

        // 20 minutes of silence: Session::poll reports running == false, the ledger has no
        // run.completed, so the flight goes on with its partial text.
        pump(&mut s, t1);
        assert!(s.flight.is_some() && s.error.is_none());
        assert_eq!(s.answer.as_deref(), Some("Partial"));
        assert!(s.activity == Activity::Quiet);
        assert_eq!(ledger_due(&s), Some(t1 + WAITING_VISIBLE));
        hide(&mut s);
        assert_eq!(ledger_due(&s), Some(t1 + WAITING_HIDDEN));

        // Only the watchdog ends it, with its notice.
        assert!(expire(&mut s, t0 + MAX_FLIGHT_AGE));
        assert!(s.flight.is_none());
        assert_eq!(s.notice.as_deref(), Some(STOPPED));
    }

    // Hidden polling does not rescan the folder every 2 s.
    #[test]
    fn hidden_polling_asks_for_a_slow_folder_rescan() {
        let temp = TempDir::new();
        let t0 = Instant::now();
        append(
            &temp.0,
            "conv1",
            &[created("conv1"), delta(1, "Hello", false)],
        );
        let mut s = streaming(&temp.0, t0);
        let t1 = t0 + LEDGER_FIRST;
        pump(&mut s, t1);
        let shown = follow(&s).session.as_ref().expect("session").rescan();
        assert_eq!(shown, ledger::RESCAN);

        hide(&mut s);
        pump(&mut s, t1 + LEDGER_HIDDEN);
        let hidden = follow(&s).session.as_ref().expect("session").rescan();
        assert_eq!(hidden, HIDDEN_RESCAN);
        assert!(hidden >= Duration::from_secs(30));
        assert_eq!(s.answer.as_deref(), Some("Hello"));
    }

    // A failure or notice from a turn survives re-showing and a failed team load.
    #[test]
    fn re_showing_keeps_turn_errors_and_notices_apart_from_team_errors() {
        let now = Instant::now();
        let mut s = working(now);
        let mut tx = Tx::default();
        land_reply(
            &mut s,
            "sample",
            Ok(Reply::Failed("Codec crashed".into())),
            &mut tx,
            now,
        );
        hide(&mut s);
        begin_show_at(&mut s, now + Duration::from_secs(1));
        assert_eq!(s.error.as_deref(), Some("Codec crashed"));
        land_team(&mut s, Err(engine::NOT_ON.into()));
        assert_eq!(s.error.as_deref(), Some("Codec crashed"));
        assert_eq!(s.team_error.as_deref(), Some(UNAVAILABLE));
        // Showing again clears only the team-load error.
        begin_show_at(&mut s, now + Duration::from_secs(2));
        assert_eq!(s.error.as_deref(), Some("Codec crashed"));
        assert!(s.team_error.is_none());

        // The 30-minute notice survives a failed reload too.
        let mut s = working(now);
        hide(&mut s);
        assert!(expire(&mut s, now + MAX_FLIGHT_AGE));
        begin_show_at(&mut s, now + MAX_FLIGHT_AGE);
        land_team(&mut s, Err("Locust refused the request (403).".into()));
        assert_eq!(s.notice.as_deref(), Some(STOPPED));
        assert_eq!(
            s.team_error.as_deref(),
            Some("Locust refused the request (403).")
        );
    }

    // Replies carry their conversation id and follow mode.
    #[test]
    fn replies_for_another_conversation_or_mode_are_ignored() {
        let now = Instant::now();
        let mut tx = Tx::default();

        // Wrong conversation id.
        let mut s = working(now);
        land_reply(
            &mut s,
            "other",
            Ok(Reply::Answer("not mine".into())),
            &mut tx,
            now,
        );
        assert!(s.flight.is_some() && s.answer.is_none());

        // Right id, but the flight is following the ledger (or still starting).
        for other in [
            Follow::Starting,
            Follow::Ledger(Box::new(LedgerFollow {
                session: None,
                healthy: now,
                begun: now,
                last: None,
                erred: false,
            })),
        ] {
            let mut s = working(now);
            if let Some(f) = s.flight.as_mut() {
                f.follow = other;
            }
            land_reply(
                &mut s,
                "sample",
                Ok(Reply::WaitingForYou("card".into())),
                &mut tx,
                now,
            );
            assert!(s.retry.is_none() && s.flight.is_some());
            assert!(s.activity == Activity::Working);
            land_reply(&mut s, "sample", Err("boom".into()), &mut tx, now);
            assert!(s.flight.is_some() && s.error.is_none());
        }

        // A start result of an older send does not touch a newer flight.
        let mut s = working(now);
        if let Some(f) = s.flight.as_mut() {
            f.follow = Follow::Starting;
            f.serial = 7;
        }
        let started = Started {
            conversation_id: "conv9".into(),
            mode: "ask".into(),
            turn: None,
        };
        land_started(&mut s, 6, Ok(started), now);
        assert_eq!(mode(&s), "starting");
        assert_eq!(
            s.flight.as_ref().unwrap().conversation_id.as_deref(),
            Some("sample")
        );
        // Nor does one that lands after the flight fell back to Engine::reply.
        let mut s = working(now);
        land_started(&mut s, 0, Err("late".into()), now);
        assert!(s.flight.is_some() && s.error.is_none());
    }

    // Reply::Answer and a new send stop every handle of the old flight.
    #[test]
    fn answer_and_new_send_cancel_background_handles() {
        let now = Instant::now();
        let mut tx = Tx::default();

        let mut s = working(now);
        slow_start(&mut s);
        land_reply(
            &mut s,
            "sample",
            Ok(Reply::Answer("done".into())),
            &mut tx,
            now,
        );
        assert!(s.flight.is_none() && s.retry.is_none());
        assert_eq!(s.answer.as_deref(), Some("done"));
        nothing_lands(&mut s);

        let mut s = working(now);
        s.retry = Some(Retry {
            since: now,
            kind: RetryKind::Working,
        });
        slow_reply(&mut s);
        let serial = start_flight(&mut s, "scout".into(), "Scout".into(), "next".into(), now);
        assert!(s.retry.is_none());
        assert_eq!(serial, 1);
        assert_eq!(mode(&s), "starting");
        nothing_lands(&mut s);
        // The old send's tag (0) no longer matches the new flight.
        land_started(&mut s, 0, Err("old".into()), now);
        assert!(s.flight.is_some() && s.error.is_none());
    }

    // First poll 400 ms after the follow begins; a missing file in the first
    // 3 s is "starting"; a folder that was listed is not listed again.
    #[test]
    fn the_first_poll_waits_and_a_missing_file_is_starting_not_an_error() {
        let temp = TempDir::new(); // readable folder, no conv1.jsonl yet
        let t0 = Instant::now();
        let mut s = streaming(&temp.0, t0);
        let mut tx = Tx::default();

        // Nothing is dispatched at t = 0, nor just before LEDGER_FIRST.
        assert_eq!(ledger_due(&s), Some(t0 + LEDGER_FIRST));
        poll_at(&mut s, &mut tx, t0);
        poll_at(
            &mut s,
            &mut tx,
            t0 + LEDGER_FIRST - Duration::from_millis(1),
        );
        assert!(!s.stream.is_pending() && follow(&s).session.is_some());

        // Missing file inside the first 3 s: not an error, normal pace.
        request_stream(&mut s);
        wait(&s);
        let result = s.stream.take().expect("job result");
        // One listing by Session::poll answers it: folder readable, file missing.
        assert!(matches!(&result, Err(error) if matches!(error.1, ReadFail::Missing)));
        let t1 = t0 + LEDGER_FIRST;
        land_stream(&mut s, result, &mut tx, t1);
        assert!(!follow(&s).erred);
        assert_eq!(ledger_due(&s), Some(t1 + LEDGER_VISIBLE));
        assert!(s.error.is_none() && s.flight.is_some());

        // After 3 s it is an error (1 s retry), still short of the 10 s fallback.
        let t2 = t0 + LEDGER_STARTING;
        fail_once(&mut s, t2);
        assert!(follow(&s).erred);
        assert_eq!(ledger_due(&s), Some(t2 + LEDGER_ERROR_RETRY));
        assert_eq!(mode(&s), "ledger");

        // A folder that cannot be listed at all is told apart without any second listing.
        let mut gone = streaming(&temp.0.join("nope"), t0);
        request_stream(&mut gone);
        wait(&gone);
        let result = gone.stream.take().expect("job result");
        assert!(matches!(&result, Err(error) if matches!(error.1, ReadFail::Unreadable)));
    }

    // ---- the working line: the teammate's face and the swept word, as the main window's live line ----

    fn drawn(s: State) -> Vec<rune::ElementInfo> {
        let mut rt = rune::Runtime::new(s, |s, cx| view(s, cx), (WIDTH, 420.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        rt.elements()
    }

    fn rect_in(inner: [f32; 4], outer: [f32; 4]) -> bool {
        inner[0] >= outer[0] - 0.5
            && inner[1] >= outer[1] - 0.5
            && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
            && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
    }

    // Thread.tsx `LiveStepCard`: the owner's face, then `sweepText(REGISTER_WORD.working)`, "Working…", in `.lc-sweep`.
    #[test]
    fn the_working_line_holds_the_teammates_face_and_the_swept_word() {
        let all = drawn(working(Instant::now()));
        let find = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"));
        let line = find("quick-working");
        assert_eq!(line.label.as_deref(), Some("Codec is working…"));
        let face = find("quick-working-face");
        let word = find("quick-working-word");
        assert!(rect_in(face.rect, line.rect) && rect_in(word.rect, line.rect), "both on the line");
        assert_eq!((face.rect[2], face.rect[3]), (34.0, 34.0), "the live line's face size");
        assert!(face.rect[0] + face.rect[2] <= word.rect[0], "the face leads the word");
        assert_eq!(word.text.as_deref(), Some("Working…"));
        assert_eq!(word.help.as_deref(), Some("Codec is working…"));
        // `.lc-livestep__register`: the live word at 14/500 (working_shimmer::LIVE_WORD), taller than the 12 px label
        // the plain line wore.
        assert!(word.rect[3] >= 14.0 * 1.2, "{:?}", word.rect);
        // `.lc-sweep`: the word is the muted grey; the highlight only passes over it.
        assert_eq!(word.text_color, Some(Palette::new(true).muted));
        // The face is the teammate's own drawn bot (look::faces::face for `codec`), not the old initial in a disc.
        assert!(all.iter().any(|e| e.key.as_deref() == Some("bot-static-codec-34")), "the face drawn is Codec's");
        assert!(!all.iter().any(|e| e.text.as_deref() == Some("Codec is working…")), "the old plain line is gone");
    }

    #[test]
    fn job232_quick_header_draws_the_teammates_face() {
        let all = drawn(working(Instant::now()));
        let header = all.iter().find(|e| e.key.as_deref() == Some("quick-header")).unwrap();
        let face = all.iter().find(|e| e.key.as_deref() == Some("bot-static-codec-22")).expect("Codec's face in header");
        assert!(rect_in(face.rect, header.rect), "{:?} in {:?}", face.rect, header.rect);
        assert_eq!((face.rect[2], face.rect[3]), (22.0, 22.0));
    }

    // Lane check of small-2 row 4: shell.css:10321-10326 drops only the sweep's highlight under `prefers-reduced-motion:
    // reduce` (`.lc-sweep::before { display: none }`), so the word drawn stands still exactly when the system asks for
    // less motion, and sweeps otherwise.
    #[test]
    fn the_working_word_drawn_stands_still_only_when_the_system_asks_for_less_motion() {
        for reduced in [false, true] {
            let mut s = working(Instant::now());
            s.demo = false;
            let mut rt = rune::Runtime::new(s, |s, cx| view(s, cx), (WIDTH, 420.0), rune::Env::new(true, 1.0));
            rt.set_system_reduced_motion(reduced);
            WORD_STANDS_STILL.with(|still| still.set(None));
            rt.frame(0.0);
            assert!(rt.find("quick-working-word").is_some(), "the working line is drawn");
            assert_eq!(WORD_STANDS_STILL.with(std::cell::Cell::get), Some(reduced), "less motion asked: {reduced}");
        }
    }

    /// Quick Ask framed as its host frames it, from a fresh working window, for two seconds of window time, after
    /// `extra` frames put in between two of the sweep's steps: (frames, rebuilds).
    fn working_window_frames(extra: usize) -> (u32, u64) {
        let mut s = working(Instant::now());
        s.demo = false;
        let mut rt = rune::Runtime::new(s, |s, cx| view(s, cx), (WIDTH, 420.0), rune::Env::new(true, 1.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        let mut clock = 0.0;
        let frame_at = |rt: &mut rune::Runtime<State>, clock: &mut f64, at: f64| {
            rt.frame(at - *clock);
            *clock = at;
        };
        let next = |rt: &rune::Runtime<State>, clock: f64| rt.wake_deadline().map_or(clock + 0.25, |w| w.max(clock + 0.016_667));
        while clock < 0.5 {
            let at = next(&rt, clock);
            frame_at(&mut rt, &mut clock, at);
        }
        for _ in 0..extra {
            let at = (clock + 0.007).min(next(&rt, clock) - 0.001).max(clock + 0.001);
            frame_at(&mut rt, &mut clock, at);
            let at = next(&rt, clock);
            frame_at(&mut rt, &mut clock, at);
        }
        let (start, commits, mut frames) = (clock, rt.stats.commits, 0);
        while clock - start < 2.0 {
            let at = next(&rt, clock);
            frame_at(&mut rt, &mut clock, at);
            frames += 1;
        }
        assert!(sweeping(&rt.state), "the word sweeps throughout");
        (frames, rt.stats.commits - commits)
    }

    // speed-3 row 1: one wake a step of the sweep, and a rebuild only when the step moved. A wake asked 50 ms from
    // every poll started a chain of its own at each frame between two steps.
    #[test]
    fn the_working_word_rebuilds_once_a_step_however_often_quick_ask_frames() {
        let _engine = locust_core::native::hooks::no_saved_rules();
        let (frames, commits) = working_window_frames(0);
        assert!(commits <= 2, "{commits} rebuilds in two seconds: a poll between steps rebuilt Quick Ask");
        let (frames_after, commits_after) = working_window_frames(3);
        assert!(frames_after <= frames + 2, "{frames_after} frames after three extra frames, {frames} with none: a wake chain");
        assert!(commits_after <= 2, "{commits_after} rebuilds after three extra frames");
        // Framed every 10 ms (something else drawing all the while), it still rebuilds only when the step moves.
        let mut s = working(Instant::now());
        s.demo = false;
        let mut rt = rune::Runtime::new(s, |s, cx| view(s, cx), (WIDTH, 420.0), rune::Env::new(true, 1.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        let commits = rt.stats.commits;
        for _ in 0..200 {
            rt.frame(0.01);
        }
        let rebuilt = rt.stats.commits - commits;
        assert!(rebuilt <= 2, "{rebuilt} rebuilds in 200 frames over two seconds: a frame inside a step rebuilt Quick Ask");
    }

    // speed pass (6600e7451): the word's sweep stands at each 50 ms step by its live peak, painted with no rebuild; the
    // rebuild count no longer shows that it moves, so this reads the peak itself, step by step.
    #[test]
    fn the_working_words_peak_moves_at_each_step_with_no_rebuild() {
        let mut s = working(Instant::now());
        s.demo = false;
        let mut rt = rune::Runtime::new(s, |s, cx| view(s, cx), (WIDTH, 420.0), rune::Env::new(true, 1.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        let commits = rt.stats.commits;
        let mut peaks = vec![rt.state.peaks.now()];
        for _ in 0..40 {
            rt.frame(0.05);
            peaks.push(rt.state.peaks.now());
        }
        let moved = peaks.windows(2).filter(|pair| pair[0] != pair[1]).count();
        assert!(moved >= 36, "the word's peak moved at {moved} of 40 steps");
        assert!(rt.stats.commits - commits <= 2, "{} rebuilds while it stepped", rt.stats.commits - commits);
    }

    #[test]
    fn the_working_word_sweeps_on_the_main_windows_clock_unless_motion_is_reduced() {
        let mut s = working(Instant::now());
        s.demo = false;
        assert!(sweeping(&s));
        s.reduced_motion.set(true);
        assert!(!sweeping(&s), "less motion: the word stands still");
        s.reduced_motion.set(false);
        s.activity = Activity::WaitingForYou;
        assert!(!sweeping(&s), "waiting for the person is not working");
        s.activity = Activity::Working;
        s.visible = false;
        assert!(!sweeping(&s), "hidden, nothing moves");
    }
}
