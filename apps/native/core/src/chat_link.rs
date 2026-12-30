//! Shared chat-app link logic (Electron `main/chat-link.ts`, 0.831-0.832): what Discord, Slack, and Telegram
//! share — pairing one direct chat, routing messages to teammates, sending answers back, raising and settling
//! approval/question cards with Allow once / Deny, and keeping the encrypted token and state on disk.

use crate::approval::{Answer, Decision, Kind, Request};
use crate::chat_apps::{
    CHAT_LINK_MS, CHAT_STALE_MS, ChatAppBot, ChatAppChat, ChatAppCode, ChatAppId, ChatAppLink, ChatAppSettings,
    ChatTeammateRef, SlackTokens, addressed_teammate, teammate_commands,
};
use crate::chat_sleep::SleepGap;
use crate::command_plain::plain_command;
use crate::own_models::SecretBox;
use crate::protocol_tags::unwrap_protocol_tags;
use crate::secrets::scrub_secrets;
use chrono::{DateTime, Local, SecondsFormat, Utc};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The longest answer Locust reads for the chat; each app's own limits cut it further.
pub const MAX_ANSWER: usize = 15_000;
pub const MAX_ANSWERS_KEPT: usize = 200;
pub const MAX_CARDS_KEPT: usize = 50;
const MAX_CARD_POSTS_KEPT: usize = 200;
/// Room kept on a card for the line its answer adds later (`settle`): 'Answered: ' and an option of up to 60.
const SETTLED_ROOM: usize = 120;
/// The most messages that wait at once for the person to say who each is for.
const MAX_HELD: usize = 8;
pub const MAX_TURNS_KEPT: usize = 20;
/// A turn answered here, whose carry-on or check-fix still counts as from here, for this long.
pub const SUCCESSOR_MS: u64 = 30 * 60_000;
pub const HELD_MS: u64 = 10 * 60_000;
/// After this many wrong codes sent to the bot, the code shown in Settings stops working and a new one is made.
pub const WRONG_CODES: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatTeammate {
    pub teammate_id: String,
    pub name: String,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMission {
    pub mission_id: String,
    pub phase: String,
    pub events: Vec<Value>,
    pub started_by_kind: Option<String>,
    pub continues_from_mission_id: Option<String>,
    pub host_failure_message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatStart {
    Ok { mission_id: String },
    /// Native gives the actual admitted turn and its conversation's stable address.
    Admitted { mission_id: String, conversation_id: String },
    Err { message: String },
}

impl ChatStart {
    pub fn admitted(conversation_id: String, turn: Option<String>) -> Self {
        match turn {
            Some(mission_id) => Self::Admitted { mission_id, conversation_id },
            None => Self::Ok { mission_id: conversation_id },
        }
    }
}

#[derive(Clone, Debug)]
pub struct ChatAlert {
    pub cards: Vec<(Request, Option<String>)>,
    pub lines: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatBot {
    pub id: String,
    pub username: String,
    pub name: String,
    pub extra: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedCommand {
    pub command: String,
    pub rest: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    Allow,
    Deny,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatButton {
    pub label: String,
    pub data: String,
    pub style: Option<ButtonStyle>,
}

pub type ChatButtons = Vec<Vec<ChatButton>>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatSendExtra {
    pub answer_to: Option<String>,
    pub continued: bool,
    pub buttons: ChatButtons,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatCommand {
    pub command: String,
    pub description: String,
    pub words: Option<String>,
}

#[derive(Clone)]
pub enum TokenInput {
    Single(String),
    Slack(SlackTokens),
    Invalid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettledHow {
    Allowed,
    Denied,
    Answered,
    Gone,
}

pub type RespondFn = Arc<dyn Fn(&str, Option<&ChatButtons>) -> Option<String> + Send + Sync>;
pub type PressAnswerFn = Arc<dyn Fn(Option<&str>) + Send + Sync>;

pub struct ChatIncoming {
    pub from: String,
    pub bot: bool,
    pub place: String,
    pub direct: bool,
    pub id: String,
    pub text: Option<String>,
    pub sent_at: u64,
    pub reply_to: Option<String>,
    pub answer_to: Option<String>,
    pub name: Option<String>,
    pub username: Option<String>,
    pub command: Option<ParsedCommand>,
    pub respond: Option<RespondFn>,
}

pub struct ChatPress {
    pub from: String,
    pub place: String,
    pub message: String,
    pub data: String,
    pub answer: PressAnswerFn,
}

pub trait ChatEvents: Send + Sync {
    fn message(&self, incoming: ChatIncoming);
    fn press(&self, press: ChatPress);
    /// The same for a service read from a saved place: the place moves past this one as it is handed over, so one that
    /// was not handed over is read again, and one that may have started something never is.
    fn message_at(&self, incoming: ChatIncoming, next: i64) -> bool {
        self.set_offset(next);
        self.message(incoming);
        true
    }
    fn press_at(&self, press: ChatPress, next: i64) -> bool {
        self.set_offset(next);
        self.press(press);
        true
    }
    fn connected(&self);
    fn reconnecting(&self, _gap: SleepGap) {}
    fn may_reconnect(&self) -> bool {
        true
    }
    fn trouble(&self, message: &str, stop: bool);
    fn problem(&self, message: &str);
    fn note(&self, detail: &str);
    fn offset(&self) -> Option<i64>;
    fn set_offset(&self, offset: i64);
}

pub trait ChatTransport: Send + Sync {
    fn stop(&self);
    fn check_wake(self: Arc<Self>) {}
    fn send(&self, place: &str, text: &str, extra: &ChatSendExtra) -> Option<String>;
    fn edit(&self, place: &str, message: &str, text: &str);
    fn typing(&self, _place: &str) {}
    fn has_typing(&self) -> bool {
        false
    }
    fn typing_ms(&self) -> Option<u64> {
        None
    }
    fn working(&self, _place: &str, _message: &str, _on: bool) {}
    fn commands(&self, _list: &[ChatCommand]) -> Result<(), String> {
        Ok(())
    }
    fn who_is(&self, _user: &str) -> Option<(Option<String>, Option<String>)> {
        None
    }
}

pub struct ChatWords {
    pub address: fn(&str, &str) -> String,
    pub own: fn(&str) -> String,
    pub who_line: fn(&str, &str, &str) -> String,
    pub carry_on: &'static str,
    pub reply_to_card_or_own: &'static str,
    pub reply_to_card_only: &'static str,
    pub wrong_code: &'static str,
    pub help_more: Option<&'static str>,
    pub no_token: &'static str,
    pub unreadable: &'static str,
}

pub trait ChatApp: Send + Sync {
    fn id(&self) -> ChatAppId;
    fn file(&self) -> &'static str;
    fn escape(&self, text: &str) -> String;
    fn bold(&self, text: &str) -> String;
    fn italic(&self, text: &str) -> String;
    fn answer_parts(&self, name: &str, markdown: &str) -> Vec<String>;
    /// What Allow once allows, whole, in the app's own block, within `room` characters (`chat_apps::whole_within`).
    fn whole(&self, text: &str, room: usize) -> String;
    /// The most one card's message holds in this app.
    fn card_max(&self) -> usize;
    fn parse(&self, text: &str, bot: &ChatBot) -> Option<ParsedCommand>;
    fn code_in(&self, text: &str, bot: &ChatBot) -> Option<String>;
    fn fresh_code(&self) -> Result<String, String>;
    fn pairing(&self, bot: &ChatBot, code: &str, until: &str) -> (Option<ChatAppLink>, Option<ChatAppCode>);
    fn shown(&self, bot: &ChatBot) -> ChatAppBot;
    fn shape(&self, given: &TokenInput) -> Result<String, String>;
    fn verify(&self, secret: &str) -> Result<ChatBot, String>;
    fn keeps(&self, secret: &str) -> bool;
    fn connect(&self, secret: &str, bot: &ChatBot, events: Arc<dyn ChatEvents>) -> Arc<dyn ChatTransport>;
    fn forget(&self, _secret: &str, _bot: &ChatBot) {}
    fn words(&self) -> &ChatWords;
}

pub struct ChatLinkOptions {
    pub directory: PathBuf,
    pub secrets: Arc<dyn SecretBox>,
    pub refusal: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub computer: Arc<dyn Fn() -> String + Send + Sync>,
    pub team: Arc<dyn Fn() -> Vec<ChatTeammate> + Send + Sync>,
    pub start: Arc<dyn Fn(&str, &str, Option<&str>) -> ChatStart + Send + Sync>,
    pub read: Arc<dyn Fn(&str) -> Option<ChatMission> + Send + Sync>,
    pub live: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    pub carried: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    pub waiting: Arc<dyn Fn() -> Vec<(Request, Option<String>)> + Send + Sync>,
    pub decide: Arc<dyn Fn(Answer) -> bool + Send + Sync>,
    pub changed: Option<Arc<dyn Fn(ChatAppSettings) + Send + Sync>>,
    pub note: Option<Arc<dyn Fn(&str, &str) + Send + Sync>>,
    pub now: Option<Arc<dyn Fn() -> u64 + Send + Sync>>,
    pub typing_ms: Option<u64>,
}

#[derive(Clone, Debug)]
struct SavedChat {
    place: String,
    user: String,
    name: String,
    username: Option<String>,
    paired_at: String,
}

#[derive(Clone, Debug)]
struct SavedTurn {
    mission_id: String,
    conversation_id: Option<String>,
    teammate_id: String,
    answer_to: Option<String>,
    asked: Option<String>,
    at: u64,
    carried: bool,
}

#[derive(Clone, Debug)]
struct SavedQuestion {
    id: String,
    options: Vec<String>,
    words: bool,
}

#[derive(Clone, Debug)]
struct SavedCard {
    key: String,
    approval_id: String,
    mission_id: String,
    message_id: String,
    text: String,
    question: Option<SavedQuestion>,
}

#[derive(Clone, Debug)]
struct SavedAnswer {
    message_id: String,
    mission_id: String,
    conversation_id: Option<String>,
    teammate_id: Option<String>,
}

#[derive(Clone, Debug)]
struct SavedAnswered {
    mission_id: String,
    at: u64,
}

#[derive(Clone, Debug)]
struct Saved {
    token: String,
    bot: ChatBot,
    chat: Option<SavedChat>,
    offset: Option<i64>,
    current: Option<String>,
    fresh: Vec<String>,
    conversations: BTreeMap<String, String>,
    answers: Vec<SavedAnswer>,
    turns: Vec<SavedTurn>,
    cards: Vec<SavedCard>,
    // Claim the card before its transport call. No retry if its message id was
    // lost; the remote service may already have accepted the post.
    card_posts: Vec<String>,
    answered: Vec<SavedAnswered>,
    alerts: bool,
}

#[derive(Clone)]
struct LinkCode {
    code: String,
    until: u64,
}

struct HeldMessage {
    text: String,
    origin_id: String,
    origin_answer_to: Option<String>,
    at: u64,
    choices: Vec<String>,
}

/// An answer whose turn is settled and whose parts are not all sent: the rest waits here while the computer reconnects.
struct Unsent {
    /// The pairing it belongs to (`State::pairing`).
    pairing: u64,
    mission_id: String,
    conversation_id: Option<String>,
    teammate_id: Option<String>,
    origin: Option<SavedTurn>,
    successor_of: Option<String>,
    parts: std::collections::VecDeque<String>,
    index: usize,
}

struct PostingCard {
    mission_id: String,
    settled: Option<String>,
}

struct State {
    saved: Option<Saved>,
    secret: Option<String>,
    link: Option<LinkCode>,
    wrong_codes: usize,
    connected: bool,
    reconnecting: bool,
    /// Turns that ended while the computer reconnected, the first to end first.
    pending_ends: Vec<String>,
    unsent: Vec<Unsent>,
    /// Counts the chats this link was paired with: what belongs to one never reaches the next.
    pairing: u64,
    sleep_gaps: Vec<SleepGap>,
    message: Option<String>,
    transport: Option<Arc<dyn ChatTransport>>,
    commands_set: String,
    commands_at: u64,
    held: Vec<HeldMessage>,
    answering_here: HashSet<String>,
    // A host can finish before its start receipt arrives. The incoming-message
    // gate serializes starts; retain named ends until the receipt and working mark are installed.
    opening_ends: Option<Vec<String>>,
    ending: HashSet<String>,
    posting: HashMap<String, PostingCard>,
    wrong_code_at: HashMap<String, u64>,
    seen: Vec<String>,
    ticker_stop: Option<Arc<StopSignal>>,
    typing_stop: Option<Arc<StopSignal>>,
    /// The organization's policy, and nothing else, keeps this link from its bot: it starts again when that allows it.
    off_by_policy: bool,
    disposed: bool,
}

impl State {
    /// The chat this was for is no longer this link's.
    fn forget_unsent(&mut self) {
        self.pairing += 1;
        self.pending_ends.clear();
        self.unsent.clear();
    }

    fn wait_with(&mut self, mission_id: &str) {
        if !self.pending_ends.iter().any(|id| id == mission_id) {
            self.pending_ends.push(mission_id.to_owned());
        }
    }

    fn stop_waiting_with(&mut self, mission_id: &str) -> bool {
        let before = self.pending_ends.len();
        self.pending_ends.retain(|id| id != mission_id);
        self.pending_ends.len() != before
    }
}

#[cfg(test)]
thread_local! {
    /// Called once by this test's thread as it comes to wait for its turn.
    pub(crate) static AT_THE_GATE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    /// Called once by this test's thread when it has its turn, before it looks at its place in the chat.
    pub(crate) static BEFORE_THE_PLACE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    /// Called once by this test's thread as it writes its place in the chat.
    pub(crate) static WRITING_THE_PLACE: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    /// Called once by this test's thread when an ended turn has been handled but still counts as being answered.
    pub(crate) static AN_END_HANDLED: std::cell::RefCell<Option<Box<dyn FnOnce() + Send>>> = const { std::cell::RefCell::new(None) };
    /// Called once when the answers that waited for a reconnect this test's thread made have all been looked at.
    pub(crate) static WAITING_LOOKED_AT: std::cell::RefCell<Option<Box<dyn FnOnce() + Send>>> = const { std::cell::RefCell::new(None) };
    /// How often a link started by this test's thread looks at the refusal and its commands.
    static TICKER: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::from_secs(60)) };
}

fn ticker_period() -> Duration {
    #[cfg(test)]
    return TICKER.get();
    #[cfg(not(test))]
    Duration::from_secs(60)
}

#[derive(Default)]
pub(crate) struct StopSignal {
    stopped: Mutex<bool>,
    wake: Condvar,
    #[cfg(test)]
    wakes: std::sync::atomic::AtomicUsize,
}

impl StopSignal {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn stop(&self) {
        let mut stopped = self.stopped.lock().unwrap_or_else(|e| e.into_inner());
        *stopped = true;
        self.wake.notify_all();
    }

    fn is_stopped(&self) -> bool {
        *self.stopped.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sleep for `delay`, returning `false` as soon as `stop()` is called.
    fn wait(&self, delay: Duration) -> bool {
        let deadline = std::time::Instant::now() + delay;
        let mut stopped = self.stopped.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            #[cfg(test)]
            self.wakes.fetch_add(1, Ordering::Relaxed);
            if *stopped {
                return false;
            }
            let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) else {
                return true;
            };
            if left.is_zero() {
                return true;
            }
            stopped = self
                .wake
                .wait_timeout(stopped, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

pub struct ChatLink {
    app: Arc<dyn ChatApp>,
    options: ChatLinkOptions,
    file: PathBuf,
    state: Mutex<State>,
    turn_lock: Mutex<()>,
    /// Held by whoever sends what waited out a reconnect.
    flushing: Mutex<()>,
    persist_lock: Mutex<()>,
    /// When Locust opened: a message from before that came while it was closed.
    opened_at: u64,
}

struct EventsAdapter {
    link: std::sync::Weak<ChatLink>,
    stopped: Arc<StopSignal>,
}

impl EventsAdapter {
    fn current(&self, state: &State) -> bool {
        state.ticker_stop.as_ref().is_some_and(|signal| Arc::ptr_eq(signal, &self.stopped))
    }

    fn woken(&self) {
        if !self.stopped.is_stopped() && let Some(link) = self.link.upgrade() {
            link.check_transport_wake();
        }
    }

    /// Hands something over once it is its turn, unless the link was let go while it waited for that. False when the
    /// place after it could not be saved: started now, it would be started again by the next Locust that opens.
    fn hand_over(&self, next: Option<i64>, take: impl FnOnce(&Arc<ChatLink>)) -> bool {
        let Some(link) = self.link.upgrade() else { return true };
        #[cfg(test)]
        if let Some(at_the_gate) = AT_THE_GATE.with(|hook| hook.borrow_mut().take()) {
            at_the_gate();
        }
        let _turn = crate::invariants::gate(&link.turn_lock);
        if self.stopped.is_stopped() {
            return true;
        }
        match next.map(|next| link.persist_place(next, |state| self.current(state))) {
            Some(Err(_)) => return false,
            // The link was let go meanwhile, so its place did not move: whoever looks next is given this one again.
            Some(Ok(false)) => return true,
            Some(Ok(true)) | None => {}
        }
        take(&link);
        true
    }
}

/// Provider diagnostics are untrusted text too. In addition to the common
/// secret-shape scrubber, remove the exact credential even when a stand-in
/// returns an unusual shape. Slack's stored secret contains two fields.
fn safe_provider_words(words: &str, secret: Option<&str>) -> String {
    let mut clean = words.to_owned();
    if let Some(secret) = secret.filter(|s| !s.is_empty()) {
        clean = clean.replace(secret, "[redacted]");
        if let Ok(value) = serde_json::from_str::<Value>(secret) {
            for key in ["bot", "app"] {
                if let Some(part) = value[key].as_str().filter(|s| !s.is_empty()) {
                    clean = clean.replace(part, "[redacted]");
                }
            }
        }
    }
    scrub_secrets(&clean).0
}

impl ChatEvents for EventsAdapter {
    fn message(&self, incoming: ChatIncoming) {
        self.woken();
        self.hand_over(None, |link| link.take_message(incoming));
    }

    fn press(&self, press: ChatPress) {
        self.hand_over(None, |link| link.take_press(press));
    }

    fn message_at(&self, incoming: ChatIncoming, next: i64) -> bool {
        self.woken();
        self.hand_over(Some(next), |link| link.take_message(incoming))
    }

    fn press_at(&self, press: ChatPress, next: i64) -> bool {
        self.hand_over(Some(next), |link| link.take_press(press))
    }

    fn connected(&self) {
        let Some(link) = self.link.upgrade() else { return };
        let settings = {
            let mut state = crate::invariants::lock(&link.state);
            if !self.current(&state) {
                return;
            }
            let changed = !state.connected || state.message.is_some();
            state.connected = true;
            state.reconnecting = false;
            state.message = None;
            changed.then(|| link.settings_from(&state))
        };
        if let Some(settings) = settings {
            link.emit_changed(settings);
        }
        link.flush_pending_ends(&self.stopped);
    }

    fn reconnecting(&self, gap: SleepGap) {
        let Some(link) = self.link.upgrade() else { return };
        let settings = {
            let mut state = crate::invariants::lock(&link.state);
            if !self.current(&state) {
                return;
            }
            let changed = state.connected;
            state.reconnecting = true;
            state.sleep_gaps.push(gap);
            state.connected = false;
            changed.then(|| link.settings_from(&state))
        };
        if let Some(settings) = settings {
            link.emit_changed(settings);
        }
    }

    fn may_reconnect(&self) -> bool {
        // An organization's refusal is not asked here: the link's own minute look stops it, and starts it again.
        !self.stopped.is_stopped() && self.link.strong_count() > 0
    }

    fn trouble(&self, msg: &str, stop: bool) {
        if let Some(link) = self.link.upgrade() {
            let transport_to_stop = {
                let mut s = crate::invariants::lock(&link.state);
                if !self.current(&s) { return; }
                s.connected = false;
                s.message = Some(safe_provider_words(msg, s.secret.as_deref()));
                if stop {
                    if let Some(signal) = s.ticker_stop.take() {
                        signal.stop();
                    }
                    s.transport.take()
                } else {
                    None
                }
            };
            if let Some(t) = transport_to_stop {
                t.stop();
            }
            let settings = link.settings();
            link.emit_changed(settings);
        }
    }

    fn problem(&self, msg: &str) {
        if let Some(link) = self.link.upgrade() {
            let settings = {
                let mut s = crate::invariants::lock(&link.state);
                if !self.current(&s) { return; }
                s.message = Some(safe_provider_words(msg, s.secret.as_deref()));
                link.settings_from(&s)
            };
            link.emit_changed(settings);
        }
    }

    fn note(&self, detail: &str) {
        if let Some(link) = self.link.upgrade() {
            link.emit_note(detail);
        }
    }

    fn offset(&self) -> Option<i64> {
        let link = self.link.upgrade()?;
        let s = crate::invariants::lock(&link.state);
        self.current(&s).then(|| s.saved.as_ref().and_then(|sv| sv.offset)).flatten()
    }

    fn set_offset(&self, offset: i64) {
        if let Some(link) = self.link.upgrade() {
            let _ = link.persist_place(offset, |state| self.current(state));
        }
    }
}

pub fn create_chat_link(app: Arc<dyn ChatApp>, options: ChatLinkOptions) -> Arc<ChatLink> {
    let file = options.directory.join(app.file());
    let opened_at = options.now.as_ref().map(|now| now()).unwrap_or_else(now_ms_default);
    Arc::new(ChatLink {
        opened_at,
        app,
        options,
        file,
        state: Mutex::new(State {
            saved: None,
            secret: None,
            link: None,
            wrong_codes: 0,
            connected: false,
            reconnecting: false,
            pending_ends: Vec::new(),
            unsent: Vec::new(),
            pairing: 0,
            sleep_gaps: Vec::new(),
            message: None,
            transport: None,
            commands_set: String::new(),
            commands_at: 0,
            held: Vec::new(),
            answering_here: HashSet::new(),
            opening_ends: None,
            ending: HashSet::new(),
            posting: HashMap::new(),
            wrong_code_at: HashMap::new(),
            seen: Vec::new(),
            ticker_stop: None,
            typing_stop: None,
            off_by_policy: false,
            disposed: false,
        }),
        turn_lock: Mutex::new(()),
        flushing: Mutex::new(()),
        persist_lock: Mutex::new(()),
    })
}

/// The exact action, on a small screen (Electron `shared/approval-data.ts` `exactWhole`; 0.837 in the chat apps, 0.840
/// on the phone). A card's summary is the kind of action -- "Change 1 file", "Run a command" -- and its exact file or
/// command is the detail, which goes with it, anything shaped like a key taken out; None when the summary already says
/// it. The whole of it since 13 Dec 2026 (Colin: show it all): Allow once allows the whole detail, and a command's
/// second line can be the one that matters. Blank lines before it and space after it go; indents stay.
pub fn exact_whole(summary: &str, detail: &str) -> Option<String> {
    let normal = detail.replace("\r\n", "\n").replace('\r', "\n");
    let mut rest = normal.as_str();
    while let Some(end) = rest.find('\n')
        && rest[..end].chars().all(|c| c == ' ' || c == '\t')
    {
        rest = &rest[end + 1..];
    }
    let whole = rest.trim_end();
    if whole.trim().is_empty() || summary.contains(whole.trim()) {
        return None;
    }
    Some(scrub_secrets(whole).0)
}

/// The answer a turn gave, as the chat is told it: its last whole message, the reason it failed, or that it stopped.
pub fn chat_answer(mission: &ChatMission, name: &str) -> String {
    if mission.phase == "failed" {
        let event_why = mission
            .events
            .iter()
            .rev()
            .find(|ev| ev["type"] == "run.failed")
            .and_then(|ev| ev["payload"]["message"].as_str());
        let why = mission.host_failure_message.as_deref().or(event_why);
        return match why {
            Some(w) => format!("{name}\u{2019}s turn failed: {w}"),
            None => format!("{name}\u{2019}s turn failed."),
        };
    }
    if mission.phase != "completed" {
        return format!("{name}\u{2019}s turn stopped before it finished. What it did is in Locust.");
    }

    // Fold message.delta fragments by itemId, matching joinMessageFragments.
    let mut joined: Vec<(String, String, bool)> = Vec::new();
    for ev in &mission.events {
        if ev["type"] != "message.delta" {
            continue;
        }
        let item_id = ev["payload"]["itemId"].as_str().unwrap_or("").to_owned();
        let op = ev["payload"]["operation"].as_str().unwrap_or("append");
        let text = ev["payload"]["text"].as_str().unwrap_or("");
        let is_final = ev["payload"]["final"].as_bool().unwrap_or(false);
        if let Some(existing) = joined.iter_mut().rev().find(|(id, _, _)| *id == item_id) {
            if op == "replace" {
                existing.1 = text.to_owned();
            } else {
                existing.1.push_str(text);
            }
            existing.2 = is_final;
        } else {
            joined.push((item_id, text.to_owned(), is_final));
        }
    }
    let final_text = joined
        .iter()
        .rev()
        .find(|(_, _, is_final)| *is_final)
        .map(|(_, text, _)| unwrap_protocol_tags(text).trim().to_owned())
        .unwrap_or_default();

    if final_text.is_empty() {
        return format!("{name} finished without a written answer. What it did is in Locust.");
    }
    if final_text.chars().count() > MAX_ANSWER {
        let prefix: String = final_text.chars().take(MAX_ANSWER).collect();
        format!("{prefix}…")
    } else {
        final_text
    }
}

pub fn random_base64url(bytes_len: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes_len];
    crate::secure_random::fill(&mut buf).map_err(|e| e.to_string())?;
    Ok(encode_base64url(&buf))
}

fn encode_base64url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() * 4 + 2) / 3);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        out.push(TABLE[b0 >> 2] as char);
        out.push(TABLE[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((b1 & 0x0f) << 2) | (b2 >> 6)] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[b2 & 0x3f] as char);
        }
    }
    out
}

fn now_ms_default() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn iso_at(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let nanos = ((ms % 1000) * 1_000_000) as u32;
    DateTime::<Utc>::from_timestamp(secs, nanos)
        .unwrap_or_else(|| DateTime::<Utc>::from_timestamp(0, 0).unwrap())
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn local_at(ms: u64) -> DateTime<Local> {
    let secs = (ms / 1000) as i64;
    let nanos = ((ms % 1000) * 1_000_000) as u32;
    DateTime::<Utc>::from_timestamp(secs, nanos)
        .unwrap_or_else(|| DateTime::<Utc>::from_timestamp(0, 0).unwrap())
        .with_timezone(&Local)
}

/// When a message was sent, as it is read now: a time alone is today's, and one from last night can wait until morning.
fn sent_when(sent: DateTime<Local>, now: DateTime<Local>) -> String {
    let words = match (now.date_naive() - sent.date_naive()).num_days() {
        ..=0 => "%-I:%M %p",
        1 => "yesterday at %-I:%M %p",
        2..=6 => "%a %-I:%M %p",
        _ => "%b %-d, %-I:%M %p",
    };
    sent.format(words).to_string()
}

fn json_id(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        Some(s.to_owned())
    } else if let Some(n) = v.as_i64() {
        Some(n.to_string())
    } else {
        v.as_u64().map(|n| n.to_string())
    }
}

fn migrated(raw: &Value) -> Option<Saved> {
    if raw["schemaVersion"].as_u64() != Some(1) {
        return None;
    }
    let token = raw["token"].as_str()?.to_owned();
    let bot_val = &raw["bot"];
    let username = bot_val["username"].as_str()?.to_owned();
    let bot_id = json_id(&bot_val["id"]).unwrap_or_default();
    let bot_name = bot_val["name"].as_str().unwrap_or("").to_owned();
    let mut extra = BTreeMap::new();
    if let Some(obj) = bot_val["extra"].as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                extra.insert(k.clone(), s.to_owned());
            }
        }
    }
    let bot = ChatBot { id: bot_id, username, name: bot_name, extra };

    let chat = if raw["chat"].is_object() {
        let c = &raw["chat"];
        Some(SavedChat {
            place: json_id(&c["place"]).or_else(|| json_id(&c["id"])).unwrap_or_default(),
            user: json_id(&c["user"]).or_else(|| json_id(&c["userId"])).unwrap_or_default(),
            name: c["name"].as_str().unwrap_or("Your chat").to_owned(),
            username: c["username"].as_str().map(str::to_owned),
            paired_at: c["pairedAt"].as_str().map(str::to_owned).unwrap_or_else(|| iso_at(0)),
        })
    } else {
        None
    };

    let offset = raw["offset"].as_i64();
    let current = raw["current"].as_str().map(str::to_owned);
    let fresh = raw["fresh"]
        .as_array()
        .map(|arr| arr.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();

    let mut conversations = BTreeMap::new();
    if let Some(obj) = raw["conversations"].as_object() {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                conversations.insert(k.clone(), s.to_owned());
            }
        }
    }

    let answers = raw["answers"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|one| SavedAnswer {
                    message_id: json_id(&one["messageId"]).unwrap_or_default(),
                    mission_id: one["missionId"].as_str().unwrap_or("").to_owned(),
                    conversation_id: one["conversationId"].as_str().map(str::to_owned),
                    teammate_id: one["teammateId"].as_str().map(str::to_owned),
                })
                .collect()
        })
        .unwrap_or_default();

    let turns = raw["turns"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|turn| SavedTurn {
                    mission_id: turn["missionId"].as_str().unwrap_or("").to_owned(),
                    conversation_id: turn["conversationId"].as_str().map(str::to_owned),
                    teammate_id: turn["teammateId"].as_str().unwrap_or("").to_owned(),
                    answer_to: json_id(&turn["answerTo"]).or_else(|| json_id(&turn["replyTo"])),
                    asked: json_id(&turn["asked"]).or_else(|| json_id(&turn["replyTo"])),
                    at: turn["at"].as_u64().unwrap_or(0),
                    carried: turn["carried"] == true,
                })
                .collect()
        })
        .unwrap_or_default();

    let cards: Vec<SavedCard> = raw["cards"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|one| {
                    let question = if one["question"].is_object() {
                        let q = &one["question"];
                        Some(SavedQuestion {
                            id: q["id"].as_str().unwrap_or("").to_owned(),
                            options: q["options"]
                                .as_array()
                                .map(|opts| opts.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                                .unwrap_or_default(),
                            words: q["words"] == true,
                        })
                    } else {
                        None
                    };
                    SavedCard {
                        key: one["key"].as_str().unwrap_or("").to_owned(),
                        approval_id: one["approvalId"].as_str().unwrap_or("").to_owned(),
                        mission_id: one["missionId"].as_str().unwrap_or("").to_owned(),
                        message_id: json_id(&one["messageId"]).unwrap_or_default(),
                        text: one["text"].as_str().or_else(|| one["html"].as_str()).unwrap_or("").to_owned(),
                        question,
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let mut card_posts: Vec<String> = Vec::new();
    let mut seen_posts: HashSet<String> = HashSet::new();
    for id in raw["cardPosts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str())
    {
        if seen_posts.insert(id.to_owned()) {
            card_posts.push(id.to_owned());
        }
    }
    // Existing saved cards already have a known message receipt.
    for card in &cards {
        if seen_posts.insert(card.approval_id.clone()) {
            card_posts.push(card.approval_id.clone());
        }
    }

    let answered = raw["answered"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|one| SavedAnswered {
                    mission_id: one["missionId"].as_str().unwrap_or("").to_owned(),
                    at: one["at"].as_u64().unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();

    let alerts = raw["alerts"] == true;

    Some(Saved {
        token,
        bot,
        chat,
        offset,
        current,
        fresh,
        conversations,
        answers,
        turns,
        cards,
        card_posts,
        answered,
        alerts,
    })
}

fn saved_to_json(s: &Saved) -> Value {
    let mut bot_obj = json!({
        "id": s.bot.id,
        "username": s.bot.username,
        "name": s.bot.name,
    });
    if !s.bot.extra.is_empty() {
        bot_obj["extra"] = json!(s.bot.extra);
    }
    let mut out = json!({
        "schemaVersion": 1,
        "token": s.token,
        "bot": bot_obj,
    });
    if let Some(chat) = &s.chat {
        let mut c = json!({
            "place": chat.place,
            "user": chat.user,
            "name": chat.name,
            "pairedAt": chat.paired_at,
        });
        if let Some(u) = &chat.username {
            c["username"] = json!(u);
        }
        out["chat"] = c;
    }
    if let Some(offset) = s.offset {
        out["offset"] = json!(offset);
    }
    if let Some(current) = &s.current {
        out["current"] = json!(current);
    }
    if !s.fresh.is_empty() {
        out["fresh"] = json!(s.fresh);
    }
    if !s.conversations.is_empty() {
        out["conversations"] = json!(s.conversations);
    }
    if !s.answers.is_empty() {
        out["answers"] = json!(s.answers.iter().map(|a| {
            let mut obj = json!({"messageId": a.message_id, "missionId": a.mission_id});
            if let Some(conversation) = &a.conversation_id {
                obj["conversationId"] = json!(conversation);
            }
            if let Some(t) = &a.teammate_id {
                obj["teammateId"] = json!(t);
            }
            obj
        }).collect::<Vec<_>>());
    }
    if !s.turns.is_empty() {
        out["turns"] = json!(s.turns.iter().map(|t| {
            let mut obj = json!({"missionId": t.mission_id, "teammateId": t.teammate_id, "at": t.at});
            if let Some(conversation) = &t.conversation_id {
                obj["conversationId"] = json!(conversation);
            }
            if let Some(to) = &t.answer_to {
                obj["answerTo"] = json!(to);
            }
            if let Some(asked) = &t.asked {
                obj["asked"] = json!(asked);
            }
            if t.carried {
                obj["carried"] = json!(true);
            }
            obj
        }).collect::<Vec<_>>());
    }
    if !s.card_posts.is_empty() {
        out["cardPosts"] = json!(s.card_posts);
    }
    if !s.cards.is_empty() {
        out["cards"] = json!(s.cards.iter().map(|c| {
            let mut obj = json!({
                "key": c.key,
                "approvalId": c.approval_id,
                "missionId": c.mission_id,
                "messageId": c.message_id,
                "text": c.text,
            });
            if let Some(q) = &c.question {
                obj["question"] = json!({"id": q.id, "options": q.options, "words": q.words});
            }
            obj
        }).collect::<Vec<_>>());
    }
    if !s.answered.is_empty() {
        out["answered"] = json!(s.answered.iter().map(|a| json!({"missionId": a.mission_id, "at": a.at})).collect::<Vec<_>>());
    }
    if s.alerts {
        out["alerts"] = json!(true);
    }
    out
}

fn write_private_file(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = PathBuf::from(format!("{}.tmp", path.display()));
    let _ = std::fs::remove_file(&temp);
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&temp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&temp, path)
}

struct Replier<'a> {
    link: &'a ChatLink,
    respond: Option<RespondFn>,
    answer_to: Option<String>,
    responded: bool,
}

impl<'a> Replier<'a> {
    fn new(link: &'a ChatLink, respond: Option<RespondFn>, answer_to: Option<String>) -> Self {
        Self { link, respond, answer_to, responded: false }
    }

    fn pending(&self) -> bool {
        self.respond.is_some() && !self.responded
    }

    fn say(&mut self, text: &str, reply: bool, buttons: Option<&ChatButtons>) -> Option<String> {
        if !self.responded {
            if let Some(ref f) = self.respond {
                self.responded = true;
                return f(text, buttons);
            }
        }
        let extra = ChatSendExtra {
            answer_to: if reply { self.answer_to.clone() } else { None },
            continued: false,
            buttons: buttons.cloned().unwrap_or_default(),
        };
        self.link.send_raw(text, extra)
    }
}

impl ChatLink {
    fn now(&self) -> u64 {
        self.options.now.as_ref().map(|f| f()).unwrap_or_else(now_ms_default)
    }

    fn emit_changed(&self, settings: ChatAppSettings) {
        if let Some(ref cb) = self.options.changed {
            cb(settings);
        }
    }

    fn emit_note(&self, detail: &str) {
        if let Some(ref cb) = self.options.note {
            let clean = {
                let s = crate::invariants::lock(&self.state);
                safe_provider_words(detail, s.secret.as_deref())
            };
            cb(self.app.id().as_str(), &clean);
        }
    }

    fn settings_from(&self, s: &State) -> ChatAppSettings {
        let now = self.now();
        let bot = s.saved.as_ref().map(|sv| self.app.shown(&sv.bot));
        let chat = s.saved.as_ref().and_then(|sv| {
            sv.chat.as_ref().map(|c| ChatAppChat {
                name: c.name.clone(),
                username: c.username.clone(),
                paired_at: c.paired_at.clone(),
            })
        });
        let (link, code) = match (&s.saved, &s.link) {
            (Some(sv), Some(lc)) if lc.until > now => self.app.pairing(&sv.bot, &lc.code, &iso_at(lc.until)),
            _ => (None, None),
        };
        ChatAppSettings {
            bot,
            chat,
            link,
            code,
            connected: s.saved.is_some() && s.connected,
            message: s.message.clone(),
            alerts: s.saved.as_ref().filter(|sv| sv.alerts).map(|_| true),
        }
    }

    pub fn settings(&self) -> ChatAppSettings {
        let s = crate::invariants::lock(&self.state);
        self.settings_from(&s)
    }

    fn persist_snapshot(&self, _snapshot: Option<Saved>) -> std::io::Result<()> {
        let _guard = crate::invariants::gate(&self.persist_lock);
        // Serialize the current receipt, not a caller's earlier clone: an end may
        // consume its turn while another thread is waiting to publish its snapshot.
        let snapshot = crate::invariants::lock(&self.state).saved.clone();
        match snapshot {
            None => {
                let _ = std::fs::remove_file(&self.file);
                Ok(())
            }
            Some(sv) => write_private_file(&self.file, &saved_to_json(&sv).to_string()),
        }
    }

    /// Moves the place in the chat: on disk first, and only then for the next look. A place nobody could save is never
    /// asked past, whatever becomes of the link while it is written. False when the link is not `current` any more.
    fn persist_place(&self, offset: i64, current: impl Fn(&State) -> bool) -> std::io::Result<bool> {
        #[cfg(test)]
        if let Some(before) = BEFORE_THE_PLACE.with(|hook| hook.borrow_mut().take()) {
            before();
        }
        let _guard = crate::invariants::gate(&self.persist_lock);
        let mut moved = {
            let s = crate::invariants::lock(&self.state);
            if !current(&s) { return Ok(false); }
            let Some(saved) = s.saved.clone() else { return Ok(true) };
            saved
        };
        moved.offset = Some(offset);
        #[cfg(test)]
        if let Some(writing) = WRITING_THE_PLACE.with(|hook| hook.borrow_mut().take()) {
            writing();
        }
        write_private_file(&self.file, &saved_to_json(&moved).to_string())?;
        // Whatever else changed meanwhile waits for this lock to be written, with this place in it.
        if let Some(saved) = crate::invariants::lock(&self.state).saved.as_mut().filter(|saved| saved.bot == moved.bot) {
            saved.offset = Some(offset);
        }
        Ok(true)
    }

    pub fn keeps_key(&self) -> bool {
        let Ok(text) = std::fs::read_to_string(&self.file) else {
            return false;
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            return false;
        };
        v["token"].is_string()
    }

    pub fn load(self: &Arc<Self>) {
        let Ok(text) = std::fs::read_to_string(&self.file) else {
            return;
        };
        let Ok(parsed) = serde_json::from_str::<Value>(&text) else {
            return;
        };
        let Some(loaded) = migrated(&parsed) else {
            return;
        };
        let secret = if self.options.secrets.available() {
            self.options.secrets.open(&loaded.token).ok()
        } else {
            None
        };
        let valid_secret = secret.filter(|sec| self.app.keeps(sec));
        {
            let mut s = crate::invariants::lock(&self.state);
            s.saved = Some(loaded.clone());
            if valid_secret.is_none() {
                s.secret = None;
                s.message = Some(self.app.words().unreadable.to_owned());
                return;
            }
            s.secret = valid_secret;
        }
        if (self.options.refusal)().is_some() {
            crate::invariants::lock(&self.state).off_by_policy = true;
            return;
        }
        self.go_on_with(&loaded.turns);
    }

    /// Chat was turned off by the organization while Locust ran, or before it started, and is allowed again.
    pub fn start_if_allowed(self: &Arc<Self>) {
        let off = crate::invariants::lock(&self.state).off_by_policy;
        if !off || (self.options.refusal)().is_some() {
            return;
        }
        let turns = {
            let mut s = crate::invariants::lock(&self.state);
            s.off_by_policy = false;
            s.message = None;
            s.saved.as_ref().map(|sv| sv.turns.clone()).unwrap_or_default()
        };
        self.go_on_with(&turns);
        self.emit_changed(self.settings());
    }

    /// The bot is connected, and the turns it was waiting on are told of or waited for.
    fn go_on_with(self: &Arc<Self>, turns: &[SavedTurn]) {
        self.start_transport();
        for turn in turns {
            if (self.options.live)(&turn.mission_id) || turn.carried {
                continue;
            }
            self.run_ended(&turn.mission_id);
        }
        if turns.iter().any(|t| (self.options.live)(&t.mission_id)) {
            self.typing_on();
        }
    }

    pub fn set_token(self: &Arc<Self>, given: TokenInput) -> ChatAppSettings {
        if let Some(refused) = (self.options.refusal)() {
            let mut out = self.settings();
            out.message = Some(refused);
            return out;
        }
        let secret = match self.app.shape(&given) {
            Ok(s) => s,
            Err(msg) => {
                let mut out = self.settings();
                let parts = match &given {
                    TokenInput::Single(token) => vec![token.as_str()],
                    TokenInput::Slack(tokens) => vec![tokens.bot.as_str(), tokens.app.as_str()],
                    TokenInput::Invalid => Vec::new(),
                };
                out.message = Some(parts.into_iter().filter(|part| part.trim().len() >= 8)
                    .fold(scrub_secrets(&msg).0, |words, part| safe_provider_words(&words, Some(part.trim()))));
                return out;
            }
        };
        if !self.options.secrets.available() {
            let mut out = self.settings();
            out.message = Some("This computer cannot encrypt the token, so it was not kept.".into());
            return out;
        }
        // Obtain a code before a provider is asked or any credential is
        // kept. If entropy failed, the previous bot/link remains untouched.
        let code = match self.app.fresh_code() {
            Ok(code) => code,
            Err(_) => {
                let mut out = self.settings();
                out.message = Some("Locust could not make a new pairing code. Nothing changed.".into());
                return out;
            }
        };
        let bot = match self.app.verify(&secret) {
            Ok(b) => b,
            Err(msg) => {
                let mut out = self.settings();
                out.message = Some(safe_provider_words(&msg, Some(&secret)));
                return out;
            }
        };
        // A credential must never be stored or returned as a bot label, URL or
        // identifier even if a provider sends malformed metadata. It is stored
        // only after encryption below.
        if std::iter::once(&bot.id).chain([&bot.username, &bot.name])
            .chain(bot.extra.iter().flat_map(|(key, val)| [key, val]))
            .any(|word| safe_provider_words(word, Some(&secret)) != *word)
        {
            let mut out = self.settings();
            out.message = Some("The chat service returned unreadable bot settings. Nothing changed.".into());
            return out;
        }
        let sealed = match self.options.secrets.seal(&secret) {
            Ok(s) => s,
            Err(_) => {
                let mut out = self.settings();
                out.message = Some("The token could not be kept on this computer. Nothing changed.".into());
                return out;
            }
        };
        self.stop_transport();

        let (before, snapshot, changed_bot) = {
            let mut s = crate::invariants::lock(&self.state);
            let before = (s.saved.clone(), s.secret.clone(), s.link.clone());
            let same = s.saved.as_ref().filter(|prev| prev.bot.id == bot.id).cloned();
            let changed_bot = same.is_none();
            let mut next = same.unwrap_or_else(|| Saved {
                token: sealed.clone(),
                bot: bot.clone(),
                chat: None,
                offset: None,
                current: None,
                fresh: Vec::new(),
                conversations: BTreeMap::new(),
                answers: Vec::new(),
                turns: Vec::new(),
                cards: Vec::new(),
                card_posts: Vec::new(),
                answered: Vec::new(),
                alerts: false,
            });
            next.token = sealed;
            next.bot = bot;
            s.secret = Some(secret);
            s.commands_set.clear();
            s.message = None;
            if next.chat.is_none() {
                s.link = Some(LinkCode { code, until: self.now() + CHAT_LINK_MS });
                s.wrong_codes = 0;
            }
            s.saved = Some(next.clone());
            (before, Some(next), changed_bot)
        };

        if self.persist_snapshot(snapshot).is_err() {
            {
                let mut s = crate::invariants::lock(&self.state);
                (s.saved, s.secret, s.link) = before;
            }
            // The bot that was working goes on working.
            self.start_transport();
            let mut out = self.settings();
            out.message = Some("The token could not be kept on this computer. Nothing changed.".into());
            return out;
        }

        if changed_bot {
            let mut state = crate::invariants::lock(&self.state);
            state.reconnecting = false;
            state.forget_unsent();
        }
        self.start_transport();
        let settings = self.settings();
        self.emit_changed(settings.clone());
        settings
    }

    pub fn new_link(&self) -> ChatAppSettings {
        let settings = {
            let mut s = crate::invariants::lock(&self.state);
            if s.saved.is_none() {
                let mut out = self.settings_from(&s);
                out.message = Some(self.app.words().no_token.to_owned());
                return out;
            }
            let code = match self.app.fresh_code() {
                Ok(code) => code,
                Err(_) => {
                    let mut out = self.settings_from(&s);
                    out.message = Some("Locust could not make a new pairing code. Nothing changed.".into());
                    return out;
                }
            };
            s.link = Some(LinkCode { code, until: self.now() + CHAT_LINK_MS });
            s.wrong_codes = 0;
            self.settings_from(&s)
        };
        self.emit_changed(settings.clone());
        settings
    }

    pub fn remove(&self) -> ChatAppSettings {
        self.stop_transport();
        let (kept_saved, kept_secret, settings) = {
            let mut s = crate::invariants::lock(&self.state);
            if let Some(signal) = s.typing_stop.take() {
                signal.stop();
            }
            let ks = s.saved.take();
            let ksec = s.secret.take();
            s.link = None;
            s.message = None;
            s.held.clear();
            s.reconnecting = false;
            s.forget_unsent();
            (ks, ksec, self.settings_from(&s))
        };
        let _ = self.persist_snapshot(None);
        if let (Some(sv), Some(sec)) = (kept_saved, kept_secret) {
            self.app.forget(&sec, &sv.bot);
        }
        self.emit_changed(settings.clone());
        settings
    }

    pub fn set_alerts(&self, on: bool) -> ChatAppSettings {
        {
            let s = crate::invariants::lock(&self.state);
            if s.saved.is_none() {
                return self.settings_from(&s);
            }
        }
        if on {
            if let Some(refused) = (self.options.refusal)() {
                let mut out = self.settings();
                out.message = Some(refused);
                return out;
            }
        }
        let snapshot = {
            let mut s = crate::invariants::lock(&self.state);
            if let Some(sv) = s.saved.as_mut() {
                sv.alerts = on;
            }
            s.saved.clone()
        };
        if self.persist_snapshot(snapshot).is_err() {
            let mut s = crate::invariants::lock(&self.state);
            s.message = Some("That setting could not be saved. It lasts until Locust closes.".into());
        }
        let settings = self.settings();
        self.emit_changed(settings.clone());
        settings
    }

    pub fn alert(&self, said: ChatAlert) {
        {
            let s = crate::invariants::lock(&self.state);
            if !s.saved.as_ref().is_some_and(|sv| sv.alerts && sv.chat.is_some()) {
                return;
            }
        }
        if (self.options.refusal)().is_some() {
            return;
        }
        let _guard = crate::invariants::gate(&self.turn_lock);
        for (req, name) in &said.cards {
            self.post_card(req, name.as_deref(), false);
        }
        if said.lines.is_empty() {
            return;
        }
        let body = said
            .lines
            .iter()
            .map(|(title, b)| format!("{}\n{}", self.app.bold(title), self.app.escape(b)))
            .collect::<Vec<_>>()
            .join("\n\n");
        let _ = self.send_raw(&body, ChatSendExtra::default());
    }

    pub fn card_raised(&self, request: &Request, name: Option<&str>) {
        {
            let s = crate::invariants::lock(&self.state);
            if !s.saved.as_ref().is_some_and(|sv| sv.chat.is_some()) {
                return;
            }
        }
        if self.from_here(&request.mission_id).is_none() {
            return;
        }
        self.post_card(request, name, false);
    }

    pub fn card_settled(&self, approval_id: &str, how: SettledHow) {
        {
            let s = crate::invariants::lock(&self.state);
            let has_card = s.saved.as_ref().is_some_and(|sv| sv.cards.iter().any(|c| c.approval_id == approval_id));
            if !(has_card || s.posting.contains_key(approval_id)) || s.answering_here.contains(approval_id) {
                return;
            }
        }
        let said = match how {
            SettledHow::Allowed => "Allowed in Locust.",
            SettledHow::Denied => "Denied in Locust.",
            SettledHow::Answered => "Answered in Locust.",
            SettledHow::Gone => "No longer asked.",
        };
        self.settle(approval_id, said);
    }

    pub fn on_run_ended(&self, mission_id: &str) {
        self.run_ended(mission_id);
    }

    #[cfg(test)]
    pub(crate) fn wrong_code_at_len(&self) -> usize {
        crate::invariants::lock(&self.state).wrong_code_at.len()
    }

    pub fn dispose(&self) {
        {
            let mut s = crate::invariants::lock(&self.state);
            s.disposed = true;
            if let Some(signal) = s.typing_stop.take() {
                signal.stop();
            }
        }
        self.stop_transport();
    }

    pub(crate) fn stop_transport(&self) {
        let transport = Self::let_go(&mut crate::invariants::lock(&self.state));
        if let Some(t) = transport {
            t.stop();
        }
    }

    fn let_go(s: &mut State) -> Option<Arc<dyn ChatTransport>> {
        if let Some(signal) = s.ticker_stop.take() {
            signal.stop();
        }
        s.connected = false;
        s.sleep_gaps.clear();
        s.transport.take()
    }

    fn start_transport(self: &Arc<Self>) {
        let (secret, bot, stop_signal) = {
            let mut s = crate::invariants::lock(&self.state);
            if s.disposed || s.ticker_stop.is_some() || s.transport.is_some() {
                return;
            }
            let (Some(sv), Some(sec)) = (s.saved.as_ref(), s.secret.as_ref()) else {
                return;
            };
            let sec = sec.clone();
            let bot = sv.bot.clone();
            let signal = StopSignal::new();
            s.ticker_stop = Some(signal.clone());
            (sec, bot, signal)
        };
        let events: Arc<dyn ChatEvents> = Arc::new(EventsAdapter {
            link: Arc::downgrade(self),
            stopped: stop_signal.clone(),
        });
        let t = self.app.connect(&secret, &bot, events);
        {
            let mut s = crate::invariants::lock(&self.state);
            if s.disposed || stop_signal.is_stopped() {
                drop(s);
                t.stop();
                return;
            }
            s.transport = Some(t);
        }
        self.flush_pending_ends(&stop_signal);
        let weak = Arc::downgrade(self);
        let every = ticker_period();
        std::thread::spawn(move || {
            while stop_signal.wait(every) {
                let Some(link) = weak.upgrade() else { return };
                let stop = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if (link.options.refusal)().is_some() && link.stop_as_refused(&stop_signal) {
                        return true;
                    }
                    link.refresh_commands(false);
                    false
                }))
                .unwrap_or(false);
                if stop {
                    return;
                }
            }
        });
    }

    /// The organization turned chat off: the link stops and says why, until it is allowed again. `looked` is the link the
    /// refusal was seen for: one removed, replaced or allowed again while a message was in hand is left as it is, and the
    /// answer is false.
    pub(crate) fn stop_as_refused(&self, looked: &Arc<StopSignal>) -> bool {
        let transport = {
            // Not in the middle of a message: one whose place is saved is never asked for again, so it is answered first,
            // and the answer needs the bot.
            let _turn = crate::invariants::gate(&self.turn_lock);
            let Some(refused) = (self.options.refusal)() else { return false };
            let mut s = crate::invariants::lock(&self.state);
            if !s.ticker_stop.as_ref().is_some_and(|signal| Arc::ptr_eq(signal, looked)) {
                return false;
            }
            s.message = Some(refused);
            s.off_by_policy = true;
            Self::let_go(&mut s)
        };
        if let Some(t) = transport {
            t.stop();
        }
        self.emit_changed(self.settings());
        true
    }

    /// What the link's own look holds while it runs.
    #[cfg(test)]
    pub(crate) fn looking(&self) -> Arc<StopSignal> {
        crate::invariants::lock(&self.state).ticker_stop.clone().expect("the link is running")
    }

    fn send_raw(&self, text: &str, extra: ChatSendExtra) -> Option<String> {
        let (place, transport) = {
            let s = crate::invariants::lock(&self.state);
            (s.saved.as_ref()?.chat.as_ref()?.place.clone(), s.transport.clone()?)
        };
        transport.send(&place, text, &extra)
    }

    fn edit_raw(&self, message_id: &str, text: &str) {
        let (place, transport) = {
            let s = crate::invariants::lock(&self.state);
            let Some(place) = s.saved.as_ref().and_then(|sv| sv.chat.as_ref()).map(|c| c.place.clone()) else {
                return;
            };
            let Some(transport) = s.transport.clone() else { return };
            (place, transport)
        };
        transport.edit(&place, message_id, text);
    }

    fn ours(&self, team: &[ChatTeammate]) -> Vec<(String, String)> {
        let refs: Vec<ChatTeammateRef> = team
            .iter()
            .map(|m| ChatTeammateRef { teammate_id: m.teammate_id.clone(), name: m.name.clone() })
            .collect();
        teammate_commands(&refs)
    }

    fn refresh_commands(&self, force: bool) {
        let (transport, last_at, last_set) = {
            let mut s = crate::invariants::lock(&self.state);
            if !s.saved.as_ref().is_some_and(|sv| sv.chat.is_some()) {
                return;
            }
            let Some(t) = s.transport.clone() else { return };
            let now = self.now();
            if !force && now.saturating_sub(s.commands_at) < 60_000 {
                return;
            }
            s.commands_at = now;
            (t, s.commands_at, s.commands_set.clone())
        };
        let _ = last_at;
        let team = (self.options.team)();
        let commands = self.ours(&team);
        let mut list: Vec<ChatCommand> = team
            .iter()
            .take(90)
            .enumerate()
            .map(|(idx, mate)| ChatCommand {
                command: commands[idx].1.clone(),
                description: format!("Write to {} ({})", mate.name, mate.role).chars().take(256).collect(),
                words: Some(format!("Your message to {}", mate.name)),
            })
            .collect();
        list.push(ChatCommand { command: "who".into(), description: "Your teammates, and who you are writing to".into(), words: None });
        list.push(ChatCommand { command: "new".into(), description: "Start a new conversation with them".into(), words: Some("The first message of the new conversation".into()) });
        list.push(ChatCommand { command: "waiting".into(), description: "The cards waiting on you".into(), words: None });
        list.push(ChatCommand { command: "help".into(), description: "What you can do here".into(), words: None });

        let said = list
            .iter()
            .map(|c| format!("{}|{}|{}", c.command, c.description, c.words.as_deref().unwrap_or("")))
            .collect::<Vec<_>>()
            .join("\n");
        if said == last_set {
            return;
        }
        if transport.commands(&list).is_ok() {
            let mut s = crate::invariants::lock(&self.state);
            s.commands_set = said;
        }
    }

    fn help_text(&self, team: &[ChatTeammate]) -> String {
        let words = self.app.words();
        let commands = self.ours(team);
        let first = team.first();
        let example = match first {
            None => (words.address)("name", "Name"),
            Some(f) => (words.address)(&commands[0].1, &f.name),
        };
        let mut lines = vec![
            self.app.bold(&format!("Locust on {}", (self.options.computer)())),
            format!(
                "{} and a message writes to {}. After that, just write: it goes to the same teammate until you pick another.",
                self.app.escape(&example),
                first.map(|f| self.app.escape(&f.name)).unwrap_or_else(|| "that teammate".into())
            ),
            self.app.escape(words.carry_on),
            format!("{} starts a new conversation with whoever you are writing to.", self.app.escape(&(words.own)("new"))),
            format!(
                "{} lists your teammates. {} shows the cards waiting on you.",
                self.app.escape(&(words.own)("who")),
                self.app.escape(&(words.own)("waiting"))
            ),
        ];
        if let Some(more) = words.help_more {
            lines.push(self.app.escape(more));
        }
        lines.push("Locust answers while it is open on your computer. Approval cards here offer Allow once and Deny; Always stays in Locust.".into());
        lines.join("\n")
    }

    fn paired_from(&self, from: &str, place: &str) -> bool {
        let s = crate::invariants::lock(&self.state);
        s.saved.as_ref().and_then(|sv| sv.chat.as_ref()).is_some_and(|c| c.place == place && c.user == from)
    }

    fn pair(&self, incoming: &ChatIncoming) {
        let transport = {
            let s = crate::invariants::lock(&self.state);
            s.transport.clone()
        };
        let known = if incoming.name.is_none() {
            transport.as_ref().and_then(|t| t.who_is(&incoming.from))
        } else {
            None
        };
        let name = incoming
            .name
            .clone()
            .or_else(|| known.as_ref().and_then(|k| k.0.clone()))
            .unwrap_or_else(|| "Your chat".into());
        let username = incoming.username.clone().or_else(|| known.and_then(|k| k.1));
        let chat = SavedChat {
            place: incoming.place.clone(),
            user: incoming.from.clone(),
            name,
            username,
            paired_at: iso_at(self.now()),
        };
        let snapshot = {
            let mut s = crate::invariants::lock(&self.state);
            if let Some(sv) = s.saved.as_mut() {
                *sv = Saved {
                    token: sv.token.clone(),
                    bot: sv.bot.clone(),
                    chat: Some(chat),
                    offset: sv.offset,
                    current: None,
                    fresh: Vec::new(),
                    conversations: BTreeMap::new(),
                    answers: Vec::new(),
                    turns: Vec::new(),
                    cards: Vec::new(),
                    card_posts: Vec::new(),
                    answered: Vec::new(),
                    alerts: sv.alerts,
                };
            }
            s.link = None;
            s.wrong_codes = 0;
            s.message = None;
            s.held.clear();
            s.forget_unsent();
            s.saved.clone()
        };
        let _ = self.persist_snapshot(snapshot);
        let settings = self.settings();
        self.emit_changed(settings);
        let team = (self.options.team)();
        let welcome = format!("Paired with Locust on {}.\n\n{}", self.app.bold(&(self.options.computer)()), self.help_text(&team));
        if let Some(ref respond) = incoming.respond {
            let _ = respond(&welcome, None);
        } else {
            let _ = self.send_raw(&welcome, ChatSendExtra::default());
        }
        self.refresh_commands(true);
    }

    fn wrong_code(&self, incoming: &ChatIncoming) {
        let now = self.now();
        let (rotated_settings, should_send, transport) = {
            let mut s = crate::invariants::lock(&self.state);
            s.wrong_codes += 1;
            let mut rotated = None;
            if s.wrong_codes >= WRONG_CODES && s.link.is_some() {
                match self.app.fresh_code() {
                    Ok(code) => {
                        s.link = Some(LinkCode { code, until: now + CHAT_LINK_MS });
                        s.wrong_codes = 0;
                        s.message = Some("Too many wrong codes were sent to the bot, so Locust made a new one.".into());
                        rotated = Some(self.settings_from(&s));
                    }
                    Err(_) => {
                        // The old code has already had too many guesses.
                        // Do not keep accepting it or send a replacement.
                        s.link = None;
                        s.message = Some("Locust could not make a new pairing code. Ask for a new code in Locust.".into());
                        let settings = self.settings_from(&s);
                        drop(s);
                        self.emit_changed(settings);
                        return;
                    }
                }
            }
            s.wrong_code_at.retain(|_, at| now.saturating_sub(*at) < 60_000);
            let last = s.wrong_code_at.get(&incoming.place).copied();
            let can_send = !last.is_some_and(|l| now.saturating_sub(l) < 60_000);
            if can_send {
                s.wrong_code_at.insert(incoming.place.clone(), now);
            }
            (rotated, can_send, s.transport.clone())
        };
        if let Some(settings) = rotated_settings {
            self.emit_changed(settings);
        }
        if !should_send {
            return;
        }
        let said = self.app.escape(self.app.words().wrong_code);
        if let Some(ref respond) = incoming.respond {
            let _ = respond(&said, None);
        } else if let Some(t) = transport {
            let _ = t.send(&incoming.place, &said, &ChatSendExtra::default());
        }
    }

    fn typing_on(self: &Arc<Self>) {
        let (stop_signal, interval_ms) = {
            let mut s = crate::invariants::lock(&self.state);
            if s.typing_stop.is_some() {
                return;
            }
            let Some(t) = s.transport.as_ref() else { return };
            if !t.has_typing() {
                return;
            }
            let ms = self.options.typing_ms.or_else(|| t.typing_ms()).unwrap_or(4_500);
            let signal = StopSignal::new();
            s.typing_stop = Some(signal.clone());
            (signal, ms)
        };
        let weak = Arc::downgrade(self);
        std::thread::spawn(move || {
            struct ClearTyping {
                weak: std::sync::Weak<ChatLink>,
                signal: Arc<StopSignal>,
            }
            impl Drop for ClearTyping {
                fn drop(&mut self) {
                    if let Some(link) = self.weak.upgrade() {
                        let mut s = crate::invariants::lock(&link.state);
                        if s.typing_stop.as_ref().is_some_and(|cur| Arc::ptr_eq(cur, &self.signal)) {
                            s.typing_stop = None;
                        }
                    }
                }
            }
            let _guard = ClearTyping { weak: weak.clone(), signal: stop_signal.clone() };
            let interval = Duration::from_millis(interval_ms);
            loop {
                let Some(link) = weak.upgrade() else { return };
                if stop_signal.is_stopped() {
                    return;
                }
                let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let now = link.now();
                    let waiting_on: HashSet<String> = (link.options.waiting)()
                        .into_iter()
                        .map(|(req, _)| req.mission_id)
                        .collect();
                    let turn_ids: Vec<String> = {
                        let s = crate::invariants::lock(&link.state);
                        s.saved
                            .as_ref()
                            .map(|sv| sv.turns.iter().map(|t| t.mission_id.clone()).collect())
                            .unwrap_or_default()
                    };
                    let live_ids: HashSet<String> = turn_ids
                        .into_iter()
                        .filter(|id| (link.options.live)(id))
                        .collect();
                    let (place, transport, done) = {
                        let mut s = crate::invariants::lock(&link.state);
                        let mut working_any = false;
                        let mut empty = true;
                        if let Some(sv) = s.saved.as_mut() {
                            sv.turns.retain(|t| now.saturating_sub(t.at) <= 12 * 60 * 60_000 || live_ids.contains(&t.mission_id));
                            empty = sv.turns.is_empty();
                            working_any = sv.turns.iter().any(|t| live_ids.contains(&t.mission_id) && !waiting_on.contains(&t.mission_id));
                        }
                        if empty {
                            if s.typing_stop.as_ref().is_some_and(|cur| Arc::ptr_eq(cur, &stop_signal)) {
                                s.typing_stop = None;
                            }
                            (None, None, true)
                        } else {
                            let place = if working_any {
                                s.saved.as_ref().and_then(|sv| sv.chat.as_ref()).map(|c| c.place.clone())
                            } else {
                                None
                            };
                            (place, s.transport.clone(), false)
                        }
                    };
                    if done {
                        return true;
                    }
                    if let (Some(p), Some(t)) = (place, transport) {
                        t.typing(&p);
                    }
                    false
                }))
                .unwrap_or(false);
                if done || !stop_signal.wait(interval) {
                    return;
                }
            }
        });
    }

    fn send_to(self: &Arc<Self>, teammate: &ChatTeammate, text: &str, origin_id: &str, origin_answer_to: Option<&str>, reply: Option<&mut Replier<'_>>, continues: Option<&str>) {
        let kept = {
            let s = crate::invariants::lock(&self.state);
            let Some(sv) = s.saved.as_ref() else { return };
            if sv.fresh.contains(&teammate.teammate_id) {
                None
            } else {
                sv.conversations.get(&teammate.teammate_id).cloned()
            }
        };
        let kept_stands = kept
            .as_ref()
            .is_some_and(|k| (self.options.live)(k) || (self.options.read)(k).is_some());
        let follow_up_of = continues.or_else(|| if kept_stands { kept.as_deref() } else { None });
        let anchor = {
            let mut s = crate::invariants::lock(&self.state);
            s.opening_ends = Some(Vec::new());
            follow_up_of.and_then(|id| s.saved.as_ref().and_then(|sv| {
                sv.turns.iter().find(|t| t.mission_id == id).and_then(|t| t.conversation_id.clone())
                    .or_else(|| sv.answers.iter().rev().find(|a| a.mission_id == id).and_then(|a| a.conversation_id.clone()))
            }))
        };
        let started = (self.options.start)(&teammate.teammate_id, text, anchor.as_deref().or(follow_up_of));
        let (mission_id, conversation_id) = match started {
            ChatStart::Ok { mission_id } => (mission_id, None),
            ChatStart::Admitted { mission_id, conversation_id } => (mission_id, Some(conversation_id)),
            ChatStart::Err { message } => {
                let escaped = self.app.escape(&message);
                if let Some(r) = reply {
                    let _ = r.say(&escaped, true, None);
                } else {
                    let extra = ChatSendExtra { answer_to: origin_answer_to.map(str::to_owned), ..Default::default() };
                    let _ = self.send_raw(&escaped, extra);
                }
                self.finish_opening();
                return;
            }
        };

        let now = self.now();
        let (snapshot, place, transport) = {
            let mut s = crate::invariants::lock(&self.state);
            if let Some(sv) = s.saved.as_mut() {
                sv.current = Some(teammate.teammate_id.clone());
                sv.fresh.retain(|id| id != &teammate.teammate_id);
                sv.conversations.insert(teammate.teammate_id.clone(), mission_id.clone());
                sv.turns.push(SavedTurn {
                    mission_id: mission_id.clone(),
                    conversation_id: conversation_id.clone(),
                    teammate_id: teammate.teammate_id.clone(),
                    answer_to: origin_answer_to.map(str::to_owned),
                    asked: Some(origin_id.to_owned()),
                    at: now,
                    carried: false,
                });
                if sv.turns.len() > MAX_TURNS_KEPT {
                    let drop_n = sv.turns.len() - MAX_TURNS_KEPT;
                    sv.turns.drain(..drop_n);
                }
                sv.answers.push(SavedAnswer {
                    message_id: origin_id.to_owned(),
                    mission_id,
                    conversation_id,
                    teammate_id: Some(teammate.teammate_id.clone()),
                });
                if sv.answers.len() > MAX_ANSWERS_KEPT {
                    let drop_n = sv.answers.len() - MAX_ANSWERS_KEPT;
                    sv.answers.drain(..drop_n);
                }
            }
            let place = s.saved.as_ref().and_then(|sv| sv.chat.as_ref()).map(|c| c.place.clone());
            (s.saved.clone(), place, s.transport.clone())
        };
        let _ = self.persist_snapshot(snapshot);
        if let Some(r) = reply {
            if r.pending() {
                let to = self.app.bold(&format!("To {}", teammate.name));
                // Longer than the app takes, the reply would be refused and the command left waiting for one.
                let room = self.app.card_max().saturating_sub(to.encode_utf16().count() + 2);
                let said = crate::chat_apps::whole_within(
                    text,
                    room,
                    |part| self.app.escape(part),
                    |_| self.app.italic("The whole message was sent."),
                );
                let _ = r.say(&format!("{to}: {said}"), false, None);
            }
        }
        if let (Some(p), Some(t)) = (place, transport) {
            t.working(&p, origin_id, true);
        }
        self.typing_on();
        self.finish_opening();
    }

    /// A message is still being turned into a turn: an end that arrives now is held until its start is recorded.
    #[cfg(test)]
    pub(crate) fn is_opening(&self) -> bool {
        crate::invariants::lock(&self.state).opening_ends.is_some()
    }

    fn finish_opening(&self) {
        let ends = crate::invariants::lock(&self.state).opening_ends.take().unwrap_or_default();
        for mission_id in ends {
            self.run_ended(&mission_id);
        }
    }

    /// `asked`: the person asked to see what waits (chat-link.ts:707). A post nobody heard back from is never repeated
    /// by itself, but a card they ask for is shown, unless one with its buttons is known to be there already.
    fn post_card(&self, request: &Request, name: Option<&str>, asked: bool) {
        let should_prune = {
            let s = crate::invariants::lock(&self.state);
            s.saved.as_ref().is_some_and(|sv| sv.card_posts.len() >= MAX_CARD_POSTS_KEPT)
        };
        // Query waiting approvals outside `self.state` so pruning never drops a live waiting approval.
        let waiting_ids: Option<HashSet<String>> = should_prune.then(|| {
            (self.options.waiting)()
                .into_iter()
                .map(|(req, _)| req.approval_id)
                .collect()
        });
        let (place, transport, snapshot, added_claim, key) = {
            let mut s = crate::invariants::lock(&self.state);
            // A turn ending and a post starting share this lock; neither waits
            // for the other to return from the transport.
            if s.ending.contains(&request.mission_id) || s.posting.contains_key(&request.approval_id) {
                return;
            }
            let Some(transport) = s.transport.clone() else { return };
            let State { saved, posting, .. } = &mut *s;
            let Some(sv) = saved.as_mut() else { return };
            let Some(place) = sv.chat.as_ref().map(|c| c.place.clone()) else { return };
            let there = sv.cards.iter().any(|c| c.approval_id == request.approval_id);
            let claimed = sv.card_posts.iter().any(|id| id == &request.approval_id);
            if there || (claimed && !asked) {
                return;
            }
            // A button key must exist before the durable post claim.
            // Entropy failure is definitely no post, not a lost receipt.
            let key = match random_base64url(6) {
                Ok(key) => key,
                Err(_) => {
                    s.message = Some("Locust could not make a secure key for this card. It was not sent.".into());
                    let settings = self.settings_from(&s);
                    drop(s);
                    self.emit_changed(settings);
                    return;
                }
            };
            if !claimed {
                sv.card_posts.push(request.approval_id.clone());
            }
            // Drop only oldest entries beyond MAX_CARD_POSTS_KEPT that have no open card, no in-flight post, and no waiting approval.
            if let Some(waiting_ids) = &waiting_ids {
                let mut i = 0;
                while sv.card_posts.len() > MAX_CARD_POSTS_KEPT && i < sv.card_posts.len() {
                    let id = &sv.card_posts[i];
                    let keep = id == &request.approval_id
                        || sv.cards.iter().any(|c| c.approval_id == *id)
                        || posting.contains_key(id)
                        || waiting_ids.contains(id);
                    if keep {
                        i += 1;
                    } else {
                        sv.card_posts.remove(i);
                    }
                }
            }
            posting.insert(request.approval_id.clone(), PostingCard {
                mission_id: request.mission_id.clone(), settled: None,
            });
            (place, transport, saved.clone(), !claimed, key)
        };
        // A lost receipt is not a failed post. Record the attempt before the
        // operation. If that write fails, nothing is sent and the claim can go.
        if self.persist_snapshot(snapshot).is_err() {
            let mut s = crate::invariants::lock(&self.state);
            s.posting.remove(&request.approval_id);
            if added_claim && let Some(sv) = s.saved.as_mut() {
                sv.card_posts.retain(|id| id != &request.approval_id);
            }
            return;
        }
        self.post_card_now(request, name, &place, &transport, key);
        crate::invariants::lock(&self.state).posting.remove(&request.approval_id);
    }

    fn post_card_now(&self, request: &Request, name: Option<&str>, place: &str, transport: &Arc<dyn ChatTransport>, key: String) {
        let who = name.unwrap_or("A teammate");
        let words = self.app.words();
        let text: String;
        let mut buttons: ChatButtons = Vec::new();
        let mut question: Option<SavedQuestion> = None;

        if request.kind == Kind::Question {
            let asked = &request.questions;
            let only = if asked.len() == 1 { asked.first() } else { None };
            let said = asked
                .iter()
                .map(|one| {
                    let parts: Vec<&str> = [one.header.as_deref(), Some(one.question.as_str())]
                        .into_iter()
                        .flatten()
                        .filter(|p| !p.is_empty())
                        .collect();
                    scrub_secrets(&parts.join(": ")).0
                })
                .collect::<Vec<_>>()
                .join("\n");
            let asking = if said.is_empty() { scrub_secrets(&request.summary).0 } else { said };
            let head = self.app.bold(&format!("{who} is asking you"));
            let mut tail = String::new();
            if only.is_none_or(|q| q.is_secret) {
                tail.push_str(&format!("\n\n{}", self.app.italic("Answer it in Locust on your computer.")));
            } else if let Some(only) = only {
                let labels: Vec<String> = only.options.iter().take(8).map(|o| o.label.clone()).collect();
                let free = only.options.is_empty() || only.is_other;
                buttons = labels
                    .iter()
                    .enumerate()
                    .map(|(idx, label)| {
                        vec![ChatButton {
                            label: label.chars().take(60).collect(),
                            data: format!("o:{key}:{idx}"),
                            style: None,
                        }]
                    })
                    .collect();
                let more = only.options.len() - labels.len();
                if more > 0 {
                    tail.push_str(&format!("\n\n{}", self.app.italic(&format!("{more} more to choose from in Locust on your computer."))));
                }
                if free {
                    let hint = if labels.is_empty() { words.reply_to_card_only } else { words.reply_to_card_or_own };
                    tail.push_str(&format!("\n\n{}", self.app.italic(hint)));
                }
                question = Some(SavedQuestion { id: only.id.clone(), options: labels, words: free });
            }
            // A question can be longer than the app takes in one message, which would be refused and never seen.
            let room = self
                .app
                .card_max()
                .saturating_sub(SETTLED_ROOM + head.encode_utf16().count() + tail.encode_utf16().count() + 1);
            let body = crate::chat_apps::whole_within(
                &asking,
                room,
                |part| self.app.escape(part),
                |more| self.app.italic(&self.app.escape(&crate::chat_apps::chat_more_in_locust(more))),
            );
            text = format!("{head}\n{body}{tail}");
        } else {
            // WHAT IS ALLOWED IS SAID (Electron chat-link.ts, 0.837): the detail goes with the card, the whole of it
            // since 13 Dec 2026, folded where the app folds and cut only where a message cannot hold it, saying how
            // much more Locust has. A command Locust can read says what it is for, too (0.840, command_plain.rs).
            let whole = exact_whole(&request.summary, &request.detail);
            let plain = if request.kind == Kind::Command {
                plain_command(&request.detail)
            } else {
                None
            };
            let head = format!(
                "{}\n{}",
                self.app.bold(&format!("{who} needs your approval")),
                self.app.escape(&scrub_secrets(&request.summary).0)
            );
            let tail = plain.map(|p| format!("\n{}", self.app.escape(&scrub_secrets(&p.said).0))).unwrap_or_default();
            let room = self
                .app
                .card_max()
                .saturating_sub(SETTLED_ROOM + head.encode_utf16().count() + tail.encode_utf16().count() + 1);
            let shown = whole.map(|w| format!("\n{}", self.app.whole(&w, room))).unwrap_or_default();
            text = format!("{head}{shown}{tail}");
            buttons = vec![vec![
                ChatButton { label: "Allow once".into(), data: format!("y:{key}"), style: Some(ButtonStyle::Allow) },
                ChatButton { label: "Deny".into(), data: format!("n:{key}"), style: Some(ButtonStyle::Deny) },
            ]];
        }

        let Some(message_id) = transport.send(place, &text, &ChatSendExtra { buttons, ..Default::default() }) else {
            return;
        };
        let (settled, snapshot) = {
            let mut s = crate::invariants::lock(&self.state);
            let settled = s.posting.remove(&request.approval_id).and_then(|post| post.settled);
            if let Some(sv) = s.saved.as_mut()
                && sv.chat.as_ref().is_some_and(|chat| chat.place == place)
                && sv.card_posts.iter().any(|id| id == &request.approval_id)
                && settled.is_none()
            {
                sv.cards.push(SavedCard {
                    key,
                    approval_id: request.approval_id.clone(),
                    mission_id: request.mission_id.clone(),
                    message_id: message_id.clone(),
                    text: text.clone(),
                    question,
                });
                if sv.cards.len() > MAX_CARDS_KEPT {
                    let drop_n = sv.cards.len() - MAX_CARDS_KEPT;
                    sv.cards.drain(..drop_n);
                }
            }
            (settled, s.saved.clone())
        };
        let _ = self.persist_snapshot(snapshot);
        if let Some(said) = settled {
            // The known message id arrived after the turn ended. No active
            // card ever becomes visible to the press handler. Edit the exact
            // message at its original transport, once, to remove its buttons.
            transport.edit(place, &message_id, &format!("{text}\n\n{}", self.app.bold(&said)));
        }
    }

    /// Answers a card whose message is `message_id`, while the chat this link is paired with becomes `place`.
    #[cfg(test)]
    pub(crate) fn settle_as_the_chat_changes(self: &Arc<Self>, message_id: &str, place: &str) {
        crate::invariants::lock(&self.state).saved.as_mut().unwrap().cards.push(SavedCard {
            key: "ap_1".into(), approval_id: "ap_1".into(), mission_id: "m_1".into(), message_id: message_id.into(),
            text: "May I?".into(), question: None,
        });
        let saving = crate::invariants::gate(&self.persist_lock);
        let link = self.clone();
        let settling = std::thread::spawn(move || link.settle("ap_1", "Allowed."));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !crate::invariants::lock(&self.state).saved.as_ref().unwrap().cards.is_empty() {
            assert!(std::time::Instant::now() < until, "the card was never taken");
            std::thread::yield_now();
        }
        crate::invariants::lock(&self.state).saved.as_mut().unwrap().chat.as_mut().unwrap().place = place.into();
        drop(saving);
        settling.join().unwrap();
    }

    fn settle(&self, approval_id: &str, said: &str) {
        let (card, snapshot) = {
            let mut s = crate::invariants::lock(&self.state);
            if let Some(post) = s.posting.get_mut(approval_id) {
                if post.settled.is_none() {
                    post.settled = Some(said.to_owned());
                }
                return;
            }
            let Some(sv) = s.saved.as_mut() else { return };
            let Some(pos) = sv.cards.iter().position(|c| c.approval_id == approval_id) else {
                return;
            };
            let card = sv.cards.remove(pos);
            // The chat this card is in, taken with the card: by the time it is edited another chat may be paired.
            let place = sv.chat.as_ref().map(|c| c.place.clone());
            let snapshot = sv.clone();
            ((card, place.zip(s.transport.clone())), Some(snapshot))
        };
        let _ = self.persist_snapshot(snapshot);
        let (card, Some((place, transport))) = card else { return };
        transport.edit(&place, &card.message_id, &format!("{}\n\n{}", card.text, self.app.bold(said)));
    }

    fn from_here(&self, mission_id: &str) -> Option<(Option<SavedTurn>, Option<String>)> {
        let now = self.now();
        let (turn, has_candidates, carried_ids, recent_ids) = {
            let s = crate::invariants::lock(&self.state);
            let sv = s.saved.as_ref()?;
            if let Some(t) = sv.turns.iter().find(|t| t.mission_id == mission_id) {
                return Some((Some(t.clone()), None));
            }
            if sv.answered.iter().any(|a| a.mission_id == mission_id) {
                return None;
            }
            let carried: Vec<String> = sv.turns.iter().filter(|t| t.carried).map(|t| t.mission_id.clone()).collect();
            let recent: Vec<String> = sv
                .answered
                .iter()
                .filter(|a| now.saturating_sub(a.at) < SUCCESSOR_MS)
                .map(|a| a.mission_id.clone())
                .collect();
            (!carried.is_empty() || !recent.is_empty(), carried.is_empty() && recent.is_empty(), carried, recent)
        };
        let _ = turn;
        if has_candidates {
            return None;
        }
        let mission = (self.options.read)(mission_id)?;
        let before = mission.continues_from_mission_id?;
        let kind = mission.started_by_kind.as_deref();
        if kind != Some("carry-on") && kind != Some("check-fix") {
            return None;
        }
        if carried_ids.contains(&before) || recent_ids.contains(&before) {
            Some((None, Some(before)))
        } else {
            None
        }
    }

    fn answer_turn(&self, pairing: u64, mission_id: &str, teammate_id: Option<&str>, origin: Option<SavedTurn>, successor_of: Option<String>, conversation_id: Option<String>) {
        let mission = (self.options.read)(mission_id);
        let team = (self.options.team)();
        let name = teammate_id
            .and_then(|id| team.iter().find(|m| m.teammate_id == id))
            .map(|m| m.name.as_str())
            .unwrap_or("Your teammate");
        let said = match mission {
            None => format!("{name}\u{2019}s answer could not be read. It is in Locust."),
            Some(ref m) => chat_answer(m, name),
        };
        let scrubbed = scrub_secrets(&said).0;
        self.send_answer(Unsent {
            pairing, conversation_id, origin, successor_of,
            mission_id: mission_id.to_owned(),
            teammate_id: teammate_id.map(str::to_owned),
            parts: self.app.answer_parts(name, &scrubbed).into(),
            index: 0,
        });
    }

    /// Sends what is left of an answer to the chat it belongs to. A part goes once: sent, or lost without a word of it.
    /// One that was not tried yet waits when the computer is reconnecting.
    fn send_answer(&self, mut answer: Unsent) {
        while let Some(part) = answer.parts.front() {
            self.check_transport_wake();
            let (place, transport) = {
                let mut s = crate::invariants::lock(&self.state);
                if s.pairing != answer.pairing {
                    return;
                }
                if s.reconnecting {
                    s.unsent.push(answer);
                    return;
                }
                let place = s.saved.as_ref().and_then(|sv| sv.chat.as_ref()).map(|c| c.place.clone());
                let (Some(place), Some(transport)) = (place, s.transport.clone()) else { break };
                (place, transport)
            };
            let extra = ChatSendExtra {
                answer_to: answer.origin.as_ref().and_then(|o| o.answer_to.clone()),
                continued: answer.index > 0,
                buttons: Vec::new(),
            };
            if let Some(message_id) = transport.send(&place, part, &extra) {
                // Known at once: the person can reply to this part while the rest still waits.
                let snapshot = {
                    let mut s = crate::invariants::lock(&self.state);
                    if s.pairing != answer.pairing {
                        return;
                    }
                    let Some(sv) = s.saved.as_mut() else { return };
                    sv.answers.push(SavedAnswer {
                        message_id,
                        mission_id: answer.mission_id.clone(),
                        conversation_id: answer.conversation_id.clone(),
                        teammate_id: answer.teammate_id.clone(),
                    });
                    if sv.answers.len() > MAX_ANSWERS_KEPT {
                        let drop_n = sv.answers.len() - MAX_ANSWERS_KEPT;
                        sv.answers.drain(..drop_n);
                    }
                    s.saved.clone()
                };
                let _ = self.persist_snapshot(snapshot);
            }
            answer.parts.pop_front();
            answer.index += 1;
        }
        let Unsent { pairing, mission_id, teammate_id, origin, successor_of, .. } = answer;
        let (place, transport, snapshot) = {
            let mut s = crate::invariants::lock(&self.state);
            if s.pairing != pairing {
                return;
            }
            let place = s.saved.as_ref().and_then(|sv| sv.chat.as_ref()).map(|c| c.place.clone());
            let transport = s.transport.clone();
            if let Some(sv) = s.saved.as_mut() {
                // The next message goes on from here, unless the chat has gone on from a newer turn already.
                if let Some(tid) = teammate_id
                    && sv.conversations.get(&tid).is_none_or(|kept| *kept == mission_id || successor_of.as_ref() == Some(kept)
                        || origin.as_ref().is_some_and(|turn| turn.mission_id == *kept))
                {
                    sv.conversations.insert(tid, mission_id);
                }
            }
            (place, transport, s.saved.clone())
        };
        if let (Some(asked), Some(p), Some(t)) = (origin.and_then(|o| o.asked), place, transport) {
            t.working(&p, &asked, false);
        }
        let _ = self.persist_snapshot(snapshot);
    }

    fn check_transport_wake(&self) {
        let transport = crate::invariants::lock(&self.state).transport.clone();
        if let Some(transport) = transport {
            transport.check_wake();
        }
    }

    fn flush_pending_ends(self: &Arc<Self>, signal: &Arc<StopSignal>) {
        {
            let state = crate::invariants::lock(&self.state);
            if !state.connected || state.transport.is_none()
                || state.ticker_stop.as_ref().is_none_or(|current| !Arc::ptr_eq(signal, current))
            {
                return;
            }
            if state.unsent.is_empty() && state.pending_ends.is_empty() {
                return;
            }
        }
        {
            let link = self.clone();
            let signal = signal.clone();
            #[cfg(test)]
            let looked_at = WAITING_LOOKED_AT.with(|hook| hook.borrow_mut().take());
            std::thread::spawn(move || {
                let current = |state: &State| state.connected
                    && state.ticker_stop.as_ref().is_some_and(|current| Arc::ptr_eq(&signal, current));
                // Every good look at the chat asks for this: one at a time, or a later answer passes an earlier one.
                let _one = crate::invariants::gate(&link.flushing);
                let pending: Vec<_> = {
                    let state = crate::invariants::lock(&link.state);
                    state.pending_ends.iter().filter(|id| !state.ending.contains(*id)).cloned().collect()
                };
                loop {
                    let answer = {
                        let mut state = crate::invariants::lock(&link.state);
                        if !current(&state) || state.unsent.is_empty() { break }
                        state.unsent.remove(0)
                    };
                    link.send_answer(answer);
                }
                for id in pending {
                    let ready = {
                        let mut state = crate::invariants::lock(&link.state);
                        current(&state) && state.stop_waiting_with(&id)
                    };
                    if ready {
                        link.run_ended(&id);
                    }
                }
                #[cfg(test)]
                if let Some(done) = looked_at {
                    done();
                }
            });
        }
    }

    fn run_ended(&self, mission_id: &str) {
        {
            let mut s = crate::invariants::lock(&self.state);
            if let Some(ends) = s.opening_ends.as_mut() {
                if !ends.iter().any(|id| id == mission_id) {
                    ends.push(mission_id.to_owned());
                }
                return;
            }
            if !s.ending.insert(mission_id.to_owned()) {
                return;
            }
        }
        self.run_ended_now(mission_id);
        #[cfg(test)]
        if let Some(handled) = AN_END_HANDLED.with(|hook| hook.borrow_mut().take()) {
            handled();
        }
        let retry = {
            let mut state = crate::invariants::lock(&self.state);
            state.ending.remove(mission_id);
            state.connected && state.transport.is_some() && state.stop_waiting_with(mission_id)
        };
        if retry {
            self.run_ended(mission_id);
        }
    }

    fn run_ended_now(&self, mission_id: &str) {
        // A paused worker may finish before the periodic wake check gets its turn.
        self.check_transport_wake();
        let pairing = crate::invariants::lock(&self.state).pairing;
        let from_here = self.from_here(mission_id);
        let cards_for_mission: Vec<String> = {
            let mut s = crate::invariants::lock(&self.state);
            let Some(sv) = s.saved.as_ref() else { return };
            if sv.chat.is_none() {
                return;
            }
            let cards: Vec<_> = sv.cards
                .iter()
                .filter(|c| c.mission_id == mission_id)
                .map(|c| c.approval_id.clone())
                .chain(s.posting.iter().filter(|(_, post)| post.mission_id == mission_id).map(|(id, _)| id.clone()))
                .collect();
            if s.pairing != pairing {
                return;
            }
            if s.reconnecting && (from_here.is_some() || !cards.is_empty()) {
                s.wait_with(mission_id);
                return;
            }
            cards
        };
        for approval_id in cards_for_mission {
            self.settle(&approval_id, "The turn ended before this was answered.");
        }
        let Some((turn, successor_of)) = from_here else {
            return;
        };
        if turn.is_some() && (self.options.carried)(mission_id) {
            let snapshot = {
                let mut s = crate::invariants::lock(&self.state);
                if let Some(sv) = s.saved.as_mut() {
                    for t in &mut sv.turns {
                        if t.mission_id == mission_id {
                            t.carried = true;
                        }
                    }
                }
                s.saved.clone()
            };
            let _ = self.persist_snapshot(snapshot);
            return;
        }
        let now = self.now();
        let (origin, teammate_id, conversation_id, snapshot) = {
            let mut s = crate::invariants::lock(&self.state);
            if s.pairing != pairing {
                return;
            }
            if s.reconnecting {
                s.wait_with(mission_id);
                return;
            }
            let sv = s.saved.as_mut();
            let origin = turn.or_else(|| {
                successor_of
                    .as_deref()
                    .and_then(|so| sv.as_ref().and_then(|v| v.turns.iter().find(|t| t.mission_id == so).cloned()))
            });
            let teammate_id = origin.as_ref().map(|o| o.teammate_id.clone()).or_else(|| {
                successor_of.as_deref().and_then(|so| {
                    sv.as_ref().and_then(|v| {
                        v.conversations.iter().find(|(_, id)| id.as_str() == so).map(|(tid, _)| tid.clone())
                    })
                })
            });
            let conversation_id = origin.as_ref().and_then(|t| t.conversation_id.clone()).or_else(|| {
                successor_of.as_deref().and_then(|so| sv.as_ref().and_then(|v| {
                    v.answers.iter().rev().find(|a| a.mission_id == so).and_then(|a| a.conversation_id.clone())
                }))
            });
            if let Some(v) = sv {
                v.turns.retain(|t| t.mission_id != mission_id && Some(t.mission_id.as_str()) != successor_of.as_deref());
                v.answered.retain(|a| now.saturating_sub(a.at) < SUCCESSOR_MS);
                v.answered.push(SavedAnswered { mission_id: mission_id.to_owned(), at: now });
                if v.answered.len() > MAX_TURNS_KEPT {
                    let drop_n = v.answered.len() - MAX_TURNS_KEPT;
                    v.answered.drain(..drop_n);
                }
            } else {
                return;
            }
            (origin, teammate_id, conversation_id, s.saved.clone())
        };
        // Consume the durable turn before sending anything: if posting loses its
        // receipt, or Locust closes mid-send, a restart must not send it again.
        if self.persist_snapshot(snapshot).is_err() {
            // The run has its answer, but this attempt cannot be posted
            // without its durable delivery record. Tell the local window,
            // not the linked chat, and do not expose the I/O error.
            let settings = {
                let mut s = crate::invariants::lock(&self.state);
                s.message = Some("The answer could not be sent because its delivery record could not be saved. The answer is in Locust.".into());
                self.settings_from(&s)
            };
            self.emit_changed(settings);
            return;
        }
        self.answer_turn(pairing, mission_id, teammate_id.as_deref(), origin, successor_of, conversation_id);
    }

    #[cfg(test)]
    pub(crate) fn waiting_reply_counts_for_test(&self) -> (usize, usize) {
        let state = crate::invariants::lock(&self.state);
        (state.pending_ends.len(), state.unsent.len())
    }

    /// Holds the gate the messages take turns at, as one being handled does.
    #[cfg(test)]
    pub(crate) fn hold_turns(&self) -> impl Drop + '_ {
        crate::invariants::gate(&self.turn_lock)
    }

    #[cfg(test)]
    pub(crate) fn still_answering(&self) -> bool {
        !crate::invariants::lock(&self.state).ending.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn pair_now(&self, incoming: &ChatIncoming) {
        self.pair(incoming);
    }

    #[cfg(test)]
    pub fn handle_message(self: &Arc<Self>, incoming: ChatIncoming) {
        let _guard = crate::invariants::gate(&self.turn_lock);
        self.take_message(incoming);
    }

    /// The caller holds the turn gate.
    fn take_message(self: &Arc<Self>, incoming: ChatIncoming) {
        if !incoming.direct || incoming.bot || incoming.from.is_empty() {
            return;
        }
        let (bot, during_sleep) = {
            let mut s = crate::invariants::lock(&self.state);
            if s.disposed { return; }
            let Some(bot) = s.saved.as_ref().map(|sv| sv.bot.clone()) else { return };
            let key = format!("{}:{}:{}", bot.id, incoming.place, incoming.id);
            if s.seen.contains(&key) {
                return;
            }
            s.seen.push(key);
            if s.seen.len() > 500 {
                let drop_n = s.seen.len() - 500;
                s.seen.drain(..drop_n);
            }
            (bot, s.sleep_gaps.iter().any(|gap| gap.contains(incoming.sent_at)))
        };

        let mut reply = Replier::new(self, incoming.respond.clone(), incoming.answer_to.clone());
        let text = incoming.text.as_deref().unwrap_or("").trim();

        let code = if incoming.command.is_none() && !text.is_empty() {
            self.app.code_in(text, &bot)
        } else {
            None
        };
        if let Some(code) = code {
            let matches_link = {
                let s = crate::invariants::lock(&self.state);
                s.link.as_ref().is_some_and(|l| l.until > self.now() && l.code == code)
            };
            if matches_link {
                self.pair(&incoming);
                return;
            }
            if !self.paired_from(&incoming.from, &incoming.place) {
                self.wrong_code(&incoming);
                return;
            }
        }

        if !self.paired_from(&incoming.from, &incoming.place) {
            return;
        }
        if let Some(refused) = (self.options.refusal)() {
            let _ = reply.say(&self.app.escape(&refused), false, None);
            return;
        }

        let team = (self.options.team)();
        let commands = self.ours(&team);
        if incoming.text.is_none() && incoming.command.is_none() {
            let _ = reply.say("Locust reads text here for now. Pictures and files go in through Locust on your computer.", true, None);
            return;
        }

        let command = incoming.command.clone().or_else(|| self.app.parse(text, &bot));
        if let Some(ref cmd) = command {
            if cmd.command == "start" || cmd.command == "help" {
                let _ = reply.say(&self.help_text(&team), false, None);
                return;
            }
            if cmd.command == "who" {
                let current_id = crate::invariants::lock(&self.state).saved.as_ref().and_then(|sv| sv.current.clone());
                let current = current_id.and_then(|id| team.iter().find(|m| m.teammate_id == id));
                let words = self.app.words();
                let lines: Vec<String> = team
                    .iter()
                    .enumerate()
                    .map(|(i, mate)| (words.who_line)(&commands[i].1, &mate.name, &mate.role))
                    .collect();
                let msg = if team.is_empty() {
                    "You have no teammates yet. Make one in Locust.".into()
                } else {
                    let mut out = format!("{}\n{}", self.app.bold("Your teammates"), lines.join("\n"));
                    if let Some(c) = current {
                        out.push_str(&format!("\n\nWriting to {}.", self.app.escape(&c.name)));
                    }
                    out
                };
                let _ = reply.say(&msg, false, None);
                return;
            }
            if cmd.command == "waiting" {
                let waiting = (self.options.waiting)();
                if waiting.is_empty() {
                    let _ = reply.say("Nothing is waiting on you.", false, None);
                    return;
                }
                let all_here = {
                    let s = crate::invariants::lock(&self.state);
                    s.saved.as_ref().is_some_and(|sv| waiting.iter().all(|(r, _)| sv.cards.iter().any(|c| c.approval_id == r.approval_id)))
                };
                if all_here {
                    let _ = reply.say("Everything waiting on you is already above. Answer it on its card.", false, None);
                    return;
                }
                if reply.pending() {
                    let _ = reply.say(&format!("{} waiting on you:", waiting.len()), false, None);
                }
                for (req, tid) in waiting.iter().take(5) {
                    let name = tid.as_deref().and_then(|id| team.iter().find(|m| m.teammate_id == id)).map(|m| m.name.as_str());
                    self.post_card(req, name, true);
                }
                if waiting.len() > 5 {
                    let _ = reply.say(&format!("{} more are waiting in Locust.", waiting.len() - 5), false, None);
                }
                return;
            }
        }

        // Too old to start anything, and to change where the next message goes.
        if self.now().saturating_sub(incoming.sent_at) > CHAT_STALE_MS {
            let came = if during_sleep {
                "This came while this computer was asleep"
            } else if incoming.sent_at < self.opened_at {
                "This came while Locust was closed"
            } else {
                "This arrived late"
            };
            let sent = sent_when(local_at(incoming.sent_at), local_at(self.now()));
            let _ = reply.say(&format!("{came} (sent {sent}), so nothing was started. Send it again to start it now."), true, None);
            return;
        }

        if let Some(ref cmd) = command {
            if cmd.command == "new" {
                let current_id = crate::invariants::lock(&self.state).saved.as_ref().and_then(|sv| sv.current.clone());
                let current = current_id.and_then(|id| team.iter().find(|m| m.teammate_id == id));
                let Some(current) = current else {
                    let _ = reply.say(
                        &format!("Pick who to write to first: {} lists your teammates.", self.app.escape(&(self.app.words().own)("who"))),
                        false,
                        None,
                    );
                    return;
                };
                let snapshot = {
                    let mut s = crate::invariants::lock(&self.state);
                    if let Some(sv) = s.saved.as_mut() {
                        if !sv.fresh.contains(&current.teammate_id) {
                            sv.fresh.push(current.teammate_id.clone());
                        }
                    }
                    s.saved.clone()
                };
                let _ = self.persist_snapshot(snapshot);
                if cmd.rest.is_empty() {
                    let _ = reply.say(&format!("Your next message starts a new conversation with {}.", self.app.escape(&current.name)), false, None);
                    return;
                }
                self.send_to(current, &cmd.rest, &incoming.id, incoming.answer_to.as_deref(), Some(&mut reply), None);
                return;
            }
        }

        let team_refs: Vec<ChatTeammateRef> = team
            .iter()
            .map(|m| ChatTeammateRef { teammate_id: m.teammate_id.clone(), name: m.name.clone() })
            .collect();
        let named = if command.is_none() {
            addressed_teammate(text, &team_refs)
        } else {
            None
        };
        let command_mate = command.as_ref().and_then(|cmd| {
            team.iter()
                .enumerate()
                .find(|(i, _)| commands[*i].1 == cmd.command)
                .map(|(_, m)| m)
        });
        if let Some(ref cmd) = command {
            if command_mate.is_none() {
                let words = self.app.words();
                let _ = reply.say(
                    &format!(
                        "There is no {}. {} lists your teammates.",
                        self.app.escape(&(words.address)(&cmd.command, &cmd.command)),
                        self.app.escape(&(words.own)("who"))
                    ),
                    true,
                    None,
                );
                return;
            }
        }

        let mate = command_mate.or_else(|| named.as_ref().and_then(|n| team.iter().find(|m| m.teammate_id == n.teammate_id)));
        let rest = command.as_ref().map(|c| c.rest.as_str()).or_else(|| named.as_ref().map(|n| n.rest.as_str()));
        if let (Some(mate), Some(rest)) = (mate, rest) {
            if rest.is_empty() {
                let snapshot = {
                    let mut s = crate::invariants::lock(&self.state);
                    if let Some(sv) = s.saved.as_mut() {
                        sv.current = Some(mate.teammate_id.clone());
                    }
                    s.saved.clone()
                };
                let _ = self.persist_snapshot(snapshot);
                let _ = reply.say(&format!("Writing to {}. Send your message.", self.app.escape(&mate.name)), false, None);
                return;
            }
            self.send_to(mate, rest, &incoming.id, incoming.answer_to.as_deref(), Some(&mut reply), None);
            return;
        }

        if let Some(ref replied_to) = incoming.reply_to {
            let (card_match, answered_match) = {
                let s = crate::invariants::lock(&self.state);
                let sv = s.saved.as_ref();
                let card = sv.and_then(|v| v.cards.iter().find(|c| c.message_id == *replied_to).cloned());
                let ans = sv.and_then(|v| v.answers.iter().rev().find(|a| a.message_id == *replied_to).cloned());
                (card, ans)
            };
            if let Some(card) = card_match {
                if let Some(ref q) = card.question {
                    if q.words {
                        {
                            let mut s = crate::invariants::lock(&self.state);
                            s.answering_here.insert(card.approval_id.clone());
                        }
                        let answered = (self.options.decide)(Answer::Answers {
                            approval_id: card.approval_id.clone(),
                            answers: vec![(q.id.clone(), vec![text.to_owned()])],
                        });
                        {
                            let mut s = crate::invariants::lock(&self.state);
                            s.answering_here.remove(&card.approval_id);
                        }
                        if answered {
                            self.settle(&card.approval_id, "Answered.");
                        } else {
                            self.settle(&card.approval_id, "This was already answered, or its turn ended.");
                        }
                        return;
                    }
                }
            }
            if let Some(ans) = answered_match {
                if let Some(mate) = ans.teammate_id.as_deref().and_then(|id| team.iter().find(|m| m.teammate_id == id)) {
                    self.send_to(mate, text, &incoming.id, incoming.answer_to.as_deref(), Some(&mut reply), Some(&ans.mission_id));
                    return;
                }
            }
        }

        let current_id = crate::invariants::lock(&self.state).saved.as_ref().and_then(|sv| sv.current.clone());
        let current = current_id
            .and_then(|id| team.iter().find(|m| m.teammate_id == id))
            .or_else(|| if team.len() == 1 { team.first() } else { None });
        if let Some(current) = current {
            self.send_to(current, text, &incoming.id, incoming.answer_to.as_deref(), Some(&mut reply), None);
            return;
        }

        if team.is_empty() {
            let _ = reply.say("You have no teammates yet. Make one in Locust, then write here.", false, None);
            return;
        }

        let choices: Vec<&ChatTeammate> = team.iter().take(8).collect();
        // Each question's buttons name the message it asks about: another one can come before they are pressed.
        let held_id = incoming.id.clone();
        let buttons: ChatButtons = choices
            .iter()
            .enumerate()
            .map(|(i, m)| vec![ChatButton { label: m.name.chars().take(60).collect(), data: format!("t:{i}:{held_id}"), style: None }])
            .collect();
        {
            let mut s = crate::invariants::lock(&self.state);
            s.held.push(HeldMessage {
                text: text.to_owned(),
                origin_id: incoming.id,
                origin_answer_to: incoming.answer_to,
                at: self.now(),
                choices: choices.iter().map(|m| m.teammate_id.clone()).collect(),
            });
            if s.held.len() > MAX_HELD {
                s.held.remove(0);
            }
        }
        let _ = reply.say("Who is this for?", true, Some(&buttons));
    }

    #[cfg(test)]
    pub fn handle_press(self: &Arc<Self>, press: ChatPress) {
        let _guard = crate::invariants::gate(&self.turn_lock);
        self.take_press(press);
    }

    /// The caller holds the turn gate.
    fn take_press(self: &Arc<Self>, press: ChatPress) {
        if crate::invariants::lock(&self.state).disposed || !self.paired_from(&press.from, &press.place) {
            (press.answer)(None);
            return;
        }
        if let Some(refused) = (self.options.refusal)() {
            let cut: String = refused.chars().take(190).collect();
            (press.answer)(Some(&cut));
            return;
        }

        if let Some(rest) = press.data.strip_prefix("t:") {
            let (idx_str, held_id) = rest.split_once(':').unwrap_or((rest, ""));
            if idx_str.len() == 1 && idx_str.bytes().all(|b| b.is_ascii_digit()) {
                let idx: usize = idx_str.parse().unwrap_or(99);
                let team = (self.options.team)();
                let waited = {
                    let mut s = crate::invariants::lock(&self.state);
                    let at = s.held.iter().position(|w| w.origin_id == held_id);
                    at.map(|at| s.held.remove(at))
                };
                let mate = waited
                    .as_ref()
                    .and_then(|w| w.choices.get(idx))
                    .and_then(|tid| team.iter().find(|m| &m.teammate_id == tid));
                let Some(waited) = waited else {
                    (press.answer)(Some("That message waited too long. Send it again."));
                    self.edit_raw(&press.message, &format!("Who is this for? {}", self.app.italic("It waited too long: send it again.")));
                    return;
                };
                let Some(mate) = mate else {
                    (press.answer)(Some("That message waited too long. Send it again."));
                    self.edit_raw(&press.message, &format!("Who is this for? {}", self.app.italic("It waited too long: send it again.")));
                    return;
                };
                if self.now().saturating_sub(waited.at) > HELD_MS {
                    (press.answer)(Some("That message waited too long. Send it again."));
                    self.edit_raw(&press.message, &format!("Who is this for? {}", self.app.italic("It waited too long: send it again.")));
                    return;
                }
                (press.answer)(Some(&format!("To {}", mate.name)));
                self.edit_raw(&press.message, &format!("To {}.", self.app.bold(&mate.name)));
                self.send_to(mate, &waited.text, &waited.origin_id, waited.origin_answer_to.as_deref(), None, None);
                return;
            }
        }

        let Some((kind, key, opt_idx)) = parse_card_press(&press.data) else {
            (press.answer)(Some("This card was already answered, or its turn ended."));
            return;
        };
        let card = {
            let s = crate::invariants::lock(&self.state);
            s.saved.as_ref().and_then(|sv| sv.cards.iter().find(|c| c.key == key).cloned())
        };
        let Some(card) = card else {
            (press.answer)(Some("This card was already answered, or its turn ended."));
            return;
        };

        let answer = match kind {
            'o' => {
                let Some(idx) = opt_idx else { (press.answer)(None); return };
                let Some(q) = card.question.as_ref() else { (press.answer)(None); return };
                let Some(opt) = q.options.get(idx) else { (press.answer)(None); return };
                Answer::Answers {
                    approval_id: card.approval_id.clone(),
                    answers: vec![(q.id.clone(), vec![opt.clone()])],
                }
            }
            'y' => Answer::Decision { approval_id: card.approval_id.clone(), decision: Decision::ApproveOnce, reason: None },
            'n' => Answer::Decision { approval_id: card.approval_id.clone(), decision: Decision::Deny, reason: None },
            _ => { (press.answer)(None); return }
        };

        {
            let mut s = crate::invariants::lock(&self.state);
            s.answering_here.insert(card.approval_id.clone());
        }
        let answered = (self.options.decide)(answer);
        {
            let mut s = crate::invariants::lock(&self.state);
            s.answering_here.remove(&card.approval_id);
        }

        let said = if !answered {
            "This was already answered, or its turn ended.".to_owned()
        } else {
            match kind {
                'y' => "Allowed once.".to_owned(),
                'n' => "Denied.".to_owned(),
                _ => {
                    let label = card.question.as_ref().and_then(|q| opt_idx.and_then(|i| q.options.get(i))).map(String::as_str).unwrap_or("");
                    format!("Answered: {label}")
                }
            }
        };
        let short: String = said.chars().take(190).collect();
        (press.answer)(Some(&short));
        self.settle(&card.approval_id, &said);
    }
}

fn parse_card_press(data: &str) -> Option<(char, String, Option<usize>)> {
    let mut parts = data.split(':');
    let kind_str = parts.next()?;
    let key = parts.next()?;
    let opt = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let kind = match kind_str {
        "y" | "n" | "o" => kind_str.chars().next()?,
        _ => return None,
    };
    if key.len() != 8 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return None;
    }
    let opt_idx = match opt {
        None => None,
        Some(s) if s.len() == 1 && s.bytes().all(|b| b.is_ascii_digit()) => Some(s.parse().ok()?),
        Some(_) => return None,
    };
    Some((kind, key.to_owned(), opt_idx))
}

#[cfg(test)]
mod typing_loop_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct PlainSecretBox;
    impl SecretBox for PlainSecretBox {
        fn available(&self) -> bool { true }
        fn seal(&self, text: &str) -> Result<String, String> { Ok(format!("s:{text}")) }
        fn open(&self, sealed: &str) -> Result<String, String> {
            sealed.strip_prefix("s:").map(str::to_owned).ok_or_else(|| "bad".into())
        }
    }

    struct PanickingTypingTransport {
        typing_calls: Arc<AtomicUsize>,
    }

    impl ChatTransport for PanickingTypingTransport {
        fn stop(&self) {}
        fn send(&self, _place: &str, _text: &str, _extra: &ChatSendExtra) -> Option<String> {
            Some("msg_1".into())
        }
        fn edit(&self, _place: &str, _message: &str, _text: &str) {}
        fn has_typing(&self) -> bool { true }
        fn typing_ms(&self) -> Option<u64> { Some(20) }
        fn typing(&self, _place: &str) {
            if self.typing_calls.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("boom in typing tick");
            }
        }
    }

    struct TypingTestApp {
        words: ChatWords,
        transport: Arc<PanickingTypingTransport>,
    }

    impl ChatApp for TypingTestApp {
        fn id(&self) -> ChatAppId { ChatAppId::Discord }
        fn file(&self) -> &'static str { "typing-test.json" }
        fn escape(&self, text: &str) -> String { text.to_owned() }
        fn bold(&self, text: &str) -> String { format!("**{text}**") }
        fn italic(&self, text: &str) -> String { format!("*{text}*") }
        fn answer_parts(&self, name: &str, markdown: &str) -> Vec<String> { vec![format!("{name}: {markdown}")] }
        fn whole(&self, text: &str, _room: usize) -> String { text.to_owned() }
        fn card_max(&self) -> usize { 2_000 }
        fn parse(&self, text: &str, _bot: &ChatBot) -> Option<ParsedCommand> {
            let rest = text.trim().strip_prefix('/')?;
            let mut parts = rest.splitn(2, char::is_whitespace);
            Some(ParsedCommand {
                command: parts.next()?.to_lowercase(),
                rest: parts.next().unwrap_or("").trim().to_owned(),
            })
        }
        fn code_in(&self, text: &str, _bot: &ChatBot) -> Option<String> {
            (text.trim() == "12345678").then(|| "12345678".to_owned())
        }
        fn fresh_code(&self) -> Result<String, String> { Ok("12345678".into()) }
        fn pairing(&self, _bot: &ChatBot, code: &str, until: &str) -> (Option<ChatAppLink>, Option<ChatAppCode>) {
            (None, Some(ChatAppCode { code: code.to_owned(), until: until.to_owned() }))
        }
        fn shown(&self, bot: &ChatBot) -> ChatAppBot {
            ChatAppBot { username: bot.username.clone(), name: bot.name.clone(), invite: None, team: None, open: None }
        }
        fn shape(&self, given: &TokenInput) -> Result<String, String> {
            match given {
                TokenInput::Single(s) => Ok(s.clone()),
                _ => Err("bad".into()),
            }
        }
        fn verify(&self, _secret: &str) -> Result<ChatBot, String> {
            Ok(ChatBot { id: "bot_1".into(), username: "bot".into(), name: "Bot".into(), extra: BTreeMap::new() })
        }
        fn keeps(&self, _secret: &str) -> bool { true }
        fn connect(&self, _secret: &str, _bot: &ChatBot, events: Arc<dyn ChatEvents>) -> Arc<dyn ChatTransport> {
            events.connected();
            self.transport.clone()
        }
        fn words(&self) -> &ChatWords { &self.words }
    }

    // chat-link.ts: once a minute a connected link asks whether chat is still allowed, and lets go when it is not.
    #[test]
    fn a_connected_link_lets_go_at_its_next_tick_once_chat_is_refused() {
        TICKER.set(Duration::from_millis(20));
        let refused = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let dir = std::env::temp_dir().join(format!("locust-chat-ticker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let typing_calls = Arc::new(AtomicUsize::new(0));
        let transport = Arc::new(PanickingTypingTransport { typing_calls: typing_calls.clone() });
        let app = Arc::new(TypingTestApp {
            words: ChatWords {
                address: |cmd, _| format!("/{cmd}"),
                own: |cmd| format!("/{cmd}"),
                who_line: |cmd, name, role| format!("/{cmd} {name}, {role}"),
                carry_on: "Reply to carry on.",
                reply_to_card_or_own: "Reply.",
                reply_to_card_only: "Reply.",
                wrong_code: "Wrong code.",
                help_more: None,
                no_token: "No token.",
                unreadable: "Unreadable.",
            },
            transport,
        });
        let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        let link = create_chat_link(
            app,
            ChatLinkOptions {
                directory: dir.clone(),
                secrets: Arc::new(PlainSecretBox),
                refusal: { let refused = refused.clone(); Arc::new(move || refused.load(Ordering::SeqCst).then(|| "Turned off here.".to_owned())) },
                computer: Arc::new(|| "DESK-PC".into()),
                team: Arc::new(|| vec![ChatTeammate { teammate_id: "t_ada".into(), name: "Ada".into(), role: "Research".into() }]),
                start: Arc::new(|_, _, _| ChatStart::Ok { mission_id: "mission_1".into() }),
                read: Arc::new(|_| None),
                live: Arc::new(|id| id == "mission_1"),
                carried: Arc::new(|_| false),
                waiting: Arc::new(|| vec![]),
                decide: Arc::new(|_| false),
                changed: None,
                note: None,
                now: Some(Arc::new(move || now_ms)),
                typing_ms: Some(20),
            },
        );
        link.set_token(TokenInput::Single("tok".into()));
        let connected = || crate::invariants::lock(&link.state).transport.is_some();
        std::thread::sleep(Duration::from_millis(100));
        assert!(connected(), "an allowed link stays connected over its ticks");
        refused.store(true, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while connected() {
            assert!(std::time::Instant::now() < deadline, "the link never looked again");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(crate::invariants::lock(&link.state).message.as_deref(), Some("Turned off here."));
        link.dispose();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn typing_loop_keeps_sending_typing_after_a_panicking_tick_and_stops_on_dispose() {
        let dir = std::env::temp_dir().join(format!("locust-chat-typing-panic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let typing_calls = Arc::new(AtomicUsize::new(0));
        let transport = Arc::new(PanickingTypingTransport { typing_calls: typing_calls.clone() });
        let app = Arc::new(TypingTestApp {
            words: ChatWords {
                address: |cmd, _| format!("/{cmd}"),
                own: |cmd| format!("/{cmd}"),
                who_line: |cmd, name, role| format!("/{cmd} {name}, {role}"),
                carry_on: "Reply to carry on.",
                reply_to_card_or_own: "Reply.",
                reply_to_card_only: "Reply.",
                wrong_code: "Wrong code.",
                help_more: None,
                no_token: "No token.",
                unreadable: "Unreadable.",
            },
            transport,
        });
        let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
        let link = create_chat_link(
            app,
            ChatLinkOptions {
                directory: dir.clone(),
                secrets: Arc::new(PlainSecretBox),
                refusal: Arc::new(|| None),
                computer: Arc::new(|| "DESK-PC".into()),
                team: Arc::new(|| vec![ChatTeammate { teammate_id: "t_ada".into(), name: "Ada".into(), role: "Research".into() }]),
                start: Arc::new(|_, _, _| ChatStart::Ok { mission_id: "mission_1".into() }),
                read: Arc::new(|_| None),
                live: Arc::new(|id| id == "mission_1"),
                carried: Arc::new(|_| false),
                waiting: Arc::new(|| vec![]),
                decide: Arc::new(|_| false),
                changed: None,
                note: None,
                now: Some(Arc::new(move || now_ms)),
                typing_ms: Some(20),
            },
        );
        let settings = link.set_token(TokenInput::Single("tok".into()));
        let code = settings.code.unwrap().code;
        link.handle_message(ChatIncoming {
            from: "u_1".into(),
            bot: false,
            place: "dm_1".into(),
            direct: true,
            id: "1".into(),
            text: Some(code),
            sent_at: now_ms,
            reply_to: None,
            answer_to: Some("1".into()),
            name: Some("Sam".into()),
            username: Some("sam".into()),
            command: None,
            respond: None,
        });
        link.handle_message(ChatIncoming {
            from: "u_1".into(),
            bot: false,
            place: "dm_1".into(),
            direct: true,
            id: "2".into(),
            text: Some("/ada hello".into()),
            sent_at: now_ms,
            reply_to: None,
            answer_to: Some("2".into()),
            name: Some("Sam".into()),
            username: Some("sam".into()),
            command: None,
            respond: None,
        });

        let deadline = std::time::Instant::now() + Duration::from_millis(800);
        while typing_calls.load(Ordering::SeqCst) < 3 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            typing_calls.load(Ordering::SeqCst) >= 3,
            "typing loop should survive first panicking tick (got {} calls)",
            typing_calls.load(Ordering::SeqCst)
        );
        link.dispose();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chat_link_ticker_and_typing_waits_do_not_poll_and_stop_immediately() {
        use std::sync::mpsc;

        // 1. 60 s refusal/refresh ticker wait (line 1345): enters, stays asleep across 350 ms, wakes at once on stop().
        let ticker = StopSignal::new();
        let (done_tx, done_rx) = mpsc::channel();
        let ticker_bg = ticker.clone();
        let h = std::thread::spawn(move || {
            let cont = ticker_bg.wait(Duration::from_secs(60));
            let _ = done_tx.send(cont);
        });
        assert!(done_rx.recv_timeout(Duration::from_millis(350)).is_err(), "ticker wait must not expire early");
        let wakes = ticker.wakes.load(Ordering::Relaxed);
        assert!(wakes >= 1, "ticker wait must have begun before checking wake-ups");
        assert!(wakes <= 2, "chat_link ticker wait woke {wakes} times in 350 ms instead of sleeping");
        ticker.stop();
        assert_eq!(
            done_rx.recv_timeout(Duration::from_secs(2)),
            Ok(false),
            "stop() must end a 60 s chat_link ticker wait immediately"
        );
        h.join().unwrap();

        // 2. 4.5 s typing beat wait (line 1663, chat-link.ts:511): stays asleep across 350 ms, wakes at once on stop().
        let typing = StopSignal::new();
        let (done_tx2, done_rx2) = mpsc::channel();
        let typing_bg = typing.clone();
        let h2 = std::thread::spawn(move || {
            let cont = typing_bg.wait(Duration::from_millis(4_500));
            let _ = done_tx2.send(cont);
        });
        assert!(done_rx2.recv_timeout(Duration::from_millis(350)).is_err(), "typing wait must not expire early");
        let wakes2 = typing.wakes.load(Ordering::Relaxed);
        assert!(wakes2 >= 1, "typing wait must have begun before checking wake-ups");
        assert!(wakes2 <= 2, "chat_link typing wait woke {wakes2} times in 350 ms instead of sleeping");
        typing.stop();
        assert_eq!(
            done_rx2.recv_timeout(Duration::from_secs(1)),
            Ok(false),
            "stop() must end a 4.5 s chat_link typing wait immediately"
        );
        h2.join().unwrap();
    }
}

#[cfg(test)]
mod sent_when_tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn a_message_from_another_day_says_which_day() {
        let at = |month, day, hour| Local.with_ymd_and_hms(2026, month, day, hour, 12, 0).unwrap();
        let now = at(12, 30, 9);
        assert_eq!(sent_when(at(12, 30, 8), now), "8:12 AM");
        assert_eq!(sent_when(at(12, 29, 21), now), "yesterday at 9:12 PM", "twelve hours ago, and not today");
        assert_eq!(sent_when(at(12, 24, 21), now), "Thu 9:12 PM");
        assert_eq!(sent_when(at(12, 23, 21), now), "Dec 23, 9:12 PM", "a week ago is not this Wednesday");
        assert_eq!(sent_when(at(12, 31, 8), now), "8:12 AM", "a clock that is ahead");
    }
}
