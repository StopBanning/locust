//! Settings › General › "Your phone" (Electron `components/PhoneSettings.tsx`, 0.775, 0.826, 0.838):
//! one switch, and how the phone reaches Locust — from anywhere through Locust's relay, or only on this Wi-Fi.
//! The rules and the listener are `locust_core::phone_host`, `phone_server`, and `phone_anywhere`; this file
//! opens the host once and draws its state.
//!
//! The code is `locust_core::qr`, square for square what Electron's qrcode-generator draws, dark on white whatever the
//! theme.

use super::*;
use crate::settings_panel::components::{note, segmented, segmented_choice, setting_row, settings_box};
use rune::TextStyle;
use locust_core::phone_anywhere::{
    DEFAULT_RELAY, PHONE_ANYWHERE_FILE, PairedDeviceView, PhoneAnywhere, PhoneAnywhereOptions,
    PhoneAnywhereSettings, RelayConnector, DamagedPhone, SavedPhoneReceipt, PhoneArchiveError,
};
use locust_core::chat_http::WsClient;
use locust_core::desk_host::{
    DeskHandler, DeskHelloInfo, DeskHost, DeskHostDeps, DeskSender, DeskValue, DeskWindow,
    MISSION_APPROVAL_CHANNEL, desk_tell_json,
};
use locust_core::desk_snapshot::{DeskSnapshot, snapshot_key, snapshot_with};
use locust_core::phone_calls::{EnginePhoneCalls, NativePhoneEngine, PhoneNotes};
use locust_core::phone_host::{PhoneCalls, PhoneHost, PhoneSent, PhoneSettings, PhoneState, PhoneTurn, phone_scout_cards};
use locust_core::phone_anywhere::{AwayCallbacks, AwayForPhone, DeskCallbacks, HooksCallbacks, LettersPage, McpCallbacks, RelayLetter};
use locust_core::scout_away::{ScoutAway, ScoutAwayDeps, ScoutAwayGh, ScoutAwayRelay, ScoutAwaySet, ScoutAwayStatus, SCOUT_AWAY_FILE};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use locust_core::remote_mcp::{McpOpening, McpRelay, RemoteMcp, RemoteMcpAsk, RemoteMcpReply};
use locust_core::routine_hooks::{HookLettersPage, HookRelay, HookRoom, RoutineHooks};
use locust_core::routine_host::LiveHost;
use std::sync::{Arc, Mutex, Weak};
#[cfg(not(test))]
use std::sync::OnceLock;

pub(crate) const HEADING: &str = "Your phone";
const SWITCH_LABEL: &str = "Use Locust from your phone";

// The state paragraph is on the switch line (Electron PhoneSettings.tsx:108–114).
#[cfg(test)]
#[allow(dead_code)]
pub(crate) const LINE: &str = "Check on your teammates from your phone, answer approval cards and send the next message.";
pub(crate) const OFF: &str =
    "Off. Turn it on to check on your teammates from your phone, answer approval cards and send the next message.";
pub(crate) const ON_ANYWHERE: &str = "On, from anywhere. Your phone reaches Locust through Locust\u{2019}s relay. Every message is locked on this computer and opened on your phone, so the relay passes along what it cannot read.";
pub(crate) const NO_NETWORK: &str = "On, but this computer is not on a network Locust can find. Connect it to your Wi-Fi, then turn this off and on again.";
pub(crate) const ON: &str = "On. Scan the code with your phone\u{2019}s camera to see your conversations, answer approval cards and send the next message. Your phone must be on the same Wi-Fi as this computer.";
pub(crate) const ANYONE: &str = "Anyone who scans this code can do what you can from your phone. Lost a phone, or shared the code? Make a new one: every phone has to scan again.";
const QR_LABEL_WIFI: &str = "A code for your phone\u{2019}s camera. It opens Locust on your phone.";
const QR_LABEL_ANYWHERE: &str = "A code for your phone\u{2019}s camera. It pairs your phone with Locust.";
const CONNECTED_RELAY: &str = "Connected to Locust\u{2019}s relay.";
const CONNECTING_RELAY: &str = "Connecting to Locust\u{2019}s relay\u{2026}";
const SCAN_ANYWHERE: &str = "Scan it with your phone\u{2019}s camera. It pairs one phone, once, within ten minutes, then a new one takes its place.";
const ANOTHER_COMPUTER: &str = "On another computer, open this code as a link in its browser instead.";
const READ_FAILED: &str = "This setting could not be read. It is unchanged.";
const DAMAGED_PHONE: &str = "The saved phone link is damaged. Turn this on to start a new one; your phones will need to be paired again.";
const DAMAGE_MOVE_FAILED: &str = "The damaged phone link could not be moved aside. Nothing was changed.";
const DAMAGE_MOVE_UNKNOWN: &str = "The move of the damaged phone link could not be confirmed. No new link was started.";
const CHANGE_FAILED: &str = "This setting could not be changed. It is unchanged.";
const FULL_WINDOW: &str = "With Full window on, open app.locust.lol/desk in that device’s browser: the whole window, while this computer shows that it is open there.";
const LOST_PHONE: &str = "Lost a phone? Remove it below, and it stops at once.";
const OPEN_BROWSER_OFF: &str = "Or open Locust\u{2019}s whole window in this computer\u{2019}s browser. It turns this on, from anywhere.";
const OPEN_BROWSER_ON: &str = "Or open the whole window in this computer\u{2019}s browser, paired at once.";
const OPENING_IN_BROWSER: &str = "Opening Locust in this computer\u{2019}s browser. If no tab opened, copy the link and open it in the browser.";
const GITHUB_OFF_LEDE: &str = "Sign in with GitHub, and any browser where you sign in to GitHub opens Locust at app.locust.lol/desk, with no code.";
const GITHUB_OFF_NOTE: &str = "Locust\u{2019}s relay checks who you are with GitHub, then this computer checks again with GitHub itself. Locust asks GitHub for no permissions, only who you are.";
const GITHUB_ON_NOTE: &str = "Signing out stops new sign-ins. Browsers already in stay paired until you remove them above.";
const NIGHT_APPROVALS_LEDE: &str = "Let approvals and questions buzz in quiet hours. Off, everything waits for the morning brief.";
const NIGHT_APPROVALS_LABEL: &str = "Let approvals buzz in quiet hours";
/// One square of the code, in points.
const SQUARE: f32 = 4.0;
#[cfg(target_os = "windows")]
pub(crate) const WINDOWS_ASKS: &str =
    "The first time, Windows may ask whether Locust can use your network. Choose Allow, on private networks only.";

#[cfg(not(test))]
static HOST: OnceLock<Arc<PhoneHost>> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PhoneMode {
    Off,
    Anywhere,
    Wifi,
}

#[path = "desk_window_calls.rs"]
mod desk_window_calls;
#[path = "desk_voice_calls.rs"]
mod desk_voice_calls;
pub(crate) use desk_voice_calls::Talk as TalkFacts;

#[derive(Default)]
pub(crate) struct PhoneAnywhereLink {
    pub(super) remote_mcp_change: Option<std::sync::mpsc::Receiver<locust_core::remote_mcp::RemoteMcpState>>,
    live: Option<PhoneAnywhere>,
    live_generation: u64,
    alert_lane: PhoneAlertLane,
    read_again: bool,
    #[cfg(test)]
    wifi_host: Option<Arc<PhoneHost>>,
    #[cfg(test)]
    wifi_platform_available: Option<bool>,
    settings_failure: Option<&'static str>,
    away: Option<Arc<ScoutAway>>,
    away_status: Option<ScoutAwayStatus>,
    away_job: rune::Latest<Result<ScoutAwayStatus,String>>,
    /// One PhoneSettings request at a time (PhoneSettings.tsx:76–83).
    phone_job: Option<PhoneJob>,
    away_pulse: Arc<AtomicBool>,
    away_gone: bool,
    away_check_at: Option<f64>,
    away_visible: bool,
    away_mount_wake: bool,
    pairing_clock: Option<PairingClock>,
    pairing_mount_wake: bool,
    pairing_asked: bool,
    copied_link: Option<CopiedLink>,
    #[cfg(test)]
    away_gh: Option<Arc<dyn ScoutAwayGh>>,
    #[cfg(test)]
    away_marker_gate: Option<Arc<dyn Fn() + Send + Sync>>,
    rx: Option<std::sync::mpsc::Receiver<(u64, PhoneAnywhereSettings)>>,
    push_revision: Arc<AtomicU64>,
    seen_push: u64,
    waker: Option<Waker>,
    started: bool,
    // Awaiting a startup receipt, or a saved link that could not be read.
    // Only a fresh checked answer clears this, not a Settings read of no
    // live object. A revisit may ask again, never a background retry.
    restore_unknown: bool,
    restore_damage: Option<DamagedPhone>,
    connector: Option<RelayConnector>,
    relay_url: Option<String>,
    github_user: Option<Arc<dyn Fn(&str) -> Option<u64> + Send + Sync>>,
    computer_name: Option<String>,
    #[cfg(test)]
    host_name: Option<fn() -> Option<String>>,
    open_browser: Option<Arc<dyn Fn(&str) + Send + Sync>>,
    /// A test's WebSocket client under the real line to the relay, in place of NSURLSession's.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    ws_client: Option<Arc<dyn WsClient>>,
    /// The link as the routine links (and other apps) see it.
    shared: SharedLink,
    /// Locust in a browser (index.ts `createDeskHost`): one per window, made with its first link.
    desk: Option<Arc<DeskHost>>,
    /// What this window draws, kept as a browser reads it (desk_snapshot.rs): written on the window's thread each poll,
    /// read on the line's when a browser asks.
    desk_view: Arc<Mutex<Option<DeskSnapshot>>>,
    desk_appearance: Option<AppearanceReceipt>,
    /// Last actual environment presented by Rune, including while the app
    /// has an explicit theme selected.
    desk_system_dark: std::cell::Cell<Option<bool>>,
    desk_window_calls: desk_window_calls::Shared,
    desk_talk: desk_voice_calls::Shared,
    /// The current window scope and already-known reads for the browser.
    desk_reads: crate::desk_reads::Shared,
    desk_folder_switch: crate::desk_folder_switch::Shared,
    desk_conversations: crate::desk_conversations::Shared,
    desk_team: crate::desk_team_ui::Shared,
    desk_team_actions: crate::desk_team_actions::Shared,
    desk_local_extras: crate::desk_local_extras::Shared,
    desk_routines: crate::desk_routines::Shared,
    /// The settings as a paired browser's last change left them, for the window to show.
    desk_settings: Arc<Mutex<Option<DeskSettings>>>,
    /// The cover's turns (`cover: coverWindow`), told on the line's thread and drawn on the window's.
    desk_cover: Arc<Mutex<Vec<bool>>>,
    /// What the window had heard when a browser holding it was last told (index.ts `mirrorToDesk`).
    desk_mirror: DeskMirror,
    /// A test's stand-in for the engine's waiting cards and running post-edit checks.
    #[cfg(test)]
    desk_engine: Option<DeskEngineHeard>,
}

// PhoneSettings.tsx:87–100. Keep the effect's dependencies together with
// the one monotonic deadline computed when that particular code was drawn.
#[derive(PartialEq, Eq)]
struct PairingInputs {
    until: Option<String>,
    connected: bool,
    devices: usize,
}

struct PairingClock {
    inputs: PairingInputs,
    due: Option<f64>,
}

struct CopiedLink {
    visit: u64,
    url: String,
    // The clipboard receipt arrives between frames; start its hold on the
    // next clock turn so headless and real windows use the same time.
    until: Option<f64>,
}

const PHONE_COPIED_SECONDS: f64 = 2.5; // PhoneSettings.tsx:146,155
const SCOUT_MERGE_CHECK_SECONDS: f64 = 20.0; // ScoutSetting.tsx:57

struct PhoneJob {
    answer: rune::Latest<PhoneWorkReply>,
    cancelled: Arc<AtomicBool>,
    generation: u64,
    hold_updates: bool,
}

struct RestoreProbe {
    saved: SavedPhoneReceipt,
    away_saved: bool,
}

#[derive(Default)]
struct PhoneWorkReply {
    settings: Option<PhoneAnywhereSettings>,
    wifi: Option<PhoneSettings>,
    discard_live: bool,
    resume_shared_live: bool,
    away_gone: bool,
    probe: Option<RestoreProbe>,
    damaged: Option<DamagedPhone>,
    // A final read on the same owned worker follows a held load/enable.
    // A pushed snapshot after that read was begun may be newer than its
    // receipt (notably the first successful auth). Do not erase that push.
    push_floor: Option<u64>,
    /// A button's own explanation, independent of an async connection push.
    local_note: Option<String>,
    failure: Option<&'static str>,
}

impl PhoneWorkReply {
    fn settings(settings: PhoneAnywhereSettings) -> Self {
        Self { settings: Some(settings), ..Self::default() }
    }
}

#[cfg(test)]
type DeskEngineHeard =
    Arc<dyn Fn() -> (Vec<locust_core::approval::Request>, Vec<(String, String)>) + Send + Sync>;

/// What the window has heard, as far as Electron's `isDeskEvent` channels carry it. Each poll's reading is compared
/// with the last one; what changed is what Electron's main process would have sent its window, so it is what the
/// browser holding the window is told.
#[derive(Clone, Debug, Default)]
struct DeskHeard {
    /// Waiting cards, each as the window is told it (`MissionApprovalRequest`), by approval id.
    cards: Vec<locust_core::approval::Request>,
    /// Post-edit checks running: `(mission id, command)`.
    checks: Vec<(String, String)>,
    notices: Vec<locust_core::native::RelayNotice>,
    starting: Option<locust_core::native::RelayStarting>,
    appearance: Option<AppearanceReceipt>,
    update: locust_core::updates::AppUpdateState,
    pr_news: Option<locust_core::pull_requests::PullRequestNews>,
    scout: Option<locust_core::scout::types::ScoutState>,
    scout_away: Option<ScoutAwayStatus>,
}

/// The browser last told, and what the window had heard then.
#[derive(Default)]
struct DeskMirror {
    for_device: Option<String>,
    heard: DeskHeard,
}

/// This window's one phone link, as the routine links and other apps reach it (index.ts makes one `phoneAnywhere` and
/// sets `hookRelay = phoneAnywhere`): whichever link is live now, and the routine links a reconnect refreshes.
#[derive(Clone, Default)]
pub(crate) struct SharedLink {
    live: Arc<Mutex<Option<PhoneAnywhere>>>,
    hooks: Arc<Mutex<Option<Weak<RoutineHooks>>>>,
    mcp: Arc<Mutex<Option<Weak<RemoteMcp>>>>,
    /// The newest key list not yet sent, and whether a sender is at work: the relay always ends on the newest list.
    keys: Arc<Mutex<(Option<serde_json::Value>, bool)>>,
}

/// Other apps reach this computer at the live link's room (index.ts `address: () => phoneAnywhere.mcpAddress()`,
/// `open: (on) => phoneAnywhere.mcpOpen(on)`); with From anywhere off there is no address.
impl McpRelay for SharedLink {
    fn address(&self) -> Option<String> {
        self.live().and_then(|link| link.mcp_address())
    }
    fn open(&self, on: bool) -> bool {
        self.live().map_or(!on, |link| link.mcp_open(on))
    }
    fn opening(&self, on: bool) -> McpOpening {
        self.live().map_or(if on { McpOpening::Unreachable } else { McpOpening::Accepted }, |link| link.mcp_opening(on))
    }
    fn occupied(&self) -> bool {
        self.live().is_some_and(|link| link.mcp_room_occupied())
    }
    /// Sent off the caller's thread (Remove is pressed on the window's), one at a time, the newest list last.
    fn share(&self, keys: serde_json::Value) {
        let mut held = self.keys.lock().unwrap_or_else(|e| e.into_inner());
        held.0 = Some(keys);
        if held.1 {
            return;
        }
        held.1 = true;
        drop(held);
        let link = self.clone();
        std::thread::spawn(move || {
            loop {
                let next = {
                    let mut held = link.keys.lock().unwrap_or_else(|e| e.into_inner());
                    match held.0.take() {
                        Some(next) => next,
                        None => {
                            held.1 = false;
                            return;
                        }
                    }
                };
                if let Some(live) = link.live() {
                    live.mcp_keys(next);
                }
            }
        });
    }
}

/// index.ts's `mcp: { answer, sync }`: an app's request the relay passed on is answered by this window's pairing, and on
/// each connect the relay is told again whether it may take apps.
struct ServeMcp(Arc<Mutex<Option<Weak<RemoteMcp>>>>);

impl ServeMcp {
    fn remote(&self) -> Option<Arc<RemoteMcp>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(Weak::upgrade)
    }

    /// From anywhere off forgets the room, and with it every app's address: they are let go here too (index.ts's
    /// `changed`). Never on the window's thread: the relay may be asked.
    fn follow(&self, phone: &PhoneAnywhereSettings) {
        if !phone.enabled
            && let Some(remote) = self.remote().filter(|remote| remote.look().enabled)
        {
            std::thread::spawn(move || {
                remote.set_enabled(&serde_json::json!(false));
            });
        }
    }
}

impl McpCallbacks for ServeMcp {
    fn answer_connection(&self, asked: RemoteMcpAsk, accepting: &dyn Fn() -> bool) -> RemoteMcpReply {
        match self.remote() {
            Some(remote) => remote.answer_connection(&asked, accepting),
            None => RemoteMcpReply { status: 503, body: serde_json::json!({ "error": "pc-offline" }).to_string() },
        }
    }
    fn answer_request(&self, asked: RemoteMcpAsk, accepting: &dyn Fn() -> bool) -> RemoteMcpReply {
        match self.remote() {
            Some(remote) => remote.answer_connection(&asked, accepting),
            None => RemoteMcpReply { status: 503, body: serde_json::json!({ "error": "pc-offline" }).to_string() },
        }
    }
    fn deny_connections(&self) {
        if let Some(remote) = self.remote() {
            remote.dispose();
        }
    }
    fn answer(&self, asked: RemoteMcpAsk) -> RemoteMcpReply {
        match self.remote() {
            Some(remote) => remote.answer(&asked),
            None => RemoteMcpReply { status: 503, body: serde_json::json!({ "error": "pc-offline" }).to_string() },
        }
    }
    fn sync(&self) {
        if let Some(remote) = self.remote() {
            remote.sync();
        }
    }
}

impl SharedLink {
    fn live(&self) -> Option<PhoneAnywhere> {
        self.live.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// With From anywhere off there is no room, and nothing is confirmed.
impl HookRelay for SharedLink {
    fn room(&self) -> Option<HookRoom> {
        self.live().and_then(|link| HookRelay::room(&link))
    }
    fn connected(&self) -> bool {
        self.live().is_some_and(|link| HookRelay::connected(&link))
    }
    fn hook_open(&self, hook: &str, hash: &str) -> Result<bool, String> {
        self.live().map_or(Ok(false), |link| HookRelay::hook_open(&link, hook, hash))
    }
    fn hook_close(&self, hook: &str) -> Result<bool, String> {
        self.live().map_or(Ok(false), |link| HookRelay::hook_close(&link, hook))
    }
    fn hook_letters(&self, hook: &str) -> Result<Option<HookLettersPage>, String> {
        self.live().map_or(Ok(None), |link| HookRelay::hook_letters(&link, hook))
    }
    fn hook_collected(&self, hook: &str, ids: &[String]) -> Result<bool, String> {
        self.live().map_or(Ok(false), |link| HookRelay::hook_collected(&link, hook, ids))
    }
}

/// index.ts's `hooks: { refresh: syncHooks }`: the line is back, or a link was called, so the links are synced.
struct SyncHooks(Arc<Mutex<Option<Weak<RoutineHooks>>>>);

impl HooksCallbacks for SyncHooks {
    fn refresh(&self) {
        let Some(hooks) = self.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(Weak::upgrade) else {
            return;
        };
        // Never on the line's own thread: a sync asks the relay and waits for its answers on this same line.
        std::thread::spawn(move || {
            let _ = hooks.sync();
        });
    }
}

/// The routines' host on this window's one phone link: its links reach the relay through it, and the link's every
/// reconnect refreshes them.
pub(crate) fn routine_host(
    link: &PhoneAnywhereLink,
    store: locust_core::store::Store,
    opened_at: chrono::DateTime<chrono::Utc>,
) -> Arc<LiveHost> {
    let host = Arc::new(LiveHost::with_hook_relay(store, opened_at, Arc::new(link.shared.clone())));
    *link.shared.hooks.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::downgrade(host.hooks()));
    host
}

impl PhoneAnywhereLink {
    #[cfg(test)]
    pub(super) fn set_room_test_engine(&self,engine:Arc<dyn locust_core::engine_api::EngineApi>){
        self.desk_reads.lock().unwrap().action_engine=Some(engine);
    }

    #[cfg(test)]
    pub(super) fn room_test_engine(&self)->Option<Arc<dyn locust_core::engine_api::EngineApi>>{
        self.desk_reads.lock().unwrap_or_else(|e|e.into_inner()).action_engine.clone()
    }

    #[cfg(test)]
    pub(crate) fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// The same live phone owner used by Settings > Your account (Electron index.ts:10869).
    /// The closure is handed to a worker; it never puts the room token in window state.
    pub(crate) fn account_link_source(&self, profile: std::path::PathBuf) -> Arc<dyn Fn() -> Option<locust_core::your_account::AccountLink> + Send + Sync> {
        let shared = self.shared.clone();
        Arc::new(move || shared.live().filter(|link| link.belongs_to_profile(&profile)).and_then(|link| link.account_link()))
    }

    /// Outer None is an unread/held phone setting, not a signed-out account.
    /// A definite identity change retires the preceding account's receipts.
    pub(crate) fn account_scope(&self, profile: Option<&std::path::Path>, phone: Option<&PhoneAnywhereSettings>) -> Option<Option<(String, u64)>> {
        let phone = phone?;
        if self.phone_busy() { return None; }
        if phone.github_login.is_none() { return Some(None); }
        let live = self.shared.live()?;
        if !live.belongs_to_profile(profile?) { return None; }
        live.account_identity().map(Some)
    }

    /// Other apps' relay: this window's one phone link.
    pub(crate) fn mcp_relay(&self) -> Arc<dyn McpRelay> {
        Arc::new(self.shared.clone())
    }

    /// The pairing that answers apps' requests the link passes on; told at once when the link is already up (index.ts:
    /// `void remoteMcp.load().then(() => { if (phoneAnywhere.connected()) void remoteMcp?.sync() })`).
    pub(crate) fn serve_mcp(&self, remote: &Arc<RemoteMcp>) {
        *self.shared.mcp.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::downgrade(remote));
        if self.shared.live().is_some_and(|link| link.connected()) {
            let remote = remote.clone();
            std::thread::spawn(move || remote.sync());
        }
    }

    fn phone_busy(&self) -> bool { self.phone_job.is_some() }

    fn cancel_phone_job(&mut self) {
        self.read_again = false;
        if let Some(job) = self.phone_job.take() {
            job.cancelled.store(true, Ordering::Release);
            job.answer.cancel();
        }
    }

    /// The live link, here and where the routine links reach it; the one it replaces is handed back.
    fn set_live(&mut self, next: Option<PhoneAnywhere>) -> Option<PhoneAnywhere> {
        self.live_generation = self.live_generation.wrapping_add(1);
        self.alert_lane.epoch.fetch_add(1, Ordering::AcqRel);
        *self.shared.live.lock().unwrap_or_else(|e| e.into_inner()) = next.clone();
        std::mem::replace(&mut self.live, next)
    }

    #[cfg(test)]
    pub(crate) fn set_test_relay(
        &mut self,
        connector: RelayConnector,
        relay_url: impl Into<String>,
        github_user: Option<Arc<dyn Fn(&str) -> Option<u64> + Send + Sync>>,
    ) {
        self.connector = Some(connector);
        self.relay_url = Some(relay_url.into());
        self.github_user = github_user;
    }

    #[cfg(test)]
    pub(crate) fn set_test_ws_client(&mut self, client: Arc<dyn WsClient>, relay_url: impl Into<String>) {
        self.ws_client = Some(client);
        self.relay_url = Some(relay_url.into());
    }

    #[cfg(test)]
    pub(crate) fn set_test_open_browser(&mut self, open: Arc<dyn Fn(&str) + Send + Sync>) {
        self.open_browser = Some(open);
    }
}

impl Drop for PhoneAnywhereLink {
    fn drop(&mut self) {
        self.cancel_phone_job();
        if let Some(pa) = self.set_live(None) {
            pa.dispose();
        }
        self.rx = None;
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn disabled_anywhere() -> PhoneAnywhereSettings {
    PhoneAnywhereSettings {
        enabled: false,
        connected: false,
        code: None,
        devices: Vec::new(),
        github_login: None,
        message: None,
        night_approvals: false,
    }
}

fn relay_url_from_env() -> String {
    if let Ok(named) = std::env::var("LOCUST_RELAY") {
        let trimmed = named.trim();
        if (trimmed.starts_with("https://") || trimmed.starts_with("http://"))
            && !trimmed.chars().any(char::is_whitespace)
            && !trimmed[trimmed.find("://").map_or(0, |i| i + 3)..].contains('/')
        {
            return trimmed.to_owned();
        }
    }
    DEFAULT_RELAY.to_owned()
}

/// The line to Locust's relay when no stand-in is set (Electron's `webRelaySocket`): on macOS NSURLSession's WebSocket,
/// the client the chat apps use.
fn default_connector(link: &PhoneAnywhereLink) -> RelayConnector {
    #[cfg(target_os = "macos")]
    if let Some(client) = mac_ws_client(link) {
        return locust_core::relay_socket::relay_connector(client);
    }
    let _ = link;
    Arc::new(|_url: &str| Err(RELAY_LATER.to_owned()))
}

/// The relay's line on this platform comes later; until then From anywhere stays connecting.
const RELAY_LATER: &str = "Locust\u{2019}s relay cannot be reached from this platform yet. It comes later.";

/// A test never reaches the network: without a client of its own it has none.
#[cfg(target_os = "macos")]
fn mac_ws_client(link: &PhoneAnywhereLink) -> Option<Arc<dyn WsClient>> {
    if let Some(client) = link.ws_client.clone() {
        return Some(client);
    }
    if cfg!(test) {
        return None;
    }
    Some(Arc::new(locust_core::chat_http::mac::MacUrlSessionClient::new()))
}

/// shared/appearance.ts `APPEARANCE_GET_CHANNEL`.
const APPEARANCE_GET: &str = "appearance:get";

/// What a browser that has the window reads of it, answered from what this window draws (the reads index.ts's handlers
/// give the window: `appearanceNow()` for `appearance:get`).
const DESK_DRAWN: &[&str] = &[APPEARANCE_GET];

/// The exact window's appearance receipt, before public JSON is built.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct AppearanceReceipt {
    theme:locust_core::workspace_settings::ThemeChoice,
    resolved_dark:bool,
    look:locust_core::workspace_settings::LookChoice,
    liquid_offered:bool,
    ground:locust_core::workspace_settings::GlassGround,
}

/// The environment belongs to Rune's actual window, not the relay's
/// worker or a browser's preference. Wake the existing data look only
/// when a visible System appearance changes.
pub(crate) fn observe_system_theme(s:&State,dark:bool){
    let link=&s.phone_anywhere_link;
    let previous=link.desk_system_dark.replace(Some(dark));
    if previous!=Some(dark)&&s.appearance.is_none()&&link.desk.is_some()
        && let Some(wake)=&link.waker {wake();}
}
fn current_appearance(s:&State)->Option<AppearanceReceipt>{
    use locust_core::workspace_settings::ThemeChoice;
    Some(AppearanceReceipt{theme:ThemeChoice::from_appearance(s.appearance),
        resolved_dark:s.appearance.or(s.phone_anywhere_link.desk_system_dark.get())?,
        look:s.settings_panel.look,liquid_offered:s.settings_panel.liquid_offered,ground:s.settings_panel.glass_ground})
}
fn appearance_json(appearance:AppearanceReceipt)->serde_json::Value{
    #[cfg(test)]
    crate::desk_reads::count_json_build();
    serde_json::json!({"theme":appearance.theme.as_str(),"resolved":if appearance.resolved_dark{"dark"}else{"light"},
        "look":appearance.look.as_str(),"liquidOffered":appearance.liquid_offered,"glassGround":appearance.ground.as_str()})
}

/// Compare typed receipt only, before constructing JSON on a finished look.
fn publish_desk_view(s: &mut State) {
    let Some(appearance)=current_appearance(s) else{return;};
    let link=&mut s.phone_anywhere_link;
    if link.desk_appearance==Some(appearance){return;}
    let key=snapshot_key(APPEARANCE_GET,&[]);
    let value=appearance_json(appearance);
    let mut view=link.desk_view.lock().unwrap_or_else(|e|e.into_inner());
    *view=Some(snapshot_with(view.as_ref(),&key,value,now_ms().max(0) as u64));
    link.desk_appearance=Some(appearance);
}

/// One read a browser may make, answered from the kept view by its call and arguments.
fn drawn_read(view: Arc<Mutex<Option<DeskSnapshot>>>, channel: &'static str) -> DeskHandler {
    Arc::new(move |_, args| {
        let view = view.lock().unwrap_or_else(|e| e.into_inner());
        view.as_ref()
            .and_then(|v| v.answers.get(&snapshot_key(channel, args)))
            .map(|kept| DeskValue::Json(kept.value.clone()))
            .ok_or_else(String::new)
    })
}

/// A waiting card as the window hears it (`MissionApprovalRequest`, shared/ipc.ts): for a browser just given the
/// window, and for one holding it when a card is raised. A native turn's run is `run_<mission>`.
fn waiting_card(request: &locust_core::approval::Request) -> serde_json::Value {
    #[cfg(test)]
    crate::desk_reads::count_json_build();
    serde_json::json!({
        "approvalId": request.approval_id,
        "runId": format!("run_{}", request.mission_id),
        "missionId": request.mission_id,
        "runtime": request.runtime,
        "kind": request.kind.as_str(),
        "summary": request.summary,
        "detail": request.detail,
        "cwd": request.cwd,
        "requestedAt": request.requested_at,
    })
}

/// The update state as the window is told it (`AppUpdateState`, shared/ipc.ts). Electron's `heldBack` names three
/// reasons; this port's fourth (no feed) has no word there, so it is left out.
fn app_update_json(st: &locust_core::updates::AppUpdateState) -> serde_json::Value {
    #[cfg(test)]
    crate::desk_reads::count_json_build();
    use locust_core::updates::HeldBack;
    let mut obj = serde_json::json!({
        "phase": st.phase.as_str(),
        "currentVersion": st.current_version,
        "everyBuild": st.every_build,
    });
    if let Some(v) = &st.available_version {
        obj["availableVersion"] = serde_json::json!(v);
    }
    if let Some(u) = &st.download_url {
        obj["downloadUrl"] = serde_json::json!(u);
    }
    if let Some(p) = st.percent {
        obj["percent"] = serde_json::json!(p);
    }
    if let Some(m) = &st.message {
        obj["message"] = serde_json::json!(m);
    }
    if let Some(why) = st.held_back.filter(|why| *why != HeldBack::NoFeed) {
        obj["heldBack"] = serde_json::json!(why.as_str());
    }
    obj
}

/// The engine's waiting cards and running checks, read once per poll while a browser holds the window.
fn desk_engine_heard(s: &State) -> Option<(Vec<locust_core::approval::Request>, Vec<(String, String)>)> {
    #[cfg(test)]
    if let Some(engine) = &s.phone_anywhere_link.desk_engine {
        return Some(engine());
    }
    crate::drawn_engine_presentation(s).map(|answer| (answer.waiting.clone(), answer.checks.clone()))
}

fn desk_heard(s: &State) -> DeskHeard {
    let (cards, checks) = desk_engine_heard(s).map(|(waiting, checks)| (
        waiting.into_iter().filter(|r| !s.approval_delivered.contains(&r.approval_id)).collect(), checks
    )).unwrap_or_else(|| (s.phone_anywhere_link.desk_mirror.heard.cards.clone(), s.phone_anywhere_link.desk_mirror.heard.checks.clone()));
    let mut update = s.settings_panel.update.clone();
    if update.held_back == Some(locust_core::updates::HeldBack::NoFeed) { update.held_back = None; }
    DeskHeard {
        cards,
        checks,
        notices: s.relay_live.notices.clone(),
        starting: s.relay_live.starting.clone(),
        appearance: current_appearance(s),
        update,
        pr_news: s.pr.news.clone(),
        scout: s.scout.state.clone(),
        scout_away:s.phone_anywhere_link.away_status.clone(),
    }
}

/// What the window heard between two readings, as Electron's main process sends it: each `(channel, its one arg)`.
fn desk_news(was: &DeskHeard, now: &DeskHeard) -> Vec<(&'static str, serde_json::Value)> {
    const MISSION: &str = "codex-mission:update";
    let mut news = Vec::new();
    for card in &now.cards {
        if !was.cards.iter().any(|had| had.approval_id == card.approval_id) {
            news.push((MISSION_APPROVAL_CHANNEL, waiting_card(card)));
        }
    }
    for card in &was.cards {
        if !now.cards.iter().any(|has| has.approval_id == card.approval_id) {
            news.push(("mission-approval:withdrawn", serde_json::json!(card.approval_id)));
        }
    }
    // codex-mission.ts: `{ kind: 'edit-check-started', runId: mission.runId, missionId: mission.missionId, command }`.
    for (mission, command) in &now.checks {
        if !was.checks.iter().any(|(had, _)| had == mission) {
            news.push((
                MISSION,
                serde_json::json!({
                    "kind": "edit-check-started",
                    "runId": format!("run_{mission}"),
                    "missionId": mission,
                    "command": command,
                }),
            ));
        }
    }
    for notice in &now.notices {
        if !was.notices.contains(notice) {
            let mut said = serde_json::json!({
                "kind": "relay-notice",
                "runId": format!("run_{}", notice.mission_id),
                "missionId": notice.mission_id,
                "message": notice.message,
            });
            if notice.level == "info" || notice.level == "warning" {
                said["level"] = serde_json::json!(notice.level);
            }
            news.push((MISSION, said));
        }
    }
    if was.starting != now.starting {
        if let Some(was) = &was.starting {
            news.push((MISSION, serde_json::json!({ "kind": "relay-start-settled", "teammateId": was.teammate_id })));
        }
        if let Some(st) = &now.starting {
            news.push((
                MISSION,
                serde_json::json!({
                    "kind": "relay-starting",
                    "teammateId": st.teammate_id,
                    "name": st.name,
                    "answering": st.answering,
                    "hop": st.hop,
                }),
            ));
        }
    }
    if was.appearance != now.appearance && let Some(appearance)=now.appearance {
        news.push(("appearance:changed", appearance_json(appearance)));
    }
    if was.update != now.update {
        news.push(("app:update-state", app_update_json(&now.update)));
    }
    if was.pr_news != now.pr_news
        && let Some(n) = &now.pr_news
    {
        news.push((
            "folder:pull-request-news",
            serde_json::json!({ "number": n.number, "url": n.url, "said": n.said, "needsWork": n.needs_work }),
        ));
    }
    if was.scout != now.scout
        && let Some(st) = &now.scout
    {
        #[cfg(test)]
        crate::desk_reads::count_json_build();
        news.push(("scout:changed", st.to_json()));
    }
    if was.scout_away!=now.scout_away&&let Some(status)=&now.scout_away{
        news.push(("scout:away-changed",status.to_public_json()));
    }
    news
}

/// THE ONE PLACE A BROWSER HOLDING THE WINDOW HEARS WHAT THE WINDOW HEARS (index.ts:627 `mirrorToDesk`, which wraps
/// `webContents.send`). This window is not sent messages; it reads the engine and its own state each poll, so what
/// changed since the last poll is what Electron would have sent. Called at the end of every `poll` (main.rs). Nothing
/// is told or read afresh from the engine while no browser holds the window. Paired readers can still ask for the
/// last finished public receipt without taking the cover. A browser just given the window asks for its waiting cards
/// itself (`replay`). `DeskHost::mirror` tells only channels `isDeskEvent` allows.
pub(crate) fn mirror_desk(s: &mut State) {
    let Some(host) = s.phone_anywhere_link.desk.clone() else {
        return;
    };
    publish_desk_view(s);
    crate::desk_reads::publish(s,&s.phone_anywhere_link.desk_reads);
    desk_voice_calls::publish(s,&s.phone_anywhere_link.desk_talk);
    crate::desk_team_actions::publish(s,&s.phone_anywhere_link.desk_team_actions);
    crate::desk_folder_switch::publish(s,&s.phone_anywhere_link.desk_folder_switch);
    crate::desk_routines::publish(s,&s.phone_anywhere_link.desk_routines,s.phone_anywhere_link.waker.clone());
    let Some(device) = host.active() else {
        s.phone_anywhere_link.desk_mirror = DeskMirror::default();
        return;
    };
    let now = desk_heard(s);
    let mirror = &mut s.phone_anywhere_link.desk_mirror;
    let news = if mirror.for_device.as_deref() == Some(device.as_str()) {
        desk_news(&mirror.heard, &now)
    } else {
        Vec::new()
    };
    *mirror = DeskMirror { for_device: Some(device), heard: now };
    if news.is_empty() {
        return;
    }
    for (channel, arg) in &news {
        host.mirror(channel, &[DeskValue::Json(arg.clone())]);
    }
    host.flush();
}

/// The settings read back from the file: what the window models, and the file's own words for the rest.
pub(super) type DeskSettings = (locust_core::workspace_settings::WorkspaceSettings, serde_json::Value);

pub(super) fn take_desk_settings(s: &mut State) -> Option<DeskSettings> {
    // A browser writer holds this slot through its checked disk write.
    // A busy slot is not an empty receipt; the writer wakes us on release.
    // Explicit in-memory Mutex, not a file lock (the file-lock scan
    // must not mistake the receipt slot for an OS lease).
    match std::sync::Mutex::try_lock(&s.phone_anywhere_link.desk_settings) {
        Ok(mut pending) => pending.take(),
        Err(std::sync::TryLockError::Poisoned(error)) => error.into_inner().take(),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

/// index.ts WORKSPACE_SETTINGS_CHANGE_CHANNEL: a paired browser changes only the settings that grant nothing, whatever
/// else it names: no change of its turns on Auto, relay or connector access.
fn desk_change_settings(store: locust_core::store::Store, pending: Arc<Mutex<Option<DeskSettings>>>, waker: Option<Waker>) -> DeskHandler {
    Arc::new(move |_, args| {
        use locust_core::workspace_settings::{settings_change_kept, write_settings_read_back};
        let change = match args.first() {
            Some(DeskValue::Json(value)) => settings_change_kept(value),
            _ => serde_json::json!({}),
        };
        // Held across the write, so two changes reach the window in the order the file took them.
        let mut pending = pending.lock().unwrap_or_else(|e| e.into_inner());
        let read_back = write_settings_read_back(&store, &change)?;
        let mut answer = read_back.1.clone();
        *pending = Some(read_back);
        drop(pending);
        // What each folder checks stays on the computer (index.ts forThisFolder).
        if let Some(answer) = answer.as_object_mut() {
            answer.remove("checkCommands");
            answer.remove("checkFixes");
        }
        if let Some(waker) = &waker {
            waker();
        }
        Ok(DeskValue::Json(answer))
    })
}

/// The desk's holding page owns one transient event subscription. Starting
/// it waits for the private feed's handshake on the existing Take call,
/// before that page can ask for history; taking Locust back only drops a
/// handle. No window-thread wait and no lock held through connection setup.
fn desk_live_changed(
    host: Arc<Mutex<Weak<DeskHost>>>,
    shared: crate::desk_reads::Shared,
    store: Option<locust_core::store::Store>,
) -> Arc<dyn Fn(Option<&str>)+Send+Sync> {
    let watch:Arc<Mutex<(u64,Option<locust_core::desk_live::Watch>)>>=Arc::new(Mutex::new((0,None)));
    Arc::new(move|next|{
        let Some(host)=host.lock().unwrap_or_else(|e|e.into_inner()).upgrade() else{return;};
        let (active,epoch)=host.live_epoch();
        if active.as_deref()!=next{return;}
        // The callback can arrive late behind a Take-back or another Take.
        // Mark the new epoch before dropping the previous subscription.
        let old={
            let mut held=watch.lock().unwrap_or_else(|e|e.into_inner());
            if held.0>=epoch{return;}
            held.0=epoch;
            held.1.take()
        };
        drop(old);
        let (Some(device),Some(store))=(active,store.as_ref()) else{return;};
        // The constructor may have captured the store before the data
        // look published its first receipt. Subscribe now; the delivery
        // below and history reads both require the finished scope.
        let weak=Arc::downgrade(&host);
        let scope=shared.clone();
        let retained=store.clone();
        let receiver=device.clone();
        let send=match DeskHost::sender(&host) {
            Ok(send)=>send,
            Err(_)=>{host.mirror_persisted_event(&device,epoch,None);return;}
        };
        let deliver=Arc::new(move|update|{
            if let Some(host)=weak.upgrade().filter(|_|crate::desk_reads::still_owns(&scope,&retained)){
                host.mirror_persisted_event(&receiver,epoch,update);
                send();
            }
        });
        match locust_core::desk_live::watch(store.root(),locust_core::engine_api::shared(),deliver) {
            Ok(next_watch)=>{
                let mut held=watch.lock().unwrap_or_else(|e|e.into_inner());
                if held.0==epoch {held.1=Some(next_watch);}
            }
            Err(_)=>host.mirror_persisted_event(&device,epoch,None),
        }
    })
}

/// The window's desk host (index.ts `createDeskHost`): told through whichever link is live, its cover drawn by this
/// window, its reads answered from what this window draws.
fn desk_host(s: &mut State, computer: Arc<dyn Fn() -> Option<String> + Send + Sync>) -> Arc<DeskHost> {
    if let Some(host) = &s.phone_anywhere_link.desk {
        return host.clone();
    }
    // A host opened by a press outside the data look needs its initial
    // view. When a saved link is restored *inside* a look, its first
    // completed receipt is published at that look's end instead.
    if !s.engine_presentation_poll {
        publish_desk_view(s);
        crate::desk_reads::publish(s,&s.phone_anywhere_link.desk_reads);
    desk_voice_calls::publish(s,&s.phone_anywhere_link.desk_talk);
    crate::desk_team_actions::publish(s,&s.phone_anywhere_link.desk_team_actions);
    crate::desk_folder_switch::publish(s,&s.phone_anywhere_link.desk_folder_switch);
    crate::desk_routines::publish(s,&s.phone_anywhere_link.desk_routines,s.phone_anywhere_link.waker.clone());
    }
    // The one voice typing owner of this window (main/index.ts:4792-4802): the browser records, this computer types.
    let typing = crate::voice_panel::host(s);
    let link = &s.phone_anywhere_link;
    let view = link.desk_view.clone();
    let mut handlers: std::collections::HashMap<String, DeskHandler> =
        DESK_DRAWN.iter().map(|&channel| (channel.to_owned(), drawn_read(view.clone(), channel))).collect();
    let appearance=drawn_read(view.clone(),APPEARANCE_GET);
    handlers.insert("reply:diagram".into(),Arc::new(move|event,args|{
        let dark=appearance(event,&[]).ok().and_then(|v|match v.to_json_lossy()["resolved"].as_str(){Some("dark")=>Some(true),Some("light")=>Some(false),_=>None});
        Ok(crate::diagram::browser_picture(args,dark))
    }));
    if let Some(store) = s.data.clone() {
        crate::desk_reads::register(&mut handlers,store.clone(),link.desk_reads.clone());
        crate::issue_list::register_desk_reads(s,&mut handlers,store.clone(),link.desk_reads.clone());
        crate::connectors_section::register_desk_read(s,&mut handlers,store.clone(),link.desk_reads.clone());
        crate::claude_app_card::register_desk_reads(&mut handlers,store.clone(),link.desk_reads.clone());
        crate::desk_reads::register_actions(&mut handlers,store.clone(),link.desk_reads.clone());
        crate::desk_reads::register_projects(&mut handlers,store.clone(),link.desk_reads.clone());
        crate::desk_reads::register_cloud_reads(&mut handlers,store.clone(),link.desk_reads.clone());
        crate::desk_reads::register_maker_cloud(s,&mut handlers,store.clone(),link.desk_reads.clone());
        crate::pull_request_chip::register_desk_watch(s,&mut handlers,store.clone(),link.desk_reads.clone(),link.waker.clone());
        crate::desk_folder_switch::register(&mut handlers,store.clone(),link.desk_folder_switch.clone(),link.waker.clone());
        crate::desk_conversations::register(&mut handlers,store.clone(),link.desk_reads.clone(),link.desk_conversations.clone(),link.waker.clone());
        crate::desk_team_ui::register(&mut handlers,store.clone(),link.desk_reads.clone(),link.desk_team.clone(),link.waker.clone());
        crate::desk_team_actions::register(&mut handlers,store.clone(),link.desk_reads.clone(),link.desk_team_actions.clone(),link.waker.clone());
        crate::desk_team_ui::register_extras(&mut handlers,store.clone(),link.desk_reads.clone(),link.desk_team.clone(),link.waker.clone());
        crate::desk_local_extras::register(&mut handlers,store.clone(),link.desk_reads.clone(),link.desk_local_extras.clone(),link.waker.clone());
        crate::desk_routines::register(&mut handlers,store.clone(),link.desk_reads.clone(),link.desk_routines.clone());
        desk_voice_calls::register(&mut handlers,store.clone(),link.desk_reads.clone(),link.desk_talk.clone());
        desk_window_calls::register(&mut handlers,store.clone(),link.desk_reads.clone(),link.desk_window_calls.clone(),link.waker.clone());
        handlers.insert("workspace-settings:change".to_owned(),
            desk_change_settings(store, link.desk_settings.clone(), link.waker.clone()));
    }
    let shared = link.shared.clone();
    let covers = link.desk_cover.clone();
    let waker = link.waker.clone();
    let live_owner=Arc::new(Mutex::new(Weak::<DeskHost>::new()));
    let live_changed=desk_live_changed(live_owner.clone(),link.desk_reads.clone(),s.data.clone());
    let typed = live_owner.clone();
    let host = DeskHost::new(DeskHostDeps {
        handlers: Arc::new(Mutex::new(handlers)),
        window: Arc::new(|| {
            let sender = DeskSender { id: 1, main_frame_id: 1, process_id: std::process::id(), destroyed: false };
            Some(DeskWindow { destroyed: false, web_contents: sender })
        }),
        tell: Arc::new(move |device, items| {
            let items: Vec<serde_json::Value> = items.iter().map(desk_tell_json).collect();
            shared.live().is_some_and(|live| live.tell_desk(device, &items))
        }),
        cover: Arc::new(move |on| {
            covers.lock().unwrap_or_else(|e| e.into_inner()).push(on);
            if let Some(w) = &waker {
                w();
            }
        }),
        hello: Arc::new(move || {
            let resolved = view
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .and_then(|v| v.answers.get(&snapshot_key(APPEARANCE_GET, &[])))
                .and_then(|kept| kept.value["resolved"].as_str().map(str::to_owned))
                .ok_or_else(|| "The computer's appearance is not known yet.".to_owned())?;
            Ok(DeskHelloInfo {
                version: env!("CARGO_PKG_VERSION").to_owned(),
                computer: computer().unwrap_or_default(),
                theme: resolved,
            })
        }),
        waiting: Arc::new(|| locust_core::engine_api::api().waiting().iter().map(waiting_card).collect()),
        changed: Some(live_changed),
    });
    let host = Arc::new(match typing {
        // On the typing worker's own thread, once its words are in the queue.
        Some(voice) => host.with_voice(voice, Arc::new(move || {
            let host = typed.lock().unwrap_or_else(|e| e.into_inner()).upgrade();
            if let Some(host) = host { host.flush(); }
        })),
        None => host,
    });
    *live_owner.lock().unwrap_or_else(|e|e.into_inner())=Arc::downgrade(&host);
    let back = host.clone();
    s.elsewhere_cover.on_take_back = Some(Arc::new(move || {
        back.take_back();
        back.flush();
    }));
    s.phone_anywhere_link.desk = Some(host.clone());
    host
}

/// The desk cover goes up or down. The public receipt waits until the
/// whole data look has finished (mirror_desk), not this middle of it.
fn poll_desk(s: &mut State) -> bool {
    let calls=s.phone_anywhere_link.desk_window_calls.clone();
    let changed=desk_window_calls::poll(s,&calls);
    let notices=s.phone_anywhere_link.desk_conversations.clone();
    let changed=changed|crate::desk_conversations::poll(s,&notices);
    let team=s.phone_anywhere_link.desk_team.clone();
    let changed=changed|crate::desk_team_ui::poll(s,&team);
    let actions=s.phone_anywhere_link.desk_team_actions.clone();
    let changed=changed|crate::desk_team_actions::poll(s,&actions);
    let local=s.phone_anywhere_link.desk_local_extras.clone();
    let changed=changed|crate::desk_local_extras::poll(s,&local);
    let turns: Vec<bool> = std::mem::take(&mut *s.phone_anywhere_link.desk_cover.lock().unwrap_or_else(|e| e.into_inner()));
    let Some(&covered) = turns.last() else {
        return changed;
    };
    let active = s.phone_anywhere_link.desk.as_ref().and_then(|host| host.active());
    let device = active.and_then(|id| {
        s.phone_anywhere.as_ref().and_then(|a| a.devices.iter().find(|d| d.id == id).map(|d| d.name.clone()))
    });
    crate::elsewhere_cover::apply_cover(s, covered, device);
    true
}

/// A weak reference to the existing line, not a second phone room or connection.
struct ScoutRelay(Weak<Mutex<Option<PhoneAnywhere>>>);

impl ScoutRelay {
    fn live(&self) -> Option<PhoneAnywhere> {
        self.0.upgrade()?.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl ScoutAwayRelay for ScoutRelay {
    fn room(&self) -> Option<(String, String)> { self.live()?.room() }
    fn connected(&self) -> bool { self.live().is_some_and(|line| line.away_ready()) }
    fn away_open(&self, hash: &str) -> bool { self.live().is_some_and(|line| line.away_open(hash)) }
    fn away_close(&self) -> bool { self.live().is_some_and(|line| line.away_close()) }
    fn keep_away_alerts(&self) -> bool { self.live().is_some_and(|line| line.keep_away_alerts()) }
    fn post(&self, n: &str, c: &str) -> bool { self.live().is_some_and(|line| line.post(n, c)) }
    fn letters(&self, after: Option<&str>) -> Option<LettersPage> { self.live()?.letters(after) }
}

struct ScoutAwayCallbacks {
    away: Arc<ScoutAway>,
    pending: Arc<AtomicBool>,
    relay: ScoutRelay,
    waker: Option<Waker>,
}
impl AwayCallbacks for ScoutAwayCallbacks {
    fn for_phone(&self) -> Option<AwayForPhone> {
        let (_, room) = self.relay.room()?;
        self.away.for_phone_in_room(&room)
    }
    fn refresh(&self) {
        // The receiver must keep running to answer the paging request made by the worker.
        self.pending.store(true, Ordering::Release);
        if let Some(wake) = &self.waker { wake(); }
    }
    fn letter(&self, letter: RelayLetter) {
        if letter.from == "away" { self.refresh(); }
    }
}

/// Explicit args and supplied stdin only. Never echo CLI stderr: it may include secret material.
struct AwayGithub;
impl ScoutAwayGh for AwayGithub {
    fn run(&self, args: &[&str], cwd: &str, input: Option<&str>) -> Result<String, String> {
        use std::io::{Read, Write};
        use std::process::{Command, Stdio};
        if cfg!(test) {
            return Err("This test has no synthetic GitHub client.".into());
        }
        // Where GitHub sign-in finds it: an app opened from the Dock may not have it on its path.
        let mut command = Command::new(locust_core::github_account::real_gh_command());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = command
            .args(args)
            .current_dir(cwd)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped()).stderr(Stdio::null())
            .spawn().map_err(|_| "GitHub’s CLI could not start.".to_owned())?;
        if let Some((input, mut stdin)) = input.zip(child.stdin.take()) {
            let bytes = input.as_bytes().to_vec();
            std::thread::spawn(move || stdin.write_all(&bytes));
        }
        let stdout = child.stdout.take().expect("piped stdout");
        let reader = std::thread::spawn(move || {
            let mut output = Vec::new();
            stdout.take(4 * 1024 * 1024).read_to_end(&mut output).map(|_| output)
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => {
                    return reader.join().ok().and_then(Result::ok).and_then(|bytes| String::from_utf8(bytes).ok())
                        .ok_or_else(|| "GitHub’s reply could not be read.".into());
                }
                Ok(Some(_)) => return Err("GitHub did not complete the request.".into()),
                Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("GitHub did not answer in time.".into());
                }
            }
        }
    }
}

fn scout_away_policy() -> Option<String> {
    locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "phone")
}

fn scout_away_time_zone() -> String {
    #[cfg(windows)]
    return scout_away_time_zone_with(
        std::env::var("TZ").ok(),
        || iana_time_zone::get_timezone().ok(),
        || None,
        || None,
    );
    #[cfg(not(windows))]
    scout_away_time_zone_with(
        std::env::var("TZ").ok(),
        || None,
        || std::fs::read_to_string("/etc/timezone").ok(),
        || std::fs::read_link("/etc/localtime").ok(),
    )
}

// Separate reading the platform from choosing its identifier. No platform
// authority is necessary to exercise this selection with a held stand-in.
fn scout_away_time_zone_with(
    explicit: Option<String>,
    platform: impl FnOnce() -> Option<String>,
    timezone_file: impl FnOnce() -> Option<String>,
    localtime_link: impl FnOnce() -> Option<std::path::PathBuf>,
) -> String {
    fn zone(s: &str) -> Option<&str> {
        let s = s.trim();
        (!s.is_empty() && !s.starts_with('/') && s.len() <= 100
            && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"/_+-".contains(&c))).then_some(s)
    }
    if let Some(tz) = explicit.as_deref().and_then(zone) {
        return tz.to_owned();
    }
    // Windows returns an IANA identifier directly, not a registry display
    // name or an offset guessed to belong to a region. The remote workflow's
    // existing config permits at most 64 characters for this identifier.
    if let Some(tz) = platform().as_deref().and_then(zone).filter(|tz| tz.len() <= 64) {
        return tz.to_owned();
    }
    if let Some(tz) = timezone_file().as_deref().and_then(zone) {
        return tz.to_owned();
    }
    localtime_link().and_then(|p| {
        zone(p.to_str()?.split_once("zoneinfo/")?.1).map(str::to_owned)
    }).unwrap_or_else(|| "UTC".into())
}

fn ensure_scout_away(s: &mut State) -> Option<Arc<ScoutAway>> {
    if s.demo || scout_away_policy().is_some() { return None; }
    let root = s.data.as_ref()?.root().to_path_buf();
    if let Some(away)=s.phone_anywhere_link.away.as_ref().filter(|away|away.matches_file(&root.join(SCOUT_AWAY_FILE))){
        return Some(away.clone());
    }
    s.phone_anywhere_link.away=None;
    let host = crate::scout_cards::ensure_host(s)?;
    let weak_deps = Arc::downgrade(&host.deps);
    let relay = Arc::new(ScoutRelay(Arc::downgrade(&s.phone_anywhere_link.shared.live)));
    let gh: Arc<dyn ScoutAwayGh> = Arc::new(AwayGithub);
    #[cfg(test)]
    let gh = s.phone_anywhere_link.away_gh.clone().unwrap_or(gh);
    let away = Arc::new(ScoutAway::new(ScoutAwayDeps {
        file: root.join(SCOUT_AWAY_FILE),
        folder: Arc::new(move || {
            weak_deps.upgrade()?.workspace_folder()?.to_str().map(str::to_owned)
        }),
        gh,
        relay: Arc::new(move || Some(relay.clone())),
        script: Arc::new(|| locust_core::scout_away::PACKAGED_AWAY_SCRIPT.to_owned()),
        tz: Arc::new(scout_away_time_zone),
        now: Arc::new(chrono::Utc::now),
    }).with_scout(&host.scout));
    host.scout.connect_away(&away);
    s.phone_anywhere_link.away = Some(away.clone());
    Some(away)
}

pub(super) fn scout_away_owner(s:&State)->Option<Arc<ScoutAway>>{
    let root=s.data.as_ref()?.root();
    s.phone_anywhere_link.away.as_ref().filter(|away|away.matches_file(&root.join(SCOUT_AWAY_FILE))).cloned()
}
pub(super) fn land_desk_away(s:&mut State,status:ScoutAwayStatus)->bool{
    if s.phone_anywhere_link.away_job.is_pending(){return false;}
    s.phone_anywhere_link.away_status=Some(status);
    true
}

pub(super) fn scout_away_view(s: &State) -> (Option<&ScoutAwayStatus>, bool) {
    (s.phone_anywhere_link.away_status.as_ref(), s.phone_anywhere_link.away_job.is_pending() || s.phone_anywhere_link.restore_unknown)
}

#[cfg(test)]
pub(super) fn set_scout_away_test_status(s: &mut State, status: ScoutAwayStatus) {
    s.phone_anywhere_link.away_status = Some(status);
}

pub(super) fn set_scout_away(s: &mut State, action: ScoutAwaySet) {
    if s.phone_anywhere_link.restore_unknown {
        s.scout.setting_message = Some(READ_FAILED.into());
        return;
    }
    if let Some(away) = ensure_scout_away(s) {
        s.phone_anywhere_link.away_job.request(action, move |action| {
            away.status_checked(false)?;
            let on = action == ScoutAwaySet::On;
            let status = away.set(action);
            if on && !matches!(&status, ScoutAwayStatus::Off { .. }) {
                away.leave_told();
            }
            Ok(status)
        });
    }
}

#[cfg(test)]
fn poll_scout_away(s: &mut State, phone_went_off: bool) -> bool {
    let now = s.frame_clock;
    poll_scout_away_at(s, phone_went_off, now, None)
}

fn phone_settings_showing(s: &State) -> bool {
    crate::pages::is(s, crate::pages::Page::Settings)
        && crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::App)
}

pub(super) fn away_mount_needed(s: &State) -> bool {
    phone_settings_showing(s) && !s.demo && s.data.is_some()
        && s.scout.state.as_ref().is_some_and(|state| state.settings.on)
        && !s.phone_anywhere_link.away_visible && !s.phone_anywhere_link.away_mount_wake
}

pub(super) fn arm_away_mount(s: &mut State, tx: &mut Tx) {
    if tx.shown() && away_mount_needed(s) {
        s.phone_anywhere_link.away_mount_wake = true;
        tx.wake_after(Duration::ZERO);
    }
    tx.live_only();
}

fn poll_scout_away_at(s: &mut State, phone_went_off: bool, now: f64, tx: Option<&mut Tx>) -> bool {
    // Even the checked status refresh can finish cleanup for a closed PR.
    // Wait for a definite phone receipt before starting any such work.
    if s.phone_anywhere_link.restore_unknown {
        s.phone_anywhere_link.away_visible = false;
        s.phone_anywhere_link.away_check_at = None;
        return false;
    }
    let showing = phone_settings_showing(s) && tx.as_ref().is_none_or(|tx| tx.shown())
        && s.scout.state.as_ref().is_some_and(|state| state.settings.on);
    if !showing {
        s.phone_anywhere_link.away_visible = false;
        s.phone_anywhere_link.away_mount_wake = false;
        s.phone_anywhere_link.away_check_at = None;
    }
    if s.phone_anywhere_link.away.is_none() && !showing { return false; }
    let Some(away) = ensure_scout_away(s) else { return false };
    let link = &mut s.phone_anywhere_link;
    let result = link.away_job.take();
    let mut changed = false;
    if let Some(status) = result {
        changed = true;
        match status{Ok(status)=>link.away_status=Some(status),Err(why)=>s.scout.setting_message=Some(why)}
    }
    link.away_gone |= phone_went_off;
    if link.away_job.is_pending() { return changed; }
    if link.away_gone {
        link.away_gone = false;
        let marker = s.data.as_ref().map(|store| store.root().join(PHONE_ANYWHERE_FILE));
        #[cfg(test)]
        let marker_gate = link.away_marker_gate.clone();
        link.away_job.request(marker, move |marker| {
            #[cfg(test)]
            if let Some(gate) = marker_gate { gate(); }
            let room_gone = marker.is_some_and(|path| {
                std::fs::metadata(path).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            });
            away.status_checked(false)?;
            Ok(away.phone_gone(room_gone))
        });
        return true;
    }
    let refresh = link.away_pulse.swap(false, Ordering::AcqRel);
    // ScoutSetting.tsx:66–78: ask once when mounted, then every 20s only
    // while the first pull request, or an update, is awaiting a merge.
    let entered = showing && !link.away_visible;
    link.away_visible = showing;
    let waiting = showing && matches!(link.away_status,
        Some(ScoutAwayStatus::Waiting { .. } | ScoutAwayStatus::On { update: Some(_), .. }));
    let due = waiting && link.away_check_at.is_some_and(|at| at <= now);
    let check = entered || due;
    // Do not arm another check while the worker may return a merged answer.
    // Only a still-waiting answer owns the next 20-second look.
    if !waiting || refresh || check {
        link.away_check_at = None;
    } else if link.away_check_at.is_none() {
        link.away_check_at = Some(now + SCOUT_MERGE_CHECK_SECONDS);
        if let Some(tx) = tx { tx.wake_after(Duration::from_secs_f64(SCOUT_MERGE_CHECK_SECONDS)); }
    }
    if refresh || check {
        link.away_job.request((), move |()| {
            away.status_checked(false)?;
            if refresh { away.refresh(); }
            away.status_checked(check)
        });
        changed = true;
    }
    changed
}

/// Keep normal phone calls on the existing engine, and add the same Scout this window draws.
struct PhoneScoutCalls {
    engine: EnginePhoneCalls,
    scout: Option<Weak<locust_core::scout::Scout>>,
}

// Electron's phone route accepts card_ followed by 12 lowercase hex digits. Native's
// older IDs may be longer. Keep the stored ID and use a stable wire alias instead.
fn phone_scout_id(id: &str) -> String {
    if id.strip_prefix("card_").is_some_and(|tail| {
        tail.len() == 12 && tail.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) {
        return id.to_owned();
    }
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(id.as_bytes());
    let hex: String = digest[..6].iter().map(|b| format!("{b:02x}")).collect();
    format!("card_{hex}")
}

impl PhoneCalls for PhoneScoutCalls {
    fn state(&self) -> PhoneState {
        self.checked_state().unwrap_or_default()
    }

    fn checked_state(&self) -> Result<PhoneState, String> {
        let mut state = self.engine.checked_state()?;
        state.scout = self.scout.as_ref().and_then(Weak::upgrade).map(|scout| {
            let mut cards = phone_scout_cards(&scout.state().cards);
            for card in &mut cards { card.card_id = phone_scout_id(&card.card_id); }
            cards
        });
        Ok(state)
    }

    fn turns(&self, mission_id: &str) -> Option<Vec<PhoneTurn>> { self.engine.turns(mission_id) }

    fn checked_turns(&self, mission_id: &str) -> Result<Option<Vec<PhoneTurn>>, String> {
        self.engine.checked_turns(mission_id)
    }

    fn answer_card(&self, approval_id: &str, approve: bool) -> bool {
        self.engine.answer_card(approval_id, approve)
    }
    fn answer_card_checked(&self, approval_id: &str, approve: bool) -> Result<(), String> {
        self.engine.answer_card_checked(approval_id, approve)
    }

    fn send(&self, mission_id: &str, text: &str) -> PhoneSent { self.engine.send(mission_id, text) }

    fn dismiss_scout(&self, card_id: &str) -> Option<bool> {
        let scout = self.scout.as_ref().and_then(Weak::upgrade)?;
        let visible = phone_scout_cards(&scout.state().cards);
        let mut matching = visible.iter().filter(|card| phone_scout_id(&card.card_id) == card_id);
        match (matching.next(), matching.next()) {
            (Some(card), None) => Some(scout.dismiss_checked(&card.card_id, None).is_ok()),
            // No card, or an ambiguous alias: don't dismiss another card.
            _ => Some(false),
        }
    }
}

fn phone_calls_with_scout(
    s: &mut State,
    store: locust_core::store::Store,
    now: Arc<dyn Fn() -> i64 + Send + Sync>,
) -> Arc<PhoneScoutCalls> {
    let engine = Arc::new(NativePhoneEngine::new(store));
    let scout = crate::scout_cards::ensure_host(s).map(|host| Arc::downgrade(&host.scout));
    Arc::new(PhoneScoutCalls { engine: EnginePhoneCalls::new(engine, now), scout })
}

fn make_anywhere(s: &mut State) -> Option<PhoneAnywhere> {
    let store = s.data.clone().or_else(locust_core::native::store)?;
    let dir = store.root().to_path_buf();
    let now: Arc<dyn Fn() -> i64 + Send + Sync> = Arc::new(now_ms);
    let calls = phone_calls_with_scout(s, store, now.clone());
    // Written on a phone while this computer was off (0.837): sent now, through the phone's own path.
    let notes = Arc::new(PhoneNotes::new(calls.clone()));
    let (tx, rx) = std::sync::mpsc::channel::<(u64, PhoneAnywhereSettings)>();
    let waker = s.phone_anywhere_link.waker.clone();
    let revision = Arc::new(AtomicU64::new(0));
    s.phone_anywhere_link.push_revision = revision.clone();
    s.phone_anywhere_link.seen_push = 0;
    s.phone_anywhere_link.rx = Some(rx);
    let relay_override = s.phone_anywhere_link.relay_url.clone();
    let connect = s.phone_anywhere_link.connector.clone().unwrap_or_else(|| default_connector(&s.phone_anywhere_link));
    let github_user = Some(s.phone_anywhere_link.github_user.clone().unwrap_or_else(|| Arc::new(locust_core::phone_anywhere::github_user)));
    // Electron main/index.ts:10690,10938 both name os.hostname().
    // Use the existing OS reader rather than depending on the shell that
    // launched Locust. A Finder app need not inherit HOSTNAME.
    let computer_override = s.phone_anywhere_link.computer_name.clone();
    let host_name: fn() -> Option<String> = locust_core::build_info::host_name;
    #[cfg(test)]
    let host_name = s.phone_anywhere_link.host_name.unwrap_or(host_name);
    let computer: Arc<dyn Fn() -> Option<String> + Send + Sync> = Arc::new(move || {
        computer_override.clone().or_else(host_name)
    });
    let desk: Arc<dyn DeskCallbacks> = desk_host(s, computer.clone());
    Some(PhoneAnywhere::new(PhoneAnywhereOptions {
        directory: dir,
        calls,
        relay: Arc::new(move || relay_override.clone().unwrap_or_else(relay_url_from_env)),
        refusal: Some(Arc::new(|| {
            locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "phone")
        })),
        changed: Some(Arc::new(move |next| {
            let sequence = revision.fetch_add(1, Ordering::AcqRel) + 1;
            let _ = tx.send((sequence, next));
            if let Some(w) = &waker {
                w();
            }
        })),
        connect,
        now: Some(now),
        protect_file: None,
        retry_ms: None,
        away: ensure_scout_away(s).map(|away| Arc::new(ScoutAwayCallbacks {
            away,
            pending: s.phone_anywhere_link.away_pulse.clone(),
            relay: ScoutRelay(Arc::downgrade(&s.phone_anywhere_link.shared.live)),
            waker: s.phone_anywhere_link.waker.clone(),
        }) as Arc<dyn AwayCallbacks>),
        hooks: Some(Arc::new(SyncHooks(s.phone_anywhere_link.shared.hooks.clone()))),
        desk: Some(desk),
        notes: Some(notes),
        github_user,
        computer_name: Some(computer),
        mcp: Some(Arc::new(ServeMcp(s.phone_anywhere_link.shared.mcp.clone()))),
    }))
}

// The existence check itself reads JSON. Do not perform it on the first
// frame. Keep the usual one link, but construct its window callbacks only
// after the probe confirms there is a room to restore.
fn start_saved(s: &mut State) {
    if s.phone_anywhere_link.started || s.demo || s.phone_anywhere_link.phone_busy() {
        return;
    }
    probe_saved(s);
}

fn probe_saved(s: &mut State) {
    if s.phone_anywhere_link.phone_busy() { return; }
    let Some(store) = s.data.clone() else { return; };
    s.phone_anywhere_link.started = true;
    s.phone_anywhere_link.restore_unknown = true;
    start_phone_job(s, true, move |_| PhoneWorkReply {
        probe: Some(RestoreProbe {
            saved: locust_core::phone_anywhere::probe_saved_phone(&store),
            away_saved: store.root().join(SCOUT_AWAY_FILE).is_file(),
        }),
        ..PhoneWorkReply::default()
    });
}

fn restore_refused(s: &mut State) {
    s.phone_anywhere_link.restore_unknown = true;
    s.phone_anywhere_link.restore_damage = None;
    s.phone_anywhere = None;
    s.phone_anywhere_link.settings_failure = Some(READ_FAILED);
}

fn restore_damaged(s: &mut State, damaged: DamagedPhone, failure: Option<&'static str>) {
    s.phone_anywhere_link.restore_unknown = true;
    s.phone_anywhere_link.restore_damage = Some(damaged);
    s.phone_anywhere_link.settings_failure = failure;
    s.phone_anywhere = None;
    s.phone_picked_wifi = false;
}

fn restore_probed(s: &mut State, probe: RestoreProbe) {
    match probe.saved {
        SavedPhoneReceipt::Absent => {
            s.phone_anywhere_link.restore_unknown = false;
            s.phone_anywhere_link.restore_damage = None;
            s.phone_anywhere_link.settings_failure = None;
            s.phone_anywhere_link.away_gone |= probe.away_saved;
            s.phone_anywhere = Some(disabled_anywhere());
            return;
        }
        SavedPhoneReceipt::Unknown => {
            restore_refused(s);
            return;
        }
        SavedPhoneReceipt::Damaged(damaged) => {
            restore_damaged(s, damaged, None);
            return;
        }
        SavedPhoneReceipt::Present => s.phone_anywhere_link.restore_damage = None,
    }
    let Some(store) = s.data.clone() else { restore_refused(s); return; };
    let Some(pa) = make_anywhere(s) else {
        restore_refused(s);
        return;
    };
    // Publish before connect, as before, so routine links receive the first
    // successful handshake. Retain its identity until its own load answers.
    s.phone_anywhere_link.set_live(Some(pa.clone()));
    let revision = s.phone_anywhere_link.push_revision.clone();
    start_phone_job(s, true, move |cancelled| {
        if cancelled.load(Ordering::Acquire) { return PhoneWorkReply::default(); }
        let was_closing = match pa.load_saved_checked(&store) {
            Ok((_, closing)) => closing,
            Err(problem) => {
                // A second read can find a changed file. Only successfully
                // read damaged contents authorize the recovery choice.
                pa.dispose();
                let damaged = match problem { SavedPhoneReceipt::Damaged(d) => Some(d), _ => None };
                return PhoneWorkReply { discard_live: true, damaged,
                    failure: damaged.is_none().then_some(READ_FAILED), ..PhoneWorkReply::default() };
            }
        };
        let floor = revision.load(Ordering::Acquire);
        let next = pa.settings();
        // A successfully loaded Closing room may already have been reset.
        // Its actual admitted receipt, not the empty snapshot, proves Off.
        let discard = was_closing && !next.enabled && !pa.closing();
        if discard { pa.dispose(); }
        PhoneWorkReply {
            settings: Some(next),
            discard_live: discard,
            away_gone: was_closing && probe.away_saved,
            push_floor: (!discard).then_some(floor),
            ..PhoneWorkReply::default()
        }
    });
}

/// Registers the window waker and restores a saved "From anywhere" link if it was left on.
pub(crate) fn setup(s: &mut State, waker: Waker) {
    s.phone_anywhere_link.away_job.set_waker(waker.clone());
    if let Some(job) = &s.phone_anywhere_link.phone_job {
        job.answer.set_waker(waker.clone());
    }
    s.phone_anywhere_link.waker = Some(waker);
    start_saved(s);
}

/// Drains settings pushed by the live `PhoneAnywhere` into `s.phone_anywhere`.
#[cfg(test)]
fn poll(s: &mut State) -> bool {
    let now = s.frame_clock;
    poll_at(s, now, None)
}

pub(crate) fn poll_window(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    poll_at(s, now, Some(tx))
}

fn poll_at(s: &mut State, now: f64, mut tx: Option<&mut Tx>) -> bool {
    let before = s.phone_anywhere.clone();
    if !s.phone_anywhere_link.started {
        start_saved(s);
    }
    let mut reply = s.phone_anywhere_link.phone_job.as_ref().and_then(|job| job.answer.take());
    // The display keeps its last completed mode until the mode/restore
    // operation has answered. Drain the existing receiver then; discard
    // delayed older pushes, and retain the same link's newer notification.
    if reply.is_some() || !s.phone_anywhere_link.phone_job.as_ref().is_some_and(|job| job.hold_updates) {
        let current_reply = s.phone_anywhere_link.phone_job.as_ref().is_some_and(|job|
            job.generation == s.phone_anywhere_link.live_generation && !job.cancelled.load(Ordering::Acquire));
        let floor = reply.as_ref().filter(|_| current_reply).and_then(|reply| reply.push_floor);
        if let Some(floor) = floor {
            s.phone_anywhere_link.seen_push = s.phone_anywhere_link.seen_push.max(floor);
        }
        let mut latest = None;
        if let Some(rx) = &s.phone_anywhere_link.rx {
            while let Ok((sequence, next)) = rx.try_recv() {
                if sequence > s.phone_anywhere_link.seen_push {
                    s.phone_anywhere_link.seen_push = sequence;
                    latest = Some(next);
                }
            }
        }
        if let Some(next) = latest {
            if let Some(reply) = reply.as_mut().filter(|_| floor.is_some()) {
                reply.settings = Some(next);
            } else {
                // The answer to a pairing or a phone's removal was read before this news: only its own words are kept.
                // Turning off is another matter, where news sent before it must not turn the link on again.
                let changes_mode = s.phone_anywhere_link.phone_job.as_ref().is_some_and(|job| job.hold_updates);
                if !changes_mode && let Some(settings) = reply.as_mut().and_then(|reply| reply.settings.as_mut()) {
                    let said = settings.message.take();
                    *settings = next.clone();
                    if settings.message.is_none() { settings.message = said; }
                }
                s.phone_anywhere = Some(next);
            }
        }
    }
    let phone_answer = reply.is_some_and(|reply| poll_phone_work(s, reply));
    poll_phone_alerts(s);
    let covered = poll_desk(s);
    let folder_switch=s.phone_anywhere_link.desk_folder_switch.clone();
    let switched=tx.as_deref_mut().is_some_and(|tx|crate::desk_folder_switch::poll(s,&folder_switch,tx));
    let phone_went_off = before.as_ref().is_some_and(|phone| phone.enabled)
        && s.phone_anywhere.as_ref().is_some_and(|phone| !phone.enabled);
    let away = poll_scout_away_at(s, phone_went_off, now, tx.as_deref_mut());
    let clocks = tx.is_some_and(|tx| poll_link_clocks(s, now, tx));
    s.phone_anywhere != before || phone_answer || covered || switched || away || clocks
}

/// The existing presentation revision asks for an alert receipt only when
/// the recipient, policy or alerts revision changed; no new polling clock.
/// One link lease and one worker. A replaced link cannot receive a delayed
/// receipt. The actual phone transport, including encryption and offline
/// device checks, stays PhoneAnywhere::alert.
#[derive(Default)]
struct PhoneAlertLane {
    epoch: Arc<AtomicU64>,
    root: Option<std::path::PathBuf>,
    lease: Option<Arc<locust_core::phone_alert_owner::Recipient>>,
    retired: Vec<Arc<locust_core::phone_alert_owner::Recipient>>,
    requested: Option<(u64,u64,bool,bool)>,
    job: Option<rune::Latest<Option<Arc<locust_core::phone_alert_owner::Recipient>>>>,
    #[cfg(test)]
    test_receipt: Option<Arc<dyn Fn(&str,bool)->Result<Vec<locust_core::phone_alert_owner::Delivery>,String>+Send+Sync>>,
    #[cfg(test)]
    test_revision: Option<u64>,
}

fn poll_phone_alerts(s:&mut State){
    use locust_core::phone_alert_owner::Recipient;
    #[cfg(test)]
    if s.phone_anywhere_link.alert_lane.test_receipt.is_none(){return;}
    if s.engine!=Some(Kind::Native)||s.demo&&!cfg!(test) {return;}
    let root=s.data.as_ref().map(|store|store.root().to_path_buf());
    let presentation=crate::read_engine_presentation(s).map(|p|p.chat_changes);
    #[cfg(test)]
    let presentation=s.phone_anywhere_link.alert_lane.test_revision.or(presentation);
    let Some(revision)=presentation else{return;};
    let Some(settings)=s.phone_anywhere.as_ref() else{return;};
    let live=s.phone_anywhere_link.shared.live().filter(|line|root.as_ref().is_some_and(|r|line.belongs_to_profile(r)));
    let enabled=settings.enabled&&live.is_some();
    let night=settings.night_approvals;
    let lane=&mut s.phone_anywhere_link.alert_lane;
    if lane.root!=root{
        lane.epoch.fetch_add(1,Ordering::AcqRel);
        lane.root=root.clone();
        if let Some(lease)=lane.lease.take(){lane.retired.push(lease);}
        lane.requested=None;
    }
    if let Some(job)=&lane.job{
        if job.is_pending(){return;}
        let answer=job.take().flatten();
        lane.job=None;
        if lane.requested.as_ref().is_some_and(|(epoch,_,_,_)|*epoch==lane.epoch.load(Ordering::Acquire)){
            lane.lease=answer;
        }else if let Some(lease)=answer {lane.retired.push(lease);}
    }
    let epoch=lane.epoch.load(Ordering::Acquire);
    // A different live link needs its own lease receipt, even in the same
    // profile. Off can retire the old receipt without delivering any alerts.
    if enabled && lane.requested.as_ref().is_some_and(|(old,_,_,_)|*old!=epoch) {
        if let Some(lease)=lane.lease.take(){lane.retired.push(lease);}
    }
    let request=(epoch,revision,enabled,night);
    if lane.requested==Some(request){return;}
    lane.requested=Some(request);
    // An off link with no previously offered lease has no phone to alert.
    if !enabled&&lane.lease.is_none()&&lane.retired.is_empty(){return;}
    let Some(root)=root else{return;};
    let before=lane.lease.take();
    let retired=std::mem::take(&mut lane.retired);
    let still=lane.epoch.clone();
    let job=rune::Latest::default().own_workers();
    if let Some(wake)=s.phone_anywhere_link.waker.clone(){job.set_waker(wake);}
    #[cfg(test)]
    let test=lane.test_receipt.clone();
    job.request((),move|()|{
        #[cfg(test)]
        let retire=|_:&str|{};
        #[cfg(not(test))]
        let retire=|token:&str|locust_core::engine_api::api().phone_alert_retire(token);
        for lease in retired{retire(lease.token());}
        if !enabled{
            if let Some(lease)=before {retire(lease.token());}
            return None;
        }
        let lease=before.or_else(||Recipient::acquire(&root).ok().map(Arc::new))?;
        if still.load(Ordering::Acquire)!=epoch{retire(lease.token());return None;}
        // The engine consumes these once. If the response is unknown, do
        // not request it again; a later revision may have *new* alerts.
        #[cfg(test)]
        let answer=test.as_ref().map_or_else(||Err("No test alert receipt.".into()),|read|read(lease.token(),enabled&&night));
        #[cfg(not(test))]
        let answer=locust_core::engine_api::api().phone_alert_receipt(lease.token(),enabled&&night);
        if let Ok(deliveries)=answer{
            if enabled&&let Some(live)=live {
                for delivery in deliveries {
                    if still.load(Ordering::Acquire)!=epoch {break;}
                    if delivery.recipient==lease.token() {let _=live.alert(&delivery.alert());}
                }
            }
        }
        if still.load(Ordering::Acquire)!=epoch{retire(lease.token());return None;}
        Some(lease)
    });
    lane.job=Some(job);
}

// A timer belongs to a mounted General page, not the background phone link.
// A hidden page leaves the link and the Scout event receiver running, but
// does not renew a code or wake the window simply to erase a copied label.
fn poll_link_clocks(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let enabled = tx.shown() && phone_settings_showing(s)
        && locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "phone").is_none()
        && s.phone_anywhere.as_ref().is_some_and(|a| a.enabled);
    let link = &mut s.phone_anywhere_link;
    let was_copied = link.copied_link.is_some();
    if !enabled {
        link.copied_link = None;
        link.pairing_clock = None;
        link.pairing_mount_wake = false;
        link.pairing_asked = false;
        return was_copied;
    }
    let anywhere = s.phone_anywhere.as_ref().expect("enabled anywhere");
    if let Some(copy) = &mut link.copied_link {
        if copy.visit != s.page_visit || anywhere.code.as_ref().is_none_or(|code| code.url != copy.url)
            || copy.until.is_some_and(|until| now >= until)
        {
            link.copied_link = None;
        } else if copy.until.is_none() {
            copy.until = Some(now + PHONE_COPIED_SECONDS);
            tx.wake_after(Duration::from_secs_f64(PHONE_COPIED_SECONDS));
        }
    }
    let copied_changed = was_copied && link.copied_link.is_none();
    // Synthetic Settings fixtures and a failed host do not have a live
    // relay to renew. Never let a clock create one on its own.
    if link.live.is_none() {
        link.pairing_clock = None;
        return copied_changed;
    }
    let inputs = PairingInputs {
        until: anywhere.code.as_ref().map(|code| code.until.clone()),
        connected: anywhere.connected,
        devices: anywhere.devices.len(),
    };
    if link.pairing_clock.as_ref().is_none_or(|clock| clock.inputs != inputs) {
        let due = inputs.until.as_ref().map(|until| {
            let wall = now_ms();
            let expires = chrono::DateTime::parse_from_rfc3339(until).map_or(wall, |at| at.timestamp_millis());
            (expires.saturating_sub(wall)).max(1_000) as f64 / 1_000.0
        });
        if let Some(delay) = due {
            tx.wake_after(Duration::from_secs_f64(delay));
        }
        link.pairing_clock = Some(PairingClock { inputs, due: due.map(|delay| now + delay) });
    }
    // While another request is out nothing can be asked for: its answer wakes the window, and the code is renewed then.
    let busy = link.phone_busy();
    let clock = link.pairing_clock.as_mut().expect("clock for shown pairing code");
    let renew = if busy {
        false
    } else if clock.inputs.until.is_none() {
        if clock.inputs.devices == 0 && !link.pairing_asked {
            link.pairing_asked = true;
            true
        } else { false }
    } else if clock.due.is_some_and(|due| due <= now) {
        clock.due = None; // one attempt for these effect dependencies
        true
    } else { false };
    if renew {
        pair_phone(s);
        return true;
    }
    copied_changed
}

/// Drops the live `PhoneAnywhere` cleanly when the window closes or quits.
pub(crate) fn dispose(s: &mut State) {
    s.phone_anywhere_link.cancel_phone_job();
    if let Some(pa) = s.phone_anywhere_link.set_live(None) {
        pa.dispose();
    }
    s.phone_anywhere_link.rx = None;
}

fn current_mode(s: &State) -> PhoneMode {
    if s.phone_anywhere.as_ref().is_some_and(|a| a.enabled) {
        PhoneMode::Anywhere
    } else if s.settings_panel.phone.as_ref().is_some_and(|p| p.enabled) {
        PhoneMode::Wifi
    } else {
        PhoneMode::Off
    }
}

fn wifi_host(s: &State) -> Option<Arc<PhoneHost>> {
    #[cfg(test)]
    { s.phone_anywhere_link.wifi_host.clone() }
    #[cfg(not(test))]
    { let _ = s; HOST.get().cloned() }
}

fn wifi_refusal(s: &State) -> Option<&'static str> {
    #[cfg(test)]
    let available = s.phone_anywhere_link.wifi_platform_available.unwrap_or(true);
    #[cfg(not(test))]
    let available = { let _ = s; cfg!(unix) };
    locust_core::phone_server::wifi_platform_refusal(available)
}

fn set_mode(s: &mut State, mode: PhoneMode) {
    if s.phone_anywhere_link.phone_busy() || s.phone_anywhere_link.restore_unknown { return; }
    if mode == PhoneMode::Wifi && let Some(why) = wifi_refusal(s) {
        s.phone_anywhere_link.settings_failure = Some(why);
        return;
    }
    s.phone_anywhere_link.settings_failure = None;
    // Do not turn off Wi-Fi if the replacement cannot be opened at all.
    if mode == PhoneMode::Anywhere && s.phone_anywhere_link.live.is_none() {
        let Some(live) = make_anywhere(s) else {
            s.phone_anywhere_link.settings_failure = Some(CHANGE_FAILED);
            return;
        };
        s.phone_anywhere_link.set_live(Some(live));
    }
    let live = s.phone_anywhere_link.live.clone();
    let host = wifi_host(s);
    let wifi = s.settings_panel.phone.clone();
    let had_anywhere = s.phone_anywhere.is_some();
    let mcp = ServeMcp(s.phone_anywhere_link.shared.mcp.clone());
    let revision = s.phone_anywhere_link.push_revision.clone();
    if mode != PhoneMode::Anywhere {
        // Close authority is withdrawn before the reset is asked for. The
        // owned clone stays in State until that *same* link answers, so a
        // lost reset keeps its token and reconnect path, never a new room.
        *s.phone_anywhere_link.shared.live.lock().unwrap_or_else(|e| e.into_inner()) = None;
        s.phone_anywhere_link.alert_lane.epoch.fetch_add(1,Ordering::AcqRel);
    }
    start_phone_job(s, true, move |cancelled| {
        let mut reply = PhoneWorkReply::default();
        if cancelled.load(Ordering::Acquire) { return reply; }
        // Electron main/index.ts:10715–10721 runs both changes in one host
        // request. An Anywhere link is withdrawn before Wi-Fi comes up. The
        // other way round Wi-Fi goes only once its replacement is on, or a
        // link that cannot open would leave a working phone with neither.
        if mode == PhoneMode::Anywhere {
            if let Some(pa) = live {
                let next = pa.set_enabled(true);
                reply.discard_live = !next.enabled && !pa.closing();
                if reply.discard_live {
                    pa.dispose();
                    reply.settings = Some(next);
                } else {
                    reply.push_floor = Some(revision.load(Ordering::Acquire));
                    reply.settings = Some(pa.settings());
                }
            }
            if reply.settings.as_ref().is_some_and(|next| next.enabled) {
                reply.wifi = host.map_or_else(
                    || wifi.map(|mut wifi| { wifi.enabled = false; wifi.url = None; wifi }),
                    |host| Some(host.set_enabled(false)));
            }
        } else {
            reply.away_gone = true;
            if let Some(pa) = live {
                let mut next = pa.set_enabled(false);
                mcp.follow(&next);
                reply.resume_shared_live = pa.closing();
                reply.discard_live = !reply.resume_shared_live;
                if reply.discard_live { pa.dispose(); }
                next.connected = false;
                reply.settings = Some(next);
            } else if had_anywhere {
                reply.settings = Some(disabled_anywhere());
            }
            reply.wifi = host.map_or_else(
                || wifi.map(|mut wifi| {
                    if mode == PhoneMode::Off { wifi.enabled = false; wifi.url = None; }
                    wifi
                }),
                |host| Some(host.set_enabled(mode == PhoneMode::Wifi)));
        }
        reply
    });
}

/// Opens the phone host once, on the native engine, as the person left it: listening again if it was on.
#[cfg(not(test))]
pub(crate) fn open() {
    use locust_core::phone_calls::{EnginePhoneCalls, NativePhoneEngine};
    use locust_core::phone_host::{PHONE_PORT, PhoneHostOptions, phone_addresses};
    use locust_core::phone_page::{PhonePageVia, phone_page};
    use locust_core::phone_server::{TcpPhoneListener, interfaces};
    use std::sync::Arc;

    if HOST.get().is_some() {
        return;
    }
    let Some(store) = locust_core::native::store() else {
        return;
    };
    let now: Arc<dyn Fn() -> i64 + Send + Sync> = Arc::new(now_ms);
    let engine = Arc::new(NativePhoneEngine::new(store.clone()));
    let host = PhoneHost::new(PhoneHostOptions {
        directory: store.root().to_path_buf(),
        page: Arc::new(|| phone_page(PhonePageVia::Lan, None)),
        calls: Arc::new(EnginePhoneCalls::new(engine, now.clone())),
        secrets: locust_core::own_models::secrets(),
        listener: Arc::new(TcpPhoneListener),
        refusal: Arc::new(|| {
            locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "phone")
                .or_else(|| locust_core::phone_server::wifi_platform_refusal(cfg!(unix)).map(str::to_owned))
        }),
        addresses: Arc::new(|| phone_addresses(&interfaces())),
        port: PHONE_PORT,
        now_ms: now,
    });
    if HOST.set(Arc::new(host)).is_ok()
        && let Some(why) = HOST.get().and_then(|host| host.load().message)
    {
        eprintln!("Locust's phone: {why}");
    }
}

/// Tests never open a listener.
#[cfg(test)]
pub(crate) fn open() {}

/// What Settings shows, read when it opens.
pub(crate) fn read(s: &mut State) {
    if s.phone_anywhere_link.phone_busy() {
        s.phone_anywhere_link.read_again = true;
        return;
    }
    // Do not infer Off from the absence of a live instance. A new Settings
    // visit can retry an unknown saved read once, off the window thread.
    if s.phone_anywhere_link.restore_unknown {
        probe_saved(s);
        return;
    }
    if !s.phone_anywhere_link.started && !s.demo && s.data.is_some() && s.phone_anywhere.is_none() {
        start_saved(s);
        if s.phone_anywhere_link.phone_busy() {
            s.phone_anywhere_link.read_again = true;
            return;
        }
    }
    let host = wifi_host(s);
    let live = s.phone_anywhere_link.live.clone();
    if host.is_none() && live.is_none() {
        if !s.demo && s.engine == Some(Kind::Native) && s.settings_panel.phone.is_none() {
            s.phone_anywhere_link.settings_failure = Some(READ_FAILED);
        }
        if s.phone_anywhere.is_none() && s.data.is_some() {
            s.phone_anywhere = Some(disabled_anywhere());
        }
        return;
    }
    let failure = if host.is_some() && s.phone_anywhere_link.settings_failure == Some(READ_FAILED) {
        None
    } else if host.is_none() && !s.demo && s.engine == Some(Kind::Native) && s.settings_panel.phone.is_none() {
        Some(READ_FAILED)
    } else { s.phone_anywhere_link.settings_failure };
    let off = s.phone_anywhere.is_none() && s.data.is_some();
    let revision = s.phone_anywhere_link.push_revision.clone();
    start_phone_job(s, false, move |_| {
        let wifi = host.map(|host| host.settings());
        let push_floor = live.as_ref().map(|_| revision.load(Ordering::Acquire));
        let settings = live.map(|pa| pa.settings()).or_else(|| off.then(disabled_anywhere));
        PhoneWorkReply { wifi, settings, failure, push_floor, ..PhoneWorkReply::default() }
    });
}

fn recover_damaged(s: &mut State, damaged: DamagedPhone) {
    if s.phone_anywhere_link.phone_busy() || s.phone_anywhere_link.restore_damage != Some(damaged)
        || locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "phone").is_some()
    { return; }
    let Some(store) = s.data.clone() else { return; };
    let Some(pa) = make_anywhere(s) else {
        s.phone_anywhere_link.settings_failure = Some(CHANGE_FAILED);
        return;
    };
    s.phone_anywhere_link.set_live(Some(pa.clone()));
    s.phone_anywhere_link.settings_failure = None;
    let host = wifi_host(s);
    let wifi = s.settings_panel.phone.clone();
    let revision = s.phone_anywhere_link.push_revision.clone();
    start_phone_job(s, true, move |cancelled| {
        if cancelled.load(Ordering::Acquire) { return PhoneWorkReply::default(); }
        if let Err(error) = locust_core::phone_anywhere::set_aside_damaged_phone(&store, damaged) {
            pa.dispose();
            let damaged = if error == PhoneArchiveError::Unchanged {
                match locust_core::phone_anywhere::probe_saved_phone(&store) {
                    SavedPhoneReceipt::Damaged(d) => Some(d), _ => None,
                }
            } else { None };
            let failure = if error == PhoneArchiveError::Unknown { DAMAGE_MOVE_UNKNOWN } else { DAMAGE_MOVE_FAILED };
            return PhoneWorkReply { discard_live: true, damaged, failure: Some(failure), ..PhoneWorkReply::default() };
        }
        // This is the ordinary new Anywhere link, after the old bytes have
        // been preserved. Do not stop Wi-Fi until the replacement is on.
        let next = pa.set_enabled(true);
        let discard = !next.enabled && !pa.closing();
        let mut reply = PhoneWorkReply { discard_live: discard,
            push_floor: (!discard).then(|| revision.load(Ordering::Acquire)),
            settings: Some(if discard { next } else { pa.settings() }), ..PhoneWorkReply::default() };
        if discard { pa.dispose(); }
        if reply.settings.as_ref().is_some_and(|next| next.enabled) {
            reply.wifi = host.map_or_else(|| wifi.map(|mut wifi| { wifi.enabled = false; wifi.url = None; wifi }),
                |host| Some(host.set_enabled(false)));
        }
        reply
    });
}

fn toggle(s: &mut State) {
    if s.phone_anywhere_link.phone_busy() { return; }
    if let Some(damaged) = s.phone_anywhere_link.restore_damage { recover_damaged(s, damaged); return; }
    let mode = current_mode(s);
    if mode != PhoneMode::Off {
        set_mode(s, PhoneMode::Off);
    } else if s.phone_picked_wifi {
        set_mode(s, PhoneMode::Wifi);
    } else {
        set_mode(s, PhoneMode::Anywhere);
    }
}

fn new_code(s: &mut State) {
    if s.phone_anywhere_link.phone_busy() { return; }
    if let Some(host) = wifi_host(s) {
        s.phone_anywhere_link.settings_failure = None;
        start_phone_job(s, true, move |cancelled| {
            if cancelled.load(Ordering::Acquire) { return PhoneWorkReply::default(); }
            PhoneWorkReply { wifi: Some(host.forget()), ..PhoneWorkReply::default() }
        });
    }
}

fn pick_way(s: &mut State, wifi: bool) {
    if s.phone_anywhere_link.phone_busy() || s.phone_anywhere_link.restore_unknown { return; }
    if wifi && let Some(why) = wifi_refusal(s) {
        s.phone_anywhere_link.settings_failure = Some(why);
        return;
    }
    let mode = current_mode(s);
    if mode == PhoneMode::Off {
        s.phone_picked_wifi = wifi;
        return;
    }
    let next = if wifi { PhoneMode::Wifi } else { PhoneMode::Anywhere };
    if mode != next {
        set_mode(s, next);
    }
}

fn with_phone_link(s: &mut State, work: impl FnOnce(&PhoneAnywhere) -> PhoneAnywhereSettings + Send + 'static) {
    if s.phone_anywhere_link.phone_busy() { return; }
    if locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "phone").is_some()
        || !s.phone_anywhere.as_ref().is_some_and(|phone| phone.enabled)
    {
        return;
    }
    // PhoneSettings.tsx:76–79,176–179,207 awaits these changes under the
    // same busy gate as pairing. Remove can wait for the relay's 10s reply;
    // even the local switches share that serial lock and save the pairing.
    request_phone_work(s, move |live, _| PhoneWorkReply::settings(work(&live)));
}

fn pair_phone(s: &mut State) {
    if !s.phone_anywhere.as_ref().is_some_and(|phone| phone.enabled) { return; }
    request_phone_work(s, |live, _| PhoneWorkReply::settings(live.new_code()));
}

fn remove_phone(s: &mut State, id: &str) {
    let id = id.to_owned();
    with_phone_link(s, move |live| live.remove(&id));
}

fn set_full_window(s: &mut State, id: &str) {
    let id = id.to_owned();
    with_phone_link(s, move |live| {
        let on = live.settings().devices.iter().any(|d| d.id == id && d.desk == Some(true));
        live.set_desk(&id, !on)
    });
}

fn set_night_approvals(s: &mut State) {
    with_phone_link(s, |live| live.set_night_approvals(!live.settings().night_approvals));
}

fn open_for_person(open: Option<&Arc<dyn Fn(&str) + Send + Sync>>, url: &str) {
    if let Some(open) = open {
        open(url);
        return;
    }
    if let Ok(pages) = std::env::var("LOCUST_SIGN_IN_PAGES")
        && !pages.is_empty()
    {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&pages) {
            let _ = writeln!(f, "{url}");
        }
        return;
    }
    if cfg!(test) || !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    let _ = locust_core::desktop_open::external(url, locust_core::desktop_open::Completion::Started);
}

// Keep the job alive across navigation: Electron's main process completes the
// request even if PhoneSettings unmounts, and the next mount reads its settings.
fn request_phone_work(
    s: &mut State,
    work: impl FnOnce(PhoneAnywhere, Arc<AtomicBool>) -> PhoneWorkReply + Send + 'static,
) {
    if s.phone_anywhere_link.phone_busy()
        || locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "phone").is_some()
    { return; }
    let Some(live) = s.phone_anywhere_link.live.clone() else {
        s.phone_anywhere_link.settings_failure = Some(CHANGE_FAILED);
        return;
    };
    s.phone_anywhere_link.settings_failure = None;
    let revision = s.phone_anywhere_link.push_revision.clone();
    start_phone_job(s, false, move |cancelled| {
        let mut reply = work(live.clone(), cancelled);
        if reply.settings.is_some() && !reply.discard_live {
            // Capture the floor before the last observation, as for a
            // mode change. A later push still wins over that observation.
            reply.push_floor = Some(revision.load(Ordering::Acquire));
            reply.settings = Some(live.settings());
        }
        reply
    });
}

// The LAN host has work even without an Anywhere room. Both roads use the
// same one owned worker/waker and the same receipt, never two busy flags.
fn start_phone_job(
    s: &mut State, hold_updates: bool,
    work: impl FnOnce(Arc<AtomicBool>) -> PhoneWorkReply + Send + 'static,
) {
    if s.phone_anywhere_link.phone_busy() { return; }
    let answer = rune::Latest::default().own_workers();
    if let Some(waker) = &s.phone_anywhere_link.waker { answer.set_waker(waker.clone()); }
    let cancelled = Arc::new(AtomicBool::new(false));
    let generation = s.phone_anywhere_link.live_generation;
    answer.request(cancelled.clone(), move |cancelled| {
        // A fault is an answer too, so it cannot leave PhoneSettings busy forever.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(cancelled)))
            .unwrap_or_else(|_| PhoneWorkReply { failure: Some(CHANGE_FAILED), ..PhoneWorkReply::default() })
    });
    s.phone_anywhere_link.phone_job = Some(PhoneJob { answer, cancelled, generation, hold_updates });
}

fn poll_phone_work(s: &mut State, reply: PhoneWorkReply) -> bool {
    let Some(job) = s.phone_anywhere_link.phone_job.take() else { return false };
    if job.cancelled.load(Ordering::Acquire) || job.generation != s.phone_anywhere_link.live_generation {
        return true;
    }
    if let Some(probe) = reply.probe {
        restore_probed(s, probe);
        if !s.phone_anywhere_link.phone_busy() && std::mem::take(&mut s.phone_anywhere_link.read_again)
            && phone_settings_showing(s)
        {
            read(s);
        }
        return true;
    }
    if reply.discard_live {
        // Any necessary disposal was done on the worker, not in this poll.
        s.phone_anywhere_link.set_live(None);
        s.phone_anywhere_link.rx = None;
    } else if reply.resume_shared_live {
        *s.phone_anywhere_link.shared.live.lock().unwrap_or_else(|e| e.into_inner()) = s.phone_anywhere_link.live.clone();
    }
    // Only the complete restore worker's actual phone snapshot settles the
    // read. An absent answer or panic keeps it unknown.
    let refused_restore = s.phone_anywhere_link.restore_unknown && reply.settings.is_none();
    if s.phone_anywhere_link.restore_unknown && reply.settings.is_some() {
        s.phone_anywhere_link.restore_unknown = false;
        s.phone_anywhere_link.restore_damage = None;
    }
    s.phone_anywhere_link.away_gone |= reply.away_gone;
    if let Some(mut settings) = reply.settings {
        if let Some(note) = reply.local_note { settings.message = Some(note); }
        s.phone_anywhere = Some(settings);
    }
    if let Some(wifi) = reply.wifi { s.settings_panel.phone = Some(wifi); }
    s.phone_anywhere_link.settings_failure = reply.failure;
    if refused_restore {
        if let Some(damaged) = reply.damaged { restore_damaged(s, damaged, reply.failure); }
        else {
            restore_refused(s);
            if matches!(reply.failure, Some(DAMAGE_MOVE_FAILED | DAMAGE_MOVE_UNKNOWN)) { s.phone_anywhere_link.settings_failure = reply.failure; }
        }
    }
    if std::mem::take(&mut s.phone_anywhere_link.read_again) && phone_settings_showing(s) {
        read(s);
    }
    true
}

fn wait_for_relay(pa: &PhoneAnywhere, cancelled: &AtomicBool) -> bool {
    let max_ms = if cfg!(test) { 500 } else { 15_000 };
    let step = std::time::Duration::from_millis(10);
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(max_ms);
    while std::time::Instant::now() < deadline {
        if cancelled.load(Ordering::Acquire) { return false; }
        if pa.connected() {
            return true;
        }
        std::thread::sleep(step);
    }
    !cancelled.load(Ordering::Acquire) && pa.connected()
}

/// "Open in your browser" (Electron `PHONE_OPEN_BROWSER_CHANNEL`, 0.838): turns on From anywhere if off,
/// waits for the relay, asks the live `PhoneAnywhere` for `desk_code`, and opens the link in the browser.
fn open_in_browser(s: &mut State) {
    if s.phone_anywhere_link.phone_busy() || s.phone_anywhere_link.restore_unknown
        || locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "phone").is_some()
    { return; }
    let already_anywhere = s.phone_anywhere.as_ref().is_some_and(|a| a.enabled);
    if !already_anywhere {
        if s.settings_panel.phone.as_ref().is_some_and(|p| p.enabled) {
            let mut next = s.phone_anywhere.clone().unwrap_or_else(disabled_anywhere);
            next.message = Some("Your phone reaches Locust only on this Wi-Fi now. Choose From anywhere first.".into());
            s.phone_anywhere = Some(next);
            return;
        }
        // The callbacks belong to this window. Construct them here, but enable,
        // persist, connect, wait for pair-open and launch the browser off-thread.
        if s.phone_anywhere_link.live.is_none() {
            let Some(pa) = make_anywhere(s) else {
                s.phone_anywhere_link.settings_failure = Some(CHANGE_FAILED);
                return;
            };
            s.phone_anywhere_link.set_live(Some(pa));
        }
    }
    let wifi = s.settings_panel.phone.clone();
    let host = wifi_host(s);
    let open = s.phone_anywhere_link.open_browser.clone();
    request_phone_work(s, move |pa, cancelled| {
        let mut reply = PhoneWorkReply::default();
        if !already_anywhere {
            if let Some(host) = host {
                reply.wifi = Some(host.set_enabled(false));
            } else {
                reply.wifi = wifi.map(|mut wifi| { wifi.enabled = false; wifi.url = None; wifi });
            }
            let next = pa.set_enabled(true);
            if !next.enabled && !pa.closing() {
                pa.dispose();
                reply.settings = Some(pa.settings());
                reply.discard_live = true;
                return reply;
            }
        }
        if !wait_for_relay(&pa, &cancelled) {
            reply.settings = Some(pa.settings());
            reply.local_note = Some("Locust could not reach its relay. Check this computer\u{2019}s connection, then try again.".into());
            return reply;
        }
        if let Some(url) = pa.desk_code() {
            if !cancelled.load(Ordering::Acquire) { open_for_person(open.as_ref(), &url); }
            reply.settings = Some(pa.settings());
        } else {
            reply.settings = Some(pa.settings());
            reply.local_note = Some("Locust\u{2019}s relay did not open a code for this browser. Try again in a moment.".into());
        }
        reply
    });
}

/// "Sign in with GitHub" (Electron `PHONE_GITHUB_IN_CHANNEL`, 0.838): asks the live `PhoneAnywhere` for
/// `github_link` and opens the link in the browser.
fn github_sign_in(s: &mut State) {
    let open = s.phone_anywhere_link.open_browser.clone();
    request_phone_work(s, move |pa, cancelled| {
        if let Some(url) = pa.github_link() {
            if !cancelled.load(Ordering::Acquire) { open_for_person(open.as_ref(), &url); }
        }
        PhoneWorkReply::settings(pa.settings())
    });
}

/// "Sign out of GitHub" (Electron `PHONE_GITHUB_OUT_CHANNEL`, 0.838): calls `github_sign_out` on the live `PhoneAnywhere`.
fn github_sign_out(s: &mut State) {
    request_phone_work(s, |pa, _| PhoneWorkReply::settings(pa.github_sign_out()));
}

/// The words under the heading, as PhoneSettings.tsx says them for Only on this Wi-Fi.
pub(crate) fn lede(phone: &PhoneSettings, managed: bool) -> &'static str {
    if managed || !phone.enabled {
        OFF
    } else if phone.url.is_none() {
        NO_NETWORK
    } else {
        ON
    }
}

/// When a phone was last there, in the words Settings uses elsewhere (PhoneSettings.tsx `deviceState`).
pub(crate) fn device_state(device: &PairedDeviceView, now: chrono::DateTime<chrono::Utc>) -> String {
    let seen = device
        .seen
        .as_deref()
        .and_then(|iso| locust_core::home_team_state::ago_label(iso, now));
    let when = if device.online {
        "Open now".to_owned()
    } else if let Some(ago) = seen {
        format!("Last open {ago}")
    } else {
        "Paired".to_owned()
    };
    let how = if device.github {
        format!("{when} \u{b7} signed in with GitHub")
    } else {
        when
    };
    if device.alerts {
        format!("{how} \u{b7} alerts on")
    } else {
        how
    }
}

fn qr(url: &str, label: &str, size: Option<f32>) -> Option<El> {
    let code = locust_core::qr::qr_code(url)?;
    let square = size.map_or(SQUARE, |px| px / (code.size + 8) as f32);
    let mut rows = col().fill(Color::WHITE).padding(4.0 * square).role("img").label(label.to_owned()).key("phone-code");
    if let Some(px) = size {
        rows = rows.w(px).h(px).radius(crate::look::shape::PHONE_SECTION_QR_PHONE_CODE).clip_rounded(crate::look::shape::PHONE_SECTION_QR_PHONE_CODE);
    }
    for r in 0..code.size {
        let mut line = row().h(square);
        let mut c = 0;
        while c < code.size {
            let dark = code.is_dark(r, c);
            let start = c;
            while c < code.size && code.is_dark(r, c) == dark {
                c += 1;
            }
            let run = row().w((c - start) as f32 * square).h(square);
            line = line.child(if dark { run.fill(Color::BLACK) } else { run });
        }
        rows = rows.child(line);
    }
    Some(rows)
}

/// PhoneSettings.tsx uses boxed controls rather than a 30-point .lc-button except for Remove.
/// shell.css:9095–9130,9149–9156.
pub(super) fn phone_boxed(l: &crate::look::controls::Look, words: &str, disabled: bool) -> El {
    let style = TextStyle { line_height: l.ty.control.size * 1.55, ..l.ty.control };
    let control = row().role("button").label(words.to_owned()).focusable(!disabled).disabled(disabled)
        .px(l.t.px("space-3")).py(l.t.px("space-2")).center_y().radius(l.t.px("radius-control"))
        .border(1.0, l.c(if disabled { "border-hairline" } else { "border-control" })).border_layout().fill(l.c("bg-control"))
        .focus_ring(2.0, 2.0, l.c("focus-ring"))
        .child(text(words.to_owned()).font(style).color(l.c(if disabled { "text-muted" } else { "text-secondary" })));
    if disabled { control } else { control.hover(l.c("hover-surface")).hover_border(l.c("border-hover")) }
}

// Both code routes use the same wrapping side seat (shell.css:24625).
fn pairing_side() -> El {
    col().key("phone-pair-side").grow(1.0).shrink().flex_basis(220.0).min_w(0.0).gap(8.0)
}

/// shell.css:24623–24625. The quiet zone is part of the 176px square, not added to it.
fn settings_qr(url: &str, label: &str) -> Option<El> {
    qr(url, label, Some(176.0))
}

// PhoneSettings.tsx:142–156: a successful copy acknowledges only the displayed pairing link.
fn pairing_copy_button(s: &State, l: &crate::look::controls::Look, link: String) -> El {
    let visit = s.page_visit;
    let same = move |s: &State, url: &str| phone_settings_showing(s) && s.page_visit == visit
        && s.phone_anywhere.as_ref().is_some_and(|a| a.enabled
            && a.code.as_ref().is_some_and(|code| code.url == url));
    let copied = s.phone_anywhere_link.copied_link.as_ref().is_some_and(|receipt| receipt.visit == visit && receipt.url == link);
    phone_boxed(l, if copied { "Copied" } else { "Copy the link" }, false).key("phone-copy")
        .on_press_tx(move |s: &mut State, tx| {
            if !same(s, &link) { return; }
            let url = link.clone();
            // Refused writes stay silent (PhoneSettings.tsx:146,155); do
            // not infer success from the old, identical clipboard text.
            tx.copy_with_status(link.clone(), move |s: &mut State, written, tx| {
                if written && same(s, &url) {
                    s.phone_anywhere_link.copied_link = Some(CopiedLink { visit, url, until: None });
                    tx.wake_after(Duration::ZERO);
                }
            });
        })
}

pub(crate) fn section(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let default_wifi = PhoneSettings { enabled: false, url: None, addresses: Vec::new(), message: None };
    let phone = s.settings_panel.phone.as_ref().unwrap_or(&default_wifi);
    let anywhere = s.phone_anywhere.as_ref();
    let managed = locust_core::org_policy::feature_refusal(Some(&locust_core::org_policy::current()), "phone").is_some();
    let mode = if anywhere.is_some_and(|a| a.enabled) {
        PhoneMode::Anywhere
    } else if phone.enabled {
        PhoneMode::Wifi
    } else {
        PhoneMode::Off
    };
    let damaged = s.phone_anywhere_link.restore_damage.is_some();
    let on = !managed && mode != PhoneMode::Off && !damaged;
    let shown = if damaged { PhoneMode::Anywhere } else if mode == PhoneMode::Off {
        if s.phone_picked_wifi { PhoneMode::Wifi } else { PhoneMode::Anywhere }
    } else {
        mode
    };
    let refused_restore = s.phone_anywhere_link.restore_unknown && !damaged
        && matches!(s.phone_anywhere_link.settings_failure, Some(READ_FAILED | DAMAGE_MOVE_FAILED | DAMAGE_MOVE_UNKNOWN));
    let lede_text = if damaged {
        DAMAGED_PHONE
    } else if refused_restore {
        READ_FAILED
    } else if !on {
        OFF
    } else if mode == PhoneMode::Anywhere {
        ON_ANYWHERE
    } else {
        lede(phone, managed)
    };
    let mut words = col().grow(1.0).shrink().min_w(0.0).gap(1.0)
        .child(text(HEADING).key("phone-heading").role("heading").level(2)
            .font(TextStyle { size: crate::look::type_::PHONE_SETTINGS_LABEL_PX, weight: 500.0, line_height: crate::look::type_::PHONE_SETTINGS_LABEL_PX * 1.55, ..l.ty.body })
            .color(l.c("text-primary")));
    if managed {
        words = words.child(note(&l, "Set by your organization").key("phone-managed"));
    }
    let lede = note(&l, lede_text).key("phone-lede");
    words = words.child(if refused_restore || damaged { lede.role("status") } else { lede });
    if let Some(message) = &phone.message
        && mode != PhoneMode::Anywhere
    {
        words = words.child(note(&l, message.clone()).key("phone-message").role("status"));
    }
    // Why From anywhere is not on, when it was asked for and did not start.
    if mode != PhoneMode::Anywhere
        && let Some(message) = anywhere.and_then(|anywhere| anywhere.message.as_ref())
        && phone.message.as_ref() != Some(message)
    {
        words = words.child(note(&l, message.clone()).key("phone-anywhere-message").role("status"));
    }
    if let Some(failure) = s.phone_anywhere_link.settings_failure
        && (!refused_restore || matches!(failure, DAMAGE_MOVE_FAILED | DAMAGE_MOVE_UNKNOWN)) {
        words = words.child(note(&l, failure).key("phone-error").role("status"));
    }

    let busy = s.phone_anywhere_link.phone_busy();
    let controls_ready = !busy && (damaged || (s.settings_panel.phone.is_some() && anywhere.is_some()
        && !s.phone_anywhere_link.restore_unknown));
    let mut switch = crate::look::controls::switch(&l, on, SWITCH_LABEL, managed || !controls_ready)
        .key("phone-switch");
    if !managed && controls_ready {
        switch = switch.on_press(toggle);
    }
    let way_button = |label: &str, key: &str, active: bool, wifi: bool| {
        let disabled = managed || busy || s.phone_anywhere_link.restore_unknown;
        let button = segmented_choice(&l, key, label, active).disabled(disabled).focusable(!disabled);
        if disabled { button } else { button.on_press(move |s: &mut State| pick_way(s, wifi)) }
    };
    let ways = segmented(&l, "phone-ways", "How your phone reaches Locust", [
        way_button("From anywhere", "phone-way-anywhere", shown == PhoneMode::Anywhere, false),
        way_button("Only on this Wi-Fi", "phone-way-wifi", shown == PhoneMode::Wifi, true),
    ]);
    let mut section = col()
        .key("phone-section")
        .w_full()
        .child(setting_row("phone-setting-line", words, switch))
        .child(row().pt(l.t.px("space-3")).child(ways));

    let has_browser_paragraph = !on && !managed && !s.phone_anywhere_link.restore_unknown && shown == PhoneMode::Anywhere;
    if has_browser_paragraph {
        section = section.child(
            row()
                .w_full()
                .key("phone-open-browser-paragraph")
                // shell.css:25551–25563: a paragraph with the last control keeps its full
                // measure, with the control to its right or wrapped on the next line.
                .gap(l.t.px("space-5"))
                .py(12.0)
                .center_y()
                .justify_between()
                .flex_wrap()
                .child(note(&l, OPEN_BROWSER_OFF).key("phone-open-browser-words").max_w(f32::MAX))
                .child(
                    phone_boxed(&l, "Open in your browser", busy || anywhere.is_none()).key("phone-open-browser")
                        .on_press(open_in_browser),
                ),
        );
    }

    if on && mode == PhoneMode::Anywhere && let Some(anywhere) = anywhere {
        let status_line = anywhere
            .message
            .as_deref()
            .unwrap_or(if anywhere.connected { CONNECTED_RELAY } else { CONNECTING_RELAY });
        let mut side = pairing_side()
            .child(note(&l, status_line).key("phone-anywhere-status").role("status"));
        let is_desk_code = anywhere.code.as_ref().is_some_and(|c| c.desk);
        if let Some(code) = &anywhere.code {
            let link = code.url.clone();
            if code.desk {
                side = side
                    .child(note(&l, OPENING_IN_BROWSER))
                    .child(
                        row().child(
                            pairing_copy_button(s, &l, link),
                        ),
                    );
            } else {
                side = side
                    .child(note(&l, SCAN_ANYWHERE))
                    .child(note(&l, ANOTHER_COMPUTER))
                    .child(
                        row().child(
                            pairing_copy_button(s, &l, link),
                        ),
                    );
            }
        } else {
            side = side.child(
                row().child(
                    phone_boxed(&l, "Pair a phone", busy).key("phone-pair").on_press(pair_phone),
                ),
            );
        }
        if !is_desk_code {
            side = side.child(
                row().key("phone-open-browser-on-paragraph")
                    .w_full()
                    // The later settings note rule (25551–25562) governs this
                    // paragraph as well as the off-state browser paragraph.
                    .gap(l.t.px("space-5"))
                    .center_y().justify_between()
                    .child(col().grow(1.0).shrink().min_w(0.0).child(note(&l, OPEN_BROWSER_ON).key("phone-open-browser-on-words").max_w(f32::MAX)))
                    .child(
                        phone_boxed(&l, "Open in your browser", busy)
                            .key("phone-open-browser")
                            .on_press(open_in_browser),
                    ),
            );
        }
        if !anywhere.devices.is_empty() {
            side = side.child(note(&l, LOST_PHONE));
        }
        if anywhere.devices.iter().any(|device| device.desk == Some(true)) {
            side = side.child(note(&l, FULL_WINDOW).key("phone-full-window-note"));
        }
        let mut body_row = row().key("phone-pairing").w_full().gap(16.0).pt(12.0).flex_wrap().items_start();
        if let Some(code) = &anywhere.code
            && !code.desk
            && let Some(qr_el) = settings_qr(&code.url, QR_LABEL_ANYWHERE)
        {
            body_row = body_row.child(qr_el);
        }
        section = section.child(body_row.child(side));

        if !anywhere.devices.is_empty() {
            let now = chrono::Utc::now();
            let mut list = col().w_full().pt(l.t.px("space-4"))
                .key("phone-devices").role("list").label("Paired phones".to_owned());
            list = list.child(el().w_full().h(1.0).fill(l.c("border-hairline")));
            for device in &anywhere.devices {
                let id = device.id.clone();
                let remove_id = id.clone();
                let desk_on = device.desk == Some(true);
                let desk_label = format!("Let {} open the full window", device.name);
                list = list.child(
                    row()
                        .w_full()
                        .gaps(l.t.px("space-3"), l.t.px("space-4"))
                        .py(l.t.px("space-3"))
                        .center_y().flex_wrap().role("listitem")
                        .key(format!("phone-device-{}", device.id))
                        .child(
                            col()
                                .grow(1.0).shrink().min_w(0.0).gap(2.0)
                                .child(text(device.name.clone()).font(l.ty.control).color(l.c("text-primary")))
                                .child(text(device_state(device, now)).font(l.ty.body).color(l.c("text-muted")).wrap()),
                        )
                        .child(row().key(format!("phone-desk-action-{}", device.id)).center_y().gap(8.0)
                            .child(text("Full window").font(l.ty.control).color(l.c("text-secondary")))
                            .child(crate::look::controls::switch(&l, desk_on, &desk_label, busy)
                                .key(format!("phone-desk-{}", device.id))
                                .on_press(move |s: &mut State| set_full_window(s, &id))))
                        .child(crate::look::controls::button(
                            &l, "Remove", crate::look::controls::Tone::Neutral, busy,
                        ).key(format!("phone-remove-{}", device.id))
                            .on_press(move |s: &mut State| remove_phone(s, &remove_id))),
                ).child(el().w_full().h(1.0).fill(l.c("border-hairline")));
            }
            section = section.child(list);
        }

        let github_signed_in = anywhere.github_login.is_some();
        let (github_lede, github_note, github_label) = if let Some(login) = &anywhere.github_login {
            (
                format!("Any browser where you sign in to GitHub as {login} opens Locust at app.locust.lol/desk, with no code."),
                GITHUB_ON_NOTE,
                "Sign out of GitHub",
            )
        } else {
            (GITHUB_OFF_LEDE.to_owned(), GITHUB_OFF_NOTE, "Sign in with GitHub")
        };
        let mut github_btn = phone_boxed(&l, github_label, busy || !anywhere.connected)
            .key("phone-github-btn");
        if anywhere.connected && !busy {
            github_btn = if github_signed_in {
                github_btn.on_press(github_sign_out)
            } else {
                github_btn.on_press(github_sign_in)
            };
        }
        section = section.child(col().w_full().pt(l.t.px("space-3")).child(setting_row(
            "phone-github",
            col().grow(1.0).shrink().min_w(0.0).gap(1.0)
                .child(note(&l, github_lede))
                .child(note(&l, github_note)),
            github_btn,
        )));

        if anywhere.devices.iter().any(|d| d.alerts) {
            let night_switch = crate::look::controls::switch(&l, anywhere.night_approvals, NIGHT_APPROVALS_LABEL, busy)
                .key("phone-night-approvals").on_press(set_night_approvals);
            section = section.child(col().w_full().pt(l.t.px("space-3")).child(setting_row(
                "phone-night", col().grow(1.0).shrink().child(note(&l, NIGHT_APPROVALS_LEDE)), night_switch,
            )));
        }
    }

    if on && mode == PhoneMode::Wifi && let Some(url) = &phone.url {
        let side = pairing_side();
        // PhoneSettings.tsx:217 is specifically a Windows firewall prompt.
        #[cfg(target_os = "windows")]
        let side = side.child(note(&l, WINDOWS_ASKS));
        let side = side.child(note(&l, ANYONE))
            .child(row().child(phone_boxed(&l, "New code", busy)
                .key("phone-new-code").on_press(new_code)));
        let mut code_row = row().key("phone-pairing").w_full().gap(16.0).pt(12.0).flex_wrap().items_start();
        if let Some(code) = settings_qr(url, QR_LABEL_WIFI) {
            code_row = code_row.child(code);
        }
        section = section.child(code_row.child(side));
    }
    let mut box_el = settings_box(&l, "phone-settings-box", section.child(phone_help(s, &l, has_browser_paragraph)));
    // Poll runs before a navigation press. A newly mounted code needs its first
    // data look even if the reader leaves the window perfectly still afterwards.
    if on && mode == PhoneMode::Anywhere && s.phone_anywhere_link.live.is_some()
        && s.phone_anywhere_link.pairing_clock.is_none() && !s.phone_anywhere_link.pairing_mount_wake
    {
        box_el = box_el.on_layout_tx(|s: &mut State, _, tx| {
            if !phone_settings_showing(s) { tx.live_only(); return; }
            let link = &mut s.phone_anywhere_link;
            if tx.shown() && link.live.is_some() && link.pairing_clock.is_none() && !link.pairing_mount_wake {
                link.pairing_mount_wake = true;
                tx.wake_after(Duration::ZERO);
            }
            tx.live_only();
        });
    }
    box_el
}

fn phone_help(s: &State, l: &crate::look::controls::Look, after_paragraph: bool) -> El {
    // shell.css:12435–12469, 13125–13130, 25755–25765: the in-box details summary.
    let open = s.settings_panel.folds.is_open("phone");
    let muted = l.c("text-muted");
    let secondary = l.c("text-secondary");
    let style = TextStyle { size: crate::look::type_::PHONE_SETTINGS_NOTE_PX, line_height: crate::look::type_::PHONE_SETTINGS_NOTE_PX * 1.55, ..l.ty.body };
    // The paragraph's 12px bottom margin collapses with details' 6px top margin on Electron.
    let top = if after_paragraph { 0.0 } else { l.t.px("space-3") };
    let mut help = col().w_full().pt(top).gap(l.t.px("space-3")).items_start().child(
        row().key("how-it-works-phone").role("button").label("How it works").expanded(open)
            .focusable(true).focus_ring(2.0, 2.0, l.c("focus-ring")).gap(6.0).center_y().hover_group()
            .child(text("›").w(10.0).font(style).color(muted).group_color(secondary)
                .rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 }))
            .child(text("How it works").font(style).color(muted).group_color(secondary))
            .on_press(|s: &mut State| s.settings_panel.folds.toggle("phone")),
    );
    if open {
        let paragraphs = crate::how_it_works::words("phone").iter()
            .map(|words| text(*words).font(l.ty.body).color(muted).wrap());
        help = help.child(col().key("how-it-works-phone-text").w_full()
            .gap(l.t.px("space-3")).children(paragraphs));
    }
    help
}

#[cfg(any(test, feature = "tooling"))]
/// General with the phone on: the link a phone on this Wi-Fi opens, and New code.
pub(super) fn scene(s: &mut State) {
    crate::settings_panel::scene(s);
    s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
    s.settings_panel.phone = Some(PhoneSettings {
        enabled: true,
        url: Some("http://192.168.1.20:47740/#Qm9va1RoZVNlY29uZE9uZVBsZWFzZQ".into()),
        addresses: vec!["http://192.168.1.20:47740".into()],
        message: None,
    });
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn light_scene(s: &mut State) {
    scene(s);
    s.appearance = Some(false);
    s.settings_panel.theme = crate::workspace_settings::ThemeChoice::Light;
}

#[cfg(test)]
#[path = "phone_settings_port_tests.rs"]
mod phone_settings_port_tests;

#[cfg(test)]
mod tests {
    #[path = "job242_b3_phone.rs"]
    mod job242_b3_phone;

    use super::*;
    use locust_core::phone_anywhere::PairingCode;

    fn settings(enabled: bool, url: Option<&str>) -> PhoneSettings {
        PhoneSettings { enabled, url: url.map(str::to_owned), addresses: Vec::new(), message: None }
    }

    fn off_wifi() -> PhoneSettings {
        settings(false, None)
    }

    fn off_anywhere() -> PhoneAnywhereSettings {
        PhoneAnywhereSettings {
            enabled: false,
            connected: false,
            code: None,
            devices: Vec::new(),
            github_login: None,
            message: None,
            night_approvals: false,
        }
    }

    fn sample_code() -> PairingCode {
        PairingCode {
            url: "https://app.locust.lol/#p=AAAAAAAAAAAAAAAAAAAAAA.BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB.CCCCCCCCCCCCCCCCCCCCCC".into(),
            until: "2099-01-01T00:00:00.000Z".into(),
            desk: false,
        }
    }

    fn render(wifi: PhoneSettings, anywhere: PhoneAnywhereSettings) -> Vec<rune::ElementInfo> {
        let mut s = State::default();
        s.settings_panel.phone = Some(wifi);
        s.phone_anywhere = Some(anywhere);
        let mut rt = rune::Runtime::new(
            s,
            |s, _| section(s, &Palette::new(true)),
            (1200.0, 1400.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.settle_all();
        rt.frame(0.0);
        rt.elements()
    }

    fn all_text(els: &[rune::ElementInfo]) -> String {
        els.iter().filter_map(|e| e.text.as_deref()).collect::<Vec<_>>().join("\n")
    }

    fn by_key<'a>(els: &'a [rune::ElementInfo], key: &str) -> Option<&'a rune::ElementInfo> {
        els.iter().find(|e| e.key.as_deref() == Some(key))
    }

    // PhoneSettings.tsx:198, shell.css:9149–9156: disconnected relay holds
    // this actual boxed control; the enabled one keeps the ordinary ink/edge.
    #[test]
    fn job233_f_phone_boxed_control_paints_its_disabled_state() {
        let look = crate::look::controls::Look::new(true);
        for connected in [false, true] {
            let els = render(off_wifi(), PhoneAnywhereSettings { enabled: true, connected, ..off_anywhere() });
            let button = by_key(&els, "phone-github-btn").unwrap();
            let words = els.iter().find(|e| !e.exiting && e.path.starts_with(&button.path)
                && e.text.as_deref() == Some("Sign in with GitHub")).unwrap();
            assert_eq!(button.focusable, connected);
            assert_eq!(button.border, look.c(if connected { "border-control" } else { "border-hairline" }));
            assert_eq!(words.text_color, Some(look.c(if connected { "text-secondary" } else { "text-muted" })));
        }
    }

    // shell.css:24623–24630,25551–25562 and PhoneSettings.tsx:137–160.
    // The QR and its 220px basis switch from beside one another to stacked.
    #[test]
    fn job233_f_phone_pairing_keeps_the_same_wrap_threshold_and_open_control_gap() {
        for (width, stacked) in [(400.0,true),(460.0,false)] {
            let mut s=State::default();
            s.settings_panel.phone=Some(off_wifi());
            s.phone_anywhere=Some(PhoneAnywhereSettings {enabled:true,connected:true,code:Some(sample_code()),..off_anywhere()});
            let mut rt=Box::new(rune::Runtime::new(s,|s,_|section(s,&Palette::new(true)),(width,1200.0),rune::Env::new(true,1.0)));
            rt.frame(0.0);rt.settle_all();rt.frame(0.0);
            let els=rt.elements();
            let get=|key:&str|by_key(&els,key).unwrap().target;
            let qr=get("phone-code");let side=get("phone-pair-side");
            if stacked {
                assert!(side[1]>=qr[1]+qr[3]+16.0-0.1);
            } else {
                assert!((side[1]-qr[1]).abs()<0.1);
                assert!((side[0]-qr[0]-qr[2]-16.0).abs()<0.1);
                assert!(side[2]>=220.0);
            }
            let button=get("phone-open-browser");let words=get("phone-open-browser-on-words");
            assert!((button[0]-words[0]-words[2]-12.0).abs()<0.2);
        }
    }

    // PhoneSettings.tsx:168, shell.css:24630: wrapped phone controls use
    // six vertical points rather than their eight-point horizontal gap.
    #[test]
    fn job233_f_phone_device_wrapped_actions_have_six_point_row_gap() {
        let mut wrapped = false;
        for width in [188.0, 136.0] {
            let mut s=State::default(); s.settings_panel.phone=Some(off_wifi());
            s.phone_anywhere=Some(PhoneAnywhereSettings {enabled:true,connected:true,
                devices:vec![PairedDeviceView{id:"fixture".into(),name:"Sample phone".into(),added:"2026-01-01T00:00:00.000Z".into(),seen:None,online:true,alerts:false,desk:None,github:false}],..off_anywhere()});
            let mut rt=Box::new(rune::Runtime::new(s,|s,_|section(s,&Palette::new(true)),(width,1200.0),rune::Env::new(true,1.0)));
            rt.frame(0.0);rt.settle_all();rt.frame(0.0);
            let els=rt.elements();
            let device=els.iter().position(|e|e.key.as_deref()==Some("phone-device-fixture")).unwrap();
            let mut children:Vec<_>=els.iter().filter(|e|e.parent==Some(device)&&!e.exiting).map(|e|e.target).collect();
            assert_eq!(children.len(),3,"the device has its name, desk switch, and Remove");
            children.sort_by(|a,b|a[1].total_cmp(&b[1]));
            // Flex lines align their children centrally; the name and status
            // may be taller than a desk switch sharing that line. Measure the
            // union of every direct child in each line, not the shorter switch.
            let mut lines:Vec<(f32,f32)>=Vec::new();
            for [_,y,_,h] in children {
                if let Some(row)=lines.last_mut().filter(|row|y<row.1-0.1) { row.1=row.1.max(y+h); }
                else { lines.push((y,y+h)); }
            }
            if lines.len()>1 {
                wrapped=true;
                for pair in lines.windows(2) {
                    assert!((pair[1].0-pair[0].1-6.0).abs()<0.2,"wrapped lines must be six points apart: {lines:?}");
                }
            }
        }
        assert!(wrapped,"the narrow device fixture must actually wrap a line");
    }

    #[test]
    fn says_off_on_and_no_network_in_electrons_words_and_off_when_the_organization_turns_it_off() {
        assert_eq!(lede(&settings(false, None), false), OFF);
        assert_eq!(lede(&settings(true, None), false), NO_NETWORK);
        assert_eq!(lede(&settings(true, Some("http://192.168.1.20:47740/#k")), false), ON);
        assert_eq!(lede(&settings(true, Some("http://192.168.1.20:47740/#k")), true), OFF);
        assert_eq!(
            OFF,
            "Off. Turn it on to check on your teammates from your phone, answer approval cards and send the next message."
        ); // Electron PhoneSettings.tsx:108–109 includes the state.
        assert_eq!(
            NO_NETWORK,
            "On, but this computer is not on a network Locust can find. Connect it to your Wi-Fi, then turn this off and on again."
        );
    }

    fn switch_on(els: &[rune::ElementInfo], e: &rune::ElementInfo) -> bool {
        crate::look::controls::switch_track_is_on(els, e, &crate::look::controls::Look::new(true))
    }

    fn radio_active(e: &rune::ElementInfo) -> bool {
        e.fill == crate::look::controls::Look::new(true).c("segment-thumb") // Electron shell.css:3640–3645
    }

    #[test]
    // case: is off until turned on, with From anywhere chosen for when it is
    fn is_off_until_turned_on_with_from_anywhere_chosen_for_when_it_is() {
        let els = render(off_wifi(), off_anywhere());
        let switch = by_key(&els, "phone-switch").expect("phone switch");
        assert_eq!(switch.role, "switch");
        assert_eq!(switch.label.as_deref(), Some("Use Locust from your phone"));
        assert!(!switch_on(&els, switch));
        let text = all_text(&els);
        assert!(text.contains("Turn it on to check on your teammates from your phone"), "{text}");
        let anywhere_radio = by_key(&els, "phone-way-anywhere").expect("From anywhere radio");
        assert_eq!(anywhere_radio.role, "radio");
        assert!(radio_active(anywhere_radio));
        let wifi_radio = by_key(&els, "phone-way-wifi").expect("Only on this Wi-Fi radio");
        assert_eq!(wifi_radio.role, "radio");
        assert!(!radio_active(wifi_radio));
        assert!(by_key(&els, "phone-code").is_none());
    }

    #[test]
    // case: shows the code to pair a phone with, and says whether this computer is connected to the relay
    fn shows_the_code_to_pair_a_phone_with_and_says_whether_this_computer_is_connected_to_the_relay() {
        let els = render(
            off_wifi(),
            PhoneAnywhereSettings { enabled: true, connected: true, code: Some(sample_code()), ..off_anywhere() },
        );
        let switch = by_key(&els, "phone-switch").expect("phone switch");
        assert!(switch_on(&els, switch));
        let text = all_text(&els);
        assert!(text.contains("On, from anywhere. Your phone reaches Locust"), "{text}");
        assert!(text.contains("the relay passes along what it cannot read"), "{text}");
        let qr = by_key(&els, "phone-code").expect("QR code");
        assert_eq!(qr.label.as_deref(), Some("A code for your phone\u{2019}s camera. It pairs your phone with Locust."));
        assert!(text.contains("Connected to Locust\u{2019}s relay."), "{text}");
        assert!(text.contains("It pairs one phone, once, within ten minutes"), "{text}");
        assert!(!text.contains("Lost a phone?"), "{text}");

        let connecting = all_text(&render(
            off_wifi(),
            PhoneAnywhereSettings { enabled: true, connected: false, code: Some(sample_code()), ..off_anywhere() },
        ));
        assert!(connecting.contains("Connecting to Locust\u{2019}s relay\u{2026}"), "{connecting}");

        let with_msg = all_text(&render(
            off_wifi(),
            PhoneAnywhereSettings {
                enabled: true,
                connected: false,
                message: Some("Locust\u{2019}s relay no longer knows this computer.".into()),
                ..off_anywhere()
            },
        ));
        assert!(with_msg.contains("Locust\u{2019}s relay no longer knows this computer."), "{with_msg}");
    }

    #[test]
    // case: lists each paired phone, whether it is open now, and a Remove for it
    fn lists_each_paired_phone_whether_it_is_open_now_and_a_remove_for_it() {
        let three_min_ago = (chrono::Utc::now() - chrono::Duration::minutes(3)).to_rfc3339();
        let els = render(
            off_wifi(),
            PhoneAnywhereSettings {
                enabled: true,
                connected: true,
                devices: vec![
                    PairedDeviceView {
                        id: "d1".into(),
                        name: "iPhone".into(),
                        added: "2026-10-23T00:00:00.000Z".into(),
                        seen: None,
                        online: true,
                        alerts: false,
                        desk: None,
                        github: false,
                    },
                    PairedDeviceView {
                        id: "d2".into(),
                        name: "Android phone".into(),
                        added: "2026-10-22T00:00:00.000Z".into(),
                        seen: Some(three_min_ago),
                        online: false,
                        alerts: false,
                        desk: None,
                        github: false,
                    },
                ],
                ..off_anywhere()
            },
        );
        let list = by_key(&els, "phone-devices").expect("Paired phones list");
        assert_eq!(list.label.as_deref(), Some("Paired phones"));
        let text = all_text(&els);
        assert!(text.contains("iPhone"), "{text}");
        assert!(text.contains("Open now"), "{text}");
        assert!(text.contains("Android phone"), "{text}");
        assert!(text.contains("Last open 3 minutes ago"), "{text}");
        let removes = els.iter().filter(|e| e.text.as_deref() == Some("Remove")).count();
        assert_eq!(removes, 2);
        assert!(text.contains("Lost a phone? Remove it below, and it stops at once."), "{text}");
        assert!(text.contains("Pair a phone"), "{text}");
        assert!(by_key(&els, "phone-code").is_none());
    }

    #[test]
    // case: says which phones get alerts, and offers approvals in quiet hours only once one does
    fn says_which_phones_get_alerts_and_offers_approvals_in_quiet_hours_only_once_one_does() {
        let quietly = render(
            off_wifi(),
            PhoneAnywhereSettings {
                enabled: true,
                connected: true,
                devices: vec![PairedDeviceView {
                    id: "d1".into(),
                    name: "iPhone".into(),
                    added: "2026-10-23T00:00:00.000Z".into(),
                    seen: None,
                    online: true,
                    alerts: false,
                    desk: None,
                    github: false,
                }],
                ..off_anywhere()
            },
        );
        assert!(by_key(&quietly, "phone-night-approvals").is_none());

        let with_alerts = render(
            off_wifi(),
            PhoneAnywhereSettings {
                enabled: true,
                connected: true,
                night_approvals: false,
                devices: vec![PairedDeviceView {
                    id: "d1".into(),
                    name: "iPhone".into(),
                    added: "2026-10-23T00:00:00.000Z".into(),
                    seen: None,
                    online: false,
                    alerts: true,
                    desk: None,
                    github: false,
                }],
                ..off_anywhere()
            },
        );
        let text = all_text(&with_alerts);
        assert!(text.contains("Paired \u{b7} alerts on"), "{text}");
        let night = by_key(&with_alerts, "phone-night-approvals").expect("night approvals switch");
        assert_eq!(night.label.as_deref(), Some("Let approvals buzz in quiet hours"));
        assert!(!switch_on(&with_alerts, night));

        let with_night_on = render(
            off_wifi(),
            PhoneAnywhereSettings {
                enabled: true,
                connected: true,
                night_approvals: true,
                devices: vec![PairedDeviceView {
                    id: "d1".into(),
                    name: "iPhone".into(),
                    added: "2026-10-23T00:00:00.000Z".into(),
                    seen: None,
                    online: false,
                    alerts: true,
                    desk: None,
                    github: false,
                }],
                ..off_anywhere()
            },
        );
        let night_on = by_key(&with_night_on, "phone-night-approvals").expect("night approvals switch");
        assert!(switch_on(&with_night_on, night_on));
    }

    #[test]
    // case: keeps the home-network code as it was when Only on this Wi-Fi is on
    fn keeps_the_home_network_code_as_it_was_when_only_on_this_wi_fi_is_on() {
        let els = render(
            PhoneSettings {
                enabled: true,
                url: Some("http://192.168.1.20:47740/#abcdefghijklmnopqrstuvwxyzABCDEF".into()),
                addresses: vec!["http://192.168.1.20:47740".into()],
                message: None,
            },
            off_anywhere(),
        );
        let wifi_radio = by_key(&els, "phone-way-wifi").expect("Only on this Wi-Fi radio");
        assert!(radio_active(wifi_radio));
        let text = all_text(&els);
        assert!(text.contains("Your phone must be on the same Wi-Fi as this computer."), "{text}");
        let qr = by_key(&els, "phone-code").expect("Wi-Fi QR code");
        assert_eq!(qr.label.as_deref(), Some("A code for your phone\u{2019}s camera. It opens Locust on your phone."));
        assert!(text.contains("New code"), "{text}");
        assert!(by_key(&els, "phone-devices").is_none());
    }

    #[test]
    // case: offers Open in your browser with phones off, saying it turns From anywhere on
    fn offers_open_in_your_browser_with_phones_off_saying_it_turns_from_anywhere_on() {
        let els = render(off_wifi(), off_anywhere());
        let text = all_text(&els);
        assert!(
            text.contains("Or open Locust\u{2019}s whole window in this computer\u{2019}s browser. It turns this on, from anywhere."),
            "{text}"
        );
        assert!(text.contains("Open in your browser"), "{text}");

        // Not while phones reach Locust only on this Wi-Fi: that way would be turned off.
        let wifi_only = all_text(&render(
            PhoneSettings { enabled: true, url: Some("http://192.168.1.2:1234/#k".into()), addresses: Vec::new(), message: None },
            off_anywhere(),
        ));
        assert!(!wifi_only.contains("Open in your browser"), "{wifi_only}");
    }

    #[test]
    // case: shows Open in your browser’s code as a link, never as a code for a phone to scan
    fn shows_open_in_your_browsers_code_as_a_link_never_as_a_code_for_a_phone_to_scan() {
        let mut desk_code = sample_code();
        desk_code.url.push_str(".d");
        desk_code.desk = true;
        let els = render(
            off_wifi(),
            PhoneAnywhereSettings { enabled: true, connected: true, code: Some(desk_code), ..off_anywhere() },
        );
        let text = all_text(&els);
        assert!(text.contains("Opening Locust in this computer\u{2019}s browser."), "{text}");
        assert!(text.contains("Copy the link"), "{text}");
        assert!(by_key(&els, "phone-code").is_none());

        let plain = render(
            off_wifi(),
            PhoneAnywhereSettings { enabled: true, connected: true, code: Some(sample_code()), ..off_anywhere() },
        );
        assert!(by_key(&plain, "phone-code").is_some());
        let plain_text = all_text(&plain);
        assert!(plain_text.contains("Or open the whole window in this computer\u{2019}s browser, paired at once."), "{plain_text}");
    }

    #[test]
    // case: offers Sign in with GitHub, saying what is checked and that GitHub is asked for nothing else
    fn offers_sign_in_with_github_saying_what_is_checked_and_that_github_is_asked_for_nothing_else() {
        let els = render(
            off_wifi(),
            PhoneAnywhereSettings { enabled: true, connected: true, ..off_anywhere() },
        );
        let text = all_text(&els);
        assert!(
            text.contains("Sign in with GitHub, and any browser where you sign in to GitHub opens Locust at app.locust.lol/desk, with no code."),
            "{text}"
        );
        assert!(
            text.contains("then this computer checks again with GitHub itself. Locust asks GitHub for no permissions, only who you are."),
            "{text}"
        );
        let btn = by_key(&els, "phone-github-btn").expect("Sign in with GitHub button");
        assert!(btn.focusable, "Sign in with GitHub should be enabled when connected");

        let disconnected = render(
            off_wifi(),
            PhoneAnywhereSettings { enabled: true, connected: false, ..off_anywhere() },
        );
        let disabled_btn = by_key(&disconnected, "phone-github-btn").expect("Sign in with GitHub button");
        assert!(!disabled_btn.focusable, "Sign in with GitHub must be disabled before the relay answers");
    }

    #[test]
    // case: once signed in, says whom it lets in, and marks the browsers that came in that way
    fn once_signed_in_says_whom_it_lets_in_and_marks_the_browsers_that_came_in_that_way() {
        let els = render(
            off_wifi(),
            PhoneAnywhereSettings {
                enabled: true,
                connected: true,
                github_login: Some("octo".into()),
                devices: vec![PairedDeviceView {
                    id: "d1".into(),
                    name: "Chrome on Windows".into(),
                    added: "2026-10-28T00:00:00.000Z".into(),
                    seen: None,
                    online: true,
                    alerts: false,
                    desk: Some(true),
                    github: true,
                }],
                ..off_anywhere()
            },
        );
        let text = all_text(&els);
        assert!(
            text.contains("Any browser where you sign in to GitHub as octo opens Locust at app.locust.lol/desk, with no code."),
            "{text}"
        );
        assert!(
            text.contains("Signing out stops new sign-ins. Browsers already in stay paired until you remove them above."),
            "{text}"
        );
        assert!(text.contains("Sign out of GitHub"), "{text}");
        assert!(text.contains("Open now \u{b7} signed in with GitHub"), "{text}");
        assert!(text.contains("With Full window on, open app.locust.lol/desk"), "{text}");
    }

    struct FakeRelayLine {
        callbacks: Arc<std::sync::Mutex<Option<Arc<dyn locust_core::phone_anywhere::RelaySocketCallbacks>>>>,
        frames: Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
        closed: Arc<std::sync::atomic::AtomicBool>,
        github_off: bool,
        refuse_next_mcp_open: Arc<std::sync::atomic::AtomicBool>,
        room_taken: Arc<std::sync::atomic::AtomicBool>,
        notes: Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
        away_letters: Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
        pair_open_hold: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
        push_hold: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
    }

    impl locust_core::phone_anywhere::RelaySocket for FakeRelayLine {
        fn send(&self, text: String) -> Result<(), String> {
            let val: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
            self.frames.lock().unwrap().push(val.clone());
            let kind = val.get("t").and_then(serde_json::Value::as_str).unwrap_or("");
            let id = val.get("id").and_then(serde_json::Value::as_str).map(str::to_owned);
            if matches!(kind, "pair-open" | "github-open" | "github-close" | "remove" | "reset") && id.is_some() {
                let held = self.pair_open_hold.lock().unwrap().clone();
                if let Some(held) = held { held(); }
            }
            if kind == "push" {
                let held = self.push_hold.lock().unwrap().take();
                if let Some(held) = held { held(); }
            }
            let reply = match kind {
                "mcp-open" if self.refuse_next_mcp_open.swap(false, std::sync::atomic::Ordering::SeqCst) => {
                    id.map(|id| serde_json::json!({ "t": "err", "id": id, "code": "refused" }))
                }
                // The relay's guard for a second app on the same room (dot job 72 report): no command id.
                "auth" if self.room_taken.load(std::sync::atomic::Ordering::SeqCst) => {
                    Some(serde_json::json!({ "t": "err", "code": "mcp-already-open" }))
                }
                "auth" => Some(serde_json::json!({ "t": "ok", "as": "pc", "devices": [] })),
                "letters" => id.map(|id| {
                    let after = val["after"].as_str().unwrap_or("");
                    let letters = self.away_letters.lock().unwrap();
                    let next: Vec<_> = letters.iter()
                        .filter(|item| item["id"].as_str().is_some_and(|item| item > after))
                        .take(3).cloned().collect();
                    serde_json::json!({ "t": "letters", "id": id, "items": next.iter().take(2).collect::<Vec<_>>(), "more": next.len() > 2 })
                }),
                "away-open" | "away-close" | "away-alerts" | "post" => {
                    id.map(|id| serde_json::json!({ "t": "done", "id": id }))
                }
                "push" | "pair-open" | "reset" | "github-close" | "remove" | "hook-open" | "hook-close" | "hook-collected"
                | "mcp-open" | "mcp-close" | "allow" | "pair-close" => {
                    id.map(|id| serde_json::json!({ "t": "done", "id": id }))
                }
                "hook-letters" => id.map(|id| serde_json::json!({ "t": "hook-letters", "id": id, "items": [], "lost": 0 })),
                "notes" => id.map(|id| serde_json::json!({ "t": "notes", "id": id, "items": self.notes.lock().unwrap().clone() })),
                "notes-collected" => id.map(|id| serde_json::json!({ "t": "done", "id": id })),
                "github-open" => id.map(|id| {
                    if self.github_off {
                        serde_json::json!({ "t": "err", "id": id, "code": "github-off" })
                    } else {
                        serde_json::json!({ "t": "done", "id": id })
                    }
                }),
                _ => None,
            };
            if let Some(reply) = reply
                && let Some(cb) = self.callbacks.lock().unwrap().clone()
            {
                std::thread::spawn(move || {
                    cb.on_message(reply.to_string());
                });
            }
            Ok(())
        }

        fn close(&self) {
            self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
        }

        fn set_callbacks(&self, callbacks: Arc<dyn locust_core::phone_anywhere::RelaySocketCallbacks>) {
            *self.callbacks.lock().unwrap() = Some(callbacks.clone());
            std::thread::spawn(move || {
                callbacks.on_open();
            });
        }
    }

    struct FakeRelay {
        frames: Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
        connects: Arc<std::sync::atomic::AtomicUsize>,
        closed: Arc<std::sync::atomic::AtomicBool>,
        callbacks: Arc<std::sync::Mutex<Option<Arc<dyn locust_core::phone_anywhere::RelaySocketCallbacks>>>>,
        github_off: bool,
        refuse_next_mcp_open: Arc<std::sync::atomic::AtomicBool>,
        room_taken: Arc<std::sync::atomic::AtomicBool>,
        notes: Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
        away_letters: Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
        pair_open_hold: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
        push_hold: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
        /// No line can be made to it: this computer is off the network.
        out_of_reach: Arc<std::sync::atomic::AtomicBool>,
    }

    impl FakeRelay {
        /// The network goes: the line closes, and none can be made again.
        fn goes_out_of_reach(&self) {
            self.out_of_reach.store(true, std::sync::atomic::Ordering::SeqCst);
            let line = self.callbacks.lock().unwrap().clone();
            if let Some(line) = line {
                line.on_close();
            }
        }

        fn new() -> Self {
            Self {
                frames: Arc::new(std::sync::Mutex::new(Vec::new())),
                connects: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                closed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                callbacks: Arc::new(std::sync::Mutex::new(None)),
                github_off: false,
                refuse_next_mcp_open: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                room_taken: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                notes: Arc::new(std::sync::Mutex::new(Vec::new())),
                away_letters: Arc::new(std::sync::Mutex::new(Vec::new())),
                pair_open_hold: Arc::new(Mutex::new(None)),
                push_hold: Arc::new(Mutex::new(None)),
                out_of_reach: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            }
        }

        fn push_frame(&self, frame: serde_json::Value) {
            if let Some(cb) = self.callbacks.lock().unwrap().clone() {
                cb.on_message(frame.to_string());
            }
        }

        fn connector(&self) -> RelayConnector {
            let frames = Arc::clone(&self.frames);
            let connects = Arc::clone(&self.connects);
            let closed = Arc::clone(&self.closed);
            let callbacks = Arc::clone(&self.callbacks);
            let github_off = self.github_off;
            let refuse_next_mcp_open = Arc::clone(&self.refuse_next_mcp_open);
            let room_taken = Arc::clone(&self.room_taken);
            let notes = Arc::clone(&self.notes);
            let away_letters = Arc::clone(&self.away_letters);
            let out_of_reach = Arc::clone(&self.out_of_reach);
            let pair_open_hold = self.pair_open_hold.clone();
            let push_hold = self.push_hold.clone();
            Arc::new(move |_url: &str| {
                if out_of_reach.load(std::sync::atomic::Ordering::SeqCst) {
                    return Err("offline".to_owned());
                }
                connects.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(Arc::new(FakeRelayLine {
                    callbacks: Arc::clone(&callbacks),
                    frames: Arc::clone(&frames),
                    closed: Arc::clone(&closed),
                    github_off,
                    refuse_next_mcp_open: Arc::clone(&refuse_next_mcp_open),
                    room_taken: Arc::clone(&room_taken),
                    notes: Arc::clone(&notes),
                    away_letters: Arc::clone(&away_letters),
                    pair_open_hold: pair_open_hold.clone(),
                    push_hold: push_hold.clone(),
                }) as Arc<dyn locust_core::phone_anywhere::RelaySocket>)
            })
        }
    }

    struct TempRoot(std::path::PathBuf);
    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp_store(tag: &str) -> (TempRoot, locust_core::store::Store) {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "locust-phone3-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(root.join("native")).unwrap();
        std::fs::create_dir_all(root.join("electron")).unwrap();
        let store = locust_core::store::Store::new(root.join("native"), root.join("electron")).unwrap();
        (TempRoot(root), store)
    }

    // index.ts:10713 hands the already merged receipt to the live phone;
    // this exercises the mounted worker and real encrypted push command.
    #[test]
    fn job218_a_phone_alert_receipt_wakes_and_sends_once_on_the_live_link() {
        use locust_core::{phone_alert_owner::Delivery,phone_alerts::AlertKind,relay_crypto::{new_pc_keys,random_bytes,to_base64url,p256_generate_keypair,from_base64url},web_push::open_push};
        use std::sync::mpsc;
        let (_root,store)=temp_store("alert-receipt");
        let relay=FakeRelay::new();
        let pc=new_pc_keys();
        let dev=new_pc_keys();
        let receiver=p256_generate_keypair();
        let auth=random_bytes(16);
        let file=store.root().join(PHONE_ANYWHERE_FILE);
        std::fs::write(file,serde_json::json!({"v":1,"relay":"https://relay.test","room":to_base64url(&random_bytes(16)),
            "token":to_base64url(&random_bytes(32)),"key":{"d":to_base64url(&pc.private_key)},"publicKey":pc.public_key,
            "devices":[{"name":"Fixture phone","id":locust_core::relay_crypto::device_id_of(&dev.public_key),"key":dev.public_key,"added":1,"seq":0,
            "push":{"endpoint":"https://fcm.googleapis.com/fcm/send/fixture-alert","p256dh":to_base64url(&receiver.public_key),"auth":to_base64url(&auth)}}]}).to_string()).unwrap();
        let (entered,heard)=mpsc::channel();
        let (release,wait)=mpsc::channel();
        let wait=Mutex::new(Some(wait));
        let count=Arc::new(AtomicU64::new(0));
        let calls=count.clone();
        let here=std::thread::current().id();
        let read=Arc::new(move|receipt:&str,_:bool|{
            assert_ne!(std::thread::current().id(),here,"phone push request must leave the window");
            calls.fetch_add(1,Ordering::SeqCst);
            if let Some(wait)=wait.lock().unwrap().take(){
                entered.send(()).unwrap();
                wait.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
                Ok(vec![Delivery{recipient:receipt.to_owned(),kind:AlertKind::Approval,title:"Fixture needs your approval".into(),body:"The turn is paused until you answer.".into(),tag:"waiting".into()}])
            }else{Err("The receipt was lost.".into())}
        });
        let connector=relay.connector();
        let mut rt=Box::new(headless_window_pending(store,move|link|{
            link.set_test_relay(connector,"https://relay.test",None);
            link.alert_lane.test_receipt=Some(read);
            link.alert_lane.test_revision=Some(1);
        }));
        pump_until(&mut rt,"saved phone and held alert",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.connected)&&s.phone_anywhere_link.alert_lane.job.is_some());
        heard.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        assert!(rt.find("phone-switch").is_some(),"the real phone Settings still draws while the receipt waits");
        for _ in 0..3{rt.update(|s,tx|{crate::poll(s,0.0,tx);});rt.frame(0.05);}
        assert_eq!(count.load(Ordering::SeqCst),1);
        assert_eq!(sent(&relay,"push"),0);
        release.send(()).unwrap();
        pump_until(&mut rt,"alert's actual push",|s|s.phone_anywhere_link.alert_lane.job.is_none());
        let frames=relay.frames.lock().unwrap().iter().filter(|f|f["t"]=="push").cloned().collect::<Vec<_>>();
        assert_eq!(frames.len(),1);
        let sealed=from_base64url(frames[0]["body"].as_str().unwrap()).unwrap();
        let decoded:serde_json::Value=serde_json::from_str(&open_push(&sealed,&receiver,&auth).unwrap()).unwrap();
        assert_eq!(decoded,serde_json::json!({"title":"Fixture needs your approval","body":"The turn is paused until you answer.","tag":"waiting"}));
        assert_eq!(frames[0]["urgency"],"high");
        rt.update(|s,tx|{s.phone_anywhere_link.alert_lane.test_revision=Some(2);crate::poll(s,0.0,tx);});
        pump_until(&mut rt,"unknown receipt lands",|s|s.phone_anywhere_link.alert_lane.job.is_none());
        for _ in 0..5{rt.update(|s,tx|{crate::poll(s,0.0,tx);});rt.frame(0.05);}
        assert_eq!(count.load(Ordering::SeqCst),2,"an unknown receipt does not retry itself");
        assert_eq!(sent(&relay,"push"),1);
    }

    // A real saved phone has a valid offline device and Web Push keys. A
    // second device (without push) can hold an unrelated local removal
    // under the phone's serial gate without removing our alert target.
    fn job219_alert_store(tag: &str) -> (TempRoot, locust_core::store::Store, String) {
        use locust_core::relay_crypto::{
            device_id_of, new_pc_keys, p256_generate_keypair, random_bytes, to_base64url,
        };
        let (root, store) = temp_store(tag);
        let pc = new_pc_keys();
        let dev = new_pc_keys();
        let other = new_pc_keys();
        let other_id = device_id_of(&other.public_key);
        let receiver = p256_generate_keypair();
        std::fs::write(
            store.root().join(PHONE_ANYWHERE_FILE),
            serde_json::json!({
                "v": 1, "relay": "https://relay.test",
                "room": to_base64url(&random_bytes(16)),
                "token": to_base64url(&random_bytes(32)),
                "key": {"d": to_base64url(&pc.private_key)},
                "publicKey": pc.public_key,
                "devices": [
                    {"name": "Fixture phone", "id": device_id_of(&dev.public_key),
                     "key": dev.public_key, "added": 1, "seq": 0,
                     "push": {"endpoint": "https://fcm.googleapis.com/fcm/send/fixture-alert",
                              "p256dh": to_base64url(&receiver.public_key),
                              "auth": to_base64url(&random_bytes(16))}},
                    {"name": "Another fixture", "id": other_id, "key": other.public_key,
                     "added": 2, "seq": 0}
                ]
            }).to_string(),
        ).unwrap();
        (root, store, other_id)
    }

    fn job219_alert_delivery(receipt: &str, tag: &str) -> locust_core::phone_alert_owner::Delivery {
        locust_core::phone_alert_owner::Delivery {
            recipient: receipt.to_owned(),
            kind: locust_core::phone_alerts::AlertKind::Approval,
            title: "Fixture needs your approval".into(),
            body: "The turn is paused until you answer.".into(),
            tag: tag.into(),
        }
    }

    // index.ts:10713 gives an alert to the *live* phone link. Hold the
    // first link's engine response over set_live's handover, before its
    // caller disposes the returned link. Both links use this same profile,
    // so the profile gate alone cannot distinguish their receipts.
    #[test]
    fn job219_a_replacing_the_live_phone_retires_its_held_alert_receipt() {
        use std::sync::mpsc;
        let (_root, store, _) = job219_alert_store("replaced-alert");
        let old_relay = FakeRelay::new();
        let new_relay = FakeRelay::new();
        let (entered, heard) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let wait = Mutex::new(Some(wait));
        let receipts = Arc::new(Mutex::new(Vec::new()));
        let reads = receipts.clone();
        let read = Arc::new(move |receipt: &str, _: bool| {
            reads.lock().unwrap().push(receipt.to_owned());
            if let Some(wait) = wait.lock().unwrap().take() {
                entered.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(30)).unwrap();
                Ok(vec![job219_alert_delivery(receipt, "old-link")])
            } else {
                Ok(Vec::new())
            }
        });
        let connector = old_relay.connector();
        let mut rt = Box::new(headless_window_pending(store, move |link| {
            link.set_test_relay(connector, "https://relay.test", None);
            link.alert_lane.test_receipt = Some(read);
            link.alert_lane.test_revision = Some(1);
        }));
        pump_until(&mut rt, "connected old phone and waiting receipt", |s| {
            s.phone_anywhere.as_ref().is_some_and(|p| p.connected)
                && s.phone_anywhere_link.alert_lane.job.is_some()
        });
        heard.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(sent(&old_relay, "push"), 0);

        // This is the real handover, not a synthetic epoch change. Hold the
        // returned link open so transport shutdown cannot mask a stale push.
        let next_connector = new_relay.connector();
        let mut old = None;
        rt.update(|s, _| {
            s.phone_anywhere_link.set_test_relay(next_connector, "https://relay.test", None);
            let next = make_anywhere(s).expect("replacement phone host");
            old = s.phone_anywhere_link.set_live(Some(next));
        });
        let old = old.expect("the previous link is returned to its caller");
        assert!(old.connected(), "the previous link is still able to send");
        assert!(rt.find("phone-switch").is_some(), "Settings stays mounted");
        release.send(()).unwrap();
        pump_until(&mut rt, "retired alert response and new lease", |s| {
            s.phone_anywhere_link.alert_lane.job.is_none()
        });
        // On the mutant, set_live leaves the epoch unchanged. The old
        // worker then pushes on its captured old transport, and the new
        // link incorrectly inherits its lease.
        let pushes = sent(&old_relay, "push") + sent(&new_relay, "push");
        let calls = receipts.lock().unwrap().clone();
        old.dispose();
        assert_eq!(pushes, 0, "the old link's held receipt must not deliver after handover");
        assert_eq!(calls.len(), 2, "the replacement asks for its own receipt");
        assert_ne!(calls[0], calls[1], "the replacement has a fresh lease");
    }

    // A press of the real Your phone switch withdraws delivery authority
    // immediately (PhoneSettings.tsx:108–114, main/index.ts:10715–10721).
    // Hold one push over that press. An unrelated removal holds the
    // serial gate, so turning off has not yet cleared the target's keys:
    // only the epoch check between deliveries can suppress the second.
    #[test]
    fn job219_a_turning_off_between_phone_alerts_suppresses_the_second_delivery() {
        let (_root, store, other_id) = job219_alert_store("off-between-alerts");
        let relay = FakeRelay::new();
        let reads = Arc::new(AtomicU64::new(0));
        let count = reads.clone();
        let read = Arc::new(move |receipt: &str, _: bool| {
            if count.fetch_add(1, Ordering::SeqCst) == 0 {
                Ok(vec![
                    job219_alert_delivery(receipt, "first"),
                    job219_alert_delivery(receipt, "second"),
                ])
            } else {
                Ok(Vec::new())
            }
        });
        let connector = relay.connector();
        let mut rt = Box::new(headless_window_pending(store, move |link| {
            link.set_test_relay(connector, "https://relay.test", None);
        }));
        pump_until(&mut rt, "ready live phone", |s| {
            s.phone_anywhere.as_ref().is_some_and(|p| p.connected)
                && !s.phone_anywhere_link.phone_busy()
        });

        // Do real transport work outside the window while retaining the
        // serial gate. This models a browser's unrelated phone operation.
        let (hold_remove, remove_enter, release_remove) = held_phone_call();
        *relay.pair_open_hold.lock().unwrap() = Some(hold_remove);
        let live = rt.state.phone_anywhere_link.live.clone().unwrap();
        let remove = std::thread::spawn(move || {
            live.remove(&other_id);
        });
        remove_enter.recv_timeout(Duration::from_secs(30)).expect("unrelated remove holds the serial gate");
        // Only this particular remove is held, not the later off/reset.
        *relay.pair_open_hold.lock().unwrap() = None;

        let (hold_push, push_enter, release_push) = held_phone_call();
        *relay.push_hold.lock().unwrap() = Some(hold_push);
        rt.update(|s, tx| {
            // Arm the receipt only when the genuine connection is ready.
            s.phone_anywhere_link.alert_lane.test_receipt = Some(read);
            s.phone_anywhere_link.alert_lane.test_revision = Some(1);
            crate::poll(s, 0.0, tx);
        });
        push_enter.recv_timeout(Duration::from_secs(30)).expect("the first push reaches its transport");
        assert_eq!(sent(&relay, "push"), 1);

        press_key(&mut rt, "phone-switch");
        assert!(rt.state.phone_anywhere_link.phone_busy(), "the real Off press starts its worker");
        assert!(rt.state.phone_anywhere_link.shared.live().is_none(), "delivery authority was withdrawn");
        assert_eq!(sent(&relay, "reset"), 0, "the reset cannot pass the held serial gate yet");
        release_push.send(()).unwrap();
        pump_until(&mut rt, "the alert's delivery loop has returned", |s| {
            s.phone_anywhere_link.alert_lane.job.is_none()
        });
        let pushes = sent(&relay, "push");
        release_remove.send(()).unwrap();
        remove.join().unwrap();
        pump_until(&mut rt, "the Off press completes", |s| {
            !s.phone_anywhere_link.phone_busy()
                && s.phone_anywhere.as_ref().is_some_and(|p| !p.enabled)
        });
        assert_eq!(sent(&relay, "reset"), 1);
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        assert_eq!(pushes, 1, "the off link must not send a second alert from its held receipt");
    }

    fn headless_phone_window(
        store: locust_core::store::Store,
        relay: &FakeRelay,
    ) -> rune::Runtime<State> {
        let connector = relay.connector();
        headless_window(store, move |link| link.set_test_relay(connector, "https://relay.test", None))
    }

    fn headless_window(
        store: locust_core::store::Store,
        link: impl FnOnce(&mut PhoneAnywhereLink),
    ) -> rune::Runtime<State> {
        let mut rt = headless_window_pending(store, link);
        pump_until(&mut rt, "saved phone state receipt", |s| !s.phone_anywhere_link.phone_busy());
        rt
    }

    #[inline(never)]
    fn headless_state(
        store: locust_core::store::Store,
        link: impl FnOnce(&mut PhoneAnywhereLink),
    ) -> State {
        let mut s = State::default();
        s.browser.initialized = true;
        s.engine = Some(Kind::Native);
        s.settings_panel.phone = Some(off_wifi());
        s.data = Some(store);
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
        // What a browser holding the window hears comes from a stand-in engine: the process's own is shared by every
        // test running beside this one, and their cards would be told (and withdrawn) here.
        s.phone_anywhere_link.desk_engine = Some(Arc::new(|| (Vec::new(), Vec::new())));
        link(&mut s.phone_anywhere_link);
        s
    }

    fn phone_test_view(s: &State, cx: &mut rune::Cx<State>) -> El {
        observe_system_theme(s,cx.system_dark());
        if phone_settings_showing(s) { section(s, &Palette::new(true)) } else { el() }
    }

    fn headless_window_pending(
        store: locust_core::store::Store,
        link: impl FnOnce(&mut PhoneAnywhereLink),
    ) -> rune::Runtime<State> {
        let mut rt = rune::Runtime::new(
            headless_state(store,link), phone_test_view,
            (1200.0, 1400.0), rune::Env::new(true, 1.0),
        );
        rt.update(|s, tx| {
            crate::poll(s, 0.0, tx);
        });
        rt.frame(0.0);
        rt
    }

    fn click_key(rt: &mut rune::Runtime<State>, key: &str) {
        let busy = rt.state.phone_anywhere_link.phone_busy();
        press_key(rt, key);
        if !busy && matches!(key, "phone-switch" | "phone-way-wifi" | "phone-way-anywhere" | "phone-new-code") {
            pump_until(rt, "phone mode/code receipt", |s| !s.phone_anywhere_link.phone_busy());
        }
    }

    // The held worker witnesses use this actual press without observing the
    // answer first; the older settled-state assertions keep their old checks.
    fn press_key(rt: &mut rune::Runtime<State>, key: &str) {
        rt.frame(0.05);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element {key} on screen"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
    }

    fn pump_until(rt: &mut rune::Runtime<State>, what: &str, mut done: impl FnMut(&State) -> bool) {
        // Long enough for a loaded machine: the Mac CI job shares its runner with local builds, and 5 s timed out
        // there (native runs on exec, 6 Dec). The wait ends the moment `done` holds, so a healthy run is unchanged.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !done(&rt.state) {
            assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}");
            rt.update(|s, tx| {
                crate::poll(s, 0.0, tx);
            });
            rt.frame(0.05);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn job255_away_timezone_uses_the_platforms_iana_zone_when_tz_is_absent() {
        for id in ["America/Los_Angeles", "Asia/Kolkata", "Australia/Lord_Howe"] {
            let asked = std::cell::Cell::new(0);
            let tz = scout_away_time_zone_with(None, || {
                asked.set(asked.get()+1);
                Some(id.into())
            }, || None, || None);
            assert_eq!(asked.get(),1,"the platform resolver was asked");
            assert_eq!(tz,id,"keep the IANA id, not a fixed UTC offset");
        }
        assert_eq!(scout_away_time_zone_with(Some("Europe/Paris".into()),
            || panic!("valid explicit TZ wins"), || panic!("must not read file"), || panic!("must not read link")),
            "Europe/Paris");
        let tz = scout_away_time_zone_with(Some("/invalid".into()),||Some("Asia/Kathmandu".into()),
            ||None,||None);
        assert_eq!(tz,"Asia/Kathmandu");
    }

    #[test]
    fn job255_away_timezone_preserves_the_old_unix_fallbacks_and_rejects_invalid_os_answers() {
        assert_eq!(scout_away_time_zone_with(None,||None,||Some(" Europe/Paris\n".into()),
            ||panic!("the first valid file wins")),"Europe/Paris");
        assert_eq!(scout_away_time_zone_with(None,||None,||None,
            ||Some("/usr/share/zoneinfo/America/Chicago".into())),"America/Chicago");
        for bad in [None,Some("".into()),Some("/tmp/not-a-zone".into()),Some("Eastern Standard Time".into()),Some("x".repeat(65))] {
            assert_eq!(scout_away_time_zone_with(None,||bad,||None,||None),"UTC");
        }
    }

    #[derive(Default)]
    struct ScoutGithubFake {
        calls: Mutex<Vec<(Vec<String>, Option<String>)>>,
        merged: AtomicBool,
        closed: AtomicBool,
        non_admin: AtomicBool,
        private: AtomicBool,
        fail_cleanup: AtomicBool,
    }

    impl ScoutAwayGh for ScoutGithubFake {
        fn run(&self, args: &[&str], _cwd: &str, input: Option<&str>) -> Result<String, String> {
            self.calls.lock().unwrap().push((args.iter().map(|s| (*s).to_owned()).collect(), input.map(str::to_owned)));
            let verb = args.first().copied().unwrap_or("");
            let joined = args.join(" ");
            let val = if verb == "repo" {
                serde_json::json!({"nameWithOwner":"acme/app", "visibility":if self.private.load(Ordering::Acquire) { "PRIVATE" } else { "PUBLIC" },
                    "defaultBranchRef":{"name":"main"},
                    "viewerPermission":if self.non_admin.load(Ordering::Acquire) { "WRITE" } else { "ADMIN" }})
            } else if joined.contains("api user") {
                return Ok("person".into());
            } else if joined.contains("/actions/workflows/locust-scout.yml") {
                if self.merged.load(Ordering::Acquire) {
                    serde_json::json!({"path":locust_core::scout_away::AWAY_WORKFLOW_PATH,"state":"active"})
                } else { return Err("Not merged".into()); }
            } else if joined.contains("/contents/") {
                if self.merged.load(Ordering::Acquire) {
                    let text = if joined.contains("yml") {
                        locust_core::scout_away::away_workflow(if self.private.load(Ordering::Acquire) { 2 } else { 1 })
                    } else { include_str!("../../../desktop/resources/scout-away.mjs").into() };
                    return Ok(text);
                }
                return Err("Not merged".into());
            } else if joined.contains("/pulls/12") {
                if joined.ends_with("--jq .state") {
                    return Ok(if self.closed.load(Ordering::Acquire) { "closed" } else { "open" }.into());
                }
                serde_json::json!({"number":12,"html_url":"https://github.com/acme/app/pull/12",
                    "state":if self.closed.load(Ordering::Acquire) { "closed" } else { "open" },
                    "merged":self.merged.load(Ordering::Acquire),
                    "head":{"ref":locust_core::scout_away::AWAY_BRANCH,"repo":{"full_name":"acme/app"}},
                    "base":{"ref":"main","repo":{"full_name":"acme/app"}}})
            } else if joined == "api repos/acme/app/git/ref/heads/main" {
                serde_json::json!({"ref":"refs/heads/main","object":{"type":"commit","sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}})
            } else if joined == "api repos/acme/app/git/commits/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" {
                serde_json::json!({"sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","tree":{"sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}})
            } else if joined == "api repos/acme/app/git/trees/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" {
                serde_json::json!({"sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","truncated":false,
                    "tree":if self.merged.load(Ordering::Acquire){serde_json::json!([{"path":".github","type":"tree","mode":"040000","sha":"cccccccccccccccccccccccccccccccccccccccc"}])}
                    else{serde_json::json!([])}})
            } else if joined == "api repos/acme/app/git/trees/cccccccccccccccccccccccccccccccccccccccc" {
                serde_json::json!({"sha":"cccccccccccccccccccccccccccccccccccccccc","truncated":false,
                    "tree":[{"path":"workflows","type":"tree","mode":"040000","sha":"dddddddddddddddddddddddddddddddddddddddd"}]})
            } else if joined == "api repos/acme/app/git/trees/dddddddddddddddddddddddddddddddddddddddd" {
                serde_json::json!({"sha":"dddddddddddddddddddddddddddddddddddddddd","truncated":false,
                    "tree":if self.merged.load(Ordering::Acquire){serde_json::json!([{"path":"locust-scout.yml","type":"blob","mode":"100644","sha":"eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"}])}
                    else{serde_json::json!([])}})
            } else if joined.contains("/git/ref/heads") {
                return Ok("commit0".into());
            } else if joined.contains("/git/commits/") {
                serde_json::json!({"tree":{"sha":"tree0"}})
            } else if joined.contains("/git/trees") {
                serde_json::json!({"sha":"newtree"})
            } else if joined.contains("/git/commits") {
                serde_json::json!({"sha":"commit1"})
            } else if joined.ends_with("number}") && joined.contains("/pulls") {
                serde_json::json!({"url":"https://github.com/acme/app/pull/12","number":12})
            } else if joined.starts_with("workflow disable") && self.fail_cleanup.load(Ordering::Acquire) {
                return Err("Could not disable".into());
            } else {
                serde_json::json!({})
            };
            Ok(val.to_string())
        }
    }

    fn away_desk(tag: &str, gh: Arc<ScoutGithubFake>) -> (TempRoot, locust_core::store::Store, FakeRelay, rune::Runtime<State>) {
        let (root, store) = temp_store(tag);
        let folder = root.0.join("work");
        std::fs::create_dir_all(&folder).unwrap();
        let relay = FakeRelay::new();
        let connector = relay.connector();
        let mut rt = headless_window(store.clone(), |link| {
            link.away_gh = Some(gh);
            link.set_test_relay(connector, "https://relay.test", None);
        });
        rt.update(move |s, _| s.home.folder_path = Some(folder.to_string_lossy().into_owned()));
        rt.frame(0.05);
        (root, store, relay, rt)
    }

    fn enable_phone_for_scout(rt: &mut rune::Runtime<State>) {
        click_key(rt, "phone-switch");
        pump_until(rt, "phone connected", |s| s.phone_anywhere.as_ref().is_some_and(|phone| phone.enabled && phone.connected));
    }

    fn request_away(rt: &mut rune::Runtime<State>, action: ScoutAwaySet) {
        rt.update(move |s, _| set_scout_away(s, action));
        rt.frame(0.05);
        pump_until(rt, "Scout away request", |s| !s.phone_anywhere_link.away_job.is_pending() && s.phone_anywhere_link.away_status.is_some());
        // Latest can have an untaken answer even when the request finished.
        rt.update(|s, _| { poll(s); });
        rt.frame(0.05);
    }

    fn saved_away(store: &locust_core::store::Store) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(store.root().join(SCOUT_AWAY_FILE)).unwrap()).unwrap()
    }

    fn sealed_result(saved: &serde_json::Value, number: u64, repo: &str, word: &str, wrong_key: bool) -> serde_json::Value {
        use locust_core::scout_away::{AwayFinding, AwayLetter, AwayLetterFrom, AwayLetterKind, seal_away_letter};
        let day = (chrono::Utc::now() - chrono::Duration::days(1)).date_naive();
        let letter = AwayLetter {
            v: 1, kind: AwayLetterKind::Look, at: format!("{day}T{number:02}:00:00Z"),
            repo: repo.into(), read: true,
            found: vec![AwayFinding { key: format!("finding:{number}"), urgency: locust_core::scout::types::ScoutUrgency::Now,
                said: word.into(), detail: None, lines: None, chips: None, url: None }],
            prs: vec![], told: vec![], brief_day: None,
        };
        let other = locust_core::scout_away::new_away_key();
        let key = if wrong_key { other.as_str() } else { saved["key"].as_str().unwrap() };
        let boxed = seal_away_letter(key, &letter, saved["room"].as_str().unwrap(), AwayLetterFrom::Away).unwrap();
        serde_json::json!({"id":format!("{number:013}-aaaaaaaa"), "at":number, "from":"away", "n":boxed.n, "c":boxed.c})
    }

    #[test]
    fn scout_away_launch_respects_the_phone_policy_even_with_a_cached_owner() {
        use locust_core::org_policy::{PolicyState, use_policy_on_this_thread};
        struct ResetPolicy;
        impl Drop for ResetPolicy {
            fn drop(&mut self) { use_policy_on_this_thread(None); }
        }
        let _reset = ResetPolicy;
        let policy = |phone: bool| PolicyState {
            path: "/test/policy.json".into(),
            present: true,
            policy: serde_json::json!({"version": 1, "phone": phone}).as_object().unwrap().clone(),
            error: None,
        };
        let (_root, store) = temp_store("away-launch-policy");
        let mut s = State::default();
        s.data = Some(store);
        s.phone_anywhere_link.away_gh = Some(Arc::new(ScoutGithubFake::default()));

        use_policy_on_this_thread(Some(policy(false)));
        set_scout_away(&mut s, ScoutAwaySet::On);
        assert!(s.phone_anywhere_link.away.is_none(), "phone policy blocks creation of an Away owner");

        use_policy_on_this_thread(Some(policy(true)));
        assert!(ensure_scout_away(&mut s).is_some(), "the same window can construct its owner when allowed");

        use_policy_on_this_thread(Some(policy(false)));
        set_scout_away(&mut s, ScoutAwaySet::On);
        let job = &s.phone_anywhere_link.away_job;
        // With no poll, a forbidden request would either still be pending or have an untaken result.
        assert!(!job.is_pending() && job.take().is_none(), "a cached owner must not start a forbidden launch");
    }

    // case: cannot be turned on without the phone’s way from anywhere
    #[test]
    fn scout_away_refuses_before_github_without_a_phone_room() {
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, _store, relay, mut rt) = away_desk("away-needs-phone", gh.clone());
        request_away(&mut rt, ScoutAwaySet::On);
        assert!(matches!(rt.state.phone_anywhere_link.away_status, Some(ScoutAwayStatus::Off { blocked: Some(_), .. })));
        assert!(gh.calls.lock().unwrap().is_empty());
        assert_eq!(sent(&relay, "away-open"), 0);
    }

    // case: needs an owner or admin of the repository, who can add its secret
    #[test]
    fn scout_away_refuses_a_non_admin_before_opening_a_room() {
        let gh = Arc::new(ScoutGithubFake::default());
        gh.non_admin.store(true, Ordering::Release);
        let (_root, _store, relay, mut rt) = away_desk("away-needs-admin", gh.clone());
        enable_phone_for_scout(&mut rt);
        request_away(&mut rt, ScoutAwaySet::On);
        assert!(matches!(rt.state.phone_anywhere_link.away_status.as_ref(), Some(ScoutAwayStatus::Off { message: Some(message), .. }) if message.contains("Only an owner or admin")));
        assert_eq!(sent(&relay, "away-open"), 0);
        assert_eq!(gh.calls.lock().unwrap().len(), 1);
    }

    // case: puts its settings in the secret on stdin only, and opens a pull request with the workflow and its file
    #[test]
    fn scout_away_opens_a_pr_without_putting_the_secret_on_the_command_line() {
        let gh = Arc::new(ScoutGithubFake::default());
        gh.private.store(true, Ordering::Release);
        let (_root, store, relay, mut rt) = away_desk("away-secret", gh.clone());
        enable_phone_for_scout(&mut rt);
        use locust_core::scout::types::{ScoutChange, ScoutQuietHours};
        rt.state.scout.host.as_ref().unwrap().scout.set(&ScoutChange {
            quiet: Some(Some(ScoutQuietHours { from: 22, to: 7 })),
            brief_at: Some(Some(7)),
            ..ScoutChange::default()
        });
        request_away(&mut rt, ScoutAwaySet::On);
        assert!(matches!(rt.state.phone_anywhere_link.away_status.as_ref(), Some(ScoutAwayStatus::Waiting { pr, .. }) if pr == "https://github.com/acme/app/pull/12"));
        let saved = saved_away(&store);
        assert_eq!(sent(&relay, "away-open"), 1);
        let calls = gh.calls.lock().unwrap();
        let token = saved["token"].as_str().unwrap();
        let key = saved["key"].as_str().unwrap();
        let (args, text) = calls.iter().find(|(args, _)| args.first().map(String::as_str) == Some("secret") && args.get(1).map(String::as_str) == Some("set")).unwrap();
        assert!(args.iter().all(|arg| !arg.contains(token) && !arg.contains(key)));
        assert!(calls.iter().flat_map(|(args, _)| args).all(|arg| !arg.contains(token) && !arg.contains(key)));
        let config: serde_json::Value = serde_json::from_str(text.as_deref().unwrap()).unwrap();
        assert_eq!(config["token"], token);
        assert_eq!(config["key"], key);
        assert_eq!(config["quiet"], serde_json::json!({"from":22, "to":7}));
        assert_eq!(config["briefAt"], 7);
        let tree: serde_json::Value = serde_json::from_str(calls.iter().find(|(args, _)| args.iter().any(|arg| arg.ends_with("/git/trees"))).unwrap().1.as_deref().unwrap()).unwrap();
        assert_eq!(tree["tree"][0]["path"], locust_core::scout_away::AWAY_WORKFLOW_PATH);
        assert_eq!(tree["tree"][0]["content"], locust_core::scout_away::away_workflow(2));
        assert_eq!(tree["tree"][1]["path"], locust_core::scout_away::AWAY_SCRIPT_PATH);
        assert!(tree["tree"][1]["content"].as_str().unwrap().contains("scout-away-entry.ts"));
        let pr: serde_json::Value = serde_json::from_str(calls.iter().find(|(args, _)| args.iter().any(|arg| arg.ends_with("/pulls"))).unwrap().1.as_deref().unwrap()).unwrap();
        assert_eq!(pr["base"], "main");
        assert!(pr["body"].as_str().unwrap().contains("about 360 of the 2,000 free Actions minutes"));
        let frames = relay.frames.lock().unwrap();
        let open = frames.iter().find(|frame| frame["t"] == "away-open").unwrap();
        assert_eq!(open["hash"], locust_core::relay_crypto::sha256_b64url(token));
        assert_ne!(open["hash"], token);
        drop(frames);
        drop(calls);
        assert_eq!(sent(&relay, "post"), 1);
    }

    // case: gives Scout the away looks’ letters in order, a page at a time, and only theirs
    #[test]
    fn the_phone_receiver_refreshes_only_its_authenticated_scout_results() {
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, store, relay, mut rt) = away_desk("away-inbox", gh);
        enable_phone_for_scout(&mut rt);
        request_away(&mut rt, ScoutAwaySet::On);
        let saved = saved_away(&store);
        let first = sealed_result(&saved, 11, "acme/app", "Old valid result", false);
        let last = sealed_result(&saved, 15, "acme/app", "New valid result", false);
        let mut pc = sealed_result(&saved, 12, "acme/app", "Not from the away sender", false);
        pc["from"] = serde_json::json!("pc");
        *relay.away_letters.lock().unwrap() = vec![first, pc,
            sealed_result(&saved, 13, "other/project", "Wrong repository", false),
            sealed_result(&saved, 14, "acme/app", "Wrong key", true),
            last.clone(),
        ];
        relay.push_frame(serde_json::json!({ "t": "letter", "item": last }));
        // The card shows before the cursor is saved: wait for both, or the cursor check races the save.
        pump_until(&mut rt, "native Scout cards from the phone receiver", |s| {
            s.scout.state.as_ref().is_some_and(|st| st.cards.iter().any(|card| card.fact.said == "New valid result"))
                && saved_away(&store)["cursor"] == "0000000000015-aaaaaaaa"
        });
        let scout = &rt.state.scout.host.as_ref().unwrap().scout;
        assert_eq!(scout.state().cards.len(), 2);
        let log: Vec<_> = scout.log().entries.into_iter().filter(|entry| entry.away).map(|entry| entry.at).collect();
        assert_eq!(log.len(), 2);
        assert!(log[0].ends_with("T11:00:00.000Z"), "{log:?}");
        assert!(log[1].ends_with("T15:00:00.000Z"), "{log:?}");
        assert_eq!(saved_away(&store)["cursor"], "0000000000015-aaaaaaaa");
        let frames = relay.frames.lock().unwrap();
        assert!(frames.iter().any(|frame| frame["t"] == "letters" && frame["after"] == "0000000000012-aaaaaaaa"));
        assert!(frames.iter().any(|frame| frame["t"] == "letters" && frame["after"] == "0000000000014-aaaaaaaa"));
    }

    // case: leaves what Scout told only when it changed
    #[test]
    fn a_scout_receipt_is_not_repeated_until_the_saved_findings_change() {
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, store, relay, mut rt) = away_desk("away-receipt", gh);
        enable_phone_for_scout(&mut rt);
        request_away(&mut rt, ScoutAwaySet::On);
        let away = rt.state.phone_anywhere_link.away.as_ref().unwrap();
        away.leave_told();
        assert_eq!(sent(&relay, "post"), 1);
        let result = sealed_result(&saved_away(&store), 11, "acme/app", "A new checked result", false);
        *relay.away_letters.lock().unwrap() = vec![result.clone()];
        relay.push_frame(serde_json::json!({ "t": "letter", "item": result }));
        pump_until(&mut rt, "a changed receipt", |_| sent(&relay, "post") == 2);
        let away = rt.state.phone_anywhere_link.away.as_ref().unwrap();
        away.leave_told();
        assert_eq!(sent(&relay, "post"), 2);
    }

    // case: off: the relay lets it go, the secret is deleted, and the merged workflow is turned off
    #[test]
    fn switching_scout_away_off_cleans_remote_state_and_keeps_an_incomplete_cleanup_retryable() {
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, store, relay, mut rt) = away_desk("away-off", gh.clone());
        enable_phone_for_scout(&mut rt);
        request_away(&mut rt, ScoutAwaySet::On);
        // Exercise cleanup of this installation's admitted workflow, rather
        // than taking over a workflow already on the remote default branch.
        gh.merged.store(true, Ordering::Release);
        probe_away_merge(&mut rt);
        assert!(matches!(rt.state.phone_anywhere_link.away_status, Some(ScoutAwayStatus::On { .. })));
        let away = rt.state.phone_anywhere_link.away.as_ref().unwrap().clone();
        assert!(away.for_phone().is_some());
        gh.fail_cleanup.store(true, Ordering::Release);
        request_away(&mut rt, ScoutAwaySet::Off);
        assert!(matches!(rt.state.phone_anywhere_link.away_status, Some(ScoutAwayStatus::Cleaning { .. })));
        assert!(away.for_phone().is_none());
        assert_eq!(saved_away(&store)["cleanup"]["secret"], true);
        gh.fail_cleanup.store(false, Ordering::Release);
        request_away(&mut rt, ScoutAwaySet::Off);
        assert!(matches!(rt.state.phone_anywhere_link.away_status, Some(ScoutAwayStatus::Off { .. })));
        assert!(!store.root().join(SCOUT_AWAY_FILE).exists());
        let calls = gh.calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|(args, _)| args.first().map(String::as_str) == Some("secret") && args.get(1).map(String::as_str) == Some("delete")).count(), 1);
        assert_eq!(calls.iter().filter(|(args, _)| args.first().map(String::as_str) == Some("workflow") && args.get(1).map(String::as_str) == Some("disable")).count(), 2);
        assert_eq!(sent(&relay, "away-close"), 1);
    }

    fn probe_away_merge(rt: &mut rune::Runtime<State>) {
        let away = rt.state.phone_anywhere_link.away.as_ref().unwrap().clone();
        rt.update(move |s, _| s.phone_anywhere_link.away_job.request((), move |()| away.status_checked(true)));
        rt.frame(0.05);
        pump_until(rt, "Scout away GitHub check", |s| !s.phone_anywhere_link.away_job.is_pending());
        rt.update(|s, _| { poll(s); });
        rt.frame(0.05);
    }

    // case: is on once the pull request is merged, and off when it is closed unmerged
    #[test]
    fn scout_away_checks_the_default_branch_and_cleans_a_closed_unmerged_request() {
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, _store, _relay, mut rt) = away_desk("away-merged", gh.clone());
        enable_phone_for_scout(&mut rt);
        request_away(&mut rt, ScoutAwaySet::On);
        probe_away_merge(&mut rt);
        assert!(matches!(rt.state.phone_anywhere_link.away_status, Some(ScoutAwayStatus::Waiting { .. })));
        gh.merged.store(true, Ordering::Release);
        probe_away_merge(&mut rt);
        assert!(matches!(rt.state.phone_anywhere_link.away_status, Some(ScoutAwayStatus::On { .. })));

        let other = Arc::new(ScoutGithubFake::default());
        let (_root, other_store, relay, mut rt) = away_desk("away-unmerged", other.clone());
        enable_phone_for_scout(&mut rt);
        request_away(&mut rt, ScoutAwaySet::On);
        other.closed.store(true, Ordering::Release);
        probe_away_merge(&mut rt);
        assert!(matches!(rt.state.phone_anywhere_link.away_status.as_ref(),
            Some(ScoutAwayStatus::Off { message: Some(message), .. }) if message.contains("without merging")));
        assert!(!other_store.root().join(SCOUT_AWAY_FILE).exists());
        assert_eq!(sent(&relay, "away-close"), 1);
        assert!(other.calls.lock().unwrap().iter().any(|(args, _)| args.join(" ").starts_with("secret delete")));
    }

    // Job 256 S1: a real previously configured away owner survives the
    // startup worker's unreadable phone marker. Do not fake its receipt or
    // the phone's enable/restore, and never connect either to a real service.
    #[inline(never)]
    fn s1_saved_phone_and_away(gh: Arc<ScoutGithubFake>) -> (TempRoot, locust_core::store::Store) {
        let (root, store, _relay, rt) = away_desk("s1-saved-away", gh.clone());
        let mut rt = Box::new(rt);
        enable_phone_for_scout(&mut rt);
        request_away(&mut rt, ScoutAwaySet::On);
        gh.merged.store(true, Ordering::Release);
        probe_away_merge(&mut rt);
        assert!(matches!(rt.state.phone_anywhere_link.away_status, Some(ScoutAwayStatus::On { .. })));
        dispose(&mut rt.state);
        assert!(store.root().join(PHONE_ANYWHERE_FILE).is_file());
        assert!(store.root().join(SCOUT_AWAY_FILE).is_file());
        (root, store)
    }

    #[inline(never)]
    fn s1_restart_phone(store: &locust_core::store::Store, gh: Arc<ScoutGithubFake>, relay: &FakeRelay) -> Box<rune::Runtime<State>> {
        let connector = relay.connector();
        let folder = store.root().parent().unwrap().join("work");
        let mut rt = Box::new(headless_window(store.clone(), move |link| {
            link.away_gh = Some(gh);
            link.set_test_relay(connector, "https://relay.test", None);
        }));
        rt.update(|s, _| {
            s.home.folder_path = Some(folder.to_string_lossy().into_owned());
            // The Scout setting is visible; this is the same owner its
            // ordinary poll mounts. Do not start a model look.
            let mut scout = crate::scout_cards::ensure_host(s).unwrap().scout.state();
            scout.settings.on = true;
            s.scout.state = Some(scout);
            assert!(ensure_scout_away(s).is_some());
        });
        poll_once(&mut rt);
        rt.invalidate(); rt.frame(0.0);
        rt
    }

    fn s1_phone_read_settled(rt: &mut rune::Runtime<State>) {
        // Poll the real receipt and its Scout owner. Latest may have an
        // untaken answer even with its pending flag already clear.
        pump_until(rt, "phone and away startup receipt", |s| !s.phone_anywhere_link.phone_busy()
            && !s.phone_anywhere_link.away_job.is_pending());
        poll_once(rt);
        rt.invalidate(); rt.frame(0.0);
        pump_until(rt, "follow-on phone and away receipt", |s| !s.phone_anywhere_link.phone_busy()
            && !s.phone_anywhere_link.away_job.is_pending());
        poll_once(rt);
        rt.invalidate(); rt.frame(0.0);
    }

    fn s1_revisit_phone(rt: &mut rune::Runtime<State>) {
        rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Conversation));
        rt.frame(0.0);
        rt.update(|s, _| {
            crate::pages::show(s, crate::pages::Page::Settings);
            s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
            read(s); // Settings panel's actual reload entry
        });
        rt.frame(0.0);
        s1_phone_read_settled(rt);
    }

    fn s1_refused_phone(rt: &rune::Runtime<State>) {
        assert!(rt.state.phone_anywhere.is_none(), "an unreadable receipt is not Off");
        let shown = all_text(&rt.elements());
        assert!(shown.contains("This setting could not be read. It is unchanged."));
        assert!(!shown.contains(OFF), "unknown phone has no Off sentence");
        assert!(!current_phone_control(&rt.elements(), "phone-switch").unwrap().focusable);
        assert!(current_phone_control(&rt.elements(), "phone-open-browser").is_none_or(|button| !button.focusable));
    }

    fn s1_damaged_phone(rt: &rune::Runtime<State>) {
        assert!(rt.state.phone_anywhere.is_none(), "a damaged receipt is not Off");
        let shown = all_text(&rt.elements());
        assert!(shown.contains(DAMAGED_PHONE));
        assert!(!shown.contains(OFF));
        assert!(current_phone_control(&rt.elements(), "phone-switch").unwrap().focusable);
        assert!(current_phone_control(&rt.elements(), "phone-open-browser").is_none_or(|button| !button.focusable));
    }

    #[test]
    fn job256_s1_an_unreadable_phone_on_start_and_revisit_never_cleans_a_saved_away_look() {
        // Include malformed bytes, a type/version error, a syntactically
        // plausible marker whose complete phone record is invalid, and
        // an occupied non-file name (a deterministic read refusal even
        // when the test runner has permission to read ordinary files).
        for damage in ["broken", "version", "no-token", "directory"] {
            let gh = Arc::new(ScoutGithubFake::default());
            let (_root, store) = s1_saved_phone_and_away(gh.clone());
            let marker = store.root().join(PHONE_ANYWHERE_FILE);
            let saved_phone = std::fs::read(&marker).unwrap();
            let away = store.root().join(SCOUT_AWAY_FILE);
            let saved_away = std::fs::read(&away).unwrap();
            match damage {
                "broken" => std::fs::write(&marker, b"{broken").unwrap(),
                "version" => std::fs::write(&marker, b"{\"v\":2}").unwrap(),
                "no-token" => {
                    let mut row: serde_json::Value = serde_json::from_slice(&saved_phone).unwrap();
                    row.as_object_mut().unwrap().remove("token");
                    std::fs::write(&marker, serde_json::to_vec(&row).unwrap()).unwrap();
                }
                "directory" => {
                    std::fs::remove_file(&marker).unwrap();
                    std::fs::create_dir(&marker).unwrap();
                }
                _ => unreachable!(),
            }
            gh.calls.lock().unwrap().clear();
            let relay = FakeRelay::new();
            let mut rt = s1_restart_phone(&store, gh.clone(), &relay);
            s1_phone_read_settled(&mut rt);
            assert_eq!(std::fs::read(&away).ok().as_deref(), Some(saved_away.as_slice()),
                "startup did not preserve the away receipt for {damage}");
            if damage == "directory" { s1_refused_phone(&rt); } else { s1_damaged_phone(&rt); }
            s1_revisit_phone(&mut rt);
            if damage == "directory" { s1_refused_phone(&rt); } else { s1_damaged_phone(&rt); }
            assert_eq!(std::fs::read(&away).ok().as_deref(), Some(saved_away.as_slice()));
            assert!(gh.calls.lock().unwrap().is_empty(), "unknown phone must not reach GitHub");
            assert_eq!(sent(&relay, "reset") + sent(&relay, "away-close") + sent(&relay, "pair-open"), 0);
            assert_eq!(relay.connects.load(Ordering::SeqCst), 0);

            // Deliberate revisit after restoring the real saved bytes
            // recovers the same link without replacing the away setup.
            if damage == "directory" { std::fs::remove_dir(&marker).unwrap(); }
            std::fs::write(&marker, &saved_phone).unwrap();
            s1_revisit_phone(&mut rt);
            pump_until(&mut rt, "restored phone link", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
            assert_eq!(std::fs::read(&away).ok().as_deref(), Some(saved_away.as_slice()));
            assert_eq!(sent(&relay, "reset") + sent(&relay, "away-close"), 0);
            assert!(all_text(&rt.elements()).contains(ON_ANYWHERE));
            dispose(&mut rt.state);
        }
    }

    fn damaged_copies(store: &locust_core::store::Store) -> Vec<std::path::PathBuf> {
        std::fs::read_dir(store.root()).unwrap().filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with(&format!("{PHONE_ANYWHERE_FILE}.damaged-")))
            .map(|e| e.path()).collect()
    }

    #[test]
    fn job256_s1_recovery_is_only_a_press_and_keeps_the_damaged_bytes() {
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, store) = s1_saved_phone_and_away(gh.clone());
        let marker = store.root().join(PHONE_ANYWHERE_FILE);
        let damaged = b"{broken record";
        std::fs::write(&marker, damaged).unwrap();
        let away = std::fs::read(store.root().join(SCOUT_AWAY_FILE)).unwrap();
        gh.calls.lock().unwrap().clear();
        let relay = FakeRelay::new();
        let mut rt = s1_restart_phone(&store, gh.clone(), &relay);
        s1_phone_read_settled(&mut rt);
        s1_revisit_phone(&mut rt);
        assert!(damaged_copies(&store).is_empty());
        assert!(std::fs::read(&marker).unwrap() == damaged);
        assert!(std::fs::read(store.root().join(SCOUT_AWAY_FILE)).unwrap() == away);
        assert_eq!(relay.connects.load(Ordering::SeqCst), 0);
        assert!(all_text(&rt.elements()).contains("The saved phone link is damaged. Turn this on to start a new one; your phones will need to be paired again."));
        assert!(current_phone_control(&rt.elements(), "phone-switch").unwrap().focusable);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "new phone link after deliberate recovery", |s|
            s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        s1_phone_read_settled(&mut rt);
        let kept = damaged_copies(&store);
        assert_eq!(kept.len(), 1);
        assert!(std::fs::read(&kept[0]).unwrap() == damaged);
        assert!(std::fs::read(&marker).unwrap() != damaged);
        s1_revisit_phone(&mut rt);
        assert_eq!(damaged_copies(&store), kept);
        dispose(&mut rt.state);
    }

    #[cfg(unix)]
    #[test]
    fn job256_s1_a_failed_archive_move_keeps_the_damaged_file_and_never_connects() {
        use std::os::unix::fs::PermissionsExt;
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, store) = s1_saved_phone_and_away(gh.clone());
        let marker = store.root().join(PHONE_ANYWHERE_FILE);
        let damaged = b"{broken record";
        std::fs::write(&marker, damaged).unwrap();
        let away = std::fs::read(store.root().join(SCOUT_AWAY_FILE)).unwrap();
        gh.calls.lock().unwrap().clear();
        let relay = FakeRelay::new();
        let mut rt = s1_restart_phone(&store, gh.clone(), &relay);
        s1_phone_read_settled(&mut rt);
        assert!(current_phone_control(&rt.elements(), "phone-switch").unwrap().focusable);
        struct RestoreMode(std::path::PathBuf, std::fs::Permissions);
        impl Drop for RestoreMode {
            fn drop(&mut self) { let _ = std::fs::set_permissions(&self.0, self.1.clone()); }
        }
        let old = std::fs::metadata(store.root()).unwrap().permissions();
        let restore = RestoreMode(store.root().to_path_buf(), old);
        std::fs::set_permissions(store.root(), std::fs::Permissions::from_mode(0o500)).unwrap();
        click_key(&mut rt, "phone-switch");
        s1_phone_read_settled(&mut rt);
        drop(restore);
        assert!(rt.state.phone_anywhere.is_none());
        assert!(std::fs::read(&marker).unwrap() == damaged);
        assert!(damaged_copies(&store).is_empty());
        assert!(std::fs::read(store.root().join(SCOUT_AWAY_FILE)).unwrap() == away);
        assert_eq!(relay.connects.load(Ordering::SeqCst), 0);
        assert!(all_text(&rt.elements()).contains("The damaged phone link could not be moved aside. Nothing was changed."));
        assert!(current_phone_control(&rt.elements(), "phone-switch").unwrap().focusable);
        dispose(&mut rt.state);
    }

    #[test]
    fn job256_s1_a_definitely_absent_phone_still_cleans_the_saved_away_look() {
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, store) = s1_saved_phone_and_away(gh.clone());
        std::fs::remove_file(store.root().join(PHONE_ANYWHERE_FILE)).unwrap();
        gh.calls.lock().unwrap().clear();
        let relay = FakeRelay::new();
        let mut rt = s1_restart_phone(&store, gh.clone(), &relay);
        pump_until(&mut rt, "definite absent phone cleanup", |s|
            matches!(s.phone_anywhere_link.away_status.as_ref(), Some(ScoutAwayStatus::Off { message: Some(message), .. })
                if message.contains("Your phones were turned off")));
        assert!(rt.state.phone_anywhere.as_ref().is_some_and(|a| !a.enabled));
        assert!(all_text(&rt.elements()).contains(OFF));
        assert!(!store.root().join(SCOUT_AWAY_FILE).exists());
        assert!(gh.calls.lock().unwrap().iter().any(|(args, _)| args.first().is_some_and(|arg| arg == "secret")
            && args.get(1).is_some_and(|arg| arg == "delete")));
        assert_eq!(relay.connects.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn job256_s1_unknown_phone_holds_even_the_pending_pr_status_cleanup() {
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, store, _relay, rt) = away_desk("s1-pending-away", gh.clone());
        let mut first = Box::new(rt);
        enable_phone_for_scout(&mut first);
        request_away(&mut first, ScoutAwaySet::On);
        assert!(matches!(first.state.phone_anywhere_link.away_status, Some(ScoutAwayStatus::Waiting { .. })));
        dispose(&mut first.state);
        drop(first);
        let away = store.root().join(SCOUT_AWAY_FILE);
        let saved_away = std::fs::read(&away).unwrap();
        let marker = store.root().join(PHONE_ANYWHERE_FILE);
        std::fs::write(&marker, b"{damaged").unwrap();
        // A checked PR refresh would now ordinarily begin cleanup. Unknown
        // phone ownership must hold that worker, not just skip phone_gone.
        gh.closed.store(true, Ordering::Release);
        gh.calls.lock().unwrap().clear();
        let relay = FakeRelay::new();
        let mut rt = s1_restart_phone(&store, gh.clone(), &relay);
        s1_phone_read_settled(&mut rt);
        s1_damaged_phone(&rt);
        s1_revisit_phone(&mut rt);
        assert_eq!(std::fs::read(&away).ok().as_deref(), Some(saved_away.as_slice()));
        assert!(gh.calls.lock().unwrap().is_empty(), "the due status read was held");
        assert_eq!(sent(&relay, "away-close"), 0);
        assert_eq!(std::fs::read(&marker).unwrap(), b"{damaged");
    }

    // case: stops, and says why, when the phones were turned off and their room is gone
    #[test]
    fn turning_off_the_actual_phone_link_clears_scout_away() {
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, store, _relay, mut rt) = away_desk("away-phone-off", gh);
        enable_phone_for_scout(&mut rt);
        request_away(&mut rt, ScoutAwaySet::On);
        assert!(store.root().join(SCOUT_AWAY_FILE).exists());
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "Scout stopped because its phone went off", |s| {
            matches!(s.phone_anywhere_link.away_status.as_ref(), Some(ScoutAwayStatus::Off { message: Some(message), .. })
                if message.contains("Your phones were turned off"))
        });
        assert!(!store.root().join(SCOUT_AWAY_FILE).exists());
    }

    // ScoutSetting.tsx:66–78,185–199: the status stays held when a
    // phone is turned off; the saved room is checked only by its cleanup.
    #[test]
    fn job217_turning_off_the_phone_checks_the_marker_only_on_its_held_worker() {
        use std::sync::{Mutex, mpsc};
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, store, _relay, rt) = away_desk("away-held-marker", gh);
        let mut rt = Box::new(rt);
        enable_phone_for_scout(&mut rt);
        request_away(&mut rt, ScoutAwaySet::On);
        let (entered, started) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let held = Mutex::new(held);
        let caller = std::thread::current().id();
        rt.state.phone_anywhere_link.away_marker_gate = Some(Arc::new(move || {
            assert_ne!(caller, std::thread::current().id(), "the marker probe belongs to the worker");
            entered.send(()).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        for _ in 0..3 { rt.update(|s, _| { poll_scout_away(s, false); }); }
        assert!(matches!(started.try_recv(), Err(mpsc::TryRecvError::Empty)), "ordinary away polls do not look at the marker");
        click_key(&mut rt, "phone-switch");
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            rt.update(|s, _| { poll(s); });
            match started.try_recv() {
                Ok(()) => break,
                Err(mpsc::TryRecvError::Empty) => {
                    assert!(std::time::Instant::now() < deadline, "phone cleanup did not ask for the marker");
                    std::thread::yield_now();
                }
                Err(mpsc::TryRecvError::Disconnected) => panic!("marker worker was lost"),
            }
        }
        rt.frame(0.05);
        assert!(rt.find("phone-switch").is_some(), "phone settings are still drawn");
        assert!(store.root().join(SCOUT_AWAY_FILE).exists(), "Scout remains held while cleanup has no answer");
        release.send(()).unwrap();
        rt.state.phone_anywhere_link.away_marker_gate = None;
        pump_until(&mut rt, "Scout stopped after marker read", |s| matches!(s.phone_anywhere_link.away_status.as_ref(),
            Some(ScoutAwayStatus::Off { message: Some(message), .. }) if message.contains("Your phones were turned off")));
        assert!(!store.root().join(SCOUT_AWAY_FILE).exists());
    }

    // case: as cards told already, said nowhere else, each look in What Scout saw
    #[test]
    fn away_results_are_silent_saved_cards_with_each_look_in_scout_activity() {
        use locust_core::scout_away::{AwayLetterFrom, SealedAwayBox, open_away_letter, seal_away_letter};
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, store, relay, mut rt) = away_desk("scout-away-activity", gh);
        enable_phone_for_scout(&mut rt);
        request_away(&mut rt, ScoutAwaySet::On);
        let saved = saved_away(&store);
        let old = sealed_result(&saved, 11, "acme/app", "A check failed", false);
        let mut unread = sealed_result(&saved, 12, "acme/app", "Ignored", false);
        let room = saved["room"].as_str().unwrap();
        let key = saved["key"].as_str().unwrap();
        let boxed = SealedAwayBox { n: unread["n"].as_str().unwrap().into(), c: unread["c"].as_str().unwrap().into() };
        let mut letter = open_away_letter(key, &boxed, room, AwayLetterFrom::Away).unwrap();
        letter.read = false;
        letter.found.clear();
        let boxed = seal_away_letter(key, &letter, room, AwayLetterFrom::Away).unwrap();
        unread["n"] = serde_json::json!(boxed.n);
        unread["c"] = serde_json::json!(boxed.c);
        *relay.away_letters.lock().unwrap() = vec![old, unread.clone()];
        relay.push_frame(serde_json::json!({"t":"letter","item":unread}));

        // Wait for the saved cursor, even when the relay worker is slow on a loaded host.
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            poll_scout_away(&mut rt.state, false);
            if saved_away(&store)["cursor"] == "0000000000012-aaaaaaaa" { break; }
            assert!(std::time::Instant::now() < deadline, "Scout did not keep the look");
            std::thread::sleep(Duration::from_millis(10));
        }
        let host = rt.state.scout.host.as_ref().unwrap();
        assert!(host.deps.drain_notifications().is_empty());
        let state = host.scout.state();
        assert_eq!(state.cards.len(), 1);
        let fact = &state.cards[0].fact;
        assert!(fact.chips.as_ref().unwrap().iter().any(|chip| chip.text == "while your PC was off"));
        assert!(host.scout.away_receipt("acme/app").told.contains(&fact.key));
        let entries = host.scout.log().entries;
        assert_eq!(entries.iter().filter(|entry| entry.away).count(), 2);
        assert!(entries.iter().any(|entry| entry.away && entry.github_unread && entry.at.ends_with("T12:00:00.000Z")));
    }

    #[test]
    fn the_phone_state_and_dismiss_routes_use_the_windows_scout() {
        use locust_core::phone_host::answer_phone;
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, store, relay, mut rt) = away_desk("scout-phone-cards", gh);
        enable_phone_for_scout(&mut rt);
        request_away(&mut rt, ScoutAwaySet::On);
        let letter = sealed_result(&saved_away(&store), 11, "acme/app", "A phone-visible finding", false);
        *relay.away_letters.lock().unwrap() = vec![letter.clone()];
        relay.push_frame(serde_json::json!({"t":"letter","item":letter}));
        pump_until(&mut rt, "Scout card came in", |s| s.scout.state.as_ref().is_some_and(|state| !state.cards.is_empty()));

        let calls = phone_calls_with_scout(&mut rt.state, store, Arc::new(|| 0));
        let get = || answer_phone(calls.as_ref(), "GET", "/api/state", None).unwrap();
        let card = get().data["scout"][0].clone();
        assert_eq!(card["said"], "A phone-visible finding");
        let native_id = rt.state.scout.host.as_ref().unwrap().scout.state().cards[0].card_id.clone();
        assert_ne!(card["cardId"], native_id, "long native IDs need a compatible phone alias");
        assert_eq!(get().data["scout"][0]["cardId"], card["cardId"], "aliases are stable across polls");
        assert!(card.get("take").is_none() && card.get("draft").is_none() && card.get("quote").is_none());
        let dismissed = answer_phone(calls.as_ref(), "POST", "/api/scout/dismiss",
            Some(&serde_json::json!({"cardId": card["cardId"]}))).unwrap();
        assert_eq!(dismissed.data["ok"], true);
        assert_eq!(get().data["scout"], serde_json::json!([]));
        assert!(rt.state.scout.host.as_ref().unwrap().scout.state().cards.is_empty());
    }

    #[test]
    fn job253_phone_cannot_confirm_dismissing_a_scout_card_if_the_record_is_unreadable() {
        use locust_core::phone_host::answer_phone;
        use locust_core::scout::store::SCOUT_FILE;
        let (_root,store) = temp_store("job253-phone-scout-receipt");
        let path = store.root().join(SCOUT_FILE);
        let id = "card_0123456789ab";
        let original = serde_json::json!({"cards":[{"cardId":id,"key":"example","said":"Read this card","at":"2026-01-01T12:00:00.000Z"}]}).to_string();
        std::fs::write(&path,original).unwrap();
        let mut s = State::default();
        s.data = Some(store.clone());
        let calls = phone_calls_with_scout(&mut s,store,Arc::new(||0));
        let state = answer_phone(calls.as_ref(),"GET","/api/state",None).unwrap().data;
        assert_eq!(state["scout"][0]["cardId"], id);
        let broken = b"{";
        std::fs::write(&path,broken).unwrap();
        let dismissed = answer_phone(calls.as_ref(),"POST","/api/scout/dismiss",
            Some(&serde_json::json!({"cardId":id}))).unwrap();
        assert_eq!(dismissed.data["ok"], false, "the phone was told the card was dismissed without a saved change");
        assert_eq!(std::fs::read(&path).unwrap(), broken,"an unreadable record must remain untouched");
    }

    #[test]
    fn the_phone_dismiss_route_refuses_an_ambiguous_scout_alias() {
        use locust_core::phone_host::answer_phone;
        use locust_core::scout::store::SCOUT_FILE;
        let (_root, store) = temp_store("scout-phone-alias-collision");
        let legacy = "card_1234567890123456789";
        let ambiguous = phone_scout_id(legacy);
        let unique = "card_0123456789ab";
        assert_ne!(ambiguous, legacy);
        assert_ne!(ambiguous, unique);

        // A migrated card may already have the canonical ID that a legacy card hashes to.
        let path = store.root().join(SCOUT_FILE);
        std::fs::write(path, serde_json::json!({
            "cards": [
                {"cardId": ambiguous, "key": "canonical", "said": "Canonical", "at": "2026-01-03T12:00:00.000Z"},
                {"cardId": legacy, "key": "legacy", "said": "Legacy", "at": "2026-01-02T12:00:00.000Z"},
                {"cardId": unique, "key": "unique", "said": "Unique", "at": "2026-01-01T12:00:00.000Z"}
            ]
        }).to_string()).unwrap();
        let mut s = State::default();
        s.data = Some(store.clone());
        let calls = phone_calls_with_scout(&mut s, store, Arc::new(|| 0));
        let get = || answer_phone(calls.as_ref(), "GET", "/api/state", None).unwrap().data;
        let dismiss = |id: &str| {
            answer_phone(calls.as_ref(), "POST", "/api/scout/dismiss",
                Some(&serde_json::json!({"cardId": id}))).unwrap()
        };

        let before = get();
        assert_eq!(before["scout"].as_array().unwrap().len(), 3);
        assert_eq!(before["scout"][0]["cardId"].as_str(), Some(ambiguous.as_str()));
        assert_eq!(before["scout"][1]["cardId"].as_str(), Some(ambiguous.as_str()));
        let refused = dismiss(&ambiguous);
        assert_eq!(refused.status, 200);
        assert_eq!(refused.data, serde_json::json!({"ok": false}));
        assert_eq!(get()["scout"], before["scout"]);

        let accepted = dismiss(unique);
        assert_eq!(accepted.status, 200);
        assert_eq!(accepted.data, serde_json::json!({"ok": true}));
        assert_eq!(get()["scout"], serde_json::json!(before["scout"].as_array().unwrap()[..2]));
    }

    /// NSURLSession's place, taken by a client that connects nowhere: it answers the PC's auth as the relay does.
    #[cfg(target_os = "macos")]
    #[derive(Default)]
    struct FakeWs {
        urls: std::sync::Mutex<Vec<String>>,
        auths: Arc<std::sync::atomic::AtomicUsize>,
    }

    #[cfg(target_os = "macos")]
    struct FakeWsLine {
        heard: Arc<dyn locust_core::chat_http::WsCallbacks>,
        auths: Arc<std::sync::atomic::AtomicUsize>,
    }

    #[cfg(target_os = "macos")]
    impl locust_core::chat_http::WsConnection for FakeWsLine {
        fn send_text(&self, text: &str) -> Result<(), String> {
            let frame: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
            if frame["t"] == "auth" && frame["as"] == "pc" {
                self.auths.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let heard = self.heard.clone();
                std::thread::spawn(move || heard.on_message(serde_json::json!({ "t": "ok", "as": "pc", "devices": [] }).to_string()));
            }
            Ok(())
        }
        fn close(&self, _code: u16, _reason: &str) {}
    }

    #[cfg(target_os = "macos")]
    impl WsClient for FakeWs {
        fn connect(
            &self,
            url: &str,
            heard: Arc<dyn locust_core::chat_http::WsCallbacks>,
        ) -> Result<Arc<dyn locust_core::chat_http::WsConnection>, String> {
            self.urls.lock().unwrap().push(url.to_owned());
            Ok(Arc::new(FakeWsLine { heard, auths: self.auths.clone() }))
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn on_a_mac_from_anywhere_reaches_the_relay_over_its_websocket_and_says_it_is_connected() {
        let (_root, store) = temp_store("websocket");
        let ws = Arc::new(FakeWs::default());
        let client: Arc<dyn WsClient> = ws.clone();
        let mut rt = headless_window(store, move |link| link.set_test_ws_client(client, "https://relay.test"));
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected over the WebSocket", |s| {
            s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected)
        });
        let room = rt.state.phone_anywhere_link.live.as_ref().and_then(PhoneAnywhere::room).unwrap().1;
        assert_eq!(ws.urls.lock().unwrap().as_slice(), [format!("wss://relay.test/v1/room/{room}")]);
        assert_eq!(ws.auths.load(std::sync::atomic::Ordering::SeqCst), 1);
        let text = all_text(&rt.elements());
        assert!(text.contains("Connected to Locust\u{2019}s relay."), "{text}");
    }

    /// A browser paired by Open in your browser's code, over the window's own fake relay: its device and keys.
    struct DeskBrowser {
        room: String,
        device: String,
        keys: locust_core::relay_crypto::LinkKeys,
    }

    fn pair_desk_browser(rt: &mut rune::Runtime<State>, relay: &FakeRelay) -> DeskBrowser {
        use locust_core::relay_crypto::{Direction, LinkSide, aad_of, device_id_of, link_keys, new_pc_keys, pairing_proof, seal_json};
        // The window's first poll starts its own read of Scout (`scout_cards::ensure_host`). Landing after a browser took
        // the window, it is a change the browser is rightly told (`scout:changed`), one desk frame more than a test counts
        // (harden-1, 27 Nov: 1 of 3 release runs; the read held back 60 ms fails the count every time). It runs on the
        // worker pool every `Latest` in the process shares (four threads), so in the whole-package run it can wait past
        // any deadline here: the same read is made on this thread instead, and the window's own is dropped.
        let scout = rt.state.scout.host.clone().expect("the window's first poll started its Scout");
        rt.state.scout.state_job.cancel();
        rt.state.scout.state = Some(scout.scout.state());
        let url = rt.state.phone_anywhere_link.live.as_ref().and_then(PhoneAnywhere::desk_code).expect("a code for the full window");
        let parts: Vec<String> = url.split("#p=").nth(1).unwrap().split('.').map(str::to_owned).collect();
        let (room, pc_key, secret) = (parts[0].clone(), parts[1].clone(), parts[2].clone());
        let mine = new_pc_keys();
        let device = device_id_of(&mine.public_key);
        let keys = link_keys(&mine.private_key, &pc_key, &room, LinkSide::Device).unwrap();
        let hello = seal_json(
            &keys.seal,
            &serde_json::json!({ "v": 1, "kind": "pair", "proof": pairing_proof(&secret), "name": "Chrome" }),
            &aad_of(&room, &device, Direction::DeviceToPc),
        )
        .unwrap();
        relay.push_frame(serde_json::json!({ "t": "msg", "from": "pairing:p1", "n": hello.n, "c": hello.c, "k": mine.public_key }));
        pump_until(rt, "the browser paired with the full window", |s| {
            s.phone_anywhere.as_ref().is_some_and(|a| a.devices.iter().any(|d| d.desk == Some(true)))
        });
        DeskBrowser { room, device, keys }
    }

    fn desk_frame(relay: &FakeRelay, browser: &DeskBrowser, q: u64, items: serde_json::Value) {
        use locust_core::relay_crypto::{Direction, aad_of, seal_json};
        let boxed = seal_json(
            &browser.keys.seal,
            &serde_json::json!({ "v": 1, "kind": "desk", "s": "browser-session", "q": q, "t": now_ms(), "items": items }),
            &aad_of(&browser.room, &browser.device, Direction::DeviceToPc),
        )
        .unwrap();
        relay.push_frame(serde_json::json!({ "t": "msg", "from": browser.device, "n": boxed.n, "c": boxed.c }));
    }

    /// The desk frames this computer sent the browser, opened, from the `from`th on.
    fn told_desk(relay: &FakeRelay, browser: &DeskBrowser, from: usize) -> Vec<serde_json::Value> {
        use locust_core::relay_crypto::{Direction, aad_of, open_json};
        let frames = relay.frames.lock().unwrap().clone();
        frames
            .iter()
            .filter(|f| f["t"] == "send" && f["to"] == browser.device.as_str())
            .skip(from)
            .filter_map(|f| {
                open_json(
                    &browser.keys.open,
                    f["n"].as_str()?,
                    f["c"].as_str()?,
                    &aad_of(&browser.room, &browser.device, Direction::PcToDevice),
                )
                .ok()
            })
            .filter(|said| said["kind"] == "desk")
            .collect()
    }

    include!("desk_action_mount_tests.rs");
    include!("desk_team_removal_mount_tests.rs");
    include!("desk_conversation_more_mount_tests.rs");
    include!("desk_window_calls_mount_tests.rs");
    include!("desk_voice_mount_tests.rs");
    include!("desk_compare_mount_tests.rs");
    include!("desk_panel_mount_tests.rs");
    include!("desk_project_mount_tests.rs");
    include!("desk_diagram_mount_tests.rs");
    include!("desk_cloud_mount_tests.rs");
    include!("desk_maker_cloud_mount_tests.rs");
    include!("desk_pr_watch_mount_tests.rs");
    include!("desk_folder_switch_mount_tests.rs");
    include!("desk_conversations_mount_tests.rs");
    include!("desk_team_mount_tests.rs");
    include!("desk_local_extras_mount_tests.rs");
    include!("desk_small_reads_mount_tests.rs");
    include!("desk_routines_mount_tests.rs");
    include!("desk_live_mount_tests.rs");

    fn job219_desk_answer(relay:&FakeRelay,browser:&DeskBrowser,id:&str)->Option<serde_json::Value>{
        told_desk(relay,browser,0).into_iter().flat_map(|f|f["items"].as_array().cloned().unwrap_or_default())
            .find(|v|v["kind"]=="res"&&v["id"]==id)
    }
    fn job219_read_value(relay:&FakeRelay,browser:&DeskBrowser,id:&str)->serde_json::Value{
        let answer=job219_desk_answer(relay,browser,id).expect("actual sealed desk reply");
        assert_eq!(answer["ok"],true,"{answer}");
        serde_json::from_str(answer["value"].as_str().unwrap()).unwrap()
    }

    // main/index.ts:9477–9500,7325–7339,9342–9393,9335–9340: a
    // paired browser gets the actual window's project, sidebar and thread,
    // without needing to take the window. No calls are fabricated by test.
    #[test]
    fn job219_desk_boot_reads_the_real_project_roster_and_ledger() {
        use serde_json::json;
        let (root,store)=temp_store("desk-boot-read");
        let project=root.0.join("project");std::fs::create_dir(&project).unwrap();
        let project=std::fs::canonicalize(project).unwrap();
        store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[{
            "teammateId":"t_fixture","name":"Fixture teammate","hue":"lime",
            "role":"Code & Migrations","createdAt":"2026-01-01T00:00:00Z",
            "route":{"runtime":"codex","model":"account-default","mode":"ask"}}],
            "missionOwners":{"m_desk_fixture":"t_fixture"},"missionTitles":{"m_desk_fixture":"A real saved thread"}})).unwrap();
        let mut writer=locust_core::ledger_write::LedgerWriter::create_runtime_with(&store,"m_desk_fixture","A project question","account-default","codex","codex",&[],None,
            &json!({"workspaceId":locust_core::people::workspace_id(&project),"mode":"ask"})).unwrap();
        writer.append("message.delta",json!({"itemId":"reply","operation":"replace","text":"The saved reply","final":true,"evidence":{"runtimeEventType":"fixture","redacted":true}}),None).unwrap();
        writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();drop(writer);
        let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
        click_key(&mut rt,"phone-switch");
        pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|a|a.enabled&&a.connected));
        let browser=pair_desk_browser(&mut rt,&relay);
        rt.update(|s,_|{
            s.home.folder_path=Some(project.to_string_lossy().into_owned());
            let mut known=locust_core::engine_api::PresentationReads::default();known.live_mission_ids=Some(vec![]);
            s.engine_presentation=Some(Arc::new(known));
            s.engine_presentation_known=true;s.engine_presentation_poll=true;
            mirror_desk(s);
        });
        desk_frame(&relay,&browser,1,json!([
            {"kind":"call","id":"app","channel":"app:info","args":"[]"},
            {"kind":"call","id":"team","channel":"teammates:list","args":"[]"},
            {"kind":"call","id":"history","channel":"mission-history:list","args":"[]"},
            {"kind":"call","id":"one","channel":"mission-history:read","args":"[\"m_desk_fixture\"]"},
            {"kind":"call","id":"denied","channel":"terminal:create","args":"[]"}
        ]));
        // The refusal needs no worker, so it can come before the reads do.
        pump_until(&mut rt,"initial desk answers",|_|["app","team","history","one","denied"].iter()
            .all(|id|job219_desk_answer(&relay,&browser,id).is_some()));
        let app=job219_read_value(&relay,&browser,"app");assert_eq!(app["workspacePath"],project.to_string_lossy().as_ref());
        assert_eq!(app["workspaceEmpty"],true);assert_eq!(app["workspaceName"],"project");
        let team=job219_read_value(&relay,&browser,"team");assert_eq!(team["data"]["teammates"][0]["name"],"Fixture teammate");
        assert_eq!(team["data"]["missionOwners"]["m_desk_fixture"],"t_fixture");
        let history=job219_read_value(&relay,&browser,"history");assert_eq!(history["ok"],true,"{history}");
        assert_eq!(history["data"]["missions"][0]["missionId"],"m_desk_fixture");
        let one=job219_read_value(&relay,&browser,"one");assert_eq!(one["ok"],true,"{one}");
        assert_eq!(one["data"]["mission"]["events"][0]["payload"]["text"],"The saved reply");
        assert_eq!(job219_desk_answer(&relay,&browser,"denied").unwrap()["refused"],true);
        assert!(!rt.state.elsewhere_cover.covered,"reads did not claim the window");

        // A later unreadable store refuses rather than make the sidebar empty.
        std::fs::write(store.root().join("teammates.json"),"{damaged").unwrap();
        desk_frame(&relay,&browser,2,json!([{"kind":"call","id":"damaged","channel":"teammates:list","args":"[]"}]));
        pump_until(&mut rt,"refused roster read",|_|job219_desk_answer(&relay,&browser,"damaged").is_some());
        let damaged=job219_read_value(&relay,&browser,"damaged");assert_eq!(damaged["ok"],false,"{damaged}");
        assert_eq!(damaged["error"]["code"],"TEAMMATES_UNAVAILABLE");

        // An unknown engine answer is not a successful empty live list.
        rt.update(|s,_|{s.engine_presentation_known=false;s.engine_presentation_poll=true;mirror_desk(s);});
        desk_frame(&relay,&browser,3,json!([{"kind":"call","id":"unknown","channel":"mission-history:list","args":"[]"}]));
        pump_until(&mut rt,"unknown engine refusal",|_|job219_desk_answer(&relay,&browser,"unknown").is_some());
        assert_eq!(job219_read_value(&relay,&browser,"unknown")["ok"],false);
    }

    // The actual read call over the paired fake socket can be held while
    // the mounted window draws and handles a key. The answer must not land
    // under a different project after that window moves.
    #[test]
    fn job219_desk_read_held_across_project_change_refuses_old_answer() {
        use serde_json::json;
        let (root,store)=temp_store("desk-project-change");let first=root.0.join("before");let second=root.0.join("after");
        std::fs::create_dir(&first).unwrap();std::fs::create_dir(&second).unwrap();
        let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store,&relay));
        click_key(&mut rt,"phone-switch");pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|a|a.enabled&&a.connected));
        let browser=pair_desk_browser(&mut rt,&relay);
        let (entered,heard)=std::sync::mpsc::channel();let (release,wait)=std::sync::mpsc::channel();let wait=Mutex::new(Some(wait));
        rt.update(|s,_|{
            s.home.folder_path=Some(first.to_string_lossy().into_owned());mirror_desk(s);
            s.phone_anywhere_link.desk_reads.lock().unwrap().before_read=Some(Arc::new(move|channel|{
                if channel=="app:info"&&let Some(wait)=wait.lock().unwrap().take(){entered.send(()).unwrap();wait.recv_timeout(Duration::from_secs(30)).unwrap();}
            }));
        });
        std::thread::scope(|scope|{
            let held=scope.spawn(||desk_frame(&relay,&browser,1,json!([{"kind":"call","id":"held","channel":"app:info","args":"[]"}])));
            heard.recv_timeout(Duration::from_secs(30)).unwrap();
            rt.frame(0.05);assert!(rt.find("phone-switch").is_some());
            rt.key(rune::Key::Tab.into());rt.frame(0.05);
            rt.update(|s,_|{s.home.folder_path=Some(second.to_string_lossy().into_owned());mirror_desk(s);
                s.home.folder_path=Some(first.to_string_lossy().into_owned());mirror_desk(s);});
            assert!(job219_desk_answer(&relay,&browser,"held").is_none());
            release.send(()).unwrap();held.join().unwrap();
        });
        pump_until(&mut rt,"old scope refusal",|_|job219_desk_answer(&relay,&browser,"held").is_some());
        let answer=job219_desk_answer(&relay,&browser,"held").expect("refused old read");
        assert_eq!(answer["ok"],false,"{answer}");assert!(answer["message"].as_str().unwrap().contains("folder or profile changed"));
        desk_frame(&relay,&browser,2,json!([{"kind":"call","id":"new","channel":"app:info","args":"[]"}]));
        pump_until(&mut rt,"new scope answer",|_|job219_desk_answer(&relay,&browser,"new").is_some());
        assert_eq!(job219_read_value(&relay,&browser,"new")["workspacePath"],first.to_string_lossy().as_ref());
    }

    #[test]
    fn job219_desk_queue_and_switch_reads_refuse_unclear_or_unreadable_receipts() {
        use serde_json::json;
        use crate::composer::{queue::{QueuedRow,Origin,QUEUE_UNCERTAIN_NOTE},queue_store};
        let (_root,store)=temp_store("desk-queue");let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
        click_key(&mut rt,"phone-switch");pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|a|a.enabled&&a.connected));
        let browser=pair_desk_browser(&mut rt,&relay);rt.update(|s,_|{mirror_desk(s);});
        let row=QueuedRow{id:"one".into(),key:"m_fixture".into(),text:"Queued words".into(),origin:Origin::Person,attachments:vec![],issue:None,restored:false,held:None,retry_at:None,tries:None,wait_for:None,cloud_runtime:None,cloud_after:None};
        queue_store::write_queue(&store,&[row.clone()]).unwrap();
        store.save_json(locust_core::keep_awake::BACKGROUND_FILE,&json!({"keepRunning":true})).unwrap();
        desk_frame(&relay,&browser,1,json!([{"kind":"call","id":"queue","channel":"queued-messages:read","args":"[]"},{"kind":"call","id":"switch","channel":"keep-running:get","args":"[]"}]));
        pump_until(&mut rt,"queue and switch replies",|_|job219_desk_answer(&relay,&browser,"switch").is_some());
        assert_eq!(job219_read_value(&relay,&browser,"queue"),json!({"ok":true,"rows":[{"id":"one","key":"m_fixture","text":"Queued words"}]}));
        assert_eq!(job219_read_value(&relay,&browser,"switch"),json!({"keepRunning":true}));
        let mut held=row.clone();held.held=Some(QUEUE_UNCERTAIN_NOTE.into());
        queue_store::write_queue(&store,&[held]).unwrap();
        desk_frame(&relay,&browser,2,json!([{"kind":"call","id":"held","channel":"queued-messages:read","args":"[]"}]));
        pump_until(&mut rt,"held queue refusal",|_|job219_desk_answer(&relay,&browser,"held").is_some());
        assert_eq!(job219_read_value(&relay,&browser,"held")["ok"],false);
        let mut cloud=row.clone();cloud.cloud_runtime=Some("codex".into());cloud.cloud_after=Some("m_fixture".into());
        queue_store::write_queue(&store,&[cloud]).unwrap();
        desk_frame(&relay,&browser,3,json!([{"kind":"call","id":"cloud","channel":"queued-messages:read","args":"[]"}]));
        pump_until(&mut rt,"cloud queue refusal",|_|job219_desk_answer(&relay,&browser,"cloud").is_some());
        assert_eq!(job219_read_value(&relay,&browser,"cloud")["ok"],false);
        let mut waits=row.clone();waits.wait_for=Some("m_other".into());
        queue_store::write_queue(&store,&[waits]).unwrap();
        desk_frame(&relay,&browser,4,json!([{"kind":"call","id":"waits","channel":"queued-messages:read","args":"[]"}]));
        pump_until(&mut rt,"addressed queue refusal",|_|job219_desk_answer(&relay,&browser,"waits").is_some());
        assert_eq!(job219_read_value(&relay,&browser,"waits")["ok"],false);
        queue_store::write_queue(&store,&[row.clone()]).unwrap();queue_store::write_dispatch(&store,&[],&[row]).unwrap();
        std::fs::write(store.root().join(locust_core::keep_awake::BACKGROUND_FILE),"{broken").unwrap();
        desk_frame(&relay,&browser,5,json!([{"kind":"call","id":"dispatching","channel":"queued-messages:read","args":"[]"},{"kind":"call","id":"broken","channel":"keep-running:get","args":"[]"}]));
        pump_until(&mut rt,"dispatch and switch refusals",|_|job219_desk_answer(&relay,&browser,"broken").is_some());
        assert_eq!(job219_desk_answer(&relay,&browser,"dispatching").unwrap()["ok"],false);
        assert_eq!(job219_desk_answer(&relay,&browser,"broken").unwrap()["ok"],false);
        assert!(job219_desk_answer(&relay,&browser,"dispatching").unwrap()["message"].as_str().unwrap().contains("not confirmed"));
    }

    #[test]
    fn job219_desk_old_profile_link_cannot_read_after_the_window_replaces_it() {
        use serde_json::json;
        let (_root,store)=temp_store("desk-old-profile");let (_next,new_store)=temp_store("desk-new-profile");
        let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store,&relay));
        click_key(&mut rt,"phone-switch");pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|a|a.enabled&&a.connected));
        let browser=pair_desk_browser(&mut rt,&relay);rt.update(|s,_|{mirror_desk(s);});
        desk_frame(&relay,&browser,1,json!([{"kind":"call","id":"old","channel":"teammates:list","args":"[]"}]));
        pump_until(&mut rt,"old profile answer",|_|job219_desk_answer(&relay,&browser,"old").is_some());
        assert_eq!(job219_read_value(&relay,&browser,"old")["ok"],true);
        // The captured old link still exists during profile replacement.
        rt.update(|s,_|{s.data=Some(new_store);mirror_desk(s);});
        desk_frame(&relay,&browser,2,json!([{"kind":"call","id":"after","channel":"teammates:list","args":"[]"}]));
        pump_until(&mut rt,"old profile refusal",|_|job219_desk_answer(&relay,&browser,"after").is_some());
        let answer=job219_desk_answer(&relay,&browser,"after").expect("old profile refusal");
        assert_eq!(answer["ok"],false,"{answer}");assert!(answer["message"].as_str().unwrap().contains("profile changed"));
    }

    // index.ts:6085–6089: the current manager's answer, never a second CLI
    // reader and never its private folder or session identifier.
    #[test]
    fn job219_desk_background_list_keeps_the_manager_receipt_and_refuses_bad_disk() {
        use serde_json::json;
        let (root,store)=temp_store("desk-background");let folder=root.0.join("project");std::fs::create_dir(&folder).unwrap();
        let file=locust_core::native::background_runs_path(&store);
        let relay=FakeRelay::new();let mut rt=Box::new(headless_phone_window(store.clone(),&relay));
        click_key(&mut rt,"phone-switch");pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|a|a.enabled&&a.connected));
        let browser=pair_desk_browser(&mut rt,&relay);
        std::fs::write(&file,json!([{"id":"ad39859a","folder":folder,"sessionId":"private-session","prompt":"A background ask","startedAt":"2026-01-01T00:00:00Z","state":"working"}]).to_string()).unwrap();
        rt.update(|s,_|{let mut manager=locust_core::native::background_runs_for_with_program(&store,"fixture-no-background-program",vec![],vec![]);s.background_runs.runs=manager.list();s.background_runs.watcher=Some(manager);mirror_desk(s);});
        desk_frame(&relay,&browser,1,json!([{"kind":"call","id":"bg","channel":"background:list","args":"[]"}]));
        pump_until(&mut rt,"background reply",|_|job219_desk_answer(&relay,&browser,"bg").is_some());
        let read=job219_read_value(&relay,&browser,"bg");assert_eq!(read[0]["id"],"ad39859a");assert_eq!(read[0]["prompt"],"A background ask");
        assert!(read[0].get("folder").is_none()&&read[0].get("sessionId").is_none());
        // The only manager leaves the window for the next operation. A
        // durable list shrinking meanwhile cannot replace its last receipt.
        let mut manager=None;rt.update(|s,_|{manager=s.background_runs.watcher.take();mirror_desk(s);});
        std::fs::write(&file,"[]").unwrap();
        desk_frame(&relay,&browser,2,json!([{"kind":"call","id":"heldbg","channel":"background:list","args":"[]"}]));
        let deadline=std::time::Instant::now()+Duration::from_secs(30);
        while job219_desk_answer(&relay,&browser,"heldbg").is_none(){assert!(std::time::Instant::now()<deadline,"the sealed background receipt did not arrive");std::thread::yield_now();}
        assert_eq!(job219_read_value(&relay,&browser,"heldbg"),read);
        std::fs::write(&file,"{damaged").unwrap();desk_frame(&relay,&browser,3,json!([{"kind":"call","id":"badbg","channel":"background:list","args":"[]"}]));
        pump_until(&mut rt,"background refusal",|_|job219_desk_answer(&relay,&browser,"badbg").is_some());
        assert_eq!(job219_desk_answer(&relay,&browser,"badbg").unwrap()["ok"],false);
        drop(manager);
    }

    // A completed Scout worker is applied late in the data look, *after*
    // the phone poll. Do not give the browser the earlier value or rely on
    // a second wake: read the actual sealed reply without polling again.
    #[test]
    fn job220_a1_browser_reads_the_last_scout_receipt_before_the_window_rests() {
        use serde_json::json;
        let (_root, store) = temp_store("desk-last-look");
        let relay = FakeRelay::new();
        let mut rt = Box::new(headless_phone_window(store, &relay));
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let browser = pair_desk_browser(&mut rt, &relay);

        let mut after = rt.state.scout.state.clone().expect("Scout's first read");
        after.model_said = Some("The final Scout receipt".into());
        // The genuine host's current generation has already been applied.
        // No late host notification can mask the one staged worker answer.
        let seq = rt.state.scout.host.as_ref().unwrap().deps.state_seq();
        rt.state.scout.state_seq = seq;
        rt.state.scout.state_job.request((), move |_| Ok(after));
        let end = std::time::Instant::now() + Duration::from_secs(30);
        while rt.state.scout.state_job.is_pending() {
            assert!(std::time::Instant::now() < end, "the late Scout reading settles");
            std::thread::yield_now();
        }

        let (looks, _) = crate::desk_reads::window_work();
        // One full application data poll, including the real late Scout
        // landing and the ordinary finished-look publication.
        poll_once(&mut rt);
        assert_eq!(rt.state.scout.state.as_ref().unwrap().model_said.as_deref(), Some("The final Scout receipt"));
        assert_eq!(crate::desk_reads::window_work().0, looks + 1, "one publication, from the completed look");

        desk_frame(&relay, &browser, 1, json!([{"kind":"call","id":"late-scout","channel":"scout:state","args":"[]"}]));
        let end = std::time::Instant::now() + Duration::from_secs(30);
        while job219_desk_answer(&relay, &browser, "late-scout").is_none() {
            assert!(std::time::Instant::now() < end, "the browser reads with the window at rest");
            std::thread::yield_now();
        }
        assert_eq!(job219_read_value(&relay, &browser, "late-scout")["modelSaid"], "The final Scout receipt");
        assert_eq!(crate::desk_reads::window_work().0, looks + 1, "no second data look supplied the answer");
    }

    #[test]
    fn job220_a1_saved_phone_creates_no_second_publication_in_its_look() {
        let (_root, store, _) = job219_alert_store("desk-saved-look");
        let relay = FakeRelay::new();
        let mut s = State::default();
        s.browser.initialized = true;
        s.engine = Some(Kind::Native);
        s.settings_panel.phone = Some(off_wifi());
        s.data = Some(store);
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
        s.phone_anywhere_link.desk_engine = Some(Arc::new(|| (Vec::new(), Vec::new())));
        s.phone_anywhere_link.set_test_relay(relay.connector(), "https://relay.test", None);
        // Do not consume even the first restored receipt before counting.
        let mut rt = Box::new(rune::Runtime::new(
            s, |s, _| if phone_settings_showing(s) { section(s, &Palette::new(true)) } else { el() },
            (1200.0, 1400.0), rune::Env::new(true, 1.0),
        ));
        rt.frame(0.0);
        let end = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            let before = crate::desk_reads::window_work().0;
            poll_once(&mut rt);
            let after = crate::desk_reads::window_work().0;
            assert_eq!(after - before, rt.state.phone_anywhere_link.desk.is_some() as usize,
                "saved link construction must not publish before the end of that look");
            if rt.state.phone_anywhere.as_ref().is_some_and(|phone| phone.connected)
                && !rt.state.phone_anywhere_link.phone_busy() { break; }
            assert!(std::time::Instant::now() < end, "the saved link's receipt arrives");
            std::thread::yield_now();
        }
    }

    // Paired readers need not hold the cover. Exercise the exact beginning
    // and end of a desk look, while no other producer changes its inputs.
    // The build counter is advanced only at the real JSON construction
    // boundary, not by the number of channels or by a dirty flag.
    #[test]
    fn job220_a1_idle_paired_and_active_desk_looks_build_no_json() {
        use serde_json::json;
        let (_root, store) = temp_store("desk-idle-look");
        let relay = FakeRelay::new();
        let mut rt = Box::new(headless_phone_window(store, &relay));
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let browser = pair_desk_browser(&mut rt, &relay);
        rt.update(|s, _| {
            s.home.changelog_read = true;
            s.home.current_version = "0.1.0".into();
            s.home.changelog = vec![crate::changelog::ChangelogEntry {
                version: "0.1.0".into(), date: None, body: "Shipped note".into(),
                big: false, groups: vec![crate::changelog::ChangelogGroup { label: None, text: "A note".into() }],
            }];
            s.keychain_asking = false;
            mirror_desk(s);
        });
        let before = crate::desk_reads::window_work();
        for _ in 0..20 {
            rt.update(|s, _| { poll_desk(s); mirror_desk(s); });
        }
        assert_eq!(crate::desk_reads::window_work(), (before.0 + 20, before.1),
            "twenty unchanged paired looks build no JSON");

        // Browser now holds the window: its live event receipt is also
        // compared before encoding a waiting card, update, theme or Scout.
        rt.state.phone_anywhere_link.desk_engine = Some(Arc::new(|| (
            vec![card("ap_idle", "m_idle")], vec![("m_idle".into(), "npm test".into())],
        )));
        take_window(&mut rt, &relay, &browser);
        let before = crate::desk_reads::window_work();
        for _ in 0..20 {
            rt.update(|s, _| { poll_desk(s); mirror_desk(s); });
        }
        assert_eq!(crate::desk_reads::window_work(), (before.0 + 20, before.1),
            "twenty unchanged active looks build no JSON");

        let before = crate::desk_reads::window_work();
        rt.update(|s, _| { s.keychain_asking = true; poll_desk(s); mirror_desk(s); });
        assert_eq!(crate::desk_reads::window_work(), (before.0 + 1, before.1 + 1),
            "one changed answer rebuilds only that answer");
        desk_frame(&relay, &browser, 2, json!([{"kind":"call","id":"asking","channel":"keychain:asking","args":"[]"}]));
        let end = std::time::Instant::now() + Duration::from_secs(30);
        while job219_desk_answer(&relay, &browser, "asking").is_none() {
            assert!(std::time::Instant::now() < end, "the changed answer reaches the paired browser");
            std::thread::yield_now();
        }
        assert_eq!(job219_read_value(&relay, &browser, "asking"), json!({"asking":true}));
    }

    #[test]
    fn job220_a1_unknown_engine_never_publishes_an_empty_running_list() {
        use serde_json::json;
        let (root, store) = temp_store("desk-unknown-engine");
        let project = root.0.join("project");
        std::fs::create_dir(&project).unwrap();
        let relay = FakeRelay::new();
        let mut rt = Box::new(headless_phone_window(store, &relay));
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let browser = pair_desk_browser(&mut rt, &relay);
        let query = |q, id: &str| {
            desk_frame(&relay, &browser, q, json!([{"kind":"call","id":id,"channel":"mission-history:list","args":"[]"}]));
            let end = std::time::Instant::now() + Duration::from_secs(30);
            while job219_desk_answer(&relay, &browser, id).is_none() {
                assert!(std::time::Instant::now() < end, "the paired history response arrives");
                std::thread::yield_now();
            }
            job219_read_value(&relay, &browser, id)
        };
        rt.update(|s, _| {
            s.home.folder_path = Some(project.to_string_lossy().into_owned());
            let mut known = locust_core::engine_api::PresentationReads::default();
            known.live_mission_ids = Some(vec![]);
            s.engine_presentation = Some(Arc::new(known));
            s.engine_presentation_poll = true;
            s.engine_presentation_known = true;
            mirror_desk(s);
        });
        assert_eq!(query(1, "known-empty")["ok"], true, "the empty project is a readable history");
        rt.update(|s, _| {
            s.engine_presentation_known = false; // the last known receipt still exists
            mirror_desk(s);
        });
        let unknown = query(2, "unknown-engine");
        assert_eq!(unknown["ok"], false, "unknown live state is not an empty running list");
        assert_eq!(unknown["error"]["code"], "HISTORY_UNAVAILABLE");
    }

    #[test]
    fn job220_a1_loaned_background_receipt_cannot_follow_the_window_to_another_folder() {
        use serde_json::json;
        let (root, store) = temp_store("desk-cache-scope");
        let first = root.0.join("first");
        let second = root.0.join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        let relay = FakeRelay::new();
        let mut rt = Box::new(headless_phone_window(store.clone(), &relay));
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let browser = pair_desk_browser(&mut rt, &relay);
        std::fs::write(locust_core::native::background_runs_path(&store),
            json!([{"id":"ad39859a","folder":first,"prompt":"The held run","startedAt":"2026-01-01T00:00:00Z","state":"working"}]).to_string()).unwrap();
        let mut manager = None;
        rt.update(|s, _| {
            s.home.folder_path = Some(first.to_string_lossy().into_owned());
            let mut owned = locust_core::native::background_runs_for_with_program(&store, "fixture-no-background-program", vec![], vec![]);
            s.background_runs.runs = owned.list();
            s.background_runs.watcher = Some(owned);
            mirror_desk(s);
            manager = s.background_runs.watcher.take();
            // A manager out on the worker may not replace its earlier
            // receipt with the absent/incomplete local result.
            s.background_runs.runs.clear();
        });
        let read = |q, id: &str| {
            desk_frame(&relay, &browser, q, json!([{"kind":"call","id":id,"channel":"background:list","args":"[]"}]));
            let end = std::time::Instant::now() + Duration::from_secs(30);
            loop {
                if let Some(answer) = job219_desk_answer(&relay, &browser, id) { return answer; }
                assert!(std::time::Instant::now() < end, "the sealed background read arrives");
                std::thread::yield_now();
            }
        };
        rt.update(|s, _| mirror_desk(s));
        let kept = read(1, "same-folder");
        assert_eq!(kept["ok"], true, "{kept}");
        assert_eq!(job219_read_value(&relay, &browser, "same-folder")[0]["prompt"], "The held run");

        rt.update(|s, _| {
            s.home.folder_path = Some(second.to_string_lossy().into_owned());
            mirror_desk(s);
        });
        let refused = read(2, "other-folder");
        assert_eq!(refused["ok"], false, "a previous project's receipt is not this project's list: {refused}");
        drop(manager);
    }

    #[test]
    fn job253_a_new_relay_disconnect_survives_a_finished_phone_press_on_the_same_poll() {
        let (_root, store) = temp_store("job253-later-disconnect");
        let relay = FakeRelay::new();
        let mut rt = Box::new(headless_phone_window(store, &relay));
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let browser = pair_desk_browser(&mut rt, &relay);
        press_key(&mut rt, &format!("phone-desk-{}",browser.device));
        // Do not let the window consume the completed button receipt yet. The
        // actual relay closes in between the press finishing and the next tick.
        let job = rt.state.phone_anywhere_link.phone_job.as_ref().expect("Full window started its write");
        let end = std::time::Instant::now() + Duration::from_secs(30);
        while job.answer.is_pending() {assert!(std::time::Instant::now() < end); std::thread::yield_now();}
        relay.goes_out_of_reach();
        let live = rt.state.phone_anywhere_link.live.as_ref().unwrap().clone();
        assert!(!live.settings().connected, "the link really disconnected");
        rt.update(|s,tx| {crate::poll(s,0.0,tx);});
        assert!(!rt.state.phone_anywhere.as_ref().unwrap().connected,
            "the older successful press hid the newer relay disconnect");
        assert!(!rt.state.phone_anywhere.as_ref().unwrap().devices.iter().any(|d|d.desk == Some(true)));
    }

    #[test]
    fn the_night_approvals_switch_turns_them_on_and_off_again_through_the_live_link() {
        let (_root, store) = temp_store("night");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        assert!(!rt.state.phone_anywhere.as_ref().unwrap().night_approvals);
        set_night_approvals(&mut rt.state);
        pump_until(&mut rt, "night approvals on receipt", |s| !s.phone_anywhere_link.phone_busy() && s.phone_anywhere.as_ref().unwrap().night_approvals);
        assert!(rt.state.phone_anywhere.as_ref().unwrap().night_approvals, "the first press turns them on");
        assert!(rt.state.phone_anywhere_link.live.as_ref().unwrap().settings().night_approvals);
        set_night_approvals(&mut rt.state);
        pump_until(&mut rt, "night approvals off receipt", |s| !s.phone_anywhere_link.phone_busy() && !s.phone_anywhere.as_ref().unwrap().night_approvals);
        assert!(!rt.state.phone_anywhere.as_ref().unwrap().night_approvals, "the second press turns them off");
    }

    #[test]
    // case: says what the computer is, and who has the window
    // case: lets the window go when the browser that has it may no longer have it
    fn a_browser_with_the_full_window_is_answered_by_this_windows_desk_host_and_covers_it_until_let_go() {
        let (_root, store) = temp_store("desk");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        rt.state.appearance = Some(false);
        rt.state.phone_anywhere_link.computer_name = Some("DESK-PC".into());
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let browser = pair_desk_browser(&mut rt, &relay);

        desk_frame(
            &relay,
            &browser,
            1,
            serde_json::json!([
                { "kind": "hello", "id": "h1" },
                { "kind": "take", "id": "t1" },
                { "kind": "call", "id": "c1", "channel": "appearance:get", "args": "[]" }
            ]),
        );
        pump_until(&mut rt, "the browser has the window", |s| s.elsewhere_cover.covered && !told_desk(&relay, &browser, 0).is_empty());
        assert_eq!(rt.state.elsewhere_cover.device.as_deref(), Some("Chrome"));
        let told = told_desk(&relay, &browser, 0);
        assert_eq!(told.len(), 1, "{told:?}");
        let items = told[0]["items"].as_array().unwrap();
        let hello: serde_json::Value = serde_json::from_str(items[0]["value"].as_str().unwrap()).unwrap();
        assert_eq!(
            hello,
            serde_json::json!({ "version": env!("CARGO_PKG_VERSION"), "computer": "DESK-PC", "theme": "light", "active": "computer" })
        );
        assert_eq!(items[1], serde_json::json!({ "kind": "res", "id": "t1", "ok": true, "value": "true" }));
        let appearance: serde_json::Value = serde_json::from_str(items[2]["value"].as_str().unwrap()).unwrap();
        assert_eq!(appearance["theme"], "light");
        assert_eq!(appearance["resolved"], "light");

        // What the window draws is what the browser reads next.
        rt.state.appearance = Some(true);
        // The window keeps what it draws on its own poll (publish_desk_view): let it poll before the browser asks, or the
        // line's thread can answer from the picture before the change (2 of 6 plain `cargo test` runs did).
        rt.update(|s, tx| {
            crate::poll(s, 0.0, tx);
        });
        // The browser holding the window is told the change as the window is (index.ts:627 `mirrorToDesk`).
        let changed = told_events(&relay, &browser, 1);
        assert_eq!(changed.len(), 1, "{changed:?}");
        assert_eq!((changed[0].0.as_str(), &changed[0].1[0]["resolved"]), ("appearance:changed", &serde_json::json!("dark")));
        desk_frame(&relay, &browser, 2, serde_json::json!([{ "kind": "call", "id": "c2", "channel": "appearance:get", "args": "[]" }]));
        pump_until(&mut rt, "the second read", |_| told_desk(&relay, &browser, 2).len() == 1);
        let again = told_desk(&relay, &browser, 2);
        let appearance: serde_json::Value = serde_json::from_str(again[0]["items"][0]["value"].as_str().unwrap()).unwrap();
        assert_eq!(appearance["resolved"], "dark");

        // Full window taken away from it: the browser is told this computer has it, and the cover comes down.
        let live = rt.state.phone_anywhere_link.live.clone().unwrap();
        live.set_desk(&browser.device, false);
        pump_until(&mut rt, "the cover down", |s| !s.elsewhere_cover.covered && told_desk(&relay, &browser, 3).len() == 1);
        let gone = told_desk(&relay, &browser, 3);
        assert_eq!(gone[0]["items"], serde_json::json!([{ "kind": "taken", "by": "computer" }]));
    }

    #[test]
    // case: holds with why one whose conversation is gone, or that does not open, and leaves a busy one waiting
    fn a_note_written_while_this_computer_was_off_goes_through_the_phones_own_send_and_says_why_not() {
        use locust_core::relay_crypto::{Direction, aad_of, seal_json};
        let (_root, store) = temp_store("notes");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let phone = pair_desk_browser(&mut rt, &relay);
        let note = seal_json(
            &phone.keys.seal,
            &serde_json::json!({ "v": 1, "kind": "note", "nid": "note-written-offline-1", "missionId": "m_not_in_locust", "text": "Run the tests again", "t": now_ms() }),
            &aad_of(&phone.room, &phone.device, Direction::DeviceToPc),
        )
        .unwrap();
        relay.notes.lock().unwrap().push(serde_json::json!({
            "id": format!("{:013}-abcdefgh", now_ms()), "at": now_ms(), "device": phone.device, "n": note.n, "c": note.c
        }));
        relay.push_frame(serde_json::json!({ "t": "notes-changed" }));
        // The phone's own send reads the conversation, finds none, and starts nothing: held as gone (index.ts:10641).
        let collected = || relay.frames.lock().unwrap().iter().find(|f| f["t"] == "notes-collected").cloned();
        pump_until(&mut rt, "the note collected", |_| collected().is_some());
        let said = collected().unwrap();
        assert_eq!(said["notes"], serde_json::json!([]));
        assert_eq!(said["held"][0]["why"], "gone");
        assert_eq!(said["held"][0]["note"], relay.notes.lock().unwrap()[0]["id"]);
    }

    /// A box that keeps a key by turning it round: never the keychain.
    struct TurnedRound;
    impl locust_core::own_models::SecretBox for TurnedRound {
        fn available(&self) -> bool {
            true
        }
        fn seal(&self, text: &str) -> Result<String, String> {
            Ok(text.chars().rev().collect())
        }
        fn open(&self, sealed: &str) -> Result<String, String> {
            Ok(sealed.chars().rev().collect())
        }
    }

    fn sent(relay: &FakeRelay, kind: &str) -> usize {
        relay.frames.lock().unwrap().iter().filter(|f| f["t"] == kind).count()
    }

    #[test]
    fn the_routines_links_reach_the_relay_through_the_phones_own_link_and_its_notice_refreshes_them() {
        let (_root, store) = temp_store("routine-links");
        locust_core::own_models::use_secrets(Arc::new(TurnedRound));
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        crate::routines_panel::open(&mut rt.state);
        let hooks = rt.state.routines.engine.as_ref().expect("the routines' engine").host.hooks().clone();
        let room = rt.state.phone_anywhere_link.live.as_ref().and_then(PhoneAnywhere::room).unwrap().1;
        // The room is the phone link's: a routine not called by a link is told so, never that the relay is missing.
        let state = hooks.state("rt_a", true).unwrap();
        assert_eq!(state.message.as_deref(), Some("Save this routine with When a link is called first."));
        assert_ne!(state.message.as_deref(), Some(locust_core::routine_hooks::MISSING_RELAY));
        // The relay's notice that a link was called (index.ts `hooks: { refresh: syncHooks }`) syncs the links.
        let root = rt.state.data.as_ref().unwrap().root().parent().unwrap().to_path_buf();
        std::fs::create_dir_all(root.join("work")).unwrap();
        std::fs::write(
            root.join("electron").join("teammates.json"),
            serde_json::json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_a", "name": "Reader", "hue": "blue", "role": "Custom", "createdAt": "2026-11-01T00:00:00Z", "folder": root.join("work").to_string_lossy(), "route": {"runtime": "codex", "model": "account-default", "mode": "ask"}}]}).to_string(),
        )
        .unwrap();
        locust_core::routines::save(
            rt.state.data.as_ref().unwrap(),
            serde_json::json!({"name": "Event summary", "teammateId": "tm_a", "steps": ["Summarize the event."], "schedule": {"kind": "hook"}}),
        )
        .unwrap();
        let id = locust_core::routines::list(rt.state.data.as_ref().unwrap()).unwrap()["routines"][0]["routineId"].as_str().unwrap().to_owned();
        relay.push_frame(serde_json::json!({ "t": "hook-letter" }));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while sent(&relay, "hook-letters") == 0 {
            assert!(std::time::Instant::now() < deadline, "the links were never collected");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let opened = relay.frames.lock().unwrap().iter().any(|f| f["t"] == "hook-open" && f["hook"] == id.as_str());
        assert!(opened, "the routine's link was opened at the relay");
        let made = hooks.state(&id, false).unwrap();
        let prefix = format!("https://relay.test/v1/room/{room}/hook/");
        assert!(made.url.as_deref().is_some_and(|url| url.starts_with(&prefix)), "the link is this room's");
    }

    /// A browser given the window, over a window whose appearance is the system's: `theme` says so (shared/appearance.ts).
    #[test]
    fn a_window_that_follows_the_system_theme_says_system_to_a_browser_that_reads_its_appearance() {
        let (_root, store) = temp_store("desk-system");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        rt.state.appearance = None;
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let browser = pair_desk_browser(&mut rt, &relay);
        desk_frame(
            &relay,
            &browser,
            1,
            serde_json::json!([
                { "kind": "take", "id": "t1" },
                { "kind": "call", "id": "c1", "channel": "appearance:get", "args": "[]" }
            ]),
        );
        pump_until(&mut rt, "the read answered", |_| !told_desk(&relay, &browser, 0).is_empty());
        let told = told_desk(&relay, &browser, 0);
        let appearance: serde_json::Value = serde_json::from_str(told[0]["items"][1]["value"].as_str().unwrap()).unwrap();
        assert_eq!(appearance["theme"], "system");
        assert!(matches!(appearance["resolved"].as_str(), Some("light" | "dark")), "{appearance}");
    }

    /// This computer takes the window back from the browser that has it: the browser is told, the host lets go.
    #[test]
    fn taking_the_window_back_on_this_computer_tells_the_browser_that_had_it() {
        let (_root, store) = temp_store("desk-take-back");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let browser = pair_desk_browser(&mut rt, &relay);
        desk_frame(&relay, &browser, 1, serde_json::json!([{ "kind": "take", "id": "t1" }]));
        pump_until(&mut rt, "the browser has the window", |s| s.elsewhere_cover.covered && !told_desk(&relay, &browser, 0).is_empty());
        let host = rt.state.phone_anywhere_link.desk.clone().expect("the window's desk host");
        assert_eq!(host.active().as_deref(), Some(browser.device.as_str()));

        crate::elsewhere_cover::take_back(&mut rt.state);
        pump_until(&mut rt, "the browser told", |_| told_desk(&relay, &browser, 1).len() == 1);
        let gone = told_desk(&relay, &browser, 1);
        assert_eq!(gone[0]["items"], serde_json::json!([{ "kind": "taken", "by": "computer" }]));
        assert_eq!(host.active(), None);
        assert!(!rt.state.elsewhere_cover.covered);
    }

    /// A browser just given the window is handed the approval cards already waiting on this computer
    /// (desk-host.ts `replay: 'approvals'`, with what the window hears as `MissionApprovalRequest`).
    #[test]
    fn a_browser_given_the_window_is_handed_the_cards_already_waiting_on_this_computer() {
        use std::sync::atomic::{AtomicBool, Ordering};
        // The card is the whole process's, and the window counts a card's conversation as live: hold the engine, as every
        // test that runs a turn does, so no other test's window sees it.
        let (_engine_dir, engine_store) = crate::org::tests::temp_store();
        let _engine = locust_core::native::hooks::install(engine_store, None);
        let (_root, store) = temp_store("desk-waiting");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        let stop = Arc::new(AtomicBool::new(false));
        let asking = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let _ = locust_core::native::approvals_channel().ask_browser("m_desk_waiting", "Open a page", "https://example.test/", &|| stop.load(Ordering::SeqCst));
            })
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !locust_core::engine_api::api().waiting().iter().any(|r| r.mission_id == "m_desk_waiting") {
                assert!(std::time::Instant::now() < deadline, "the card never waited");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            click_key(&mut rt, "phone-switch");
            pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
            let browser = pair_desk_browser(&mut rt, &relay);
            desk_frame(
                &relay,
                &browser,
                1,
                serde_json::json!([{ "kind": "take", "id": "t1" }, { "kind": "replay", "id": "r1", "what": "approvals" }]),
            );
            let card = |relay: &FakeRelay, browser: &DeskBrowser| {
                told_desk(relay, browser, 0)
                    .iter()
                    .flat_map(|said| said["items"].as_array().cloned().unwrap_or_default())
                    .filter(|item| item["kind"] == "ev" && item["channel"] == "mission-approval:request")
                    .filter_map(|item| serde_json::from_str::<serde_json::Value>(item["args"].as_str()?).ok())
                    .map(|args| args[0].clone())
                    .find(|card| card["missionId"] == "m_desk_waiting")
            };
            pump_until(&mut rt, "the waiting card told", |_| card(&relay, &browser).is_some());
            let card = card(&relay, &browser).unwrap();
            assert_eq!(card["runtime"], "browser");
            assert_eq!(card["kind"], "connector");
            assert_eq!(card["summary"], "Open a page");
            assert_eq!(card["detail"], "https://example.test/");
            assert!(card["approvalId"].as_str().is_some_and(|id| !id.is_empty()), "{card}");
        }));
        stop.store(true, Ordering::SeqCst);
        asking.join().unwrap();
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }

    /// What the PC answered the relay for one app's request.
    fn answered(relay: &FakeRelay, ask: &str) -> serde_json::Value {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let found = relay.frames.lock().unwrap().iter().find(|f| f["t"] == "mcp-answer" && f["ask"] == ask).cloned();
            if let Some(found) = found {
                return found;
            }
            assert!(std::time::Instant::now() < deadline, "no answer to an app's request");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn an_organization_that_turns_off_other_apps_or_the_phone_keeps_from_anywhere_off_and_says_which() {
        // Lane check (26 Nov): index.ts createRemoteMcp's refusal, `otherApps` first, then `phone`.
        struct Back;
        impl Drop for Back {
            fn drop(&mut self) {
                locust_core::org_policy::use_policy_on_this_thread(None);
            }
        }
        let _back = Back;
        let off = |setting: &str| {
            locust_core::org_policy::use_policy_on_this_thread(Some(locust_core::org_policy::PolicyState {
                path: "/test/policy.json".into(),
                present: true,
                policy: [(setting.to_owned(), serde_json::json!(false))].into_iter().collect(),
                error: None,
            }));
        };
        let (_root, store) = temp_store("apps-anywhere-policy");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let remote = crate::remote_mcp_card::made(&rt.state).expect("the window's pairing");
        off("otherApps");
        let refused = remote.set_enabled(&serde_json::json!(true));
        assert!(!refused.enabled);
        assert_eq!(refused.message.as_deref(), Some("Access from other AI apps, the locust command and editors is off. Set by your organization (otherApps in /test/policy.json). Nothing was started."));
        off("phone");
        let refused = remote.set_enabled(&serde_json::json!(true));
        assert!(!refused.enabled);
        assert_eq!(refused.message.as_deref(), Some("Phone pairing is off. Set by your organization (phone in /test/policy.json). Nothing was started."));
        assert_eq!(sent(&relay, "mcp-open"), 0, "the relay is never told it may take apps");
    }

    #[test]
    fn an_app_from_anywhere_signs_in_and_uses_the_doors_own_tools_through_the_phones_link_until_from_anywhere_is_off() {
        let (_root, store) = temp_store("apps-anywhere");
        let root = store.root().parent().unwrap().to_path_buf();
        std::fs::create_dir_all(root.join("work")).unwrap();
        std::fs::write(
            root.join("electron").join("teammates.json"),
            serde_json::json!({"schemaVersion": 1, "teammates": [{"teammateId": "tm_a", "name": "Reader", "hue": "blue", "role": "Custom", "createdAt": "2026-11-01T00:00:00Z", "folder": root.join("work").to_string_lossy(), "route": {"runtime": "codex", "model": "account-default", "mode": "plan"}}]}).to_string(),
        )
        .unwrap();
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let remote = crate::remote_mcp_card::made(&rt.state).expect("the window's pairing");
        // On only with the phone link's room as the address, and the relay told it may take apps.
        assert!(remote.set_enabled(&serde_json::json!(true)).enabled, "turned on over the phone link");
        assert_eq!(sent(&relay, "mcp-open"), 1);
        let room = rt.state.phone_anywhere_link.live.as_ref().and_then(PhoneAnywhere::room).unwrap().1;
        assert_eq!(rt.state.phone_anywhere_link.mcp_relay().address(), Some(format!("https://relay.test/v1/room/{room}/mcp")));

        // An app signs in the way the relay passes it on, and the person allows its card.
        let redirect = "https://claude.ai/api/mcp/auth_callback";
        let verifier = locust_core::relay_crypto::random_text(32);
        let challenge = locust_core::relay_crypto::sha256_b64url(&verifier);
        let connect = serde_json::json!({"client_id": "client_1", "client": "Claude", "redirect": redirect, "challenge": challenge, "match": "123456"});
        relay.push_frame(serde_json::json!({ "t": "mcp-ask", "ask": "Ask_one-16-chars", "kind": "connect", "body": connect.to_string() }));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let card = loop {
            if let Some(card) = remote.look().asking.first().cloned() {
                break card;
            }
            assert!(std::time::Instant::now() < deadline, "no card");
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert_eq!((card.name.as_str(), card.host.as_str()), ("Claude", "claude.ai"));
        remote.answer_sign_in(&card.request, true);
        let signed: serde_json::Value = serde_json::from_str(answered(&relay, "Ask_one-16-chars")["body"].as_str().unwrap()).unwrap();
        let code = signed["code"].as_str().expect("a code").to_owned();
        let token = serde_json::json!({"grant_type": "authorization_code", "code": code, "code_verifier": verifier, "client_id": "client_1", "redirect_uri": redirect});
        relay.push_frame(serde_json::json!({ "t": "mcp-ask", "ask": "Ask_two-16-chars", "kind": "token", "body": token.to_string() }));
        let keys = answered(&relay, "Ask_two-16-chars");
        assert_eq!(keys["status"], 200);
        let keys: serde_json::Value = serde_json::from_str(keys["body"].as_str().unwrap()).unwrap();
        let key = keys["access_token"].as_str().expect("a key").to_owned();

        // Its call is the door's own list_teammates, in Ask: each teammate's own mode is off.
        let call = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "list_teammates", "arguments": {}}});
        relay.push_frame(serde_json::json!({ "t": "mcp-ask", "ask": "Ask_three-16char", "kind": "call", "body": call.to_string(), "auth": key }));
        let reply = answered(&relay, "Ask_three-16char");
        assert_eq!(reply["status"], 200);
        let reply: serde_json::Value = serde_json::from_str(reply["body"].as_str().unwrap()).unwrap();
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        let body = text.strip_prefix(concat!("Answered by Locust Native ", env!("CARGO_PKG_VERSION"), " (preview)\n"))
            .expect("the MCP reply identifies this Native build before its list");
        let listed: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!((listed[0]["name"].as_str(), listed[0]["runs_in"].as_str()), (Some("Reader"), Some("ask")));

        // From anywhere off turns this off too (index.ts `changed`).
        click_key(&mut rt, "phone-switch");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while remote.look().enabled {
            assert!(std::time::Instant::now() < deadline, "still on after From anywhere was turned off");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(remote.look().apps.is_empty());
    }

    #[test]
    fn a_late_apps_sync_only_opens_each_phone_connection_once() {
        let (_root, store) = temp_store("apps-sync");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.connected));

        let remote = crate::remote_mcp_card::made(&rt.state).expect("the window's pairing");
        assert!(remote.set_enabled(&serde_json::json!(true)).enabled);
        // Force the observed ordering: the real auth callback runs after the setting's open
        // is acknowledged, rather than relying on the host to schedule it late enough.
        let callback = ServeMcp(rt.state.phone_anywhere_link.shared.mcp.clone());
        callback.sync();
        assert_eq!(sent(&relay, "mcp-open"), 1, "late sync must not advertise the same opening twice");

        assert!(!remote.set_enabled(&serde_json::json!(false)).enabled);
        assert!(remote.set_enabled(&serde_json::json!(true)).enabled);
        assert_eq!(sent(&relay, "mcp-open"), 2, "an explicit close needs a fresh open");

        // Drop the actual socket, not the preference. The next authentication must advertise again.
        let old = relay.callbacks.lock().unwrap().clone().expect("authenticated socket");
        old.on_close();
        pump_until(&mut rt, "a new authenticated socket", |s| {
            relay.connects.load(std::sync::atomic::Ordering::SeqCst) == 2
                && s.phone_anywhere_link.live.as_ref().is_some_and(PhoneAnywhere::connected)
        });
        callback.sync();
        assert_eq!(sent(&relay, "mcp-open"), 3, "the old socket cannot cache the new one's open");
    }

    #[test]
    fn apps_can_be_enabled_after_the_relay_refuses_one_open() {
        use std::sync::atomic::Ordering;

        let (_root, store) = temp_store("apps-not-open-yet");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.connected));
        let remote = crate::remote_mcp_card::made(&rt.state).expect("the window's pairing");

        relay.refuse_next_mcp_open.store(true, Ordering::SeqCst);
        assert!(!remote.set_enabled(&serde_json::json!(true)).enabled);
        assert_eq!(sent(&relay, "mcp-open"), 1, "the refused open was tried");
        assert!(remote.set_enabled(&serde_json::json!(true)).enabled);
        assert_eq!(sent(&relay, "mcp-open"), 2, "a refused open did not authorize a later opening");
    }

    /// The window's phone link tells Use from anywhere that the room is taken (SharedLink::occupied): a second app
    /// whose sign-in the relay refuses says so on Settings before anything is switched on, and tries no opening.
    #[test]
    fn a_room_another_locust_holds_is_named_on_settings_without_an_opening() {
        use std::sync::atomic::Ordering;

        let (_root, store) = temp_store("room-taken");
        let relay = FakeRelay::new();
        relay.room_taken.store(true, Ordering::SeqCst);
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        let remote = crate::remote_mcp_card::made(&rt.state).expect("the window's pairing");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while remote.look().message.as_deref() != Some(locust_core::remote_mcp::OTHER_LOCUST) {
            assert!(std::time::Instant::now() < deadline, "Settings never named the other Locust: {:?}", remote.look());
            rt.frame(0.05);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!remote.look().enabled);
        assert!(!remote.set_enabled(&serde_json::json!(true)).enabled);
        assert_eq!(sent(&relay, "mcp-open"), 0, "a taken room is not asked to open");
    }

    #[test]
    fn switching_from_anywhere_on_creates_live_phone_anywhere_and_off_drops_it() {
        let (_root, store) = temp_store("toggle");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);

        // Starts off: no live PhoneAnywhere, settings report disabled.
        assert!(!rt.state.phone_anywhere_link.is_live());
        assert_eq!(rt.state.phone_anywhere.as_ref().map(|a| a.enabled), Some(false));
        assert_eq!(relay.connects.load(std::sync::atomic::Ordering::SeqCst), 0);

        // Switch ON in the headless window: creates live PhoneAnywhere and pushes connected settings into State.
        click_key(&mut rt, "phone-switch");
        assert!(rt.state.phone_anywhere_link.is_live(), "PhoneAnywhere should be live after switching on");
        pump_until(&mut rt, "connected settings in State", |s| {
            s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected)
        });
        assert!(rt.state.phone_anywhere.as_ref().and_then(|a| a.code.as_ref()).is_some());
        let text = all_text(&rt.elements());
        assert!(text.contains("On, from anywhere. Your phone reaches Locust"), "{text}");
        assert!(text.contains("Connected to Locust\u{2019}s relay."), "{text}");

        // Switch OFF in the headless window: drops PhoneAnywhere and updates State to off.
        click_key(&mut rt, "phone-switch");
        assert!(!rt.state.phone_anywhere_link.is_live(), "PhoneAnywhere should be dropped after switching off");
        assert_eq!(rt.state.phone_anywhere.as_ref().map(|a| a.enabled), Some(false));
        assert!(relay.closed.load(std::sync::atomic::Ordering::SeqCst));
        let text_off = all_text(&rt.elements());
        assert!(text_off.contains("Turn it on to check on your teammates from your phone"), "{text_off}");
    }

    // phone-anywhere.ts:430,832,848: Off with no line to the relay cannot reset the room there, so its token is kept and
    // the reset sent as soon as there is a line, at the next start too. Until then called links would go on taking calls.
    #[test]
    fn turned_off_without_a_connection_the_relay_is_asked_again_at_the_next_start() {
        let (_root, store) = temp_store("off-offline");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store.clone(), &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        relay.goes_out_of_reach();
        pump_until(&mut rt, "the line to be gone", |s| s.phone_anywhere.as_ref().is_some_and(|a| !a.connected));

        click_key(&mut rt, "phone-switch");
        let file = store.root().join(PHONE_ANYWHERE_FILE);
        let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(kept["closing"], true, "the room's token is kept to reset it with");
        assert_eq!(kept["devices"], serde_json::json!([]), "and no phone's keys");
        assert_eq!(sent(&relay, "reset"), 0);
        assert!(rt.state.phone_anywhere_link.is_live(), "it goes on asking for a line");
        // On again waits for the old room to be let go.
        click_key(&mut rt, "phone-switch");
        assert!(rt.state.phone_anywhere.as_ref().is_some_and(|a| !a.enabled && a.message.as_deref() == Some("Turning off...")));
        assert!(all_text(&rt.elements()).contains("Turning off..."), "the switch says why it did not go on");
        // Asked for from a phone page on Wi-Fi, that page stays: its replacement did not open.
        rt.update(|s, _| s.settings_panel.phone.as_mut().unwrap().enabled = true);
        rt.frame(0.05);
        click_key(&mut rt, "phone-way-anywhere");
        assert!(rt.state.phone_anywhere.as_ref().is_some_and(|a| !a.enabled));
        assert!(rt.state.settings_panel.phone.as_ref().unwrap().enabled, "Wi-Fi is not turned off for nothing");
        rt.update(|s, tx| crate::on_close(s, tx));
        assert!(file.exists());

        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        pump_until(&mut rt, "the room to be let go", |_| !file.exists());
        assert_eq!(sent(&relay, "reset"), 1);
        assert_eq!(sent(&relay, "pair-open"), 0, "nothing is opened on a room being let go");
        pump_until(&mut rt, "off, and nothing more to say", |s| {
            s.phone_anywhere.as_ref().is_some_and(|a| !a.enabled && a.message.is_none())
        });
    }

    // case: apps/desktop/src/main/index.ts:10737,10776 (c29efbfd1);
    // remote-mcp.ts:198,342,374 deny pending sign-ins on Off and quit.
    fn settles_app_cards_before_leaving_anywhere(disable: bool) {
        use std::time::{Duration, Instant};
        let (_root, store) = temp_store("pending-app-cards");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let remote = crate::remote_mcp_card::made(&rt.state).expect("the window's pairing");
        assert!(remote.set_enabled(&serde_json::json!(true)).enabled);
        let body = serde_json::json!({
            "client_id": "synthetic-app", "redirect": "https://example.test/callback",
            "challenge": "a".repeat(43), "match": "123456"
        });
        for ask in ["Ask_one-16-chars", "Ask_two-16-chars"] {
            relay.push_frame(serde_json::json!({ "t": "mcp-ask", "ask": ask, "kind": "connect", "body": body.to_string() }));
        }
        pump_until(&mut rt, "both pending app cards", |_| remote.look().asking.len() == 2);
        // A broken teardown cannot hang the test for the full real card lifetime.
        let rescue = remote.clone();
        let (finished, deadline) = std::sync::mpsc::channel();
        let backstop = std::thread::spawn(move || {
            if deadline.recv_timeout(Duration::from_millis(1500)).is_err() {
                rescue.dispose();
            }
        });
        let started = Instant::now();
        if disable {
            click_key(&mut rt, "phone-switch");
        } else {
            rt.update(|s, tx| crate::on_close(s, tx));
        }
        let elapsed = started.elapsed();
        let _ = finished.send(());
        backstop.join().unwrap();
        assert!(elapsed < Duration::from_millis(1500), "leaving waits for the app card: {elapsed:?}");
        assert!(remote.look().asking.is_empty(), "both pending cards are removed");
        for ask in ["Ask_one-16-chars", "Ask_two-16-chars"] {
            let answer = answered(&relay, ask);
            assert_eq!(answer["status"], 403);
            assert_eq!(answer["body"], r#"{"error":"denied"}"#);
        }
    }

    #[test]
    fn close_denies_pending_app_cards_before_joining_the_relay() {
        settles_app_cards_before_leaving_anywhere(false);
    }

    #[test]
    fn turning_anywhere_off_denies_pending_app_cards_before_closing_the_line() {
        settles_app_cards_before_leaving_anywhere(true);
    }

    #[test]
    fn window_restores_saved_from_anywhere_at_start_and_disposes_on_close() {
        let (_root, store) = temp_store("start");
        let relay1 = FakeRelay::new();
        let mut rt1 = headless_phone_window(store.clone(), &relay1);
        click_key(&mut rt1, "phone-switch");
        pump_until(&mut rt1, "first window connected", |s| {
            s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected)
        });
        // Close window (keeping phone-relay.json on disk, as quitting does).
        rt1.update(|s, tx| crate::on_close(s, tx));
        assert!(!rt1.state.phone_anywhere_link.is_live());
        assert!(store.root().join(PHONE_ANYWHERE_FILE).exists());

        // New headless window starts with saved phone-relay.json: creates PhoneAnywhere at start and connects.
        let relay2 = FakeRelay::new();
        let mut rt2 = headless_phone_window(store, &relay2);
        assert!(rt2.state.phone_anywhere_link.is_live(), "saved From anywhere should be live at start");
        pump_until(&mut rt2, "restored window connected", |s| {
            s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected)
        });
        assert_eq!(relay2.connects.load(std::sync::atomic::Ordering::SeqCst), 1);

        // Switching to Only on this Wi-Fi while on drops PhoneAnywhere.
        click_key(&mut rt2, "phone-way-wifi");
        assert!(!rt2.state.phone_anywhere_link.is_live(), "switching to Wi-Fi should drop PhoneAnywhere");
        assert_eq!(rt2.state.phone_anywhere.as_ref().map(|a| a.enabled), Some(false));
    }

    #[test]
    fn unavailable_wifi_does_not_turn_off_an_existing_anywhere_link() {
        let (_root, store) = temp_store("unsupported-wifi");
        let relay = FakeRelay::new();
        let connector = relay.connector();
        let mut rt = Box::new(headless_window(store, move |link| {
            link.wifi_platform_available = Some(false);
            link.set_test_relay(connector, "https://relay.test", None);
        }));
        click_key(&mut rt, "phone-way-wifi");
        assert!(!rt.state.phone_picked_wifi);
        assert!(all_text(&rt.elements()).contains("Only on this Wi-Fi is not available on this system yet."));
        // A previously selected Wi-Fi mode still reaches the actual switch road.
        rt.update(|s, _| {
            s.phone_picked_wifi = true;
            // A prior chooser refusal must not satisfy the switch's own receipt.
            s.phone_anywhere_link.settings_failure = None;
        });
        rt.frame(0.0);
        // The old drawn warning can animate out; it is no longer the held receipt.
        assert!(rt.state.phone_anywhere_link.settings_failure.is_none());
        assert!(rt.accessibility_action("phone-switch", rune::accesskit::Action::Click, None));
        rt.frame(0.0);
        assert_eq!(rt.state.phone_anywhere_link.settings_failure, Some("Only on this Wi-Fi is not available on this system yet."));
        assert!(!rt.state.phone_anywhere.as_ref().is_some_and(|a| a.enabled));
        assert!(!rt.state.phone_anywhere_link.phone_busy());
        assert!(all_text(&rt.elements()).contains("Only on this Wi-Fi is not available on this system yet."));
        rt.update(|s, _| s.phone_picked_wifi = false);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        click_key(&mut rt, "phone-way-wifi");
        assert!(rt.state.phone_anywhere.as_ref().is_some_and(|a| a.enabled));
        assert!(rt.state.phone_anywhere_link.is_live());
        assert_eq!(sent(&relay, "reset"), 0);
        assert!(!rt.state.phone_anywhere_link.phone_busy());
        assert!(all_text(&rt.elements()).contains("Only on this Wi-Fi is not available on this system yet."));
    }

    // The real host's command can be held without waiting on the window
    // thread. The red/synchronous variant is allowed to return, then fails
    // the worker-identity assertion rather than hanging in the test.
    fn held_phone_call() -> (
        Arc<dyn Fn() + Send + Sync>,
        std::sync::mpsc::Receiver<std::thread::ThreadId>,
        std::sync::mpsc::Sender<()>,
    ) {
        let (entered, enter) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel();
        let released = Mutex::new(released);
        let ui = std::thread::current().id();
        let hold = Arc::new(move || {
            let worker = std::thread::current().id();
            let _ = entered.send(worker);
            if worker != ui { let _ = released.lock().unwrap().recv_timeout(Duration::from_secs(30)); }
        });
        (hold, enter, release)
    }

    fn current_phone_control<'a>(els: &'a [rune::ElementInfo], key: &str) -> Option<&'a rune::ElementInfo> {
        els.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key))
    }

    fn current_phone_note(rt: &rune::Runtime<State>, key: &str, note: &str) -> bool {
        current_phone_control(&rt.elements(), key).is_some_and(|e| e.text.as_deref() == Some(note))
    }

    fn phone_window_answers_help(rt: &mut rune::Runtime<State>) {
        rt.update(|_, tx| tx.focus_key("how-it-works-phone"));
        rt.frame(0.05);
        assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("how-it-works-phone") && e.focused));
        rt.key(rune::Key::Text(" ".into()).into());
        rt.frame(0.05);
        assert!(current_phone_control(&rt.elements(), "how-it-works-phone-text").is_some(), "window answers a real key while the phone request is held");
    }

    fn wait_phone_wake(rt: &mut rune::Runtime<State>, wake: &std::sync::mpsc::Receiver<()>, done: impl Fn(&rune::Runtime<State>) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(30);
        // No new input, timer or sleeping loop: only the worker's own wake.
        while !done(rt) {
            wake.recv_timeout(end.saturating_duration_since(std::time::Instant::now())).expect("the phone worker wakes the window");
            rt.update(|s, tx| { crate::poll(s, 0.0, tx); });
            rt.frame(0.0);
            assert!(std::time::Instant::now() < end, "phone receipt not painted");
        }
    }

    // PhoneSettings.tsx:76–81,119, main/index.ts:10715–10721. Turning
    // off an existing room waits for the reset, never on the window.
    #[test]
    fn job211_phone_mode_waits_for_its_reset_without_holding_the_window() {
        let (_root, store) = temp_store("held-mode");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let (send, wake) = std::sync::mpsc::channel();
        rt.update(|s, _| setup(s, Arc::new(move || { let _ = send.send(()); })));
        let (hold, enter, release) = held_phone_call();
        *relay.pair_open_hold.lock().unwrap() = Some(hold);
        press_key(&mut rt, "phone-switch");
        assert_ne!(enter.recv_timeout(Duration::from_secs(30)).expect("the reset reaches the relay"), std::thread::current().id());
        assert!(current_phone_note(&rt, "phone-lede", ON_ANYWHERE), "the old mode stays painted until the reset answers");
        assert!(!current_phone_control(&rt.elements(), "phone-switch").unwrap().focusable);
        assert!(rt.state.phone_anywhere_link.shared.live().is_none(), "called links lose the old room's authority immediately");
        press_key(&mut rt, "phone-switch");
        assert!(enter.try_recv().is_err(), "second press starts nothing");
        phone_window_answers_help(&mut rt);
        while wake.try_recv().is_ok() {}
        release.send(()).unwrap();
        wait_phone_wake(&mut rt, &wake, |rt| !rt.state.phone_anywhere_link.phone_busy()
            && current_phone_note(rt, "phone-lede", OFF));
        assert_eq!(sent(&relay, "reset"), 1);
        assert!(!rt.state.phone_anywhere_link.is_live());
        assert!(relay.closed.load(Ordering::Acquire));
        assert!(current_phone_control(&rt.elements(), "phone-switch").unwrap().focusable);
    }

    // index.ts:10816–10817 loads the saved host at startup without a
    // renderer wait. Preserve the room and publish it before the first
    // reconnect, including while the real connector itself is held.
    #[test]
    fn job211_saved_phone_restore_connects_off_thread_and_wakes_the_first_settings() {
        let (_root, store) = temp_store("held-restore");
        let room = {
            let relay = FakeRelay::new();
            let mut rt = headless_phone_window(store.clone(), &relay);
            click_key(&mut rt, "phone-switch");
            pump_until(&mut rt, "saved room connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
            let room = rt.state.phone_anywhere_link.live.as_ref().and_then(PhoneAnywhere::room).unwrap().1;
            dispose(&mut rt.state);
            room
        };
        let relay = FakeRelay::new();
        let connector = relay.connector();
        let (hold, enter, release) = held_phone_call();
        let wrapped: RelayConnector = Arc::new(move |url| { hold(); connector(url) });
        let (send, wake) = std::sync::mpsc::channel();
        let waker: Waker = Arc::new(move || { let _ = send.send(()); });
        let mut rt = headless_window_pending(store, |link| {
            link.waker = Some(waker.clone());
            link.set_test_relay(wrapped, "https://relay.test", None);
        });
        let end = std::time::Instant::now() + Duration::from_secs(30);
        while !rt.state.phone_anywhere_link.is_live() {
            wake.recv_timeout(end.saturating_duration_since(std::time::Instant::now())).expect("restore probe wakes its next stage");
            rt.update(|s, tx| { crate::poll(s, 0.0, tx); });
            rt.frame(0.0);
        }
        let worker = enter.recv_timeout(end.saturating_duration_since(std::time::Instant::now())).expect("saved connector enters");
        assert_ne!(worker, std::thread::current().id(), "the saved link's actual connector ran on its worker");
        assert!(current_phone_note(&rt, "phone-lede", OFF), "last available state while saved room is loading");
        assert!(!current_phone_control(&rt.elements(), "phone-switch").unwrap().focusable);
        assert_eq!(rt.state.phone_anywhere_link.shared.live().and_then(|pa| pa.room()).unwrap().1, room);
        phone_window_answers_help(&mut rt);
        while wake.try_recv().is_ok() {}
        release.send(()).unwrap();
        wait_phone_wake(&mut rt, &wake, |rt| !rt.state.phone_anywhere_link.phone_busy()
            && current_phone_note(rt, "phone-lede", ON_ANYWHERE));
        assert_eq!(rt.state.phone_anywhere_link.live.as_ref().and_then(PhoneAnywhere::room).unwrap().1, room);
        assert_eq!(relay.connects.load(Ordering::Acquire), 1);
        assert!(current_phone_control(&rt.elements(), "phone-switch").unwrap().focusable);
    }

    // An auth notification can land between the load's snapshot and its
    // receipt. Drive the actual mounted poll with those two independently
    // delivered answers; a newer push must not be erased by the older read.
    #[test]
    fn job211_phone_restore_keeps_a_newer_push_than_its_completed_snapshot() {
        let mut s = State::default();
        s.phone_anywhere_link.started = true;
        s.settings_panel.phone = Some(off_wifi());
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
        let mut before = disabled_anywhere();
        before.enabled = true;
        s.phone_anywhere = Some(before.clone());
        let (push, rx) = std::sync::mpsc::channel();
        s.phone_anywhere_link.rx = Some(rx);
        let (wake, wakes) = std::sync::mpsc::channel();
        s.phone_anywhere_link.waker = Some(Arc::new(move || { let _ = wake.send(()); }));
        let mut rt = rune::Runtime::new(s, |s, _| section(s, &Palette::new(true)),
            (1200.0, 1400.0), rune::Env::new(true, 1.0));
        rt.poll = Some(poll_window);
        rt.frame(0.0);
        let (hold, enter, release) = held_phone_call();
        let older = before.clone();
        rt.update(move |s, _| start_phone_job(s, true, move |_| {
            hold();
            PhoneWorkReply { settings: Some(older), push_floor: Some(1), ..PhoneWorkReply::default() }
        }));
        rt.frame(0.0);
        enter.recv_timeout(Duration::from_secs(30)).expect("restore receipt held");
        let mut connected = before.clone();
        connected.connected = true;
        push.send((2, connected)).unwrap();
        rt.frame(0.0);
        assert!(current_phone_note(&rt, "phone-anywhere-status", CONNECTING_RELAY), "mode receipt not here yet");
        release.send(()).unwrap();
        wakes.recv_timeout(Duration::from_secs(30)).expect("restore worker wakes");
        rt.frame(0.0);
        assert!(current_phone_note(&rt, "phone-anywhere-status", CONNECTED_RELAY), "newer auth push wins");
        push.send((1, before)).unwrap();
        rt.frame(0.0);
        assert!(current_phone_note(&rt, "phone-anywhere-status", CONNECTED_RELAY), "delayed earlier push cannot erase auth");
    }

    // The actual PhoneHost, with sealed keys and a listener entirely on
    // local stand-ins. No global vault, port or external account.
    #[derive(Default)]
    struct HeldWifiSecrets {
        hold: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    }
    impl locust_core::own_models::SecretBox for HeldWifiSecrets {
        fn available(&self) -> bool { true }
        fn seal(&self, text: &str) -> Result<String, String> {
            let hold = self.hold.lock().unwrap().clone();
            if let Some(hold) = hold { hold(); }
            Ok(text.chars().rev().collect())
        }
        fn open(&self, sealed: &str) -> Result<String, String> { Ok(sealed.chars().rev().collect()) }
    }
    struct WifiListener;
    struct WifiBound;
    impl locust_core::phone_host::PhoneBound for WifiBound {
        fn port(&self) -> u16 { 47740 }
        fn stop(&self) {}
    }
    impl locust_core::phone_host::PhoneListenerFactory for WifiListener {
        fn bind(&self, _port: u16, _handler: Arc<locust_core::phone_host::PhoneRequestHandler>) -> Result<Box<dyn locust_core::phone_host::PhoneBound>, String> {
            Ok(Box::new(WifiBound))
        }
    }

    // PhoneSettings.tsx:219,76–79 and index.ts:10820. The LAN New
    // code keeps the old QR while sealing the replacement.
    #[test]
    fn job211_wifi_new_code_waits_for_its_own_keychain_worker() {
        use locust_core::phone_host::PhoneHostOptions;
        let (_root, store) = temp_store("held-wifi-code");
        let relay = FakeRelay::new();
        let secrets = Arc::new(HeldWifiSecrets::default());
        let host = Arc::new(PhoneHost::new(PhoneHostOptions {
            directory: store.root().to_path_buf(),
            page: Arc::new(String::new),
            calls: Arc::new(EnginePhoneCalls::new(Arc::new(NativePhoneEngine::new(store.clone())), Arc::new(now_ms))),
            secrets: secrets.clone(),
            listener: Arc::new(WifiListener),
            refusal: Arc::new(|| None),
            addresses: Arc::new(|| vec!["192.0.2.1".into()]),
            port: 47740,
            now_ms: Arc::new(now_ms),
        }));
        let old = host.set_enabled(true);
        assert!(old.enabled && old.url.is_some());
        let prior = old.url.clone();
        let mut rt = headless_window(store, |link| {
            link.wifi_host = Some(host.clone());
            link.set_test_relay(relay.connector(), "https://relay.test", None);
        });
        let (send, wake) = std::sync::mpsc::channel();
        rt.update(|s, _| {
            s.settings_panel.phone = Some(old.clone());
            setup(s, Arc::new(move || { let _ = send.send(()); }));
        });
        rt.frame(0.0);
        assert!(current_phone_control(&rt.elements(), "phone-code").is_some());
        let (hold, enter, release) = held_phone_call();
        *secrets.hold.lock().unwrap() = Some(hold);
        press_key(&mut rt, "phone-new-code");
        assert_ne!(enter.recv_timeout(Duration::from_secs(30)).expect("New code reaches the secret box"), std::thread::current().id());
        assert_eq!(rt.state.settings_panel.phone.as_ref().unwrap().url, prior, "the old QR stays during sealing");
        assert!(current_phone_control(&rt.elements(), "phone-code").is_some());
        assert!(!current_phone_control(&rt.elements(), "phone-new-code").unwrap().focusable);
        press_key(&mut rt, "phone-new-code");
        assert!(enter.try_recv().is_err());
        phone_window_answers_help(&mut rt);
        while wake.try_recv().is_ok() {}
        release.send(()).unwrap();
        wait_phone_wake(&mut rt, &wake, |rt| !rt.state.phone_anywhere_link.phone_busy()
            && rt.state.settings_panel.phone.as_ref().unwrap().url != prior);
        assert!(current_phone_control(&rt.elements(), "phone-code").is_some());
        assert!(current_phone_control(&rt.elements(), "phone-new-code").unwrap().focusable);
        assert!(enter.try_recv().is_err(), "one new pairing key");
        assert_eq!(rt.state.settings_panel.phone.as_ref().unwrap().url, host.settings().url);
    }

    // PhoneSettings.tsx:76–79,176–179. A paired device's actual Remove
    // awaits the same busy request as Full window while the window stays live.
    #[test]
    fn job210_phone_remove_holds_only_its_request_and_wakes_after_relay_answers() {
        let (_root, store) = temp_store("held-remove");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.connected));
        let device = pair_desk_browser(&mut rt, &relay).device;
        let remove_key = format!("phone-remove-{device}");
        let desk_key = format!("phone-desk-{device}");
        let (wake, wakes) = std::sync::mpsc::channel();
        rt.update(|s, _| setup(s, Arc::new(move || { let _ = wake.send(()); })));

        // First drive the same worker road through the real Full window switch.
        click_key(&mut rt, &desk_key);
        pump_until(&mut rt, "Full window off receipt", |s| !s.phone_anywhere_link.phone_busy()
            && s.phone_anywhere.as_ref().unwrap().devices.iter().any(|d| d.id == device && d.desk != Some(true)));
        assert!(by_key(&rt.elements(), &desk_key).is_some());
        assert!(rt.find("phone-full-window-note").is_none(), "the current Full window note is unmounted");
        click_key(&mut rt, &desk_key);
        pump_until(&mut rt, "Full window on receipt", |s| !s.phone_anywhere_link.phone_busy()
            && s.phone_anywhere.as_ref().unwrap().devices.iter().any(|d| d.id == device && d.desk == Some(true)));
        assert!(rt.find("phone-full-window-note").is_some(), "the current Full window note returns");

        let (entered, enter) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel();
        let released = Mutex::new(released);
        let ui = std::thread::current().id();
        *relay.pair_open_hold.lock().unwrap() = Some(Arc::new(move || {
            let worker = std::thread::current().id();
            let _ = entered.send(worker);
            // A synchronous red implementation returns without deadlocking;
            // the actual identity assertion below identifies its bad road.
            if worker != ui { let _ = released.lock().unwrap().recv_timeout(Duration::from_secs(30)); }
        }));
        click_key(&mut rt, &remove_key);
        assert_ne!(enter.recv_timeout(Duration::from_secs(30)).expect("Remove reaches the relay"), ui,
            "the paired-device removal waited on the window thread");
        assert!(!by_key(&rt.elements(), &remove_key).expect("Remove stays drawn until the answer").focusable);
        assert!(!by_key(&rt.elements(), &desk_key).expect("other device actions are held too").focusable);
        click_key(&mut rt, &remove_key);
        assert!(enter.try_recv().is_err(), "a second click starts no removal");
        rt.update(|_, tx| tx.focus_key("how-it-works-phone"));
        rt.frame(0.05);
        rt.key(rune::Key::Text(" ".into()).into());
        rt.frame(0.05);
        assert!(by_key(&rt.elements(), "how-it-works-phone-text").is_some(), "window answers a real key while held");
        while wakes.try_recv().is_ok() {}
        release.send(()).unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            wakes.recv_timeout(end.saturating_duration_since(std::time::Instant::now())).expect("Remove answer wakes the window");
            rt.update(|s, tx| { crate::poll(s, 0.0, tx); });
            rt.frame(0.0);
            if !rt.state.phone_anywhere_link.phone_busy()
                && rt.find(&remove_key).is_none() { break; }
            assert!(std::time::Instant::now() < end, "the removed row is still on screen");
        }
        assert_eq!(sent(&relay, "remove"), 1);
        assert!(rt.state.phone_anywhere.as_ref().unwrap().devices.is_empty());
        assert!(by_key(&rt.elements(), "phone-switch").unwrap().focusable);
    }

    // PhoneSettings.tsx:87–100: a displayed code gets one renewal at its
    // deadline (at least one second); going elsewhere cancels that effect.
    #[test]
    fn job210_visible_phone_code_renews_once_and_hidden_code_does_not() {
        let (_root, store) = temp_store("phone-code-clock");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.connected));
        let (send, wake) = std::sync::mpsc::channel();
        rt.update(|s, _| setup(s, Arc::new(move || { let _ = send.send(()); })));
        let before = rt.state.phone_anywhere.as_ref().unwrap().code.as_ref().unwrap().url.clone();
        // The fake clock crosses the renderer's deadline without waiting ten minutes.
        // A code already within the floor gets the one-second grace period of :97.
        rt.update(|s, _| {
            s.phone_anywhere_link.pairing_clock = None;
            s.phone_anywhere_link.pairing_mount_wake = false;
            s.phone_anywhere.as_mut().unwrap().code.as_mut().unwrap().until =
                (chrono::Utc::now() - chrono::Duration::seconds(1)).to_rfc3339();
        });
        // A drawn code in a navigation frame does not get a free second data poll.
        rt.poll = None;
        rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Conversation));
        rt.frame(0.0);
        rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Settings));
        rt.frame(0.0);
        assert!(rt.has_pending_input(), "the remounted phone row queues its layout wake");
        rt.poll = Some(poll_window);
        rt.frame(0.0);
        let count = sent(&relay, "pair-open");
        assert!(by_key(&rt.elements(), "phone-code").is_some(), "the actual phone QR is drawn");
        rt.frame(0.999);
        assert_eq!(sent(&relay, "pair-open"), count, "no early renewal");
        rt.frame(0.002);
        let end = std::time::Instant::now() + Duration::from_secs(30);
        while rt.state.phone_anywhere_link.phone_busy()
            || rt.state.phone_anywhere.as_ref().unwrap().code.as_ref().is_none_or(|c| c.url == before)
        {
            wake.recv_timeout(end.saturating_duration_since(std::time::Instant::now()))
                .expect("the clock's renewal worker wakes the window");
            rt.frame(0.0);
        }
        assert_eq!(sent(&relay, "pair-open"), count + 1, "renewal opens exactly one new pairing");
        assert!(by_key(&rt.elements(), "phone-code").is_some(), "renewed code remains a real QR");
        assert_eq!(by_key(&rt.elements(), "phone-copy").unwrap().label.as_deref(), Some("Copy the link"));

        rt.update(|s, _| {
            s.phone_anywhere.as_mut().unwrap().code.as_mut().unwrap().until =
                (chrono::Utc::now() - chrono::Duration::seconds(1)).to_rfc3339();
        });
        rt.frame(0.0);
        rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Conversation));
        rt.frame(0.0);
        rt.frame(1.001);
        assert_eq!(sent(&relay, "pair-open"), count + 1, "hidden code does not renew");
    }

    // A code that runs out while another request is out is renewed when that one has answered.
    #[test]
    fn a_phone_code_that_runs_out_while_busy_is_renewed_after() {
        let (_root, store) = temp_store("phone-code-busy");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected with a code", |s| !s.phone_anywhere_link.phone_busy()
            && s.phone_anywhere.as_ref().is_some_and(|a| a.connected && a.code.is_some()));
        rt.update(|s, _| {
            s.phone_anywhere_link.pairing_clock = None;
            s.phone_anywhere.as_mut().unwrap().code.as_mut().unwrap().until =
                (chrono::Utc::now() - chrono::Duration::seconds(1)).to_rfc3339();
        });
        rt.poll = Some(poll_window);
        rt.frame(0.0);
        let count = sent(&relay, "pair-open");
        let (release, held) = std::sync::mpsc::channel::<()>();
        rt.update(move |s, _| start_phone_job(s, false, move |_| {
            let _ = held.recv_timeout(Duration::from_secs(30));
            PhoneWorkReply::default()
        }));
        rt.frame(1.1);
        assert_eq!(sent(&relay, "pair-open"), count, "nothing is asked for while busy");
        release.send(()).unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(30);
        while sent(&relay, "pair-open") == count {
            assert!(std::time::Instant::now() < end, "the expired code stayed up");
            rt.frame(0.01);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    // The link's own news and an older answer, taken in one look: the news stands, with the answer's words.
    #[test]
    fn an_older_answer_does_not_replace_newer_phone_news() {
        let mut s = State::default();
        s.phone_anywhere_link.started = true;
        let (push, rx) = std::sync::mpsc::channel();
        s.phone_anywhere_link.rx = Some(rx);
        let mut older = off_anywhere();
        older.enabled = true;
        older.message = Some("That phone was removed.".into());
        let mut newer = off_anywhere();
        newer.enabled = true;
        newer.connected = true;
        s.phone_anywhere = Some(older.clone());
        start_phone_job(&mut s, false, move |_| PhoneWorkReply::settings(older));
        let end = std::time::Instant::now() + Duration::from_secs(30);
        while s.phone_anywhere_link.phone_job.as_ref().unwrap().answer.is_pending() {
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(Duration::from_millis(2));
        }
        push.send((1, newer)).unwrap();
        poll_at(&mut s, 0.0, None);
        let shown = s.phone_anywhere.as_ref().unwrap();
        assert!(shown.connected, "the news is newer than the answer");
        assert_eq!(shown.message.as_deref(), Some("That phone was removed."));
    }

    // PhoneSettings.tsx:92–95 (`asked`): with no phone paired and no code, one is asked for, and only one. If that one
    // goes too, the person presses New code; the page does not keep asking the relay.
    #[test]
    fn a_missing_phone_code_is_asked_for_once_and_not_again_when_it_goes() {
        let (_root, store) = temp_store("phone-code-asked-once");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected with a code", |s| !s.phone_anywhere_link.phone_busy()
            && s.phone_anywhere.as_ref().is_some_and(|a| a.connected && a.code.is_some()));
        rt.poll = Some(poll_window);
        let before = sent(&relay, "pair-open");
        rt.update(|s, _| {
            s.phone_anywhere_link.pairing_asked = false;
            s.phone_anywhere.as_mut().unwrap().code = None;
        });
        rt.frame(0.05);
        pump_until(&mut rt, "the code asked for", |s| !s.phone_anywhere_link.phone_busy()
            && s.phone_anywhere.as_ref().unwrap().code.is_some());
        assert_eq!(sent(&relay, "pair-open"), before + 1, "the missing code was asked for");
        rt.update(|s, _| s.phone_anywhere.as_mut().unwrap().code = None);
        for _ in 0..4 { rt.frame(0.05); }
        assert!(!rt.state.phone_anywhere_link.phone_busy(), "no second request is on its way");
        assert_eq!(sent(&relay, "pair-open"), before + 1, "and none was sent");
    }

    // ScoutSetting.tsx:66–78: one initial read, then a single 20s deadline
    // while the first PR awaits merge. A merged answer stops the cadence.
    #[test]
    fn job210_scout_away_reads_at_twenty_seconds_only_while_waiting_for_merge() {
        let gh = Arc::new(ScoutGithubFake::default());
        let (_root, _store, _relay, mut phone) = away_desk("scout-away-clock", gh.clone());
        enable_phone_for_scout(&mut phone);
        request_away(&mut phone, ScoutAwaySet::On);
        assert!(matches!(phone.state.phone_anywhere_link.away_status, Some(ScoutAwayStatus::Waiting { .. })));
        let mut s = std::mem::take(&mut phone.state);
        let mut scout = s.scout.host.as_ref().unwrap().scout.state();
        scout.settings.on = true;
        s.scout.state = Some(scout);
        let (send, wake) = std::sync::mpsc::channel();
        setup(&mut s, Arc::new(move || { let _ = send.send(()); }));
        let mut rt = rune::Runtime::new(s, |s, _| crate::scout_setting::section(s, &Palette::new(true), None),
            (1200.0, 1400.0), rune::Env::new(true, 1.0));
        rt.poll = Some(poll_window);
        rt.frame(0.0);
        let settle = |rt: &mut rune::Runtime<State>| {
            let end = std::time::Instant::now() + Duration::from_secs(30);
            while rt.state.phone_anywhere_link.away_job.is_pending() {
                wake.recv_timeout(end.saturating_duration_since(std::time::Instant::now()))
                    .expect("Scout answer wakes the window");
                rt.frame(0.0);
            }
            rt.frame(0.0);
        };
        settle(&mut rt);
        assert!(all_text(&rt.elements()).contains("Merge the pull request in acme/app to start."));
        let now_calls = gh.calls.lock().unwrap().len();
        let due = rt.wake_deadline().expect("a waiting PR has its own deadline");
        assert!((due - 20.0).abs() < 0.01, "waiting PR deadline: {due}");

        gh.merged.store(true, Ordering::Release);
        rt.frame(19.999);
        assert_eq!(gh.calls.lock().unwrap().len(), now_calls, "no 8s or per-frame probe");
        assert!(all_text(&rt.elements()).contains("Merge the pull request in acme/app to start."));
        rt.frame(0.002);
        settle(&mut rt);
        assert!(all_text(&rt.elements()).contains("On for acme/app."));
        assert!(gh.calls.lock().unwrap().len() > now_calls, "the real PR was checked");
        let settled_calls = gh.calls.lock().unwrap().len();
        assert!(rt.wake_deadline().is_none_or(|at| at > 40.01), "a merged answer arms no next Scout deadline");
        rt.frame(20.0);
        assert_eq!(gh.calls.lock().unwrap().len(), settled_calls, "settled Scout has no merge poll");
        assert!(all_text(&rt.elements()).contains("On for acme/app."));

        // The effect runs again with each mount: coming back to the page asks once more, with nothing waiting on a merge.
        let home = |s: &mut State| crate::settings_panel::shown_page(s) == Some(crate::settings_pages::SettingsPageId::App);
        assert!(home(&mut rt.state));
        rt.update(|s, _| {
            s.phone_anywhere_link.away_status = None;
            crate::pages::show(s, crate::pages::Page::Conversation);
        });
        rt.frame(0.05);
        settle(&mut rt);
        assert!(rt.state.phone_anywhere_link.away_status.is_none(), "nothing is asked away from the page");
        rt.update(|s, _| crate::pages::show(s, crate::pages::Page::Settings));
        rt.frame(0.05);
        assert!(home(&mut rt.state));
        settle(&mut rt);
        assert!(matches!(rt.state.phone_anywhere_link.away_status, Some(ScoutAwayStatus::On { .. })), "opening the page asks again");
    }

    // PhoneSettings.tsx:76–83,159–160: keep the button's words, hold the request,
    // and leave the rest of Settings responsive. index.ts:10844–10859 awaits the main process.
    #[test]
    fn job210_open_browser_waits_for_relay_without_holding_the_window() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        let (_root, store) = temp_store("held-browser");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        let (wake, wakes) = mpsc::channel();
        let waker = Arc::new(move || { let _ = wake.send(()); });
        rt.update(|s, _| setup(s, waker));
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|p| p.connected));
        let (entered, enter) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let released = Mutex::new(released);
        let ui = std::thread::current().id();
        *relay.pair_open_hold.lock().unwrap() = Some(Arc::new(move || {
            let worker = std::thread::current().id();
            let _ = entered.send(worker);
            // The red base reaches this real relay call on the UI thread.
            // Do not deadlock the old implementation in order to witness that.
            if worker != ui { let _ = released.lock().unwrap().recv_timeout(Duration::from_secs(30)); }
        }));
        let opened = Arc::new(Mutex::new(Vec::new()));
        let seen = opened.clone();
        rt.state.phone_anywhere_link.set_test_open_browser(Arc::new(move |url| seen.lock().unwrap().push(url.to_owned())));
        click_key(&mut rt, "phone-open-browser");
        assert_ne!(enter.recv_timeout(Duration::from_secs(30)).unwrap(), ui,
            "the actual pair-open request ran on the window thread");
        let els = rt.elements();
        let control = by_key(&els, "phone-open-browser").expect("Open in your browser stays drawn");
        assert_eq!(control.label.as_deref(), Some("Open in your browser"));
        assert!(!control.focusable, "while the relay is held, a second Open is disabled");
        assert!(!by_key(&els, "phone-switch").unwrap().focusable, "PhoneSettings.tsx:119 holds the switch too");
        click_key(&mut rt, "phone-open-browser");
        assert!(enter.try_recv().is_err(), "no second pair-open command");
        // Press a real unrelated control with the keyboard. It expands while the worker is still held.
        rt.update(|_, tx| tx.focus_key("how-it-works-phone"));
        rt.frame(0.05);
        assert!(rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("how-it-works-phone")));
        rt.key(rune::Key::Text(" ".into()).into());
        rt.frame(0.05);
        assert!(by_key(&rt.elements(), "how-it-works-phone-text").is_some(), "the window draws the expanded help");
        assert!(opened.lock().unwrap().is_empty(), "no browser before the relay answers");
        while wakes.try_recv().is_ok() {}
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            // No pointer or key is sent to prise open the answer; the worker must wake the window.
            wakes.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("phone answer wakes the window");
            rt.update(|s, tx| { crate::poll(s, 0.0, tx); });
            rt.frame(0.0);
            if all_text(&rt.elements()).contains(OPENING_IN_BROWSER)
                && by_key(&rt.elements(), "phone-switch").is_some_and(|e| e.focusable)
            { break; }
            assert!(Instant::now() < deadline, "desk code was not painted");
        }
        assert_eq!(opened.lock().unwrap().len(), 1);
        assert!(by_key(&rt.elements(), "phone-switch").unwrap().focusable);
        assert!(enter.try_recv().is_err());
    }

    // PhoneSettings.tsx:198–199 uses the same busy promise road for GitHub.
    #[test]
    fn job210_phone_github_link_waits_off_thread_and_wakes_its_button() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        let (_root, store) = temp_store("held-github");
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        let (wake, wakes) = mpsc::channel();
        rt.update(move |s, _| setup(s, Arc::new(move || { let _ = wake.send(()); })));
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|p| p.connected));
        let (entered, enter) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let released = Mutex::new(released);
        let ui = std::thread::current().id();
        *relay.pair_open_hold.lock().unwrap() = Some(Arc::new(move || {
            let worker = std::thread::current().id();
            let _ = entered.send(worker);
            if worker != ui { let _ = released.lock().unwrap().recv_timeout(Duration::from_secs(30)); }
        }));
        let opened = Arc::new(Mutex::new(Vec::new()));
        let seen = opened.clone();
        rt.state.phone_anywhere_link.set_test_open_browser(Arc::new(move |url| seen.lock().unwrap().push(url.to_owned())));
        click_key(&mut rt, "phone-github-btn");
        assert_ne!(enter.recv_timeout(Duration::from_secs(30)).unwrap(), ui);
        let els = rt.elements();
        let btn = by_key(&els, "phone-github-btn").unwrap();
        assert_eq!(btn.label.as_deref(), Some("Sign in with GitHub"));
        assert!(!btn.focusable);
        click_key(&mut rt, "phone-github-btn");
        assert!(enter.try_recv().is_err());
        assert!(opened.lock().unwrap().is_empty());
        // Navigating back to this page must read the held state, not the occupied serial lock.
        rt.update(|s, _| read(s));
        rt.frame(0.05);
        assert!(!by_key(&rt.elements(), "phone-github-btn").unwrap().focusable);
        while wakes.try_recv().is_ok() {}
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            wakes.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("GitHub receipt wakes the window");
            rt.update(|s, tx| { crate::poll(s, 0.0, tx); });
            rt.frame(0.0);
            if by_key(&rt.elements(), "phone-github-btn").is_some_and(|e| e.focusable) { break; }
            assert!(Instant::now() < deadline);
        }
        assert_eq!(opened.lock().unwrap().len(), 1);
    }

    #[test]
    fn open_in_browser_button_calls_desk_code_from_off_and_on() {
        let (_root, store) = temp_store("open-browser");
        let relay = FakeRelay::new();
        let opened: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut rt = headless_phone_window(store, &relay);
        let opened_c = Arc::clone(&opened);
        rt.state.phone_anywhere_link.set_test_open_browser(Arc::new(move |url: &str| {
            opened_c.lock().unwrap().push(url.to_owned());
        }));

        // Pressing "Open in your browser" while off turns on From anywhere, calls desk_code, and opens the .d URL.
        click_key(&mut rt, "phone-open-browser");
        pump_until(&mut rt, "phone request receipt", |s| !s.phone_anywhere_link.phone_busy());
        assert!(rt.state.phone_anywhere_link.is_live());
        let urls = opened.lock().unwrap().clone();
        assert_eq!(urls.len(), 1, "expected one opened browser URL, got {urls:?}");
        assert!(urls[0].starts_with("https://relay.test/#p="), "unexpected URL: {}", urls[0]);
        assert!(urls[0].ends_with(".d"), "desk_code URL must end with .d: {}", urls[0]);
        let code = rt.state.phone_anywhere.as_ref().and_then(|a| a.code.as_ref()).expect("desk code in State");
        assert!(code.desk);
        assert_eq!(code.url, urls[0]);
        let text = all_text(&rt.elements());
        assert!(text.contains("Opening Locust in this computer\u{2019}s browser."), "{text}");
        // The old plain QR can retire on its own exit frame after the
        // asynchronous desk receipt. Keep the original no-QR assertion.
        for _ in 0..60 {
            if by_key(&rt.elements(), "phone-code").is_none() { break; }
            rt.frame(1.0 / 60.0);
        }
        assert!(by_key(&rt.elements(), "phone-code").is_none());

        // Turn off, turn on normally (plain pairing code), then click "Open in your browser" in the ON state.
        click_key(&mut rt, "phone-switch");
        assert!(!rt.state.phone_anywhere_link.is_live());
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "reconnected", |s| {
            s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected)
        });
        assert!(rt.state.phone_anywhere.as_ref().and_then(|a| a.code.as_ref()).is_some_and(|c| !c.desk));
        click_key(&mut rt, "phone-open-browser");
        pump_until(&mut rt, "phone request receipt", |s| !s.phone_anywhere_link.phone_busy());
        let urls2 = opened.lock().unwrap().clone();
        assert_eq!(urls2.len(), 2, "expected second opened browser URL, got {urls2:?}");
        assert!(urls2[1].ends_with(".d"), "second desk_code URL must end with .d: {}", urls2[1]);
        assert!(rt.state.phone_anywhere.as_ref().and_then(|a| a.code.as_ref()).is_some_and(|c| c.desk));
    }

    // main/index.ts:10690,10938: both receipts name the OS host, not a
    // shell environment variable that a Finder launch need not inherit.
    #[inline(never)]
    fn named_computer_runtime(store: locust_core::store::Store, relay: &FakeRelay) -> Box<rune::Runtime<State>> {
        let connector = relay.connector();
        let state = headless_state(store, move |link| {
            link.set_test_relay(connector, "https://relay.test", None);
            link.host_name = Some(|| Some("Made-up workstation".into()));
            link.set_test_open_browser(Arc::new(|_| {}));
        });
        Box::new(rune::Runtime::new(state, phone_test_view, (1200.0, 1400.0), rune::Env::new(true, 1.0)))
    }

    #[test]
    fn job238_the_phone_sign_in_and_browser_hello_name_the_os_host() {
        let (_root, store) = temp_store("phone-host-name");
        let relay = FakeRelay::new();
        let mut rt = named_computer_runtime(store, &relay);
        rt.update(|s, tx| { crate::poll(s, 0.0, tx); });
        rt.frame(0.0);
        pump_until(&mut rt, "saved phone state receipt", |s| !s.phone_anywhere_link.phone_busy());
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));

        // The actual Settings button asks the fake relay to open sign-in.
        click_key(&mut rt, "phone-github-btn");
        pump_until(&mut rt, "phone request receipt", |s| !s.phone_anywhere_link.phone_busy());
        {
            let frames = relay.frames.lock().unwrap();
            let name = frames.iter().find(|f| f["t"] == "github-open").and_then(|f| f["name"].as_str());
            assert_eq!(name, Some("Made-up workstation"), "the sign-in names this computer");
        }

        // A sealed hello through the paired browser's separate consumer
        // gets the same host name, before taking the window or sending.
        let browser = pair_desk_browser(&mut rt, &relay);
        desk_frame(&relay, &browser, 1, serde_json::json!([{ "kind":"hello", "id":"os-name" }]));
        pump_until(&mut rt, "the sealed hello", |_| job219_desk_answer(&relay, &browser, "os-name").is_some());
        let answer = job219_read_value(&relay, &browser, "os-name");
        assert_eq!(answer["computer"], "Made-up workstation", "the browser names this same computer");
    }

    #[test]
    fn github_buttons_call_github_link_and_github_sign_out_on_live_phone_anywhere() {
        let (_root, store) = temp_store("github-btns");
        let relay = FakeRelay::new();
        let opened: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut rt = headless_phone_window(store, &relay);
        let opened_c = Arc::clone(&opened);
        rt.state.phone_anywhere_link.set_test_open_browser(Arc::new(move |url: &str| {
            opened_c.lock().unwrap().push(url.to_owned());
        }));

        // Turn From anywhere on and wait for connection.
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| {
            s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected)
        });

        // Click "Sign in with GitHub": calls github_link, sends github-open, opens /v1/github/start URL.
        click_key(&mut rt, "phone-github-btn");
        pump_until(&mut rt, "phone request receipt", |s| !s.phone_anywhere_link.phone_busy());
        let urls = opened.lock().unwrap().clone();
        assert_eq!(urls.len(), 1, "expected one github_link URL, got {urls:?}");
        assert!(urls[0].starts_with("https://relay.test/v1/github/start?room="), "unexpected URL: {}", urls[0]);
        assert!(urls[0].contains("&link="), "missing link param: {}", urls[0]);
        assert!(
            relay.frames.lock().unwrap().iter().any(|f| f.get("t").and_then(serde_json::Value::as_str) == Some("github-open")),
            "expected github-open frame sent to relay"
        );

        // Relay reports signed-in GitHub account; poll pushes github_login into State.
        relay.push_frame(serde_json::json!({ "t": "github", "account": { "user": 42, "login": "octo" } }));
        pump_until(&mut rt, "github_login in State", |s| {
            s.phone_anywhere.as_ref().and_then(|a| a.github_login.as_deref()) == Some("octo")
        });
        let signed_in_text = all_text(&rt.elements());
        assert!(signed_in_text.contains("Sign out of GitHub"), "{signed_in_text}");

        // Click "Sign out of GitHub": calls github_sign_out, sends github-close, clears github_login.
        click_key(&mut rt, "phone-github-btn");
        pump_until(&mut rt, "phone request receipt", |s| !s.phone_anywhere_link.phone_busy());
        assert!(
            relay.frames.lock().unwrap().iter().any(|f| f.get("t").and_then(serde_json::Value::as_str) == Some("github-close")),
            "expected github-close frame sent to relay"
        );
        assert_eq!(rt.state.phone_anywhere.as_ref().and_then(|a| a.github_login.as_deref()), None);
        let signed_out_text = all_text(&rt.elements());
        assert!(signed_out_text.contains("Sign in with GitHub"), "{signed_out_text}");
    }



    // A sealed sign-in on the real make_anywhere link, with no injected
    // github_user callback. Only the relay socket and GitHub's local HTTP
    // endpoint are stand-ins. The child is isolated because the endpoint
    // is the real process environment switch.
    #[test]
    fn job229_a_real_window_phone_link_checks_github_and_rejects_a_late_identity(){
        use locust_core::relay_crypto::{Direction,LinkSide,aad_of,device_id_of,link_keys,new_pc_keys,open_json,seal_json};
        use std::{io::{Read,Write},net::TcpListener,sync::mpsc,time::{Duration,Instant}};
        if std::env::var_os("LOCUST_JOB229_GITHUB_CHILD").is_none(){
            let name=format!("{}::job229_a_real_window_phone_link_checks_github_and_rejects_a_late_identity",
                module_path!().split_once("::").map_or(module_path!(),|(_,tail)|tail));
            let mut child=std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact",&name,"--nocapture","--test-threads=1"])
                .env("LOCUST_JOB229_GITHUB_CHILD","1").spawn().unwrap();
            let deadline=Instant::now()+Duration::from_secs(180);
            loop{
                if let Some(status)=child.try_wait().unwrap(){assert!(status.success(),"isolated GitHub link failed");return;}
                if Instant::now()>=deadline{let _=child.kill();let _=child.wait();panic!("GitHub link child did not finish");}
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        let listener=TcpListener::bind("127.0.0.1:0").expect("local GitHub stand-in");
        listener.set_nonblocking(true).unwrap();
        // SAFETY: only in the isolated single-test child, before the app or
        // the fake relay has started any thread.
        unsafe{std::env::set_var("LOCUST_GITHUB_API",format!("http://{}",listener.local_addr().unwrap()));}
        let oauth=format!("gho_{}","d".repeat(36)); // made-up token; public-guard: allow
        let expected_token=oauth.clone();
        let (asked,requests)=mpsc::channel();
        let (reply,replies)=mpsc::channel::<Option<(String,String)>>();
        let server=std::thread::spawn(move||{
            // The first five questions answer while their real browser
            // waits; one times out, one is held over sign-out and one
            // over turning off From anywhere.
            for _ in 0..8{
                let deadline=Instant::now()+Duration::from_secs(60);
                let mut socket=loop{
                    match listener.accept(){
                        Ok((socket,_))=>break socket,
                        Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>{
                            assert!(Instant::now()<deadline,"stand-in never heard the real link");
                            std::thread::sleep(Duration::from_millis(5));
                        },
                        Err(e)=>panic!("local listener failed: {e}"),
                    }
                };
                socket.set_nonblocking(false).unwrap();socket.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
                let mut header=Vec::new();
                while !header.ends_with(b"\r\n\r\n"){
                    let mut byte=[0];assert_eq!(socket.read(&mut byte).unwrap(),1);
                    header.push(byte[0]);assert!(header.len()<16384);
                }
                let text=String::from_utf8(header).unwrap().to_ascii_lowercase();
                assert!(text.starts_with("get /user http/1.1\r\n"));
                assert!(text.contains(&format!("\r\nauthorization: bearer {expected_token}\r\n")),"missing bearer");
                assert!(text.contains("\r\naccept: application/vnd.github+json\r\n"));
                assert!(text.contains("\r\nuser-agent: locust\r\n"));
                asked.send(()).unwrap();
                let response=replies.recv_timeout(Duration::from_secs(30)).expect("fixture HTTP answer");
                if let Some((status,body))=response{
                    let _=write!(socket,"HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
                }
            }
        });
        let (_root,store)=temp_store("github-oauth-link");
        let relay=FakeRelay::new();
        let file=store.root().join(PHONE_ANYWHERE_FILE);
        let mut rt=Box::new(headless_phone_window(store,&relay));
        let opened=Arc::new(Mutex::new(Vec::<String>::new()));
        let seen=opened.clone();
        rt.state.phone_anywhere_link.set_test_open_browser(Arc::new(move|u|seen.lock().unwrap().push(u.to_owned())));
        click_key(&mut rt,"phone-switch");
        pump_until(&mut rt,"connected",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.connected));
        click_key(&mut rt,"phone-github-btn");
        pump_until(&mut rt,"GitHub link opened",|s|!s.phone_anywhere_link.phone_busy());
        assert_eq!(opened.lock().unwrap().len(),1);
        relay.push_frame(serde_json::json!({"t":"github","account":{"user":42,"login":"octo"}}));
        pump_until(&mut rt,"account tied",|s|s.phone_anywhere.as_ref().and_then(|p|p.github_login.as_deref())==Some("octo"));
        let saved:serde_json::Value=serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let room=saved["room"].as_str().unwrap().to_owned();
        let pc=saved["publicKey"].as_str().unwrap().to_owned();
        let start=|n:usize, token:&str|{
            let mine=new_pc_keys();
            let device=device_id_of(&mine.public_key);
            let keys=link_keys(&mine.private_key,&pc,&room,LinkSide::Device).unwrap();
            let from=format!("pairing:github-fixture-{n}");
            let hello=seal_json(&keys.seal,&serde_json::json!({"v":1,"kind":"signin","github":token,"name":"Fixture browser"}),
                &aad_of(&room,&device,Direction::DeviceToPc)).unwrap();
            relay.push_frame(serde_json::json!({"t":"msg","from":from,"n":hello.n,"c":hello.c,"k":mine.public_key}));
            (from,device,keys)
        };
        let receive=|rt:&mut rune::Runtime<State>,from:&str,device:&str,keys:&locust_core::relay_crypto::LinkKeys|{
            let mut result=None;
            pump_until(rt,"sealed GitHub sign-in answer",|_s|{
                result=relay.frames.lock().unwrap().iter().rev().find(|f|f["t"]=="send"&&f["to"]==from)
                    .and_then(|f|open_json(&keys.open,f["n"].as_str()?,f["c"].as_str()?,&aad_of(&room,device,Direction::PcToDevice)).ok());
                result.is_some()
            });
            result.unwrap()
        };
        // A stale ticket from a room with no tied account is refused
        // before any request; the relay's word alone is never proof.
        relay.push_frame(serde_json::json!({"t":"github","account":false}));
        pump_until(&mut rt,"account absent",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.github_login.is_none()));
        let (from,device,keys)=start(99,&oauth);
        let said=receive(&mut rt,&from,&device,&keys);
        assert_eq!(said["kind"],"refused");
        assert_eq!(said["message"],"Locust on your computer is not signed in with GitHub any more. Pair this browser with a code instead.");
        assert!(requests.try_recv().is_err());
        relay.push_frame(serde_json::json!({"t":"github","account":{"user":42,"login":"octo"}}));
        pump_until(&mut rt,"account tied again",|s|s.phone_anywhere.as_ref().and_then(|p|p.github_login.as_deref())==Some("octo"));

        for (index,status,body,expected) in [
            (0,"200 OK",r#"{"id":42}"#,None),
            (1,"200 OK",r#"{"id":7}"#,Some("Locust on your computer is signed in with a different GitHub account (octo). Sign in as that account.")),
            (2,"401 Unauthorized",r#"{"id":42}"#,Some("Locust on your computer could not check your account with GitHub. Sign in again in a moment.")),
            (3,"200 OK","not JSON",Some("Locust on your computer could not check your account with GitHub. Sign in again in a moment.")),
            (4,"200 OK",r#"{"id":0}"#,Some("Locust on your computer could not check your account with GitHub. Sign in again in a moment.")),
        ]{
            let (from,device,keys)=start(index,&oauth);
            requests.recv_timeout(Duration::from_secs(30)).expect("the real maker link reached GitHub");
            reply.send(Some((status.into(),body.into()))).unwrap();
            let answer=receive(&mut rt,&from,&device,&keys);
            if let Some(words)=expected{
                assert_eq!(answer["kind"],"refused");
                assert_eq!(answer["message"],words);
            }else{
                assert_eq!(answer["kind"],"paired");
                assert_eq!(answer["device"],device);
                // The returned key is already installed when the browser
                // starts using its full window.
                pump_until(&mut rt,"paired browser shown",|s|s.phone_anywhere.as_ref().is_some_and(|p|p.devices.iter().any(|d|d.id==device&&d.github&&d.desk==Some(true))));
            }
            assert_eq!(sent(&relay,"allow"),1,"only the account's own browser is admitted");
        }
        // The default real callback has a ten-second deadline. The fake
        // server intentionally hasn't sent even a header when this refusal
        // arrives, so the transport's timeout, not a fake answer, decided.
        let (from,device,keys)=start(5,&oauth);
        requests.recv_timeout(Duration::from_secs(30)).unwrap();
        let said=receive(&mut rt,&from,&device,&keys);
        assert_eq!(said["kind"],"refused");
        assert_eq!(said["message"],"Locust on your computer could not check your account with GitHub. Sign in again in a moment.");
        reply.send(None).unwrap();
        assert_eq!(sent(&relay,"allow"),1);
        let live=rt.state.phone_anywhere_link.live.clone().unwrap();
        let (from,device,keys)=start(6,&oauth);
        requests.recv_timeout(Duration::from_secs(30)).unwrap();
        // A real Settings Sign out press finishes while the question is
        // still held, and a later tie to the very same account is not
        // authority for the older receipt.
        click_key(&mut rt,"phone-github-btn");
        pump_until(&mut rt,"sign-out completes while HTTPS is held",|s|
            !s.phone_anywhere_link.phone_busy()&&s.phone_anywhere.as_ref().is_some_and(|p|p.github_login.is_none()));
        relay.push_frame(serde_json::json!({"t":"github","account":{"user":42,"login":"octo"}}));
        pump_until(&mut rt,"account tied again",|s|s.phone_anywhere.as_ref().and_then(|p|p.github_login.as_deref())==Some("octo"));
        reply.send(Some(("200 OK".into(),r#"{"id":42}"#.into()))).unwrap();
        let said=receive(&mut rt,&from,&device,&keys);
        assert_eq!(said["kind"],"refused");
        assert_eq!(said["message"],"Locust on your computer is not signed in with GitHub any more. Pair this browser with a code instead.");
        assert_eq!(sent(&relay,"allow"),1);
        assert!(!std::fs::read_to_string(&file).unwrap().contains(&oauth),"GitHub token must not be saved");
        assert!(!serde_json::to_string(&*relay.frames.lock().unwrap()).unwrap().contains(&oauth),"GitHub token must not be in relay messages or errors");
        let (_from,_device,_keys)=start(7,&oauth);
        requests.recv_timeout(Duration::from_secs(30)).unwrap();
        click_key(&mut rt,"phone-switch");
        pump_until(&mut rt,"the phone link closes while HTTPS is held",|s|
            !s.phone_anywhere_link.phone_busy()&&s.phone_anywhere.as_ref().is_some_and(|p|!p.enabled));
        assert!(live.github_checks_for_test()>0,"turning off finished while the question was still held");
        let sent_before=sent(&relay,"send");
        reply.send(Some(("200 OK".into(),r#"{"id":42}"#.into()))).unwrap();
        server.join().unwrap();
        pump_until(&mut rt,"late HTTPS answer has returned",|_|live.github_checks_for_test()==0);
        assert_eq!(sent(&relay,"allow"),1);
        assert_eq!(sent(&relay,"send"),sent_before,"no stale reply to a closed room");
    }

    // Job 217: the real Phone and Your account controls share the same
    // authenticated phone room. HTTPS and the key store are stand-ins.
    #[derive(Default)]
    struct AccountSecrets {
        held: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        kept: Mutex<Option<String>>,
        seals: AtomicU64,
        opens: AtomicU64,
    }
    impl locust_core::own_models::SecretBox for AccountSecrets {
        fn available(&self) -> bool { true }
        fn seal(&self, text: &str) -> Result<String, String> {
            self.seals.fetch_add(1, Ordering::SeqCst);
            let gate = self.held.lock().unwrap().take();
            if let Some(gate) = gate { gate(); }
            *self.kept.lock().unwrap() = Some(text.to_owned());
            Ok("opaque-test-seal".into())
        }
        fn open(&self, sealed: &str) -> Result<String, String> {
            self.opens.fetch_add(1, Ordering::SeqCst);
            if sealed != "opaque-test-seal" { return Err("not kept".into()); }
            self.kept.lock().unwrap().clone().ok_or_else(|| "not kept".into())
        }
    }

    #[derive(Default)]
    struct AccountRemote {
        listed: Mutex<Vec<locust_core::profile_sync::ListedCopy>>,
        asks: Mutex<std::collections::HashMap<String, Vec<u8>>>,
        put_gate: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        delete_gate: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        copies_gate: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        get_gate: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        puts: AtomicU64,
        deletes: AtomicU64,
        copies: AtomicU64,
        manifest: Mutex<Option<Vec<u8>>>,
        writes: Mutex<std::collections::HashMap<String, Vec<u8>>>,
        incoming: Mutex<std::collections::HashMap<(String, String), Vec<u8>>>,
    }
    impl locust_core::profile_sync::SyncRemote for AccountRemote {
        fn put(&self, id: &str, bytes: &[u8]) -> Result<(), locust_core::profile_sync::SyncRefused> {
            self.puts.fetch_add(1, Ordering::SeqCst);
            if id == locust_core::profile_sync::manifest_id() {
                *self.manifest.lock().unwrap() = Some(bytes.to_vec());
            }
            let gate = self.put_gate.lock().unwrap().take();
            if let Some(gate) = gate { gate(); }
            self.writes.lock().unwrap().insert(id.to_owned(), bytes.to_vec());
            Ok(())
        }
        fn get(&self, room: &str, id: &str) -> Result<Option<Vec<u8>>, locust_core::profile_sync::SyncRefused> {
            let gate=self.get_gate.lock().unwrap().take();
            if let Some(gate)=gate { gate(); }
            Ok(self.incoming.lock().unwrap().get(&(room.to_owned(),id.to_owned())).cloned()
                .or_else(||self.asks.lock().unwrap().get(room).cloned()))
        }
        fn remove(&self, id: &str) -> Result<(), locust_core::profile_sync::SyncRefused> {
            self.writes.lock().unwrap().remove(id);
            Ok(())
        }
    }
    impl locust_core::profile_sync::SyncAccountRemote for AccountRemote {
        fn usage(&self) -> Result<locust_core::profile_sync::SyncUsage, locust_core::profile_sync::SyncRefused> {
            Ok(locust_core::profile_sync::SyncUsage { used: 1, quota: 1000 })
        }
        fn copies(&self) -> Result<Vec<locust_core::profile_sync::ListedCopy>, locust_core::profile_sync::SyncRefused> {
            self.copies.fetch_add(1, Ordering::SeqCst);
            let gate = self.copies_gate.lock().unwrap().take();
            if let Some(gate) = gate { gate(); }
            Ok(self.listed.lock().unwrap().clone())
        }
        fn remove_all(&self) -> Result<(), locust_core::profile_sync::SyncRefused> {
            self.deletes.fetch_add(1, Ordering::SeqCst);
            let gate = self.delete_gate.lock().unwrap().take();
            if let Some(gate) = gate { gate(); }
            Ok(())
        }
    }
    fn account_gate(slot: &Mutex<Option<Box<dyn FnOnce() + Send>>>) ->
        (std::sync::mpsc::Receiver<std::thread::ThreadId>, std::sync::mpsc::Sender<()>) {
        let (entered, heard) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel();
        *slot.lock().unwrap() = Some(Box::new(move || {
            entered.send(std::thread::current().id()).unwrap();
            held.recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        (heard, release)
    }
    fn account_element(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
        rt.elements().into_iter().find(|el| !el.exiting && el.key.as_deref() == Some(key)).expect(key)
    }
    fn account_pump(rt: &mut rune::Runtime<State>, why: &str, done: impl Fn(&State) -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            rt.update(|s, tx| {
                poll_window(s, s.frame_clock, tx);
                crate::your_account_section::poll(s, s.frame_clock, tx);
            });
            rt.frame(0.016);
            if done(&rt.state) { break; }
            assert!(std::time::Instant::now() < end, "account: {why}");
            std::thread::yield_now();
        }
    }
    fn account_window(store: locust_core::store::Store, relay: &FakeRelay,
        secrets: Arc<AccountSecrets>, remote: Arc<AccountRemote>) -> Box<rune::Runtime<State>> {
        account_window_with_clock(store, relay, secrets, remote, None, Arc::new(|| Ok(Vec::new())))
    }
    fn account_window_with_clock(store: locust_core::store::Store, relay: &FakeRelay,
        secrets: Arc<AccountSecrets>, remote: Arc<AccountRemote>,
        now: Option<Arc<dyn Fn() -> chrono::DateTime<chrono::Utc> + Send + Sync>>,
        running: Arc<dyn Fn() -> Result<Vec<String>, String> + Send + Sync>) -> Box<rune::Runtime<State>> {
        let mut s = State::default();
        s.browser.initialized = true;
        s.engine = Some(Kind::Native);
        s.settings_panel.phone = Some(off_wifi());
        s.data = Some(store);
        crate::pages::show(&mut s, crate::pages::Page::Settings);
        s.settings_panel.page = Some(crate::settings_pages::SettingsPageId::App);
        s.phone_anywhere_link.desk_engine = Some(Arc::new(|| (Vec::new(), Vec::new())));
        s.phone_anywhere_link.set_test_relay(relay.connector(), "https://relay.test", None);
        s.phone_anywhere_link.set_test_open_browser(Arc::new(|_| {}));
        s.settings_panel.account.test_deps = Some(crate::your_account_section::TestAccountDeps {
            secrets,
            remote: Arc::new(move |link| {
                assert!(link.user == 42 && link.login == "fixture" && !link.token.is_empty(),
                    "the fake HTTPS relay receives the authenticated phone's own account");
                remote.clone() as Arc<dyn locust_core::profile_sync::SyncAccountRemote>
            }),
            running,
            now,
            restart: None,
        });
        let mut rt = Box::new(rune::Runtime::new(s, |s, _| {
            let p = Palette::new(true);
            col().w_full().child(section(s, &p)).child(crate::your_account_section::section(s, &p))
        }, (1200.0, 2600.0), rune::Env::new(true, 1.0)));
        rt.update(|s, _| {
            setup(s, Arc::new(|| {}));
            crate::your_account_section::setup(s, Arc::new(|| {}));
        });
        account_pump(&mut rt, "phone boot and account unknown settle", |s|
            !s.phone_anywhere_link.phone_busy() && s.phone_anywhere.is_some() && crate::your_account_section::test_idle(s));
        rt
    }
    fn account_sign_in(rt: &mut rune::Runtime<State>, relay: &FakeRelay) {
        press_key(rt, "phone-switch");
        account_pump(rt, "phone connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        press_key(rt, "phone-github-btn");
        account_pump(rt, "github sign-in request", |s| !s.phone_anywhere_link.phone_busy());
        relay.push_frame(serde_json::json!({"t":"github","account":{"user":42,"login":"fixture"}}));
        account_pump(rt, "the same account appears", |s|
            s.settings_panel.account.status.signed_in.as_ref().is_some_and(|a| a.login=="fixture")
                && crate::your_account_section::test_idle(s));
    }

    #[test]
    fn job217_account_automatically_syncs_only_after_quiet_busy_and_unknown_and_tells_while_held() {
        use locust_core::profile_sync::{manifest_id,open_file,sync_keys};
        use locust_core::your_account::{AccountSyncState,ACCOUNT_LOOK_MS};
        use locust_core::profile_sync::SYNC_QUIET_MS;
        let (_root, store) = temp_store("account-quiet-clock");
        let relay = FakeRelay::new();
        let secrets = Arc::new(AccountSecrets::default());
        let remote = Arc::new(AccountRemote::default());
        let wall = Arc::new(AtomicU64::new(1_800_000_000_000));
        let now = wall.clone();
        let running = Arc::new(Mutex::new(Ok(vec!["m_fixture".to_owned()])));
        let runs = running.clone();
        let lease_gate = Arc::new(Mutex::new(None::<Box<dyn FnOnce() + Send>>));
        let gate = lease_gate.clone();
        let mut rt = account_window_with_clock(store, &relay, secrets.clone(), remote.clone(),
            Some(Arc::new(move || chrono::DateTime::from_timestamp_millis(now.load(Ordering::SeqCst) as i64).unwrap())),
            Arc::new(move || {
                let held = gate.lock().unwrap().take();
                if let Some(held) = held { held(); }
                runs.lock().unwrap().clone()
            }));
        account_sign_in(&mut rt, &relay);
        press_key(&mut rt,"account-switch");
        account_pump(&mut rt,"sync turned on",|s| crate::your_account_section::test_idle(s)
            && s.settings_panel.account.status.sync==AccountSyncState::On);
        fn clock(rt: &mut rune::Runtime<State>, at: f64) {
            rt.update(|s,tx| { crate::your_account_section::poll(s, at, tx); });
            rt.frame(0.016);
        }
        fn idle_at(rt: &mut rune::Runtime<State>, at: f64) {
            let end=std::time::Instant::now()+Duration::from_secs(30);
            loop {
                clock(rt, at);
                if crate::your_account_section::test_idle(&rt.state) { break; }
                assert!(std::time::Instant::now()<end,"account clock work answered");
                std::thread::yield_now();
            }
        }

        wall.fetch_add(SYNC_QUIET_MS-1,Ordering::SeqCst);
        idle_at(&mut rt, 59.999);
        assert_eq!(remote.puts.load(Ordering::SeqCst),0,"the quiet deadline has not arrived");
        let (reading,release)=account_gate(&lease_gate);
        wall.fetch_add(1,Ordering::SeqCst);
        clock(&mut rt,60.0);
        let end=std::time::Instant::now()+Duration::from_secs(30);
        let reader=loop {
            if let Ok(reader)=reading.try_recv() { break reader; }
            clock(&mut rt,60.0);
            assert_eq!(remote.puts.load(Ordering::SeqCst),0,"no push before the fresh live-run read");
            assert!(!crate::your_account_section::test_idle(&rt.state),"the due worker must actually ask the live-run gate");
            assert!(std::time::Instant::now()<end,"the live-run gate was reached");
            std::thread::yield_now();
        };
        assert_ne!(reader,std::thread::current().id());
        assert!(rt.find("account-switch").is_some(),"the window still draws while its fresh busy read is held");
        release.send(()).unwrap();
        idle_at(&mut rt,60.0);
        assert_eq!(remote.puts.load(Ordering::SeqCst),0,"an active run delays automatic sync");

        *running.lock().unwrap()=Err("unknown".into());
        wall.fetch_add(SYNC_QUIET_MS,Ordering::SeqCst);
        idle_at(&mut rt,120.0);
        assert_eq!(remote.puts.load(Ordering::SeqCst),0,"an unknown live list is busy, not empty");
        *running.lock().unwrap()=Ok(Vec::new());

        let wakes=Arc::new(AtomicU64::new(0));
        let wake=wakes.clone();
        rt.update(move |s,_|crate::your_account_section::setup(s,Arc::new(move || {
            wake.fetch_add(1,Ordering::SeqCst);
        })));
        let (writing,finish)=account_gate(&remote.put_gate);
        wall.fetch_add(SYNC_QUIET_MS,Ordering::SeqCst);
        clock(&mut rt,180.0);
        assert_ne!(writing.recv_timeout(Duration::from_secs(30)).unwrap(),std::thread::current().id());
        assert!(wakes.load(Ordering::SeqCst)>0,"changed woke the window before the held worker could finish");
        clock(&mut rt,180.0);
        assert!(all_text(&rt.elements()).contains("Syncing now."),"the core changed event drew the live sync before the worker receipt");
        assert!(!account_element(&rt,"account-sync-now").focusable);
        finish.send(()).unwrap();
        idle_at(&mut rt,180.0);
        let first=remote.puts.load(Ordering::SeqCst);
        assert!(first>0 && rt.state.settings_panel.account.status.last_synced.is_some());

        // The actual encrypted manifest names this OS host, without printing
        // its name or key. A Mac launched from Finder needs no HOSTNAME env.
        let key=locust_core::relay_crypto::from_base64url(secrets.kept.lock().unwrap().as_ref().unwrap()).unwrap();
        let keys=sync_keys(&key,42).unwrap();
        let boxed=remote.manifest.lock().unwrap().clone().unwrap();
        let clear=open_file(&keys,&manifest_id(),&boxed).unwrap();
        let manifest:serde_json::Value=serde_json::from_slice(&clear).unwrap();
        let host=locust_core::build_info::host_name().unwrap_or_else(||"This computer".into());
        let expected=if host.to_ascii_lowercase().ends_with(".local") { &host[..host.len()-6] } else { &host };
        assert!(manifest["computer"].as_str()==Some(expected),"the encrypted copy carries the OS host name");

        // The ten-minute account look touches the quiet schedule even though
        // the first push finished and there is no running job to poll.
        wall.fetch_add(ACCOUNT_LOOK_MS-3*SYNC_QUIET_MS,Ordering::SeqCst);
        idle_at(&mut rt,ACCOUNT_LOOK_MS as f64/1000.0);
        assert_eq!(remote.puts.load(Ordering::SeqCst),first);
        wall.fetch_add(SYNC_QUIET_MS,Ordering::SeqCst);
        idle_at(&mut rt, (ACCOUNT_LOOK_MS+SYNC_QUIET_MS) as f64/1000.0);
        assert!(remote.puts.load(Ordering::SeqCst)>first,"the periodic touch armed the next automatic push");

        // Start a new mounted owner against the already saved 'on' record:
        // start must arm a push without another user toggle.
        let before=remote.puts.load(Ordering::SeqCst);
        let deps=rt.state.settings_panel.account.test_deps.take().unwrap();
        crate::your_account_section::dispose(&mut rt.state);
        rt.state.settings_panel.account=Default::default();
        rt.state.settings_panel.account.test_deps=Some(deps);
        rt.update(|s,_|crate::your_account_section::setup(s,Arc::new(||{})));
        idle_at(&mut rt,0.0);
        assert!(rt.find("account-switch").is_some());
        wall.fetch_add(SYNC_QUIET_MS,Ordering::SeqCst);
        idle_at(&mut rt,60.0);
        assert!(remote.puts.load(Ordering::SeqCst)>before,"the next owner started its saved on-account's quiet schedule");
        crate::your_account_section::dispose(&mut rt.state);
        dispose(&mut rt.state);
    }

    #[test]
    fn job217_the_real_phone_sign_in_mounts_account_and_held_actions_cannot_repeat() {
        use locust_core::your_account::AccountSyncState;
        let (_root, store) = temp_store("account-owner");
        let relay = FakeRelay::new();
        let secrets = Arc::new(AccountSecrets::default());
        let remote = Arc::new(AccountRemote::default());
        let mut rt = account_window(store.clone(), &relay, secrets.clone(), remote.clone());
        assert!(rt.find("account-switch").is_none());
        account_sign_in(&mut rt, &relay);
        assert!(account_element(&rt,"account-switch").focusable);
        let (heard, release) = account_gate(&secrets.held);
        let (x,y) = rt.find("account-switch").unwrap();
        // Two real old-frame presses: only the first has a save receipt.
        for _ in 0..2 { rt.pointer_down(x,y); rt.pointer_up(x,y); }
        rt.frame(0.016);
        assert_ne!(heard.recv_timeout(Duration::from_secs(30)).unwrap(), std::thread::current().id());
        assert!(!account_element(&rt,"account-switch").focusable);
        press_key(&mut rt,"account-switch");
        assert_eq!(secrets.seals.load(Ordering::SeqCst),1);
        release.send(()).unwrap();
        account_pump(&mut rt, "sealed account answer", |s| crate::your_account_section::test_idle(s)
            && s.settings_panel.account.status.sync==AccountSyncState::On);
        assert_eq!(secrets.opens.load(Ordering::SeqCst),0,"a queued duplicate did not turn the just-created key on again");
        let code = rt.state.settings_panel.account.code.as_ref().expect("one-time recovery receipt");
        let saved = std::fs::read_to_string(store.root().join(locust_core::your_account::ACCOUNT_SYNC_FILE)).unwrap();
        assert!(!saved.contains(code) && !saved.contains(secrets.kept.lock().unwrap().as_ref().unwrap()),
            "only the opaque seal persists, never the recovery code or key");
        assert!(rt.find("account-recovery-code").is_some());

        let (writing, finish) = account_gate(&remote.put_gate);
        press_key(&mut rt,"account-sync-now");
        assert_ne!(writing.recv_timeout(Duration::from_secs(30)).unwrap(), std::thread::current().id());
        rt.update(|s,tx| { crate::your_account_section::poll(s,s.frame_clock,tx); });
        rt.frame(0.016);
        for key in ["account-switch","account-sync-now","account-delete-copy"] {
            assert!(!account_element(&rt,key).focusable,"held sync: {key}");
        }
        let before = remote.puts.load(Ordering::SeqCst);
        press_key(&mut rt,"account-sync-now");
        assert_eq!(remote.puts.load(Ordering::SeqCst),before);
        finish.send(()).unwrap();
        account_pump(&mut rt,"sync reply",|s| crate::your_account_section::test_idle(s));

        let (deleting, deleted) = account_gate(&remote.delete_gate);
        crate::your_account_section::test_arm_time(&mut rt.state,0);
        press_key(&mut rt,"account-delete-copy");
        crate::your_account_section::test_arm_time(&mut rt.state,500);
        press_key(&mut rt,"account-delete-copy");
        assert_ne!(deleting.recv_timeout(Duration::from_secs(30)).unwrap(), std::thread::current().id());
        assert!(!account_element(&rt,"account-switch").focusable);
        press_key(&mut rt,"account-delete-copy");
        assert_eq!(remote.deletes.load(Ordering::SeqCst),1);
        // A separate real phone press runs while the HTTPS answer is held.
        // The old account's code and late receipt cannot land after sign-out.
        let (closing, requested) = std::sync::mpsc::channel();
        let (answer, wait) = std::sync::mpsc::channel();
        let wait = Mutex::new(wait);
        *relay.pair_open_hold.lock().unwrap() = Some(Arc::new(move || {
            closing.send(std::thread::current().id()).unwrap();
            wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        press_key(&mut rt,"phone-github-btn");
        assert_ne!(requested.recv_timeout(Duration::from_secs(30)).unwrap(),std::thread::current().id());
        rt.update(|s,tx| { crate::your_account_section::poll(s,s.frame_clock,tx); });
        rt.frame(0.016);
        assert!(rt.find("account-switch").is_some(),"unknown held phone answer keeps the last signed-in card");
        answer.send(()).unwrap();
        account_pump(&mut rt,"sign-out is responsive during a held account action",|s| {
            s.phone_anywhere.as_ref().is_some_and(|a| a.github_login.is_none())
                && s.settings_panel.account.status.signed_in.is_none()
        });
        assert!(rt.state.settings_panel.account.code.is_none() && rt.find("account-switch").is_none());
        deleted.send(()).unwrap();
        account_pump(&mut rt,"retired account receipt",|s| crate::your_account_section::test_idle(s));
        assert!(rt.find("account-switch").is_none());
        assert_eq!(remote.deletes.load(Ordering::SeqCst),1);
        crate::your_account_section::dispose(&mut rt.state);
        dispose(&mut rt.state);
    }

    #[test]
    fn job217_account_read_cannot_sign_out_before_the_phone_receipt_lands() {
        let (_root, store) = temp_store("account-early-phone-receipt");
        let relay = FakeRelay::new();
        let mut rt = account_window(store, &relay, Arc::new(AccountSecrets::default()), Arc::new(AccountRemote::default()));
        account_sign_in(&mut rt, &relay);
        // The real sign-out worker has answered but the window has not yet
        // received its own phone receipt. Pump only the account, not Phone.
        press_key(&mut rt, "phone-github-btn");
        let end = std::time::Instant::now() + Duration::from_secs(30);
        while rt.state.phone_anywhere_link.shared.live().unwrap().account_identity().is_some() {
            assert!(std::time::Instant::now() < end, "real phone sign-out ended");
            std::thread::yield_now();
        }
        assert!(rt.state.phone_anywhere_link.phone_busy());
        rt.update(|s, tx| {
            crate::your_account_section::read(s);
            crate::your_account_section::poll(s, s.frame_clock, tx);
        });
        loop {
            rt.update(|s, tx| { crate::your_account_section::poll(s, s.frame_clock, tx); });
            rt.frame(0.016);
            if crate::your_account_section::test_idle(&rt.state) { break; }
            assert!(std::time::Instant::now() < end, "old-scope account read answered");
            std::thread::yield_now();
        }
        assert!(rt.find("account-switch").is_some(), "an unread phone receipt is unknown, not signed out");
        account_pump(&mut rt, "definite phone receipt", |s| !s.phone_anywhere_link.phone_busy()
            && s.settings_panel.account.status.signed_in.is_none());
        assert!(rt.find("account-switch").is_none());
        crate::your_account_section::dispose(&mut rt.state);
        dispose(&mut rt.state);
    }

    #[test]
    fn job217_account_unknown_read_keeps_the_landed_card_and_other_profile_cannot_borrow_it() {
        let (_root, store) = temp_store("account-unknown");
        let relay = FakeRelay::new();
        let remote=Arc::new(AccountRemote::default());
        remote.listed.lock().unwrap().push(locust_core::profile_sync::ListedCopy {
            room:"other-room".into(),bytes:10,at:1_793_469_600_000,
            ids:vec![locust_core::profile_sync::manifest_id()],
        });
        let mut rt=account_window(store.clone(),&relay,Arc::new(AccountSecrets::default()),remote.clone());
        account_sign_in(&mut rt,&relay);
        assert!(rt.state.settings_panel.account.status.elsewhere.is_some());
        // YourAccountSettings.tsx:120–150: the mounted account now owns the
        // shared restore road. Ask is available, but a blank code still
        // cannot Bring; a press on that disabled control writes nothing.
        assert!(account_element(&rt,"account-ask-button").focusable);
        assert!(!account_element(&rt,"account-bring-button").focusable);
        assert!(rt.find("account-restore-unavailable").is_none());
        press_key(&mut rt,"account-bring-button");
        assert_eq!(remote.puts.load(Ordering::SeqCst),0);
        std::fs::write(store.root().join(locust_core::your_account::ACCOUNT_SYNC_FILE),"{not valid").unwrap();
        rt.update(|s,_|crate::your_account_section::read(s));
        account_pump(&mut rt,"unknown status answer",|s|crate::your_account_section::test_idle(s)
            && s.settings_panel.account.failure.is_some());
        assert!(rt.find("account-switch").is_some(),"last signed-in card remains");
        assert!(rt.state.settings_panel.account.status.elsewhere.is_some(),"unknown is not empty");
        let failure=account_element(&rt,"account-message");
        assert_eq!(failure.text.as_deref(),Some("Your account could not be read. Nothing changed."));
        let (_other, other)=temp_store("account-new-profile");
        let before=remote.copies.load(Ordering::SeqCst);
        rt.update(|s,tx| { s.data=Some(other); crate::your_account_section::poll(s,s.frame_clock,tx); });
        // Allow even a wrongly started worker to answer before checking that
        // no old phone authority was borrowed by the new profile.
        let end=std::time::Instant::now()+Duration::from_secs(30);
        loop {
            rt.update(|s,tx| { crate::your_account_section::poll(s,s.frame_clock,tx); });
            rt.frame(0.016);
            if crate::your_account_section::test_idle(&rt.state) { break; }
            assert!(std::time::Instant::now()<end,"new profile account read answered");
            std::thread::yield_now();
        }
        assert!(rt.find("account-switch").is_none(),"another profile cannot borrow this profile’s phone link");
        assert_eq!(remote.copies.load(Ordering::SeqCst),before);
        crate::your_account_section::dispose(&mut rt.state);
        dispose(&mut rt.state);
    }


    #[test]
    fn job217_account_first_user_action_queues_behind_a_real_held_read_and_approval_buttons_hold() {
        use locust_core::your_account::AccountSyncState;
        use locust_core::profile_sync::{ListedCopy,ask_id,new_ask_keys};
        let (_root,store)=temp_store("account-approval");
        let relay=FakeRelay::new();
        let secrets=Arc::new(AccountSecrets::default());
        let remote=Arc::new(AccountRemote::default());
        let a="A".repeat(22);
        let b="B".repeat(22);
        for room in [&a,&b] {
            remote.listed.lock().unwrap().push(ListedCopy {
                room:room.clone(), bytes:10, at:1_793_469_600_000, ids:vec![ask_id()],
            });
            let keys=new_ask_keys();
            remote.asks.lock().unwrap().insert(room.clone(),serde_json::to_vec(
                &serde_json::json!({"v":1,"name":"Other computer","key":keys.public_key,"at":0})).unwrap());
        }
        let mut rt=account_window(store,&relay,secrets.clone(),remote.clone());
        account_sign_in(&mut rt,&relay);

        let (entered,release)=account_gate(&remote.copies_gate);
        rt.update(|s,tx| {
            crate::your_account_section::read(s);
            crate::your_account_section::poll(s,s.frame_clock,tx);
        });
        assert_ne!(entered.recv_timeout(Duration::from_secs(30)).unwrap(),std::thread::current().id());
        press_key(&mut rt,"account-switch");
        assert!(!account_element(&rt,"account-switch").focusable,"first action is owned even behind a held read");
        assert_eq!(secrets.seals.load(Ordering::SeqCst),0);
        release.send(()).unwrap();
        account_pump(&mut rt,"queued user action eventually enters its own worker",|s|
            crate::your_account_section::test_idle(s) && s.settings_panel.account.status.sync==AccountSyncState::On
                && s.settings_panel.account.status.asks.len()==2);
        assert_eq!(secrets.seals.load(Ordering::SeqCst),1);

        let approve=format!("account-approve-{a}");
        let ignore=format!("account-ignore-{b}");
        let (put,finished)=account_gate(&remote.put_gate);
        crate::your_account_section::test_arm_time(&mut rt.state,0);
        press_key(&mut rt,&approve);
        crate::your_account_section::test_arm_time(&mut rt.state,500);
        let (x,y)=rt.find(&approve).unwrap();
        rt.pointer_down(x,y);rt.pointer_up(x,y);
        // A real stale press from the previous idle frame must not ignore
        // the second computer while approval owns the first action receipt.
        let (x,y)=rt.find(&ignore).unwrap();
        rt.pointer_down(x,y);rt.pointer_up(x,y);
        rt.frame(0.016);
        assert_ne!(put.recv_timeout(Duration::from_secs(30)).unwrap(),std::thread::current().id());
        assert!(!account_element(&rt,&ignore).focusable);
        assert!(!account_element(&rt,"account-switch").focusable);
        press_key(&mut rt,&ignore);
        assert!(rt.state.settings_panel.account.status.asks.iter().any(|ask|ask.room==b));
        finished.send(()).unwrap();
        account_pump(&mut rt,"real grant receipt",|s|crate::your_account_section::test_idle(s));
        assert_eq!(remote.puts.load(Ordering::SeqCst),1);
        assert!(rt.state.settings_panel.account.status.message.as_deref().is_some_and(|m|m.starts_with("Approved.")));
        assert!(rt.find(&approve).is_none());
        press_key(&mut rt,&ignore);
        account_pump(&mut rt,"own Not mine receipt",|s|crate::your_account_section::test_idle(s));
        assert!(!rt.state.settings_panel.account.status.asks.iter().any(|ask|ask.room==b));
        assert_eq!(remote.puts.load(Ordering::SeqCst),1);
        press_key(&mut rt,"account-switch");
        account_pump(&mut rt,"off receipt",|s|crate::your_account_section::test_idle(s)
            && s.settings_panel.account.status.sync==AccountSyncState::Off);
        assert!(rt.state.settings_panel.account.status.has_key);
        press_key(&mut rt,"account-switch");
        account_pump(&mut rt,"on again receipt",|s|crate::your_account_section::test_idle(s)
            && s.settings_panel.account.status.sync==AccountSyncState::On);
        assert_eq!(secrets.seals.load(Ordering::SeqCst),1,"on again never creates another key");
        crate::your_account_section::dispose(&mut rt.state);
        dispose(&mut rt.state);
    }

    // Electron YourAccountSettings.tsx:118–151; index.ts:10884–10890.
    // The fake relay holds a real sealed profile from another authenticated
    // computer. Only read/writes to fixture memory carry keys; no live relay.
    fn restore_copy(remote: &AccountRemote) -> (String, [u8; 32], String) {
        use locust_core::profile_sync::{new_profile_key, push_profile, recovery_code, sync_keys, PushOptions, SyncPushed};
        let (_source, profile) = temp_store("account-copy-source");
        profile.save_json("teammates.json",&serde_json::json!({"schemaVersion":1,
            "teammates":[{"teammateId":"tm_new","name":"Other teammate","role":"Research & Briefs"}]})).unwrap();
        let room="R".repeat(22);
        let key=new_profile_key();
        let keys=sync_keys(&key,42).unwrap();
        let from=AccountRemote::default();
        let pushed=push_profile(profile.root(),&PushOptions { keys:&keys,remote:&from,room:&room,
            computer:"Other computer",app_version:env!("CARGO_PKG_VERSION"),now:chrono::Utc::now() });
        assert!(matches!(pushed,SyncPushed::Ok{..}));
        let written=from.writes.lock().unwrap();
        let mut incoming=remote.incoming.lock().unwrap();
        for (id,bytes) in written.iter() {
            incoming.insert((room.clone(),id.clone()),bytes.clone());
        }
        remote.listed.lock().unwrap().push(locust_core::profile_sync::ListedCopy {
            room:room.clone(),bytes:100,at:1_793_469_600_000,ids:written.keys().cloned().collect(),
        });
        (room,key,recovery_code(&key).unwrap())
    }
    fn restore_fixture(rt:&mut rune::Runtime<State>, restarts:Arc<AtomicU64>) {
        rt.state.settings_panel.account.test_deps.as_mut().unwrap().restart=Some(Arc::new(move||{
            restarts.fetch_add(1,Ordering::SeqCst);
        }));
    }
    fn restore_tick(rt:&mut rune::Runtime<State>,at:f64) {
        rt.update(|s,tx| { crate::your_account_section::poll(s,at,tx); });
        rt.frame(0.016);
    }
    fn restore_idle(rt:&mut rune::Runtime<State>,at:f64) {
        let end=std::time::Instant::now()+Duration::from_secs(30);
        loop {
            restore_tick(rt,at);
            if crate::your_account_section::test_idle(&rt.state) { break; }
            assert!(std::time::Instant::now()<end,"the real account worker answered");
            std::thread::yield_now();
        }
    }
    fn type_recovery(rt:&mut rune::Runtime<State>,code:&str) {
        press_key(rt,"account-code-input");
        rt.key(Key::Command('a').into());
        rt.paste(code);
        rt.frame(0.016);
        assert!(rt.state.settings_panel.account.recovery_input.text==code,"the mounted input accepted the fixture code");
    }
    fn confirm_bring(rt:&mut rune::Runtime<State>) {
        crate::your_account_section::test_arm_time(&mut rt.state,0);
        press_key(rt,"account-bring-button");
        crate::your_account_section::test_arm_time(&mut rt.state,500);
        press_key(rt,"account-bring-button");
    }

    #[test]
    fn job218_account_bring_refuses_live_unknown_and_failed_staging_then_restarts_once_after_600ms() {
        let (_root,store)=temp_store("account-bring-restore");
        store.save_json("teammates.json",&serde_json::json!({"schemaVersion":1,
            "teammates":[{"teammateId":"tm_old","name":"Kept teammate","role":"Research & Briefs"}]})).unwrap();
        let before=std::fs::read(store.root().join("teammates.json")).unwrap();
        let relay=FakeRelay::new();
        let remote=Arc::new(AccountRemote::default());
        let (_room,key,code)=restore_copy(&remote);
        let running=Arc::new(Mutex::new(Ok(vec!["m_fixture".to_owned()])));
        let rolls=running.clone();
        let run_gate=Arc::new(Mutex::new(None::<Box<dyn FnOnce()+Send>>));
        let gate=run_gate.clone();
        let wall=Arc::new(AtomicU64::new(1_800_000_000_000));
        let now=wall.clone();
        let mut rt=account_window_with_clock(store.clone(),&relay,Arc::new(AccountSecrets::default()),remote.clone(),
            Some(Arc::new(move||chrono::DateTime::from_timestamp_millis(now.load(Ordering::SeqCst) as i64).unwrap())),
            Arc::new(move||{
                let held=gate.lock().unwrap().take();
                if let Some(held)=held { held(); }
                rolls.lock().unwrap().clone()
            }));
        let restarts=Arc::new(AtomicU64::new(0));
        restore_fixture(&mut rt,restarts.clone());
        account_sign_in(&mut rt,&relay);
        let pending=store.root().join(locust_core::profile_backup::PENDING_RESTORE_FILE);
        assert!(!account_element(&rt,"account-bring-button").focusable);
        assert!(account_element(&rt,"account-ask-button").focusable);
        let oversized="X".repeat(201);
        type_recovery(&mut rt,&oversized);
        confirm_bring(&mut rt);
        assert!(all_text(&rt.elements()).contains("That was refused."));
        assert!(rt.state.settings_panel.account.recovery_input.text==oversized && !pending.exists());
        type_recovery(&mut rt,&code);

        let (reading,release)=account_gate(&run_gate);
        confirm_bring(&mut rt);
        assert_ne!(reading.recv_timeout(Duration::from_secs(30)).unwrap(),std::thread::current().id());
        assert!(!account_element(&rt,"account-bring-button").focusable);
        press_key(&mut rt,"account-bring-button");
        assert!(!pending.exists());
        release.send(()).unwrap();
        restore_idle(&mut rt,0.0);
        assert!(all_text(&rt.elements()).contains("A run is going. Restore once it has finished or been stopped."));
        assert!(rt.state.settings_panel.account.recovery_input.text==code && !pending.exists());
        restore_tick(&mut rt,1.0);
        assert_eq!(restarts.load(Ordering::SeqCst),0);

        *running.lock().unwrap()=Err("unknown".into());
        wall.fetch_add(1000,Ordering::SeqCst);
        confirm_bring(&mut rt);
        restore_idle(&mut rt,1.0);
        assert!(all_text(&rt.elements()).contains("Locust could not check for running turns, so nothing was restored. Try again."));
        assert!(rt.state.settings_panel.account.recovery_input.text==code && !pending.exists());

        *running.lock().unwrap()=Ok(Vec::new());
        // The shared staging road may fail even with no running turn.
        std::fs::create_dir(&pending).unwrap();
        wall.fetch_add(1000,Ordering::SeqCst);
        confirm_bring(&mut rt);
        restore_idle(&mut rt,1.0);
        assert!(all_text(&rt.elements()).contains("Could not write pending restore"));
        assert!(rt.state.settings_panel.account.recovery_input.text==code);
        restore_tick(&mut rt,2.0);
        assert_eq!(restarts.load(Ordering::SeqCst),0,"no restart for a failed stage");
        std::fs::remove_dir(&pending).unwrap();

        wall.fetch_add(1000,Ordering::SeqCst);
        confirm_bring(&mut rt);
        restore_idle(&mut rt,2.0);
        assert!(pending.is_file(),"the real backup road wrote the pending restore");
        let pending_words=std::fs::read_to_string(&pending).unwrap();
        let saved_words=std::fs::read_to_string(store.root().join(locust_core::your_account::ACCOUNT_SYNC_FILE)).unwrap();
        let plain_key=locust_core::relay_crypto::to_base64url(&key);
        assert!(!pending_words.contains(&code) && !pending_words.contains(&plain_key)
            && !saved_words.contains(&code) && !saved_words.contains(&plain_key),
            "a restore keeps only the sealed key; neither the typed code nor key belongs in its receipts");
        assert!(rt.find("account-bringing").is_some() && all_text(&rt.elements()).contains("Other computer is ready. Restarting"));
        assert!(rt.state.settings_panel.account.recovery_input.text.is_empty());
        assert!(std::fs::read(store.root().join("teammates.json")).unwrap()==before,"only next startup changes the profile");
        assert!(!account_element(&rt,"account-bring-button").focusable);
        restore_tick(&mut rt,2.599);
        assert_eq!(restarts.load(Ordering::SeqCst),0);
        // The success is already a committed receipt; leaving Settings
        // cannot cancel the existing restart.
        rt.update(|s,_|crate::pages::show(s,crate::pages::Page::Home));
        restore_tick(&mut rt,2.6);
        assert_eq!(restarts.load(Ordering::SeqCst),1);
        restore_tick(&mut rt,3.0);
        assert_eq!(restarts.load(Ordering::SeqCst),1);
        assert!(locust_core::profile_backup::apply_pending_restore(store.root(),env!("CARGO_PKG_VERSION"),chrono::Local::now()).unwrap().ok);
        assert!(std::fs::read_to_string(store.root().join("teammates.json")).unwrap().contains("Other teammate"));
        crate::your_account_section::dispose(&mut rt.state);
        dispose(&mut rt.state);
    }

    #[test]
    fn job218_account_ask_checks_its_real_grant_after_five_seconds_and_stop_removes_its_clock() {
        use locust_core::profile_sync::{ask_id,grant_id_of,seal_grant};
        let (_root,store)=temp_store("account-ask-restore");
        let relay=FakeRelay::new();
        let remote=Arc::new(AccountRemote::default());
        let (source,key,_code)=restore_copy(&remote);
        let mut rt=account_window(store.clone(),&relay,Arc::new(AccountSecrets::default()),remote.clone());
        let restarts=Arc::new(AtomicU64::new(0));
        restore_fixture(&mut rt,restarts.clone());
        account_sign_in(&mut rt,&relay);
        let pending=store.root().join(locust_core::profile_backup::PENDING_RESTORE_FILE);
        press_key(&mut rt,"account-ask-button");
        restore_idle(&mut rt,0.0);
        assert!(rt.find("account-asking-match").is_some());
        assert!(remote.writes.lock().unwrap().contains_key(&ask_id()));
        press_key(&mut rt,"account-stop-asking");
        restore_idle(&mut rt,0.0);
        assert!(rt.find("account-ask-button").is_some());
        assert!(!remote.writes.lock().unwrap().contains_key(&ask_id()));
        rt.update(|s,_|crate::pages::show(s,crate::pages::Page::Home));
        let before=remote.copies.load(Ordering::SeqCst);
        restore_tick(&mut rt,5.0);
        assert!(crate::your_account_section::test_idle(&rt.state),"no grant worker starts after Stop asking");
        assert_eq!(remote.copies.load(Ordering::SeqCst),before,"there is no grant clock after Stop asking");
        rt.update(|s,_|crate::pages::show(s,crate::pages::Page::Settings));
        rt.frame(0.016);
        press_key(&mut rt,"account-ask-button");
        restore_idle(&mut rt,5.0);
        assert!(rt.find("account-asking-match").is_some());
        let mine=rt.state.phone_anywhere_link.shared.live().unwrap().account_identity().unwrap().0;
        let asked:serde_json::Value=serde_json::from_slice(remote.writes.lock().unwrap().get(&ask_id()).unwrap()).unwrap();
        let gid=grant_id_of(&mine);
        let grant=seal_grant(&key,asked["key"].as_str().unwrap(),&source,&mine).unwrap();
        remote.incoming.lock().unwrap().insert((source.clone(),gid.clone()),grant);
        remote.listed.lock().unwrap().iter_mut().find(|copy|copy.room==source).unwrap().ids.push(gid);
        // The background ask continues independently of the page's five
        // second status reader.
        rt.update(|s,_| crate::pages::show(s,crate::pages::Page::Home));
        restore_idle(&mut rt,9.999);
        assert!(!pending.exists());
        // A damaged account receipt must not be mistaken for an empty
        // account and overwritten by a grant. A later valid look may use it.
        let saved=store.root().join(locust_core::your_account::ACCOUNT_SYNC_FILE);
        std::fs::write(&saved,b"{not an account").unwrap();
        restore_idle(&mut rt,10.0);
        assert!(!pending.exists() && rt.state.settings_panel.account.status.asking.is_some());
        std::fs::remove_file(&saved).unwrap();
        restore_idle(&mut rt,15.0);
        // Anything signed in to the account can leave an approval, so
        // one that has come waits for the person to compare its code.
        assert!(!pending.exists() && remote.writes.lock().unwrap().contains_key(&ask_id()));
        let second=locust_core::profile_sync::granted_match_of(&key,asked["key"].as_str().unwrap());
        assert_eq!(rt.state.settings_panel.account.status.asking.as_ref().unwrap().approvals,[second.clone()]);
        rt.update(|s,_|crate::pages::show(s,crate::pages::Page::Settings));
        rt.frame(0.016);
        let bring=format!("account-bring-approved-{second}");
        crate::your_account_section::test_arm_time(&mut rt.state,0);
        press_key(&mut rt,&bring);
        assert!(!pending.exists());
        crate::your_account_section::test_arm_time(&mut rt.state,500);
        press_key(&mut rt,&bring);
        restore_idle(&mut rt,15.0);
        assert!(pending.is_file(),"the confirmed approval staged the restore");
        assert!(!remote.writes.lock().unwrap().contains_key(&ask_id()));
        rt.frame(0.016);
        assert!(all_text(&rt.elements()).contains("Other computer is ready. Restarting"));
        restore_tick(&mut rt,15.599);
        assert_eq!(restarts.load(Ordering::SeqCst),0);
        restore_tick(&mut rt,15.6);
        assert_eq!(restarts.load(Ordering::SeqCst),1);
        restore_tick(&mut rt,20.0);
        assert_eq!(restarts.load(Ordering::SeqCst),1);
        crate::your_account_section::dispose(&mut rt.state);
        dispose(&mut rt.state);
    }

    #[test]
    fn job218_account_restore_refuses_retired_profile_and_changed_phone_at_each_fresh_gate() {
        // A held download and a held live-run read are two separate gaps.
        // The real phone sign-out retires the authority before the first or
        // second check respectively. A changed profile retires the worker
        // even though the old phone instance itself has not closed yet.
        for situation in ["download","fresh-read","profile"] {
            let (_root,store)=temp_store("account-restore-scope");
            let relay=FakeRelay::new();
            let remote=Arc::new(AccountRemote::default());
            let (_room,_key,code)=restore_copy(&remote);
            let calls=Arc::new(AtomicU64::new(0));
            let reads=calls.clone();
            let run_gate=Arc::new(Mutex::new(None::<Box<dyn FnOnce()+Send>>));
            let gate=run_gate.clone();
            let mut rt=account_window_with_clock(store.clone(),&relay,Arc::new(AccountSecrets::default()),remote.clone(),None,
                Arc::new(move||{
                    reads.fetch_add(1,Ordering::SeqCst);
                    let held=gate.lock().unwrap().take();
                    if let Some(held)=held { held(); }
                    Ok(Vec::new())
                }));
            let restarts=Arc::new(AtomicU64::new(0));
            restore_fixture(&mut rt,restarts.clone());
            account_sign_in(&mut rt,&relay);
            let pending=store.root().join(locust_core::profile_backup::PENDING_RESTORE_FILE);
            type_recovery(&mut rt,&code);
            let (entered,release)=if situation=="download" { account_gate(&remote.get_gate) } else { account_gate(&run_gate) };
            let old_host=crate::your_account_section::test_host(&rt.state);
            confirm_bring(&mut rt);
            assert_ne!(entered.recv_timeout(Duration::from_secs(30)).unwrap(),std::thread::current().id());
            assert!(!pending.exists());
            let (_other, other)=temp_store("account-restore-other-profile");
            if situation=="profile" {
                rt.update(|s,tx| {
                    s.data=Some(other.clone());
                    crate::your_account_section::poll(s,0.0,tx);
                });
            } else {
                press_key(&mut rt,"phone-github-btn");
                account_pump(&mut rt,"the real phone account closed",|s|
                    s.phone_anywhere.as_ref().is_some_and(|a|a.github_login.is_none()));
            }
            release.send(()).unwrap();
            if situation=="profile" {
                let end=std::time::Instant::now()+Duration::from_secs(30);
                while Arc::strong_count(&old_host)>1 {
                    assert!(std::time::Instant::now()<end,"the retired host's actual worker ended");
                    std::thread::yield_now();
                }
            } else {
                account_pump(&mut rt,"the scoped restore answered",crate::your_account_section::test_idle);
            }
            assert!(!pending.exists(),"no stale account/profile may stage a restore");
            assert!(!other.root().join(locust_core::profile_backup::PENDING_RESTORE_FILE).exists());
            assert_eq!(calls.load(Ordering::SeqCst), if situation=="download" {0} else {1},
                "the worker checks phone authority before the possibly slow engine read");
            restore_tick(&mut rt,2.0);
            assert_eq!(restarts.load(Ordering::SeqCst),0);
            crate::your_account_section::dispose(&mut rt.state);
            dispose(&mut rt.state);
        }
    }

    #[test]
    fn job218_account_grant_clock_waits_for_a_definite_phone_receipt() {
        let (_root,store)=temp_store("account-ask-unknown-phone");
        let relay=FakeRelay::new();
        let remote=Arc::new(AccountRemote::default());
        let _copy=restore_copy(&remote);
        let mut rt=account_window(store.clone(),&relay,Arc::new(AccountSecrets::default()),remote.clone());
        account_sign_in(&mut rt,&relay);
        press_key(&mut rt,"account-ask-button");
        restore_idle(&mut rt,0.0);
        let pending=store.root().join(locust_core::profile_backup::PENDING_RESTORE_FILE);
        // A real sign-out held in the phone worker is unknown in the window,
        // not an empty signed-in state or an authority to start a new check.
        let (closing,requested)=std::sync::mpsc::channel();
        let (answer,wait)=std::sync::mpsc::channel();
        let wait=Mutex::new(wait);
        *relay.pair_open_hold.lock().unwrap()=Some(Arc::new(move||{
            closing.send(std::thread::current().id()).unwrap();
            wait.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        press_key(&mut rt,"phone-github-btn");
        assert_ne!(requested.recv_timeout(Duration::from_secs(30)).unwrap(),std::thread::current().id());
        rt.update(|s,_|crate::pages::show(s,crate::pages::Page::Home));
        let copies=remote.copies.load(Ordering::SeqCst);
        restore_tick(&mut rt,5.0);
        assert!(crate::your_account_section::test_idle(&rt.state),"unknown phone receipt holds the due grant check");
        assert_eq!(remote.copies.load(Ordering::SeqCst),copies);
        assert!(rt.state.settings_panel.account.status.asking.is_some() && !pending.exists());
        answer.send(()).unwrap();
        account_pump(&mut rt,"the definite sign-out retires the clock",|s|
            s.phone_anywhere.as_ref().is_some_and(|a|a.github_login.is_none())
                && crate::your_account_section::test_idle(s));
        assert!(rt.state.settings_panel.account.status.asking.is_none());
        restore_idle(&mut rt,10.0);
        assert!(!pending.exists());
        crate::your_account_section::dispose(&mut rt.state);
        dispose(&mut rt.state);
    }

    // ---- A browser holding the window hears what the window hears (index.ts:627 `mirrorToDesk`) ----------------------

    /// Electron's `DESK_EVENTS` (shared/desk-calls.ts:354), word for word: every channel a browser may be told.
    const ELECTRON_DESK_EVENTS: &[&str] = &[
        "appearance:changed",
        "app:update-state",
        "away:since-changed",
        "codex-mission:update",
        "mission-approval:request",
        "mission-approval:withdrawn",
        "folder:pull-request-news",
        "runtime-discovery:event",
        "runtime:install-progress",
        "runtime-updates:changed",
        "scout:away-changed",
        "scout:changed",
        "voice:progress",
    ];

    type Cards = Arc<Mutex<Vec<locust_core::approval::Request>>>;
    type Checks = Arc<Mutex<Vec<(String, String)>>>;

    /// A window whose engine is a stand-in, with a browser paired by Open in your browser's code (not yet holding it).
    fn mirrored_window(tag: &str) -> (TempRoot, FakeRelay, rune::Runtime<State>, DeskBrowser, Cards, Checks) {
        let (root, store) = temp_store(tag);
        let relay = FakeRelay::new();
        let mut rt = headless_phone_window(store, &relay);
        rt.state.appearance = Some(false);
        let cards: Cards = Arc::new(Mutex::new(Vec::new()));
        let checks: Checks = Arc::new(Mutex::new(Vec::new()));
        let (c, k) = (cards.clone(), checks.clone());
        rt.state.phone_anywhere_link.desk_engine =
            Some(Arc::new(move || (c.lock().unwrap().clone(), k.lock().unwrap().clone())));
        click_key(&mut rt, "phone-switch");
        pump_until(&mut rt, "connected", |s| s.phone_anywhere.as_ref().is_some_and(|a| a.enabled && a.connected));
        let browser = pair_desk_browser(&mut rt, &relay);
        (root, relay, rt, browser, cards, checks)
    }

    fn take_window(rt: &mut rune::Runtime<State>, relay: &FakeRelay, browser: &DeskBrowser) {
        desk_frame(relay, browser, 1, serde_json::json!([{ "kind": "take", "id": "t1" }]));
        pump_until(rt, "the browser holds the window", |s| s.elsewhere_cover.covered);
        poll_once(rt);
    }

    fn poll_once(rt: &mut rune::Runtime<State>) {
        rt.update(|s, tx| {
            crate::poll(s, 0.0, tx);
        });
    }

    /// The events (`kind: 'ev'`) in the desk frames from the `from`th on: each channel and its args, decoded.
    fn told_events(relay: &FakeRelay, browser: &DeskBrowser, from: usize) -> Vec<(String, serde_json::Value)> {
        told_desk(relay, browser, from)
            .iter()
            .flat_map(|frame| frame["items"].as_array().cloned().unwrap_or_default())
            .filter(|item| item["kind"] == "ev")
            .map(|item| {
                let args = serde_json::from_str(item["args"].as_str().unwrap()).unwrap();
                (item["channel"].as_str().unwrap().to_owned(), args)
            })
            .collect()
    }

    fn card(id: &str, mission: &str) -> locust_core::approval::Request {
        locust_core::approval::Request {
            approval_id: id.to_owned(),
            mission_id: mission.to_owned(),
            runtime: "codex".to_owned(),
            kind: locust_core::approval::Kind::Command,
            summary: "Run tests".to_owned(),
            detail: "npm test".to_owned(),
            cwd: Some("/repo".to_owned()),
            requested_at: "2026-11-26T12:00:00Z".to_owned(),
            always_covers: None,
            always_key: None,
            data_sent_says: None,
            reversible_says: None,
            patch: None,
            claude_input: None,
            skippable: false,
            answer_in: None,
            questions: Vec::new(),
        }
    }

    #[test]
    // case: a browser holding the window is told a new approval card and a mission update, in Electron's shapes
    fn a_browser_holding_the_window_is_told_a_new_approval_card_and_a_mission_update_as_electron_tells_its_window() {
        let (_root, relay, mut rt, browser, cards, checks) = mirrored_window("desk-mirror-told");
        // A card raised before the browser took the window is the replay's to tell (`replay: 'approvals'`), not news.
        cards.lock().unwrap().push(card("ap_before", "m_before"));
        take_window(&mut rt, &relay, &browser);
        let after_take = told_desk(&relay, &browser, 0).len();
        poll_once(&mut rt);
        assert!(told_events(&relay, &browser, after_take).is_empty(), "nothing new, nothing told");

        cards.lock().unwrap().push(card("ap_live", "m_live"));
        checks.lock().unwrap().push(("m_live".to_owned(), "npm run lint".to_owned()));
        poll_once(&mut rt);
        let told = told_events(&relay, &browser, after_take);
        // shared/ipc.ts MissionApprovalRequest; codex-mission.ts:1393 `edit-check-started`.
        assert_eq!(
            told,
            vec![
                (
                    "mission-approval:request".to_owned(),
                    serde_json::json!([{
                        "approvalId": "ap_live",
                        "runId": "run_m_live",
                        "missionId": "m_live",
                        "runtime": "codex",
                        "kind": "command",
                        "summary": "Run tests",
                        "detail": "npm test",
                        "cwd": "/repo",
                        "requestedAt": "2026-11-26T12:00:00Z",
                    }])
                ),
                (
                    "codex-mission:update".to_owned(),
                    serde_json::json!([{
                        "kind": "edit-check-started",
                        "runId": "run_m_live",
                        "missionId": "m_live",
                        "command": "npm run lint",
                    }])
                ),
            ]
        );

        // The card answered elsewhere goes: `mission-approval:withdrawn` with its id (index.ts:2473).
        let before = told_desk(&relay, &browser, 0).len();
        cards.lock().unwrap().retain(|c| c.approval_id != "ap_live");
        rt.state.appearance = Some(true);
        poll_once(&mut rt);
        assert_eq!(
            told_events(&relay, &browser, before),
            vec![
                ("mission-approval:withdrawn".to_owned(), serde_json::json!(["ap_live"])),
                (
                    "appearance:changed".to_owned(),
                    serde_json::json!([{
                        "theme": "dark",
                        "resolved": "dark",
                        "look": "standard",
                        "liquidOffered": false,
                        "glassGround": "desktop",
                    }])
                ),
            ]
        );
        for (channel, _) in told_events(&relay, &browser, 0) {
            assert!(ELECTRON_DESK_EVENTS.contains(&channel.as_str()), "{channel} is not one isDeskEvent allows");
        }
    }

    #[test]
    // case: a browser that does not hold the window is told nothing the window hears
    fn a_browser_that_does_not_hold_the_window_is_told_nothing_the_window_hears() {
        let (_root, relay, mut rt, browser, cards, checks) = mirrored_window("desk-mirror-not-held");
        cards.lock().unwrap().push(card("ap_1", "m_1"));
        checks.lock().unwrap().push(("m_1".to_owned(), "npm test".to_owned()));
        rt.state.appearance = Some(true);
        poll_once(&mut rt);
        assert!(told_desk(&relay, &browser, 0).is_empty(), "paired, never took it: told nothing");

        // Taken, then taken back by this computer: told `taken`, and nothing the window hears after.
        take_window(&mut rt, &relay, &browser);
        rt.state.phone_anywhere_link.desk.as_ref().unwrap().take_back();
        rt.state.phone_anywhere_link.desk.as_ref().unwrap().flush();
        let after_back = told_desk(&relay, &browser, 0).len();
        cards.lock().unwrap().push(card("ap_2", "m_2"));
        checks.lock().unwrap().push(("m_2".to_owned(), "npm run lint".to_owned()));
        rt.state.appearance = Some(false);
        poll_once(&mut rt);
        poll_once(&mut rt);
        assert!(told_desk(&relay, &browser, after_back).is_empty(), "the window is this computer's again");
    }

    #[test]
    // case: a channel isDeskEvent refuses is never told to the browser holding the window
    fn a_channel_is_desk_event_refuses_is_never_told_to_the_browser_holding_the_window() {
        let (_root, relay, mut rt, browser, cards, _checks) = mirrored_window("desk-mirror-refused");
        take_window(&mut rt, &relay, &browser);
        let after_take = told_desk(&relay, &browser, 0).len();
        // What Electron tells only this computer's window (shared/desk-calls.ts WINDOW_ONLY_EVENTS), through the very
        // host the window's poll tells, alongside a card the browser may hear.
        let host = rt.state.phone_anywhere_link.desk.clone().unwrap();
        host.mirror("locust:github-sign-in-code", &[DeskValue::Json(serde_json::json!({ "code": "ABCD-1234" }))]);
        host.mirror("terminal:event", &[DeskValue::Json(serde_json::json!({ "data": "secret-scrollback" }))]);
        cards.lock().unwrap().push(card("ap_ok", "m_ok"));
        poll_once(&mut rt);
        let told = told_events(&relay, &browser, after_take);
        assert_eq!(told.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>(), ["mission-approval:request"], "{told:?}");
        let sent = format!("{:?}", told_desk(&relay, &browser, 0));
        assert!(!sent.contains("ABCD-1234") && !sent.contains("secret-scrollback"), "{sent}");
    }

    /// Lane check of desk-3 row 2: `mirror_desk` runs on every window poll, so at rest it must cost nothing. Electron's
    /// `mirrorToDesk` (index.ts:627) only forwards what `webContents.send` was already sending, and only to a browser
    /// holding the window: no browser holding it, nothing is read from the engine and nothing is told. Counted with a
    /// stand-in engine: none paired, one paired but not holding, and one that held the window and was taken back.
    #[test]
    fn at_rest_the_mirror_asks_the_engine_nothing_on_any_poll() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let asked = Arc::new(AtomicUsize::new(0));
        let counting = |asked: &Arc<AtomicUsize>| -> DeskEngineHeard {
            let asked = asked.clone();
            Arc::new(move || {
                asked.fetch_add(1, Ordering::SeqCst);
                (vec![card("ap_1", "m_1")], vec![("m_1".to_owned(), "npm test".to_owned())])
            })
        };

        // No phone link at all: no desk host.
        let mut s = State::default();
        s.phone_anywhere_link.desk_engine = Some(counting(&asked));
        for _ in 0..5 {
            mirror_desk(&mut s);
        }
        assert_eq!(asked.load(Ordering::SeqCst), 0, "no desk host: the engine is never asked");

        // A browser paired but not holding the window, through the window's own poll.
        let (_root, relay, mut rt, browser, _cards, _checks) = mirrored_window("desk-mirror-at-rest");
        rt.state.phone_anywhere_link.desk_engine = Some(counting(&asked));
        for _ in 0..5 {
            poll_once(&mut rt);
        }
        assert_eq!(asked.load(Ordering::SeqCst), 0, "paired, not holding: the engine is never asked");
        assert!(told_desk(&relay, &browser, 0).is_empty(), "and nothing is told");

        // Holding it, the engine is asked once a poll (the counter is wired)...
        take_window(&mut rt, &relay, &browser);
        let held = asked.load(Ordering::SeqCst);
        assert!(held >= 1, "holding the window, the engine is read");
        poll_once(&mut rt);
        assert_eq!(asked.load(Ordering::SeqCst), held + 1, "once a poll while held");

        // ...and taken back, never again.
        rt.state.phone_anywhere_link.desk.as_ref().unwrap().take_back();
        rt.state.phone_anywhere_link.desk.as_ref().unwrap().flush();
        let back = asked.load(Ordering::SeqCst);
        let told_back = told_desk(&relay, &browser, 0).len();
        for _ in 0..5 {
            poll_once(&mut rt);
        }
        assert_eq!(asked.load(Ordering::SeqCst), back, "taken back: the engine is never asked");
        assert_eq!(told_desk(&relay, &browser, 0).len(), told_back, "and nothing more is told");
    }

    /// Lane check of desk-3 row 2: index.ts:627 `mirrorToDesk` forwards only what `webContents.send` sends while the
    /// browser holds the window. Taken back, then taken again, the browser is told nothing of what changed in between
    /// as news (cards waiting then reach it only by its own `replay: 'approvals'`); what changes after it holds the
    /// window again is told.
    #[test]
    fn a_browser_taking_the_window_again_is_not_told_what_changed_while_it_did_not_hold_it() {
        let (_root, relay, mut rt, browser, cards, _checks) = mirrored_window("desk-mirror-retake");
        take_window(&mut rt, &relay, &browser);
        poll_once(&mut rt);
        rt.state.phone_anywhere_link.desk.as_ref().unwrap().take_back();
        rt.state.phone_anywhere_link.desk.as_ref().unwrap().flush();
        poll_once(&mut rt);

        // While this computer has the window: a card is raised and the window turns light.
        cards.lock().unwrap().push(card("ap_gap", "m_gap"));
        rt.state.appearance = Some(true);
        poll_once(&mut rt);

        let before = told_desk(&relay, &browser, 0).len();
        desk_frame(&relay, &browser, 2, serde_json::json!([{ "kind": "take", "id": "t2" }]));
        pump_until(&mut rt, "the browser holds the window again", |s| s.elsewhere_cover.covered);
        poll_once(&mut rt);
        poll_once(&mut rt);
        assert!(told_events(&relay, &browser, before).is_empty(), "{:?}", told_events(&relay, &browser, before));

        cards.lock().unwrap().push(card("ap_new", "m_new"));
        poll_once(&mut rt);
        let told = told_events(&relay, &browser, before);
        assert_eq!(told.iter().map(|(c, a)| (c.as_str(), a[0]["approvalId"].clone())).collect::<Vec<_>>(), [("mission-approval:request", serde_json::json!("ap_new"))]);
    }

    #[test]
    // case: what the window hears between two polls, said as Electron's main process says it
    fn what_the_window_hears_between_two_polls_is_said_as_electrons_main_process_says_it() {
        let was = DeskHeard::default();
        let mut now = DeskHeard {
            appearance: was.appearance.clone(),
            update: was.update.clone(),
            notices: vec![locust_core::native::RelayNotice {
                mission_id: "m_1".into(),
                message: "Ada replied.".into(),
                level: "info".into(),
            }],
            starting: Some(locust_core::native::RelayStarting {
                teammate_id: "tm_ada".into(),
                name: "Ada".into(),
                answering: "m_1".into(),
                hop: 2,
            }),
            pr_news: Some(locust_core::pull_requests::PullRequestNews {
                number: 42,
                url: "https://github.com/o/r/pull/42".into(),
                said: "2 of 9 checks failed".into(),
                needs_work: true,
            }),
            ..DeskHeard::default()
        };
        let said = desk_news(&was, &now);
        // shared/ipc.ts CodexMissionUpdate `relay-notice` / `relay-starting`; shared/pull-request.ts PullRequestNews.
        assert_eq!(
            said,
            vec![
                (
                    "codex-mission:update",
                    serde_json::json!({
                        "kind": "relay-notice", "runId": "run_m_1", "missionId": "m_1", "message": "Ada replied.", "level": "info"
                    })
                ),
                (
                    "codex-mission:update",
                    serde_json::json!({ "kind": "relay-starting", "teammateId": "tm_ada", "name": "Ada", "answering": "m_1", "hop": 2 })
                ),
                (
                    "folder:pull-request-news",
                    serde_json::json!({ "number": 42, "url": "https://github.com/o/r/pull/42", "said": "2 of 9 checks failed", "needsWork": true })
                ),
            ]
        );
        let then = now.clone();
        now.starting = None;
        assert_eq!(
            desk_news(&then, &now),
            vec![("codex-mission:update", serde_json::json!({ "kind": "relay-start-settled", "teammateId": "tm_ada" }))]
        );
        assert!(desk_news(&now, &now).is_empty(), "nothing changed, nothing said");

        // shared/ipc.ts AppUpdateState: heldBack is one of Electron's three reasons, or absent.
        let mut update = locust_core::updates::AppUpdateState::default();
        assert!(app_update_json(&update).get("heldBack").is_none(), "{}", app_update_json(&update));
        update.held_back = Some(locust_core::updates::HeldBack::Development);
        assert_eq!(
            app_update_json(&update),
            serde_json::json!({ "phase": "unsupported", "currentVersion": "0.1.0", "everyBuild": false, "heldBack": "development" })
        );
    }
}


#[cfg(test)]
#[path = "desk_code_font_tests.rs"]
mod desk_code_font_tests;
