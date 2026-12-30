//! WHAT THE WINDOW ASKS OF THE ENGINE THAT OWNS TURNS (plan E1).
//!
//! Today a turn lives in whichever process started it: `native.rs` keeps the running turns and the waiting cards in
//! statics. The window, Quick Ask and `--ask` each reach those statics directly, so a card raised in one process is
//! invisible in another, and Stop can miss. This trait is the whole surface they use. E1 changes no behaviour:
//! [`InProcess`] forwards to `native.rs` as the callers did. E2 adds a client that speaks to `locust-native --engine`
//! over a socket, and E3 makes every caller use it, so one process owns every turn.
//!
//! `src/engine_calls.rs` pins the window's direct uses of those statics; the count may only fall.

use crate::{
    approval::{Decision, Request},
    approval_rules::RuleEffect,
    engine::Started,
    native::{self, Origin, Send},
};
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};

/// A coherent presentation answer, not permission to act. A missing snapshot
/// means that the engine has not answered this generation; it does not mean
/// that its runs, requests or checks have ended.
#[derive(Default)]
pub struct PresentationReads {
    pub running: Vec<String>,
    /// Actual named turns, not their stop aliases. Older owners have no
    /// answer for browser history; None is not evidence that no turns run.
    pub live_mission_ids: Option<Vec<String>>,
    pub mid_turn: Vec<String>,
    pub checks: Vec<(String, String)>,
    pub waiting: Vec<Request>,
    pub chat_changes: u64,
    pub cloud_revision: Option<u64>,
    pub(crate) acp_capabilities: serde_json::Map<String, serde_json::Value>,
    pub(crate) start_labels: std::collections::BTreeMap<String, String>,
    pub end_attention: Option<(Vec<String>, Vec<String>)>,
    /// Absent on older engines, not an answer of no failed writes.
    pub ledger_failures: Option<std::collections::BTreeMap<String, String>>,
    /// What teammates' messages to each other came to, and a teammate starting because of one.
    pub relay_live: native::RelayLiveAll,
    pub(crate) fingerprint: u64,
}

impl PresentationReads {
    pub fn owns(&self, conversation: &str) -> bool {
        self.running.iter().any(|id| id == conversation)
    }
    pub fn may_tell_of_end(&self, mission: &str) -> Option<bool> {
        let (unsaid, carried) = self.end_attention.as_ref()?;
        if unsaid.iter().any(|id| id == mission) { return None; }
        Some(!carried.iter().any(|id| id == mission))
    }
    pub fn start_label(&self, id: &str) -> Option<&str> {
        self.start_labels.get(id).map(String::as_str)
    }
    pub fn takes_mid_turn(&self, mission: &str) -> bool {
        !mission.is_empty() && self.mid_turn.iter().any(|id| id == mission)
    }

    /// Whether a new answer changes what a data pass paints. The wire
    /// fingerprint includes card wording (including optional tool metadata).
    /// Local stand-ins have no wire fingerprint, so compare their live fields.
    pub fn same_presentation(&self, other: &Self) -> bool {
        if self.fingerprint != 0 && other.fingerprint != 0 {
            return self.fingerprint == other.fingerprint && self.mid_turn == other.mid_turn;
        }
        self.running == other.running && self.live_mission_ids == other.live_mission_ids
            && self.mid_turn == other.mid_turn && self.checks == other.checks
            && self.chat_changes == other.chat_changes && self.cloud_revision == other.cloud_revision && self.start_labels == other.start_labels
            && self.end_attention == other.end_attention && self.ledger_failures == other.ledger_failures
            && self.relay_live == other.relay_live
            && self.waiting.len() == other.waiting.len()
            && self.waiting.iter().zip(&other.waiting).all(|(a,b)|
                a.approval_id == b.approval_id && a.mission_id == b.mission_id && a.kind == b.kind
                && a.runtime == b.runtime && a.summary == b.summary && a.detail == b.detail
                && a.cwd == b.cwd && a.requested_at == b.requested_at && a.always_covers == b.always_covers
                && a.always_key == b.always_key && a.data_sent_says == b.data_sent_says
                && a.reversible_says == b.reversible_says && a.patch == b.patch && a.claude_input == b.claude_input
                && a.skippable == b.skippable && a.answer_in == b.answer_in && a.questions == b.questions)
    }

    /// Only for an in-memory engine: the local owner and explicit stand-ins
    /// whose read methods take short memory locks, never perform transport I/O.
    /// Not the default implementation for arbitrary EngineApi implementations.
    pub fn from_local(engine: &dyn EngineApi) -> Arc<Self> {
        let (running, live_mission_ids) = engine.running_with_live_missions();
        Arc::new(Self {
            running, live_mission_ids, mid_turn: engine.taking_mid_turn(),
            checks: engine.running_checks(), waiting: engine.waiting(),
            // ACP has its own accessor; its local store may load/save on disk.
            chat_changes: engine.chat_changes(), cloud_revision: engine.cloud_revision(), acp_capabilities: Default::default(),
            start_labels: engine.start_labels(),
            end_attention: Some(engine.end_attention_state()),
            ledger_failures: engine.ledger_failures(),
            relay_live: engine.relay_live_all(),
            fingerprint: 0,
        })
    }
}

/// Turns, cards and endings: what a window, Quick Ask or `--ask` asks of the engine.
pub trait EngineApi: std::marker::Send + Sync {
    /// Presentation only. Never call a transport, wait on a worker, or infer
    /// that an absent answer has no runs. A stand-in must opt in explicitly.
    fn presentation_snapshot(&self) -> Option<Arc<PresentationReads>> { None }
    /// Drain messages already received by the presentation reader.
    fn presentation_room_notices(&self) -> Vec<crate::room_tasks::RoomNotice> { Vec::new() }

    /// Opt the window, not Quick Ask or the MCP bridge, into the engine's push feed of admitted starts.
    fn watch_conversation_starts(&self) {}
    /// Explicit cloud start; an old/stand-in engine cannot treat it as local.
    fn cloud_send(&self, _job: Send, _origin: Origin) -> Result<Started, crate::cloud_turn_dispatch::CloudDispatchError> {
        Err(crate::cloud_turn_dispatch::CloudDispatchError::RuntimeStartFailed {
            message: "This engine does not know the cloud-send operation.".into(),
        })
    }
    /// Experimental cloud operations are explicit, never a fallback to local Send.
    fn cloud_request(&self, _request: crate::cloud_service::Request) -> Result<crate::cloud_service::Ticket, String> {
        Err("This engine does not know the cloud-request operation.".into())
    }
    /// Start or continue a turn. Returns once its ledger exists; the window follows the ledger file.
    fn send(&self, job: Send, origin: Origin) -> Result<Started, String>;
    /// The room post and all of its member admissions belong to this
    /// engine's owner, never to a second process-local queue drain.
    fn room_post(&self,_store:&crate::store::Store,_room:&str,_text:&str,_to:Option<&[String]>,_workspace:Option<&std::path::Path>)
        ->Result<crate::rooms::RoomPostOutcome,String>{
        Err(crate::rooms::POST_UNSUPPORTED.into())
    }
    /// A read-only panel reply, owned by the same engine as ordinary turns.
    /// A previous engine must refuse, never run a second local owner.
    fn run_panel(&self, _mission: &str, _folder: &std::path::Path, _prompt: &str, _kind: &str) -> Result<String, String> {
        Err("This engine does not know the panel-run operation.".into())
    }
    /// Switch a live mission by its exact writer and preserve its conversation.
    fn handoff(&self, _request: native::live_handoff::Request) -> Result<native::live_handoff::Accepted, String> {
        Err("This engine cannot hand off a live mission.".into())
    }
    /// Ask a running turn to stop. Errs when this engine does not own it.
    fn stop(&self, conversation: &str) -> Result<String, String>;
    /// Exact mission cancel (browser runId), never a conversation alias. An
    /// older engine must refuse rather than stop a newer turn for this anchor.
    fn stop_mission(&self, _mission: &str) -> Result<String, String> {
        Err("This engine does not know the exact mission stop operation.".into())
    }
    /// Does this engine run a turn in this conversation (or tip)?
    fn owns(&self, conversation: &str) -> bool;
    /// Give a running turn a person's or an app's message at its next step (mid_turn.rs); `from` is "person" or "app".
    /// An engine that cannot says refused, and the caller queues it.
    fn steer_message(&self, mission: &str, text: &str, from: &str, message_id: &str) -> crate::mid_turn::Given {
        let _ = (mission, text, from, message_id);
        crate::mid_turn::Given::Refused
    }
    /// The running turns that take a message at their next step now (mid_turn.rs); the rest are refused.
    fn taking_mid_turn(&self) -> Vec<String> {
        Vec::new()
    }
    /// Whether this turn takes a message at its next step now: the queued card's Send now gives it there
    /// (App.tsx@3dd0bca:7396-7405, `steerKindOf(...) === 'next-step'`).
    fn takes_mid_turn(&self, mission: &str) -> bool {
        !mission.is_empty() && self.taking_mid_turn().iter().any(|m| m == mission)
    }
    /// The first of `tip` and `conversation` this engine runs a turn in.
    fn owned_key(&self, tip: Option<&str>, conversation: Option<&str>) -> Option<String> {
        [tip, conversation].into_iter().flatten().find(|k| !k.is_empty() && self.owns(k)).map(str::to_owned)
    }
    /// Ephemeral start phases named by send id and, after admission, mission.
    fn start_labels(&self) -> std::collections::BTreeMap<String, String> { Default::default() }
    fn start_label(&self, _id: &str) -> Option<String> { None }
    /// The conversations with a running turn.
    fn running(&self) -> Vec<String>;
    /// One presentation read. A stand-in or old owner that knows only stop
    /// aliases must not give those names as the actual live turns.
    fn running_with_live_missions(&self) -> (Vec<String>, Option<Vec<String>>) {
        (self.running(), None)
    }
    /// An authoritative reading for destructive actions, not a cached rendering snapshot.
    fn running_now(&self) -> Result<Vec<String>, String> {
        Ok(self.running())
    }
    /// A quit check must include admission work not yet in the named
    /// running list. Explicit stand-ins can supply their own fresh read.
    fn quit_running_now(&self)->Result<Vec<String>,String>{self.running_now()}
    /// Exact live mission addresses, fresh at the destructive action. An
    /// older owner/stand-in that knows aliases alone cannot authorize Keep.
    fn running_missions_now(&self)->Result<Vec<String>,String>{
        self.running_with_live_missions().1.ok_or_else(||"The engine could not say which missions are still running.".into())
    }

    /// The owner's last ACP initialize answers, not a window's first-loaded disk cache.
    fn acp_capabilities(&self) -> serde_json::Map<String, serde_json::Value> {
        serde_json::Map::new()
    }
    fn acp_capability(&self, runtime: &str) -> Option<serde_json::Value> {
        self.acp_capabilities().get(runtime).cloned()
    }
    /// A local panel's ACP agent may also tell this owner what it can do.
    fn record_acp_capabilities(&self, _runtime: &str, _said: [bool; 6]) {}
    /// Fresh, fallible read before a browser asks the judge; a wire failure
    /// is not the empty list of post-edit checks.
    fn running_checks_now(&self)->Result<Vec<(String,String)>,String>{Ok(self.running_checks())}
    /// Post-edit checks currently running: `(mission_id, command)`.
    fn running_checks(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// Cards waiting on the person.
    fn waiting(&self) -> Vec<Request>;
    /// Cards waiting for one turn: the door says that turn waits on the person.
    fn waiting_for(&self, mission: &str) -> Vec<Request> {
        self.waiting().into_iter().filter(|r| r.mission_id == mission).collect()
    }
    /// Answer a card once.
    fn decide(&self, approval_id: &str, decision: Decision, reason: Option<String>) -> Result<(), String>;
    /// The phone can answer approvals only; an older/unknown engine must
    /// never fall back to the desktop's general decision path.
    fn decide_phone(&self, _approval_id: &str, _approve: bool) -> Result<(), String> {
        Err("That card could not be answered from the phone.".into())
    }
    /// Answer a question card: each question's answers by its id, a chosen option by its label.
    fn answer(&self, approval_id: &str, answers: Vec<(String, Vec<String>)>) -> Result<(), String>;
    /// Save an allow or deny rule from the card, then answer it once.
    fn save_rule_and_decide(&self, card: &Request, effect: RuleEffect) -> Result<(), String>;
    /// Carry a stopped turn on with another agent: the new conversation, its folder and the mode it runs in.
    fn carry(&self, mission: &str, runtime: &str, model: Option<&str>) -> Result<(String, Option<String>, String), String>;
    /// Carry a turn on with an app's extras (0.882): picking up a cut-off turn or moving a finished one with a message.
    fn carry_with(
        &self,
        mission: &str,
        runtime: &str,
        model: Option<&str>,
        also: &crate::carry_on::CarryOnAlso,
    ) -> Result<(String, Option<String>, String), String> {
        let _ = also;
        self.carry(mission, runtime, model)
    }
    /// Claude's own context estimate, read off the window's thread. The owner
    /// alone knows about starts that have not written a ledger yet. An older
    /// engine supplies no estimate, never an inspection in the window.
    fn read_claude_context(&self, _conversation: &str) -> Option<crate::claude_context::ClaudeContextBreakdown> {
        None
    }
    /// Keep a Context choice in the engine that owns the conversation's ledger writer.
    fn choose_auto_compact(&self, _conversation: &str, _tip: &str, _runtime: &str,
        _window: Option<u64>, _level: crate::auto_compact::Level) -> Result<(), String>
    {
        Err("This engine cannot keep auto-compact levels.".into())
    }
    /// Chat transports belong to the same engine as turns and approval cards.
    /// An older or unsupported engine must refuse rather than open a local bot.
    fn chat(&self, _app: crate::chat_apps::ChatAppId, _change: crate::chat_host::ChatChange)
        -> Result<crate::chat_apps::ChatAppSettings, String> {
        Err(crate::chat_host::UNSUPPORTED.into())
    }
    fn chat_changes(&self) -> u64 { 0 }
    fn cloud_revision(&self) -> Option<u64> { None }
    fn chat_away(&self, _away: bool) {}
    fn chat_startup(&self) {}
    fn chat_shutdown(&self) {}
    fn alert_event(&self,_event:crate::phone_alert_owner::Event)->Result<(),String>{Err("This engine does not know alerts.".into())}
    fn alert_held_since(&self,_since:i64)->Vec<crate::scout::log::ScoutHeldAlert>{Vec::new()}
    fn alert_held_since_checked(&self,_since:i64)->Result<Vec<crate::scout::log::ScoutHeldAlert>,String>{
        Err("Scout's held alerts could not be read.".into())
    }
    fn phone_alert_receipt(&self,_token:&str,_night:bool)->Result<Vec<crate::phone_alert_owner::Delivery>,String>{Err("This engine does not know phone alert receipts.".into())}
    fn phone_alert_retire(&self,_token:&str){}

    /// Ask every running turn to stop and record its ending, without waiting.
    fn shut_down(&self);
    /// Wait until the endings asked for by [`EngineApi::shut_down`] are written.
    fn wait_for_shutdown(&self);
    /// An explicit final answer from the owner, not this process's error map.
    /// Unsupported/old implementations cannot confirm that a quit is safe.
    fn shutdown_receipt(&self) -> Result<(), String> {
        Err(crate::quit_receipt::MISSING.into())
    }
    /// Named account metadata and changes are handled by the owner of the turns.
    fn accounts(&self, _change: crate::agent_accounts::Change) -> Result<crate::agent_accounts::Snapshot, String> {
        Err(crate::agent_accounts::UNSUPPORTED.into())
    }
    /// Whether an added account currently has a live turn running in this engine.
    fn account_in_use(&self, agent: crate::agent_accounts::Agent, account_id: &str) -> bool {
        let _ = (agent, account_id);
        false
    }
    /// Something the window should say about the engine itself, once: that it had stopped and was started again (E5).
    fn notice(&self) -> Option<String> {
        None
    }
    /// The door for other apps, served where the turns run (E4). The engine in this process serves none: a window
    /// that could not join the shared engine keeps its own.
    fn door(&self, change: DoorChange) -> Result<crate::door::State, String> {
        let _ = change;
        Err("This engine serves no door.".into())
    }
    /// The turns whose record could not be written, each with what is said about it. None when the engine cannot say.
    fn ledger_failures(&self) -> Option<std::collections::BTreeMap<String, String>> { None }
    /// Live relay notices & starting indicator for a set of mission ids in the visible conversation.
    fn relay_live_state(&self, mission_ids: &[String]) -> native::RelayLiveState {
        let _ = mission_ids;
        native::RelayLiveState::default()
    }
    /// The same for every conversation at once: what an engine in another process sends its windows.
    fn relay_live_all(&self) -> native::RelayLiveAll { native::RelayLiveAll::default() }
    /// Memory updates from finished turns, handed over to the window once.
    fn memory_changes(&self) -> Vec<crate::people::MemoryChanged> { Vec::new() }
    /// The carry-on decision for a turn that has left the running list.
    fn may_tell_of_end(&self, _mission: &str) -> Option<bool> { Some(true) }
    /// Read bundle's authoritative ending and carried-on mission ids.
    fn end_attention_state(&self) -> (Vec<String>, Vec<String>) { Default::default() }
    /// File restoration must share its running-folder gate with the turn owner.
    /// Exact recorded run id, no caller-supplied folder.
    fn resume_recorded(&self,_request:native::ResumeRequest)->Result<serde_json::Value,String>{
        Err("This engine does not know the checkpoint Resume operation.".into())
    }
    fn resume_window(&self,_request:native::ResumeRequest)->Result<serde_json::Value,String>{
        Err("This engine does not know the checkpoint Resume operation.".into())
    }
    fn undo_recorded_turn(&self,_run:&str)->Result<serde_json::Value,String>{
        Err("This engine does not know recorded-turn Undo.".into())
    }
    fn undo_checkpoint(&self, _folder: &std::path::Path, _mission: &str) -> Result<serde_json::Value, String> {
        Err("This engine cannot undo a checkpoint.".into())
    }
    fn put_back_checkpoint(&self, _folder: &std::path::Path, _turns: &[String]) -> Result<serde_json::Value, String> {
        Err("This engine cannot put back changes.".into())
    }
    /// Pending room notices (drained room queue wakeups, completion notices, board moves).
    fn room_notices(&self) -> Vec<crate::room_tasks::RoomNotice>;
}

/// What a window asks of the door for other apps (plan E4): read it, open it as saved, or flip one of its switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorChange {
    Load,
    Read,
    Enabled(bool),
    OwnMode(bool),
    Conversations(bool),
    EditorAnswers(bool),
}

/// The engine in this process: what every caller reached directly before E1.
pub struct InProcess;

impl EngineApi for InProcess {
    fn presentation_snapshot(&self) -> Option<Arc<PresentationReads>> {
        Some(PresentationReads::from_local(self))
    }
    fn presentation_room_notices(&self) -> Vec<crate::room_tasks::RoomNotice> {
        native::take_room_notices()
    }

    fn acp_capabilities(&self) -> serde_json::Map<String, serde_json::Value> {
        crate::acp_capabilities::local_snapshot()
    }
    fn acp_capability(&self, runtime: &str) -> Option<serde_json::Value> {
        crate::acp_capabilities::local_said_by(runtime)
    }
    fn record_acp_capabilities(&self, runtime: &str, said: [bool; 6]) {
        crate::acp_capabilities::record_local(runtime, said);
    }
    fn cloud_send(&self, job: Send, origin: Origin) -> Result<Started, crate::cloud_turn_dispatch::CloudDispatchError> {
        native::send_cloud(job, origin)
    }
    fn cloud_request(&self, request: crate::cloud_service::Request) -> Result<crate::cloud_service::Ticket, String> {
        crate::cloud_service::owner_request(request)
    }
    fn send(&self, job: Send, origin: Origin) -> Result<Started, String> {
        if let Some(marker)=origin.window_send_id.clone().filter(|marker|crate::compare::comparison_marker(marker)){
            let store=native::store().ok_or(crate::compare::UNKNOWN_COMPARISON)?;
            return crate::compare::with_marked_admission(&store,&marker,||native::send_from(job,origin));
        }
        native::send_from(job, origin)
    }
    fn room_post(&self,store:&crate::store::Store,room:&str,text:&str,to:Option<&[String]>,workspace:Option<&std::path::Path>)
        ->Result<crate::rooms::RoomPostOutcome,String>{
        crate::rooms::post_to_room_with(self,store,room,text,to,workspace)
    }
    fn run_panel(&self, mission: &str, folder: &std::path::Path, prompt: &str, kind: &str) -> Result<String, String> {
        native::run_recorded_panel(mission, folder, prompt, kind)
    }
    fn stop(&self, conversation: &str) -> Result<String, String> {
        native::stop(conversation)
    }
    fn stop_mission(&self, mission: &str) -> Result<String, String> {
        native::stop_mission(mission)
    }
    fn owns(&self, conversation: &str) -> bool {
        native::owns(conversation)
    }
    fn steer_message(&self, mission: &str, text: &str, from: &str, message_id: &str) -> crate::mid_turn::Given {
        crate::mid_turn::steer_message(mission, text, from, message_id)
    }
    fn taking_mid_turn(&self) -> Vec<String> {
        crate::mid_turn::taking()
    }
    fn handoff(&self, request: native::live_handoff::Request) -> Result<native::live_handoff::Accepted, String> {
        native::live_handoff::handoff(request)
    }
    fn start_labels(&self) -> std::collections::BTreeMap<String, String> { crate::start_timing::live_labels() }
    fn start_label(&self, id: &str) -> Option<String> { crate::start_timing::live_label(id) }
    fn running(&self) -> Vec<String> {
        native::running_ids()
    }
    fn quit_running_now(&self)->Result<Vec<String>,String>{native::running_for_quit()}
    fn running_with_live_missions(&self) -> (Vec<String>, Option<Vec<String>>) {
        let (running, live) = native::running_with_live_mission_ids();
        (running, Some(live))
    }
    fn running_checks(&self) -> Vec<(String, String)> {
        native::running_checks()
    }
    fn waiting(&self) -> Vec<Request> {
        native::waiting_approvals()
    }
    fn decide(&self, approval_id: &str, decision: Decision, reason: Option<String>) -> Result<(), String> {
        native::decide_approval(approval_id, decision, reason)
    }
    fn decide_phone(&self, approval_id: &str, approve: bool) -> Result<(), String> {
        native::approvals_channel().decide_phone(approval_id, approve).map(|_| ())
    }
    fn answer(&self, approval_id: &str, answers: Vec<(String, Vec<String>)>) -> Result<(), String> {
        native::answer_approval(approval_id, answers)
    }
    fn save_rule_and_decide(&self, card: &Request, effect: RuleEffect) -> Result<(), String> {
        crate::approval::save_rule_and_decide(card, effect)
    }
    fn carry(&self, mission: &str, runtime: &str, model: Option<&str>) -> Result<(String, Option<String>, String), String> {
        native::carry(mission, runtime, model)
    }
    fn carry_with(
        &self,
        mission: &str,
        runtime: &str,
        model: Option<&str>,
        also: &crate::carry_on::CarryOnAlso,
    ) -> Result<(String, Option<String>, String), String> {
        native::carry_with(mission, runtime, model, also)
    }
    fn read_claude_context(&self, conversation: &str) -> Option<crate::claude_context::ClaudeContextBreakdown> {
        native::read_claude_context(conversation)
    }
    fn choose_auto_compact(&self, conversation: &str, tip: &str, runtime: &str,
        window: Option<u64>, level: crate::auto_compact::Level) -> Result<(), String>
    {
        let store = native::store().ok_or("Native data folder is unavailable.")?;
        native::choose_auto_compact(&store, conversation, tip, runtime, window, level)
    }
    fn chat(&self, app: crate::chat_apps::ChatAppId, change: crate::chat_host::ChatChange)
        -> Result<crate::chat_apps::ChatAppSettings, String> {
        crate::chat_host::local_request(app, change)
    }
    fn chat_changes(&self) -> u64 { crate::chat_host::local_changes() }
    fn cloud_revision(&self) -> Option<u64> { crate::cloud_service::owner_revision() }
    fn chat_away(&self, away: bool) { crate::chat_host::local_away(away); }
    fn chat_startup(&self) {
        // This is the sole owner's startup worker (also used in in-process
        // fallback); room recovery cannot wait for a chat transport.
        if let Some(store) = native::store() {
            crate::rooms::resume_after_restart(&store);
            native::codex_cloud_turn::rejoin_all(&store);
        }
        // This is already the engine's startup worker, never a window draw.
        if crate::cloud_service::enabled() { let _ = crate::cloud_service::owner(); }
        crate::chat_host::start_local();
    }
    fn chat_shutdown(&self) { crate::cloud_service::close_owner(); crate::chat_host::stop_local(); }
    fn alert_event(&self,event:crate::phone_alert_owner::Event)->Result<(),String>{crate::chat_host::alert_event(event)}
    fn alert_held_since(&self,since:i64)->Vec<crate::scout::log::ScoutHeldAlert>{crate::chat_host::held_alerts(since)}
    fn alert_held_since_checked(&self,since:i64)->Result<Vec<crate::scout::log::ScoutHeldAlert>,String>{
        crate::chat_host::held_alerts_checked(since)
    }
    fn phone_alert_receipt(&self,token:&str,night:bool)->Result<Vec<crate::phone_alert_owner::Delivery>,String>{Ok(crate::chat_host::phone_receipt(token,night))}
    fn phone_alert_retire(&self,token:&str){crate::chat_host::phone_retire(token);}

    fn shut_down(&self) {
        crate::cloud_service::close_owner();
        native::shutdown_in_background();
    }
    fn wait_for_shutdown(&self) {
        native::wait_for_shutdown();
    }
    fn shutdown_receipt(&self) -> Result<(), String> {
        native::shutdown_receipt()
    }
    fn accounts(&self, change: crate::agent_accounts::Change) -> Result<crate::agent_accounts::Snapshot, String> {
        native::account_command(change)
    }
    fn account_in_use(&self, agent: crate::agent_accounts::Agent, account_id: &str) -> bool {
        native::account_in_use(agent, account_id)
    }
    fn ledger_failures(&self) -> Option<std::collections::BTreeMap<String, String>> { Some(native::ledger_failures()) }
    fn relay_live_state(&self, mission_ids: &[String]) -> native::RelayLiveState {
        native::relay_live_state(mission_ids)
    }
    fn relay_live_all(&self) -> native::RelayLiveAll { native::relay_live_all() }
    fn memory_changes(&self) -> Vec<crate::people::MemoryChanged> { native::take_memory_changes() }
    fn may_tell_of_end(&self, mission: &str) -> Option<bool> { native::may_tell_of_end(mission) }
    fn end_attention_state(&self) -> (Vec<String>, Vec<String>) { native::end_attention_state() }
    fn resume_recorded(&self,request:native::ResumeRequest)->Result<serde_json::Value,String>{
        native::resume_recorded(request)
    }
    fn resume_window(&self,request:native::ResumeRequest)->Result<serde_json::Value,String>{
        native::resume_window(request)
    }
    fn undo_recorded_turn(&self,run:&str)->Result<serde_json::Value,String>{
        let store=native::store().ok_or("Locust's store is not available.")?;
        crate::desk_recovery::undo_at(&store,run)
    }
    fn undo_checkpoint(&self, folder: &std::path::Path, mission: &str) -> Result<serde_json::Value, String> {
        let store = native::store().ok_or("Locust's store is not available.")?;
        crate::checkpoints::undo_here(&store, folder, mission).map_err(|e| e.to_string())
    }
    fn put_back_checkpoint(&self, folder: &std::path::Path, turns: &[String]) -> Result<serde_json::Value, String> {
        let store = native::store().ok_or("Locust's store is not available.")?;
        crate::checkpoints::put_back_here(&store, folder, turns).map_err(|e| e.to_string())
    }
    fn room_notices(&self) -> Vec<crate::room_tasks::RoomNotice> {
        native::take_room_notices()
    }
}

/// Before a window's owner has answered, no process-local register can
/// establish that nothing runs. An action refused at this boundary never
/// reached any engine and can be deliberately pressed again after selection.
pub const OWNER_UNKNOWN: &str = "Locust's engine is not known yet.";

struct AwaitingOwner;
impl EngineApi for AwaitingOwner {
    fn send(&self, _: Send, _: Origin) -> Result<Started, String> { Err(OWNER_UNKNOWN.into()) }
    fn cloud_send(&self, _: Send, _: Origin) -> Result<Started, crate::cloud_turn_dispatch::CloudDispatchError> {
        Err(crate::cloud_turn_dispatch::CloudDispatchError::RuntimeStartFailed { message: OWNER_UNKNOWN.into() })
    }
    fn stop(&self, _: &str) -> Result<String, String> { Err(OWNER_UNKNOWN.into()) }
    fn stop_mission(&self, _: &str) -> Result<String, String> { Err(OWNER_UNKNOWN.into()) }
    fn room_post(&self, _: &crate::store::Store, _: &str, _: &str, _: Option<&[String]>, _: Option<&std::path::Path>)
        -> Result<crate::rooms::RoomPostOutcome, String> { Err(OWNER_UNKNOWN.into()) }
    fn run_panel(&self, _: &str, _: &std::path::Path, _: &str, _: &str) -> Result<String, String> { Err(OWNER_UNKNOWN.into()) }
    // Legacy infallible queries supply no evidence. The presentation and
    // fresh authority reads below are explicitly unavailable; no caller
    // may take this lack of an answer as a completed turn.
    fn owns(&self, _: &str) -> bool { false }
    fn running(&self) -> Vec<String> { Vec::new() }
    fn running_now(&self) -> Result<Vec<String>, String> { Err(OWNER_UNKNOWN.into()) }
    fn running_missions_now(&self) -> Result<Vec<String>, String> { Err(OWNER_UNKNOWN.into()) }
    fn running_checks_now(&self) -> Result<Vec<(String,String)>, String> { Err(OWNER_UNKNOWN.into()) }
    fn waiting(&self) -> Vec<Request> { Vec::new() }
    fn decide(&self, _: &str, _: Decision, _: Option<String>) -> Result<(), String> { Err(OWNER_UNKNOWN.into()) }
    fn answer(&self, _: &str, _: Vec<(String, Vec<String>)>) -> Result<(), String> { Err(OWNER_UNKNOWN.into()) }
    fn save_rule_and_decide(&self, _: &Request, _: RuleEffect) -> Result<(), String> { Err(OWNER_UNKNOWN.into()) }
    fn carry(&self, _: &str, _: &str, _: Option<&str>) -> Result<(String, Option<String>, String), String> { Err(OWNER_UNKNOWN.into()) }
    fn shut_down(&self) {}
    fn wait_for_shutdown(&self) {}
    fn shutdown_receipt(&self) -> Result<(), String> { Err(OWNER_UNKNOWN.into()) }
    fn cloud_request(&self, _: crate::cloud_service::Request) -> Result<crate::cloud_service::Ticket, String> { Err(OWNER_UNKNOWN.into()) }
    fn door(&self, _: DoorChange) -> Result<crate::door::State, String> { Err(OWNER_UNKNOWN.into()) }
    fn accounts(&self, _: crate::agent_accounts::Change) -> Result<crate::agent_accounts::Snapshot, String> { Err(OWNER_UNKNOWN.into()) }
    fn chat(&self, _: crate::chat_apps::ChatAppId, _: crate::chat_host::ChatChange) -> Result<crate::chat_apps::ChatAppSettings, String> { Err(OWNER_UNKNOWN.into()) }
    fn undo_checkpoint(&self, _: &std::path::Path, _: &str) -> Result<serde_json::Value, String> { Err(OWNER_UNKNOWN.into()) }
    fn put_back_checkpoint(&self, _: &std::path::Path, _: &[String]) -> Result<serde_json::Value, String> { Err(OWNER_UNKNOWN.into()) }
    fn may_tell_of_end(&self, _: &str) -> Option<bool> { None }
    fn room_notices(&self) -> Vec<crate::room_tasks::RoomNotice> { Vec::new() }
}

enum Owner {
    Shared(Arc<dyn EngineApi>),
    Local,
}

static OWNER: OnceLock<Owner> = OnceLock::new();
static EXPECT_JOIN: AtomicBool = AtomicBool::new(false);
static LOCAL: InProcess = InProcess;
static AWAITING: AwaitingOwner = AwaitingOwner;

/// A real window must declare that it will look for an owner before
/// opening. Engine servers, standalone tools and normal test fixtures
/// never declare it, retaining their in-process owner.
pub fn expect_join() {
    EXPECT_JOIN.store(true, Ordering::Release);
}

pub fn startup_join_expected() -> bool { EXPECT_JOIN.load(Ordering::Acquire) }
pub fn awaiting_owner() -> bool { startup_join_expected() && OWNER.get().is_none() }

/// The engine chosen for this process. The declaration cannot turn back
/// into Local between the shared answer and its publication: the owner
/// decision itself is stored once. An earlier borrowed AwaitingOwner
/// remains a refusal, even if a join has since answered.
pub fn api() -> &'static dyn EngineApi {
    match OWNER.get() {
        Some(Owner::Shared(engine)) => engine.as_ref(),
        Some(Owner::Local) => &LOCAL,
        None if startup_join_expected() => &AWAITING,
        None => &LOCAL,
    }
}

/// Existing owner switches use this as "do not run a local owner":
/// checkpoints, account changes, the chat host and ACP receipts must not
/// create local authority while the shared owner is still unknown.
/// For establishing a transport, use `joined_shared` instead.
pub fn shared() -> bool {
    match OWNER.get() {
        Some(Owner::Shared(_)) => true,
        Some(Owner::Local) => false,
        None => startup_join_expected(),
    }
}

/// A shared client has actually answered selection.
pub fn joined_shared() -> bool { matches!(OWNER.get(), Some(Owner::Shared(_))) }

/// Choose the owner once, at startup. A second choice is refused.
pub fn install(engine: Arc<dyn EngineApi>) -> Result<(), String> {
    OWNER.set(Owner::Shared(engine)).map_err(|_| "The engine was already chosen for this process.".to_string())?;
    changed();
    Ok(())
}

/// Called only after the join has definitely failed (or the roster
/// selected Electron's door rather than the native engine). A successful
/// shared choice can never be replaced by this fallback.
pub fn choose_local_after_join() {
    if startup_join_expected() && OWNER.set(Owner::Local).is_ok() { changed(); }
}

/// A window's wake: the same shape as Rune's `Waker`, so the window hands its own over.
pub type Wake = Arc<dyn Fn() + std::marker::Send + Sync>;

pub(crate) static ON_CHANGE: std::sync::Mutex<Option<Wake>> = std::sync::Mutex::new(None);
static CONVERSATION_STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// An admitted host start has a readable ledger and its owner. Announce the start separately from the running IDs:
/// a brief turn can come and go without ever appearing in a window's next live snapshot.
pub(crate) fn conversation_started(root: &std::path::Path) {
    crate::engine_process::announce_conversation_started(root);
    conversation_starts_changed();
}

/// The local engine (or the shared engine's private feed) tells the same window.
pub(crate) fn conversation_starts_changed() {
    CONVERSATION_STARTED.store(true, std::sync::atomic::Ordering::Release);
    changed();
}

/// The window has one list to refresh, even when several starts landed before it drew.
pub fn take_conversation_starts() -> bool {
    CONVERSATION_STARTED.swap(false, std::sync::atomic::Ordering::AcqRel)
}

/// Tests that read the one start flag hold this, so one cannot take a start another is waiting for.
#[cfg(test)]
pub(crate) static STARTS_FLAG: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The window's wake, for an engine in another process whose answers change (a card raised, a turn ended): the client
/// keeping those answers calls it, and only when they change, so the window shows it on its next frame.
pub fn on_change(wake: Wake) {
    *crate::invariants::lock(&ON_CHANGE) = Some(wake);
    // A conversation Electron starts meanwhile is told to the same window (other_app_starts.rs, ask 78).
    crate::other_app_starts::watch();
}

/// Wakes the window, if it gave its wake. The shared engine's client calls it when an answer changes.
pub fn changed() {
    let wake = crate::invariants::lock(&ON_CHANGE).clone();
    if let Some(wake) = wake {
        wake();
    }
}

/// The wake alone, without the watch `on_change` starts on the other app's own folder.
#[cfg(test)]
pub(crate) fn wake_for_test(wake: Wake) {
    *crate::invariants::lock(&ON_CHANGE) = Some(wake);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job225_the_pending_owner_refuses_and_fallback_restores_the_in_process_engine() {
        const CHILD: &str = "LOCUST_JOB225_OWNER_FALLBACK_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let name = format!("{}::job225_the_pending_owner_refuses_and_fallback_restores_the_in_process_engine", module_path!());
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name.split_once("::").unwrap().1, "--nocapture", "--test-threads=1"])
                .env(CHILD, "1").output().unwrap();
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
            return;
        }
        assert!(api().presentation_snapshot().is_some(), "ordinary in-process tools retain their owner");
        expect_join();
        let held = api();
        assert!(awaiting_owner() && shared() && !joined_shared(), "owner switches may not grant a local writer");
        assert!(held.presentation_snapshot().is_none(), "an unchosen owner cannot publish an empty answer");
        assert_eq!(held.running_now().unwrap_err(), OWNER_UNKNOWN);
        assert_eq!(held.quit_running_now().unwrap_err(), OWNER_UNKNOWN);
        assert_eq!(held.running_missions_now().unwrap_err(), OWNER_UNKNOWN);
        assert_eq!(held.running_checks_now().unwrap_err(), OWNER_UNKNOWN);
        assert_eq!(held.stop("m_synthetic").unwrap_err(), OWNER_UNKNOWN);
        assert_eq!(held.stop_mission("m_synthetic").unwrap_err(), OWNER_UNKNOWN);
        assert_eq!(held.shutdown_receipt().unwrap_err(), OWNER_UNKNOWN);
        assert_eq!(held.undo_checkpoint(std::path::Path::new("."), "m_synthetic").unwrap_err(), OWNER_UNKNOWN);
        assert_eq!(held.put_back_checkpoint(std::path::Path::new("."), &["m_synthetic".into()]).unwrap_err(), OWNER_UNKNOWN);
        assert_eq!(held.door(DoorChange::Read).err().as_deref(), Some(OWNER_UNKNOWN));
        assert_eq!(held.may_tell_of_end("m_synthetic"), None);
        // The unsupported stand-in runtime cannot reach a real agent even
        // if a break accidentally sends the job to the local engine.
        let job = Send {
            teammate: crate::engine::Teammate {
                id: "tm_fixture".into(), name: "Fixture".into(), role: "Fixture".into(),
                runtime: Some("synthetic-unsupported".into()), model: None, account: None,
                busy: false, runs_in: "ask".into(), folder: None,
            },
            conversation: None, prompt:"A fixture prompt".into(), model: None, effort: None,
        };
        assert!(matches!(held.send(job, Origin::default()), Err(why) if why==OWNER_UNKNOWN));
        choose_local_after_join();
        assert!(!awaiting_owner() && !shared());
        assert!(api().presentation_snapshot().is_some());
        assert!(api().running_now().is_ok());
        assert_eq!(held.running_now().unwrap_err(), OWNER_UNKNOWN, "a stale pending borrow is not a local owner");
        assert!(install(Arc::new(InProcess)).is_err(), "a definite local choice cannot later coexist with a shared owner");
    }

    #[test]
    fn the_default_engine_is_the_one_in_this_process() {
        let store = crate::store::Store::new(
            std::env::temp_dir().join(format!("engine-api-{}", std::process::id())).join("native"),
            std::env::temp_dir().join(format!("engine-api-{}", std::process::id())).join("electron"),
        )
        .unwrap();
        let _hook = native::hooks::install(store, None);
        // Nothing runs and nothing waits; asking through the trait answers as native.rs does.
        assert_eq!(api().running(), native::running_ids());
        assert!(api().waiting().is_empty());
        assert!(!api().owns("mission_none"));
        assert_eq!(api().owned_key(Some(""), Some("mission_none")), None);
        assert!(api().stop("mission_none").is_err());
    }
}
