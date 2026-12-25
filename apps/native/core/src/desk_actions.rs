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
pub const CHANNELS: &[&str] = &[START, STOP, DECIDE];
const NO_WORKSPACE: &str = "Choose the folder your teammates work in first. Locust was opened from its own install folder, and no teammate should work in there.";
const UNKNOWN_START: &str = "Send not confirmed. Check the conversation before sending again.";
const NOT_ACTIVE: &str = "That Codex mission is no longer active.";

fn refused(code: &str, message: &str) -> Value {
    json!({"ok":false,"error":{"code":code,"message":message}})
}
fn unknown(error: &str) -> bool {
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
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).ok().map(real);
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
fn installation(folder: &Path) -> bool {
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
    // Deliberately bounded to an ordinary fresh send. These requests need
    // another host workflow; especially never turn a cloud or earlier turn
    // into a new local stranger merely because the wire can start one.
    if request["cloud"] == true || request["cloudSetUp"] == true {
        return Ok(refused("RUNTIME_START_FAILED", "Send to your cloud computer from Locust on your computer."));
    }
    if ["followUpOf", "rewind", "issue", "scoutCardId", "keepSavedRoute", "leaveOut"].iter().any(|key| supplied(request, key)) {
        return Ok(refused("RUNTIME_START_FAILED", "This kind of message must be sent from Locust on your computer."));
    }
    if named_project(prompt, &folder).is_some() {
        return Ok(refused("RUNTIME_START_FAILED", "This message names another project. Choose that project in Locust on your computer before sending it."));
    }
    if let Some(refusal) = caution_refusal(store, &folder)? { return Ok(refusal) }

    let team = crate::people::team_read_only(store)?;
    let roster = native::parse_roster(&team.to_string())?;
    let teammate_id = text(request, "teammateId");
    if supplied(request, "teammateId") && teammate_id.is_none() {
        return Err("The teammate could not be read.".into());
    }
    let teammate = match teammate_id {
        Some(id) => roster.into_iter().find(|t| t.id == id).ok_or("That teammate is no longer in the team.")?,
        None => native::nobody(None, None),
    };
    // A teammate's existing folder can differ from the currently shown
    // project. Inspect that one too; no name in the packet picks a directory.
    let effective = teammate.folder.as_deref().map(Path::new).filter(|p| p.is_absolute() && p.is_dir())
        .and_then(|p| p.canonicalize().ok()).unwrap_or(folder);
    if installation(&effective) { return Ok(refused("NO_WORKSPACE", NO_WORKSPACE)); }
    if let Some(refusal) = caution_refusal(store, &effective)? { return Ok(refusal) }
    let input = crate::route_at_start::StartRouteInput {
        runtime: text(request,"runtime").map(str::to_owned), model: text(request,"model").map(str::to_owned),
        account: text(request,"account").map(str::to_owned), effort: text(request,"effort").map(str::to_owned),
        model_choice: text(request,"modelChoice").map(str::to_owned), route_override_for: text(request,"routeOverrideFor").map(str::to_owned),
    };
    let saved = crate::route_at_start::saved_route_in(&team, &teammate.id);
    let route = crate::route_at_start::route_at_start(&input, teammate_id.map(|id| (id, saved.as_ref())));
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
    let job = native::Send { teammate, conversation: None, prompt: prompt.to_owned(), model: route.model, effort: route.effort };
    let origin = native::Origin {
        as_runtime_command: true, mode: Some(mode), folder: Some(effective), runtime: Some(route.runtime),
        account: if teammate_id.is_some() && input.route_override_for.as_deref() == teammate_id { Some(route.account) } else { route.account.map(Some) },
        reference_ids: refs, ..Default::default()
    };
    let started = match engine.send(job, origin) {
        Ok(receipt) => receipt,
        Err(error) if unknown(&error) => return Err(unknown_start()),
        Err(error) => return Ok(refused(start_error_code(&error), &error)),
    };
    // The named response is a receipt, not another start. If the record
    // cannot say what was admitted, do not manufacture a normal refusal
    // which would encourage the person to send these same words again.
    start_receipt(store, started).ok_or_else(unknown_start)
}

fn start_error_code(error: &str) -> &'static str {
    if error == native::INVALID_PROMPT { "INVALID_PROMPT" }
    else if error == "A turn is already running in this conversation." || error == native::too_many_live() || native::is_room_teammate_busy_error(error) { "RUN_ALREADY_ACTIVE" }
    else if error.contains("Set by your organization (") { "POLICY_REFUSED" }
    else if error.contains(" has reached this month's limit:") { "SPEND_LIMIT_REACHED" }
    else { "RUNTIME_START_FAILED" }
}

/// Only the new run's admitted record supplies the receipt's actual route,
/// never the browser's requested route. Native's admission writes the same
/// ids as the engine returns (`ledger_write.rs:1167–1195`).
fn start_receipt(store: &Store, started: Started) -> Option<Value> {
    let mission = started.turn.filter(|id| crate::ledger::safe_id(id) && id == &started.conversation_id)?;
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
    Some(json!({"ok":true,"data":data}))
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
