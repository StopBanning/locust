//! THE DOOR'S TOOLS: what another app on this computer may ask Locust to do (locust-mcp-tools.ts).
//!
//! Another app (Claude Code, Codex, a chat app) is a guest. It may list the teammates, start a conversation with one,
//! continue it, read its reply, stop a turn it started, and, while the person allows it, see their conversations. A turn
//! it starts runs in Ask unless the person turned on "Use each teammate's own mode"; then in the teammate's saved mode,
//! or a mode and folder the app names, checked here. Approval cards go only to Locust's window: there is no tool to
//! answer one. A question card (a finished turn asking the person to choose) is another thing: read_reply gives it,
//! and answer_question sends what pressing an option sends (0.878). Every refusal says that nothing was started, sent or stopped, so an app never retries blind.
//!
//! The rules and words follow Electron's. Routines run through the routine card's own path (0.704), only where the
//! window offered its runner; elsewhere they are said the way Electron's tools say it for a server that does not offer
//! them.

use crate::approval::Mode;
use crate::claude_cloud::ClaudeCloudAnswer;
use crate::cloud_tasks::FolderOnGitHub;
use crate::claude_cloud::CloudSendResult;
use crate::door_cloud::{CloudChat, CloudRead, CloudStart};
use crate::engine::Teammate;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

/// The longest `read_reply` waits for an answer when asked to (MCP_WAIT_LIMIT_S).
pub const WAIT_LIMIT_S: u64 = 20;

/// The words Locust's own mode control uses (MODE_NAME), and the modes an app may name.
const MODES: [&str; 5] = ["ask", "plan", "accept-edits", "approve-each", "auto"];
/// Modes that change nothing: a routine made only of these may run from outside with the switch off.
const READ_ONLY: [&str; 2] = ["ask", "plan"];
pub(crate) const NO_ROUTINES: &str = "This Locust does not offer routines to other apps.";

/// MODE_NAME: the words Locust's own mode control uses, for a sentence a person may read.
fn mode_name(mode: &str) -> &str {
    match mode {
        "ask" => "Ask",
        "plan" => "Plan",
        "accept-edits" => "Edit",
        "approve-each" => "Approve each action",
        "auto" => "Auto",
        other => other,
    }
}

/// One tool's answer, as MCP carries it: text, whether it is a refusal, and a status an app can read without parsing.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolResult {
    pub text: String,
    pub is_error: bool,
    pub structured: Option<Value>,
}

impl ToolResult {
    pub fn ok(text: impl Into<String>) -> Self {
        Self { text: text.into(), is_error: false, structured: None }
    }
    pub fn refused(text: impl Into<String>) -> Self {
        Self { text: text.into(), is_error: true, structured: None }
    }
    /// The JSON the door answers with (McpToolResult).
    pub fn to_json(&self) -> Value {
        let mut out = json!({"content": [{"type": "text", "text": self.text}]});
        if self.is_error {
            out["isError"] = json!(true);
        }
        if let Some(s) = &self.structured {
            out["structuredContent"] = s.clone();
        }
        out
    }
}

/// A turn the door asks the engine to start.
#[derive(Debug, Clone)]
pub struct StartRequest {
    pub teammate: Teammate,
    pub prompt: String,
    /// The conversation's newest turn, for a follow-up.
    pub follow_up_of: Option<String>,
    pub mode: Mode,
    /// A folder the app named (checked), or the folder the conversation was started in.
    pub folder: Option<PathBuf>,
    /// A follow-up keeps its conversation's runtime and model; a model and effort the app named for this turn alone.
    pub runtime: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// A follow-up's account, kept from its conversation (`routeOverrideFor`): `Some(None)` is the machine's own
    /// sign-in. `None`, for a new conversation, follows the teammate's saved route.
    pub account: Option<Option<String>>,
    /// The app's own id for the message, kept with the turn it starts, so a retry of it is known.
    pub message_id: Option<String>,
}

/// The route a turn ran on, as the host holds it (index.ts `TurnRoute`): what a follow-up of it keeps.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Route {
    pub runtime: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub account: Option<String>,
}

/// What the engine reports once a turn is running: its id and the mode it really runs in.
#[derive(Debug, Clone, PartialEq)]
pub struct Begun {
    pub mission_id: String,
    pub mode: String,
    pub runtime: Option<String>,
    pub model: Option<String>,
}

/// One turn read from its ledger: what the tools need of `PublicRecoveredMission`.
#[derive(Debug, Clone, Default)]
pub struct Turn {
    pub mission_id: String,
    pub prompt: String,
    pub runtime: Option<String>,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub sandbox: Option<String>,
    pub started_by: Value,
    pub cwd: Option<String>,
    pub effort: Option<String>,
    /// The account its route recorded (`resolvedRouteId`), None for the machine's own sign-in.
    pub account: Option<String>,
    pub events: Vec<Value>,
    pub host_failure_message: Option<String>,
    pub updated: String,
}

impl Turn {
    /// Built from a ledger's records: the `mission.created` metadata and every event, in order.
    pub fn from_records(records: &[Value]) -> Option<Self> {
        let meta = records.iter().find(|r| r["recordType"] == "mission.created").map(|r| &r["metadata"])?;
        let text = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        let mut events: Vec<(u64, Value)> = records
            .iter()
            .filter_map(|r| r.get("event"))
            .map(|e| (e["sequence"].as_u64().unwrap_or(0), e.clone()))
            .collect();
        events.sort_by_key(|(s, _)| *s);
        events.dedup_by_key(|(s, _)| *s);
        let host_failure_message = records
            .iter()
            .rev()
            .find(|r| r["recordType"] == "mission.host_failure")
            .and_then(|r| text(&r["failure"]["message"]));
        let updated = records.iter().rev().find_map(|r| r["occurredAt"].as_str().map(str::to_owned)).unwrap_or_default();
        Some(Self {
            mission_id: text(&meta["missionId"])?,
            prompt: meta["prompt"].as_str().unwrap_or_default().to_owned(),
            runtime: text(&meta["runtime"]),
            model: text(&meta["model"]).filter(|m| m != "account-default"),
            mode: text(&meta["mode"]),
            sandbox: text(&meta["sandbox"]),
            started_by: meta["startedBy"].clone(),
            cwd: text(&meta["command"]["cwd"]),
            effort: text(&meta["effort"]),
            account: meta["resolvedRouteId"].as_str().and_then(crate::agent_accounts::account_from_route).map(str::to_owned),
            events: events.into_iter().map(|(_, e)| e).collect(),
            host_failure_message,
            updated,
        })
    }

    /// The terminal event's word: completed, failed or cancelled; otherwise the turn is unfinished.
    pub fn phase(&self) -> &'static str {
        match self.events.iter().rev().find_map(|e| e["type"].as_str().filter(|t| t.starts_with("run.") && *t != "run.started")) {
            Some("run.completed") => "completed",
            Some("run.failed") => "failed",
            Some("run.cancelled") => "cancelled",
            _ if self.host_failure_message.is_some() => "failed",
            _ => "interrupted",
        }
    }

    /// Started by another app through the door.
    pub fn from_app(&self) -> bool {
        self.started_by["kind"] == "mcp"
    }
}

/// A Claude cloud chat's id is Locust's own `cc_…` session id; a turn's is `mission_…`.
fn is_cloud(id: &str) -> bool {
    id.starts_with("cc_")
}

/// conversation-folder.ts: the folder a conversation an app (or a carry-on) started works in, when it named one.
pub fn conversation_folder(started_by: &Value) -> Option<String> {
    if started_by["kind"] != "mcp" && started_by["kind"] != "carry-on" {
        return None;
    }
    started_by["folder"].as_str().filter(|f| !f.is_empty()).map(str::to_owned)
}

/// What the door needs of Locust: the roster, the start path, the ledger readers and the person's switches. The live
/// one is `door::Engine`; the tests use their own.
pub trait Locust: Send + Sync {
    /// The roster, each with its saved mode in `runs_in` and the effort it runs at.
    fn teammates(&self) -> Result<Vec<(Teammate, Option<String>)>, String>;
    fn busy(&self, teammate: &str) -> bool;
    fn start(&self, request: StartRequest) -> Result<Begun, String>;
    /// One turn, read from its ledger.
    fn read(&self, mission: &str) -> Option<Turn>;
    /// The newest turn of the conversation a turn belongs to.
    fn newest(&self, mission: &str) -> Option<String>;
    /// The turn before `mission` in its conversation whose record names this message id, looking at the nearest first.
    fn earlier_turn_naming(&self, _mission: &str, _message_id: &str) -> Option<Turn> {
        None
    }
    fn owner(&self, mission: &str) -> Option<String>;
    /// A turn of this process is running there.
    fn live(&self, mission: &str) -> bool;
    /// A card of this turn is waiting in Locust's window.
    fn waiting(&self, mission: &str) -> bool;
    /// The window's own Stop.
    fn cancel(&self, mission: &str) -> bool;
    /// The newest turn of each recent conversation, newest first.
    fn conversations(&self) -> Vec<Turn>;
    /// The two kinds of rows for one list request. The live door overrides
    /// this to take one snapshot of the open project, not two potentially
    /// different choices while the person switches folders.
    fn listed_conversations(&self) -> (Vec<Turn>, Vec<CloudChat>) {
        (self.conversations(), self.cloud_chats())
    }
    /// Saved conversation titles, read only when the person lets the caller list their conversations.
    fn conversation_titles(&self) -> serde_json::Map<String, Value> {
        serde_json::Map::new()
    }
    /// A folder the app names: the full path it resolves to, or why it is refused (app-folder.ts).
    fn check_folder(&self, path: &str) -> Result<PathBuf, String>;
    /// The folder Locust has open.
    fn folder(&self) -> Option<String>;
    /// "Use each teammate's own mode": the app may then name a mode and folder.
    fn own_mode(&self) -> bool;
    /// "Let apps see your conversations".
    fn see_all(&self) -> bool;
    /// The model list (models.rs, Electron's PublicModel shape): what each agent offers on this computer.
    fn models(&self) -> Vec<Value>;
    /// Locust's own carry-on (main/carry-on.ts): the new turn's id and the folder it works in.
    fn carry_on(
        &self,
        mission: &str,
        runtime: &str,
        model: Option<&str>,
        also: &crate::carry_on::CarryOnAlso,
    ) -> Result<(String, Option<String>), String>;
    /// `followUpRoute`: the route a turn ran on, as the host holds it, else as its record says (runtime, model and
    /// account); None when neither knows.
    fn follow_up_route(&self, _mission: &str) -> Option<Route> {
        None
    }
    /// The saved routines, as the routine card reads them; else why they cannot be listed.
    fn routines(&self) -> Result<Vec<Value>, String> {
        Err(NO_ROUTINES.into())
    }
    /// The routine card's own Run, with the values the app gave: the first step's conversation, or the runner's own
    /// refusal, word for word.
    fn run_routine(&self, _routine_id: &str, _values: Option<&Value>) -> Result<String, String> {
        Err("This Locust does not offer routines to other apps. Nothing was started.".into())
    }
    /// The routine steps in flight: routine id, step, of, and the step's conversation.
    fn routine_steps(&self) -> Vec<(String, u64, u64, String)> {
        Vec::new()
    }
    /// The newest step a routine started, kept as each one starts.
    fn routine_last_step(&self, _routine_id: &str) -> Option<String> {
        None
    }
    /// Durable receipt reads can fail separately from a known absence.
    fn routine_last_step_checked(&self, routine_id: &str) -> Result<Option<String>, String> {
        Ok(self.routine_last_step(routine_id))
    }
    /// How a waiting read_reply sleeps between looks.
    fn pause(&self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
    /// What Locust last read of each agent's usage: window readings and agents at their limit (0.882).
    fn usage(&self) -> Result<(std::collections::HashMap<String, String>, std::collections::HashMap<String, String>), String> {
        Ok((std::collections::HashMap::new(), std::collections::HashMap::new()))
    }
    /// Save a teammate's route through the host's own policy check and route store (0.882).
    fn save_model(&self, _teammate_id: &str, _route: &Value) -> Result<(), String> {
        Err("This Locust does not change teammate models from other apps.".into())
    }
    /// Where a folder stands with GitHub: Claude's cloud works on a copy of a GitHub repository (door_cloud).
    fn cloud_where(&self, _folder: &str) -> FolderOnGitHub {
        FolderOnGitHub { repo: None, branch: None, unpushed: None, dirty: false }
    }
    /// Start the task in Claude's cloud as the window's cloud panel does.
    fn cloud_start(&self, _start: &CloudStart) -> ClaudeCloudAnswer {
        ClaudeCloudAnswer::Err { message: "This Locust does not start Claude cloud chats for other apps.".into() }
    }
    /// Every Claude cloud chat Locust knows, newest first, each with whether an app started it.
    fn cloud_chats(&self) -> Vec<CloudChat> {
        Vec::new()
    }
    /// One Claude cloud chat by its id.
    fn cloud_chat(&self, id: &str) -> Option<CloudChat> {
        self.cloud_chats().into_iter().find(|c| c.session.id == id)
    }
    /// A follow-up to the cloud session itself (`ClaudeCloud::send`).
    fn cloud_send(&self, _id: &str, _message: &str) -> CloudSendResult {
        CloudSendResult::Err { message: "This Locust does not follow up Claude cloud chats for other apps.".into() }
    }
    /// What the session says, read the way the window's Check reads it (`ClaudeCloud::check`).
    fn cloud_read(&self, _id: &str) -> CloudRead {
        CloudRead::Failed("This Locust does not read Claude cloud chats for other apps.".into())
    }
    /// A MESSAGE WHILE IT WORKS (mid_turn.rs): given to the running turn where its runtime takes one at its next step.
    fn steer_message(&self, _mission: &str, _text: &str, _message_id: &str) -> crate::mid_turn::Given {
        crate::mid_turn::Given::Refused
    }
    /// Where a message waits for the turn to end when it cannot be given (app_queue.rs); None: this server queues none.
    fn app_queue(&self) -> Option<crate::app_queue::AppQueue> {
        None
    }
    /// A host note in a running turn's record (an app's message waiting behind it).
    fn note_in_run(&self, _mission: &str, _payload: Value) {}
    /// Now, as `toISOString` writes it.
    fn now_iso(&self) -> String {
        crate::acp_capabilities::now_iso()
    }
}

/// `text(value, max)`: a short string with something in it and no NUL.
fn text_arg(value: &Value, max: usize) -> Option<&str> {
    let s = value.as_str()?;
    (!s.trim().is_empty() && s.encode_utf16().count() <= max && !s.contains('\0')).then_some(s)
}

/// joinMessageFragments, for the answer: each message item's text, its appends joined, a replace starting it over. The
/// index of each item's last fragment is kept, so what came after the answer can be read.
fn messages(events: &[Value]) -> Vec<(String, String, bool, usize)> {
    let mut out: Vec<(String, String, bool, usize)> = Vec::new();
    for (index, e) in events.iter().enumerate() {
        if e["type"] != "message.delta" {
            continue;
        }
        let p = &e["payload"];
        let item = p["itemId"].as_str().unwrap_or_default().to_owned();
        let piece = p["text"].as_str().unwrap_or_default();
        let fin = p["final"] == true;
        match out.iter_mut().find(|m| m.0 == item) {
            Some(m) => {
                if p["operation"] == "replace" {
                    m.1 = piece.to_owned();
                } else {
                    m.1.push_str(piece);
                }
                m.2 = m.2 || fin;
                m.3 = index;
            }
            None => out.push((item, piece.to_owned(), fin, index)),
        }
    }
    out
}

pub use crate::protocol_tags::unwrap_protocol_tags;

/// The turn's last FINAL assistant message, as written (the transcript tracker's `latestFinal`): what a routine's
/// next teammate is handed, a checker's verdict is read from, and a decision block is looked for in.
pub fn latest_final(turn: &Turn) -> Option<String> {
    messages(&turn.events).into_iter().rev().find(|m| m.2).map(|m| m.1)
}

/// questionOf (0.878): a finished turn that ends asking the person to choose (`<locust-ask>`, the card under the answer
/// in Locust): its question and options, which answer_question takes. Never from a turn that failed or was stopped.
pub fn question_of(turn: &Turn) -> Option<crate::protocol_tags::DecisionRequest> {
    if turn.phase() != "completed" {
        return None;
    }
    crate::protocol_tags::parse_decision(&latest_final(turn)?)
}

/// answerOf: a finished turn's answer, with warnings Locust gave after it, or Locust's words for why there is none.
pub fn answer_of(turn: &Turn) -> ToolResult {
    match turn.phase() {
        "failed" => {
            let said = turn
                .host_failure_message
                .as_deref()
                .or_else(|| {
                    turn.events
                        .iter()
                        .rev()
                        .find(|e| e["type"] == "run.failed")
                        .and_then(|e| e["payload"]["message"].as_str())
                })
                .unwrap_or("The AI agent ended without an answer.");
            return ToolResult::refused(said);
        }
        "completed" => {}
        _ => {
            if crate::carry_on::cut_off_mid_turn(Some(turn.phase()), &turn.events) {
                return ToolResult::refused(
                    "Locust closed while this turn was working, so it never finished. carry_on picks it up again from the recorded work, on this agent or another.",
                );
            }
            return ToolResult::refused("The run was interrupted or stopped before it finished.");
        }
    }
    let joined = messages(&turn.events);
    let final_message = joined.iter().rev().find(|m| m.2);
    // With no final text there is no cutoff: the whole turn can explain why it ended without an answer.
    let after_answer = final_message.map_or(0, |m| m.3 + 1);
    let mut warned: Vec<&str> = Vec::new();
    for e in &turn.events[after_answer..] {
        let level = &e["payload"]["level"];
        if e["type"] == "adapter.diagnostic"
            && (level == "warning" || level == "error")
            && let Some(m) = e["payload"]["message"].as_str()
            && !warned.contains(&m)
        {
            warned.push(m);
        }
    }
    let answer = final_message.map_or_else(
        || "The AI agent finished without a text answer.".to_owned(),
        |m| unwrap_protocol_tags(&m.1),
    );
    ToolResult::ok(if warned.is_empty() { answer } else { format!("{answer}\n\nLocust: {}", warned.join(" ")) })
}

/// Why a turn that ended (and is not live) can be carried on: its card reason, or that Locust closed under it (0.882).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StoppedReason {
    Carry(crate::carry_on::Reason),
    CutOff,
}

fn stopped_reason(turn: &Turn) -> Option<StoppedReason> {
    match turn.phase() {
        "completed" | "cancelled" => None,
        phase => crate::carry_on::carry_on_reason(&turn.events)
            .map(StoppedReason::Carry)
            .or_else(|| crate::carry_on::cut_off_mid_turn(Some(phase), &turn.events).then_some(StoppedReason::CutOff)),
    }
}

/// A model's efforts: its levels, and the variants it is listed under (Cursor's).
fn efforts(model: &Value) -> Vec<String> {
    let mut out: Vec<String> = model["supportedEfforts"].as_array().into_iter().flatten().filter_map(|e| e.as_str().map(str::to_owned)).collect();
    for key in model["variants"].as_object().into_iter().flat_map(|v| v.keys()) {
        if !out.contains(key) {
            out.push(key.clone());
        }
    }
    out
}

/// A model and effort for one turn, checked (choiceOf): the runtime, the model's id and the effort kept.
struct Choice {
    runtime: String,
    model: String,
    effort: Option<String>,
}

pub(crate) struct VoiceScope {
    folder: PathBuf,
    conversations: Mutex<HashSet<String>>,
    handoffs: Mutex<Vec<crate::voice_transcript::Handoff>>,
    active: std::sync::atomic::AtomicBool,
}

impl VoiceScope {
    pub(crate) fn new(folder: PathBuf, here: Option<&str>) -> Self {
        Self {
            folder, conversations: Mutex::new(here.map(str::to_owned).into_iter().collect()),
            handoffs: Mutex::new(Vec::new()),
            active: std::sync::atomic::AtomicBool::new(true),
        }
    }

    pub(crate) fn close(&self) {
        self.active.store(false, std::sync::atomic::Ordering::Release);
    }

    pub(crate) fn take_handoffs(&self) -> Vec<crate::voice_transcript::Handoff> {
        std::mem::take(&mut *crate::invariants::lock(&self.handoffs))
    }
}

/// Starts own a conversation through the host call, without holding this lock.
/// An end that looks while a claim owns the row must survive that claim.
#[derive(Default)]
struct Starting(HashMap<String, Option<String>>);

impl Starting {
    fn contains(&self, id: &str) -> bool {
        self.0.contains_key(id)
    }

    fn insert(&mut self, id: String) -> bool {
        match self.0.entry(id) {
            std::collections::hash_map::Entry::Vacant(slot) => { slot.insert(None); true }
            std::collections::hash_map::Entry::Occupied(_) => false,
        }
    }

    fn release(&mut self, id: &str) -> Option<String> {
        self.0.remove(id).flatten()
    }

    fn wake_all(&mut self, ended: &str) {
        for wake in self.0.values_mut() {
            *wake = Some(ended.to_owned());
        }
    }

    fn wake(&mut self, id: &str, ended: &str) {
        if let Some(wake) = self.0.get_mut(id) {
            *wake = Some(ended.to_owned());
        }
    }

    /// Check for an end and either keep or release the claim in one operation.
    fn after_drain(&mut self, id: &str) -> Option<String> {
        let missed = self.0.get_mut(id).and_then(Option::take);
        if missed.is_none() {
            self.release(id);
        }
        missed
    }

    #[cfg(test)]
    fn clear(&mut self) {
        self.0.clear();
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The door's tools, over a `Locust`.
pub struct Tools<L: Locust> {
    pub locust: L,
    voice: Option<std::sync::Arc<VoiceScope>>,
    /// Conversations a send_message is starting the next turn of, claimed before the first read.
    starting: Mutex<Starting>,
    /// The routines this server started: their status is readable here; a person's own runs are not.
    routines_started: Mutex<HashSet<String>>,
    /// Turns a message was just queued behind, looked at again when send_message lets its claim go.
    drain_after: Mutex<Vec<String>>,
}

impl<L: Locust> Tools<L> {
    pub fn new(locust: L) -> Self {
        Self {
            locust,
            voice: None,
            starting: Mutex::new(Starting::default()),
            routines_started: Mutex::new(HashSet::new()),
            drain_after: Mutex::new(Vec::new()),
        }
    }

    /// The models an app may pick here: what this computer's agents offer, narrowed by the organization's policy
    /// (index.ts serves models through `policyModels`), each blocked effort variant dropped from its family.
    fn offered_models(&self) -> Vec<Value> {
        crate::org_policy::policy_models(Some(&crate::org_policy::current()), self.locust.models())
    }

    pub(crate) fn with_voice(mut self, voice: std::sync::Arc<VoiceScope>) -> Self {
        self.voice = Some(voice);
        self
    }

    /// A short conversation id (0.882): the first eight or more characters of an id list_conversations gave, with or
    /// without "mission_", matching exactly one conversation.
    fn whole_id(&self, id: &str) -> String {
        let bare = id.strip_prefix("mission_").unwrap_or(id);
        let ok = (8..=35).contains(&bare.len())
            && bare.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-');
        if !ok {
            return id.to_owned();
        }
        let prefix = format!("mission_{bare}");
        let matches: Vec<String> = self
            .locust
            .conversations()
            .into_iter()
            .map(|t| t.mission_id)
            .filter(|m| m.starts_with(&prefix))
            .collect();
        if matches.len() == 1 { matches.into_iter().next().unwrap() } else { id.to_owned() }
    }

    /// One name for one conversation: its claim, its queue and its answers all go by it. A short id stops matching once a
    /// new turn has started, and a message waiting under it would be left behind. A voice call keeps what it was given:
    /// its own list is by that name.
    fn one_name(&self, id: &str) -> String {
        if self.voice.is_some() { id.to_owned() } else { self.whole_id(id) }
    }

    /// A conversation this app may read: one an app started, or any while the person lets apps see theirs. Then its
    /// newest turn. Accepts a short id (eight or more characters, with or without `mission_`) matching one conversation.
    fn lookup(&self, asked: &str) -> Option<Turn> {
        if let Some(voice) = &self.voice
            && (!voice.active.load(std::sync::atomic::Ordering::Acquire)
                || !crate::invariants::lock(&voice.conversations).contains(asked))
        {
            return None;
        }
        let (id, root) = match self.locust.read(asked) {
            Some(t) => (asked.to_owned(), t),
            None => {
                let expanded = self.whole_id(asked);
                if expanded == asked {
                    return None;
                }
                let t = self.locust.read(&expanded)?;
                (expanded, t)
            }
        };
        if self.voice.is_none() && !root.from_app() && !self.locust.see_all() {
            return None;
        }
        let newest = self.locust.newest(&id).unwrap_or_else(|| id.clone());
        if newest == root.mission_id { Some(root) } else { self.locust.read(&newest) }
    }

    /// modeOf: Ask unless the person turned on each teammate's own mode; then a follow-up keeps its conversation's mode,
    /// and a new conversation takes the teammate's saved one.
    fn mode_of(&self, teammate: &Teammate, previous: Option<&Turn>) -> Mode {
        if !self.locust.own_mode() {
            return Mode::Ask;
        }
        if let Some(m) = previous.and_then(|p| p.mode.as_deref()).and_then(Mode::parse) {
            return m;
        }
        Mode::parse(&teammate.runs_in).unwrap_or(Mode::Ask)
    }

    fn turn_folder(&self, turn: &Turn) -> Option<String> {
        turn.cwd.clone().or_else(|| conversation_folder(&turn.started_by))
    }

    /// The models the teammate's agent offers here (modelsFor), not the person's own.
    fn models_for(&self, runtime: &str) -> Vec<Value> {
        self.offered_models().into_iter().filter(|m| m["runtime"] == runtime && m["own"] != true).collect()
    }

    /// choiceOf: a model and effort for this turn alone, on the teammate's own agent, only ones it offers here; the
    /// saved route is not changed.
    fn choice_of(&self, teammate: &Teammate, effort_saved: Option<&str>, args: &Value, previous: Option<&Turn>) -> Result<Option<Choice>, String> {
        if args["model"].is_null() && args["effort"].is_null() {
            return Ok(None);
        }
        if (!args["model"].is_null() && text_arg(&args["model"], 200).is_none()) || (!args["effort"].is_null() && text_arg(&args["effort"], 40).is_none()) {
            return Err("model and effort are short text: use the ids list_models gives.".into());
        }
        // A conversation with no teammate (Electron 0.879) names its agent and no saved model or effort.
        let alone = previous.is_none() && crate::native::is_nobody(teammate);
        if alone && args["model"].is_null() {
            let runtime = teammate.runtime.clone().unwrap_or_default();
            return Err(format!(
                "With no teammate, {runtime} runs on its account’s default model, whose efforts Locust cannot name: give a model too, from list_models."
            ));
        }
        let (runtime, route_model, route_effort) = match previous.and_then(|p| p.runtime.clone()) {
            Some(r) => (r, previous.and_then(|p| p.model.clone()).unwrap_or_else(|| "account-default".into()), None),
            None => match &teammate.runtime {
                Some(r) => (r.clone(), teammate.model.clone().unwrap_or_else(|| "account-default".into()), effort_saved.map(str::to_owned)),
                None => return Err("That teammate has no AI agent set up yet. Choose one for it in Locust first.".into()),
            },
        };
        let offered = self.models_for(&runtime);
        let asked = args["model"].as_str().map(|m| m.trim().to_lowercase()).unwrap_or_else(|| route_model.to_lowercase());
        let model = offered.iter().find(|m| {
            m["id"].as_str().is_some_and(|id| id.to_lowercase() == asked)
                || m["displayName"].as_str().is_some_and(|n| n.to_lowercase() == asked)
                || m["variants"].as_object().is_some_and(|v| v.values().any(|id| id.as_str().is_some_and(|id| id.to_lowercase() == asked)))
        });
        let Some(model) = model else {
            return Err(if args["model"].is_null() {
                "The teammate runs on its account’s default model, whose efforts Locust cannot name: give a model too, from list_models.".into()
            } else {
                if alone {
                    format!("That model is not one {runtime} offers in this Locust. Ask list_models with no teammate for its choices.")
                } else {
                    format!("That model is not one {runtime} offers in this Locust. Ask list_models for this teammate’s choices.")
                }
            });
        };
        let levels = efforts(model);
        let name = model["displayName"].as_str().unwrap_or_default();
        let effort = args["effort"].as_str().map(|e| e.trim().to_lowercase());
        if let Some(e) = &effort
            && !levels.contains(e)
        {
            return Err(if levels.is_empty() {
                format!("{name} takes no effort level here: leave effort out.")
            } else {
                format!("{name} takes these efforts here: {}.", levels.join(", "))
            });
        }
        // The saved effort goes with a model asked for alone, when that model takes it.
        let kept = effort.or_else(|| route_effort.filter(|e| levels.contains(e)));
        Ok(Some(Choice { runtime, model: model["id"].as_str().unwrap_or_default().to_owned(), effort: kept }))
    }

    /// list_models: a teammate's agent's models with their efforts, or, with no teammate, every agent and its models.
    pub fn list_models(&self, teammate: Option<&str>) -> ToolResult {
        self.list_models_for_surface(teammate, false)
    }

    /// The window needs each model's levels even without a teammate. Keep the
    /// MCP discovery reply unchanged (locust-mcp-tools.ts:478–484). The models
    /// a person added are theirs to pick (RoutePicker.tsx:236), so they are here.
    pub(crate) fn list_picker_models(&self, teammate: Option<&str>) -> ToolResult {
        self.list_models_for_surface(teammate, true)
    }

    fn list_models_for_surface(&self, teammate: Option<&str>, picker: bool) -> ToolResult {
        let all = self.offered_models();
        let Some(who) = teammate else {
            let current: Vec<&Value> = all.iter().filter(|m| (picker || m["own"] != true) && m["older"] != true).collect();
            let mut runtimes: Vec<&str> = Vec::new();
            for m in &current {
                if let Some(r) = m["runtime"].as_str()
                    && !runtimes.contains(&r)
                {
                    runtimes.push(r);
                }
            }
            let rows: Vec<Value> = runtimes
                .iter()
                .map(|r| {
                    let models: Vec<Value> =
                        current.iter().filter(|m| m["runtime"] == *r).map(|m| {
                            let mut row = json!({"id": m["id"], "name": m["displayName"]});
                            if picker {
                                row["efforts"] = json!(efforts(m));
                            }
                            row
                        }).collect();
                    json!({"runtime": r, "models": models})
                })
                .collect();
            return ToolResult::ok(Value::Array(rows).to_string());
        };
        let list = match self.locust.teammates() {
            Ok(l) => l,
            Err(why) => return ToolResult::refused(why),
        };
        let lower = who.to_lowercase();
        let matches: Vec<_> = list.into_iter().filter(|(t, _)| t.id == who || t.name.to_lowercase() == lower).collect();
        if matches.len() != 1 {
            return ToolResult::refused("That teammate could not be identified. Use its id from list_teammates.");
        }
        let (mate, effort) = matches.into_iter().next().expect("one match");
        let Some(runtime) = mate.runtime.clone() else {
            return ToolResult::refused("That teammate has no AI agent set up yet. Choose one for it in Locust first.");
        };
        // An app is told what the agent itself offers; the person's own picker has the models they added too.
        let models: Vec<Value> = all
            .iter()
            .filter(|m| m["runtime"] == runtime.as_str() && (picker || m["own"] != true) && m["older"] != true)
            .map(|m| {
                let mut row = json!({"id": m["id"], "name": m["displayName"], "efforts": efforts(m)});
                if let Some(d) = m.get("defaultEffort") {
                    row["default_effort"] = d.clone();
                }
                row
            })
            .collect();
        ToolResult::ok(
            json!({"teammate": mate.name, "runtime": runtime, "model": mate.model.unwrap_or_else(|| "account-default".into()), "effort": effort, "models": models})
                .to_string(),
        )
    }

    fn started(&self, teammate: Teammate, prompt: &str, conversation: Option<&str>, args: &Value, previous: Option<&Turn>) -> ToolResult {
        let saved_effort = self.locust.teammates().ok().and_then(|l| l.into_iter().find(|(t, _)| t.id == teammate.id).and_then(|(_, e)| e));
        let choice = match self.choice_of(&teammate, saved_effort.as_deref(), args, previous) {
            Ok(c) => c,
            Err(why) => return ToolResult::refused(format!("{why} Nothing was started.")),
        };
        let named = !args["mode"].is_null() || !args["folder"].is_null();
        if named && !self.locust.own_mode() {
            return ToolResult::refused(
                "Choosing the mode or folder is off: the person can turn on \"Use each teammate's own mode\" in Locust's Settings. Leave mode and folder out to run in Ask. Nothing was started.",
            );
        }
        if !args["mode"].is_null() && !args["mode"].as_str().is_some_and(|m| MODES.contains(&m)) {
            return ToolResult::refused(format!("mode is one of: {}. Nothing was started.", MODES.join(", ")));
        }
        let mut folder = None;
        if !args["folder"].is_null() {
            let Some(asked) = text_arg(&args["folder"], 1000) else {
                return ToolResult::refused("folder is a full path to a folder on this computer. Nothing was started.");
            };
            match self.locust.check_folder(asked) {
                Ok(path) => folder = Some(path),
                Err(why) => return ToolResult::refused(format!("{why} Nothing was started.")),
            }
        } else if let Some(voice) = &self.voice {
            folder = previous.and_then(|turn| self.turn_folder(turn)).map(PathBuf::from)
                .or_else(|| Some(voice.folder.clone()));
        } else if let Some(was) = previous.and_then(|p| conversation_folder(&p.started_by)) {
            // A follow-up stays in the folder its conversation was started in, checked again: it may be gone.
            match self.locust.check_folder(&was) {
                Ok(path) => folder = Some(path),
                Err(why) => {
                    return ToolResult::refused(format!(
                        "This conversation worked in {was}: {why} Name another folder. Nothing was started."
                    ));
                }
            }
        }
        // An app may always step a turn down to Ask.
        let mode = if args["read_only"] == true {
            Mode::Ask
        } else if let Some(m) = args["mode"].as_str().and_then(Mode::parse) {
            m
        } else {
            self.mode_of(&teammate, previous)
        };
        // With no teammate the turn always names its agent; left alone, the account's default model.
        let alone = (previous.is_none() && crate::native::is_nobody(&teammate)).then(|| teammate.runtime.clone()).flatten();
        // A follow-up keeps the conversation's own route -- its agent, model, account and effort -- not the teammate's
        // saved one; a model or effort the app names for this turn goes over it.
        let kept = previous.and_then(|p| {
            let runtime = p.runtime.clone()?;
            Some(self.locust.follow_up_route(&p.mission_id).unwrap_or(Route { runtime, model: p.model.clone(), ..Default::default() }))
        });
        let voice_teammate = self.voice.as_ref().map(|_| (teammate.id.clone(), teammate.name.clone()));
        let request = StartRequest {
            teammate,
            prompt: prompt.to_owned(),
            follow_up_of: previous.map(|p| p.mission_id.clone()),
            mode,
            folder: folder.clone(),
            runtime: choice.as_ref().map(|c| c.runtime.clone()).or_else(|| kept.as_ref().map(|k| k.runtime.clone())).or(alone),
            model: choice.as_ref().map(|c| c.model.clone()).or_else(|| kept.as_ref().and_then(|k| k.model.clone())),
            effort: choice.as_ref().and_then(|c| c.effort.clone()).or_else(|| kept.as_ref().and_then(|k| k.effort.clone())),
            account: kept.as_ref().map(|k| k.account.clone()),
            message_id: text_arg(&args["message_id"], 200).map(|m| m.trim().to_owned()),
        };
        let begun = match self.locust.start(request) {
            Ok(b) => b,
            Err(why) => return ToolResult::refused(why),
        };
        if let (Some(voice), Some((id, name))) = (&self.voice, voice_teammate) {
            crate::invariants::lock(&voice.conversations).insert(conversation.unwrap_or(&begun.mission_id).to_owned());
            crate::invariants::lock(&voice.handoffs).push(crate::voice_transcript::Handoff {
                mission_id: begun.mission_id.clone(), teammate_id: id, name, task: prompt.to_owned(),
                at: chrono::Utc::now().timestamp_millis().max(1) as u64,
            });
        }
        let shown = self
            .locust
            .read(&begun.mission_id)
            .and_then(|t| self.turn_folder(&t))
            .or_else(|| folder.map(|f| f.to_string_lossy().into_owned()))
            .or_else(|| self.locust.folder());
        // What ran, not what was asked: the host decides the mode a turn really runs in.
        let mut reply = json!({"conversation_id": conversation.unwrap_or(&begun.mission_id)});
        if let Some(r) = &begun.runtime {
            reply["runtime"] = json!(r);
        }
        reply["mode"] = json!(begun.mode);
        if begun.mode != mode.as_str() {
            reply["mode_asked"] = json!(mode.as_str());
        }
        if let Some(m) = begun.model.as_ref().or(choice.as_ref().map(|c| &c.model)) {
            reply["model"] = json!(m);
        }
        if let Some(e) = choice.as_ref().and_then(|c| c.effort.as_ref()) {
            reply["effort"] = json!(e);
        }
        if let Some(f) = shown {
            reply["folder"] = json!(f);
        }
        ToolResult::ok(reply.to_string())
    }

    fn with_status(&self, mut result: ToolResult, turn: &Turn) -> ToolResult {
        let live = self.locust.live(&turn.mission_id);
        let status = if live {
            if self.locust.waiting(&turn.mission_id) { "waiting_for_person" } else { "working" }
        } else {
            match turn.phase() {
                "completed" => "done",
                "failed" => "failed",
                _ => "stopped",
            }
        };
        // The words in both parts (0.882): a client that reads structuredContent shows it in place of the text, so the
        // same words ride in `message`.
        result.structured = Some(json!({
            "message": result.text,
            "status": status,
            "runtime": turn.runtime,
            "model": turn.model,
            "folder": self.turn_folder(turn).or_else(|| self.locust.folder()),
            "can_carry_on": !live && stopped_reason(turn).is_some()
        }));
        if let Some(asked) = if live { None } else { question_of(turn) }
            && let Some(s) = result.structured.as_mut()
        {
            let options: Vec<Value> = asked
                .options
                .iter()
                .enumerate()
                .map(|(i, o)| {
                    let mut row = json!({"number": i + 1, "label": o.label});
                    if let Some(note) = &o.note {
                        row["note"] = json!(note);
                    }
                    row
                })
                .collect();
            s["question"] = json!({"text": asked.question, "options": options});
        }
        result
    }

    fn find_teammate(&self, given: &str) -> Result<Teammate, ToolResult> {
        let list = self.locust.teammates().map_err(ToolResult::refused)?;
        let lower = given.to_lowercase();
        let matches: Vec<_> = list.into_iter().filter(|(t, _)| t.id == given || t.name.to_lowercase() == lower).collect();
        if matches.len() != 1 {
            return Err(ToolResult::refused(
                "That teammate could not be identified. Use its id from list_teammates. Nothing was started.",
            ));
        }
        Ok(matches.into_iter().next().map(|(t, _)| t).expect("one match"))
    }

    /// A caller owns the lifetime of its read; this entry has the same
    /// tool path as the ordinary door.
    pub fn call_cancellable(&self, name: &str, arguments: &Value, keep_waiting: &dyn Fn() -> bool) -> ToolResult {
        self.call_inner(name, arguments, keep_waiting)
    }

    /// One tool call. Never panics on what an app sends; an unknown tool is said plainly.
    pub fn call(&self, name: &str, arguments: &Value) -> ToolResult {
        self.call_inner(name, arguments, &|| true)
    }

    fn call_inner(&self, name: &str, arguments: &Value, keep_waiting: &dyn Fn() -> bool) -> ToolResult {
        let empty = json!({});
        let args = if arguments.is_object() { arguments } else { &empty };
        if let Some(voice) = &self.voice {
            if !voice.active.load(std::sync::atomic::Ordering::Acquire) {
                return ToolResult::refused("The call has ended.");
            }
            if !crate::voice_call_rules::TOOLS.contains(&name) {
                return ToolResult::refused("A voice call cannot do that.");
            }
            if crate::voice_call_folder::TOOLS.contains(&name) {
                return crate::voice_call_folder::call(Some(&voice.folder), name, args);
            }
            if name == "start_conversation" && args.get("teammate").is_none() {
                return ToolResult::refused("This server starts a conversation only with a teammate. Name one from list_teammates. Nothing was started.");
            }
            if matches!(name, "send_message" | "start_conversation") {
                // The call's copy is made with no models and no appChooses (index.ts:10512-10531 at 3f8b2e0b2), so
                // choiceOf refuses a model or effort first (locust-mcp-tools.ts:187, :210), then a mode or folder (:220-222).
                if ["model", "effort"].iter().any(|key| args.get(key).is_some()) {
                    return ToolResult::refused("This server does not take a model or effort. Leave them out to use the teammate’s own. Nothing was started.");
                }
                if ["mode", "folder"].iter().any(|key| args.get(key).is_some()) {
                    return ToolResult::refused("This server does not take a mode or folder. Leave them out. Nothing was started.");
                }
                if ["runtime", "read_only", "cloud"].iter().any(|key| args.get(key).is_some()) {
                    return ToolResult::refused("The call uses the teammate’s own agent, model, mode and folder. Nothing was started.");
                }
            }
            if name == "start_conversation" && args["teammate"].as_str().is_none() {
                return ToolResult::refused("Name a teammate returned by list_teammates. Nothing was started.");
            }
        }
        match name {
            "list_teammates" => {
                let list = match self.locust.teammates() {
                    Ok(l) => l,
                    Err(why) => return ToolResult::refused(why),
                };
                let own = self.locust.own_mode();
                let open = self.locust.folder();
                let rows: Vec<Value> = list
                    .iter()
                    .map(|(t, effort)| {
                        let mut row = json!({"id": t.id, "name": t.name, "role": t.role});
                        if let Some(f) = t.folder.clone().or_else(|| open.clone()) {
                            row["folder"] = json!(f);
                        }
                        row["runtime"] = json!(t.runtime);
                        row["model"] = json!(t.model);
                        row["effort"] = json!(effort);
                        row["busy"] = json!(self.locust.busy(&t.id));
                        // What a turn started from here would use, so the other app is never surprised by an edit.
                        row["runs_in"] = json!(if own && !t.runs_in.is_empty() { t.runs_in.as_str() } else { "ask" });
                        row
                    })
                    .collect();
                ToolResult::ok(format!("Answered by Locust Native {} (preview)\n{}", crate::build_info::version(), Value::Array(rows)))
            }
            "list_background_runs" => ToolResult::ok("[]"),
            "start_conversation" => {
                match &args["cloud"] {
                    Value::Null | Value::Bool(false) => {}
                    Value::Bool(true) => return self.start_cloud(args),
                    _ => return ToolResult::refused("cloud is true or false. Nothing was started."),
                }
                // A conversation with no teammate (Electron 0.879): the app names an agent as list_models with no
                // teammate lists them. Same Ask, same switch for mode and folder; nothing saved on any teammate.
                if args["teammate"].is_null() {
                    let Some(message) = text_arg(&args["message"], 8000) else {
                        return ToolResult::refused("Give a message of up to 8,000 characters. Nothing was started.");
                    };
                    let all: Vec<Value> = self.offered_models().into_iter().filter(|m| m["own"] != true).collect();
                    let named = text_arg(&args["runtime"], 40).filter(|r| all.iter().any(|m| m["runtime"] == *r));
                    let Some(runtime) = named else {
                        let mut runtimes: Vec<&str> = Vec::new();
                        for r in all.iter().filter_map(|m| m["runtime"].as_str()) {
                            if !runtimes.contains(&r) {
                                runtimes.push(r);
                            }
                        }
                        let listed = if runtimes.is_empty() { "none".to_owned() } else { runtimes.join(", ") };
                        return ToolResult::refused(format!(
                            "Name a teammate, or an AI agent this Locust can run, as list_models with no teammate lists them: {listed}. Nothing was started."
                        ));
                    };
                    return self.started(crate::native::nobody(Some(runtime.to_owned()), None), message, None, args, None);
                }
                let (Some(who), Some(message)) = (text_arg(&args["teammate"], 200), text_arg(&args["message"], 8000)) else {
                    return ToolResult::refused(
                        "Choose a teammate and give it a message of up to 8,000 characters. Nothing was started.",
                    );
                };
                match self.find_teammate(who) {
                    Ok(t) => self.started(t, message, None, args, None),
                    Err(refused) => refused,
                }
            }
            "list_models" => {
                if args["teammate"].is_null() {
                    return self.list_models(None);
                }
                match text_arg(&args["teammate"], 200) {
                    Some(who) => self.list_models(Some(who)),
                    None => ToolResult::refused("Name a teammate by its id or name from list_teammates."),
                }
            }
            "carry_on" => self.carry_on(args),
            "read_usage" => match self.locust.usage() {
                Ok((windows, at_limit)) => ToolResult::ok(json!({"usage": windows, "at_limit": at_limit}).to_string()),
                Err(_) => ToolResult::refused("Locust could not read its usage records just now. Try again shortly."),
            },
            "set_teammate_model" => self.set_teammate_model(args),
            "list_routines" => self.list_routines(),
            "run_routine" => self.run_routine(args),
            "routine_status" => self.routine_status(args),
            "list_conversations" => {
                if !self.locust.see_all() {
                    return ToolResult::ok(
                        "Off: this app sees only the conversations it started. The person can turn on \"Let apps see your conversations\" in Locust's Settings.",
                    );
                }
                let names: Vec<(Teammate, Option<String>)> = self.locust.teammates().unwrap_or_default();
                let titles = self.locust.conversation_titles();
                let (turns, cloud) = self.locust.listed_conversations();
                let rows: Vec<Value> = turns
                    .iter()
                    .map(|turn| {
                        let owner = self.locust.owner(&turn.mission_id);
                        let teammate = owner.and_then(|o| names.iter().find(|(t, _)| t.id == o).map(|(t, _)| t.name.clone()));
                        let live = self.locust.live(&turn.mission_id);
                        let stopped = if live { None } else { stopped_reason(turn) };
                        let state = if live {
                            if self.locust.waiting(&turn.mission_id) { "waiting for the person in Locust" } else { "working" }
                        } else {
                            match stopped {
                                Some(StoppedReason::Carry(crate::carry_on::Reason::Plan)) => "stopped: its plan ran out",
                                Some(StoppedReason::Carry(crate::carry_on::Reason::Provider)) => "stopped: its provider failed",
                                Some(StoppedReason::Carry(crate::carry_on::Reason::Process)) => "stopped: its process failed",
                                Some(StoppedReason::CutOff) => "stopped: Locust closed while it was working",
                                None => turn.phase(),
                            }
                        };
                        let mut row = json!({
                            "conversation_id": turn.mission_id,
                            "teammate": teammate,
                            // Electron main locust-mcp-tools.ts:579–581: prefer the title saved by the person.
                            "title": titles.get(&turn.mission_id).and_then(Value::as_str).map(str::to_owned)
                                .unwrap_or_else(|| turn.prompt.chars().take(80).collect::<String>()),
                            "started_by": if turn.from_app() { "an app" } else { "the person" },
                            "runtime": turn.runtime, "model": turn.model, "state": state,
                            "folder": self.turn_folder(turn),
                            "updated": turn.updated
                        });
                        if stopped.is_some() {
                            row["can_carry_on"] = json!(true);
                        }
                        row
                    })
                    .collect();
                let mut rows = rows;
                rows.extend(Self::cloud_rows(&names, cloud));
                // Newest first across both kinds: a cloud chat's time is when it was sent.
                rows.sort_by(|a, b| b["updated"].as_str().unwrap_or_default().cmp(a["updated"].as_str().unwrap_or_default()));
                ToolResult::ok(Value::Array(rows).to_string())
            }
            "stop_turn" => {
                let Some(id) = text_arg(&args["conversation_id"], 200) else {
                    return ToolResult::refused("Give a conversation id returned by start_conversation.");
                };
                if is_cloud(id) {
                    return self.stop_cloud(id);
                }
                let Some(turn) = self.lookup(id) else {
                    return ToolResult::refused(
                        "That conversation could not be read from the local ledger. Use an id returned by this server.",
                    );
                };
                // Only a turn an app started: the person may have gone on in Locust's window.
                if !turn.from_app() && !self.locust.see_all() {
                    return ToolResult::refused(
                        "The newest turn there was started by the person in Locust. Only they can stop it. Nothing was stopped.",
                    );
                }
                if !self.locust.live(&turn.mission_id) {
                    return ToolResult::ok("Nothing is running in that conversation now. Nothing was stopped.");
                }
                if self.locust.cancel(&turn.mission_id) {
                    ToolResult::ok("Stopping it. What it already changed stays; the person can undo that turn in Locust.")
                } else {
                    ToolResult::refused("Locust could not stop it from here. The person can stop it in Locust.")
                }
            }
            "send_message" | "read_reply" => self.send_or_read(name, args, keep_waiting),
            "answer_question" => self.answer_question(args),
            _ => ToolResult::refused("That tool is not offered by Locust."),
        }
    }

    /// Claude's cloud chats as list_conversations rows: the chat's own page, and what is known of it from here.
    fn cloud_rows(names: &[(Teammate, Option<String>)], chats: Vec<CloudChat>) -> Vec<Value> {
        chats
            .into_iter()
            .map(|chat| {
                let s = &chat.session;
                let teammate = s.teammate_id.as_deref().and_then(|id| names.iter().find(|(t, _)| t.id == id).map(|(t, _)| t.name.clone()));
                let state = if s.session_id.is_some() {
                    "in Claude's cloud"
                } else {
                    "sent to Claude's cloud; Locust has no session id for it, so follow it on claude.ai"
                };
                json!({
                    "conversation_id": s.id,
                    "teammate": teammate,
                    "title": s.title.clone().unwrap_or_else(|| s.prompt.chars().take(80).collect::<String>()),
                    "started_by": if chat.from_app { "an app" } else { "the person" },
                    "runtime": "claude", "model": null, "state": state,
                    "folder": s.folder,
                    "updated": s.started_at,
                    "cloud": true,
                    "url": crate::door_cloud::link_of(s)
                })
            })
            .collect()
    }

    /// A cloud chat this app may use: one an app started, or any while the person lets apps see their conversations.
    /// A voice call never reaches one.
    fn cloud_chat_of(&self, id: &str) -> Result<CloudChat, ToolResult> {
        let unreadable = || ToolResult::refused("That conversation could not be found. Use an id returned by this server.");
        if self.voice.is_some() {
            return Err(unreadable());
        }
        match self.locust.cloud_chat(id) {
            Some(chat) if chat.from_app || self.locust.see_all() => Ok(chat),
            _ => Err(unreadable()),
        }
    }

    /// The structured answer a cloud read gives: the same keys a turn's read does, and the chat's own page.
    fn cloud_status(&self, mut result: ToolResult, status: &str, chat: &CloudChat, model: Option<&str>) -> ToolResult {
        result.structured = Some(json!({
            "message": result.text, "status": status, "runtime": "claude", "model": model,
            "folder": chat.session.folder, "url": crate::door_cloud::link_of(&chat.session),
            "cloud": true, "can_carry_on": false
        }));
        result
    }

    /// stop_turn on a cloud chat: Claude Code gives Locust no way to stop a session, so it says so and where to.
    fn stop_cloud(&self, id: &str) -> ToolResult {
        let chat = match self.cloud_chat_of(id) {
            Ok(c) => c,
            Err(refused) => return refused,
        };
        ToolResult::refused(format!(
            "A Claude cloud chat cannot be stopped from here: Claude Code gives Locust no way to stop a session. Stop it on claude.ai: {} Nothing was stopped.",
            crate::door_cloud::link_of(&chat.session)
        ))
    }

    /// send_message and read_reply on a cloud chat: the follow-up goes to the session itself; a read looks at the
    /// session once (a fresh teleport into its own worktree, up to two minutes) and says "still working" until it has
    /// a reply, wait_seconds notwithstanding.
    fn cloud_send_or_read(&self, id: &str, sending: bool, args: &Value) -> ToolResult {
        let chat = match self.cloud_chat_of(id) {
            Ok(c) => c,
            Err(refused) => return refused,
        };
        let page = crate::door_cloud::link_of(&chat.session);
        if sending {
            let Some(message) = text_arg(&args["message"], 8000) else {
                return ToolResult::refused("Give a message of up to 8,000 characters. Nothing was sent.");
            };
            if message.chars().count() > crate::door_cloud::MESSAGE_LIMIT {
                return ToolResult::refused(format!(
                    "Claude's cloud takes a follow-up of up to {} characters, and Locust will not send it cut short. Nothing was sent.",
                    crate::door_cloud::MESSAGE_LIMIT
                ));
            }
            if ["mode", "folder", "model", "effort", "read_only"].iter().any(|key| !args[*key].is_null()) {
                return ToolResult::refused(
                    "A follow-up to a Claude cloud chat goes to the session as it is: leave mode, folder, model, effort and read_only out. Nothing was sent.",
                );
            }
            return match self.locust.cloud_send(id, message) {
                CloudSendResult::Ok => {
                    let said = json!({"conversation_id": id, "cloud": true, "sent": true, "url": page});
                    self.cloud_status(ToolResult::ok(said.to_string()), "working", &chat, None)
                }
                CloudSendResult::Err { message } => ToolResult::refused(format!("{message} Its page: {page}")),
            };
        }
        match self.locust.cloud_read(id) {
            CloudRead::Failed(message) => self.cloud_status(ToolResult::refused(format!("{message} Its page: {page}")), "failed", &chat, None),
            CloudRead::Working { note } => {
                let words = match note {
                    Some(note) => format!("Still working: waiting for Claude's cloud to answer. {note}"),
                    None => "Still working: waiting for Claude's cloud to answer.".into(),
                };
                self.cloud_status(ToolResult::ok(words), "working", &chat, None)
            }
            CloudRead::Done { answer, model, changed, change_too_big, note } => {
                let mut words = unwrap_protocol_tags(&answer);
                if !changed.is_empty() {
                    let files: Vec<String> = changed.iter().map(|(path, added, removed)| format!("{path} (+{added} -{removed})")).collect();
                    words.push_str(&format!(
                        "\n\nIts change, read here and not in your folder (the person brings it in with Apply in Locust's cloud panel): {}.",
                        files.join(", ")
                    ));
                } else if change_too_big {
                    words.push_str("\n\nIts change is too big to read here; see it on claude.ai.");
                }
                if let Some(note) = note {
                    words.push_str(&format!("\n\nLocust: {note}"));
                }
                words.push_str(&format!("\n\nIts page: {page}"));
                self.cloud_status(ToolResult::ok(words), "done", &chat, model.as_deref())
            }
        }
    }

    /// start_conversation with cloud true: the task goes to Claude's cloud as the window's cloud panel sends it, from
    /// the folder a turn would work in. Claude Code starts from the newest pushed commit of the folder's branch.
    fn start_cloud(&self, args: &Value) -> ToolResult {
        let nothing = |why: String| ToolResult::refused(format!("{why} Nothing was started."));
        if args["teammate"].is_null() {
            return nothing("A Claude cloud chat belongs to a Claude teammate: name one from list_teammates.".into());
        }
        let (Some(who), Some(message)) = (text_arg(&args["teammate"], 200), text_arg(&args["message"], 8000)) else {
            return ToolResult::refused("Choose a teammate and give it a message of up to 8,000 characters. Nothing was started.");
        };
        if message.chars().count() > crate::door_cloud::MESSAGE_LIMIT {
            return nothing(format!(
                "Claude's cloud takes a task of up to {} characters, and Locust will not send it cut short.",
                crate::door_cloud::MESSAGE_LIMIT
            ));
        }
        let teammate = match self.find_teammate(who) {
            Ok(t) => t,
            Err(refused) => return refused,
        };
        if teammate.runtime.as_deref() != Some("claude") {
            return nothing(format!(
                "Claude's cloud is Claude Code's: {} runs on {}, so it cannot start a cloud chat. Name a Claude teammate.",
                teammate.name,
                teammate.runtime.as_deref().unwrap_or("no AI agent yet")
            ));
        }
        if !args["mode"].is_null() || !args["read_only"].is_null() {
            return nothing("A Claude cloud chat runs on Anthropic's machines and has no Locust mode: leave mode and read_only out.".into());
        }
        let saved_effort = self.locust.teammates().ok().and_then(|l| l.into_iter().find(|(t, _)| t.id == teammate.id).and_then(|(_, e)| e));
        let choice = match self.choice_of(&teammate, saved_effort.as_deref(), args, None) {
            Ok(c) => c,
            Err(why) => return nothing(why),
        };
        let folder = if !args["folder"].is_null() {
            if !self.locust.own_mode() {
                return ToolResult::refused(
                    "Choosing the mode or folder is off: the person can turn on \"Use each teammate's own mode\" in Locust's Settings. Leave mode and folder out to use the teammate's own folder. Nothing was started.",
                );
            }
            let Some(asked) = text_arg(&args["folder"], 1000) else {
                return nothing("folder is a full path to a folder on this computer.".into());
            };
            match self.locust.check_folder(asked) {
                Ok(path) => path.to_string_lossy().into_owned(),
                Err(why) => return nothing(why),
            }
        } else {
            match teammate.folder.clone().or_else(|| self.locust.folder()) {
                Some(f) => f,
                None => return nothing("No folder is open in Locust and the teammate has none: name a folder.".into()),
            }
        };
        let place = self.locust.cloud_where(&folder);
        let Some(repo) = place.repo.clone() else {
            return nothing(format!(
                "{folder} is not a git checkout with a GitHub remote. Claude's cloud works on a copy of a GitHub repository, so a task sent from there would start with no project."
            ));
        };
        let model = choice.as_ref().map(|c| c.model.clone()).or_else(|| teammate.model.clone());
        let effort = choice.as_ref().and_then(|c| c.effort.clone());
        let started = self.locust.cloud_start(&CloudStart {
            folder: folder.clone(),
            prompt: message.to_owned(),
            teammate_id: teammate.id.clone(),
            model: model.clone(),
            effort: effort.clone(),
        });
        let session = match started {
            ClaudeCloudAnswer::Ok { session } => session,
            ClaudeCloudAnswer::Err { message } => {
                return ToolResult::refused(if message.contains("Nothing was") { message } else { format!("{message} Nothing was started.") });
            }
        };
        let mut reply = json!({
            "conversation_id": session.id, "runtime": "claude", "cloud": true,
            "folder": folder, "repo": repo, "url": crate::door_cloud::link_of(&session),
            "session_known": session.session_id.is_some()
        });
        if let Some(branch) = &place.branch {
            reply["branch"] = json!(branch);
        }
        if let Some(m) = model.filter(|m| m != "account-default") {
            reply["model"] = json!(m);
        }
        if let Some(e) = effort {
            reply["effort"] = json!(e);
        }
        // What Claude's cloud will not see: it starts from the newest pushed commit of the branch.
        let mut warnings: Vec<String> = Vec::new();
        match place.unpushed {
            Some(n) if n > 0 => warnings.push(format!(
                "{n} commit{} on this branch {} not pushed, and Claude's cloud starts from the newest pushed commit, so it will not see {}.",
                if n == 1 { "" } else { "s" },
                if n == 1 { "is" } else { "are" },
                if n == 1 { "it" } else { "them" }
            )),
            None => warnings.push("Locust could not tell whether this branch is pushed; Claude's cloud starts from its newest pushed commit.".into()),
            _ => {}
        }
        if place.dirty {
            warnings.push("The folder has uncommitted changes; Claude's cloud will not see them.".into());
        }
        if !warnings.is_empty() {
            reply["warnings"] = json!(warnings);
        }
        if let Some(note) = &session.note {
            reply["note"] = json!(note);
        }
        ToolResult::ok(reply.to_string())
    }

    /// carry_on: a conversation whose turn stopped on its plan, provider or process, on to another agent.
    /// stepModes: the mode each step runs in, as the runner decides it: the routine's saved mode for its own teammate's
    /// steps, and a step handed to another teammate runs on THAT teammate's route (routine-runner.ts, 0.435).
    fn step_modes(routine: &Value, team: &[(Teammate, Option<String>)]) -> Vec<String> {
        let own = routine["teammateId"].as_str().unwrap_or_default();
        let saved = routine["route"]["mode"].as_str().unwrap_or("ask");
        (0..routine["steps"].as_array().map_or(0, Vec::len))
            .map(|index| {
                let owner = routine["handOffs"][index]["teammateId"].as_str().unwrap_or(own);
                if owner == own {
                    return saved.to_owned();
                }
                team.iter().find(|(t, _)| t.id == owner).map(|(t, _)| t.runs_in.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| "ask".into())
            })
            .collect()
    }

    /// findRoutine: one routine by its id, or its name in any case; else why not.
    fn find_routine(&self, given: &Value) -> Result<Value, String> {
        let all = self.locust.routines()?;
        let Some(given) = text_arg(given, 200) else { return Err("Name a routine by its id or name from list_routines.".into()) };
        let matches: Vec<&Value> = all
            .iter()
            .filter(|r| r["routineId"] == given || r["name"].as_str().is_some_and(|n| n.to_lowercase() == given.to_lowercase()))
            .collect();
        match matches.as_slice() {
            [one] => Ok((*one).clone()),
            _ => Err("That routine could not be identified. Use its id from list_routines.".into()),
        }
    }

    fn list_routines(&self) -> ToolResult {
        let all = match self.locust.routines() {
            Ok(all) => all,
            Err(why) => return ToolResult::refused(why),
        };
        let team = self.locust.teammates().unwrap_or_default();
        let own = self.locust.own_mode();
        let name_of = |id: &str| team.iter().find(|(t, _)| t.id == id).map(|(t, _)| t.name.clone()).unwrap_or_else(|| "a teammate no longer here".into());
        let rows: Vec<Value> = all
            .iter()
            .map(|routine| {
                let modes = Self::step_modes(routine, &team);
                let writes = modes.iter().any(|m| !READ_ONLY.contains(&m.as_str()));
                let inputs = routine["inputs"].as_array().cloned().unwrap_or_default();
                let folder = inputs.iter().any(|i| i["kind"] == "folder");
                let paused = routine["paused"] == true;
                let own_teammate = routine["teammateId"].as_str().unwrap_or_default();
                let steps: Vec<Value> = modes
                    .iter()
                    .enumerate()
                    .map(|(index, mode)| {
                        let hand = &routine["handOffs"][index];
                        let mut step = json!({"teammate": name_of(hand["teammateId"].as_str().unwrap_or(own_teammate)), "mode": mode});
                        if hand["check"] == true {
                            step["checks_the_work"] = json!(true);
                        }
                        if hand["askFirst"] == true {
                            step["waits_for_your_ok"] = json!(true);
                        }
                        step
                    })
                    .collect();
                let inputs: Vec<Value> = inputs
                    .iter()
                    .map(|i| {
                        let mut row = json!({"key": i["key"], "label": i["label"], "kind": i["kind"], "required": i["required"]});
                        for extra in ["default", "choices"] {
                            if !i[extra].is_null() {
                                row[extra] = i[extra].clone();
                            }
                        }
                        row
                    })
                    .collect();
                let mut row = json!({"id": routine["routineId"], "name": routine["name"], "steps": steps, "inputs": inputs, "changes_files": writes});
                if paused {
                    row["paused"] = json!(true);
                }
                // Whether run_routine would start it now, and why not.
                row["runs_from_here"] = json!(!paused && !folder && (!writes || own));
                let why = if paused {
                    Some("It is paused in Locust.")
                } else if folder {
                    Some("It asks for a folder, which is chosen in Locust's own picker.")
                } else if writes && !own {
                    Some("It changes files, and \"Use each teammate's own mode\" is off in Locust.")
                } else {
                    None
                };
                if let Some(why) = why {
                    row["why_not"] = json!(why);
                }
                row
            })
            .collect();
        ToolResult::ok(Value::Array(rows).to_string())
    }

    fn run_routine(&self, args: &Value) -> ToolResult {
        let routine = match self.find_routine(&args["routine"]) {
            Ok(r) => r,
            Err(why) => return ToolResult::refused(format!("{why} Nothing was started.")),
        };
        let name = routine["name"].as_str().unwrap_or_default();
        // Paused (0.705) is the person's word that it should not go on its own; another app's request is not theirs.
        if routine["paused"] == true {
            return ToolResult::refused(format!("\"{name}\" is paused in Locust. Resume it there, or run it from Locust. Nothing was started."));
        }
        if routine["inputs"].as_array().into_iter().flatten().any(|i| i["kind"] == "folder") {
            return ToolResult::refused(format!("\"{name}\" asks for a folder, which is chosen in Locust's own picker. Run it from Locust. Nothing was started."));
        }
        let team = self.locust.teammates().unwrap_or_default();
        let modes = Self::step_modes(&routine, &team);
        if let Some(writing) = modes.iter().position(|m| !READ_ONLY.contains(&m.as_str()))
            && !self.locust.own_mode()
        {
            return ToolResult::refused(format!(
                "\"{name}\" changes files (step {} runs in {}). Turn on \"Use each teammate's own mode\" in Locust's Settings to let other apps run it. Nothing was started.",
                writing + 1,
                mode_name(&modes[writing])
            ));
        }
        // Strings only; the runner's own reader checks each against the routine's inputs.
        let values = &args["values"];
        if !values.is_null() {
            let Some(entries) = values.as_object() else {
                return ToolResult::refused("values must be an object of input keys to text. Nothing was started.");
            };
            if entries.len() > 12 || entries.iter().any(|(key, value)| text_arg(&json!(key), 80).is_none() || value.as_str().is_none_or(|v| v.encode_utf16().count() > 4_000)) {
                return ToolResult::refused("values must be at most 12 input keys, each to text of up to 4,000 characters. Nothing was started.");
            }
        }
        let id = routine["routineId"].as_str().unwrap_or_default();
        match self.locust.run_routine(id, (!values.is_null()).then_some(values)) {
            Ok(first) => {
                crate::invariants::lock(&self.routines_started).insert(id.to_owned());
                ToolResult::ok(json!({"routine_id": id, "steps": modes.len(), "first_conversation_id": first}).to_string())
            }
            Err(why) => {
                // It may have started: routine_status then looks, instead of saying this server never started it.
                if why == crate::door_routines::UNKNOWN {
                    crate::invariants::lock(&self.routines_started).insert(id.to_owned());
                }
                ToolResult::refused(why)
            }
        }
    }

    fn routine_status(&self, args: &Value) -> ToolResult {
        let routine = match self.find_routine(&args["routine"]) {
            Ok(r) => r,
            Err(why) => return ToolResult::refused(why),
        };
        let id = routine["routineId"].as_str().unwrap_or_default();
        if !crate::invariants::lock(&self.routines_started).contains(id) {
            return ToolResult::refused("This server has not started that routine since Locust opened. Its runs are in Locust.");
        }
        if let Some((_, step, of, mission)) = self.locust.routine_steps().into_iter().find(|s| s.0 == id) {
            // This app cannot answer a card: there is no tool for it, by design.
            if self.locust.waiting(&mission) {
                return ToolResult::ok(format!(
                    "Waiting for the person to approve or deny an action in Locust's window (step {step} of {of}). This app cannot answer it; routine_status again later."
                ));
            }
            return ToolResult::ok(format!("Still working: step {step} of {of}."));
        }
        let execution = &routine["execution"];
        if execution["status"] == "held" {
            let reason = execution["reason"].as_str().map_or_else(|| ".".to_owned(), |r| format!(": {r}"));
            return ToolResult::refused(format!("Stopped at step {} of {} and waiting for the person in Locust{reason}", execution["step"], execution["of"]));
        }
        if execution.is_object() && execution["status"] != "abandoned" {
            return ToolResult::ok(format!("Still working: step {} of {}.", execution["step"], execution["of"]));
        }
        if let Some(failed) = routine["lastFailed"].as_str() {
            return ToolResult::refused(format!("The run ended with its check still failing: {failed}"));
        }
        let last = match self.locust.routine_last_step_checked(id) {
            Ok(Some(last)) => last,
            Ok(None) => return ToolResult::refused("The run ended, and Locust has no answer from it to give."),
            Err(_) => return ToolResult::refused("The run ended, but its last step receipt could not be read."),
        };
        let newest = self.locust.newest(&last).unwrap_or(last);
        let Some(turn) = self.locust.read(&newest) else {
            return ToolResult::refused("The run ended, but its last answer could not be read from the local ledger.");
        };
        let answer = answer_of(&turn);
        if answer.is_error || routine.get("staged").is_none() {
            return answer;
        }
        ToolResult::ok(format!(
            "Its changes are waiting in Locust under Routines for the person to Keep or Discard; nothing has reached the folder yet.\n\n{}",
            answer.text
        ))
    }

    fn set_teammate_model(&self, args: &Value) -> ToolResult {
        if !self.locust.see_all() || !self.locust.own_mode() {
            return ToolResult::refused(
                "Off: an app sets a teammate's model only while the person has turned on both \"Let apps see your conversations\" and \"Use each teammate's own mode\" in Locust's Settings. Nothing was changed.",
            );
        }
        let (Some(who), Some(asked_model)) = (text_arg(&args["teammate"], 200), text_arg(&args["model"], 200)) else {
            return ToolResult::refused(
                "Give a teammate by name or id and a model from list_models, and optionally an effort. Nothing was changed.",
            );
        };
        let asked_effort = if args["effort"].is_null() {
            None
        } else {
            let Some(e) = text_arg(&args["effort"], 40) else {
                return ToolResult::refused(
                    "Give a teammate by name or id and a model from list_models, and optionally an effort. Nothing was changed.",
                );
            };
            Some(e.trim().to_lowercase())
        };
        let list = match self.locust.teammates() {
            Ok(l) => l,
            Err(why) => return ToolResult::refused(why),
        };
        let wanted = who.trim().to_lowercase();
        let Some((teammate, saved_effort)) = list.into_iter().find(|(t, _)| t.id == who || t.name.to_lowercase() == wanted) else {
            return ToolResult::refused("No teammate has that name or id. Nothing was changed.");
        };
        let Some(runtime) = teammate.runtime.clone() else {
            return ToolResult::refused(format!(
                "{} has no AI agent set up yet. Choose one in Locust first. Nothing was changed.",
                teammate.name
            ));
        };
        let offered = self.models_for(&runtime);
        let asked = asked_model.trim().to_lowercase();
        let Some(model) = offered.iter().find(|m| {
            m["id"].as_str().is_some_and(|id| id.to_lowercase() == asked)
                || m["displayName"].as_str().is_some_and(|n| n.to_lowercase() == asked)
        }) else {
            return ToolResult::refused(format!(
                "That model is not one {runtime} offers in this Locust. Ask list_models for {}'s choices. Nothing was changed.",
                teammate.name
            ));
        };
        let levels = efforts(model);
        let display = model["displayName"].as_str().unwrap_or_default();
        if let Some(e) = &asked_effort
            && !levels.contains(e)
        {
            return ToolResult::refused(if levels.is_empty() {
                format!("{display} takes no effort level here: leave effort out. Nothing was changed.")
            } else {
                format!("{display} takes these efforts here: {}. Nothing was changed.", levels.join(", "))
            });
        }
        // Its agent, account and mode stay; the saved effort stays when the new model takes it.
        let kept = asked_effort.or_else(|| saved_effort.filter(|e| levels.contains(e)));
        let model_id = model["id"].as_str().unwrap_or_default().to_owned();
        let mode = if teammate.runs_in.is_empty() { "ask".to_owned() } else { teammate.runs_in.clone() };
        let mut route = json!({"runtime": runtime, "model": model_id, "mode": mode});
        if let Some(account) = &teammate.account {
            route["account"] = json!(account);
        }
        if let Some(effort) = &kept {
            route["effort"] = json!(effort);
        }
        if let Err(refused) = self.locust.save_model(&teammate.id, &route) {
            return ToolResult::refused(format!("{refused} Nothing was changed."));
        }
        let mut out = json!({"teammate": teammate.name, "runtime": runtime, "model": model_id});
        if let Some(effort) = kept {
            out["effort"] = json!(effort);
        }
        ToolResult::ok(out.to_string())
    }

    fn carry_on(&self, args: &Value) -> ToolResult {
        let Some(id) = text_arg(&args["conversation_id"], 200) else {
            return ToolResult::refused("Give a conversation id from start_conversation or list_conversations.");
        };
        if is_cloud(id) {
            return ToolResult::refused("A Claude cloud chat cannot be carried on to another agent: it works on Anthropic's machines. send_message follows it up. Nothing was started.");
        }
        let Some(turn) = self.lookup(id) else {
            return ToolResult::refused(
                "That conversation could not be read from the local ledger. Use an id returned by this server.",
            );
        };
        if self.locust.live(&turn.mission_id) {
            return ToolResult::refused("It is still working, so there is nothing to carry on. Nothing was started.");
        }
        // The stopped turn's own mode, as its card carries it on, but never above what an app's turns may run in.
        let mode = turn
            .mode
            .clone()
            .unwrap_or_else(|| if turn.sandbox.as_deref() == Some("read-only") { "ask".into() } else { "accept-edits".into() });
        if mode != "ask" && !self.locust.own_mode() {
            return ToolResult::refused(format!(
                "That turn ran in {mode}, not Ask. An app carries on only an Ask turn unless the person has turned on \"Use each teammate's own mode\" in Locust; they can carry it on from its card there. Nothing was started."
            ));
        }
        let all: Vec<Value> = self.offered_models().into_iter().filter(|m| m["own"] != true).collect();
        let mut runtimes: Vec<String> = Vec::new();
        for m in &all {
            if let Some(r) = m["runtime"].as_str()
                && !runtimes.iter().any(|x| x == r)
            {
                runtimes.push(r.to_owned());
            }
        }
        let Some(runtime) = text_arg(&args["runtime"], 40).filter(|r| runtimes.iter().any(|known| known == r)) else {
            let named = if runtimes.is_empty() { "none".to_owned() } else { runtimes.join(", ") };
            return ToolResult::refused(format!(
                "Name an AI agent this Locust can run, as list_models with no teammate lists them: {named}. Nothing was started."
            ));
        };
        let asked = text_arg(&args["model"], 200);
        let offered: Vec<&Value> = all.iter().filter(|m| m["runtime"] == runtime).collect();
        let found = asked.and_then(|a| {
            offered.iter().find(|m| m["id"] == a || m["displayName"].as_str().is_some_and(|n| n.to_lowercase() == a.to_lowercase())).and_then(|m| m["id"].as_str())
        });
        if asked.is_some() && found.is_none() {
            return ToolResult::refused(format!("{runtime} does not offer that model here. Use one from list_models. Nothing was started."));
        }
        let message = if args["message"].is_null() {
            None
        } else {
            let Some(m) = text_arg(&args["message"], 8_000) else {
                return ToolResult::refused("message is up to 8,000 characters. Nothing was started.");
            };
            Some(m.to_owned())
        };
        let also = crate::carry_on::CarryOnAlso {
            cut_off: stopped_reason(&turn) == Some(StoppedReason::CutOff),
            message,
            account: None,
        };
        let model = found;
        match self.locust.carry_on(&turn.mission_id, runtime, model, &also) {
            Err(why) => ToolResult::refused(format!("{why} Nothing was started.")),
            Ok((carried, folder)) => {
                let mut reply = json!({"conversation_id": carried, "runtime": runtime});
                if let Some(m) = model {
                    reply["model"] = json!(m);
                }
                reply["mode"] = json!(mode);
                // Where the carried turn works, as a full path: its own folder, the one carry-on named, else the open one
                // every turn without a folder of its own works in (read_reply says the same).
                if let Some(f) = self.locust.read(&carried).and_then(|t| self.turn_folder(&t)).or(folder).or_else(|| self.locust.folder()) {
                    reply["folder"] = json!(f);
                }
                ToolResult::ok(reply.to_string())
            }
        }
    }

    /// answer_question (0.878): a question card answered from an app, by its option's number or label, with exactly what
    /// pressing that option in Locust sends, as the conversation's next turn. Approvals of an action never come here.
    fn answer_question(&self, args: &Value) -> ToolResult {
        let Some(id) = text_arg(&args["conversation_id"], 200) else {
            return ToolResult::refused("Give a conversation id from start_conversation or list_conversations.");
        };
        if is_cloud(id) {
            return ToolResult::refused("A Claude cloud chat has no question cards. Use send_message to reply in words. Nothing was sent.");
        }
        let whole = self.one_name(id);
        let id = whole.as_str();
        {
            let mut starting = self.starting.lock().unwrap_or_else(|e| e.into_inner());
            if !starting.insert(id.to_owned()) {
                return ToolResult::refused("Still working: starting the next turn. Nothing was sent.");
            }
        }
        let result = self.answer_question_claimed(id, args);
        let missed = crate::invariants::lock(&self.starting).release(id);
        if let Some(ended) = missed {
            self.drain_waiting(&ended);
        }
        result
    }

    fn answer_question_claimed(&self, id: &str, args: &Value) -> ToolResult {
        let Some(turn) = self.lookup(id) else {
            return ToolResult::refused("That conversation could not be read from the local ledger. Use an id returned by this server.");
        };
        if self.locust.live(&turn.mission_id) {
            return ToolResult::refused("It is still working, so there is no question to answer yet. read_reply first. Nothing was sent.");
        }
        let Some(asked) = question_of(&turn) else {
            return ToolResult::refused("Its newest answer asks no question with choices. Use send_message to reply in words. Nothing was sent.");
        };
        let given = &args["choice"];
        let option = match given {
            Value::Number(n) => n.as_u64().filter(|n| *n >= 1).and_then(|n| asked.options.get(n as usize - 1)),
            Value::String(s) => {
                let wanted = s.trim().to_lowercase();
                asked.options.iter().find(|o| o.label.to_lowercase() == wanted)
            }
            _ => None,
        };
        let Some(option) = option else {
            let named: Vec<String> = asked.options.iter().enumerate().map(|(i, o)| format!("{} {}", i + 1, o.label)).collect();
            return ToolResult::refused(format!("Choose one of: {}. Nothing was sent.", named.join("; ")));
        };
        let teammate = match self.owner_of(&turn) {
            Ok(t) => t,
            Err(why) => return ToolResult::refused(why),
        };
        // The words a press on the card sends, as the next turn: the thread shows it as the answer given.
        self.started(teammate, &crate::protocol_tags::decision_reply(option), Some(id), &json!({}), Some(&turn))
    }

    /// Who the conversation's next turn is for: its teammate, or, when it never had one or its teammate was removed,
    /// nobody, on the conversation's own agent and model (Electron 0.878). `lookup` already held it to what the app may
    /// see; the mode rule is the same as a teammate's (Ask, or the conversation's own while each teammate's own is on).
    fn owner_of(&self, turn: &Turn) -> Result<Teammate, String> {
        let list = self.locust.teammates()?;
        Ok(self
            .locust
            .owner(&turn.mission_id)
            .and_then(|owner| list.into_iter().find(|(t, _)| t.id == owner).map(|(t, _)| t))
            .unwrap_or_else(|| crate::native::nobody(turn.runtime.clone(), turn.model.clone())))
    }

    fn send_or_read(&self, name: &str, args: &Value, keep_waiting: &dyn Fn() -> bool) -> ToolResult {
        let Some(id) = text_arg(&args["conversation_id"], 200) else {
            return ToolResult::refused("Give a conversation id returned by start_conversation.");
        };
        let whole = self.one_name(id);
        let id = whole.as_str();
        let sending = name == "send_message";
        {
            let mut starting = self.starting.lock().unwrap_or_else(|e| e.into_inner());
            if starting.contains(id) {
                if sending {
                    return ToolResult::refused("That conversation is still starting, so this message was not sent. Send it again in a moment.");
                }
                let mut r = ToolResult::ok("Still working: starting the next turn.");
                r.structured = Some(json!({"message": r.text, "status": "working", "runtime": null, "model": null, "folder": null, "can_carry_on": false}));
                return r;
            }
            // Claim before the first read: two sends must not both continue the same old turn.
            if sending {
                starting.insert(id.to_owned());
            }
        }
        let result = self.send_or_read_claimed(id, sending, args, keep_waiting);
        if sending {
            let missed = crate::invariants::lock(&self.starting).release(id);
            let behind = std::mem::take(&mut *crate::invariants::lock(&self.drain_after));
            for mission in behind {
                if missed.as_deref() != Some(&mission) && !self.locust.live(&mission) {
                    self.drain_waiting(&mission);
                }
            }
            if let Some(ended) = missed {
                self.drain_waiting(&ended);
            }
        }
        result
    }

    /// What send_message answers for a message given to the running turn: it sees it at its next step.
    fn steered_reply(message_id: &str) -> ToolResult {
        let mut r = ToolResult::ok("It was working, so your message was given to its running turn: it sees it at its next step, without stopping. read_reply for the answer.");
        r.structured = Some(json!({"message": r.text, "status": "steered", "message_id": message_id}));
        r
    }

    /// What send_message answers for a message handed to the running turn that did not say in time whether it took it
    /// (review 13 Dec 2026, E1): it may still take it at its next step, so it is never queued or started as well.
    fn unconfirmed_reply(message_id: &str) -> ToolResult {
        let mut r = ToolResult::ok("Locust handed your message to its running turn and heard nothing back in time, so it may still take it and it was not queued as well. read_reply before sending it again.");
        r.structured = Some(json!({"message": r.text, "status": "unconfirmed", "message_id": message_id}));
        r
    }

    /// A retry of a message `turn` was handed (locust-mcp-tools.ts `givenBefore`), answered from the turn's record so
    /// it is never handed over, queued or started twice, while the turn runs or after it has ended.
    fn given_before(turn: &Turn, message_id: &str) -> Option<ToolResult> {
        if turn.started_by["messageId"].as_str() == Some(message_id) {
            let mut r = ToolResult::ok("That message was already sent: it started this conversation's newest turn, and was not sent again. read_reply for the answer.");
            r.structured = Some(json!({"message": r.text, "status": "started", "message_id": message_id}));
            Some(r)
        } else if crate::mid_turn::steered_before(&turn.events, message_id) {
            Some(Self::steered_reply(message_id))
        } else if crate::mid_turn::unconfirmed_before(&turn.events, message_id) {
            Some(Self::unconfirmed_reply(message_id))
        } else {
            None
        }
    }

    /// The same, from a turn before the newest one: a message queued behind a turn runs, settles and leaves the queue, and
    /// the next one queued then takes its place as the newest. Sent again after that, it must not run a second time.
    fn given_earlier(&self, newest: &Turn, message_id: &str) -> Option<ToolResult> {
        let mut before = Self::given_before(&self.locust.earlier_turn_naming(&newest.mission_id, message_id)?, message_id)?;
        if before.structured.as_ref().is_some_and(|s| s["status"] == "started") {
            before.text = "That message was already sent: it started an earlier turn of this conversation, and was not sent again. read_reply gives the newest turn's answer.".into();
            before.structured = Some(json!({"message": before.text, "status": "started", "message_id": message_id}));
        }
        Some(before)
    }

    fn held_app_message(id: &str, message_id: &str, reason: &str) -> ToolResult {
        let mut result = ToolResult::ok(format!("Your message is {reason}"));
        result.structured = Some(json!({"message": result.text, "status": "held", "message_id": message_id, "conversation_id": id}));
        result
    }

    /// SENT WHILE IT WORKS (locust-mcp-tools.ts `whileWorking`): given to the running turn where its runtime takes a
    /// message at its next step; otherwise queued, to go as the next turn once this one completes. message_id makes a
    /// retry the same message: one already given is found in the turn's record, one already queued in the queue.
    fn while_working(&self, id: &str, turn: &Turn, args: &Value, queue: &crate::app_queue::AppQueue) -> ToolResult {
        let Some(message) = text_arg(&args["message"], 8000) else {
            return ToolResult::refused("Give a message of up to 8,000 characters. Nothing was sent.");
        };
        if !args["message_id"].is_null() && text_arg(&args["message_id"], 200).is_none() {
            return ToolResult::refused("message_id is short text of your own, up to 200 characters. Nothing was sent.");
        }
        let message_id = text_arg(&args["message_id"], 200)
            .map(|m| m.trim().to_owned())
            .unwrap_or_else(|| format!("door_{}_{}", std::process::id(), crate::invariants::unique_nanos()));
        let queued = |position: usize, message_id: &str| {
            let place = if position > 1 { format!(" (number {position} in line)") } else { String::new() };
            let mut r = ToolResult::ok(format!("It is working and cannot take a message part-way through, so yours waits{place} and goes as its next turn when this one finishes. read_reply later, with its full id: {id}."));
            r.structured = Some(json!({"message": r.text, "status": "queued", "position": position, "message_id": message_id, "conversation_id": id}));
            r
        };
        if !args["message_id"].is_null() {
            // A retry: answered from what already happened, never sent twice.
            if let Some(before) = Self::given_before(turn, &message_id) {
                return before;
            }
            if let Ok(Some((position, row))) = queue.find(id, &message_id) {
                return match &row.held {
                    Some(reason) => Self::held_app_message(id, &message_id, reason),
                    None => queued(position, &message_id),
                };
            }
            if let Some(before) = self.given_earlier(turn, &message_id) {
                return before;
            }
        }
        // A running turn keeps the mode, folder and model it was started with, and a waiting message has no room for
        // others: said now, or a message sent as read-only would be carried out in Auto.
        if args["read_only"] == true || ["mode", "folder", "model", "effort"].iter().any(|key| !args[*key].is_null()) {
            return ToolResult::refused("It is working, and a mode, folder, model, effort or read_only can only go with a message that starts a turn. Send it again once read_reply shows this turn has finished, or leave them out. Nothing was sent.");
        }
        // With "Use each teammate's own mode" off, what an app says is carried out in Ask. A turn the person runs in a
        // wider mode is not handed it: it waits, and starts as its own turn in Ask.
        let held_to_ask = !self.locust.own_mode() && !turn.mode.as_deref().is_some_and(|mode| READ_ONLY.contains(&mode));
        let given = if held_to_ask { crate::mid_turn::Given::Refused } else { self.locust.steer_message(&turn.mission_id, message, &message_id) };
        match given {
            crate::mid_turn::Given::Steered | crate::mid_turn::Given::Already => return Self::steered_reply(&message_id),
            crate::mid_turn::Given::Refused => {}
            crate::mid_turn::Given::Unknown => {
                // The engine may have given it: reconciled from the turn's record, which the run writes before it
                // answers. One its runtime was asked about and did not answer on in time has a receipt that says so: it
                // may yet be taken, so it is unconfirmed, never queued, even once the turn has ended (review 13 Dec,
                // E1). A turn that ended with neither never took it (its end answers what waits no), so it is queued;
                // one still running with neither after the wait is said as unconfirmed, never queued too.
                let recorded = || self.locust.read(&turn.mission_id).is_some_and(|t| crate::mid_turn::steered_before(&t.events, &message_id));
                let unanswered = || self.locust.read(&turn.mission_id).is_some_and(|t| crate::mid_turn::unconfirmed_before(&t.events, &message_id));
                let mut ended = false;
                for _ in 0..70 {
                    if recorded() {
                        return Self::steered_reply(&message_id);
                    }
                    if unanswered() {
                        return Self::unconfirmed_reply(&message_id);
                    }
                    if !self.locust.live(&turn.mission_id) {
                        ended = true;
                        break;
                    }
                    self.locust.pause(500);
                }
                if recorded() {
                    return Self::steered_reply(&message_id);
                }
                if !ended || unanswered() {
                    return Self::unconfirmed_reply(&message_id);
                }
            }
        }
        match queue.add(id, message, &message_id, &self.locust.now_iso()) {
            Ok((position, added)) => {
                if added {
                    self.locust.note_in_run(&turn.mission_id, crate::mid_turn::queued_payload(message, &message_id, position));
                }
                // The turn may have ended while this was queued, after its run end looked: looked at again once the
                // send_message claim is let go.
                crate::invariants::lock(&self.drain_after).push(turn.mission_id.clone());
                queued(position, &message_id)
            }
            Err(why) => ToolResult::refused(format!("Still working, and the message could not be queued: {why} Nothing was sent.")),
        }
    }

    /// A TURN ENDED (locust-mcp-tools.ts `drain`): what an app queued behind it goes now, one message at a time, the
    /// next ones waiting behind the turn it starts. Only after a turn that COMPLETED; after a failed or stopped one they
    /// are held for the person, with the reason.
    pub fn drain(&self, ended: &str) {
        // Publish before looking at disk: the only row may still be in
        // flight, and the Busy response has not released its claim yet.
        crate::invariants::lock(&self.starting).wake_all(ended);
        self.drain_waiting(ended);
    }

    fn wait_for_slot(&self, ended: &str) {
        // The run's end steps come before its slot is let go: wait for it to be over, briefly.
        for _ in 0..40 {
            if !self.locust.live(ended) {
                break;
            }
            self.locust.pause(250);
        }
    }

    fn drain_waiting(&self, ended: &str) {
        let Some(queue) = self.locust.app_queue() else { return };
        let Ok(rows) = queue.list() else { return };
        if rows.iter().all(|r| r.held.is_some()) {
            return;
        }
        self.wait_for_slot(ended);
        let mut conversations: Vec<String> = Vec::new();
        for row in rows.iter().filter(|r| r.held.is_none()) {
            if !conversations.contains(&row.conversation_id) {
                conversations.push(row.conversation_id.clone());
            }
        }
        for conversation in conversations {
            {
                let mut starting = self.starting.lock().unwrap_or_else(|e| e.into_inner());
                if !starting.insert(conversation.clone()) {
                    // This claim may have been taken after we first published the end.
                    starting.wake(&conversation, ended);
                    continue;
                }
            }
            self.drain_one(&queue, &conversation, ended);
            loop {
                let missed = crate::invariants::lock(&self.starting).after_drain(&conversation);
                let Some(ended) = missed else { break };
                self.wait_for_slot(&ended);
                self.drain_one(&queue, &conversation, &ended);
            }
        }
    }

    fn drain_one(&self, queue: &crate::app_queue::AppQueue, conversation: &str, ended: &str) {
        let Some(turn) = self.lookup(conversation) else {
            if self.locust.newest(conversation).as_deref() == Some(ended) {
                let _ = queue.hold_all(conversation, "held — that conversation can no longer be read from here");
            }
            return;
        };
        // Whatever turn is now in front of it: the one it was queued behind, or one that started since.
        let _ = ended;
        if self.locust.live(&turn.mission_id) {
            return;
        }
        if turn.phase() != "completed" {
            let why = if turn.phase() == "failed" { "failed" } else { "was stopped or did not finish" };
            let _ = queue.hold_all(conversation, &format!("held — the turn before it {why}"));
            return;
        }
        let Ok(Some(row)) = queue.take(conversation) else { return };
        let teammate = match self.owner_of(&turn) {
            Ok(t) => t,
            Err(why) => {
                let _ = queue.put_back(row, Some(format!("held — {why}")));
                return;
            }
        };
        // A panic or a lost engine answer leaves the durable claim held.
        let started = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.started(teammate, &row.text, Some(conversation), &json!({"message_id": row.message_id}), Some(&turn))
        }));
        match started {
            Ok(result) if !result.is_error => {
                let _ = queue.accepted(row);
            }
            Ok(result) if crate::desk_actions::unknown(&result.text) => {
                let _ = queue.put_back(row, Some(crate::app_queue::UNCONFIRMED.into()));
            }
            // Something else started first (the window's own queue): it waits for that turn to end.
            Ok(result)
                if crate::native::is_room_teammate_busy_error(&result.text)
                    || result.text.contains("already active")
                    || result.text.contains("A turn is already running in this conversation.")
                    || result.text.contains(&crate::native::too_many_live()) =>
            {
                let _ = queue.put_back(row, None);
            }
            Ok(result) => {
                let _ = queue.put_back(row, Some(format!("held — {}", result.text)));
            }
            Err(_) => {
                let _ = queue.put_back(row, Some(crate::app_queue::UNCONFIRMED.into()));
            }
        }
    }

    fn send_or_read_claimed(&self, id: &str, sending: bool, args: &Value, keep_waiting: &dyn Fn() -> bool) -> ToolResult {
        if is_cloud(id) {
            return self.cloud_send_or_read(id, sending, args);
        }
        let unreadable =
            || ToolResult::refused("That conversation could not be read from the local ledger. Use an id returned by this server.");
        let Some(mut turn) = self.lookup(id) else {
            return unreadable();
        };
        if !sending && let Some(wait) = args["wait_seconds"].as_f64().filter(|w| w.is_finite()) {
            let looking = turn.mission_id.clone();
            let mut left = (wait.floor().max(0.0) as u64).min(WAIT_LIMIT_S) * 2;
            while left > 0 && keep_waiting() && self.locust.live(&looking) && !self.locust.waiting(&looking) {
                self.locust.pause(500);
                left -= 1;
            }
            if !keep_waiting() {
                return ToolResult::refused("Locust stopped waiting because the connection closed. The turn was not stopped.");
            }
            match self.lookup(id) {
                Some(t) => turn = t,
                None => return unreadable(),
            }
        }
        // A server with neither (a voice call's) says it is still working, as before.
        if sending && self.locust.live(&turn.mission_id) && let Some(queue) = self.locust.app_queue() {
            return self.while_working(id, &turn, args, &queue);
        }
        if self.locust.live(&turn.mission_id) {
            // This app cannot answer a card: there is no tool for it, by design.
            if self.locust.waiting(&turn.mission_id) {
                return self.with_status(
                    ToolResult::ok("Waiting for the person to approve or deny an action in Locust's window. This app cannot answer it; read_reply again later."),
                    &turn,
                );
            }
            let last = turn.events.iter().rev().find(|e| e["type"] == "tool.started" || e["type"] == "step.started");
            let doing = last.and_then(|e| {
                let p = &e["payload"];
                if e["type"] == "tool.started" {
                    p["title"].as_str().map(str::to_owned).or_else(|| p["name"].as_str().map(|n| format!("Using {n}")))
                } else {
                    p["message"].as_str().map(str::to_owned)
                }
            });
            // Held up, not busy: when the newest thing the run said is a warning (a provider refusing, OpenCode trying
            // again on its own), say it, or an app waits on "Still working" while nothing can happen (20 Nov: a free
            // model's quota ran out and the door said "Still working" for 48 minutes).
            let held = turn.events.last().filter(|e| e["type"] == "adapter.diagnostic" && e["payload"]["level"] == "warning" && e["payload"]["terminal"] != true).and_then(|e| e["payload"]["message"].as_str()).filter(|m| !m.is_empty());
            let words = match (held, doing.filter(|d| !d.is_empty())) {
                (Some(why), _) => format!("Still working, but held up: {why}"),
                (None, Some(d)) => format!("Still working: {d}"),
                (None, None) => "Still working: waiting for the AI agent to answer.".into(),
            };
            return self.with_status(ToolResult::ok(words), &turn);
        }
        if sending {
            let Some(message) = text_arg(&args["message"], 8000) else {
                return ToolResult::refused("Give a message of up to 8,000 characters. Nothing was sent.");
            };
            if !args["message_id"].is_null() && text_arg(&args["message_id"], 200).is_none() {
                return ToolResult::refused("message_id is short text of your own, up to 200 characters. Nothing was sent.");
            }
            // A retry of a message the turn was handed before it ended -- an app that stopped waiting for the first
            // answer, say -- is answered from that turn's record, never started as a new turn (review 13 Dec 2026, E1;
            // Electron's locust-mcp-tools.ts, PR #208).
            if let Some(message_id) = text_arg(&args["message_id"], 200).map(str::trim) {
                if let Some(before) = Self::given_before(&turn, message_id) {
                    return before;
                }
                if let Some(queue) = self.locust.app_queue()
                    && let Ok(Some((position, row))) = queue.find(id, message_id)
                {
                    if let Some(reason) = &row.held {
                        return Self::held_app_message(id, message_id, reason);
                    }
                    crate::invariants::lock(&self.drain_after).push(turn.mission_id.clone());
                    let mut result = ToolResult::ok(format!("Your message is already queued. read_reply later, with its full id: {id}."));
                    result.structured = Some(json!({"message": result.text, "status": "queued", "position": position, "message_id": message_id, "conversation_id": id}));
                    return result;
                }
                if let Some(before) = self.given_earlier(&turn, message_id) {
                    return before;
                }
            }
            // No teammate: the conversation's own agent and model, belonging to nobody.
            let teammate = match self.owner_of(&turn) {
                Ok(t) => t,
                Err(why) => return ToolResult::refused(why),
            };
            return self.started(teammate, message, Some(id), args, Some(&turn));
        }
        self.with_status(answer_of(&turn), &turn)
    }
}

#[cfg(test)]
#[path = "door_tools_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "door_routines_tests.rs"]
mod door_routines_tests;

#[cfg(test)]
#[path = "door_cloud_tools_tests.rs"]
mod door_cloud_tools_tests;

#[cfg(test)]
#[path = "an_app_message_while_it_works_tests.rs"]
mod an_app_message_while_it_works_tests;
