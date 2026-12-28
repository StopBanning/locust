//! Browser conversation actions, on the desk link's request worker, not on
//! the covered window's composer.  Electron main/index.ts 4377, 7534–7578,
//! 9448 and 9962–10026 (3f8b2e0b2). DeskHost owns access and the active browser.
use super::*;
use locust_core::{desk_host::{DeskHandler, DeskValue}, engine_api::EngineApi, store::Store};
use serde_json::{json, Value};
use std::{collections::HashMap, path::{Path, PathBuf}, sync::{Arc, Mutex}};

pub(super) const CHANNELS: &[&str] = &[
    "teammates:renameMission", "teammates:pinMission", "teammates:settleMission", "teammates:assign",
    "mission:delete", "mission:restore", "mission:trash:list", "mission:carry-on", "app:changelog-seen",
];

#[derive(Clone, PartialEq, Eq)]
struct Profile { root: PathBuf, electron: PathBuf }
impl Profile {
    fn of(store: &Store) -> Self {
        Self { root: store.root().to_owned(), electron: store.electron().to_owned() }
    }
}

enum Changed { Recent, Org(crate::org::OrgState), Seen }
#[derive(Default)]
pub(super) struct Notices {
    changes: Mutex<Vec<(Profile, Changed)>>,
    // Two browser workers cannot put the same native record in and out
    // of the trash simultaneously. This gate does not cover other calls.
    trash: Mutex<()>,
    organization: Mutex<()>,
}
pub(super) type Shared = Arc<Notices>;

struct Answer { value: DeskValue, changed: Option<Changed> }
fn reply(value: Value) -> Answer { Answer { value: DeskValue::Json(value), changed: None } }
fn changed(value: Value) -> Answer { Answer { value: DeskValue::Json(value), changed: Some(Changed::Recent) } }
fn refused(code: &str, words: &str) -> Answer { reply(json!({"ok":false,"error":{"code":code,"message":words}})) }
fn teammate_failure(words: &str) -> Answer { refused("TEAMMATE_REJECTED", words) }
fn said(words: &str) -> Answer { reply(json!({"ok":false,"message":words})) }
fn id(value: &Value) -> Option<&str> { value.as_str().filter(|s| locust_core::ledger::safe_id(s)) }
fn object(args: &[DeskValue]) -> Option<&Value> {
    match args { [DeskValue::Json(v)] if v.is_object() => Some(v), _ => None }
}
fn one_id(args: &[DeskValue]) -> Option<&str> {
    match args { [DeskValue::Json(v)] => id(v), _ => None }
}

/// Only missing files are empty. In particular the organization writer's
/// legacy optional-field defaults must not overwrite a damaged team receipt.
fn checked_team(store: &Store) -> Result<(), String> {
    let Some(file) = locust_core::desk_reads::profile_json(store, "teammates.json")? else { return Ok(()) };
    if file["schemaVersion"] != 1 || !file["teammates"].is_array()
        || ["missionOwners", "missionTitles", "missionSettled", "settings"].iter()
            .any(|key| file.get(*key).is_some_and(|value| !value.is_object()))
        || file.get("missionPins").is_some_and(|value| !value.is_array())
    {
        return Err("The teammates file could not be read.".into());
    }
    Ok(())
}

/// Same org writer used by the sidebar, on a fresh profile under the core
/// team's write gate, not the previous window render's mutable OrgState.
fn organize(store: &Store, channel: &str, args: &[DeskValue]) -> Answer {
    let failing = match channel {
        "teammates:renameMission" => "That conversation could not be renamed.",
        "teammates:pinMission" => "That conversation could not be pinned.",
        _ => "That conversation could not be put away.",
    };
    let Some(request) = object(args) else { return teammate_failure(failing) };
    let Some(mission) = id(&request["missionId"]) else { return teammate_failure(failing) };
    let result = (|| {
        {
            let _gate = locust_core::people::hold_writes_for(store)?;
            checked_team(store)?;
            // Seed a genuinely absent native copy as the ordinary team reader
            // does, so a first rename cannot create an org-only, invalid roster.
            locust_core::people::team_locked(store)?;
        }
        // The change takes the same gate itself and reads the file again under it.
        let mut org = crate::org::load_org(store);
        if org.teammates_org_unreadable { return Err("The teammates file could not be read.".into()); }
        match channel {
            "teammates:renameMission" => {
                let title = match request.get("title") { None | Some(Value::Null) => "", Some(Value::String(title)) => title, _ => return Err(failing.into()) };
                crate::org::rename_mission(store, &mut org, mission, title)
            }
            "teammates:pinMission" => crate::org::pin_mission(store, &mut org, mission, request["pinned"] == true),
            "teammates:settleMission" => {
                let settled = if request["back"] == true { None }
                    else { Some(request["until"].as_str().map(str::to_owned)) };
                crate::org::settle_mission(store, &mut org, mission, settled)
            }
            _ => unreachable!("registered organization action"),
        }?;
        Ok::<_, String>(org)
    })();
    match result {
        Ok(org) => Answer { value: DeskValue::Json(json!({"ok":true,"data":{}})), changed: Some(Changed::Org(org)) },
        Err(why) if channel == "teammates:pinMission" && why.starts_with("At most") =>
            teammate_failure(&format!("{why}.")),
        Err(_) => teammate_failure(failing),
    }
}

/// This computer's checked ledger, never an Electron or a linked directory.
fn native_ledger(store: &Store) -> Result<PathBuf, String> {
    let dir = store.ledger_dir().map_err(|_| "The mission ledger could not be read.")?;
    let named = store.root().join("mission-ledger");
    if dir != named { return Err("The mission ledger could not be read.".into()); }
    checked_kind(&dir, true)?;
    Ok(dir)
}
fn checked_kind(path: &Path, directory: bool) -> Result<bool, String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if if directory { meta.is_dir() } else { meta.is_file() } => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err("The mission ledger could not be read.".into()),
    }
}
fn mission_record(store: &Store, mission: &str) -> Result<Option<locust_core::ledger::Metadata>, String> {
    let filename = format!("{mission}.jsonl");
    for dir in [native_ledger(store)?, store.electron().join("mission-ledger")] {
        checked_kind(&dir, true)?;
        let path = dir.join(&filename);
        if checked_kind(&path, false)? {
            return locust_core::ledger::read_metadata(&path)
                .filter(|m| m.mission_id == mission).map(Some)
                .ok_or_else(|| "That conversation could not be read from the local ledger.".into());
        }
    }
    Ok(None)
}

/// App.tsx:1051–1083 disables assignment of a working conversation.
/// Use the same engine authority and the same checked assignment store as
/// context_menu::assign_conversation, not its cached displayed owner.
fn assign(store: &Store, engine: &dyn EngineApi, args: &[DeskValue]) -> Answer {
    const FAIL: &str = "That mission could not be assigned.";
    let Some(v) = object(args) else { return teammate_failure(FAIL) };
    let (Some(mission), Some(teammate)) = (id(&v["missionId"]), id(&v["teammateId"])) else { return teammate_failure(FAIL) };
    let result = (|| {
        checked_team(store)?;
        mission_record(store, mission)?.ok_or("That conversation is not in the record.")?;
        if engine.running_now()?.iter().any(|m| m == mission) { return Err("That conversation is still running.".into()); }
        locust_core::people::assign_mission(store, teammate, mission)
    })();
    match result { Ok(()) => changed(json!({"ok":true,"data":{}})), Err(_) => teammate_failure(FAIL) }
}

fn checked_trash(store: &Store, dir: &Path) -> Result<PathBuf, String> {
    let trash = dir.join(locust_core::trash::TRASH_DIR);
    if store.check(&trash).map_err(|_| locust_core::trash::ERR_READ)? != trash {
        return Err(locust_core::trash::ERR_READ.into());
    }
    checked_kind(&trash, true)?;
    Ok(trash)
}

/// main/index.ts:9962–9988, mission-history.ts:1017–1038.
/// The same writer as the sidebar: ownership remains until Empty Trash.
/// A source which is already gone must not remove an older trash receipt.
fn delete(store: &Store, engine: &dyn EngineApi, args: &[DeskValue]) -> Answer {
    let missing = || refused("NOT_FOUND", "That mission does not exist.");
    let failed = || refused("INTERNAL_ERROR", "The mission could not be deleted.");
    let Some(mission) = one_id(args) else { return missing() };
    let running = match engine.running_now() { Ok(ids) => ids, Err(_) => return failed() };
    if running.iter().any(|id| id == mission) {
        return refused("LIVE", locust_core::trash::STILL_RUNNING);
    }
    let Ok(dir) = native_ledger(store) else { return failed() };
    let Ok(trash) = checked_trash(store, &dir) else { return failed() };
    let filename = format!("{mission}.jsonl");
    match checked_kind(&dir.join(&filename), false) {
        Ok(true) => {}
        Ok(false) => {
            // The documented Native stand-in: the old Electron folder is
            // read-only even if a browser asks to delete a mission in it.
            return match checked_kind(&store.electron().join("mission-ledger").join(&filename), false) {
                Ok(true) => refused("NOT_FOUND", locust_core::trash::ELECTRON_ONLY),
                Ok(false) => missing(),
                Err(_) => failed(),
            };
        }
        Err(_) => return failed(),
    }
    // A live and a trashed copy with the same name are not permission to
    // destroy the older one. The person can examine them on the computer.
    if checked_kind(&trash.join(&filename), false) != Ok(false) {
        return failed();
    }
    match locust_core::trash::delete_mission(&dir, mission, &running) {
        Ok(true) => {
            locust_core::diagnostic_log::this_session().deleted(store.root(), mission);
            changed(json!({"ok":true}))
        }
        Ok(false) => missing(),
        Err(why) if why == locust_core::trash::STILL_RUNNING => refused("LIVE", &why),
        Err(_) => failed(),
    }
}

fn trash_list(store: &Store) -> Answer {
    let read = (|| {
        let dir = native_ledger(store)?;
        checked_trash(store, &dir)?;
        locust_core::trash::list_trashed_missions(&dir)
    })();
    match read {
        Ok(rows) => {
            let missions: Vec<_> = rows.into_iter().map(|row| {
                let mut v = json!({"missionId":row.mission_id,"deletedAt":row.deleted_at,"bytes":row.bytes});
                if let Some(prompt) = row.prompt { v["prompt"] = json!(locust_core::secrets::redact_secrets(&prompt)); }
                if let Some(at) = row.created_at { v["createdAt"] = json!(at); }
                v
            }).collect();
            reply(json!({"ok":true,"data":{"missions":missions}}))
        }
        Err(_) => refused("STORAGE_UNAVAILABLE", locust_core::trash::ERR_READ),
    }
}

fn restore(store: &Store, args: &[DeskValue]) -> Answer {
    let failed = || refused("INTERNAL_ERROR", locust_core::trash::ERR_RESTORE);
    let Some(mission) = one_id(args) else { return refused("RESTORE_REFUSED", locust_core::trash::ERR_RESTORE) };
    let Ok(dir) = native_ledger(store) else { return failed() };
    let Ok(trash) = checked_trash(store, &dir) else { return failed() };
    let filename = format!("{mission}.jsonl");
    let source = checked_kind(&trash.join(&filename), false);
    let live = checked_kind(&dir.join(&filename), false);
    if source.is_err() || live.is_err() { return failed(); }
    if source != Ok(true) || live != Ok(false) {
        return refused("RESTORE_REFUSED", locust_core::trash::ERR_RESTORE_REFUSED);
    }
    match locust_core::trash::restore_mission(&dir, mission) {
        Ok(true) => {
            locust_core::diagnostic_log::this_session().restored(store.root(), mission);
            changed(json!({"ok":true,"data":{"count":1}}))
        }
        Ok(false) => refused("RESTORE_REFUSED", locust_core::trash::ERR_RESTORE_REFUSED),
        Err(_) => failed(),
    }
}

fn unknown_start(error: &str) -> bool {
    error.starts_with("Locust's engine did not answer:")
        || error.starts_with("The request could not reach Locust's engine:")
        || error == "Locust's engine gave an answer that could not be read."
        || error == "The engine's message has no conversationId."
        || error == "Locust answered with something that isn't JSON."
        || error == crate::engine::DOWN
}

/// shared/carry-on.ts:130–138, main/index.ts:4377–4382. The ordinary
/// engine road owns admission, account/usage checks, and carried-on guard.
fn carry(store: &Store, engine: &dyn EngineApi, args: &[DeskValue]) -> Result<Answer, String> {
    const BAD: &str = "That is not a turn and an agent Locust knows.";
    let [DeskValue::Json(mission), DeskValue::Json(route)] = args else { return Ok(said(BAD)) };
    let Some(mission) = id(mission) else { return Ok(said(BAD)) };
    let Some(runtime) = route["runtime"].as_str().filter(|r| locust_core::route_at_start::is_mission_runtime(r) && *r != "gemini") else {
        return Ok(said(BAD));
    };
    let account = match route.get("account") {
        None => None,
        Some(v) => match v.as_str().filter(|a| locust_core::agent_accounts::is_account_id(a)) {
            Some(a) => Some(a.to_owned()), None => return Ok(said(BAD)),
        },
    };
    let model = route["model"].as_str().filter(|m| !m.is_empty() && m.encode_utf16().count() <= 200 && *m != "account-default");
    checked_team(store)?;
    if mission_record(store, mission)?.is_none() {
        return Ok(said("This conversation is not in the record any more, so it cannot be carried on."));
    }
    let result = engine.carry_with(mission, runtime, model, &locust_core::carry_on::CarryOnAlso { account, ..Default::default() });
    match result {
        Ok((mission, folder, _mode)) => {
            // The accepted id must be named by the actual ledger; a broken
            // receipt is uncertain, never a reason to launch again.
            if !locust_core::ledger::safe_id(&mission) { return Err("Carry on was not confirmed. Check the conversation before trying again.".into()); }
            let path = native_ledger(store).ok().map(|dir| dir.join(format!("{mission}.jsonl")))
                .filter(|path| checked_kind(path, false) == Ok(true));
            let _record = path.as_deref().and_then(locust_core::ledger::read_metadata)
                .filter(|record| record.mission_id == mission)
                .ok_or("Carry on was not confirmed. Check the conversation before trying again.")?;
            let mut answer = json!({"ok":true,"missionId":mission});
            if let Some(folder) = folder { answer["folder"] = json!(folder); }
            Ok(changed(answer))
        }
        Err(why) if unknown_start(&why) => Err("Carry on was not confirmed. Check the conversation before trying again.".into()),
        Err(why) => Ok(said(&locust_core::secrets::redact_secrets(&why))),
    }
}

/// App.tsx's seen notice is one version receipt, not a new changelog read.
fn seen(store: &Store, args: &[DeskValue]) -> Result<Answer, String> {
    if !args.is_empty() { return Err("That call could not be read.".into()); }
    // Match the window's existing writer. Electron's handler deliberately
    // ignores a write failure; it costs one extra banner next start.
    let path = store.root().join("seen-version.json");
    if store.check(&path).map_err(|_| "The saved version could not be read.")? != path {
        return Err("The saved version could not be read.".into());
    }
    if checked_kind(&path, false)? {
        use std::io::Read;
        let mut body = String::new();
        std::fs::File::open(&path).map_err(|_| "The saved version could not be read.")?
            .take(4097).read_to_string(&mut body).map_err(|_| "The saved version could not be read.")?;
        if body.len() > 4096 || !serde_json::from_str::<Value>(&body).ok().is_some_and(|v| v["version"].is_string()) {
            return Err("The saved version could not be read.".into());
        }
    }
    let saved = crate::home_panel::save_seen_version(store, env!("CARGO_PKG_VERSION")).is_ok();
    Ok(Answer { value: DeskValue::Undefined, changed: saved.then_some(Changed::Seen) })
}

fn answer(store: &Store, engine: &dyn EngineApi, channel: &str, args: &[DeskValue]) -> Result<Answer, String> {
    let out = match channel {
        "teammates:renameMission" | "teammates:pinMission" | "teammates:settleMission" => organize(store, channel, args),
        "teammates:assign" => assign(store, engine, args),
        "mission:delete" => delete(store, engine, args),
        "mission:restore" => restore(store, args),
        "mission:trash:list" => trash_list(store),
        "mission:carry-on" => return carry(store, engine, args),
        "app:changelog-seen" => return seen(store, args),
        _ => return Err("Locust on your computer does not know that call.".into()),
    };
    Ok(out)
}

/// A read validates its exact generation through the existing desk scope.
/// A change captures authority once before acting and returns its own
/// receipt to that request, not a refusal if the browser goes elsewhere
/// while the actual checked write is already finishing.
pub(super) fn register(handlers: &mut HashMap<String, DeskHandler>, store: Store,
    desk: crate::desk_reads::Shared, notices: Shared, waker: Option<Waker>) {
    for &channel in CHANNELS {
        let store = store.clone();
        let desk = desk.clone();
        let notices = notices.clone();
        let waker = waker.clone();
        handlers.insert(channel.to_owned(), Arc::new(move |_, args| {
            if channel == "mission:trash:list" {
                return crate::desk_reads::in_scope(&desk, &store, |_,_,_,_| Ok(trash_list(&store).value), channel);
            }
            crate::desk_reads::in_scope(&desk, &store, |_,_,_,_| Ok(()), channel)?;
            #[cfg(test)]
            let stand_in = desk.lock().unwrap_or_else(|e| e.into_inner()).action_engine.clone();
            #[cfg(test)]
            let engine: &dyn EngineApi = match &stand_in { Some(engine) => engine.as_ref(), None => locust_core::engine_api::api() };
            #[cfg(not(test))]
            let engine = locust_core::engine_api::api();
            // Keep publication of organization receipts ordered with each
            // browser write; the poll installs only the three changed fields.
            let _organization = matches!(channel, "teammates:renameMission" | "teammates:pinMission" | "teammates:settleMission")
                .then(|| notices.organization.lock().unwrap_or_else(|e| e.into_inner()));
            let out = if matches!(channel, "mission:delete" | "mission:restore") {
                let _trash = notices.trash.lock().unwrap_or_else(|e| e.into_inner());
                answer(&store, engine, channel, args)?
            } else {
                answer(&store, engine, channel, args)?
            };
            if let Some(change) = out.changed {
                notices.changes.lock().unwrap_or_else(|e| e.into_inner()).push((Profile::of(&store), change));
                if let Some(wake) = &waker { wake(); }
            }
            Ok(out.value)
        }));
    }
}

/// A browser receipt never consumes or replaces the covered window's draft.
/// Reuse the existing list reader; a stale profile receipt cannot land here.
pub(super) fn poll(s: &mut State, notices: &Shared) -> bool {
    let changes = std::mem::take(&mut *notices.changes.lock().unwrap_or_else(|e| e.into_inner()));
    let Some(profile) = s.data.as_ref().map(Profile::of) else { return false };
    let mut recent = false;
    let mut seen = false;
    for (scope, change) in changes.into_iter().filter(|(scope, _)| scope == &profile) {
        let _ = scope;
        match change {
            Changed::Recent => recent = true,
            Changed::Org(org) => {
                s.org.titles = org.titles;
                s.org.pins = org.pins;
                s.org.settled = org.settled;
                s.org.teammates_org_unreadable = false;
                recent = true;
            }
            Changed::Seen => seen = true,
        }
    }
    if recent { crate::refresh_recent(s); }
    if seen { s.home.changelog_marked = true; }
    recent || seen
}
