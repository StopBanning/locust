//! Host wiring for Discord, Slack, and Telegram chat links: connects `chat_link` to the native engine's
//! teammates, turn sender, ledger reader, approval funnels, and organization policy.

use crate::approval::{Answer, Channel, Kind, Request};
use crate::chat_apps::{ChatAppId, ChatAppSettings};
use crate::chat_discord::{DiscordOptions, create_discord_link};
use crate::chat_http::{HttpClient, HttpRequest, HttpResponse, WsCallbacks, WsClient, WsConnection};
use crate::chat_link::{ChatAlert, ChatLink, ChatLinkOptions, ChatMission, ChatStart, ChatTeammate, SettledHow, TokenInput};
use crate::chat_slack::{SlackOptions, create_slack_link};
use crate::chat_telegram::{TelegramOptions, create_native_telegram_link};
use crate::native::{self, Send};
use crate::phone_alerts::{AskKind, PhoneAlert, PhoneAlerts, PhoneAlertsOptions};
use crate::scout::scheduler::ScoutScheduler;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

#[path = "chat_host_wire.rs"]
pub(crate) mod wire;

/// The Settings operations addressed exclusively to the engine that owns these links.
pub enum ChatChange {
    Read,
    Token(TokenInput),
    Pair,
    Remove,
    Alerts(bool),
}
pub const UNSUPPORTED: &str = wire::UNSUPPORTED;

struct NoopHttp;
impl HttpClient for NoopHttp {
    fn send(&self, _req: HttpRequest) -> Result<HttpResponse, String> {
        Err("network disabled".into())
    }
}
impl WsClient for NoopHttp {
    fn connect(&self, _url: &str, _callbacks: Arc<dyn WsCallbacks>) -> Result<Arc<dyn WsConnection>, String> {
        Err("network disabled".into())
    }
}

/// Stop signal for `watch_loop` so stopping ends the wait without sleeping the whole interval.
#[derive(Default)]
struct WatchStop {
    stopped: Mutex<bool>,
    wake: Condvar,
    #[cfg(test)]
    wakes: std::sync::atomic::AtomicUsize,
}

impl WatchStop {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn stop(&self) {
        *crate::invariants::lock(&self.stopped) = true;
        self.wake.notify_all();
    }

    fn is_stopped(&self) -> bool {
        *crate::invariants::lock(&self.stopped)
    }

    fn wait(&self, interval: std::time::Duration) {
        let deadline = std::time::Instant::now() + interval;
        let mut stopped = crate::invariants::lock(&self.stopped);
        while !*stopped {
            let Some(rem) = deadline.checked_duration_since(std::time::Instant::now()) else {
                return;
            };
            if rem.is_zero() {
                return;
            }
            #[cfg(test)]
            self.wakes.fetch_add(1, Ordering::SeqCst);
            let (guard, _) = self.wake.wait_timeout(stopped, rem).unwrap_or_else(|e| e.into_inner());
            stopped = guard;
        }
    }
}

pub struct ChatHost {
    pub discord: Arc<ChatLink>,
    pub slack: Arc<ChatLink>,
    pub telegram: Arc<ChatLink>,
    stop_watch: Arc<WatchStop>,
    alerts: Mutex<Option<Arc<PhoneAlerts>>>,
    alert_inputs: Arc<crate::phone_alert_owner::AlertInputs>,
    watcher: Mutex<Option<std::thread::JoinHandle<()>>>,
    // An in-process fallback also holds this lease. A second process cannot create
    // chat transports even when it could not reach the existing owner's socket.
    _lease: Option<crate::shared_write::Locked>,
}

impl ChatHost {
    fn dispose(&self) {
        self.stop_watch.stop();
        if let Some(alerts)=crate::invariants::lock(&self.alerts).as_ref() {alerts.dispose();}
        for app in crate::chat_apps::CHAT_APPS { self.for_app(app).dispose(); }
        if let Some(watcher) = crate::invariants::lock(&self.watcher).take() {
            let _ = watcher.join();
        }
    }

    pub fn for_app(&self, app: ChatAppId) -> &Arc<ChatLink> {
        match app {
            ChatAppId::Discord => &self.discord,
            ChatAppId::Slack => &self.slack,
            ChatAppId::Telegram => &self.telegram,
        }
    }
}

static HOST: OnceLock<Mutex<Option<Arc<ChatHost>>>> = OnceLock::new();
static CLOSING: AtomicBool = AtomicBool::new(false);
// A Settings mutation, including replacing a token, cannot interleave another mutation.
static MUTATION: Mutex<()> = Mutex::new(());

/// Bumped each time a chat app's link reports a change of its own (a pairing, a dropped connection), the way
/// Electron's `onChanged` pushes it to the Settings row (ChatAppRow.tsx:16-18). The open App section reads again
/// when this moves.
static CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OWNER_EPOCH: OnceLock<u64> = OnceLock::new();

/// How many changes the chat app links have reported so far.
pub fn changes() -> u64 { crate::engine_api::api().chat_changes() }

pub(crate) fn local_changes() -> u64 {
    // A restarted engine must be a different revision, even when no callback has
    // yet fired. The existing bundled reader compares this scalar, never a token.
    OWNER_EPOCH.get().copied().unwrap_or_default().wrapping_add(CHANGES.load(Ordering::Relaxed))
}

fn owner_started() {
    OWNER_EPOCH.get_or_init(|| {
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        ((at.as_nanos() as u64).rotate_left(17) ^ u64::from(std::process::id())).max(1)
    });
    crate::engine_api::changed();
}

fn build_options(dir: std::path::PathBuf) -> ChatLinkOptions {
    ChatLinkOptions {
        directory: dir,
        secrets: crate::own_models::secrets(),
        refusal: Arc::new(|| crate::org_policy::feature_refusal(Some(&crate::org_policy::current()), "chatApps")),
        computer: Arc::new(computer_name),
        team: Arc::new(read_team),
        start: Arc::new(start_turn),
        read: Arc::new(read_mission),
        live: Arc::new(is_mission_live),
        carried: Arc::new(|id| native::may_tell_of_end(id) == Some(false)),
        waiting: Arc::new(|| {
            native::waiting_approvals()
                .into_iter()
                .map(|r| {
                    let who = native::approvals_channel().teammate_for(&r.mission_id);
                    (r, who)
                })
                .collect()
        }),
        decide: Arc::new(|answer| match answer {
            Answer::Decision { approval_id, decision, reason } => {
                native::decide_approval(&approval_id, decision, reason).is_ok()
            }
            Answer::Answers { approval_id, answers } => {
                native::answer_approval(&approval_id, answers).is_ok()
            }
        }),
        changed: Some(Arc::new(|_| {
            CHANGES.fetch_add(1, Ordering::Relaxed);
            crate::engine_api::changed();
        })),
        note: None,
        now: None,
        typing_ms: None,
    }
}

fn computer_name() -> String {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::NSProcessInfo;
        let name = NSProcessInfo::processInfo().hostName().to_string();
        if !name.is_empty() {
            return name;
        }
    }
    "this computer".into()
}

fn read_team() -> Vec<ChatTeammate> {
    let Some(store) = native::store() else {
        return Vec::new();
    };
    read_team_in(&store)
}

fn read_team_in(store: &crate::store::Store) -> Vec<ChatTeammate> {
    let Ok(saved) = crate::people::team(store) else {
        return Vec::new();
    };
    saved["teammates"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    let id = t["teammateId"].as_str()?.to_owned();
                    let name = t["name"].as_str()?.to_owned();
                    let role = t["role"].as_str().unwrap_or("").to_owned();
                    Some(ChatTeammate { teammate_id: id, name, role })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn start_turn(teammate_id: &str, text: &str, follow_up_of: Option<&str>) -> ChatStart {
    let Some(store) = native::store() else {
        return ChatStart::Err { message: "Locust's data folder could not be found.".into() };
    };
    start_turn_in(&store, teammate_id, text, follow_up_of, native::send)
}

fn start_turn_in(store: &crate::store::Store, teammate_id: &str, text: &str, follow_up_of: Option<&str>,
    send: impl FnOnce(Send) -> Result<crate::engine::Started, String>) -> ChatStart {
    let Ok(saved) = crate::people::team(store) else {
        return ChatStart::Err { message: "Could not read your team.".into() };
    };
    let Some(entry) = saved["teammates"].as_array().and_then(|arr| arr.iter().find(|t| t["teammateId"] == teammate_id)) else {
        return ChatStart::Err { message: "That teammate is no longer in Locust.".into() };
    };
    let teammate = crate::engine::Teammate {
        id: teammate_id.to_owned(),
        name: entry["name"].as_str().unwrap_or("").to_owned(),
        role: entry["role"].as_str().unwrap_or("").to_owned(),
        runtime: entry["route"]["runtime"].as_str().map(str::to_owned),
        model: entry["route"]["model"].as_str().map(str::to_owned),
        account: entry["route"]["account"].as_str().map(str::to_owned),
        busy: false,
        runs_in: entry["runsIn"].as_str().unwrap_or("ask").to_owned(),
        folder: entry["folder"].as_str().map(str::to_owned),
    };
    match send(Send {
        teammate,
        conversation: follow_up_of.map(str::to_owned),
        prompt: text.to_owned(),
        model: None,
        effort: None,
    }) {
        Ok(started) => ChatStart::admitted(started.conversation_id, started.turn),
        Err(message) => ChatStart::Err { message },
    }
}

fn read_mission(mission_id: &str) -> Option<ChatMission> {
    let store = native::store()?;
    let path = store.ledger_dir().ok()?.join(format!("{mission_id}.jsonl"));
    if !path.exists() {
        return None;
    }
    let snap = crate::ledger::read_transcript(&path);
    let events: Vec<serde_json::Value> = snap
        .items
        .iter()
        .filter_map(|item| match item {
            crate::ledger::Item::Assistant { item_id, text, r#final } => Some(serde_json::json!({
                "type": "message.delta",
                "payload": { "itemId": item_id, "operation": "replace", "text": text, "final": r#final }
            })),
            crate::ledger::Item::Note { level, text } if level == "error" => Some(serde_json::json!({
                "type": "run.failed",
                "payload": { "message": text }
            })),
            _ => None,
        })
        .collect();
    let phase = if snap.running {
        "running"
    } else if snap.failed {
        "failed"
    } else if snap.run_end() == Some(crate::ledger::RunEnd::Cancelled) {
        "cancelled"
    } else {
        "completed"
    };
    Some(ChatMission {
        mission_id: mission_id.to_owned(),
        phase: phase.to_owned(),
        events,
        // A turn carried on, or sent to fix a check, is told of in the chat its first turn came from.
        started_by_kind: snap.metadata.as_ref().and_then(|m| m.started_by_kind.clone()),
        continues_from_mission_id: snap.metadata.as_ref().and_then(|m| m.parent.clone()),
        host_failure_message: None,
    })
}

fn is_mission_live(mission_id: &str) -> bool {
    native::store()
        .and_then(|s| s.ledger_dir().ok())
        .map(|d| d.join(format!("{mission_id}.jsonl")))
        .filter(|p| p.exists())
        .map(|p| crate::ledger::read_transcript(&p))
        // A record a crash cut short never says it ended, and its turn is over.
        .is_some_and(|snap| snap.running && !native::orphaned(mission_id))
}

/// The one owner of a data folder's chat apps: held while the returned lock is kept, refused to everyone else until then.
fn owner_lease(dir: &Path) -> Option<crate::shared_write::Locked> {
    std::fs::create_dir_all(dir).ok()?;
    let mut open = std::fs::OpenOptions::new();
    open.create(true).truncate(false).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.mode(0o600);
    }
    let lease = open.open(dir.join("chat-host.lock")).ok()?;
    lease.try_lock().ok()?;
    Some(crate::shared_write::Locked::new(lease))
}

fn host() -> Option<Arc<ChatHost>> {
    if CLOSING.load(Ordering::SeqCst) || crate::engine_api::shared() { return None; }
    let lock = HOST.get_or_init(|| Mutex::new(None));
    let mut guard = crate::invariants::lock(lock);
    if CLOSING.load(Ordering::SeqCst) { return None; }
    if let Some(ref h) = *guard {
        return Some(h.clone());
    }
    #[cfg(test)]
    if let Some(h) = tests::process_test_host() {
        *guard = Some(h.clone());
        owner_started();
        return Some(h);
    }
    if cfg!(test) { return None; }
    let dir = native::store()?.root().to_path_buf();
    let lease = owner_lease(&dir)?;
    #[cfg(target_os = "macos")]
    let (http, ws): (Arc<dyn HttpClient>, Arc<dyn WsClient>) = {
        let client = Arc::new(crate::chat_http::mac::MacUrlSessionClient::new());
        (client.clone(), client)
    };
    #[cfg(not(target_os = "macos"))]
    let (http, ws): (Arc<dyn HttpClient>, Arc<dyn WsClient>) = {
        let noop = Arc::new(NoopHttp);
        (noop.clone(), noop)
    };
    let _ = NoopHttp;

    let discord = create_discord_link(
        DiscordOptions { http: http.clone(), ws: ws.clone(), api: None, version: None },
        build_options(dir.clone()),
    );
    let slack = create_slack_link(
        SlackOptions { http: http.clone(), ws, api: None },
        build_options(dir.clone()),
    );
    let telegram = create_native_telegram_link(
        TelegramOptions { http, api: None, poll_seconds: None },
        build_options(dir.clone()),
    );
    discord.load();
    slack.load();
    telegram.load();
    let inputs=Arc::new(crate::phone_alert_owner::AlertInputs::new(dir));
    if let Some(store)=native::store(){inputs.bootstrap(store.electron());}
    let h = Arc::new(ChatHost { discord, slack, telegram, stop_watch: WatchStop::new(),
        alerts:Mutex::new(None), alert_inputs:inputs,
        watcher: Mutex::new(None), _lease: Some(lease) });
    *guard = Some(h.clone());
    owner_started();
    watch_cards(&h, store_ledger_dir());
    Some(h)
}

fn store_ledger_dir() -> Option<std::path::PathBuf> {
    native::store().and_then(|s| s.ledger_dir().ok())
}

// ---- approval cards in the chat apps (main/index.ts showApproval, answerApproval, withdrawCard, phoneAlerts' send) ----

/// How often the approval channel's cards are looked at: the window's own poll reads the same list (attention_watch).
const WATCH_MS: u64 = 500;
/// A card that left the channel while its turn goes on, with no answer in its record by then, was taken down
/// (index.ts withdrawCard: "No longer asked."). Its record is waited for first: the turn writes an answer when the
/// runtime next speaks.
const GONE_AFTER_LOOKS: u32 = 60;

/// Whether Locust's window is behind another app or minimized (index.ts phoneAlerts `away`). Nothing is said to a chat
/// app while it is in front: the window shows the card.
static WINDOW_AWAY: AtomicBool = AtomicBool::new(true);

/// The window says whether it is away (behind another app, or minimized), as phoneAlerts' `away` asks.
pub fn window_away(away: bool) { crate::engine_api::api().chat_away(away); }

pub(crate) fn local_away(away: bool) {
    WINDOW_AWAY.store(away, Ordering::SeqCst);
}

/// What the chat apps hear of approval cards. A card raised goes to every link, which posts it only when its turn came
/// from that chat (index.ts:2590 `link.cardRaised`), and to the alert rules, which bring it to a chat whose switch is on
/// while the person is away (index.ts:3105). A card that leaves the channel is settled in each chat that shows it, by
/// the answer its turn recorded (index.ts:2463 `link.cardSettled`), or as taken down (index.ts:2475); one whose turn
/// ended is left to the link's own run-end words.
struct CardHook {
    links: Vec<Arc<ChatLink>>,
    alerts: Arc<PhoneAlerts>,
    seen: HashMap<String, Request>,
    leaving: HashMap<String, (Request, u32)>,
}

impl CardHook {
    fn new(links: Vec<Arc<ChatLink>>, alerts: Arc<PhoneAlerts>) -> Self {
        Self { links, alerts, seen: HashMap::new(), leaving: HashMap::new() }
    }

    /// A chat the organization turned off starts again when it is allowed.
    fn start_allowed(&self) {
        for link in &self.links {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| link.start_if_allowed()));
        }
    }

    fn tick(
        &mut self,
        waiting: Vec<Request>,
        name_of: &dyn Fn(&str) -> Option<String>,
        answer_of: &dyn Fn(&Request) -> Option<SettledHow>,
        live: &dyn Fn(&str) -> bool,
    ) {
        let now: HashMap<String, Request> = waiting.into_iter().map(|r| (r.approval_id.clone(), r)).collect();
        let raised: Vec<Request> = now.values().filter(|r| !self.seen.contains_key(&r.approval_id)).cloned().collect();
        for (id, card) in self.seen.drain() {
            if !now.contains_key(&id) {
                self.leaving.insert(id, (card, 0));
            }
        }
        self.seen = now;
        let mut raised = raised;
        raised.sort_by(|a, b| a.requested_at.cmp(&b.requested_at));
        for card in raised {
            let name = name_of(&card.mission_id);
            for link in &self.links {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    link.card_raised(&card, name.as_deref());
                }));
            }
            let kind = if card.kind == Kind::Question { AskKind::Question } else { AskKind::Approval };
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.alerts.approval(name.as_deref(), kind, Some(&card.approval_id));
            }));
        }
        let mut settled: Vec<(String, SettledHow)> = Vec::new();
        self.leaving.retain(|id, (card, looks)| {
            if let Some(how) = answer_of(card) {
                settled.push((id.clone(), how));
                return false;
            }
            if !live(&card.mission_id) {
                // The turn ended: each link says so of its cards when told the run ended (chat_link run_ended).
                return false;
            }
            *looks += 1;
            if *looks >= GONE_AFTER_LOOKS {
                settled.push((id.clone(), SettledHow::Gone));
                return false;
            }
            true
        });
        for (id, how) in settled {
            for link in &self.links {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    link.card_settled(&id, how);
                }));
            }
        }
    }
}

/// One look at the approval channel: the cards waiting, each named by its turn's teammate, and how a card that left
/// was answered, read from its turn's record.
fn watch_once(
    hook: &mut CardHook,
    channel: &Channel,
    ledger_dir: Option<&Path>,
    team: &dyn Fn() -> Vec<ChatTeammate>,
    live: &dyn Fn(&str) -> bool,
) {
    let name_of = |mission_id: &str| {
        let teammate_id = channel.teammate_for(mission_id)?;
        team().into_iter().find(|m| m.teammate_id == teammate_id).map(|m| m.name)
    };
    let answer_of = |card: &Request| {
        ledger_dir.and_then(|dir| answer_in_record(&dir.join(format!("{}.jsonl", card.mission_id)), &card.approval_id))
    };
    hook.tick(channel.waiting(), &name_of, &answer_of, live);
}

/// The answer a turn's record keeps for a card (index.ts recordAnswer), as a chat app says it: an Always is said as
/// allowed, as answerApproval tells the links.
fn answer_in_record(path: &Path, approval_id: &str) -> Option<SettledHow> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines().rev().filter(|line| line.contains(approval_id)).find_map(|line| {
        let record: serde_json::Value = serde_json::from_str(line).ok()?;
        if record["recordType"] != "mission.approval" || record["approval"]["approvalId"] != approval_id {
            return None;
        }
        match record["approval"]["answer"].as_str()? {
            "allowed" | "allowed-always" => Some(SettledHow::Allowed),
            "denied" => Some(SettledHow::Denied),
            "answered" => Some(SettledHow::Answered),
            _ => None,
        }
    })
}

/// The alert rules' parts as each chat whose switch is on is told them (index.ts:3105): each card still waiting, with
/// its buttons, and the other lines, who and what kind only. A card answered since it was raised is not told at all.
fn chat_alert_of(parts: &[PhoneAlert], waiting: &[Request]) -> Option<ChatAlert> {
    let cards: Vec<(Request, Option<String>)> = parts
        .iter()
        .filter_map(|part| {
            let id = part.approval_id.as_deref()?;
            waiting.iter().find(|r| r.approval_id == id).map(|r| (r.clone(), part.who.clone()))
        })
        .collect();
    let lines: Vec<(String, String)> =
        parts.iter().filter(|part| part.approval_id.is_none()).map(|part| (part.title.clone(), part.body.clone())).collect();
    (!cards.is_empty() || !lines.is_empty()).then_some(ChatAlert { cards, lines })
}

type Waiting = Arc<dyn Fn() -> Vec<Request> + std::marker::Send + Sync>;
type Away = Arc<dyn Fn() -> bool + std::marker::Send + Sync>;

/// The rules engine sends one merged alert to the one phone recipient,
/// and its parts to the participating chat links (index.ts:3138–3155).
#[cfg(test)]
fn chat_alerts(links:Vec<Arc<ChatLink>>, waiting:Waiting, away:Away,
    now_ms:Arc<dyn Fn()->i64+std::marker::Send+Sync>, scheduler:Arc<dyn ScoutScheduler>)->Arc<PhoneAlerts> {
    chat_alerts_owned(links,waiting,away,now_ms,scheduler,
        Arc::new(crate::phone_alert_owner::AlertInputs::new(std::path::PathBuf::new())))
}

fn chat_alerts_owned(
    links: Vec<Arc<ChatLink>>,
    waiting: Waiting,
    away: Away,
    now_ms: Arc<dyn Fn() -> i64 + std::marker::Send + Sync>,
    scheduler: Arc<dyn ScoutScheduler>,
    inputs:Arc<crate::phone_alert_owner::AlertInputs>,
) -> Arc<PhoneAlerts> {
    let phone=inputs.clone();
    let quiet=inputs.clone();
    let night=inputs.clone();
    PhoneAlerts::new(PhoneAlertsOptions {
        send: Arc::new(move |_: &PhoneAlert, parts: &[PhoneAlert]| {
            // An alert may have waited to be merged: a card answered meanwhile buzzes nobody.
            let open = waiting();
            let still: Vec<PhoneAlert> = parts
                .iter()
                .filter(|part| part.approval_id.as_deref().is_none_or(|id| open.iter().any(|card| card.approval_id == id)))
                .cloned()
                .collect();
            if !still.is_empty() && phone.queue(&crate::phone_alerts::merged_alert(&still)) && OWNER_EPOCH.get().is_some() {
                CHANGES.fetch_add(1, Ordering::Relaxed);
                crate::engine_api::changed();
            }
            if let Some(said) = chat_alert_of(&still, &open) {
                for link in &links {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        link.alert(said.clone());
                    }));
                }
            }
        }),
        away,
        quiet: Arc::new(move |at| quiet.quiet(at)),
        approvals_at_night: Some(Arc::new(move||night.night())),
        card_open: Some(Arc::new(move|id|inputs.card_open(id))),
        now_ms,
        scheduler,
    })
}

fn watch_loop(
    mut hook: CardHook,
    channel: &dyn Fn() -> Arc<Channel>,
    ledger_dir: Option<&Path>,
    team: &dyn Fn() -> Vec<ChatTeammate>,
    live: &dyn Fn(&str) -> bool,
    stop: &WatchStop,
    interval: std::time::Duration,
) {
    while !stop.is_stopped() {
        hook.start_allowed();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let ch = channel();
            watch_once(&mut hook, &ch, ledger_dir, team, live);
        }));
        if stop.is_stopped() {
            return;
        }
        stop.wait(interval);
    }
}

fn watch_cards(h: &Arc<ChatHost>, ledger_dir: Option<std::path::PathBuf>) {
    let links = vec![h.discord.clone(), h.slack.clone(), h.telegram.clone()];
    let alerts = chat_alerts_owned(
        links.clone(),
        Arc::new(native::waiting_approvals),
        Arc::new(|| WINDOW_AWAY.load(Ordering::SeqCst)),
        Arc::new(|| chrono::Utc::now().timestamp_millis()),
        crate::scout::scheduler::RealScheduler::new(),
        h.alert_inputs.clone(),
    );
    *crate::invariants::lock(&h.alerts)=Some(alerts.clone());
    let hook = CardHook::new(links, alerts);
    let stop = h.stop_watch.clone();
    let watcher = std::thread::Builder::new().name("chat-cards".into()).spawn(move || {
        watch_loop(
            hook,
            &native::approvals_channel,
            ledger_dir.as_deref(),
            &read_team,
            &is_mission_live,
            &stop,
            std::time::Duration::from_millis(WATCH_MS),
        );
    }).ok();
    *crate::invariants::lock(&h.watcher) = watcher;
}

/// Start once in the process that owns turns (Electron index.ts:10788-10807).
/// The caller runs this outside the UI and socket accept loops.
pub(crate) fn start_local() { let _ = host(); }

/// Requests designated for this engine, from the routine/Scout owners.
pub(crate) fn alert_event(event: crate::phone_alert_owner::Event) -> Result<(),String> {
    let h=host().ok_or("This Locust does not have its alert owner.")?;
    let alerts=crate::invariants::lock(&h.alerts).clone().ok_or("This Locust does not have its alert rules.")?;
    apply_alert_event(&h.alert_inputs,&alerts,event)
}

fn apply_alert_event(inputs:&crate::phone_alert_owner::AlertInputs,alerts:&PhoneAlerts,event:crate::phone_alert_owner::Event)->Result<(),String>{
    use crate::phone_alert_owner::Event;
    match event {
        Event::RoutineOk{mission,step,name}=>{
            if !crate::ledger::safe_id(&mission)||step==0||name.as_ref().is_some_and(|n|n.chars().count()>200){return Err("Unreadable routine alert.".into());}
            if inputs.first(format!("routine:{mission}:{step}")) {alerts.routine_ok(name.as_deref());}
        }
        Event::ScoutRaised{cards}=>{
            if cards.len()>256||cards.iter().any(|c|!crate::ledger::safe_id(&c.card_id)||c.key.chars().count()>1024){return Err("Unreadable Scout alerts.".into());}
            let cards:Vec<_>=cards.into_iter().filter(|c|inputs.first(format!("scout:{}",c.card_id))).collect();
            alerts.scout_cards(&cards);
        }
        Event::ScoutState{quiet,cards}=>{
            if cards.len()>1024||cards.iter().any(|id|!crate::ledger::safe_id(id))||quiet.is_some_and(|q|q[0]>=24||q[1]>=24){return Err("Unreadable Scout alert settings.".into());}
            inputs.state(quiet,cards);
        },
    }
    Ok(())
}

pub(crate) fn held_alerts(since:i64)->Vec<crate::scout::log::ScoutHeldAlert> {
    host().and_then(|h|crate::invariants::lock(&h.alerts).clone()).map_or_else(Vec::new,|alerts|alerts.held_since(since))
}

/// This checked read must never start another owner or promise an
/// empty list when the single owner's alerts are not loaded yet.
pub(crate) fn held_alerts_checked(since:i64)->Result<Vec<crate::scout::log::ScoutHeldAlert>,String>{
    let owner=HOST.get().and_then(|held|crate::invariants::lock(held).clone())
        .ok_or("Scout's held alerts could not be read.")?;
    let alerts=crate::invariants::lock(&owner.alerts).clone().ok_or("Scout's held alerts could not be read.")?;
    Ok(alerts.held_since(since))
}

/// Only a scoped phone recipient explicitly opts into this consuming road.
pub(crate) fn phone_receipt(token:&str,night:bool)->Vec<crate::phone_alert_owner::Delivery> {
    host().map_or_else(Vec::new,|h|h.alert_inputs.read_phone(token,night))
}
pub(crate) fn phone_retire(token:&str){
    if let Some(h)=host(){h.alert_inputs.retire(token);}
}



/// Quit joins any initializing host before it leaves its lease. Nothing can
/// initialize after CLOSING, and a new engine never connects beside the old one.
pub(crate) fn stop_local() {
    if cfg!(test) && std::env::var_os("LOCUST_TEST_CHAT_OWNER_ROOT").is_none() && HOST.get().is_none_or(|h| crate::invariants::lock(h).is_none()) { return; }
    CLOSING.store(true, Ordering::SeqCst);
    let _mutating = crate::invariants::gate(&MUTATION);
    let h = HOST.get().and_then(|h| crate::invariants::lock(h).take());
    if let Some(h) = h { h.dispose(); }
}

/// All window operations pass the selected engine. There is deliberately no
/// local fallback when an installed engine cannot answer.
pub fn request(app: ChatAppId, change: ChatChange) -> Result<ChatAppSettings, String> {
    crate::engine_api::api().chat(app, change)
}

pub(crate) fn local_request(app: ChatAppId, change: ChatChange) -> Result<ChatAppSettings, String> {
    if matches!(change, ChatChange::Read) {
        return host().map(|h| h.for_app(app).settings()).ok_or_else(|| "Chat apps are unavailable.".into());
    }
    let _mutating = crate::invariants::gate(&MUTATION);
    let h = host().ok_or("Chat apps are unavailable.")?;
    // Re-check policy after admission; the window may show an older Settings row.
    if let Some(why) = managed_refusal() {
        let mut out = h.for_app(app).settings();
        out.message = Some(why);
        return Ok(out);
    }
    let link = h.for_app(app);
    Ok(match change {
        ChatChange::Read => unreachable!(),
        ChatChange::Token(input) => link.set_token(input),
        ChatChange::Pair => link.new_link(),
        ChatChange::Remove => link.remove(),
        ChatChange::Alerts(on) => link.set_alerts(on),
    })
}

/// The in-process test/fixture view of a disabled host still reads Off.
pub fn settings(app: ChatAppId) -> ChatAppSettings {
    request(app, ChatChange::Read).unwrap_or_default()
}

pub fn managed_refusal() -> Option<String> {
    crate::org_policy::feature_refusal(Some(&crate::org_policy::current()), "chatApps")
}

#[cfg(test)]
pub(crate) fn test_carried_in_link(id: &str) -> bool {
    let Some(store)=native::store() else { return false };
    (build_options(store.root().to_path_buf()).carried)(id)
}

#[cfg(test)]
pub(crate) static TEST_END_OBSERVER: Mutex<Option<(std::path::PathBuf, std::sync::mpsc::Sender<(String, Option<bool>)>)>> = Mutex::new(None);

pub fn on_run_ended(mission_id: &str) {
    #[cfg(test)]
    if let Some((root, sender)) = crate::invariants::lock(&TEST_END_OBSERVER).as_ref() {
        if native::store().is_some_and(|store| store.root() == root) {
            let _=sender.send((mission_id.to_owned(), native::may_tell_of_end(mission_id)));
        }
    }
    if let Some(h) = host() {
        if native::may_tell_of_end(mission_id)==Some(true)
            && h.alert_inputs.first(format!("end:{mission_id}"))
            && let Some(turn)=native::turn_records(mission_id)
            && let Some(alerts)=crate::invariants::lock(&h.alerts).clone()
        {
            let owner=native::store().and_then(|store|crate::people::owner_of(&store,mission_id));
            let roster=read_team();
            let name=owner.as_deref().and_then(|id|roster.iter().find(|mate|mate.teammate_id==id)).map(|mate|mate.name.as_str());
            let ended=turn.events.iter().rev().find(|e|matches!(e["type"].as_str(),Some("run.completed"|"run.failed"|"run.cancelled")));
            let completed=ended.is_some_and(|e|e["type"]=="run.completed");
            match crate::attention::run_ended(&turn.events,completed) {
                Some(crate::attention::RunEnded::Decision{..})=>alerts.approval(name,AskKind::Question,None),
                Some(crate::attention::RunEnded::Limit{runtime,..})=>{
                    let runtime=if runtime.is_empty(){turn.metadata["runtime"].as_str().unwrap_or("")}else{&runtime};
                    alerts.limit(name,crate::carry_on::display_name(runtime));
                }
                None if ended.is_some_and(|e|e["type"]=="run.failed"&&e["payload"]["kind"]=="quota-exhausted")=>
                    alerts.limit(name,crate::carry_on::display_name(turn.metadata["runtime"].as_str().unwrap_or(""))),
                _=>{}
            }
        }
        h.discord.on_run_ended(mission_id);
        h.slack.on_run_ended(mission_id);
        h.telegram.on_run_ended(mission_id);
    }
}

#[cfg(test)]
#[path = "chat_host_tests.rs"]
mod tests;
