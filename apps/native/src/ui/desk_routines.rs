//! The paired browser uses the one routines owner already mounted in the
//! window (Electron main/index.ts:8983–9154; main/routine-io.ts). DeskHost's
//! access and admitted-action gate runs before these handlers. Every file,
//! copy, runner and hook operation remains on the link's call worker.
use super::*;
use locust_core::{
    desk_host::{DeskHandler, DeskValue},
    routine_host::LiveHost,
    routine_io::RoutineIO,
    routine_runner::{Host, RoutineRunner, Update},
    routines, store::Store,
};
use serde_json::{json, Map, Value};
use std::{collections::{HashMap, HashSet}, path::PathBuf, sync::{Arc, Mutex}};

const READ: &[&str] = &["routines:templates", "routines:templatePreview"];
pub(super) const ACT: &[&str] = &["routines:create", "routines:update", "routines:remove", "routines:pause", "routines:run", "routines:settle", "routine:recovery"];
const CHANGED: &str = "The folder or profile changed. Open Locust there again.";
const UNKNOWN: &str = "Locust on your computer has not read that yet.";
const NO_WORKSPACE: &str = "Choose the folder your teammates work in first. Locust was opened from its own install folder, and no teammate should work in there.";

#[derive(Clone)]
struct Owner {
    root: PathBuf,
    electron: PathBuf,
    project: Option<PathBuf>,
    runner: Arc<RoutineRunner>,
    host: Arc<LiveHost>,
    chosen: HashSet<String>,
}

#[derive(Default)]
pub(super) struct View {
    owner: Option<Owner>,
    // The existing bounded preview receipt machinery. This browser can
    // preview shipped templates but cannot import a file or choose a path
    // (those channels stay WINDOW_ONLY). Tokens grant no extra action.
    previews: RoutineIO,
    wake: Option<Waker>,
}
pub(super) type Shared = Arc<Mutex<View>>;

/// The finished window look lends the host it already owns. No new runner
/// or hook reader is created for a browser or for a profile that replaced it.
pub(super) fn publish(s: &State, shared: &Shared, wake: Option<Waker>) {
    let owner = s.data.as_ref().and_then(|store| {
        let engine = s.routines.engine.as_ref()?;
        if engine.host.store().root() != store.root() || engine.host.store().electron() != store.electron() {
            return None;
        }
        Some(Owner {
            root: store.root().to_path_buf(), electron: store.electron().to_path_buf(),
            project: s.home.folder_path.as_deref().filter(|p| !p.is_empty()).map(PathBuf::from),
            runner: engine.runner.clone(), host: engine.host.clone(),
            chosen: s.routines.io.chosen_folders(),
        })
    });
    let mut view = shared.lock().unwrap_or_else(|e| e.into_inner());
    view.owner = owner;
    view.wake = wake;
}

fn envelope(ok: Value) -> DeskValue { DeskValue::Json(json!({"ok":true,"data":ok})) }
fn rejected(message: impl Into<String>) -> DeskValue {
    DeskValue::Json(json!({"ok":false,"error":{"code":"ROUTINE_REJECTED","message":message.into()}}))
}
fn recovery(result: Result<(), String>) -> DeskValue {
    DeskValue::Json(match result {
        Ok(()) => json!({"ok":true}),
        Err(message) => json!({"ok":false,"error":{"message":message}}),
    })
}
fn settle_answer(result: Result<String, String>) -> DeskValue {
    let (ok, message) = match result { Ok(s) => (true, s), Err(s) => (false, s) };
    DeskValue::Json(json!({"ok":ok,"message":message}))
}
fn public_row(row: &Value) -> DeskValue {
    envelope(json!({"routine":locust_core::desk_reads::routine(row)}))
}
fn args_json(args: &[DeskValue]) -> Vec<Value> {
    args.iter().map(|a| match a { DeskValue::Json(v) => v.clone(), _ => Value::Null }).collect()
}

fn templates() -> DeskValue {
    let templates: Vec<_> = locust_core::routine_templates::list_shipped_templates().into_iter().map(|t| {
        let mut row = json!({"id":t.id,"name":t.name,"summary":t.summary,"steps":t.steps,"asks":t.asks});
        if t.chain { row["chain"] = json!(true); }
        row
    }).collect();
    envelope(json!({"templates":templates}))
}

fn preview(shared: &Shared, workspace: Option<&std::path::Path>, args: &[DeskValue]) -> DeskValue {
    let [DeskValue::Json(id)] = args else { return rejected("That template is not one Locust ships."); };
    let Some(id) = id.as_str() else { return rejected("That template is not one Locust ships."); };
    let picked = workspace.map(locust_core::people::workspace_id);
    // The same existing reader Electron uses (connectorReader.names):
    // names only, never probes or connectors' private settings.
    let names = locust_core::connector_reader::shared().names();
    let preview = shared.lock().unwrap_or_else(|e| e.into_inner()).previews.preview_template(id, picked.as_deref(), &names);
    let p = match preview { Ok(p) => p, Err(message) => return rejected(message) };
    let mut out = json!({"token":p.token,"name":p.name,"steps":p.steps,
        "inputs":p.inputs.iter().map(|i|i.to_json()).collect::<Vec<_>>(),
        "handOffRoles":p.hand_off_roles,"handOffChecks":p.hand_off_checks,
        "connectors":p.connectors.iter().map(|c|json!({"name":c.name,"present":c.present})).collect::<Vec<_>>()});
    if let Some(v) = p.hand_off_asks { out["handOffAsks"] = json!(v); }
    if p.changes_files { out["changesFiles"] = json!(true); }
    if let Some(v) = p.hand_off_on_another_agent { out["handOffOnAnotherAgent"] = json!(v); }
    if let Some(v) = p.runtime { out["runtime"] = json!(v); }
    envelope(json!({"preview":out}))
}

fn pick(value: &Value, allowed: &[&str]) -> Value {
    let fields: Map<String, Value> = allowed.iter().filter_map(|&k| value.get(k).map(|v| (k.to_owned(),v.clone()))).collect();
    Value::Object(fields)
}

fn edit(owner: &Owner, store: &Store, request: &Value, create: bool) -> Result<DeskValue, String> {
    // Never copy an arbitrary record, progress, run count, caller workspace
    // or caller-assigned id into the checked writer. These are precisely
    // the create/update keys copied by Electron main/index.ts:9030–9076.
    let mut entry = if create {
        let mut entry = pick(request, &["name","teammateId","steps","learnedFrom","schedule","handOffs","inCopy","untilCheck","inputs"]);
        if !locust_core::people::is_teammate_route(&request["route"]) {
            return Ok(rejected("Routine route is invalid"));
        }
        if request["route"]["mode"] == "auto" { return Ok(rejected(locust_core::desk::WINDOW_ONLY_SAYS)); }
        let learned = request.get("learnedFrom").and_then(Value::as_array);
        if learned.is_none() { return Ok(rejected("Routine provenance is invalid")); }
        entry["route"] = pick(&request["route"], &["runtime","model","mode","effort"]);
        entry["workspaceId"] = owner.project.as_deref().map(locust_core::people::workspace_id).map(Value::String).unwrap_or(Value::Null);
        entry
    } else {
        if !routines::progress::safe_id(&request["routineId"]) {
            return Ok(rejected("Routine id is invalid"));
        }
        if request["mode"] == "auto" { return Ok(rejected(locust_core::desk::WINDOW_ONLY_SAYS)); }
        let mut entry = pick(request, &["routineId","name","steps","schedule","handOffs","mode","inCopy","untilCheck","inputs"]);
        if entry.get("inCopy").is_some_and(|v| !v.is_boolean()) { entry.as_object_mut().unwrap().remove("inCopy"); }
        entry
    };
    // Create has no null schedule in Electron's contract. An omitted
    // schedule is distinct from clearing one in a saved routine.
    if create && entry.get("schedule").is_some_and(Value::is_null) {
        return Ok(rejected("The schedule is not one Locust can keep: every 1 to 168 hours, daily or on set days at HH:MM, once at a date and time, on a new file in a folder inside the project, or when a link is called."));
    }
    if create && entry["inCopy"] != true { entry.as_object_mut().unwrap().remove("inCopy"); }
    let result = routines::save_with_receipt(store, entry);
    match result {
        Ok(saved) => {
            owner.host.hooks().sync_or_note(store.root());
            owner.host.notify(Update::RecoveryChanged);
            Ok(public_row(&saved))
        }
        Err(message) => Ok(rejected(message)),
    }
}

/// Returns the same public row as routines:list, or the precise refusal.
/// A changed scope is checked before admission, not after a write: an
/// admitted action's receipt belongs to its call even if the desktop moves.
fn action(shared: &Shared, desk: &crate::desk_reads::Shared, store: &Store, channel: &str, args: &[DeskValue]) -> Result<DeskValue, String> {
    // Scope comes from the ordinary finished presentation, never a
    // browser argument. If its matching runner's new receipt has not
    // landed, refuse instead of using the former project's owner.
    let project = crate::desk_reads::in_scope(desk, store, |folder, _, _, _| Ok(folder.map(std::path::Path::to_path_buf)), channel)?;
    let (owner, wake) = {
        let view = shared.lock().unwrap_or_else(|e| e.into_inner());
        let Some(owner) = view.owner.clone() else { return Err(UNKNOWN.into()); };
        if owner.root != store.root() || owner.electron != store.electron() || owner.project != project { return Err(CHANGED.into()); }
        (owner, view.wake.clone())
    };
    let args = args_json(args);
    let request = args.first().unwrap_or(&Value::Null);
    let answer = match channel {
        "routines:create" | "routines:update" => edit(&owner, store, request, channel == "routines:create")?,
        "routines:pause" => {
            let id = request.as_str().filter(|_| routines::progress::safe_id(request));
            let paused = args.get(1).and_then(Value::as_bool);
            match (id, paused) {
                (Some(id), Some(paused)) => {
                    let at = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis,true);
                    match routines::pause_with_receipt(store,id,paused,&at) {
                        Ok(saved) => { owner.host.notify(Update::RecoveryChanged); public_row(&saved) }
                        Err(e) if e == "Routine not found" => rejected("That routine no longer exists."),
                        Err(_) => rejected("That routine could not be changed."),
                    }
                }
                (None, _) => rejected("That routine no longer exists."),
                _ => rejected("That routine could not be changed."),
            }
        }
        "routines:remove" => {
            if !routines::progress::safe_id(request) {
                return Ok(rejected("That routine could not be removed."));
            }
            match routines::remove(store, request.as_str().unwrap()) {
                Ok(()) => {
                    // The same writer also discards an old staged copy,
                    // best effort, as the mounted Remove button does.
                    owner.host.hooks().sync_or_note(store.root());
                    owner.host.notify(Update::RecoveryChanged);
                    envelope(json!({}))
                }
                Err(_) => rejected("That routine could not be removed."),
            }
        }
        "routines:run" => {
            let Some(id) = request.as_str().filter(|_| routines::progress::safe_id(request)) else {
                return Ok(rejected("That routine could not be started."));
            };
            if owner.project.is_none() { return Ok(rejected(NO_WORKSPACE)); }
            // A browser cannot invent a folder-picker receipt. It can use
            // only a path the real desktop routine picker already chose.
            let chosen = |path: &str| owner.chosen.contains(path);
            let answer = owner.runner.run_with_inputs(id, None, args.get(1), Some(&chosen));
            match answer {
                Ok(Ok(started)) => envelope(json!({"missionId":started.mission_id,"runId":started.run_id})),
                Ok(Err(message)) => rejected(message),
                Err(_) => rejected("The routine start could not be confirmed. Check its saved attempt before trying again."),
            }
        }
        "routine:recovery" => recovery(locust_core::routine_recovery::decide(request, owner.project.is_some(), Some(&owner.runner))),
        "routines:settle" => {
            let id = request["routineId"].as_str().filter(|_| routines::progress::safe_id(&request["routineId"]));
            let decision = match request["decision"].as_str() {
                Some("keep") => Some(locust_core::routine_recovery::Settle::Keep),
                Some("discard") => Some(locust_core::routine_recovery::Settle::Discard),
                _ => None,
            };
            match (id, decision) {
                (Some(id), Some(decision)) => {
                    let answer = locust_core::routine_recovery::settle(store, owner.host.routine_copies(), id, decision);
                    owner.host.notify(Update::RecoveryChanged);
                    settle_answer(answer)
                }
                _ => settle_answer(Err("That could not be done.".into())),
            }
        }
        _ => return Err("Locust on your computer does not know that call.".into()),
    };
    // The UI's existing routine-update drain reads the owner's actual
    // notifications on its next look, and updates the shelf and tray. No
    // direct view write or secondary scheduler.
    if let Some(wake) = wake { wake(); }
    Ok(answer)
}

pub(super) fn register(handlers: &mut HashMap<String, DeskHandler>, store: Store, desk: crate::desk_reads::Shared, shared: Shared) {
    for &channel in READ {
        let (store, desk, shared) = (store.clone(),desk.clone(),shared.clone());
        handlers.insert(channel.to_owned(), Arc::new(move |_, args| {
            crate::desk_reads::in_scope(&desk,&store,|workspace,_,_,_| {
                Ok(if channel == "routines:templates" { templates() } else { preview(&shared,workspace,args) })
            },channel)
        }));
    }
    for &channel in ACT {
        let (store, desk, shared) = (store.clone(),desk.clone(),shared.clone());
        handlers.insert(channel.to_owned(), Arc::new(move|_,args| action(&shared,&desk,&store,channel,args)));
    }
}
