//! The person's cloud computer in the window, off unless `LOCUST_NATIVE_CLOUD=1` (round 42 B). Electron's three
//! places for it at 3f8b2e0b2: Settings > Cloud computers (`CloudComputers.tsx`, mounted at Screens.tsx:2589-2618),
//! the setup window (`CloudSetupDialog.tsx`, App.tsx:9222-9275 and 11753-11773 on main) and the change card under a
//! turn that ran there (`CloudTurn.tsx`, drawn by messages.rs `cloud_turn`).
//!
//! One owner, the engine’s `locust_core::cloud_service::CloudService`, answers all three. This window connects to it after its
//! first frame, and only with the switch on: off, nothing here starts a thread, reads a file, runs a process or draws
//! anything new. The window never waits on it: a request gives back an [`Answer`] that the window's poll reads, and
//! the same worker wakes the window when it has one. Quitting drops the window’s proxy (`close`); the engine owns service shutdown.
//!
//! The owner is reached through [`Port`], so tests put a stand-in in its place: core's `Ticket` cannot be made
//! outside core.
use crate::look::controls::{self, Look, Tone};
use crate::look::type_;
use crate::settings_pages::SettingsPageId;
use crate::{Palette, State};
use locust_core::cloud_service::{
    CloudServicePaths, Progress, Reply, Request, SetupConsent, Ticket,
};
use locust_core::cloud_turns::{
    CloudAgent, CloudAgentState, CloudComputerError, CloudComputerListing, CloudComputerReading, CloudComputerState,
    CloudSetupStep, CloudSignInStep, cloud_state_of, hours_words,
};
use rune::{El, Waker, col, el, row, text};
use std::path::PathBuf;
use std::sync::Arc;

/// The switch: the cloud computer is on in this window only when this is `1` (core's `CloudService::new` reads it
/// too).
pub(crate) const SWITCH: &str = "LOCUST_NATIVE_CLOUD";

/// What a request gives back: read without waiting, woken by the worker, and cancelled by Stop.
pub(crate) trait Answer: Send + Sync {
    /// The answer, once there is one; never waits.
    fn poll(&self) -> Option<Result<Reply, CloudComputerError>>;
    /// The step a long request is on (setup, sign-in).
    fn progress(&self) -> Option<Progress>;
    /// Wake when the request progresses or answers. No watcher is needed.
    fn on_answer(&self, waker: Waker);
    /// Stop it (the sign-in's Stop).
    fn cancel(&self);
}

impl Answer for Ticket {
    fn poll(&self) -> Option<Result<Reply, CloudComputerError>> {
        Ticket::poll(self)
    }
    fn progress(&self) -> Option<Progress> {
        Ticket::progress(self)
    }
    fn on_answer(&self, waker: Waker) {
        Ticket::on_answer(self, waker);
    }
    fn cancel(&self) {
        Ticket::cancel(self)
    }
}

/// The cloud computer's owner as the window sees it: a request is admitted or refused at once, never waited on.
pub(crate) trait Port: Send + Sync {
    fn ask(&self, request: Request) -> Result<Arc<dyn Answer>, String>;
    /// Quit: stop taking requests and cancel what waits on the person. Never waits.
    fn close(&self);
    /// A cloud send requires an engine-owned admission endpoint, not simply a
    /// cloud service capable of opening SSH. The default refuses it.
    fn dispatch_attached(&self) -> bool { false }
}

struct EnginePort;

impl Port for EnginePort {
    fn ask(&self, request: Request) -> Result<Arc<dyn Answer>, String> {
        locust_core::engine_api::api().cloud_request(request)
            .map(|ticket| Arc::new(ticket) as Arc<dyn Answer>)
    }
    // The engine owns the service and its shutdown. Closing this window
    // cannot close another window's cloud operations.
    fn close(&self) {}
}

/// Opens a sign-in page in the person's browser (shell.openExternal in Electron's main).
pub(crate) type Opener = Arc<dyn Fn(&str) -> Result<(), ()> + Send + Sync>;
/// Builds the owner from this copy's own data folder; tests put a stand-in here.
pub(crate) type Make = Arc<dyn Fn(CloudServicePaths, Opener) -> Arc<dyn Port> + Send + Sync>;

/// What Settings' list is (CloudComputers.tsx `Listing`, :45-48), and Not asked until the section opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Listing {
    #[default]
    NotAsked,
    Loading,
    Listed(CloudComputerListing),
    Refused { message: String, permission: bool },
}

/// Stop now or Delete, under way on one computer (:76 `busy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    Stop,
    Remove,
    Terminal,
    Allow,
    SignOut(CloudAgent),
}

/// Which of the setup window's requests an answer is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// `checkCloudComputer` (App.tsx:9228-9248 on main), with the agent it was asked for.
    Check(Option<CloudAgent>),
    /// `setUpCloudComputer` (:9249-9266).
    SetUp,
    /// `signInCloudAgent` (:9268-9281).
    SignIn,
    Allow,
}

/// The setup window as it stands (CloudSetupDialog.tsx `CloudSetupState`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Setup {
    pub(crate) phase: crate::cloud_setup::Phase,
    pub(crate) repo: Option<String>,
    pub(crate) agent: Option<CloudAgent>,
    pub(crate) computer: Option<String>,
    pub(crate) message: String,
    /// The folder its check read: what Set up makes a computer for.
    folder: Option<PathBuf>,
}

struct Signing {
    name: String,
    agent: CloudAgent,
    step: CloudSignInStep,
    answer: Arc<dyn Answer>,
}

struct Wait {
    /// The window's setup generation when it was asked: an answer for another is dropped.
    generation: u64,
    kind: Kind,
    answer: Arc<dyn Answer>,
}

#[derive(Default)]
pub(crate) struct CloudWindow {
    /// The switch as read at setup.
    pub(crate) switch: bool,
    built: bool,
    closed: bool,
    port: Option<Arc<dyn Port>>,
    pub(crate) waker: Option<Waker>,
    /// What builds the owner: the real one, or a test's stand-in.
    make: Option<Make>,
    startup: Option<Arc<dyn Answer>>,
    #[cfg(test)]
    pub(crate) test_admission: Option<Arc<dyn Fn(locust_core::native::Send, locust_core::native::Origin)
        -> Result<crate::Started, locust_core::cloud_turn_dispatch::CloudDispatchError> + Send + Sync>>,

    pub(crate) listing: Listing,
    listing_wait: Option<Arc<dyn Answer>>,
    pub(crate) busy: Option<(Act, String)>,
    act_wait: Option<Arc<dyn Answer>>,
    signing: Option<Signing>,
    pub(crate) confirming: Option<String>,
    pub(crate) said: Option<String>,
    pub(crate) setup: Option<Setup>,
    generation: u64,
    setup_waits: Vec<Wait>,
    /// App.tsx:4322–4365: the chat kind is held per conversation and per new-chat box.
    /// An entry of None is an explicit local/other kind, not a conversation we have yet to read.
    choices: std::collections::HashMap<String, Option<ChatChoice>>,
    cloud_missions: std::collections::HashSet<String>,
    restore_checked: std::collections::HashMap<String, String>,
    restore_failed: std::collections::HashMap<String, String>,
    restore_wait: Option<(String, String, Arc<dyn Answer>)>,
    check_owner: Option<String>,
    check_teammate: Option<String>,
    last_choice_box: Option<String>,
    check_path: Option<PathBuf>,
    /// The pull request's message on each change card, lent to its box.
    pending_sends: Vec<send::Pending>,
    uncertain_sends: Vec<send::UncertainSend>,
    pub(crate) pull_request_messages: std::collections::HashMap<String, rune::TextEdit>,
}

/// Set once the window has drawn a frame (main.rs `on_frame_drawn`): the owner is built after it, never before.
pub(crate) static FRAME_DRAWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn frame_drawn() {
    FRAME_DRAWN.store(true, std::sync::atomic::Ordering::Release);
}

/// Whether the switch is on: `LOCUST_NATIVE_CLOUD=1` and nothing else.
pub(crate) fn switch_from(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|value| value == "1")
}

/// The window's setup: the switch read from this process's environment, and the waker kept. Nothing is built here,
/// before the first frame.
pub(crate) fn setup(s: &mut State, waker: Waker) {
    setup_with(s, waker, std::env::var_os(SWITCH).as_deref());
}

pub(crate) fn setup_with(s: &mut State, waker: Waker, switch: Option<&std::ffi::OsStr>) {
    s.cloud_computer.switch = switch_from(switch);
    s.cloud_computer.waker = Some(waker);
}

/// The owner, once built.
pub(crate) fn port(s: &State) -> Option<&Arc<dyn Port>> {
    s.cloud_computer.port.as_ref()
}

fn real_make() -> Make {
    Arc::new(|_paths, _open| Arc::new(EnginePort) as Arc<dyn Port>)
}

fn real_opener() -> Opener {
    Arc::new(|url: &str| crate::feedback_dialog::open_external(url).map_err(|_| ()))
}

fn ask(s: &mut State, request: Request) -> Result<Arc<dyn Answer>, String> {
    let port = s.cloud_computer.port.clone().ok_or_else(|| locust_core::cloud_service::OFF_REASON.to_owned())?;
    let answer = port.ask(request)?;
    if let Some(waker) = s.cloud_computer.waker.clone() {
        answer.on_answer(waker);
    }
    Ok(answer)
}

/// The window's poll: builds the owner after the first frame (switch on only), asks for Settings' list when its
/// section is open, and takes in every answer that came. True when something to draw changed.
pub(crate) fn poll(s: &mut State, frame_drawn: bool) -> bool {
    if !s.cloud_computer.switch || s.cloud_computer.closed {
        return false;
    }
    let mut changed = false;
    if !s.cloud_computer.built && frame_drawn {
        let Some(store) = s.data.as_ref() else { return false };
        let paths = CloudServicePaths {
            receipt_file: store.root().join("cloud-computers.json"),
            electron_turns: store.electron().join("cloud-turns.json"),
            native_turns: store.root().join("cloud-turns.json"),
        };
        let make = s.cloud_computer.make.clone().unwrap_or_else(real_make);
        s.cloud_computer.built = true;
        s.cloud_computer.port = Some(make(paths, real_opener()));
        // Startup reconciliation belongs to the engine. The stand-in's
        // startup call remains observable without touching the real owner.
        if s.cloud_computer.make.is_some() {
            s.cloud_computer.startup = ask(s, Request::Startup).ok();
        }
        changed = true;
    }
    if s.cloud_computer.port.is_none() {
        return changed;
    }
    if s.cloud_computer.startup.as_ref().is_some_and(|a| a.poll().is_some()) {
        s.cloud_computer.startup = None;
    }
    changed |= poll_listing(s);
    changed |= poll_act(s);
    changed |= poll_signing(s);
    changed |= poll_setup(s);
    changed |= poll_chat_choice(s);
    changed |= send::poll(s);
    // A change card's answer landed off the window's thread: draw it.
    changed |= crate::messages::cloud_answers_waiting();
    changed
}

/// The Cloud computers section is on screen.
fn section_open(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings)
        && crate::settings_panel::shown_page(s) == Some(SettingsPageId::Cloud)
}

pub(crate) fn policy_refusal() -> Option<String> {
    locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "cloud")
}

fn terminal_refusal() -> Option<String> {
    locust_core::org_policy::cloud_terminal_refusal(Some(&locust_core::org_policy::current()))
}

/// CloudComputers.tsx:83-89 `load`, run when the section opens (`useEffect(load, ...)`), never before; a section
/// that closed asks again when it opens again (GitHub is asked each time the page opens, :18-19).
fn poll_listing(s: &mut State) -> bool {
    if !section_open(s) {
        let was = s.cloud_computer.listing != Listing::NotAsked;
        s.cloud_computer.listing = Listing::NotAsked;
        s.cloud_computer.listing_wait = None;
        s.cloud_computer.confirming = None;
        return was;
    }
    if s.cloud_computer.listing == Listing::NotAsked {
        s.cloud_computer.listing = Listing::Loading;
        load(s);
        return true;
    }
    let Some(wait) = s.cloud_computer.listing_wait.clone() else { return false };
    let Some(answer) = wait.poll() else { return false };
    s.cloud_computer.listing_wait = None;
    s.cloud_computer.listing = match answer {
        Ok(Reply::Computers(listing)) => Listing::Listed(listing),
        Ok(_) => Listing::Refused { message: GITHUB_UNREACHED.into(), permission: false },
        Err(CloudComputerError::Permission(message)) => Listing::Refused { message, permission: true },
        Err(error) => Listing::Refused { message: error.words(), permission: false },
    };
    true
}

/// :87.
const GITHUB_UNREACHED: &str = "GitHub could not be reached. Try again in a moment.";

fn load(s: &mut State) {
    if let Some(message) = policy_refusal() {
        s.cloud_computer.listing = Listing::Refused { message, permission: false };
        return;
    }
    // :83-89: what is listed stays until the answer comes (only the first ask and Check again say "Asking GitHub…").
    match ask(s, Request::Computers) {
        Ok(answer) => s.cloud_computer.listing_wait = Some(answer),
        Err(message) => s.cloud_computer.listing = Listing::Refused { message, permission: false },
    }
}

/// :91-108 `act`: one request for one press; its answer said when it is a refusal, and the list asked again.
fn act(s: &mut State, name: &str, what: Act) {
    if s.cloud_computer.busy.is_some() {
        return;
    }
    // :195: Delete only from its own question.
    if what == Act::Remove && s.cloud_computer.confirming.as_deref() != Some(name) {
        return;
    }
    s.cloud_computer.said = None;
    // Sign-out must not replace a sign-in already underway.
    if matches!(what, Act::SignOut(_)) && s.cloud_computer.signing.is_some() {
        return;
    }
    let request = match what {
        Act::Allow | Act::Terminal => {
            // The terminal opens from the window's workspace (index.ts:6223,6296),
            // not a hidden teammate's run-folder resolver on the UI thread.
            let Some(folder) = s.home.folder_path.as_ref().filter(|p| !p.is_empty()).map(PathBuf::from)
                .or_else(locust_core::home_folder::path) else {
                s.cloud_computer.said = Some("That terminal could not be opened.".into());
                return;
            };
            if what == Act::Allow {
                if let Some(why) = policy_refusal() {
                    s.cloud_computer.said = Some(why);
                    return;
                }
                Request::Allow { folder }
            } else {
                if let Some(why) = terminal_refusal() {
                    s.cloud_computer.said = Some(why);
                    return;
                }
                Request::Terminal { name: name.to_owned(), folder }
            }
        }
        Act::SignOut(agent) => Request::SignOut { name: name.to_owned(), agent },
        Act::Stop => Request::Stop(name.to_owned()),
        Act::Remove => Request::Remove(name.to_owned()),
    };
    match ask(s, request) {
        Ok(answer) => {
            s.cloud_computer.busy = Some((what, name.to_owned()));
            s.cloud_computer.act_wait = Some(answer);
        }
        Err(message) => {
            s.cloud_computer.said = Some(message);
            s.cloud_computer.confirming = None;
        }
    }
}

fn poll_act(s: &mut State) -> bool {
    let Some(wait) = s.cloud_computer.act_wait.clone() else { return false };
    let Some(answer) = wait.poll() else { return false };
    s.cloud_computer.act_wait = None;
    let reload = s.cloud_computer.busy.as_ref().is_some_and(|(what, _)|
        !matches!(what, Act::Terminal | Act::Allow));
    match answer {
        Ok(Reply::Done) => {}
        Ok(_) => s.cloud_computer.said = Some(GITHUB_UNREACHED.into()),
        Err(error) => {
            s.cloud_computer.said = Some(error.words())
        }
    }
    // :104-107: busy and the question go, and the list is asked again.
    s.cloud_computer.busy = None;
    s.cloud_computer.confirming = None;
    if reload && section_open(s) {
        load(s);
    }
    true
}

/// CloudComputers.tsx:110–131. The sign-in belongs to this exact computer
/// and agent; the window never waits on an OAuth page or its terminal.
fn sign_in(s: &mut State, name: &str, agent: CloudAgent) {
    if s.cloud_computer.busy.is_some() || s.cloud_computer.signing.is_some() {
        return;
    }
    s.cloud_computer.said = None;
    if let Some(why) = policy_refusal() {
        s.cloud_computer.said = Some(why);
        return;
    }
    let version = version_of(s, agent.as_str());
    match ask(s, Request::SignIn { name: name.to_owned(), agent, version }) {
        Ok(answer) => s.cloud_computer.signing = Some(Signing {
            name: name.to_owned(), agent, step: CloudSignInStep::Installing, answer,
        }),
        Err(message) => s.cloud_computer.said = Some(message),
    }
}

fn poll_signing(s: &mut State) -> bool {
    let Some(signing) = s.cloud_computer.signing.as_mut() else { return false };
    if let Some(answer) = signing.answer.poll() {
        s.cloud_computer.signing = None;
        match answer {
            Ok(Reply::Done) => {}
            Ok(_) => s.cloud_computer.said = Some("Your cloud computer could not be reached. Try again in a moment.".into()),
            Err(error) => s.cloud_computer.said = Some(error.words()),
        }
        if section_open(s) { load(s); }
        return true;
    }
    if let Some(Progress::SignIn(step)) = signing.answer.progress() && step != signing.step {
        signing.step = step;
        return true;
    }
    false
}

/// Quit (on_quit): the owner stops taking requests and cancels what waits on the person. Nothing here waits.
pub(crate) fn close(s: &mut State) {
    let cw = &mut s.cloud_computer;
    cw.closed = true;
    if let Some(port) = cw.port.take() {
        port.close();
    }
    cw.setup_waits.clear();
    cw.listing_wait = None;
    cw.act_wait = None;
    cw.signing = None;
    cw.startup = None;
    cw.restore_wait = None;
}

// ---- The setup window -------------------------------------------------------------------------------------------

/// The effective folder the composer names, not the open project's fallback when a conversation is elsewhere.
pub(crate) fn folder(s: &State) -> Option<PathBuf> {
    if let Some(target) = crate::composer_target(s) {
        let (recorded, fresh) = crate::thread_view::conversation_folders(s, Some(target.teammate));
        let chosen = if target.conversation.is_some() { recorded } else { fresh };
        return match chosen {
            locust_core::native::RunFolder::Here(path) if !path.as_os_str().is_empty() => Some(path),
            _ => None,
        };
    }
    s.home.folder_path.as_deref().filter(|p| !p.trim().is_empty()).map(PathBuf::from)
}

/// Composer.tsx:510–524: OpenCode calls it Cloud, the two makers' agents say Cloud computer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ChatChoice { OpenCode, Computer }

pub(crate) const COMPUTER_CLOUD_DESC: &str = "Runs on your cloud computer, a GitHub Codespace; watch it here, bring the change home when it is done";
pub(crate) const COMPUTER_PLACEHOLDER: &str = "Describe a task for your cloud computer…";

pub(crate) fn agent_computer_desc(agent: CloudAgent) -> &'static str {
    match agent {
        CloudAgent::Claude => "Claude Code runs it on your cloud computer, a GitHub Codespace; watch it here, bring the change home when it is done",
        CloudAgent::Codex => "Codex runs it on your cloud computer, a GitHub Codespace; watch it here, bring the change home when it is done",
    }
}

/// App.tsx:11001–11024: the agent from the composer's actual route (not the teammate's original model).
/// Some(None) is OpenCode, Some(Some(agent)) is that maker on the person's computer.
pub(crate) fn offered_agent(s: &State) -> Option<Option<CloudAgent>> {
    if !s.cloud_computer.switch { return None; }
    let target = crate::composer_target(s)?;
    let runtime = target.pick(s).and_then(|pick| pick.runtime.as_deref())
        .or(target.teammate.runtime.as_deref()).unwrap_or_else(|| crate::default_composer_runtime(s));
    match runtime {
        "opencode" => Some(None),
        "claude" => Some(Some(CloudAgent::Claude)),
        "codex" => Some(Some(CloudAgent::Codex)),
        _ => None,
    }
}

pub(crate) fn composer_key(s: &State) -> Option<String> {
    crate::composer_wiring::conversation_draft_key(s)
}

/// A choice is valid only for the matching route. A conversation's own choice is independent of its neighbours.
pub(crate) fn selected_agent(s: &State) -> Option<Option<CloudAgent>> {
    let agent = offered_agent(s)?;
    let key = composer_key(s)?;
    let kind = if agent.is_none() { ChatChoice::OpenCode } else { ChatChoice::Computer };
    (s.cloud_computer.choices.get(&key) == Some(&Some(kind))).then_some(agent)
}

/// Do not run here merely because the selected cloud route changed, or its saved attribution has not answered.
pub(crate) fn choice_unknown(s: &State) -> bool {
    if !s.cloud_computer.switch { return false; }
    if let Some(key) = composer_key(s)
        && let Some(choice) = s.cloud_computer.choices.get(&key)
    {
        return choice.is_some() && selected_agent(s).is_none();
    }
    latest_mission(s).is_some_and(|(key, mission)|
        s.cloud_computer.restore_checked.get(&key) != Some(&mission))
}

pub(crate) const CHOICE_UNKNOWN: &str = "Locust has not confirmed where this conversation can continue. Choose Direct to work on this computer.";

fn clear_other_kinds(s: &mut State) {
    s.compare.composer_mode = crate::compare_view::CompareComposerMode::Direct;
    s.compare.picks.clear();
    s.compare.changes = false;
    s.compare.model_menu = None;
    crate::background_runs::choose(s, false);
    crate::claude_cloud_panel::choose(s, false);
    crate::cloud_tasks::choose(s, false);
}

/// Composer.tsx:2441–2471: a press on any other kind turns the cloud computer choice off.
pub(crate) fn unchoose(s: &mut State) {
    if !s.cloud_computer.switch { return; }
    if let Some(key) = composer_key(s) {
        s.cloud_computer.choices.insert(key.clone(), None);
        // A held preflight may not put its modal back after the person has picked Direct.
        if s.cloud_computer.check_owner.as_deref() == Some(key.as_str())
            && s.cloud_computer.setup.is_none()
        {
            s.cloud_computer.generation += 1;
            s.cloud_computer.check_owner = None;
        }
    }
}

/// The menu's own press, never a purchased Setup. Recheck the route and managed policy on press, too.
pub(crate) fn choose(s: &mut State, agent: Option<CloudAgent>) {
    if offered_agent(s) != Some(agent) { return; }
    s.compare.mode_menu = false;
    if let Some(why) = policy_refusal() {
        s.composer_note = Some(why);
        return;
    }
    let Some(key) = composer_key(s) else { return };
    clear_other_kinds(s);
    s.cloud_computer.choices.insert(key, Some(if agent.is_none() { ChatChoice::OpenCode } else { ChatChoice::Computer }));
    check_folder(s, agent);
}

/// An admitted first send renames its draft key; it does not copy a choice into the next new conversation.
pub(crate) fn promote_choice(s: &mut State, from: &str, to: &str) {
    if !s.cloud_computer.switch || from == to { return; }
    if let Some(choice) = s.cloud_computer.choices.remove(from) {
        s.cloud_computer.choices.insert(to.to_owned(), choice);
    }
}

fn latest_mission(s: &State) -> Option<(String, String)> {
    if !crate::pages::is(s, crate::pages::Page::Conversation) { return None; }
    let pane = s.ledger.as_ref()?;
    let key = pane.conversation.conversation_id.clone()?;
    let mission = pane.snapshot.turn_metas.last()?.mission_id.clone();
    if mission.is_empty() { return None; }
    Some((key, mission))
}

/// App.tsx:4324–4335: an opened conversation that last went there has its cloud choice restored once.
/// Of is a local worker read; there is no new timer or a new request on subsequent frames of the same ledger.
fn poll_chat_choice(s: &mut State) -> bool {
    let key = composer_key(s);
    let changed_box = key != s.cloud_computer.last_choice_box;
    s.cloud_computer.last_choice_box = key;
    let mut changed = false;
    if changed_box && selected_agent(s).is_some() && crate::compare_view::asked(s).is_none() {
        // Local kind controls are older window state; do not let a neighbour's Compare/Background
        // keep its mode when this conversation's own cloud choice is brought back.
        clear_other_kinds(s);
        changed = true;
    }
    let Some((key, mission)) = latest_mission(s) else {
        s.cloud_computer.restore_wait = None;
        return changed;
    };
    if s.cloud_computer.choices.contains_key(&key)
        || s.cloud_computer.restore_checked.get(&key) == Some(&mission)
        || s.cloud_computer.restore_failed.get(&key) == Some(&mission)
    {
        s.cloud_computer.restore_wait = None;
        return changed;
    }
    let cw = &mut s.cloud_computer;
    if cw.restore_wait.as_ref().is_some_and(|(k, m, _)| k != &key || m != &mission) {
        cw.restore_wait = None;
    }
    if let Some((_, _, held)) = cw.restore_wait.as_ref() {
        let Some(answer) = held.poll() else { return changed; };
        cw.restore_wait = None;
        match answer {
            Ok(Reply::Of(Some(_))) => {
                cw.cloud_missions.insert(mission.clone());
                cw.restore_checked.insert(key.clone(), mission);
                // Keep the cloud identity even if the current picker cannot
                // offer the route. Changing a model is not consent to run here.
                let opencode = offered_agent(s) == Some(None);
                clear_other_kinds(s);
                s.cloud_computer.choices.insert(key, Some(if opencode { ChatChoice::OpenCode } else { ChatChoice::Computer }));
            }
            Ok(Reply::Of(None)) => { cw.restore_checked.insert(key, mission); }
            _ => { cw.restore_failed.insert(key, mission); }
        }
        return true;
    } else {
        // No provider or cost operation: this is the stored attribution of a completed/known mission.
        match ask(s, Request::Of(mission.clone())) {
            Ok(answer) => s.cloud_computer.restore_wait = Some((key, mission, answer)),
            Err(_) => { s.cloud_computer.restore_failed.insert(key, mission); return true; }
        }
    }
    changed
}

/// The version of `runtime` found on this computer, for the same one on the cloud computer.
fn version_of(s: &State, runtime: &str) -> Option<String> {
    s.settings_panel.agents.as_ref()?.iter().find(|a| a.id == runtime)?.version.clone()
}

/// `checkCloudComputer` (App.tsx:9228-9248 on main): asks whether this folder's repository has a cloud computer;
/// the answer opens the window, or not. Asking creates nothing.
pub(crate) fn check_folder(s: &mut State, agent: Option<CloudAgent>) {
    if !s.cloud_computer.switch { return; }
    let Some(folder) = folder(s) else { return };
    let owner = composer_key(s);
    let teammate = crate::composer_target(s).map(|t| t.teammate.name.clone());
    check_at(s, agent, folder, owner, teammate);
}

fn check_at(s: &mut State, agent: Option<CloudAgent>, folder: PathBuf,
    owner: Option<String>, teammate: Option<String>) {
    if !s.cloud_computer.switch || policy_refusal().is_some() { return; }
    s.cloud_computer.generation += 1;
    s.cloud_computer.check_owner = owner;
    s.cloud_computer.check_teammate = teammate;
    s.cloud_computer.check_path = Some(folder.clone());
    let generation = s.cloud_computer.generation;
    if let Ok(answer) = ask(s, Request::ForFolder(folder)) {
        s.cloud_computer.setup_waits.push(Wait { generation, kind: Kind::Check(agent), answer });
    }
}

/// The person's press in the setup window (CloudSetupDialog.tsx `onSetUp`, `onSignIn`, `onStopSignIn`,
/// `onAllow`, `onCheckAgain`, `onClose`; App.tsx:11759-11783 on main).
pub(crate) fn press(s: &mut State, action: crate::cloud_setup::Action) {
    use crate::cloud_setup::{Action, Phase};
    let Some(setup) = s.cloud_computer.setup.clone() else { return };
    let generation = s.cloud_computer.generation;
    let waiting = s.cloud_computer.setup_waits.iter().any(|w| w.generation == generation && w.kind != Kind::Check(setup.agent));
    match action {
        // :11763-11766: Set up, for the repository the window names. The only place consent is given.
        Action::SetUp => {
            let offered = setup.phase == Phase::Ask
                || setup.phase == Phase::Failed && setup.repo.is_some() && !(setup.computer.is_some() && setup.agent.is_some());
            let (Some(repo), Some(folder)) = (setup.repo.clone(), setup.folder.clone()) else { return };
            if !offered || waiting || repo.is_empty() {
                return;
            }
            let version = version_of(s, setup.agent.map_or("opencode", CloudAgent::as_str));
            let request = Request::Setup { folder, reviewed_repo: repo.clone(), version, agent: setup.agent, consent: SetupConsent::Confirmed };
            match ask(s, request) {
                Ok(answer) => {
                    s.cloud_computer.setup_waits.push(Wait { generation, kind: Kind::SetUp, answer });
                    set_phase(s, Phase::Making);
                }
                Err(message) => fail(s, message, Some(repo), None),
            }
        }
        // :11767-11769: only with a computer and an agent to sign in.
        Action::SignIn => {
            let offered = setup.phase == Phase::SignIn || setup.phase == Phase::Failed;
            let (Some(name), Some(agent)) = (setup.computer.clone(), setup.agent) else { return };
            if !offered || waiting {
                return;
            }
            let version = version_of(s, agent.as_str());
            match ask(s, Request::SignIn { name: name.clone(), version, agent }) {
                Ok(answer) => {
                    s.cloud_computer.setup_waits.push(Wait { generation, kind: Kind::SignIn, answer });
                    set_phase(s, Phase::SigningIn { step: crate::cloud_setup::SignStep::Installing, woke: false });
                }
                Err(message) => fail(s, message, setup.repo.clone(), Some(name)),
            }
        }
        // :11770: Stop, as Electron's one sign-in controller.
        Action::StopSignIn => {
            for wait in s.cloud_computer.setup_waits.iter().filter(|w| w.generation == generation) {
                if matches!(wait.kind, Kind::SignIn | Kind::SetUp) {
                    wait.answer.cancel();
                }
            }
        }
        // :11771: GitHub's permission is asked in the person's own terminal,
        // not by a code read from an agent's output (main/index.ts:6292–6299).
        Action::Allow => {
            if waiting || setup.phase != Phase::Permission { return; }
            let Some(folder) = setup.folder.clone() else { return };
            match ask(s, Request::Allow { folder }) {
                Ok(answer) => s.cloud_computer.setup_waits.push(Wait { generation, kind: Kind::Allow, answer }),
                Err(message) => if let Some(d) = s.cloud_computer.setup.as_mut() { d.message = message; },
            }
        }
        // :11772.
        Action::CheckAgain => {
            let agent = setup.agent;
            if let Some(folder) = setup.folder {
                let owner = s.cloud_computer.check_owner.clone();
                let teammate = s.cloud_computer.check_teammate.clone();
                check_at(s, agent, folder, owner, teammate);
            }
        }
        // :11773-11780; a window still making a computer has no Close (cloud_setup.rs `modal`).
        Action::Close => close_setup(s),
    }
}

/// The window goes; its waits stay until the poll drops them by their generation, unread.
fn close_setup(s: &mut State) {
    // App.tsx:11667–11673: "Not now" takes Cloud off; a ready/signed-in computer remains chosen.
    if s.cloud_computer.setup.as_ref().is_some_and(|d| !matches!(d.phase,
        crate::cloud_setup::Phase::Ready | crate::cloud_setup::Phase::SignedIn { .. }))
    {
        if let Some(key) = s.cloud_computer.check_owner.clone() {
            s.cloud_computer.choices.insert(key, None);
        } else {
            unchoose(s);
        }
    }
    s.cloud_computer.setup = None;
    s.cloud_computer.check_owner = None;
    s.cloud_computer.check_teammate = None;
    s.cloud_computer.check_path = None;
    s.cloud_computer.generation += 1;
}

fn set_phase(s: &mut State, phase: crate::cloud_setup::Phase) {
    if let Some(setup) = s.cloud_computer.setup.as_mut() {
        setup.phase = phase;
    }
}

fn fail(s: &mut State, message: String, repo: Option<String>, computer: Option<String>) {
    let agent = s.cloud_computer.setup.as_ref().and_then(|d| d.agent);
    let folder = s.cloud_computer.setup.as_ref().and_then(|d| d.folder.clone());
    s.cloud_computer.setup = Some(Setup {
        phase: crate::cloud_setup::Phase::Failed,
        repo,
        agent,
        computer,
        message,
        folder,
    });
}

fn dialog(phase: crate::cloud_setup::Phase, repo: Option<String>, agent: Option<CloudAgent>, computer: Option<String>, message: String, folder: Option<PathBuf>) -> Setup {
    Setup { phase, repo, agent, computer, message, folder }
}

fn poll_setup(s: &mut State) -> bool {
    use crate::cloud_setup::{Phase, SignStep};
    let owner = composer_key(s);
    if s.cloud_computer.check_owner.is_some() && s.cloud_computer.check_owner != owner
        && s.cloud_computer.setup.is_none()
    {
        // A folder check made for an earlier composer may not open a setup dialog in the next.
        s.cloud_computer.generation += 1;
        s.cloud_computer.check_owner = None;
    }
    let generation = s.cloud_computer.generation;
    // An answer for a window that was closed, or a check that another replaced, is dropped here, unread.
    s.cloud_computer.setup_waits.retain(|w| w.generation == generation);
    let mut changed = false;
    // The step a long request is on.
    for wait in &s.cloud_computer.setup_waits {
        let next = match (wait.kind, wait.answer.progress(), s.cloud_computer.setup.as_ref().map(|d| d.phase)) {
            (Kind::SetUp, Some(Progress::Setup(step, waiting)), Some(_)) => Some(match step {
                CloudSetupStep::Making => Phase::Making,
                CloudSetupStep::Readying => Phase::Readying,
                CloudSetupStep::Installing => Phase::Installing,
                CloudSetupStep::SigningIn | CloudSetupStep::Ready => Phase::SetupSignIn { waiting },
            }),
            (Kind::SignIn, Some(Progress::SignIn(step)), Some(Phase::SigningIn { woke, .. })) => {
                let woke = woke || step == CloudSignInStep::Waking;
                Some(Phase::SigningIn {
                    step: match step {
                        CloudSignInStep::Waking => SignStep::Waking,
                        CloudSignInStep::Installing => SignStep::Installing,
                        CloudSignInStep::Opening => SignStep::Opening,
                        CloudSignInStep::Waiting => SignStep::Waiting,
                    },
                    woke,
                })
            }
            _ => None,
        };
        if let Some(next) = next
            && s.cloud_computer.setup.as_ref().is_some_and(|d| d.phase != next && wait.answer.poll().is_none())
        {
            if let Some(d) = s.cloud_computer.setup.as_mut() {
                d.phase = next;
            }
            changed = true;
        }
    }
    let mut landed = Vec::new();
    s.cloud_computer.setup_waits.retain(|w| match w.answer.poll() {
        Some(answer) => {
            landed.push((w.kind, answer));
            false
        }
        None => true,
    });
    for (kind, answer) in landed {
        changed = true;
        land(s, kind, answer);
    }
    changed
}

fn land(s: &mut State, kind: Kind, answer: Result<Reply, CloudComputerError>) {
    use crate::cloud_setup::Phase;
    let current = s.cloud_computer.setup.clone();
    let repo = current.as_ref().and_then(|d| d.repo.clone());
    let folder = if matches!(kind, Kind::Check(_)) {
        s.cloud_computer.check_path.clone()
    } else {
        current.as_ref().and_then(|d| d.folder.clone()).or_else(|| s.cloud_computer.check_path.clone())
    };
    let checked_agent = match kind {
        Kind::Check(agent) => agent,
        _ => current.as_ref().and_then(|d| d.agent),
    };
    let next = match (kind, answer) {
        (Kind::Allow, answer) => {
            let mut dialog = current;
            if let Err(error) = answer && let Some(d) = dialog.as_mut() {
                d.message = error.words();
            }
            dialog
        }
        (_, Err(CloudComputerError::Permission(message))) => Some(dialog(Phase::Permission, None, checked_agent, None, message, folder)),
        // App.tsx:9239: a folder with no repository is told so, with nothing to try again.
        (_, Err(CloudComputerError::NotOnGitHub(message))) => Some(dialog(Phase::NotOnGitHub, None, checked_agent, None, message, folder)),
        // App.tsx:9241-9247: a check that could not tell, said with no repository (so no Try again).
        (Kind::Check(_), Err(CloudComputerError::Other(message))) => Some(dialog(Phase::Failed, None, checked_agent, None, message, folder)),
        (Kind::Check(agent), Ok(Reply::Folder(found))) => match &found.computer {
            None => Some(dialog(Phase::Ask, Some(found.repo.clone()), agent, None, String::new(), folder)),
            Some(reading) => agent
                .filter(|a| reading.agents.get(a.as_str()) != Some(&CloudAgentState::SignedIn))
                .map(|a| dialog(Phase::SignIn, Some(found.repo.clone()), Some(a), Some(reading.computer.name.clone()), String::new(), folder)),
        },
        (Kind::Check(_), Ok(_)) => current,
        // :9262-9265.
        (Kind::SetUp, Ok(Reply::Folder(found))) => {
            let agent = current.as_ref().and_then(|d| d.agent);
            Some(dialog(Phase::Ready, Some(found.repo.clone()), agent, None, String::new(), folder))
        }
        (Kind::SetUp, Err(CloudComputerError::Other(message))) => {
            let agent = current.as_ref().and_then(|d| d.agent);
            Some(dialog(Phase::Failed, repo, agent, None, message, folder))
        }
        (Kind::SetUp, Ok(_)) => {
            let agent = current.as_ref().and_then(|d| d.agent);
            Some(dialog(Phase::Failed, repo, agent, None, "Locust could not reach GitHub. Try again in a moment.".into(), folder))
        }
        // :9274-9279.
        (Kind::SignIn, Ok(Reply::Done)) => {
            let woke = matches!(current.as_ref().map(|d| d.phase), Some(Phase::SigningIn { woke: true, .. }));
            let agent = current.as_ref().and_then(|d| d.agent);
            Some(dialog(Phase::SignedIn { woke }, repo, agent, None, String::new(), folder))
        }
        (Kind::SignIn, Err(CloudComputerError::Other(message))) => {
            let (agent, computer) = current.as_ref().map(|d| (d.agent, d.computer.clone())).unwrap_or_default();
            Some(dialog(Phase::Failed, repo, agent, computer, message, folder))
        }
        (Kind::SignIn, Ok(_)) => {
            let (agent, computer) = current.as_ref().map(|d| (d.agent, d.computer.clone())).unwrap_or_default();
            Some(dialog(Phase::Failed, repo, agent, computer, "Locust could not reach your cloud computer. Try again in a moment.".into(), folder))
        }
    };
    s.cloud_computer.setup = next;
}

/// The setup window over the page, when one is open.
pub(crate) fn setup_layer(s: &State, p: &Palette) -> Option<El> {
    let d = s.cloud_computer.setup.as_ref()?;
    let platform = locust_core::machine_words::this_platform();
    let machine = locust_core::machine_words::machine_words(Some(platform)).computer;
    let teammate = s.cloud_computer.check_teammate.clone()
        .or_else(|| crate::selected_conversation(s).map(|(t, _)| t.name.clone()));
    Some(crate::cloud_setup::view(
        crate::cloud_setup::Dialog {
            phase: d.phase,
            repo: d.repo.as_deref(),
            agent: d.agent,
            computer: d.computer.as_deref(),
            message: &d.message,
            teammate: teammate.as_deref(),
            machine,
        },
        p.dark,
        s.reduced_motion.get(),
        press,
    ))
}

// ---- Settings > Cloud computers ---------------------------------------------------------------------------------

/// CloudComputers.tsx:52-57.
fn state_words(state: CloudComputerState) -> &'static str {
    match state {
        CloudComputerState::Available => "On",
        CloudComputerState::Starting => "Starting",
        CloudComputerState::Stopped => "Stopped",
        CloudComputerState::Other => "Busy on GitHub",
    }
}



/// `.lc-cloudcomputer__dot` (shell.css:22905-22910): a 7px disc.
const STATE_DOT: f32 = 7.0;
/// shared/cloud-computer.ts:33.
const MACHINE_WORDS: &str = "2 CPUs, 8 GB";
/// :146-150.
const NONE_YET: &str = "None yet. Pick Cloud for an OpenCode teammate, or Cloud computer for a Claude Code or Codex teammate, in the chat-type menu, and Locust sets one up for that repository.";
/// Screens.tsx:2596-2599.
const LEDE: &str = "Where a teammate works when you pick Cloud computer, or Cloud for a teammate whose maker has no cloud of its own: a GitHub Codespace on your GitHub account, one for each repository.";

/// Screens.tsx:2600-2617, the section's More, its entities read as the characters they name.
const MORE: &[&str] = &[
    "Each is 2 CPUs and 8 GB. GitHub includes 60 hours a month at this size on a free account; after that it is $0.18 an hour, charged by GitHub, and with no payment method on GitHub it stops at the free hours instead. It stops itself after 10 minutes with nothing to do, keeps its files while stopped, and is deleted after a week unused. Locust charges nothing.",
    "A teammate there works on a copy of this folder as it was when the conversation went to the cloud, and runs without GitHub\u{2019}s sign-in, so nothing it does reaches GitHub. Its change comes into this folder only when you press Apply.",
    "Claude Code and Codex there are signed in with your own accounts, once for each computer: Sign in opens their maker\u{2019}s page in your browser, and you click Authorize. The sign-in stays on that computer and goes when it is deleted. OpenCode\u{2019}s free models need no sign-in.",
];

/// The line under a computer's name (:165-169), with its hours (:169).
pub(crate) fn computer_line(reading: &CloudComputerReading, used: Option<String>) -> String {
    let mut line = if cloud_state_of(&reading.computer.state) == CloudComputerState::Stopped {
        format!(
            "Stopped{}. It wakes when a teammate needs it, in about a minute and a half; its files stay.",
            used.as_ref().map(|u| format!(", last used {u}")).unwrap_or_default()
        )
    } else {
        format!(
            "{}. It stops itself after 10 minutes with nothing to do.",
            used.as_ref().map_or_else(|| "On".to_owned(), |u| format!("Last used {u}"))
        )
    };
    if let Some(hours) = reading.hours_this_month {
        line.push_str(&format!(" About {} this month, by Locust's count.", hours_words(hours)));
    }
    line
}

/// Settings' Cloud computers section, while the owner is built; None leaves the page as it was.
pub(crate) fn settings_section(s: &State, p: &Palette) -> Option<El> {
    port(s)?;
    let l = Look::new(p.dark);
    let mut body = col().key("cloud-computers-section").w_full().gap(0.0)
        .child(crate::settings_panel::first_section_heading("Cloud computers", p))
        .child(crate::settings_panel::components::setting_lede(&l, "cloud-computers-lede", LEDE).self_start().mb(10.0))
        .child(crate::how_it_works::fold(&l, &s.settings_panel.folds, "cloud", MORE, |s: &mut State| {
            s.settings_panel.folds.toggle("cloud")
        }));
    body = body.child(listing_view(s, &l).mt(l.t.px("space-4")));
    Some(body)
}

fn note(l: &Look, key: &str, words: impl Into<String>) -> El {
    text(words.into()).key(key.to_owned()).font(type_::BODY).color(l.c("text-muted")).w_full().wrap()
}

fn said_line(l: &Look, words: &str) -> El {
    // shell.css:22855-22859.
    text(words.to_owned()).key("cloud-computers-said").role("alert").font(type_::BODY)
        .color(l.c("amber-text")).w_full().wrap()
}

fn listing_view(s: &State, l: &Look) -> El {
    let cw = &s.cloud_computer;
    let gap = l.t.px("space-4");
    match &cw.listing {
        // :116.
        Listing::NotAsked | Listing::Loading => note(l, "cloud-computers-asking", "Asking GitHub…"),
        Listing::Refused { message, permission } => {
            let mut c = col().key("cloud-computers").w_full().gap(gap)
                .child(note(l, "cloud-computers-refused", message.clone()).role("alert"));
            let again = controls::button(l, "Check again", Tone::Neutral, false).key("cloud-computers-check-again")
                .role("button").label("Check again")
                .on_press(|s: &mut State| {
                    // :136: Check again says "Asking GitHub…" while it asks.
                    s.cloud_computer.listing = Listing::Loading;
                    load(s);
                });
            let mut actions = row().w_full().gap(l.t.px("space-3"));
            if *permission {
                actions = actions.child(controls::button(l, "Allow it in GitHub", Tone::Neutral, cw.busy.is_some())
                    .key("cloud-computers-allow")
                    .on_press(|s: &mut State| act(s, "", Act::Allow)));
            }
            c = c.child(actions.child(again));
            if let Some(said) = &cw.said {
                c = c.child(said_line(l, said));
            }
            c
        }
        Listing::Listed(listing) if listing.computers.is_empty() => note(l, "cloud-computers-none", NONE_YET),
        Listing::Listed(listing) => {
            let mut c = col().key("cloud-computers").w_full().gap(gap);
            if let Some(hours) = crate::cloud_hours::view(
                listing.usage.as_ref(),
                l.dark,
                |at| at.format("%b %-d").to_string(),
                |s: &mut State, url| crate::published_cards::open_web_link(s, url),
            ) {
                c = c.child(hours);
            }
            if let Some(said) = &cw.said {
                c = c.child(said_line(l, said));
            }
            for reading in &listing.computers {
                c = c.child(computer_card(s, l, reading));
            }
            c
        }
    }
}

fn computer_card(s: &State, l: &Look, reading: &CloudComputerReading) -> El {
    let cw = &s.cloud_computer;
    let computer = &reading.computer;
    let name = computer.repository.rsplit('/').next().unwrap_or(&computer.repository).to_owned();
    let key = format!("cloud-computer-{}", computer.name);
    let state = cloud_state_of(&computer.state);
    let used = computer.last_used_at.as_deref().and_then(crate::people_panel::ago_label);
    let desc = l.t.px("text-description");
    let small = rune::TextStyle { size: desc, ..type_::BODY }.lh(desc * type_::LEADING);
    let dot = el().size(STATE_DOT, STATE_DOT).radius(crate::look::shape::disc_radius(STATE_DOT)).a11y_hidden().fill(match state {
        CloudComputerState::Available => l.c("green"),
        CloudComputerState::Starting => l.c("text-primary"),
        _ => l.c("neutral"),
    });
    // :153-163, shell.css:22875-22916.
    let head = row().w_full().flex_wrap().gaps(l.t.px("space-2"), l.t.px("space-4")).center_y()
        .child(col().grow(1.0).min_w(0.0)
            .child(text(name.clone()).font(rune::TextStyle { weight: 500.0, ..type_::BODY }).color(l.c("text-name")))
            .child(text(format!("{} · {MACHINE_WORDS}", computer.repository)).font(type_::SIDEBAR_MONO_CAPTION)
                .color(l.c("text-muted")).truncate()))
        .child(row().key(format!("{key}-state")).center_y().gap(l.t.px("space-3")).child(dot)
            .child(text(state_words(state)).font(small)
                .color(if state == CloudComputerState::Available { l.c("text-primary") } else { l.c("text-muted") })));
    let line = text(computer_line(reading, used)).key(format!("{key}-line")).font(small)
        .color(l.c("text-secondary")).w_full().wrap().pretty_lines();
    // :170-205: the agents there, as last known, and each one's own sign-in.
    let mut agents = col().w_full().pt(l.t.px("space-3")).gap(l.t.px("space-3")).role("list")
        .label(format!("The agents on {name}'s cloud computer"))
        .border_sides([1.0, 0.0, 0.0, 0.0], l.c("border-hairline")).border_layout();
    for agent in [CloudAgent::Claude, CloudAgent::Codex] {
        let signed_in = reading.agents.get(agent.as_str()) == Some(&CloudAgentState::SignedIn);
        let here = cw.signing.as_ref().filter(|signing| signing.name == computer.name && signing.agent == agent);
        let n = computer.name.clone();
        let signing_out = cw.busy.as_ref() == Some(&(Act::SignOut(agent), n.clone()));
        let state = here.map_or_else(|| if signed_in { "Signed in".to_owned() } else { "Not signed in".to_owned() },
            |signing| sign_in_words(agent, signing.step));
        let disabled = cw.busy.is_some() || cw.signing.is_some();
        let action = if here.is_some() {
            controls::button(l, "Stop", Tone::Neutral, false)
                .key(format!("{key}-{}-stop-sign-in", agent.as_str()))
                .on_press(move |s: &mut State| {
                    if let Some(signing) = s.cloud_computer.signing.as_ref()
                        && signing.name == n && signing.agent == agent
                    {
                        signing.answer.cancel();
                    }
                })
        } else if signed_in {
            controls::button(l, if signing_out { "Signing out…" } else { "Sign out" }, Tone::Neutral, disabled)
                .key(format!("{key}-{}-sign-out", agent.as_str()))
                .on_press(move |s: &mut State| act(s, &n, Act::SignOut(agent)))
        } else {
            let label = format!("Sign in with {}", agent_account(agent));
            controls::button(l, &label, Tone::Neutral, disabled)
                .key(format!("{key}-{}-sign-in", agent.as_str()))
                .on_press(move |s: &mut State| sign_in(s, &n, agent))
        };
        agents = agents.child(agent_row(l, small, agent.display_name(), &state, signed_in && here.is_none()).child(action));
    }
    agents = agents.child(agent_row(l, small, "OpenCode", "Free models, nothing to sign in", false));
    let busy = cw.busy.is_some();
    let actions = if cw.confirming.as_deref() == Some(computer.name.as_str()) {
        // :207-215, Electron's own question before Delete.
        let deleting = cw.busy.as_ref() == Some(&(Act::Remove, computer.name.clone()));
        let n = computer.name.clone();
        row().key(format!("{key}-confirm")).role("group").label(format!("Delete {name}'s cloud computer")).w_full()
            .flex_wrap().gap(l.t.px("space-3")).center_y()
            .child(text(format!("Delete {name}'s cloud computer? Its files go with it, and any change not brought home. The repository on GitHub is not touched."))
                .font(small).color(l.c("text-secondary")).w_full().wrap())
            .child(controls::button(l, if deleting { "Deleting…" } else { "Delete" }, Tone::Danger, busy)
                .key(format!("{key}-delete")).role("button").label("Delete")
                .on_press(move |s: &mut State| act(s, &n, Act::Remove)))
            .child(controls::button(l, "Keep it", Tone::Neutral, busy).key(format!("{key}-keep")).role("button").label("Keep it")
                .on_press(|s: &mut State| {
                    if s.cloud_computer.busy.is_none() {
                        s.cloud_computer.confirming = None;
                    }
                }))
    } else {
        let refusal = terminal_refusal();
        let n = computer.name.clone();
        let mut terminal = cloud_icon_button(l, &crate::look::icons::TERMINAL, "Open a terminal there", busy || refusal.is_some())
            .key(format!("{key}-terminal")).on_press(move |s: &mut State| act(s, &n, Act::Terminal));
        if let Some(why) = refusal.as_ref() {
            terminal = terminal.help(why.clone()).description(why.clone());
        }
        let mut actions = row().w_full().flex_wrap().gap(l.t.px("space-3")).center_y().child(terminal);
        if refusal.is_some() {
            actions = actions.child(note(l, &format!("{key}-terminal-managed"), "Set by your organization"));
        }
        if state == CloudComputerState::Available {
            let stopping = cw.busy.as_ref() == Some(&(Act::Stop, computer.name.clone()));
            let n = computer.name.clone();
            actions = actions.child(controls::button(l, if stopping { "Stopping…" } else { "Stop now" }, Tone::Neutral, busy)
                .key(format!("{key}-stop")).role("button").label("Stop now")
                .on_press(move |s: &mut State| act(s, &n, Act::Stop)));
        }
        let n = computer.name.clone();
        actions.child(controls::button(l, "Delete…", Tone::Neutral, busy).key(format!("{key}-ask-delete")).role("button")
            .label("Delete…")
            .on_press(move |s: &mut State| {
                if s.cloud_computer.busy.is_none() {
                    s.cloud_computer.confirming = Some(n.clone());
                }
            }))
    };
    // shell.css:22866-22874.
    col().key(key).role("article").label(name).w_full().gap(l.t.px("space-3"))
        .px(l.t.px("space-6") + 1.0).py(l.t.px("space-5") + 1.0)
        .border(1.0, l.c("border-card")).radius(l.t.px("radius-card")).fill(l.c("bg-raised"))
        .child(head).child(line).child(agents).child(actions)
}

fn agent_account(agent: CloudAgent) -> &'static str {
    match agent { CloudAgent::Claude => "Claude", CloudAgent::Codex => "ChatGPT" }
}

/// CloudComputers.tsx:50–54, shared/cloud-computer.ts:87,90.
fn sign_in_words(agent: CloudAgent, step: CloudSignInStep) -> String {
    let maker = match agent { CloudAgent::Claude => "Claude", CloudAgent::Codex => "OpenAI" };
    match step {
        CloudSignInStep::Waking => "Waking the computer, about a minute and a half…".into(),
        CloudSignInStep::Installing => format!("Getting {} ready there…", agent.display_name()),
        CloudSignInStep::Opening => format!("Opening {maker}'s sign-in in your browser…"),
        CloudSignInStep::Waiting => format!("Click Authorize on {maker}'s page in your browser"),
    }
}

// CloudComputers.tsx:240–242 and CloudTurn.tsx:232 share the control treatment.
pub(crate) fn cloud_icon_button(l: &Look, icon: &'static rune::Icon, label: &str, disabled: bool) -> El {
    let ink = l.c("text-secondary");
    let mut e = row()
        .h(30.0)
        .px(12.0)
        .gap(7.0)
        .center_y()
        .radius(l.t.px("radius-control"))
        .fill(l.c("bg-control"))
        .border(1.0, l.c("border-control"))
        .child(controls::glyph(l, icon, 13.0, Some(ink)))
        .child(text(label.to_owned()).font(l.ty.body).color(ink));
    if disabled {
        e = e.opacity(0.5);
    } else {
        let ease = rune::Curve::tween(crate::look::motion::CLOUD_TURN_CONTROL_HOVER_SECONDS, rune::Easing::EASE);
        e = e.hover(l.c("hover-surface")).hover_border(l.c("hover-border")).hover_motion(ease, ease).press_scale(0.98);
    }
    e.focusable(!disabled).focus_ring(2.0, 2.0, l.c("focus-ring")).role("button").label(label.to_owned()).disabled(disabled)
}

fn agent_row(l: &Look, small: rune::TextStyle, name: &str, state: &str, signed_in: bool) -> El {
    // shell.css:22957-22976.
    row().role("listitem").w_full().min_h(30.0).gap(l.t.px("space-4")).center_y()
        .child(text(name.to_owned()).font(small).color(l.c("text-name")).w(112.0))
        .child(text(state.to_owned()).font(small)
            .color(if signed_in { l.c("green-text") } else { l.c("text-muted") }).grow(1.0).min_w(0.0).wrap())
}

/// The change card's host (messages.rs `cloud_turn::Host`) answers through the owner: built here, while there is one.
pub(crate) fn card_port(s: &State) -> Option<(Arc<dyn Port>, Option<Waker>)> {
    Some((s.cloud_computer.port.clone()?, s.cloud_computer.waker.clone()))
}

/// A test's owner in place of the real one: built by the same poll, on the same terms.
#[cfg(test)]
pub(crate) fn use_stand_in(s: &mut State, make: Make) {
    s.cloud_computer.make = Some(make);
}

#[path = "cloud_window_send.rs"]
mod send;
pub(crate) use send::{queue_route_for_cloud, queue_hold_reason, queue_admission, Admission, admission, admitted, refused, use_old_stand_in, pending_here, phase_words, submit, uncertain_here, restore_handle, restore_uncertain_here, reconcile_uncertain, reconcile_uncertain_read, tracks_receipts};

#[cfg(test)]
#[path = "cloud_window_stand_in.rs"]
pub(crate) mod stand_in;

#[cfg(test)]
#[path = "cloud_window_tests.rs"]
mod tests;

// ---- Pictures (`--scene cloud-computers`, `cloud-setup`, and their light ones) ------------------------------------

/// An owner for a picture: it takes no request (a picture asks nothing of GitHub).
#[cfg(any(test, feature = "tooling"))]
struct Pictured;

#[cfg(any(test, feature = "tooling"))]
impl Port for Pictured {
    fn ask(&self, _: Request) -> Result<Arc<dyn Answer>, String> {
        Err(locust_core::cloud_service::OFF_REASON.into())
    }
    fn close(&self) {}
}

#[cfg(any(test, feature = "tooling"))]
fn pictured(s: &mut State) {
    s.cloud_computer.switch = true;
    s.cloud_computer.built = true;
    s.cloud_computer.port = Some(Arc::new(Pictured));
}

#[cfg(any(test, feature = "tooling"))]
fn pictured_computer(name: &str, state: &str, hours: f64, signed_in: &[&str]) -> CloudComputerReading {
    CloudComputerReading {
        computer: locust_core::cloud_turns::Codespace {
            name: name.into(),
            display_name: name.into(),
            state: state.into(),
            repository: format!("acme/{}", name.split('-').next().unwrap_or(name)),
            last_used_at: None,
        },
        agents: signed_in.iter().map(|a| ((*a).to_owned(), CloudAgentState::SignedIn)).collect(),
        hours_this_month: Some(hours),
    }
}

/// Settings > Cloud computers with two computers and Locust's hours (the switch on, a stand-in owner).
#[cfg(any(test, feature = "tooling"))]
pub(crate) fn computers_scene(s: &mut State) {
    crate::settings_panel::scene(s);
    s.settings_panel.page = Some(SettingsPageId::Cloud);
    pictured(s);
    s.cloud_computer.listing = Listing::Listed(CloudComputerListing {
        computers: vec![
            pictured_computer("hearth-x7q9", "Available", 2.46, &["claude"]),
            pictured_computer("kiln-a1b2", "Shutdown", 0.6, &[]),
        ],
        usage: Some(locust_core::cloud_turns::CloudUsage {
            hours: 3.4,
            words: "3.4 hours".into(),
            by_computer: Default::default(),
            since: Some("2026-12-01T12:00:00Z".into()),
        }),
    });
}

#[cfg(any(test, feature = "tooling"))]
pub(crate) fn computers_light_scene(s: &mut State) {
    computers_scene(s);
    s.appearance = Some(false);
    s.settings_panel.theme = crate::workspace_settings::ThemeChoice::Light;
}

/// The setup window asking, for Claude Code on a repository with no cloud computer yet.
#[cfg(any(test, feature = "tooling"))]
pub(crate) fn setup_scene(s: &mut State) {
    crate::scenes::team_scene(s);
    s.appearance = Some(true);
    pictured(s);
    s.cloud_computer.setup = Some(Setup {
        phase: crate::cloud_setup::Phase::Ask,
        repo: Some("acme/hearth".into()),
        agent: Some(CloudAgent::Claude),
        computer: None,
        message: String::new(),
        folder: None,
    });
}

#[cfg(any(test, feature = "tooling"))]
pub(crate) fn setup_light_scene(s: &mut State) {
    setup_scene(s);
    s.appearance = Some(false);
}

#[cfg(test)]
#[path = "cloud_choice_tests.rs"]
mod cloud_choice_tests;

#[cfg(all(test, unix))]
#[path = "cloud_window_continuous_tests.rs"]
mod continuous_tests;
