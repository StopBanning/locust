//! A paired browser's ordinary actions (`main/index.ts` 10244, 10991,
//! 3887). DeskHost admits only the active browser and applies desk_access
//! before these handlers. They run on the phone link's worker, not in the
//! covered window's composer: that composer belongs to a different renderer.
//! The engine owns starts, stops, approvals, and all their policy gates.

use crate::{approval::{Decision, Mode}, desk_host::DeskValue, engine::Started,
    engine_api::EngineApi, native, store::Store};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const START: &str = "codex-mission:start";
pub const STOP: &str = "codex-mission:cancel";
pub const DECIDE: &str = "mission-approval:decide";
#[path = "desk_conversation_more.rs"]
mod more;

pub const CHANNELS: &[&str] = &[START, STOP, DECIDE,
    "teammates:tag", "mission:hand-off", "mission:handoff-preview", "side:ask"];
const NO_WORKSPACE: &str = "Choose the folder your teammates work in first. Locust was opened from its own install folder, and no teammate should work in there.";
const UNKNOWN_START: &str = "Send not confirmed. Check the conversation before sending again.";
const NOT_ACTIVE: &str = "That Codex mission is no longer active.";

fn refused(code: &str, message: &str) -> Value {
    json!({"ok":false,"error":{"code":code,"message":message}})
}
pub(crate) fn unknown(error: &str) -> bool {
    error.starts_with("Locust's engine did not answer:")
        || error.starts_with("The request could not reach Locust's engine:")
        || error == "Locust's engine gave an answer that could not be read."
        || error == "The engine's message has no conversationId."
        || error == "Locust answered with something that isn't JSON."
        || error == crate::engine::DOWN
}
fn unknown_start() -> String { UNKNOWN_START.into() }

/// Only a host-provided, chosen workspace may be passed here. A browser must
/// never be able to invent a folder, owner, or runtime authority by supplying
/// the window's State / native Send structure as its call arguments.
pub fn answer(store: &Store, chosen: Option<&Path>, engine: &dyn EngineApi,
    channel: &str, args: &[DeskValue]) -> Result<DeskValue, String> {
    if more::CHANNELS.contains(&channel) {
        return more::answer(store, chosen, engine, channel, args);
    }
    let request = match args {
        [DeskValue::Json(v)] if v.is_object() => v,
        _ => return match channel {
            DECIDE => Ok(DeskValue::Json(json!({"ok":false}))),
            _ => Err("That call could not be read.".into()),
        },
    };
    let value = match channel {
        START => start(store, chosen, engine, request)?,
        STOP => stop(engine, request)?,
        DECIDE => decide(engine, request)?,
        _ => return Err("Locust on your computer does not know that call.".into()),
    };
    Ok(DeskValue::Json(value))
}

/// A saved browser follow-up is addressed only to a recorded local
/// conversation, in a folder the ordinary send road recognizes.
pub fn desk_queue_destination(store:&Store, chosen:&Path, mission:&str)->Result<(),String>{
    more::queue_destination(store,chosen,mission)
}

fn text<'a>(request: &'a Value, key: &str) -> Option<&'a str> {
    request[key].as_str()
}
fn supplied(request: &Value, key: &str) -> bool {
    request.get(key).is_some_and(|value| !value.is_null())
}

/// main/index.ts:10255–76 — a fresh send does not implicitly answer the
/// folder-confirmation card. Read the same durable confirmed names as
/// folder_confirmation.rs:24–65, without writing them from a browser.
fn same_folder(a: &Path, b: &Path) -> bool {
    let a = a.canonicalize().unwrap_or_else(|_| a.to_owned());
    let b = b.canonicalize().unwrap_or_else(|_| b.to_owned());
    if cfg!(windows) {
        a.to_string_lossy().replace('\\', "/").to_lowercase() == b.to_string_lossy().replace('\\', "/").to_lowercase()
    } else { a == b }
}
fn folder_caution(folder: &Path) -> Option<String> {
    let real = |value: String| Path::new(&value).canonicalize().map(|p| p.to_string_lossy().into_owned()).unwrap_or(value);
    let home = crate::home_folder::text().map(real);
    let system = std::env::var("SystemRoot").ok().map(real);
    crate::thread_view::folder_caution(&folder.to_string_lossy(), home.as_deref(), cfg!(windows), system.as_deref())
}
fn confirmed(store: &Store, folder: &Path) -> Result<bool, String> {
    const FILE: &str = "folder-cautions.json";
    let path = store.check(&store.root().join(FILE)).map_err(|_| "The folder's confirmation could not be read.")?;
    let read = |path: &Path| -> std::io::Result<Vec<u8>> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)?.take(1024 * 1024 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > 1024 * 1024 { return Err(std::io::Error::other("The folder's confirmation is too large.")); }
        Ok(bytes)
    };
    let loaded = match read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => read(&store.electron().join(FILE)),
        other => other,
    };
    let bytes = match loaded {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err("The folder's confirmation could not be read.".into()),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| "The folder's confirmation could not be read.")?;
    let kept = value["confirmed"].as_array().ok_or("The folder's confirmation could not be read.")?;
    Ok(kept.iter().filter_map(Value::as_str).map(Path::new).filter(|p| p.is_absolute())
        .any(|p| same_folder(p, folder)))
}
fn caution_refusal(store: &Store, folder: &Path) -> Result<Option<Value>, String> {
    let Some(why) = folder_caution(folder) else { return Ok(None) };
    if confirmed(store, folder)? { return Ok(None) }
    Ok(Some(json!({"ok":false,"error":{"code":"FOLDER_NOT_CONFIRMED",
        "message":format!("Not started: this is {why}."),"folderCaution":why}})))
}
pub(crate) fn installation(folder: &Path) -> bool {
    let install = crate::workspace_launch::startup_install_directory(std::env::current_exe().ok().as_deref());
    crate::workspace_launch::is_inside_directory(&folder.to_string_lossy(), install.as_deref(), cfg!(windows))
        || folder.join("resources").join("app.asar").exists()
}
fn named_project(prompt: &str, chosen: &Path) -> Option<PathBuf> {
    use crate::named_folder::{NamedFolderContext, RealFiles};
    crate::named_folder::project_named_in(prompt, &NamedFolderContext {
        current: chosen, windows: cfg!(windows), files: &RealFiles, same: &same_folder,
        is_no_project: &|p| folder_caution(p).is_some() || installation(p),
    })
}

const BAD_CONVERSATION: &str = "That conversation cannot be continued: its earlier mission is not in the ledger.";
const MOVED_CONVERSATION: &str = "The conversation moved on before this reply could start. Send it again.";
const CLOUD_SEND: &str = "Send to your cloud computer from Locust on your computer.";
const DESKTOP_SEND: &str = "This kind of message must be sent from Locust on your computer.";

pub(crate) fn recorded(store: &Store, id: &str) -> Result<Value, String> {
    Ok(readable_ledger(store,id)?.1.records[0]["metadata"].clone())
}
/// The whole record, for what goes on to write in it: nothing can be added after a line that was cut off.
pub(crate) fn recorded_ledger(store: &Store, id: &str) -> Result<(PathBuf,crate::ledger::Recovered), String> {
    let (path,read)=readable_ledger(store,id)?;
    if !read.issues.is_empty() { return Err(BAD_CONVERSATION.into()); }
    Ok((path,read))
}
/// The record up to a last line a crash cut off, as the window reads it: the folder and the earlier turn are in its
/// first line, whole before any such cut.
fn readable_ledger(store: &Store, id: &str) -> Result<(PathBuf,crate::ledger::Recovered), String> {
    use std::io::ErrorKind;
    if !crate::ledger::safe_id(id) { return Err(BAD_CONVERSATION.into()); }
    // Native wins; only a missing file may fall back. No browser path, no
    // symlink, and no corrupt prefix may supply folder or continuation authority.
    let native = store.check(&store.ledger_dir().map_err(|_| BAD_CONVERSATION)?.join(format!("{id}.jsonl")))
        .map_err(|_| BAD_CONVERSATION)?;
    let electron = store.electron().join("mission-ledger").join(format!("{id}.jsonl"));
    for path in [native, electron] {
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Ok(m) if m.is_file() => {},
            _ => return Err(BAD_CONVERSATION.into()),
        }
        let read = crate::ledger::read_ledger(&path).map_err(|_| BAD_CONVERSATION)?;
        if read.unreadable || read.issues.iter().any(|issue| *issue != crate::ledger::Issue::TruncatedTail) { return Err(BAD_CONVERSATION.into()); }
        read.records.first().and_then(|r| r.get("metadata")).filter(|m| m["missionId"] == id)
            .ok_or(BAD_CONVERSATION)?;
        return Ok((path,read));
    }
    Err(BAD_CONVERSATION.into())
}

fn locally_recorded(store: &Store, id: &str) -> Result<Value, String> {
    let metadata = recorded(store, id)?;
    if metadata["cloudComputer"] == true ||
        crate::cloud_turns::checked_recorded_of(&store.root().join("cloud-turns.json"),
            &store.electron().join("cloud-turns.json"), id)?.is_some()
    { return Err(CLOUD_SEND.into()); }
    Ok(metadata)
}

fn requested_id(request: &Value, key: &str) -> Result<Option<String>, String> {
    if !supplied(request,key) { return Ok(None); }
    text(request,key).filter(|id| crate::ledger::safe_id(id)).map(|id| Some(id.to_owned()))
        .ok_or_else(|| BAD_CONVERSATION.into())
}

struct Earlier {
    anchor: String,
    tip: String,
    metadata: Value,
    before: Option<String>,
    rewind: Option<native::Rewind>,
}

pub(crate) fn conversation_root(store: &Store, tip: &str) -> Result<String,String> {
    let mut seen=std::collections::HashSet::new();
    let mut id=tip.to_owned();
    loop {
        if seen.len() >= 2_000 || !seen.insert(id.clone()) { return Err(BAD_CONVERSATION.into()); }
        let metadata=recorded(store,&id)?;
        match requested_id(&metadata["continuesFrom"],"missionId")? {
            Some(parent)=>id=parent,
            None=>return Ok(id),
        }
    }
}

/// The browser's followUpOf is an address, never permission to look up an
/// arbitrary path. Use the same chain tip as native admission. An edit's
/// setAside is destructive to unread workroom messages; derive its exact
/// ancestor suffix, and refuse a stale or unrelated selection.
fn earlier(store: &Store, request: &Value) -> Result<Option<Earlier>, String> {
    let before = requested_id(request,"followUpOf")?;
    let Some(rewind) = request.get("rewind").filter(|r| !r.is_null()) else {
        let Some(id) = before else { return Ok(None); };
        locally_recorded(store,&id)?;
        let tip = crate::auto_compact::tip(store,&id).ok_or(BAD_CONVERSATION)?;
        let metadata = locally_recorded(store,&tip)?;
        let anchor=conversation_root(store,&tip)?;
        if crate::auto_compact::tip(store,&anchor).as_deref()!=Some(tip.as_str()) {
            return Err(MOVED_CONVERSATION.into());
        }
        return Ok(Some(Earlier { anchor,before:Some(tip.clone()), tip, metadata, rewind:None }));
    };
    let tip = requested_id(rewind,"tip")?.ok_or(BAD_CONVERSATION)?;
    let metadata = locally_recorded(store,&tip)?;
    let mut current = Some(tip.clone());
    let mut aside = Vec::new();
    while current.as_deref() != before.as_deref() {
        let id = current.ok_or(BAD_CONVERSATION)?;
        if aside.len() >= 2_000 || aside.contains(&id) { return Err(BAD_CONVERSATION.into()); }
        let row = locally_recorded(store,&id)?;
        aside.push(id);
        current = requested_id(&row["continuesFrom"],"missionId")?;
    }
    if aside.is_empty() { return Err(BAD_CONVERSATION.into()); }
    let oldest = before.as_ref().or_else(|| aside.last()).ok_or(BAD_CONVERSATION)?;
    let oldest_metadata = locally_recorded(store,oldest)?;
    if oldest_metadata["workspaceId"] != metadata["workspaceId"] {
        return Err("The conversation's folder could not be read.".into());
    }
    if crate::auto_compact::tip(store,oldest).as_deref()!=Some(tip.as_str()) {
        return Err(MOVED_CONVERSATION.into());
    }
    aside.reverse();
    if supplied(rewind,"setAside") && rewind["setAside"] != json!(aside) {
        return Err(BAD_CONVERSATION.into());
    }
    // Electron index.ts:10231 only retires a supplied list, and only
    // when partway through. Missing input must not retire messages.
    if before.is_none() || !supplied(rewind,"setAside") { aside.clear(); }
    let re = native::Rewind { tip: tip.clone(), before: before.clone(), set_aside: aside };
    Ok(Some(Earlier { anchor:tip.clone(),tip, metadata, before, rewind:Some(re) }))
}

fn start(store: &Store, chosen: Option<&Path>, engine: &dyn EngineApi, request: &Value) -> Result<Value, String> {
    let Some(folder) = chosen.filter(|folder| folder.is_absolute()).and_then(|folder| folder.canonicalize().ok())
        .filter(|folder| folder.is_dir() && !installation(folder)) else {
        return Ok(refused("NO_WORKSPACE", NO_WORKSPACE));
    };
    let Some(prompt) = text(request, "prompt").filter(|p| !p.trim().is_empty()) else {
        return Ok(refused("INVALID_PROMPT", "Enter a mission first."));
    };
    if prompt.contains('\0') || prompt.encode_utf16().count() > native::MAX_PROMPT_LENGTH {
        return Ok(refused("INVALID_PROMPT", native::INVALID_PROMPT));
    }
    if request["cloud"] == true || request["cloudSetUp"] == true {
        return Ok(refused("RUNTIME_START_FAILED", CLOUD_SEND));
    }
    if supplied(request,"scoutCardId") {
        return Ok(refused("RUNTIME_START_FAILED", DESKTOP_SEND));
    }
    let earlier = match earlier(store,request) {
        Ok(prior) => prior,
        Err(error) => return Ok(refused("RUNTIME_START_FAILED",&error)),
    };
    let left_out_by_you = crate::carry_on::chosen_leave_out(&request["leaveOut"]);
    if earlier.is_none() && supplied(request,"leaveOut") {
        return Ok(refused("RUNTIME_START_FAILED", DESKTOP_SEND));
    }
    let issue = if supplied(request,"issue") {
        let Some(issue) = crate::github_issues::StartedIssue::from_json(&request["issue"]) else {
            return Ok(refused("RUNTIME_START_FAILED","That issue could not be read."));
        }; Some(issue)
    } else { None };
    if earlier.is_none() {
        if named_project(prompt, &folder).is_some() {
            return Ok(refused("RUNTIME_START_FAILED", "This message names another project. Choose that project in Locust on your computer before sending it."));
        }
        if let Some(refusal) = caution_refusal(store, &folder)? { return Ok(refusal) }
    }

    let team = crate::people::team_read_only(store)?;
    let roster = native::parse_roster(&team.to_string())?;
    let requested = text(request, "teammateId");
    if supplied(request, "teammateId") && requested.is_none() {
        return Err("The teammate could not be read.".into());
    }
    let owners = if earlier.is_some() { Some(crate::people::presentation_owners(store)?.0) } else { None };
    let kept_owner = earlier.as_ref().and_then(|p| owners.as_ref()?.get(&p.tip)).map(String::as_str);
    if earlier.is_some() && requested.is_some() && requested != kept_owner {
        return Ok(refused("RUNTIME_START_FAILED","That conversation belongs to another teammate. Open it again before sending."));
    }
    let teammate_id = if earlier.is_some() { kept_owner } else { requested };
    let teammate = match teammate_id {
        Some(id) => roster.into_iter().find(|t| t.id == id).ok_or("That teammate is no longer in the team.")?,
        None => native::nobody(None, None),
    };
    // A conversation stands in its recorded workspace, irrespective of where
    // the current window stands. A legacy placeholder cannot prove where it
    // ran; never substitute the current project's folder for it.
    let effective = if let Some(p) = &earlier {
        let recorded = p.metadata["workspaceId"].as_str().filter(|w| !w.is_empty() && *w!="native")
            .ok_or("The conversation's folder could not be read.")?;
        let choice = native::run_folder_choice(store,store.electron(),&teammate,Some(folder),Some(recorded))?;
        match choice {
            native::RunFolder::Here(path) => path.canonicalize().map_err(|_| "The conversation's folder could not be read.")?,
            refusal => return Ok(refused("RUNTIME_START_FAILED",&refusal.refusal().unwrap_or_default())),
        }
    } else {
        teammate.folder.as_deref().map(Path::new).filter(|p| p.is_absolute() && p.is_dir())
            .and_then(|p| p.canonicalize().ok()).unwrap_or(folder)
    };
    if installation(&effective) { return Ok(refused("NO_WORKSPACE", NO_WORKSPACE)); }
    if earlier.is_none() && let Some(refusal) = caution_refusal(store, &effective)? { return Ok(refusal) }
    let input = crate::route_at_start::StartRouteInput {
        runtime: text(request,"runtime").map(str::to_owned), model: text(request,"model").map(str::to_owned),
        account: text(request,"account").map(str::to_owned), effort: text(request,"effort").map(str::to_owned),
        model_choice: text(request,"modelChoice").map(str::to_owned), route_override_for: text(request,"routeOverrideFor").map(str::to_owned),
    };
    let saved = crate::route_at_start::saved_route_in(&team, &teammate.id);
    // Native keeps existing saved routes; there is no one-off flag for an
    // owner with no route yet. Do not invent one by changing that owner.
    if request["keepSavedRoute"] == true && saved.is_none() {
        return Ok(refused("RUNTIME_START_FAILED", DESKTOP_SEND));
    }
    let explicit = teammate_id.is_some() && input.route_override_for.as_deref() == teammate_id
        || teammate_id.is_none() && (input.runtime.is_some() || input.model.is_some());
    let (runtime, model, effort, account) = if let Some(p) = earlier.as_ref().filter(|_| !explicit) {
        // An ordinary follow-up lets native re-read its own current route.
        // Rewind is cold, so give it the last recorded route instead of the
        // teammate's unrelated default.
        if p.rewind.is_none() { (None,None,None,None) }
        else {
            let r = native::recorded_turn_route(&p.metadata).ok_or("The conversation's route could not be read.")?;
            (Some(r.runtime),r.model,r.effort,Some(r.account))
        }
    } else {
        let r = crate::route_at_start::route_at_start(&input, teammate_id.map(|id| (id, saved.as_ref())));
        (Some(r.runtime),r.model,r.effort,
            if teammate_id.is_some() && input.route_override_for.as_deref() == teammate_id { Some(r.account) } else { r.account.map(Some) })
    };
    // Electron startMission reads missing/malformed mode as Ask, not the
    // teammate's last Edit/Auto choice. The engine checks the persisted Auto
    // setting, current account and organization policy again at admission.
    let mode = native::requested_mode(text(request, "mode"));
    let refs = match request.get("referenceIds") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_array().ok_or("The reference IDs could not be read.")?.iter()
            .map(|v| v.as_str().filter(|id| crate::ledger::safe_id(id)).map(str::to_owned).ok_or("The reference IDs could not be read."))
            .collect::<Result<Vec<_>,_>>()?),
    };
    let conversation = earlier.as_ref().filter(|p| p.rewind.is_none()).map(|p| p.anchor.clone());
    let previous = earlier.as_ref().and_then(|p| p.before.clone());
    let job = native::Send { teammate, conversation: conversation.clone(), prompt: prompt.to_owned(), model, effort };
    let origin = native::Origin {
        as_runtime_command: true, mode: Some(mode), folder: Some(effective), runtime, account,
        issue, reference_ids: refs, left_out_by_you, rewind: earlier.and_then(|p| p.rewind), ..Default::default()
    };
    let started = match engine.send(job, origin) {
        Ok(receipt) => receipt,
        Err(error) if unknown(&error) => return Err(unknown_start()),
        Err(error) => return Ok(refused(start_error_code(&error), &error)),
    };
    // The named response is a receipt, not another start. If the record
    // cannot say what was admitted, do not manufacture a normal refusal
    // which would encourage the person to send these same words again.
    start_receipt(store, started, conversation.as_deref(), previous.as_deref()).ok_or_else(unknown_start)
}

pub(crate) fn start_error_code(error: &str) -> &'static str {
    if error == native::INVALID_PROMPT { "INVALID_PROMPT" }
    else if error == "A turn is already running in this conversation." || error == native::too_many_live() || native::is_room_teammate_busy_error(error) { "RUN_ALREADY_ACTIVE" }
    else if error.contains("Set by your organization (") { "POLICY_REFUSED" }
    else if error.contains(" has reached this month's limit:") { "SPEND_LIMIT_REACHED" }
    else { "RUNTIME_START_FAILED" }
}

/// Only the new run's admitted record supplies the receipt's actual route,
/// never the browser's requested route. Native's admission writes the same
/// ids as the engine returns (`ledger_write.rs:1167–1195`).
fn start_receipt(store: &Store, started: Started, conversation: Option<&str>, previous: Option<&str>) -> Option<Value> {
    start_receipt_kind(store,started,conversation,previous,false)
}
fn start_receipt_kind(store:&Store,started:Started,conversation:Option<&str>,previous:Option<&str>, explicit_resume:bool)->Option<Value>{
    let mission = started.turn.filter(|id| crate::ledger::safe_id(id))?;
    if started.conversation_id != conversation.unwrap_or(&mission) || previous == Some(mission.as_str()) { return None; }
    let path = store.check(&store.ledger_dir().ok()?.join(format!("{mission}.jsonl"))).ok()?;
    let read = crate::ledger::read_ledger(&path).ok()?;
    if read.unreadable || read.issues.iter().any(|issue| *issue != crate::ledger::Issue::TruncatedTail) { return None; }
    let metadata = read.records.first()?.get("metadata")?;
    let run_id = format!("run_{mission}");
    if metadata["missionId"] != mission || metadata["runId"] != run_id || metadata["mode"] != started.mode { return None; }
    let mode = Mode::parse(&started.mode)?;
    let recorded_sandbox = metadata["sandbox"].as_str()?;
    let runtime = metadata["runtime"].as_str()?;
    let model = metadata["model"].as_str()?;
    let route = metadata["resolvedRouteId"].as_str()?;
    let cli = metadata.get("cliVersion")?.clone();
    if !cli.is_null() && !cli.is_string() { return None; }
    // This field comes from the actual preparation, before the agent runs;
    // rereading the workroom later cannot say whether its earlier read failed.
    let failed = metadata["peerDeliveryFailed"].as_bool()?;
    let received: Vec<&Value> = read.records.iter().filter(|record| record["recordType"] == "mission.peer" && record["link"]["direction"] == "received")
        .map(|record| &record["link"]).collect();
    // A partial last event is ordinary while an agent writes. The count
    // from preparation proves that no earlier received link was lost with
    // that tail. Missing or damaged evidence is an unconfirmed receipt.
    if metadata["receivedPeerCount"].as_u64()? != received.len() as u64 { return None; }
    let mut peers = Vec::new();
    if !received.is_empty() {
        let room = crate::workroom::Workroom::for_store(store).read();
        if !room.issues.is_empty() { return None; }
        for link in received {
            let message = room.messages.iter().find(|m| link["messageId"] == m.message_id && link["peerTeammateId"] == m.from.teammate_id)?;
            peers.push(json!({"messageId":message.message_id,"direction":"received",
                "from":{"teammateId":message.from.teammate_id,"name":message.from.name,"missionId":message.from_mission},
                "to":{"teammateId":message.to.teammate_id,"name":message.to.name},"text":message.text,"at":message.posted_at}));
        }
    }
    let mut data = json!({"runId":run_id,"missionId":mission,"runtime":runtime,"model":model,
        "resolvedRouteId":route,"cliVersion":cli,"sandbox":recorded_sandbox,"mode":mode.as_str(),
        "peerMessages":peers,"peerDeliveryFailed":failed});
    if let Some(account) = metadata["account"].as_str() { data["account"] = json!(account); }
    let link = &metadata["continuesFrom"];
    if link["missionId"].as_str() != previous { return None; }
    if let Some(prior) = previous.filter(|_|!explicit_resume) {
        if link["reason"] == "route-switch" {
            let record = recorded(store,prior).ok()?;
            let mut switched = json!({"missionId":prior,"runtime":record["runtime"].as_str()?,
                "model":record["model"].as_str()?,"unsettledCount":metadata["switchUnsettledCount"].as_u64()?,
                "omittedBriefing":link["leftOut"].as_array().cloned().unwrap_or_default()});
            if let Some(omitted) = link["leftOutByYou"].as_array().filter(|a| !a.is_empty()) { switched["leftOutByYou"] = json!(omitted); }
            data["switchedFrom"] = switched;
        } else if link["reason"] == "follow-up" {
            let mut follows = json!({"missionId":prior});
            if let Some(thread) = link["runtimeThreadId"].as_str() { follows["runtimeThreadId"] = json!(thread); }
            data["followsUp"] = follows;
        } else { return None; }
    }
    Some(json!({"ok":true,"data":data}))
}

/// An explicit Resume includes the complete ordinary start receipt, plus
/// the one checkpoint actually written to the source and named by the
/// successor (codex-mission.ts:3817–3825). It is not an ordinary follow-up
/// or a carry-on response reconstructed from requested options.
pub(crate) fn resume_receipt(store:&Store,started:Started,anchor:&str,source:&str,epoch:u64,switching:bool)->Option<Value>{
    let mission=started.turn.clone()?;
    let mut result=start_receipt_kind(store,started,Some(anchor),Some(source),true)?;
    let actual=recorded(store,&mission).ok()?;
    let link=&actual["continuesFrom"];
    if actual["startedBy"]["kind"]!="resume"||actual["startedBy"]["epoch"]!=epoch||link["checkpointEpoch"]!=epoch{return None;}
    if link["reason"]!=(if switching{"route-switch"}else{"follow-up"}) || link.get("runtimeThreadId").is_some(){return None;}
    let (_,old)=recorded_ledger(store,source).ok()?;
    let checkpoint=old.records.iter().filter_map(|r|r.get("checkpoint")).find(|c|c["epoch"]==epoch)?;
    let safety=checkpoint["resumeSafety"].as_str().filter(|s|matches!(*s,"safe"|"approval-required"))?;
    let count=checkpoint["unsettledActions"].as_array()?.len();
    let omitted=actual["resumeOmittedBriefing"].as_array()?.clone();
    if !omitted.iter().all(Value::is_string){return None;}
    result["data"]["continuesFrom"]=json!({"missionId":source,"checkpointEpoch":epoch});
    result["data"]["resumeSafety"]=json!(safety);
    result["data"]["omittedBriefing"]=json!(omitted);
    result["data"]["unsettledCount"]=json!(count);
    Some(result)
}

fn stop(engine: &dyn EngineApi, request: &Value) -> Result<Value, String> {
    // The exact run, not a conversation alias. A later run may share that
    // alias; ask the engine for one atomic exact-mission stop.
    let Some(run) = text(request, "runId") else { return Ok(refused("RUN_NOT_ACTIVE", NOT_ACTIVE)) };
    let Some(mission) = run.strip_prefix("run_").filter(|m| crate::ledger::safe_id(m)) else {
        return Ok(refused("RUN_NOT_ACTIVE", NOT_ACTIVE));
    };
    match engine.stop_mission(mission) {
        Ok(_) => Ok(json!({"ok":true,"data":{"runId":run,"state":"cancellation-requested"}})),
        Err(error) if unknown(&error) => Err("Stop could not be confirmed. Check whether the run stopped before trying again.".into()),
        Err(error) if error == native::STOP_MISSION_NOT_ACTIVE => Ok(refused("RUN_NOT_ACTIVE", NOT_ACTIVE)),
        Err(error) => Ok(refused("INTERNAL_ERROR", &error)),
    }
}

fn decide(engine: &dyn EngineApi, request: &Value) -> Result<Value, String> {
    let Some(id) = text(request, "approvalId") else { return Ok(json!({"ok":false})) };
    // DeskHost has already refused Always; keep the typed adapter fail-closed
    // as well so a later caller cannot turn a browser answer into a grant.
    if request["decision"] == "approve-always" { return Err(crate::desk::WINDOW_ONLY_SAYS.into()); }
    let result = if let Some(answers) = request.get("answers") {
        let Some(entries) = answers.as_object() else { return Ok(json!({"ok":false})) };
        let mut clean = Vec::new();
        for (question, given) in entries {
            let Some(words) = given.as_array().filter(|parts| parts.iter().all(Value::is_string)) else { return Ok(json!({"ok":false})) };
            clean.push((question.clone(), words.iter().take(64).map(|word| crate::groups::utf16_prefix(word.as_str().unwrap_or_default(), 4_000)).collect()));
        }
        engine.answer(id, clean)
    } else {
        let decision = if request["decision"] == "approve-once" { Decision::ApproveOnce } else { Decision::Deny };
        let reason = if decision == Decision::Deny {
            text(request,"reason").map(|reason| reason.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|reason| !reason.is_empty()).map(|reason| crate::groups::utf16_prefix(&reason, 500))
        } else { None };
        engine.decide(id, decision, reason)
    };
    match result {
        Err(error) if unknown(&error) => Err("The answer could not be confirmed. Check whether that card is still waiting.".into()),
        other => Ok(json!({"ok":other.is_ok()})),
    }
}

#[cfg(test)]
#[path = "desk_actions_tests.rs"]
mod tests;
