//! THE ENGINE AS A PROCESS (plan E2).
//!
//! `locust-native --engine` runs the engine with no window. It answers [`EngineApi`] on a Unix socket, `engine.sock`, in
//! the native data folder. The socket file is the owner's alone (0600). [`Client`] is the same trait spoken over that
//! socket, so E3 can make the window, Quick Ask and `--ask` use one engine instead of each keeping its own turns.
//!
//! - **One engine at a time.** The server holds an exclusive lock on `engine.lock` for as long as it runs. A second
//!   engine finds the lock taken and refuses to start. A stale socket left by a crash is replaced only by the process
//!   that holds the lock.
//! - **Windows follow the ledger files for streaming.** A holding browser opts into a bounded, read-only event feed.
//! - **One request at a time per connection.** One JSON line goes in and one comes out. A connection whose reply was
//!   not read whole is closed, never used again, so a half-read reply can never be mistaken for the next one.
//! - **Reads share a kept connection; everything else gets its own.** The window asks `running`, `waiting` and the
//!   like many times a second, so those go over a connection the client keeps (a resting window opens no sockets and
//!   the engine starts no threads). A read whose connection turns out closed is asked once more on a new one, which
//!   changes nothing. A send, a stop, an answer or any other request that changes something goes over a connection of
//!   its own and is never retried here: an error says what happened, and the caller decides.

use crate::{
    approval::{Decision, Kind, Mode, Request},
    approval_rules::RuleEffect,
    engine::{Started, Teammate},
    engine_api::{DoorChange, EngineApi},
    native::{self, Origin, Send},
};
#[cfg(any(unix, test))]
use crate::engine_api::InProcess;
use serde_json::{Value, json};
#[cfg(any(unix, test))]
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::{
    fs::PermissionsExt,
    net::{UnixListener, UnixStream},
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[path = "engine_conversation_starts.rs"]
mod conversation_starts;
pub(crate) use conversation_starts::{announce as announce_conversation_started, ended as announce_run_ended, refused as announce_provider_refused, commands_changed as announce_runtime_commands_changed};
#[cfg(unix)]
const WATCH_STARTS: &str = "watch-conversation-starts";
#[cfg(any(unix, test))]
#[path = "engine_process/cloud_wire.rs"]
mod cloud_wire;

pub const SOCKET: &str = "engine.sock";
pub const LOCK: &str = "engine.lock";
pub const ALREADY_RUNNING: &str = "Another Locust engine is already running.";
/// Held by a program that runs turns itself: the window on Windows, and anywhere else one that could not reach an engine
/// of its own. It keeps the *same* profile lock as the engine does for its whole life, so there is never a second one.
/// This is a checked file handle rather than a second window/PID lock.
#[derive(Default)]
pub struct LocalOwnerGate(std::sync::Mutex<Option<(PathBuf, crate::shared_write::Locked)>>);

impl LocalOwnerGate {
    pub fn claim(&self, store: &crate::store::Store) -> Result<(), String> {
        let mut held = crate::invariants::lock(&self.0);
        if let Some((root, _lease)) = held.as_ref() {
            return if root == store.root() { Ok(()) } else {
                Err("Locust's engine profile changed. Nothing was started.".into())
            };
        }
        // shared_write's checked lock opener anchors the handle at Store's
        // resolved native folder, and never removes or truncates an existing lock.
        let file = crate::shared_write::open(store, LOCK.strip_suffix(".lock").expect("lock suffix"))
            .map_err(|why| format!("The engine's lock could not be opened: {why}"))?;
        let lease = match file.try_lock() {
            Ok(()) => crate::shared_write::Locked::new(file),
            Err(std::fs::TryLockError::WouldBlock) => return Err(ALREADY_RUNNING.into()),
            Err(why) => return Err(format!("The engine's lock could not be taken: {why}")),
        };
        *held = Some((store.root().to_path_buf(), lease));
        Ok(())
    }
}

/// Long enough for a shutdown to write every turn's ending (`native::shutdown_in_background` allows 8 s).
const REPLY_WAIT: Duration = Duration::from_secs(30);
/// How long the engine keeps a quiet connection open: longer than a client keeps one ([`KEPT_FOR`]), so it is always the
/// client that closes a kept connection, never the engine while a request is on its way.
#[cfg(unix)]
const IDLE_WAIT: Duration = Duration::from_secs(300);

// ---- the wire ---------------------------------------------------------------------------------------------------

fn text(v: &Value, key: &str) -> Option<String> {
    v[key].as_str().map(str::to_owned)
}

fn needed(v: &Value, key: &str) -> Result<String, String> {
    text(v, key).ok_or_else(|| format!("The engine's message has no {key}."))
}

fn teammate_json(t: &Teammate) -> Value {
    json!({"id": t.id, "name": t.name, "role": t.role, "runtime": t.runtime, "model": t.model, "account": t.account, "busy": t.busy,
        "runsIn": t.runs_in, "folder": t.folder})
}

fn teammate_from(v: &Value) -> Result<Teammate, String> {
    Ok(Teammate {
        id: needed(v, "id")?,
        name: needed(v, "name")?,
        role: text(v, "role").unwrap_or_default(),
        runtime: text(v, "runtime"),
        model: text(v, "model"),
        account: text(v, "account"),
        busy: v["busy"].as_bool().unwrap_or(false),
        runs_in: text(v, "runsIn").unwrap_or_default(),
        folder: text(v, "folder"),
    })
}

fn send_json(job: &Send) -> Value {
    json!({"teammate": teammate_json(&job.teammate), "conversation": job.conversation, "prompt": job.prompt,
        "model": job.model, "effort": job.effort})
}

fn send_from(v: &Value) -> Result<Send, String> {
    Ok(Send {
        teammate: teammate_from(&v["teammate"])?,
        conversation: text(v, "conversation"),
        prompt: needed(v, "prompt")?,
        model: text(v, "model"),
        effort: text(v, "effort"),
    })
}

pub(crate) fn origin_json(o: &Origin) -> Value {
    let mut obj = json!({"mode": o.mode.map(Mode::as_str), "folder": o.folder.as_ref().map(|f| f.to_string_lossy()),
        "startedBy": o.started_by, "runtime": o.runtime, "referenceIds": o.reference_ids});
    if o.as_runtime_command {
        obj["asRuntimeCommand"] = json!(true);
    }
    if let Some(from) = &o.named_project_from {
        obj["namedProjectFrom"] = json!(from.to_string_lossy());
    }
    if let Some(issue) = &o.issue { obj["issue"] = issue.to_json(); }
    if let Some(id) = &o.window_send_id {
        obj["windowSendId"] = json!(id);
    }
    if let Some(acc) = &o.account {
        obj["accountOverride"] = json!(acc);
    }
    if !o.include_messages.is_empty() {
        obj["includeMessages"] = json!(o.include_messages);
    }
    if let Some(relay) = &o.relay {
        obj["relay"] = relay.clone();
    }
    if !o.left_out_by_you.is_empty() {
        obj["leftOutByYou"] = json!(o.left_out_by_you);
    }
    if let Some(hist) = &o.room_history {
        obj["roomHistory"] = json!({
            "roomName": hist.room_name,
            "posts": hist.posts.iter().map(|p| json!({
                "text": p.text,
                "to": p.to.iter().map(|r| json!({"teammateId": r.teammate_id, "name": r.name})).collect::<Vec<_>>(),
                "answers": p.answers.iter().map(|a| json!({"teammateId": a.teammate_id, "name": a.name, "text": a.text})).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        });
    }
    if let Some(rewind) = &o.rewind {
        obj["rewind"] = json!({"tip": rewind.tip, "before": rewind.before, "setAside": rewind.set_aside});
    }
    if let Some(slot) = &o.slot {
        obj["slot"] = json!({
            "key": slot.key,
            "cwd": slot.cwd.as_ref().map(|p| p.to_string_lossy()),
            "instructions": slot.instructions,
            "sealed": slot.sealed,
        });
        if let Some(skill) = &slot.skill {
            obj["slot"]["skill"] = skill.to_json();
        }
    }
    obj
}

/// A cloud send is its own operation, never a flag an old engine could
/// overlook on an ordinary Send. Preserve even the uncommon Origin fields.
fn cloud_origin_json(origin: &Origin) -> Value {
    let mut json = origin_json(origin);
    if origin.cloud_queue { json["cloudQueue"] = Value::Bool(true); }
    if let Some(after) = &origin.cloud_after { json["cloudAfter"] = Value::String(after.clone()); }
    if !origin.picked_files.is_empty() { json["pickedFiles"] = json!(origin.picked_files); }
    if origin.allow_cut_off { json["allowCutOff"] = Value::Bool(true); }
    json
}

fn cloud_origin_from(value: &Value) -> Result<Origin, String> {
    let mut origin = origin_from(value)?;
    origin.cloud_queue = value["cloudQueue"] == true;
    if let Some(after) = value.get("cloudAfter") {
        origin.cloud_after = Some(after.as_str().filter(|id| crate::ledger::safe_id(id) && origin.cloud_queue).ok_or("Invalid queued cloud mission")?.to_owned());
    }
    if let Some(files) = value.get("pickedFiles") {
        origin.picked_files = serde_json::from_value(files.clone()).map_err(|_| "Unreadable picked files.")?;
    }
    Ok(origin)
}

fn cloud_send_request(job: &Send, origin: &Origin) -> Value {
    json!({"op":"cloud-send", "kind":"cloud-computer", "job":send_json(job), "origin":cloud_origin_json(origin)})
}

fn cloud_send_answer(answer: Result<Started, crate::cloud_turn_dispatch::CloudDispatchError>) -> Value {
    match answer {
        Ok(started) => json!({"started":{"conversationId":started.conversation_id,"missionId":started.turn,"mode":started.mode}}),
        Err(refusal) => json!({"refused":refusal}),
    }
}

#[cfg(test)]
pub(crate) fn cloud_send_loopback(job: Send, origin: Origin) -> Result<Started, crate::cloud_turn_dispatch::CloudDispatchError> {
    let wire: Value = serde_json::from_slice(&serde_json::to_vec(&cloud_send_request(&job, &origin)).unwrap()).unwrap();
    let response = answer(&InProcess, &wire);
    let result = match response["error"].as_str() {
        Some(error) => Err(error.to_owned()),
        None => Ok(response["ok"].clone()),
    };
    cloud_send_result(result)
}

fn cloud_send_result(answer: Result<Value, String>) -> Result<Started, crate::cloud_turn_dispatch::CloudDispatchError> {
    use crate::cloud_turn_dispatch::CloudDispatchError;
    let uncertain = || CloudDispatchError::AdmissionUncertain {
        message: "Locust's engine did not confirm the cloud start.".into(),
    };
    let value = match answer {
        Ok(value) => value,
        Err(message) if message == "The engine does not know the request cloud-send." =>
            return Err(CloudDispatchError::RuntimeStartFailed { message }),
        Err(_) => return Err(uncertain()),
    };
    if value.get("refused").is_some() && value.get("started").is_some() { return Err(uncertain()); }
    if let Some(refusal) = value.get("refused") {
        return Err(serde_json::from_value(refusal.clone()).unwrap_or_else(|_| uncertain()));
    }
    let started = &value["started"];
    let id = text(started, "conversationId").filter(|id| crate::ledger::safe_id(id)).ok_or_else(uncertain)?;
    let mission = text(started, "missionId").filter(|id| crate::ledger::safe_id(id)).ok_or_else(uncertain)?;
    let mode = text(started, "mode").filter(|mode| Mode::parse(mode).is_some()).ok_or_else(uncertain)?;
    Ok(Started { conversation_id:id, turn:Some(mission), mode })
}

fn room_history_from(v: &Value) -> Option<crate::room_history::RoomHistory> {
    let obj = v.as_object()?;
    let room_name = obj.get("roomName")?.as_str()?.to_owned();
    let posts = obj
        .get("posts")?
        .as_array()?
        .iter()
        .filter_map(|p| {
            let text = p.get("text")?.as_str()?.to_owned();
            let to = p
                .get("to")
                .and_then(|t| t.as_array())
                .into_iter()
                .flatten()
                .filter_map(|r| {
                    Some(crate::room_history::RoomHistoryRecipient {
                        teammate_id: r.get("teammateId")?.as_str()?.to_owned(),
                        name: r.get("name")?.as_str()?.to_owned(),
                    })
                })
                .collect();
            let answers = p
                .get("answers")
                .and_then(|a| a.as_array())
                .into_iter()
                .flatten()
                .filter_map(|a| {
                    Some(crate::room_history::RoomHistoryAnswer {
                        teammate_id: a.get("teammateId")?.as_str()?.to_owned(),
                        name: a.get("name")?.as_str()?.to_owned(),
                        text: a.get("text")?.as_str()?.to_owned(),
                    })
                })
                .collect();
            Some(crate::room_history::RoomHistoryPost { text, to, answers })
        })
        .collect();
    Some(crate::room_history::RoomHistory { room_name, posts })
}

pub(crate) fn origin_from(v: &Value) -> Result<Origin, String> {
    let mode = match text(v, "mode") {
        None => None,
        Some(m) => Some(Mode::parse(&m).ok_or_else(|| format!("The engine does not know the mode {m}."))?),
    };
    let account = v.get("accountOverride").map(|a| a.as_str().map(str::to_owned));
    let include_messages = v["includeMessages"]
        .as_array()
        .map(|arr| arr.iter().filter_map(|i| i.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    let left_out_by_you = crate::carry_on::chosen_leave_out(&v["leftOutByYou"]);
    let rewind = v.get("rewind").filter(|r| r.is_object()).map(|r| crate::native::Rewind {
        tip: r["tip"].as_str().unwrap_or_default().to_owned(),
        before: r["before"].as_str().map(str::to_owned),
        set_aside: r["setAside"].as_array().map(|ids| ids.iter().filter_map(|i| i.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
    });
    let mut slot = v.get("slot").filter(|s| s.is_object()).and_then(|s| {
        Some(crate::native::SlotOrigin {
            key: s.get("key")?.as_str()?.to_owned(),
            cwd: text(s, "cwd").map(PathBuf::from),
            instructions: text(s, "instructions"),
            skill: None,
            sealed: s.get("sealed").and_then(Value::as_bool) == Some(true),
        })
    });
    if let Some(skill) = v["slot"].get("skill") {
        let slot = slot.as_mut().ok_or("Unreadable slot.")?;
        slot.skill = Some(crate::tune::TuneSkill {
            name: needed(skill, "name")?, description: needed(skill, "description")?, body: needed(skill, "body")?,
        });
    }
    Ok(Origin {
        mode,
        folder: text(v, "folder").map(PathBuf::from),
        named_project_from: text(v,"namedProjectFrom").map(PathBuf::from).filter(|p|p.is_absolute()),
        started_by: Some(v["startedBy"].clone()).filter(|b| !b.is_null()),
        window_send_id: text(v, "windowSendId").filter(|id| crate::ledger::safe_id(id)),
        issue: crate::github_issues::StartedIssue::from_json(&v["issue"]),
        runtime: text(v, "runtime"),
        account,
        reference_ids: v["referenceIds"]
            .as_array()
            .map(|ids| ids.iter().filter_map(|i| i.as_str().map(str::to_owned)).collect()),
        slot,
        include_messages,
        relay: v.get("relay").cloned().filter(|r| !r.is_null()),
        left_out_by_you,
        room_history: v.get("roomHistory").and_then(room_history_from),
        rewind,
        allow_cut_off: v["allowCutOff"] == true,
        cloud_queue: false,
        codex_cloud: false,
        cloud_after: None,
        picked_files: Vec::new(),
        as_runtime_command: v["asRuntimeCommand"] == true,
    })
}

fn decision_word(d: &Decision) -> &'static str {
    match d {
        Decision::ApproveOnce => "approve-once",
        Decision::ApproveAlways => "approve-always",
        Decision::Deny => "deny",
    }
}

fn decision_from(word: &str) -> Result<Decision, String> {
    match word {
        "approve-once" => Ok(Decision::ApproveOnce),
        "approve-always" => Ok(Decision::ApproveAlways),
        "deny" => Ok(Decision::Deny),
        other => Err(format!("The engine does not know the answer {other}.")),
    }
}

fn effect_word(e: &RuleEffect) -> &'static str {
    match e {
        RuleEffect::Allow => "allow",
        RuleEffect::Deny => "deny",
    }
}

fn effect_from(word: &str) -> Result<RuleEffect, String> {
    match word {
        "allow" => Ok(RuleEffect::Allow),
        "deny" => Ok(RuleEffect::Deny),
        other => Err(format!("The engine does not know the rule {other}.")),
    }
}

fn kind_from(word: &str) -> Result<Kind, String> {
    [Kind::Command, Kind::FileChange, Kind::Question, Kind::Connector]
        .into_iter()
        .find(|k| k.as_str() == word)
        .ok_or_else(|| format!("The engine does not know the card kind {word}."))
}

fn card_json(c: &Request) -> Value {
    json!({"approvalId": c.approval_id, "missionId": c.mission_id, "runtime": c.runtime, "kind": c.kind.as_str(),
        "summary": c.summary, "detail": c.detail, "cwd": c.cwd, "requestedAt": c.requested_at,
        "alwaysCovers": c.always_covers, "alwaysKey": c.always_key, "dataSentSays": c.data_sent_says,
        "reversibleSays": c.reversible_says, "patch": c.patch.as_ref().map(crate::approval_patch::ToolPatch::to_json),
        "claudeInput": c.claude_input, "skippable": c.skippable, "answerIn": c.answer_in,
        "toolUseId": crate::approval::tool_use_of(&c.approval_id),
        "askedAgain": crate::approval::asked_again_of(&c.approval_id),
        "questions": crate::approval::questions_json(&c.questions)})
}

fn card_from(v: &Value) -> Result<Request, String> {
    Ok(Request {
        approval_id: needed(v, "approvalId")?,
        mission_id: needed(v, "missionId")?,
        runtime: needed(v, "runtime")?,
        kind: kind_from(&needed(v, "kind")?)?,
        summary: text(v, "summary").unwrap_or_default(),
        detail: text(v, "detail").unwrap_or_default(),
        cwd: text(v, "cwd"),
        requested_at: text(v, "requestedAt").unwrap_or_default(),
        always_covers: text(v, "alwaysCovers"),
        always_key: text(v, "alwaysKey"),
        data_sent_says: text(v, "dataSentSays"),
        reversible_says: text(v, "reversibleSays"),
        patch: v.get("patch").and_then(crate::approval_patch::ToolPatch::from_json),
        skippable: v["skippable"] == true, answer_in: text(v, "answerIn"), claude_input: Some(v["claudeInput"].clone()).filter(|i| !i.is_null()),
        questions: crate::approval::questions_of(&json!({"questions": v["questions"]})),
    })
}

fn door_state_json(d: &crate::door::State) -> Value {
    json!({"settings": {"enabled": d.settings.enabled, "ownMode": d.settings.own_mode, "conversations": d.settings.conversations,
        "editorAnswers": d.settings.editor_answers, "editorSeen": d.settings.editor_seen},
        "claudeCommand": d.claude_command, "codexConfig": d.codex_config, "openclawCommand": d.openclaw_command, "message": d.message})
}

fn door_state_from(v: &Value) -> crate::door::State {
    crate::door::State {
        settings: crate::door::Settings {
            enabled: v["settings"]["enabled"].as_bool().unwrap_or(false),
            own_mode: v["settings"]["ownMode"].as_bool().unwrap_or(false),
            conversations: v["settings"]["conversations"].as_bool().unwrap_or(false),
            editor_answers: v["settings"]["editorAnswers"].as_bool().unwrap_or(false),
            editor_seen: v["settings"]["editorSeen"].as_bool().unwrap_or(false),
        },
        claude_command: text(v, "claudeCommand"),
        codex_config: text(v, "codexConfig"),
        openclaw_command: text(v, "openclawCommand"),
        message: text(v, "message"),
    }
}

fn door_change_json(c: DoorChange) -> Value {
    match c {
        DoorChange::Load => json!({"change": "load"}),
        DoorChange::Read => json!({"change": "read"}),
        DoorChange::Enabled(on) => json!({"change": "enabled", "on": on}),
        DoorChange::OwnMode(on) => json!({"change": "own-mode", "on": on}),
        DoorChange::Conversations(on) => json!({"change": "conversations", "on": on}),
        DoorChange::EditorAnswers(on) => json!({"change": "editor-answers", "on": on}),
    }
}

fn door_change_from(v: &Value) -> Result<DoorChange, String> {
    let on = v["on"].as_bool().unwrap_or(false);
    match v["change"].as_str().unwrap_or("") {
        "load" => Ok(DoorChange::Load),
        "read" => Ok(DoorChange::Read),
        "enabled" => Ok(DoorChange::Enabled(on)),
        "own-mode" => Ok(DoorChange::OwnMode(on)),
        "conversations" => Ok(DoorChange::Conversations(on)),
        "editor-answers" => Ok(DoorChange::EditorAnswers(on)),
        other => Err(format!("The engine does not know the door change {other}.")),
    }
}

/// The door for other apps, served by the engine process (E4), over the data folder its turns use. It keeps its own
/// switch, token and tools; none of its tools answers a card, so no app can. One door per data folder, found by that
/// folder: a process serves one folder, and tests that each serve their own never read another's door.
static DOORS: std::sync::Mutex<Vec<&'static crate::door::Door>> = std::sync::Mutex::new(Vec::new());

/// The door of the data folder `door` serves: `door` itself when that folder has none yet, else the one it has.
fn door_of_its_folder(make: impl FnOnce() -> crate::door::Door, dir: &Path) -> &'static crate::door::Door {
    let mut doors = crate::invariants::lock(&DOORS);
    if let Some(held) = doors.iter().find(|d| d.connection_path().parent() == Some(dir)) {
        return held;
    }
    let door: &'static crate::door::Door = Box::leak(Box::new(make()));
    doors.push(door);
    door
}

fn engine_door() -> Result<&'static crate::door::Door, String> {
    let store = crate::native::store().ok_or("The native data folder could not be determined.")?;
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let dir = store.root().to_path_buf();
    Ok(door_of_its_folder(|| crate::door::Door::for_store(store, &exe), &dir))
}

/// The door `--serve-door` opened is this engine's door (LIVE2 #15): a window that joins reads and switches that one,
/// never a second door over the same connection file.
pub(crate) fn adopt_door(door: crate::door::Door) -> &'static crate::door::Door {
    let dir = door.connection_path().parent().map(Path::to_path_buf).unwrap_or_default();
    door_of_its_folder(|| door, &dir)
}

fn change_door(change: DoorChange) -> Result<crate::door::State, String> {
    let door = engine_door()?;
    // An engine that was started again may be given the person's choice before it is told to open its door: the choice is
    // made on what they had saved, not on nothing.
    if !matches!(change, DoorChange::Load | DoorChange::Read) { door.load_once(); }
    Ok(match change {
        DoorChange::Load => door.load(),
        DoorChange::Read => door.state(None),
        DoorChange::Enabled(on) => door.set_enabled(on),
        DoorChange::OwnMode(on) => door.set_own_mode(on),
        DoorChange::Conversations(on) => door.set_conversations(on),
        DoorChange::EditorAnswers(on) => door.set_editor_answers(on),
    })
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_owned)).collect()
}

// ---- the server -------------------------------------------------------------------------------------------------

/// One request, answered by the engine in this process. Errors become `{"error": ...}`.
#[cfg(test)]
pub(crate) fn answer_chat_loopback(request: &Value) -> Value { answer(&crate::engine_api::InProcess, request) }

fn attach_cloud_revision(reads: &mut Value, revision: Option<u64>) {
    if let Some(revision) = revision { reads["cloud_revision"] = json!(revision); }
}

const CODEX_CLOUD_SEND: &str = "codex-cloud-send";

fn answer(engine: &dyn EngineApi, request: &Value) -> Value {
    let result: Result<Value, String> = (|| match request["op"].as_str().unwrap_or("") {
        "send" | "compare-send" | CODEX_CLOUD_SEND => {
            let mut origin=origin_from(&request["origin"])?;
            origin.codex_cloud = request["op"] == CODEX_CLOUD_SEND;
            if request["op"]=="compare-send" && !origin.window_send_id.as_deref().is_some_and(crate::compare::comparison_marker){
                return Err(crate::compare::UNKNOWN_COMPARISON.into());
            }
            let started = engine.send(send_from(&request["job"])?, origin)?;
            Ok(json!({"conversationId": started.conversation_id, "missionId": started.turn, "mode": started.mode}))
        }
        "room-post" => {
            // The internal window sends its profile identity; it is never
            // permission to open a supplied store. The owner uses its own.
            let store=native::store().ok_or("Locust's room profile could not be read.")?;
            if request["root"].as_str()!=store.root().to_str() || request["electron"].as_str()!=store.electron().to_str(){
                return Ok(json!({"kind":"refused","message":"The room profile changed. Open Locust there again."}));
            }
            let room=needed(request,"room")?;let text=needed(request,"text")?;
            let to=match request.get("to"){
                None|Some(Value::Null)=>None,
                Some(Value::Array(rows))=>Some(rows.iter().map(|id| id.as_str().filter(|id|crate::ledger::safe_id(id)).map(str::to_owned)).collect::<Option<Vec<_>>>().ok_or("The room recipients could not be read.")?),
                _=>return Err("The room recipients could not be read.".into()),
            };
            let workspace=match request.get("workspace"){
                None|Some(Value::Null)=>None,
                Some(Value::String(path)) if std::path::Path::new(path).is_absolute()=>Some(std::path::Path::new(path)),
                _=>return Ok(json!({"kind":"refused","message":"The folder choice changed or could not be read. Nothing was posted."})),
            };
            Ok(match engine.room_post(&store,&room,&text,to.as_deref(),workspace){
                Ok(answer)=>json!({"kind":"posted","room":room,"data":answer.owner_json()}),
                Err(why) if why==crate::rooms::POST_UNCONFIRMED=>json!({"kind":"unknown"}),
                Err(why)=>json!({"kind":"refused","message":crate::secrets::redact_secrets(&why)}),
            })
        }
        "panel-run" => engine.run_panel(&needed(request,"mission")?, Path::new(&needed(request,"folder")?),
            &needed(request,"prompt")?, &needed(request,"kind")?).map(Value::from),
        "cloud-send" => {
            if request["kind"] != "cloud-computer" {
                Err("The engine does not know that cloud kind.".into())
            } else {
                Ok(cloud_send_answer(engine.cloud_send(send_from(&request["job"])?, cloud_origin_from(&request["origin"])?)))
            }
        }
        "handoff" => {
            let wire = &request["route"];
            let route = native::live_handoff::Request {
                anchor: needed(wire, "anchor")?, mission: needed(wire, "mission")?, run: needed(wire, "run")?,
                runtime: needed(wire, "runtime")?, mode: needed(wire, "mode")?,
                model: text(wire, "model"), effort: text(wire, "effort"), account: text(wire, "account"),
            };
            let answer = engine.handoff(route)?;
            Ok(json!({"conversationId": answer.started.conversation_id, "missionId": answer.mission, "mode": answer.started.mode}))
        }
        "stop" => engine.stop(&needed(request, "conversation")?).map(Value::from),
        "stop-mission" => engine.stop_mission(&needed(request, "mission")?).map(Value::from),
        "owns" => Ok(Value::from(engine.owns(&needed(request, "conversation")?))),
        "steer" => Ok(Value::from(
            engine
                .steer_message(&needed(request, "mission")?, &needed(request, "text")?, &needed(request, "from")?, &needed(request, "messageId")?)
                .word(),
        )),
        "running" => Ok(json!(engine.running())),
        "quit-running" => engine.quit_running_now().map(|ids|json!(ids)),
        "running-missions" => engine.running_missions_now().map(|ids|json!(ids)),

        "running_checks" => Ok(json!(engine.running_checks())),
        "waiting" => Ok(Value::Array(engine.waiting().iter().map(card_json).collect())),
        "decide" => engine
            .decide(&needed(request, "approvalId")?, decision_from(&needed(request, "decision")?)?, text(request, "reason"))
            .map(|()| Value::Null),
        "decide-phone" => engine.decide_phone(&needed(request, "approvalId")?,
            request["approve"].as_bool().ok_or("Invalid phone approval decision.")?).map(|()| Value::Null),
        "answer" => {
            // Bounded as Electron bounds them: words a person typed, not a file.
            let answers: Vec<(String, Vec<String>)> = request["answers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|pair| {
                    let id = pair[0].as_str()?.to_owned();
                    let given = pair[1].as_array()?.iter().take(64).map(|g| g.as_str().map(|s| s.chars().take(4_000).collect::<String>())).collect::<Option<Vec<_>>>()?;
                    Some((id, given))
                })
                .collect();
            engine.answer(&needed(request, "approvalId")?, answers).map(|()| Value::Null)
        }
        "claude-context" => {
            let breakdown = engine.read_claude_context(&needed(request, "conversation")?);
            Ok(breakdown.as_ref().map_or(Value::Null, crate::claude_context::ClaudeContextBreakdown::wire_value))
        }
        "choose-auto-compact" => {
            let level = crate::auto_compact::Level::from_payload(&request["setting"])
                .ok_or("Invalid auto-compact level.")?;
            engine.choose_auto_compact(&needed(request, "conversation")?, &needed(request, "tip")?,
                &needed(request, "runtime")?, request["window"].as_u64(), level).map(|()| Value::Null)
        }
        "save-rule-and-decide" => engine
            .save_rule_and_decide(&card_from(&request["card"])?, effect_from(&needed(request, "effect")?)?)
            .map(|()| Value::Null),
        "carry" => {
            let also = crate::carry_on::CarryOnAlso {
                cut_off: request["cutOff"] == true,
                message: text(request, "message"),
                account: text(request, "account"),
            };
            let (conversation, folder, mode) = engine.carry_with(
                &needed(request, "mission")?,
                &needed(request, "runtime")?,
                text(request, "model").as_deref(),
                &also,
            )?;
            Ok(json!({"conversation": conversation, "folder": folder, "mode": mode}))
        }
        "shut-down" => {
            engine.shut_down();
            let receipt = engine.shutdown_receipt();
            // The door closes with the engine: its connection file goes, so no app reaches a Locust that is not there.
            let doors: Vec<&'static crate::door::Door> = crate::invariants::lock(&DOORS).clone();
            doors.iter().for_each(|door| door.dispose());
            receipt.map(|()| json!({"shutdown": "complete"}))
        }
        "door" => change_door(door_change_from(&request["door"])?).map(|state| door_state_json(&state)),
        "room-notices" => {
            let list: Vec<Value> = engine
                .room_notices()
                .into_iter()
                .map(|n| json!({"roomId": n.room_id, "roomName": n.room_name, "message": n.message}))
                .collect();
            Ok(Value::Array(list))
        }
        "agent-accounts" => engine.accounts(crate::agent_accounts::wire::decode(request)?)
            .map(crate::agent_accounts::wire::snapshot_json),
        "chat-app" => {
            let (app, change) = crate::chat_host::wire::decode(request)?;
            engine.chat(app, change).map(crate::chat_host::wire::settings_json)
        }
        "alert-event" => {
            let event:crate::phone_alert_owner::Event=serde_json::from_value(request["event"].clone()).map_err(|_|"Unreadable alert event.")?;
            engine.alert_event(event)?;
            Ok(Value::Null)
        }
        "alert-held-since" => {
            let since=request["since"].as_i64().ok_or("Unreadable alert date.")?;
            Ok(json!(engine.alert_held_since(since).iter().map(|r|r.to_json()).collect::<Vec<_>>()))
        }
        "alert-held-since-checked" => {
            let since=request["since"].as_i64().ok_or("Unreadable alert date.")?;
            Ok(json!(engine.alert_held_since_checked(since)?.iter().map(|r|r.to_json()).collect::<Vec<_>>()))
        }
        "phone-alert-retire" => {
            let token=needed(request,"receipt")?;
            engine.phone_alert_retire(&token);
            Ok(Value::Null)
        }
        "phone-alert-receipt" => {
            let token=needed(request,"receipt")?;
            let night=request["nightApprovals"].as_bool().ok_or("Unreadable night approvals.")?;
            Ok(json!(engine.phone_alert_receipt(&token,night)?))
        }
        "record-acp-capabilities" => {
            let runtime = needed(request, "runtime")?;
            let said = request["said"].as_array().filter(|said| said.len() == 6)
                .and_then(|said| said.iter().map(Value::as_bool).collect::<Option<Vec<_>>>())
                .and_then(|said| <[bool; 6]>::try_from(said).ok())
                .ok_or("Unreadable ACP capabilities.")?;
            if !crate::acp_capabilities::SAID_BY.contains(&runtime.as_str()) {
                return Err("This runtime's ACP capabilities are not kept.".into());
            }
            engine.record_acp_capabilities(&runtime, said);
            Ok(Value::Null)
        }
        // Everything a window reads, in one answer (its client's reader asks this twice a second).
        "reads" => {
            if let Some(away) = request["chatAway"].as_bool() { engine.chat_away(away); }
            let (running, live_mission_ids) = engine.running_with_live_missions();
            let (unsaid, carried) = engine.end_attention_state();
            let mut reads = json!({
            "running": running,
            "end_unsaid": unsaid,
            "end_carried": carried,
            "running_checks": engine.running_checks(),
            "mid_turn": engine.taking_mid_turn(),
            "waiting": engine.waiting().iter().map(card_json).collect::<Vec<_>>(),
            "room_notices": notices_json(&engine.room_notices()),
            "watch_conversation_starts": true,
            "chat_changes": engine.chat_changes(),
            "acp_capabilities": engine.acp_capabilities(),
            "start_labels": engine.start_labels(),
            });
            attach_cloud_revision(&mut reads, engine.cloud_revision());
            if let Some(live) = live_mission_ids {
                reads["live_mission_ids"] = json!(live);
            }
            reads["relay_live"] = json!(engine.relay_live_all());
            if let Some(failures) = engine.ledger_failures() {
                reads["ledger_failures"] = json!(failures);
            }
            if request["memoryChanges"] == true {
                reads["memory_changes"] = memory_changes_json(&engine.memory_changes());
            }
            Ok(reads)
        }
        "resume-recorded" => engine.resume_recorded(serde_json::from_value(request["request"].clone()).map_err(|_|"The resume request was rejected.")?),
        "resume-window" => engine.resume_window(serde_json::from_value(request["request"].clone()).map_err(|_|"The resume request was rejected.")?),
        "undo-recorded-turn" => engine.undo_recorded_turn(&needed(request,"run")?),
        "undo-checkpoint" => engine.undo_checkpoint(Path::new(&needed(request, "folder")?), &needed(request, "mission")?),
        "put-back-checkpoint" => engine.put_back_checkpoint(Path::new(&needed(request, "folder")?), &strings(&request["turns"])),
        "ping" => Ok(Value::from("engine")),
        other => Err(format!("The engine does not know the request {other}.")),
    })();
    match result {
        Ok(value) => json!({"ok": value}),
        Err(error) => json!({"error": error}),
    }
}

/// One connection's requests, answered in order until the client closes it, sends an empty line, or is quiet for
/// [`IDLE_WAIT`].
#[cfg(unix)]
fn serve(engine: &dyn EngineApi, stream: UnixStream, root: &Path, id: u64) {
    let _ = stream.set_read_timeout(Some(IDLE_WAIT));
    let Ok(incoming) = stream.try_clone() else { return };
    let mut reader = BufReader::new(incoming);
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
            return;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(request) if request["op"] == WATCH_STARTS => {
                conversation_starts::serve(root, id, stream, &mut reader, request["runEvents"] == true, request["commandEvents"] == true);
                return;
            }
            Ok(request) if request["op"] == "watch-desk-events" => {
                crate::desk_live::serve(root, stream, &mut reader);
                return;
            }
            Ok(request) if request["op"] == "cloud-request" => {
                cloud_wire::serve_unix(engine, &request, stream, reader);
                return;
            }
            Ok(request) => answer(engine, &request),
            Err(_) => json!({"error": "The engine could not read that request."}),
        };
        if request_was(&line, "shut-down") { let _ = stream.set_write_timeout(Some(REPLY_WAIT)); }
        let mut out = &stream;
        let written = out.write_all(format!("{reply}\n").as_bytes());
        // A lost reply is not permission to keep a closing engine resident.
        // A failed/unknown receipt is likewise never a clean process exit.
        if EXIT_ON_SHUTDOWN.load(Ordering::Relaxed) && request_was(&line, "shut-down") {
            std::process::exit(if written.is_ok() && reply["ok"]["shutdown"] == "complete" { 0 } else { 1 });
        }
        if written.is_err() { return; }
    }
}

/// The connections an engine is answering, so a stopped engine closes them: none of them answers after it.
#[cfg(unix)]
type Open = Arc<std::sync::Mutex<std::collections::HashMap<u64, UnixStream>>>;

#[cfg(unix)]
static EXIT_ON_SHUTDOWN: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
fn request_was(line: &str, op: &str) -> bool {
    serde_json::from_str::<Value>(line).ok().is_some_and(|r| r["op"] == op)
}

/// Ask directly for the current list. Treat malformed engine replies like a failed read, not an empty list.
#[cfg(any(unix, test))]
fn read_running(op:&str,call:impl FnOnce(Value)->Result<Value,String>)->Result<Vec<String>,String>{
    serde_json::from_value(call(json!({"op":op}))?)
        .map_err(|_| "Locust's engine gave an answer that could not be read.".into())
}
#[cfg(test)]
fn running_now(call:impl FnOnce(Value)->Result<Value,String>)->Result<Vec<String>,String>{read_running("running",call)}

#[cfg(test)]
#[test]
fn worktree_removal_asks_the_engine_for_current_running_ids_and_requires_a_valid_list() {
    // apps/desktop/src/main/index.ts:9773–9778 asks for a new worktree list before removing.
    assert_eq!(running_now(|request| {
        assert_eq!(request, json!({"op": "running"}));
        Ok(json!(["m_live"]))
    }), Ok(vec!["m_live".into()]));
    assert!(running_now(|_| Ok(json!(null))).is_err());
    assert!(running_now(|_| Ok(json!(["m_live", 0]))).is_err());
    assert_eq!(running_now(|_| Err("Connection lost.".into())), Err("Connection lost.".into()));
}

#[cfg(test)]
#[test]
fn job224_quit_read_must_be_fresh_and_never_fallback_to_an_old_empty_answer(){
    // Same request/response decoder and owner handler as the real bounded
    // socket exchange; no external service or real shutdown.
    let _hook=crate::native::hooks::no_saved_rules();
    assert_eq!(read_running("quit-running",|request|{
        assert_eq!(request,json!({"op":"quit-running"}));
        let reply=answer(&InProcess,&request);
        if let Some(error)=reply["error"].as_str(){Err(error.into())}else{Ok(reply["ok"].clone())}
    }),Ok(vec![]));
    assert!(read_running("quit-running",|_|Ok(json!(null))).is_err());
    assert!(read_running("quit-running",|_|Ok(json!(["fixture",0]))).is_err());
    let old="The engine does not know the request quit-running.";
    assert_eq!(read_running("quit-running",|_|Err(old.into())),Err(old.into()));
    assert_eq!(read_running("quit-running",|_|Err("Connection lost.".into())),Err("Connection lost.".into()));
}

/// A running engine: the lock it holds and the socket it answers on.
#[cfg(unix)]
pub struct Server {
    socket: PathBuf,
    stopping: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    open: Open,
    /// Connections accepted so far: what the tests count to show a resting window opens none.
    #[cfg_attr(not(test), allow(dead_code))]
    accepted: Arc<std::sync::atomic::AtomicUsize>,
    // Held for the server's life: dropping it lets another engine start.
    _lock: crate::shared_write::Locked,
    engine: Arc<dyn EngineApi>,
    chat_startup: Option<std::thread::JoinHandle<()>>,
}

/// Reserve room recovery synchronously before allowing the socket's accept
/// loop to run. The reservation belongs to the worker even before it is
/// scheduled, and is dropped if that worker cannot be started.
#[cfg(unix)]
pub(crate) fn start_owner_worker(
    root: &Path,
    owner: Arc<dyn EngineApi>,
    spawn: impl FnOnce(Box<dyn FnOnce() + std::marker::Send>) -> std::io::Result<std::thread::JoinHandle<()>>,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    let room_startup = crate::rooms::reserve_owner_startup(root);
    let profile = root.to_path_buf();
    spawn(Box::new(move || {
        let _room_startup = room_startup;
        // Only the server which secured the profile's engine lock reaches
        // this startup worker. Fallback windows do not sweep another owner.
        crate::skills::sweep_abandoned_copies(&profile);
        owner.chat_startup();
    }))
}

#[cfg(unix)]
impl Server {
    /// Take the lock in `dir`, bind `engine.sock`, and answer on a thread. Refused while another engine holds the lock.
    pub fn start(dir: &Path) -> Result<Server, String> {
        Self::start_with(dir, Arc::new(InProcess))
    }

    fn start_with(dir: &Path, engine: Arc<dyn EngineApi>) -> Result<Server, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("The engine's folder could not be made: {e}"))?;
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(LOCK))
            .map_err(|e| format!("The engine's lock could not be opened: {e}"))?;
        // flock(LOCK_EX | LOCK_NB) on Unix, LockFileEx on Windows; let go when `lock` closes. Tried for a moment: a
        // program waiting for this engine looks at the lock too (`held`), and has it for as long as that takes.
        let end = std::time::Instant::now() + Duration::from_millis(300);
        while lock.try_lock().is_err() {
            if std::time::Instant::now() >= end {
                return Err(ALREADY_RUNNING.into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let lock = crate::shared_write::Locked::new(lock);
        // A restore asked for at the last Restore and restart is applied here, holding the lock, before the engine reads
        // any store (profile-backup.ts: applied at the next start, before any store is read).
        let _ = crate::profile_backup::apply_pending_restore(dir, env!("CARGO_PKG_VERSION"), chrono::Local::now());
        let socket = dir.join(SOCKET);
        // Holding the lock, any socket file left here is a crashed engine's.
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).map_err(|e| format!("The engine could not listen: {e}"))?;
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("The engine's socket could not be made private: {e}"))?;
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = stopping.clone();
        let open: Open = Arc::default();
        let accepted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (open_for, accepted_for) = (open.clone(), accepted.clone());
        let root = dir.to_path_buf();
        let owner = engine.clone();
        // A bound socket may already have clients waiting. Do not dispatch
        // any until the owner worker has been spawned and its room gate is
        // reserved. This wait is only for thread creation, not for recovery.
        let (accept_ready, accept_wait) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("locust-engine".into())
            .spawn(move || {
                if accept_wait.recv().is_err() { return; }
                for stream in listener.incoming() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(stream) = stream {
                        let id = accepted_for.fetch_add(1, Ordering::Relaxed) as u64;
                        if let Ok(copy) = stream.try_clone() {
                            crate::invariants::lock(&open_for).insert(id, copy);
                        }
                        let (engine, open, root) = (engine.clone(), open_for.clone(), root.clone());
                        let _ = std::thread::Builder::new().name("locust-engine-call".into()).spawn(move || {
                            serve(engine.as_ref(), stream, &root, id);
                            crate::invariants::lock(&open).remove(&id);
                        });
                    } else {
                        // Out of open files, most likely, and it will be for a moment: never as fast as it can fail.
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            })
            .map_err(|e| format!("The engine could not start: {e}"))?;
        // What a run that never ended left in Cursor's own settings is put back by the one program that has runs, before
        // it takes any: a window that opens beside a working engine must not undo a run that is going.
        crate::cursor_config::recover_on_startup(dir);
        // Only after the private socket and sole engine lock are secured. Loading kept
        // chat credentials can wait on the keychain/provider, not the accept loop.
        let chat_startup = match start_owner_worker(dir, owner.clone(), |work| {
            std::thread::Builder::new().name("chat-owner-startup".into()).spawn(work)
        }) {
            Ok(worker) => Some(worker),
            Err(e) => {
                // Nothing was accepted and the unstarted worker released
                // its reservation. The caller can use the normal fallback.
                drop(accept_ready);
                let _ = thread.join();
                let _ = std::fs::remove_file(&socket);
                return Err(format!("The engine's startup worker could not start: {e}"));
            }
        };
        let _ = accept_ready.send(());
        Ok(Server { socket, stopping, thread: Some(thread), open, accepted, _lock: lock,
            engine: owner, chat_startup })
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// Run until the process ends (`locust-native --engine`): until a shut-down has written every ending.
    pub fn run(mut self) {
        EXIT_ON_SHUTDOWN.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(unix)]
impl Drop for Server {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Relaxed);
        // Wake the accept loop so it sees the flag.
        let _ = UnixStream::connect(&self.socket);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // A kept connection would otherwise go on being answered by a server that has stopped.
        for (_, stream) in crate::invariants::lock(&self.open).drain() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        if let Some(root) = self.socket.parent() {
            conversation_starts::close(root);
        }
        let _ = std::fs::remove_file(&self.socket);
        self.engine.chat_shutdown();
        if let Some(worker) = self.chat_startup.take() { let _ = worker.join(); }
    }
}

/// A running engine: unavailable on platforms without private Unix sockets.
#[cfg(not(unix))]
pub struct Server {
    socket: PathBuf,
}

#[cfg(not(unix))]
impl Server {
    pub fn start(_dir: &Path) -> Result<Server, String> {
        Err("Locust's separate engine process is unavailable on this platform.".into())
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    pub fn run(self) {}
}

// ---- the client -------------------------------------------------------------------------------------------------

/// How a client starts the engine again when it finds it gone.
pub type Restart = Arc<dyn Fn() -> Result<(), String> + std::marker::Send + Sync>;

/// After a restart was tried, how long before another may be.
#[cfg(unix)]
const RESTART_PAUSE: Duration = Duration::from_secs(10);
/// A kept connection unused this long is closed rather than used, well inside the engine's [`IDLE_WAIT`].
#[cfg(unix)]
const KEPT_FOR: Duration = Duration::from_secs(60);
/// Connections kept for reads: one for the window's poll, a few more for jobs that read while it does.
#[cfg(unix)]
const KEPT_MAX: usize = 4;

/// One connection to the engine.
#[cfg(unix)]
struct Line {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
    used: std::time::Instant,
}

#[cfg(unix)]
impl Line {
    fn open(stream: UnixStream) -> Result<Line, String> {
        let _ = stream.set_read_timeout(Some(REPLY_WAIT));
        let incoming = stream.try_clone().map_err(|e| format!("The request could not reach Locust's engine: {e}"))?;
        Ok(Line { stream, reader: BufReader::new(incoming), used: std::time::Instant::now() })
    }

    /// One request, one reply. The error says whether the engine may have had the request.
    fn exchange(&mut self, request: &Value) -> Result<Value, String> {
        let mut out = &self.stream;
        out.write_all(format!("{request}\n").as_bytes())
            .map_err(|e| format!("The request could not reach Locust's engine: {e}"))?;
        let mut line = String::new();
        if request["op"] == "handoff" {
            let _ = self.stream.set_read_timeout(Some(native::live_handoff::IPC_WAIT));
        } else if request["op"] == "cloud-send" {
            let _ = self.stream.set_read_timeout(Some(Duration::from_secs(30 * 60)));
        } else if request["op"] == "panel-run" {
            // Up to 240s after admission, plus ordinary turn preparation.
            let _ = self.stream.set_read_timeout(Some(Duration::from_secs(300)));
        }
        self.reader.read_line(&mut line).map_err(|e| format!("Locust's engine did not answer: {e}"))?;
        self.used = std::time::Instant::now();
        serde_json::from_str(&line).map_err(|_| "Locust's engine gave an answer that could not be read.".to_string())
    }
}

/// Requests that only read: asked again after a lost reply, they change nothing.
#[cfg(any(unix, test))]
fn only_reads(request: &Value) -> bool {
    matches!(request["op"].as_str(), Some("ping" | "reads" | "running" | "running_checks" | "waiting" | "owns" | "room-notices"))
}

/// What the window reads many times a second (running turns, their checks, the waiting cards), as the engine last said
/// it, with the answer it came from to tell a change by.
type Reads = crate::engine_api::PresentationReads;

#[cfg(test)]
thread_local! {
    static WHOLE_READ_COPIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
impl Clone for Reads {
    fn clone(&self) -> Self {
        WHOLE_READ_COPIES.with(|n| n.set(n.get() + 1));
        Self {
            running: self.running.clone(), live_mission_ids: self.live_mission_ids.clone(), mid_turn: self.mid_turn.clone(),
            checks: self.checks.clone(), waiting: self.waiting.clone(), chat_changes: self.chat_changes, cloud_revision: self.cloud_revision, fingerprint: self.fingerprint,
            end_attention: self.end_attention.clone(),
            ledger_failures: self.ledger_failures.clone(),
            relay_live: self.relay_live.clone(),
            acp_capabilities: self.acp_capabilities.clone(),
            start_labels: self.start_labels.clone(),
        }
    }
}

#[cfg(test)]
#[path = "engine_cached_fields_tests.rs"]
mod cached_fields_tests;

#[cfg(test)]
#[path = "engine_presentation_tests.rs"]
mod presentation_tests;

/// How often a client's reader asks the engine again: one round trip on the kept connection, slow and cheap.
const READ_EVERY: Duration = Duration::from_millis(500);

fn checks_from(v: &Value) -> Vec<(String, String)> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|pair| {
            let a = pair.as_array()?;
            Some((a.first()?.as_str()?.to_owned(), a.get(1)?.as_str()?.to_owned()))
        })
        .collect()
}

fn notices_from(v: &Value) -> Vec<crate::room_tasks::RoomNotice> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| {
            Some(crate::room_tasks::RoomNotice {
                room_id: n.get("roomId")?.as_str()?.to_owned(),
                room_name: n.get("roomName")?.as_str()?.to_owned(),
                message: n.get("message")?.as_str()?.to_owned(),
            })
        })
        .collect()
}

fn notices_json(notices: &[crate::room_tasks::RoomNotice]) -> Value {
    Value::Array(notices.iter().map(|n| json!({"roomId": n.room_id, "roomName": n.room_name, "message": n.message})).collect())
}

fn memory_changes_json(rows: &[crate::people::MemoryChanged]) -> Value {
    Value::Array(rows.iter().map(|row| json!({"by": row.by, "kept": row.kept, "proposed": row.proposed, "forgotten": row.forgotten, "rewritten": row.rewritten, "proposed_changes": row.proposed_changes, "proposed_forgets": row.proposed_forgets, "proposed_tidy": row.proposed_tidy, "tidy_refused": row.tidy_refused, "about_you_suggested": row.about_you_suggested})).collect())
}

fn memory_changes_from(v: &Value) -> Vec<crate::people::MemoryChanged> {
    v.as_array().into_iter().flatten().filter_map(|row| {
        Some(crate::people::MemoryChanged {
                by: row["by"].as_str()?.to_owned(),
                kept: strings(&row["kept"]),
                proposed: strings(&row["proposed"]),
                forgotten: strings(&row["forgotten"]),
                rewritten: strings(&row["rewritten"]),
                proposed_changes: strings(&row["proposed_changes"]),
                proposed_forgets: strings(&row["proposed_forgets"]),
                proposed_tidy: row["proposed_tidy"].as_u64()?.try_into().ok()?,
                tidy_refused: strings(&row["tidy_refused"]),
                about_you_suggested: strings(&row["about_you_suggested"]),
        })
    }).collect()
}

/// The engine's answer to `reads`: what the window reads, and the room notices it hands over once.
fn decode_reads(v: &Value) -> (Reads, Vec<crate::room_tasks::RoomNotice>) {
    // Told apart by content, not order: a list the engine builds from a map may come back in another order unchanged.
    let sorted = |list: &Value| {
        let mut items: Vec<String> = list.as_array().into_iter().flatten().map(Value::to_string).collect();
        items.sort();
        items
    };
    let mut fingerprint = DefaultHasher::new();
    for field in ["running", "running_checks", "waiting", "end_unsaid", "end_carried"] {
        sorted(&v[field]).hash(&mut fingerprint);
    }
    let chat_changes = v["chat_changes"].as_u64().unwrap_or_default();
    chat_changes.hash(&mut fingerprint);
    let cloud_revision = v["cloud_revision"].as_u64();
    if let Some(cloud_revision) = cloud_revision { cloud_revision.hash(&mut fingerprint); }
    v["end_unsaid"].is_array().hash(&mut fingerprint);
    let acp_capabilities = v["acp_capabilities"].as_object().cloned().unwrap_or_default();
    let mut capability_key: Vec<_> = acp_capabilities.iter().map(|(runtime, said)| (runtime, said.to_string())).collect();
    capability_key.sort();
    capability_key.hash(&mut fingerprint);
    let start_labels: std::collections::BTreeMap<String, String> = v["start_labels"].as_object().into_iter().flatten()
        .filter_map(|(id, label)| {
            let text = label.as_str()?;
            (crate::ledger::safe_id(id) && text.chars().count() <= 200).then(|| (id.clone(), text.to_owned()))
        }).collect();
    start_labels.hash(&mut fingerprint);
    // A missing field or malformed answer is unknown, never an empty list.
    let ledger_failures: Option<std::collections::BTreeMap<String, String>> = v.get("ledger_failures")
        .and_then(|field| serde_json::from_value(field.clone()).ok());
    ledger_failures.hash(&mut fingerprint);
    // An older engine sends none of it.
    let relay_live: crate::native::RelayLiveAll = serde_json::from_value(v["relay_live"].clone()).unwrap_or_default();
    relay_live.hash(&mut fingerprint);
    // An older owner's running list included its stop aliases, not exact
    // named missions. Missing or malformed is unknown, not an empty list.
    let live_mission_ids: Option<Vec<String>> = v.get("live_mission_ids").and_then(Value::as_array)
        .and_then(|ids| ids.iter().map(|id| id.as_str().filter(|id| crate::ledger::safe_id(id)).map(str::to_owned)).collect());
    let mut live_key = live_mission_ids.clone();
    if let Some(ids) = &mut live_key { ids.sort(); }
    live_key.hash(&mut fingerprint);
    let fingerprint = fingerprint.finish();
    let reads = Reads {
        running: strings(&v["running"]), live_mission_ids,
        mid_turn: strings(&v["mid_turn"]),
        checks: checks_from(&v["running_checks"]),
        waiting: v["waiting"].as_array().into_iter().flatten().filter_map(|wire| {
            card_from(wire).ok()
        }).collect(),
        chat_changes, cloud_revision, fingerprint, acp_capabilities, start_labels, ledger_failures, relay_live,
        end_attention: (v["end_unsaid"].is_array() && v["end_carried"].is_array()).then(|| (strings(&v["end_unsaid"]), strings(&v["end_carried"]))),
    };
    (reads, notices_from(&v["room_notices"]))
}

// Display words belong only to accepted engine replies, never a request from
// a window, nor an answer from before the current generation.
fn receive_words(v: &Value, reads: &Reads) {
    for wire in v["waiting"].as_array().into_iter().flatten() {
        if let Some(id) = wire["approvalId"].as_str().filter(|id| reads.waiting.iter().any(|card| card.approval_id == *id)) {
            crate::approval::receive_card_words(id, wire["toolUseId"].as_str(), wire["askedAgain"].as_str());
        }
    }
}

#[cfg(test)]
fn reads_from(v: &Value) -> (Reads, Vec<crate::room_tasks::RoomNotice>) {
    let decoded = decode_reads(v);
    receive_words(v, &decoded.0);
    decoded
}

/// The connection side of a [`Client`], shared with its reader thread.
struct Inner {
    #[cfg(unix)]
    socket: PathBuf,
    shutting: Arc<crate::quit_receipt::QuitReceipt>,
    #[cfg(unix)]
    restart: Option<Restart>,
    #[cfg(unix)]
    last_restart: std::sync::Mutex<Option<std::time::Instant>>,
    restarted: AtomicBool,
    /// The window had the engine open the door for other apps: one started in its place is asked to as well.
    door_opened: AtomicBool,
    /// Connections that answered a read whole, kept for the next. Taken out while used, so a long call never holds up
    /// another caller.
    #[cfg(unix)]
    kept: std::sync::Mutex<Vec<Line>>,
    /// The last reads, kept up to date by the reader thread. None before the first and after anything this client asked
    /// to change, so the next read asks the engine itself.
    reads: std::sync::Mutex<Option<Arc<Reads>>>,
    /// Room notices the engine handed over, until the window takes them.
    notices: std::sync::Mutex<Vec<crate::room_tasks::RoomNotice>>,
    memory_changes: std::sync::Mutex<Vec<crate::people::MemoryChanged>>,
    reader: AtomicBool,
    presenting: AtomicBool,
    /// Set once the window asked the engine to shut down: from then on nothing starts it again and the reader stops.
    shut: AtomicBool,
    /// Counts this client's changes, so a reader's answer asked before one is never kept after it.
    changes: std::sync::atomic::AtomicU64,
    every: Duration,
    /// Who hears a changed answer: the window's wake ([`crate::engine_api::on_change`]) unless a test gave its own.
    wake: std::sync::Mutex<Option<crate::engine_api::Wake>>,
    /// A second connection only for the window: data pushes arrive even between ordinary engine reads.
    #[cfg(unix)]
    conversation_starts: std::sync::Mutex<Option<conversation_starts::Subscription>>,
    observe_starts: AtomicBool,
    // 0: not a window; 1: in front; 2: away. Sent with existing bundled reads.
    chat_away: std::sync::atomic::AtomicU8,
    #[cfg(test)]
    test_address: Option<std::net::SocketAddr>,
}

/// [`EngineApi`] over the socket of an engine in another process. A read (`running`, `owns`, `waiting`, the room
/// notices) never waits on the socket once the first has been answered: a thread keeps the last answers, asking the
/// engine again every half second, and wakes the window when they change. A request that changes something makes the
/// next read ask the engine itself, so what the caller just did shows at once.
pub struct Client {
    inner: Arc<Inner>,
}

impl Client {
    pub fn new(socket: PathBuf) -> Self {
        Client::with(socket, None, READ_EVERY)
    }

    /// A client that starts the engine again when it finds it gone (E5): at most once every ten seconds.
    pub fn restarting(socket: PathBuf, restart: Restart) -> Self {
        Client::with(socket, Some(restart), READ_EVERY)
    }

    fn with(socket: PathBuf, restart: Option<Restart>, every: Duration) -> Self {
        #[cfg(not(unix))]
        let _ = (socket, restart);
        Client {
            inner: Arc::new(Inner {
                #[cfg(unix)]
                socket,
                shutting: Arc::new(crate::quit_receipt::QuitReceipt::new()),
                #[cfg(unix)]
                restart,
                #[cfg(unix)]
                last_restart: std::sync::Mutex::new(None),
                restarted: AtomicBool::new(false),
                door_opened: AtomicBool::new(false),
                #[cfg(unix)]
                kept: std::sync::Mutex::new(Vec::new()),
                reads: std::sync::Mutex::new(None),
                notices: std::sync::Mutex::new(Vec::new()),
                memory_changes: std::sync::Mutex::new(Vec::new()),
                reader: AtomicBool::new(false),
                presenting: AtomicBool::new(false),
                shut: AtomicBool::new(false),
                changes: std::sync::atomic::AtomicU64::new(0),
                every,
                wake: std::sync::Mutex::new(None),
                #[cfg(unix)]
                conversation_starts: std::sync::Mutex::new(None),
                observe_starts: AtomicBool::new(false),
                chat_away: std::sync::atomic::AtomicU8::new(0),
                #[cfg(test)]
                test_address: None,
            }),
        }
    }

    #[cfg(test)]
    pub(crate) fn resting_for_test(socket: PathBuf) -> Self {
        Self::with(socket, None, Duration::from_secs(3600))
    }

    #[cfg(test)]
    pub(crate) fn chat_loopback(address: std::net::SocketAddr) -> Self {
        let mut client = Self::resting_for_test(PathBuf::new());
        Arc::get_mut(&mut client.inner).unwrap().test_address = Some(address);
        client
    }

    #[cfg(test)]
    pub(crate) fn refresh_for_capabilities_test(&self) { self.inner.refresh(); }

    /// Does an engine answer on this socket?
    pub fn answers(&self) -> bool {
        self.inner.call(json!({"op": "ping"})).ok().and_then(|v| v.as_str().map(|s| s == "engine")).unwrap_or(false)
    }

    /// The last reads; the engine's own answer when there are none yet or this client just changed something.
    fn reads(&self) -> Option<Arc<Reads>> {
        if let Some(reads) = crate::invariants::lock(&self.inner.reads).clone() {
            return Some(reads);
        }
        let asked_after = self.inner.changes.load(Ordering::Relaxed);
        let said = self.inner.fetch().ok()?;
        let reads = self.inner.accept_answer(asked_after, &said, self.inner.presenting.load(Ordering::Relaxed));
        self.start_reader(false, said["watch_conversation_starts"] == true);
        Some(reads)
    }

    /// The thread that keeps the reads up to date. It holds the client weakly and ends with it.
    fn start_reader(&self, initial_fetch: bool, announces_starts: bool) {
        if self.inner.reader.swap(true, Ordering::Relaxed) {
            return;
        }
        #[cfg(not(unix))]
        let _ = announces_starts;
        let weak = Arc::downgrade(&self.inner);
        let every = self.inner.every;
        let started = std::thread::Builder::new().name("locust-engine-reads".into()).spawn(move || {
            #[cfg(unix)]
            if announces_starts && let Some(inner) = weak.upgrade() {
                inner.watch_conversation_starts();
            }
            let mut first = initial_fetch;
            loop {
                if !first { std::thread::sleep(every); }
                first = false;
                let Some(inner) = weak.upgrade() else { return };
                if inner.shut.load(Ordering::Relaxed) {
                    return;
                }
                inner.refresh();
            }
        });
        if started.is_err() {
            self.inner.reader.store(false, Ordering::Relaxed);
        }
    }

    /// Something this client asked may have changed what the reads say: the next one asks the engine.
    fn changing<T>(&self, asked: T) -> T {
        let mut reads = crate::invariants::lock(&self.inner.reads);
        self.inner.changes.fetch_add(1, Ordering::Relaxed);
        let unknown = reads.take().is_some();
        drop(reads);
        if unknown && self.inner.presenting.load(Ordering::Relaxed) {
            self.inner.wake_window();
        }
        asked
    }

    fn bounded_running_read(&self, op:&str) -> Result<Vec<String>, String> {
        #[cfg(unix)]
        {
            read_running(op,|request| {
                // A destructive press needs fresh evidence. Do not wait out an
                // engine restart or the ordinary request budget: unknown is a refusal.
                let socket = UnixStream::connect(&self.inner.socket).map_err(|e| e.to_string())?;
                let mut line = Line::open(socket)?;
                const REMOVAL_CHECK_BUDGET: Duration = Duration::from_millis(500);
                line.stream.set_read_timeout(Some(REMOVAL_CHECK_BUDGET)).map_err(|e| e.to_string())?;
                line.stream.set_write_timeout(Some(REMOVAL_CHECK_BUDGET)).map_err(|e| e.to_string())?;
                let reply = line.exchange(&request)?;
                if let Some(error) = reply.get("error").and_then(Value::as_str) {
                    return Err(error.into());
                }
                Ok(reply["ok"].clone())
            })
        }
        #[cfg(not(unix))]
        {
            let _=op;
            Err("Locust's engine is not running.".to_string())
        }
    }
    fn call(&self, request: Value) -> Result<Value, String> {
        self.inner.call(request)
    }
}

impl Inner {
    /// A connection to the engine. When none answers and this client may restart it, start it once and connect again.
    /// That is no retry of a request: a request that found no engine never reached one, so nothing it asked happened.
    #[cfg(unix)]
    fn connect(&self) -> Result<UnixStream, String> {
        if let Ok(stream) = UnixStream::connect(&self.socket) {
            return Ok(stream);
        }
        let gone = || "Locust's engine is not running.".to_string();
        let Some(restart) = &self.restart else { return Err(gone()) };
        // A window that is closing asked the engine to stop: an engine started now would outlive it.
        if self.shut.load(Ordering::Relaxed) {
            return Err(gone());
        }
        {
            let mut last = crate::invariants::lock(&self.last_restart);
            if last.is_some_and(|t| t.elapsed() < RESTART_PAUSE) {
                return Err(gone());
            }
            *last = Some(std::time::Instant::now());
        }
        restart()?;
        let stream = UnixStream::connect(&self.socket).map_err(|_| gone())?;
        self.restarted.store(true, Ordering::Relaxed);
        if self.door_opened.load(Ordering::Relaxed) {
            let socket = self.socket.clone();
            std::thread::spawn(move || {
                let open = json!({"op": "door", "door": door_change_json(DoorChange::Load)});
                let _ = UnixStream::connect(&socket).map_err(|e| e.to_string()).and_then(Line::open).and_then(|mut line| line.exchange(&open));
            });
        }
        Ok(stream)
    }

    /// One request, one reply. A request that changes something goes on a connection of its own and is never retried:
    /// whether a send that failed midway started a turn is for the ledger to say, not for a second attempt to find out.
    fn call(&self, request: Value) -> Result<Value, String> {
        #[cfg(test)]
        if let Some(address) = self.test_address {
            use std::io::{BufRead, Write};
            let mut socket = chat_owner_tests::connect(address).map_err(|e| e.to_string())?;
            writeln!(socket, "{}", request).map_err(|e| e.to_string())?;
            let mut line = String::new();
            std::io::BufReader::new(socket).read_line(&mut line).map_err(|e| e.to_string())?;
            let reply: Value = serde_json::from_str(&line).map_err(|_| "Unreadable engine reply.")?;
            return match reply.get("error").and_then(Value::as_str) {
                Some(error) => Err(error.to_owned()), None => Ok(reply["ok"].clone()),
            };
        }
        #[cfg(unix)]
        {
            let reply = if only_reads(&request) { self.read(&request)? } else { Line::open(self.connect()?)?.exchange(&request)? };
            match reply.get("error").and_then(Value::as_str) {
                Some(error) => Err(error.to_owned()),
                None => Ok(reply["ok"].clone()),
            }
        }
        #[cfg(not(unix))]
        {
            let _ = request;
            Err("Locust's engine is not running.".to_string())
        }
    }

    /// A read, on a kept connection when there is one. A kept connection the engine has closed (it stopped, or was
    /// started again) fails the read, which is asked once more on a new connection.
    #[cfg(unix)]
    fn read(&self, request: &Value) -> Result<Value, String> {
        let kept = {
            let mut kept = crate::invariants::lock(&self.kept);
            kept.retain(|line| line.used.elapsed() < KEPT_FOR);
            kept.pop()
        };
        let (mut line, reply) = match kept.map(|mut line| (line.exchange(request), line)) {
            Some((Ok(reply), line)) => (line, reply),
            _ => {
                let mut line = Line::open(self.connect()?)?;
                let reply = line.exchange(request)?;
                (line, reply)
            }
        };
        line.used = std::time::Instant::now();
        let mut kept = crate::invariants::lock(&self.kept);
        if kept.len() < KEPT_MAX {
            kept.push(line);
        }
        Ok(reply)
    }

    /// Everything the window reads, in one round trip; asked one by one of an engine too old to know `reads`.
    fn fetch(&self) -> Result<Value, String> {
        let mut request = json!({"op": "reads", "memoryChanges": self.observe_starts.load(Ordering::Relaxed)});
        match self.chat_away.load(Ordering::Relaxed) {
            1 => request["chatAway"] = json!(false),
            2 => request["chatAway"] = json!(true),
            _ => {}
        }
        let said = match self.call(request) {
            Err(e) if e.contains("does not know the request reads") => Ok(json!({
                "running": self.call(json!({"op": "running"}))?,
                "running_checks": self.call(json!({"op": "running_checks"}))?,
                "waiting": self.call(json!({"op": "waiting"}))?,
                "room_notices": self.call(json!({"op": "room-notices"}))?,
            })),
            other => other,
        }?;
        if ["running", "running_checks", "waiting"].iter().any(|field| !said[*field].is_array()) {
            return Err("Unreadable engine reads reply.".into());
        }
        Ok(said)
    }

    /// The reader's turn: ask again, keep the answer, and wake the window only if it changed. An engine that is gone
    /// leaves no answers, so the next read asks (and may start the engine again) itself.
    fn refresh(self: &Arc<Self>) {
        let asked_after = self.changes.load(Ordering::Relaxed);
        let Ok(said) = self.fetch() else {
            self.failed_read(asked_after);
            return;
        };
        #[cfg(unix)]
        if said["watch_conversation_starts"] == true {
            // Rejoin a dropped feed during the already-existing reads, without a timer of its own.
            self.watch_conversation_starts();
        }
        self.accept_reads(asked_after, &said);
    }

    #[cfg(unix)]
    fn watch_conversation_starts(self: &Arc<Self>) {
        if !self.observe_starts.load(Ordering::Relaxed) {
            return;
        }
        let mut held = crate::invariants::lock(&self.conversation_starts);
        if held.is_some() || self.shut.load(Ordering::Relaxed) {
            return;
        }
        let Ok(mut stream) = UnixStream::connect(&self.socket) else { return };
        let Ok(keep) = stream.try_clone() else { return };
        let _ = stream.set_write_timeout(Some(REPLY_WAIT));
        if writeln!(stream, "{}", json!({"op": WATCH_STARTS, "runEvents":true, "commandEvents":true})).is_err() {
            return;
        }
        *held = Some(conversation_starts::Subscription(keep));
        let weak = Arc::downgrade(self);
        if std::thread::Builder::new().name("locust-conversation-starts".into()).spawn(move || {
            conversation_starts::read(BufReader::new(stream), || {
                if weak.upgrade().is_some_and(|client| !client.shut.load(Ordering::Relaxed)) {
                    crate::engine_api::conversation_starts_changed();
                }
            }, |notice| {
                let Some(client) = weak.upgrade().filter(|c| !c.shut.load(Ordering::Relaxed)) else { return };
                let Some(root) = client.socket.parent() else { return };
                deliver_run_notice(root, notice);
            });
            if let Some(client) = weak.upgrade() {
                crate::invariants::lock(&client.conversation_starts).take();
            }
        }).is_err() {
            held.take();
        }
    }

    fn wake_window(&self) {
        let wake = crate::invariants::lock(&self.wake).clone();
        match wake {
            Some(wake) => wake(),
            None => crate::engine_api::changed(),
        }
    }

    fn failed_read(&self, asked_after: u64) {
        let unknown = {
            let mut held = crate::invariants::lock(&self.reads);
            self.changes.load(Ordering::Relaxed) == asked_after && held.take().is_some()
        };
        if unknown && self.presenting.load(Ordering::Relaxed) {
            self.wake_window();
        }
    }

    fn accept_reads(&self, asked_after: u64, said: &Value) {
        self.accept_answer(asked_after, said, true);
    }

    fn accept_answer(&self, asked_after: u64, said: &Value, wake_changes: bool) -> Arc<Reads> {
        let (reads, notices) = decode_reads(said);
        let reads = Arc::new(reads);
        // Notices are handed over once by the engine, even in a stale generation.
        let memory = memory_changes_from(&said["memory_changes"]);
        let heard = !notices.is_empty() || !memory.is_empty();
        crate::invariants::lock(&self.memory_changes).extend(memory);
        crate::invariants::lock(&self.notices).extend(notices);
        let changed = {
            let mut held = crate::invariants::lock(&self.reads);
            if self.changes.load(Ordering::Relaxed) != asked_after {
                // Do not replace (or erase) a newer answer with an old one.
                false
            } else {
                let changed = held.as_ref().is_none_or(|was| was.fingerprint != reads.fingerprint
                    || (self.presenting.load(Ordering::Relaxed) && was.mid_turn != reads.mid_turn));
                receive_words(said, &reads);
                *held = Some(Arc::clone(&reads));
                changed
            }
        };
        if (changed && wake_changes) || heard {
            self.wake_window();
        }
        reads
    }

}

#[cfg(any(unix, test))]
fn deliver_run_notice(root: &Path, notice: conversation_starts::RunNotice) {
    match notice {
        conversation_starts::RunNotice::Ready => crate::scout::host::reconcile_at(root),
        conversation_starts::RunNotice::CommandsChanged => crate::runtime_commands::list_changed(),
        conversation_starts::RunNotice::Ended(mission) => crate::scout::host::ended_at(root, &mission),
        conversation_starts::RunNotice::Refused(mission, why) => crate::scout::host::refused_at(root, &mission, &why),
    }
    crate::engine_api::changed();
}

// Linux's isolated builder cannot create AF_UNIX sockets. Its tests use the same notice
// writer/parser/dispatcher over a private loopback stream; the real Server/Client test uses Unix.
#[cfg(test)]
pub(crate) fn scout_notice_stream_for_test(root: &Path, run_events: bool) -> std::io::BufReader<std::net::TcpStream> {
    conversation_starts::tests::test_stream(root, run_events)
}
#[cfg(test)]
pub(crate) fn scout_notice_line_for_test(root: &Path, line: &str) {
    conversation_starts::read(line.as_bytes(), || {}, |notice| deliver_run_notice(root, notice));
}
#[cfg(test)]
pub(crate) fn close_notice_streams_for_test(root: &Path) {
    conversation_starts::close(root);
}

fn handoff_request(route: native::live_handoff::Request) -> Value {
    json!({"op": "handoff", "route": {
        "anchor": route.anchor, "mission": route.mission, "run": route.run,
        "runtime": route.runtime, "mode": route.mode, "model": route.model,
        "effort": route.effort, "account": route.account
    }})
}

fn handoff_response(v: Value) -> Result<native::live_handoff::Accepted, String> {
    Ok(native::live_handoff::Accepted {
        started: Started { conversation_id: needed(&v, "conversationId")?, mode: text(&v, "mode").unwrap_or_default(), turn: text(&v, "missionId") },
        mission: needed(&v, "missionId")?,
    })
}

// Use the same request/reply and host dispatch in a sandbox that cannot open Unix sockets.
#[cfg(test)]
pub(crate) fn local_handoff_request(route: native::live_handoff::Request) -> Result<native::live_handoff::Accepted, String> {
    let request = serde_json::from_slice(&serde_json::to_vec(&handoff_request(route)).unwrap()).unwrap();
    let reply = answer(&InProcess, &request);
    let reply: Value = serde_json::from_slice(&serde_json::to_vec(&reply).unwrap()).unwrap();
    if let Some(error) = text(&reply, "error") { return Err(error); }
    handoff_response(reply["ok"].clone())
}

impl EngineApi for Client {
    fn presentation_snapshot(&self) -> Option<Arc<Reads>> {
        self.inner.presenting.store(true, Ordering::Relaxed);
        let answer = crate::invariants::lock(&self.inner.reads).clone();
        // A cold window starts the same reader that owns later refreshes.
        // Repeated paints while its first reply is held never start a second.
        if !self.inner.shut.load(Ordering::Relaxed) {
            self.start_reader(true, false);
        }
        answer
    }

    fn presentation_room_notices(&self) -> Vec<crate::room_tasks::RoomNotice> {
        // The reader collects notices even from superseded read generations.
        let _ = self.presentation_snapshot();
        std::mem::take(&mut *crate::invariants::lock(&self.inner.notices))
    }

    fn start_label(&self, id: &str) -> Option<String> {
        // The live headline is drawn from the reader's existing answer;
        // painting or clicking a starting row must never open a socket.
        crate::invariants::lock(&self.inner.reads).as_ref()?.start_labels.get(id).cloned()
    }
    fn relay_live_state(&self, mission_ids: &[String]) -> crate::native::RelayLiveState {
        // The reader's last answer: this is asked while the window is drawn, so it never opens a socket.
        crate::invariants::lock(&self.inner.reads).as_ref().map(|r| r.relay_live.of(mission_ids)).unwrap_or_default()
    }
    fn acp_capabilities(&self) -> serde_json::Map<String, Value> {
        crate::invariants::lock(&self.inner.reads).as_ref()
            .map(|r| r.acp_capabilities.clone()).unwrap_or_default()
    }
    fn acp_capability(&self, runtime: &str) -> Option<Value> {
        crate::invariants::lock(&self.inner.reads).as_ref()?.acp_capabilities.get(runtime).cloned()
    }
    fn record_acp_capabilities(&self, runtime: &str, said: [bool; 6]) {
        // A lost reply is not retried, and an older engine's refusal does not
        // become a second local writer. The next existing read sees the fact.
        let _ = self.call(json!({"op":"record-acp-capabilities","runtime":runtime,"said":said}));
    }
    fn watch_conversation_starts(&self) {
        self.inner.observe_starts.store(true, Ordering::Relaxed);
    }

    fn handoff(&self, route: native::live_handoff::Request) -> Result<native::live_handoff::Accepted, String> {
        handoff_response(self.changing(self.call(handoff_request(route)))?)
    }

    fn cloud_send(&self, job: Send, origin: Origin) -> Result<Started, crate::cloud_turn_dispatch::CloudDispatchError> {
        use crate::cloud_turn_dispatch::CloudDispatchError;
        if !crate::cloud_service::enabled() {
            return Err(CloudDispatchError::RuntimeStartFailed { message: crate::cloud_service::OFF_REASON.into() });
        }
        cloud_send_result(self.changing(self.call(cloud_send_request(&job, &origin))))
    }
    fn cloud_request(&self, request: crate::cloud_service::Request) -> Result<crate::cloud_service::Ticket, String> {
        #[cfg(unix)]
        { cloud_wire::ask(self.inner.clone(), request) }
        #[cfg(not(unix))]
        { let _ = request; Err(crate::cloud_service::OFF_REASON.into()) }
    }
    fn send(&self, job: Send, origin: Origin) -> Result<Started, String> {
        // An older owner must refuse by operation name, not ignore the
        // new admission marker and launch an unguarded comparison.
        // An older owner must also refuse a cloud task by name, never run it here.
        let op=if origin.codex_cloud {CODEX_CLOUD_SEND} else if origin.window_send_id.as_deref().is_some_and(crate::compare::comparison_marker){"compare-send"}else{"send"};
        let v = self.changing(self.call(json!({"op":op, "job": send_json(&job), "origin": origin_json(&origin)})))?;
        Ok(Started { conversation_id: needed(&v, "conversationId")?, mode: text(&v, "mode").unwrap_or_default(), turn: text(&v, "missionId") })
    }
    fn room_post(&self,store:&crate::store::Store,room:&str,text:&str,to:Option<&[String]>,workspace:Option<&std::path::Path>)
        ->Result<crate::rooms::RoomPostOutcome,String>{
        // One changing connection with no retry. Even a broken response
        // may follow a committed post. Only an explicit refusal is known.
        let result=self.changing(self.call(json!({"op":"room-post","root":store.root(),
            "electron":store.electron(),"room":room,"text":text,"to":to,"workspace":workspace})));
        let receipt=match result{
            Ok(receipt)=>receipt,
            Err(why) if why=="The engine does not know the request room-post."=>return Err(crate::rooms::POST_UNSUPPORTED.into()),
            Err(_)=>return Err(crate::rooms::POST_UNCONFIRMED.into()),
        };
        match receipt["kind"].as_str(){
            Some("posted") if receipt["room"]==room && receipt["data"]["post"]["text"]==text =>
                crate::rooms::RoomPostOutcome::from_owner_json(&receipt["data"]).ok_or_else(||crate::rooms::POST_UNCONFIRMED.into()),
            Some("refused")=>Err(receipt["message"].as_str().unwrap_or(crate::rooms::POST_UNCONFIRMED).to_owned()),
            _=>Err(crate::rooms::POST_UNCONFIRMED.into()),
        }
    }
    fn run_panel(&self, mission: &str, folder: &Path, prompt: &str, kind: &str) -> Result<String, String> {
        let result = self.changing(self.call(json!({"op":"panel-run","mission":mission,"folder":folder,"prompt":prompt,"kind":kind})));
        match result {
            Ok(value) => value.as_str().map(str::to_owned).ok_or_else(|| "The panel run's answer was not confirmed. Check Locust before asking again.".into()),
            Err(why) if crate::desk_actions::unknown(&why) => Err("The panel run's answer was not confirmed. Check Locust before asking again.".into()),
            Err(why) => Err(why),
        }
    }
    fn stop(&self, conversation: &str) -> Result<String, String> {
        Ok(self.changing(self.call(json!({"op": "stop", "conversation": conversation})))?.as_str().unwrap_or_default().to_owned())
    }
    fn stop_mission(&self, mission: &str) -> Result<String, String> {
        self.changing(self.call(json!({"op": "stop-mission", "mission": mission})))?
            .as_str().map(str::to_owned).ok_or_else(|| "Locust's engine gave an answer that could not be read.".into())
    }
    fn owns(&self, conversation: &str) -> bool {
        self.reads().is_some_and(|r| r.running.iter().any(|id| id == conversation))
    }
    fn steer_message(&self, mission: &str, text: &str, from: &str, message_id: &str) -> crate::mid_turn::Given {
        // A lost answer is not a no: the engine may have given it, so the caller reconciles from the run's record.
        match self.call(json!({"op": "steer", "mission": mission, "text": text, "from": from, "messageId": message_id})) {
            Ok(v) => crate::mid_turn::Given::from_word(v.as_str().unwrap_or("unknown")),
            Err(_) => crate::mid_turn::Given::Unknown,
        }
    }
    fn taking_mid_turn(&self) -> Vec<String> {
        self.reads().map(|r| r.mid_turn.clone()).unwrap_or_default()
    }
    fn running(&self) -> Vec<String> {
        self.reads().map(|r| r.running.clone()).unwrap_or_default()
    }
    fn running_now(&self)->Result<Vec<String>,String>{self.bounded_running_read("running")}
    fn quit_running_now(&self)->Result<Vec<String>,String>{self.bounded_running_read("quit-running")}
    fn running_missions_now(&self)->Result<Vec<String>,String>{
        let answer=self.call(json!({"op":"running-missions"}))?;
        answer.as_array().and_then(|ids|ids.iter().map(|id|id.as_str().filter(|id|crate::ledger::safe_id(id)).map(str::to_owned)).collect())
            .ok_or_else(||"The engine could not say which missions are still running.".into())
    }
    fn running_checks_now(&self)->Result<Vec<(String,String)>,String>{
        let answer=self.call(json!({"op":"running_checks"}))?;
        answer.as_array().and_then(|rows|rows.iter().map(|row|match row.as_array()?.as_slice(){
            [mission,command]=>Some((mission.as_str()?.to_owned(),command.as_str()?.to_owned())),_=>None,
        }).collect()).ok_or_else(||"The engine could not say which checks are still running.".into())
    }
    fn running_checks(&self) -> Vec<(String, String)> {
        self.reads().map(|r| r.checks.clone()).unwrap_or_default()
    }
    fn waiting(&self) -> Vec<Request> {
        self.reads().map(|r| r.waiting.clone()).unwrap_or_default()
    }
    fn decide(&self, approval_id: &str, decision: Decision, reason: Option<String>) -> Result<(), String> {
        self.changing(self.call(json!({"op": "decide", "approvalId": approval_id, "decision": decision_word(&decision), "reason": reason})))
            .map(|_| ())
    }
    fn decide_phone(&self, approval_id: &str, approve: bool) -> Result<(), String> {
        self.changing(self.call(json!({"op":"decide-phone","approvalId":approval_id,"approve":approve}))).map(|_| ())
    }
    fn answer(&self, approval_id: &str, answers: Vec<(String, Vec<String>)>) -> Result<(), String> {
        let answers: Vec<Value> = answers.into_iter().map(|(id, given)| json!([id, given])).collect();
        self.changing(self.call(json!({"op": "answer", "approvalId": approval_id, "answers": answers}))).map(|_| ())
    }
    fn read_claude_context(&self, conversation: &str) -> Option<crate::claude_context::ClaudeContextBreakdown> {
        // This can run an inspection in the engine, so do not retry a lost
        // answer or fall back to the window's own reader.
        let answer = self.call(json!({"op":"claude-context", "conversation":conversation})).ok()?;
        crate::claude_context::ClaudeContextBreakdown::from_wire(&answer)
    }
    fn choose_auto_compact(&self, conversation: &str, tip: &str, runtime: &str,
        window: Option<u64>, level: crate::auto_compact::Level) -> Result<(), String>
    {
        self.changing(self.call(json!({ "op":"choose-auto-compact", "conversation":conversation,
            "tip":tip, "runtime":runtime, "window":window, "setting":crate::auto_compact::snapshot(Some(level)) })))
            .map(|_| ())
    }
    fn save_rule_and_decide(&self, card: &Request, effect: RuleEffect) -> Result<(), String> {
        self.changing(self.call(json!({"op": "save-rule-and-decide", "card": card_json(card), "effect": effect_word(&effect)})))
            .map(|_| ())
    }
    fn carry(&self, mission: &str, runtime: &str, model: Option<&str>) -> Result<(String, Option<String>, String), String> {
        self.carry_with(mission, runtime, model, &crate::carry_on::CarryOnAlso::default())
    }
    fn carry_with(
        &self,
        mission: &str,
        runtime: &str,
        model: Option<&str>,
        also: &crate::carry_on::CarryOnAlso,
    ) -> Result<(String, Option<String>, String), String> {
        let mut req = json!({"op": "carry", "mission": mission, "runtime": runtime, "model": model});
        if also.cut_off {
            req["cutOff"] = json!(true);
        }
        if let Some(m) = &also.message {
            req["message"] = json!(m);
        }
        if let Some(account) = &also.account {
            req["account"] = json!(account);
        }
        let v = self.changing(self.call(req))?;
        Ok((needed(&v, "conversation")?, text(&v, "folder"), text(&v, "mode").unwrap_or_default()))
    }
    fn accounts(&self, change: crate::agent_accounts::Change) -> Result<crate::agent_accounts::Snapshot, String> {
        self.call(crate::agent_accounts::wire::request(change))
            .map_err(|why| if why.contains("does not know the request agent-accounts") {
                crate::agent_accounts::UNSUPPORTED.into()
            } else { why })
            .and_then(|v| crate::agent_accounts::wire::snapshot_from(&v))
    }
    fn account_in_use(&self, _agent: crate::agent_accounts::Agent, _account_id: &str) -> bool {
        // A client cannot safely check and later change locally. Use the engine's account command instead.
        true
    }
    fn chat(&self, app: crate::chat_apps::ChatAppId, change: crate::chat_host::ChatChange)
        -> Result<crate::chat_apps::ChatAppSettings, String> {
        self.call(crate::chat_host::wire::request(app, change))
            .map_err(|why| if why.contains("does not know the request chat-app") {
                crate::chat_host::UNSUPPORTED.into()
            } else { why })
            .and_then(|v| crate::chat_host::wire::settings_from(&v))
    }
    fn chat_changes(&self) -> u64 {
        // A paint/poll never reads a socket here. The existing reader wakes when
        // the bundled revision changes, including when the engine restarts.
        crate::invariants::lock(&self.inner.reads).as_ref().map_or(0, |r| r.chat_changes)
    }
    fn chat_away(&self, away: bool) {
        self.inner.chat_away.store(if away { 2 } else { 1 }, Ordering::Relaxed);
    }
    fn alert_event(&self,event:crate::phone_alert_owner::Event)->Result<(),String>{
        self.call(json!({"op":"alert-event","event":event})).map(|_|())
    }
    fn alert_held_since(&self,since:i64)->Vec<crate::scout::log::ScoutHeldAlert>{
        self.call(json!({"op":"alert-held-since","since":since})).ok().map_or_else(Vec::new,|v|crate::phone_alert_owner::held_from(&v))
    }
    fn alert_held_since_checked(&self,since:i64)->Result<Vec<crate::scout::log::ScoutHeldAlert>,String>{
        let v=self.call(json!({"op":"alert-held-since-checked","since":since}))?;
        let count=v.as_array().ok_or("Scout's held alerts could not be read.")?.len();
        let rows=crate::phone_alert_owner::held_from(&v);
        if rows.len()!=count{return Err("Scout's held alerts could not be read.".into());}
        Ok(rows)
    }
    fn phone_alert_retire(&self,token:&str){
        let _=self.call(json!({"op":"phone-alert-retire","receipt":token}));
    }
    fn phone_alert_receipt(&self,token:&str,night:bool)->Result<Vec<crate::phone_alert_owner::Delivery>,String>{
        // This consumes a queue, not a retryable read.
        self.call(json!({"op":"phone-alert-receipt","receipt":token,"nightApprovals":night})).and_then(|v|
            serde_json::from_value(v).map_err(|_|"Unreadable phone alert receipt.".into()))
    }

    fn shut_down(&self) {
        // on_close and on_quit can both ask. They share the same one-shot
        // request and result, without restarting an engine that's gone away.
        self.inner.shutting.ask("locust-engine-shut-down", || {
            self.inner.shut.store(true, Ordering::Relaxed);
            #[cfg(unix)]
            crate::invariants::lock(&self.inner.conversation_starts).take();
            self.changing(());
            let inner = self.inner.clone();
            move || {
                let answer = inner.call(json!({"op": "shut-down"})).map_err(|why|
                    format!("{} {why}", crate::quit_receipt::MISSING))?;
                if answer["shutdown"] == "complete" { Ok(()) }
                else { Err(crate::quit_receipt::MISSING.into()) }
            }
        });
    }
    fn wait_for_shutdown(&self) {
        if self.inner.shutting.asked() { let _ = self.shutdown_receipt(); }
    }
    fn shutdown_receipt(&self) -> Result<(), String> {
        self.inner.shutting.wait(REPLY_WAIT)
    }
    fn door(&self, change: DoorChange) -> Result<crate::door::State, String> {
        let state = self.call(json!({"op": "door", "door": door_change_json(change)})).map(|v| door_state_from(&v))?;
        if matches!(change, DoorChange::Load) {
            self.inner.door_opened.store(true, Ordering::Relaxed);
        }
        Ok(state)
    }
    fn notice(&self) -> Option<String> {
        self.inner.restarted.swap(false, Ordering::Relaxed).then(|| {
            "Locust's engine had stopped, so it was started again. A turn it was running shows where it stopped.".to_string()
        })
    }
    fn memory_changes(&self) -> Vec<crate::people::MemoryChanged> {
        std::mem::take(&mut *crate::invariants::lock(&self.inner.memory_changes))
    }
    fn may_tell_of_end(&self, mission: &str) -> Option<bool> {
        let reads = self.reads()?;
        let (unsaid, carried) = reads.end_attention.as_ref()?;
        if unsaid.iter().any(|id| id == mission) { return None; }
        Some(!carried.iter().any(|id| id == mission))
    }
    fn resume_recorded(&self,request:native::ResumeRequest)->Result<Value,String>{
        self.changing(self.call(json!({"op":"resume-recorded","request":request})))
    }
    fn resume_window(&self,request:native::ResumeRequest)->Result<Value,String>{
        self.changing(self.call(json!({"op":"resume-window","request":request})))
    }
    fn undo_recorded_turn(&self,run:&str)->Result<Value,String>{
        self.call(json!({"op":"undo-recorded-turn","run":run}))
    }
    fn undo_checkpoint(&self, folder: &Path, mission: &str) -> Result<Value, String> {
        self.call(json!({"op": "undo-checkpoint", "folder": folder, "mission": mission}))
    }
    fn put_back_checkpoint(&self, folder: &Path, turns: &[String]) -> Result<Value, String> {
        self.call(json!({"op": "put-back-checkpoint", "folder": folder, "turns": turns}))
    }
    fn room_notices(&self) -> Vec<crate::room_tasks::RoomNotice> {
        // The first read hands over what the engine holds; after that the reader collects them.
        let _ = self.reads();
        std::mem::take(&mut *crate::invariants::lock(&self.inner.notices))
    }
}

/// The engine for a window, Quick Ask or `--ask` (plan E3): the one answering in `dir`, else a new
/// `<exe> --engine` started there, waited for up to five seconds. Two callers starting at once both end up on the one
/// that won the lock.
#[cfg(unix)]
pub fn join_or_start(dir: &Path, exe: &Path) -> Result<Arc<dyn EngineApi>, String> {
    let (dir_for, exe_for) = (dir.to_path_buf(), exe.to_path_buf());
    let restart: Restart = Arc::new(move || start_engine(&dir_for, &exe_for));
    let client = Client::restarting(dir.join(SOCKET), restart);
    if !joined(&client) {
        start_engine(dir, exe)?;
    }
    Ok(Arc::new(client))
}

/// Whether an engine answers `client`, which starts one itself when none does. One started by joining was not found
/// gone: there is nothing to tell the window.
#[cfg(unix)]
fn joined(client: &Client) -> bool {
    let answered = client.answers();
    client.inner.restarted.store(false, Ordering::Relaxed);
    answered
}

#[cfg(not(unix))]
pub fn join_or_start(_dir: &Path, _exe: &Path) -> Result<Arc<dyn EngineApi>, String> {
    Err("Locust's separate engine process is unavailable on this platform.".into())
}

/// The engine's own output, kept between starts. A full one is put aside first, as the error log is
/// (`diagnostic_log::note_at`), so it stays at one file and the one before it. Only a start does this: a running
/// engine holds the file open.
#[cfg(unix)]
fn engine_log(dir: &Path) -> std::io::Result<std::fs::File> {
    let path = dir.join("engine.log");
    crate::diagnostic_log::roll_when_full(&path);
    std::fs::OpenOptions::new().create(true).append(true).open(path)
}

/// Whether a program has `dir`'s engine lock: an engine still starting (a restore, or a Mac short of memory), or one that
/// does not answer.
#[cfg(unix)]
fn held(dir: &Path) -> bool {
    let Ok(file) = std::fs::OpenOptions::new().write(true).open(dir.join(LOCK)) else { return false };
    match file.try_lock() {
        Ok(()) => { drop(crate::shared_write::Locked::new(file)); false }
        Err(std::fs::TryLockError::WouldBlock) => true,
        Err(_) => false,
    }
}

#[cfg(all(unix, not(test)))]
const STARTS_IN: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(60));
#[cfg(all(unix, test))]
const STARTS_IN: (Duration, Duration) = (Duration::from_millis(100), Duration::from_secs(3));

/// Start `<exe> --engine` in `dir` and wait for it to answer: five seconds, and up to a minute while an engine has the
/// folder's lock, for then it is on its way and nothing else may run turns there.
#[cfg(unix)]
fn start_engine(dir: &Path, exe: &Path) -> Result<(), String> {
    let probe = Client::new(dir.join(SOCKET));
    if probe.answers() {
        return Ok(());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("The engine's folder could not be made: {e}"))?;
    let log = engine_log(dir)
        .map_err(|e| format!("The engine's log could not be opened: {e}"))?;
    let child = std::process::Command::new(exe)
        .arg("--engine")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(log)
        .spawn()
        .map_err(|e| format!("Locust's engine could not be started: {e}"))?;
    // A child that dies writes a line in the diagnostic log (`child-process-gone`); a clean exit writes none.
    crate::diagnostic_log::watch_child(dir.to_path_buf(), "Locust's engine", child);
    await_engine(dir, &probe)
}

#[cfg(unix)]
fn await_engine(dir: &Path, probe: &Client) -> Result<(), String> {
    let began = std::time::Instant::now();
    while began.elapsed() < STARTS_IN.0 || began.elapsed() < STARTS_IN.1 && held(dir) {
        if probe.answers() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err("Locust's engine did not start in time.".into())
}

#[cfg(test)]
#[path = "engine_process_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "engine_approval_wire_tests.rs"]
mod approval_wire_tests;

// Kept engine connections are tested over private Unix sockets.
#[cfg(all(test, unix))]
#[path = "engine_process_kept_tests.rs"]
mod kept_tests;

#[cfg(test)]
#[path = "auto_compact_engine_tests.rs"]
mod auto_compact_tests;

#[cfg(test)]
mod chat_owner_tests {
    use super::*;

    /// The stand-in owner's own connection, kept here so the network list holds only what the app itself opens.
    pub(super) fn connect(address: std::net::SocketAddr) -> std::io::Result<std::net::TcpStream> {
        std::net::TcpStream::connect(address)
    }

    #[test]
    fn the_chat_revision_changes_the_existing_read_fingerprint() {
        let (a, _) = reads_from(&json!({"chat_changes":1}));
        let (b, _) = reads_from(&json!({"chat_changes":2}));
        assert_ne!(a.fingerprint, b.fingerprint, "the existing reader wakes on a changed chat even with no run");
    }

    #[test]
    fn an_older_engine_refuses_chat_settings_without_a_local_owner() {
        use std::io::{BufRead, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&mut socket).read_line(&mut line).unwrap();
            assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["op"], "chat-app");
            writeln!(socket, "{{\"error\":\"The engine does not know the request chat-app.\"}}").unwrap();
        });
        let client = Client::chat_loopback(address);
        assert_eq!(client.chat(crate::chat_apps::ChatAppId::Telegram, crate::chat_host::ChatChange::Read),
            Err(crate::chat_host::UNSUPPORTED.into()));
        worker.join().unwrap();
    }
}

#[cfg(test)]
mod job222_room_owner_wire_tests{
    use super::*;
    #[test]
    fn job222_room_post_wire_lost_reply_is_not_retried(){
        use std::io::{BufRead,Write};
        use crate::rooms::rooms_run_end_tests::{Job222RoomEngine,job222_roster};
        const CHILD:&str="LOCUST_TEST_JOB222_ROOM_OWNER_WIRE";
        const NAME:&str="engine_process::job222_room_owner_wire_tests::job222_room_post_wire_lost_reply_is_not_retried";
        if let Some(root)=std::env::var_os(CHILD){
            let root=std::path::PathBuf::from(root);
            let store=crate::store::Store::new(root.join("native"),root.join("electron")).unwrap();
            let _hooks=native::hooks::install(store.clone(),None);
            job222_roster(&store);
            native::set_open_folder(&store,&root).unwrap();
            let room=crate::room_store::create(&store,"Room",&["tm_unclear".into()]).unwrap();
            let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address=listener.local_addr().unwrap();
            let owner=Job222RoomEngine{store:store.clone(),calls:Default::default()};
            let room_id=room.room_id.clone();
            let worker=std::thread::spawn(move||{
                // Stale chosen project first: the proof crosses the actual
                // wire. Then real admission whose reply is lost, then a
                // wrong profile. No refusal or lost reply may replay a post.
                let (mut socket,_)=listener.accept().unwrap();
                let mut line=String::new();BufReader::new(&mut socket).read_line(&mut line).unwrap();
                let request:Value=serde_json::from_str(&line).unwrap();
                let reply=answer(&owner,&request);
                assert_eq!(reply["ok"]["kind"],"refused");
                writeln!(socket,"{reply}").unwrap();
                drop(socket);
                let (mut socket,_)=listener.accept().unwrap();
                let mut line=String::new();BufReader::new(&mut socket).read_line(&mut line).unwrap();
                let request:Value=serde_json::from_str(&line).unwrap();
                assert_eq!(request["op"],"room-post");
                let reply=answer(&owner,&request);
                assert_eq!(reply["ok"]["kind"],"posted");
                assert_eq!(reply["ok"]["room"],room_id);
                drop(socket);
                let (mut socket,_)=listener.accept().unwrap();
                let mut line=String::new();BufReader::new(&mut socket).read_line(&mut line).unwrap();
                let request:Value=serde_json::from_str(&line).unwrap();
                let reply=answer(&owner,&request);
                writeln!(socket,"{reply}").unwrap();
                owner.calls.into_inner().unwrap()
            });
            let client=Client::chat_loopback(address);
            assert_eq!(client.room_post(&store,&room.room_id,"Wrong folder",None,Some(&root.join("wrong-native"))).unwrap_err(),"The folder choice changed or could not be read. Nothing was posted.");
            assert_eq!(client.room_post(&store,&room.room_id,"One question",None,Some(&root)).unwrap_err(),crate::rooms::POST_UNCONFIRMED);
            let wrong=crate::store::Store::new(root.join("wrong-native"),root.join("wrong-electron")).unwrap();
            assert_eq!(client.room_post(&wrong,&room.room_id,"Second",None,None).unwrap_err(),"The room profile changed. Open Locust there again.");
            assert_eq!(worker.join().unwrap(),vec!["tm_unclear".to_owned()]);
            let posts=crate::room_store::get(&store,&room.room_id).unwrap().unwrap().posts;
            assert_eq!(posts.len(),1);
            assert_eq!(posts[0].starting,["tm_unclear"]);
            return;
        }
        let root=std::env::temp_dir().join(format!("locust-room-wire-{}-{}",std::process::id(),crate::invariants::unique_nanos()));
        for name in ["native","electron","wrong-native","wrong-electron"]{std::fs::create_dir_all(root.join(name)).unwrap();}
        let mut child=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact",NAME,"--test-threads=1","--nocapture"]).env(CHILD,&root).spawn().unwrap();
        let expiry=std::time::Instant::now()+Duration::from_secs(30);
        loop{
            if let Some(status)=child.try_wait().unwrap(){let _=std::fs::remove_dir_all(&root);assert!(status.success());break;}
            if std::time::Instant::now()>=expiry{let _=child.kill();let _=child.wait();let _=std::fs::remove_dir_all(&root);panic!("room owner wire witness did not finish");}
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

// The same local-owner admission used by the Windows window, exercised by
// two real processes on either platform. No engine/provider is launched.
#[cfg(test)]
#[path = "engine_local_owner_tests.rs"]
mod local_owner_tests;
