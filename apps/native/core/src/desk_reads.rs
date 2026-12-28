//! Public, read-only answers for the paired browser desk. Electron main/index.ts:
//! 5045 (settings), 5872 (folders), 6934 (commands), 7325 (roster), 7592
//! (groups), 7685 (rooms), 8477 (comparisons), 9014 (routines), 9185 (memory).
//! Called on a request worker, never from a draw or a provider/CLI probe.
//! The workspace is the host's captured folder, not a path chosen by the browser.

use crate::desk_host::DeskValue;
use crate::store::Store;
use serde_json::{json, Map, Value};
use std::{io::ErrorKind, path::Path};

pub const CHANNELS: &[&str] = &[
    "workspace-settings:read", "teammates:list", "groups:list", "rooms:list",
    "folder:list", "routines:list", "memory:list", "runtime:commands", "compare:list",
    "teammate:tune-lesson-list", "teammate:skills-list", "conversation:references",
    "mission:storage", "panel-runs:list", "own-commands:list", "own-commands:expand",
    "ownModels:list", "diagnostics:report",
];

const UNREADABLE: &str = "The saved record could not be read.";
const REFUSED: &str = "The request was rejected.";
const MAX_READ: u64 = 4 * 1024 * 1024;

/// Only absence falls through to the read-only Electron seed. A bad native
/// receipt (including a directory or dangling link at its name) never does.
pub(crate) fn read_json(path: &Path) -> Result<Option<Value>, String> {
    // Same checked receipt reader used for Scout's browser state: do not
    // follow a swapped symlink or block opening a substituted FIFO. Keep
    // the existing 4 MiB limit, absence semantics and public refusal.
    read_json_to(path, MAX_READ)
}

fn read_json_to(path: &Path, most: u64) -> Result<Option<Value>, String> {
    crate::scout::store::checked_receipt(path,most).map_err(|_|UNREADABLE.into())
}

/// The teammates file grows by a line with every turn; the store's own limit for it is the larger.
fn most_read(name: &str) -> u64 { MAX_READ.max(if name == "teammates.json" { crate::store::most_bytes(name) } else { 0 }) }

fn own_json(store: &Store, name: &str) -> Result<Option<Value>, String> {
    let path = store.root().join(name);
    let checked = store.check(&path).map_err(|_| UNREADABLE)?;
    if !checked.starts_with(store.root()) { return Err(UNREADABLE.into()); }
    read_json_to(&path, most_read(name))
}

/// Fixed internal filenames only, never browser channel arguments.
/// A profile reader may use the same refusal rule without making a second reader.
pub fn profile_json(store: &Store, name: &str) -> Result<Option<Value>, String> {
    if !Path::new(name).components().all(|part| matches!(part, std::path::Component::Normal(_))) || name.is_empty() {
        return Err(REFUSED.into());
    }
    match own_json(store, name)? {
        Some(value) => Ok(Some(value)),
        None => read_json_to(&store.electron().join(name), most_read(name)),
    }
}

fn object(fields: impl IntoIterator<Item = (String, Value)>) -> Value {
    Value::Object(fields.into_iter().collect())
}

fn ok(data: Value) -> Value { json!({"ok": true, "data": data}) }
fn wrap(result: Result<Value, String>, code: &str, message: &str) -> Value {
    match result {
        Ok(data) => ok(data),
        Err(_) => json!({"ok": false, "error": {"code":code, "message":message}}),
    }
}

fn message_result(result: Result<Value, String>, message: &str) -> Value {
    match result {
        Ok(data) => ok(data),
        Err(_) => json!({"ok":false,"message":message}),
    }
}

/// Field selection, never raw profile data. A known scalar cannot carry a
/// nested unknown object, even if a stored optional value was malformed.
fn scalars(value: &Value, fields: &[&str]) -> Value {
    object(fields.iter().filter_map(|field| {
        let v = value.get(*field)?;
        (!v.is_object() && !v.is_array()).then(|| ((*field).into(), v.clone()))
    }))
}

fn scalar_rows(value: &Value, allowed: &[&str]) -> Value {
    json!(value.as_array().into_iter().flatten().map(|v| scalars(v, allowed)).collect::<Vec<_>>())
}

fn strings(value: &Value) -> Value {
    json!(value.as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>())
}

fn route(value: &Value) -> Value {
    scalars(value, &["runtime","model","mode","account","effort"])
}

fn workspace_id(workspace: Option<&Path>) -> String {
    workspace.map(crate::people::workspace_id).unwrap_or_default()
}

fn workspace_settings(store: &Store, workspace: Option<&Path>) -> Result<Value, String> {
    let raw = profile_json(store, "teammates.json")?.unwrap_or_else(|| json!({"schemaVersion":1,"teammates":[]}));
    check_team(&raw)?;
    let mut settings = crate::workspace_settings::parse_settings(&raw["settings"]);
    if !crate::org_policy::mode_allowed(Some(&crate::org_policy::current()), "auto") {
        settings.auto_mode = false;
    }
    let key = workspace_id(workspace);
    let mut value = crate::workspace_settings::settings_to_json(&settings);
    let map = value.as_object_mut().expect("settings object");
    // IPC:2768ff + index.ts forThisFolder — no private setting or another
    // folder's check command goes to the renderer.
    map.remove("checkCommands"); map.remove("checkFixes"); map.remove("transcriptView");
    if let Some(command) = workspace.and_then(|_| settings.check_commands.get(&key)) { map.insert("checkCommand".into(), json!(command)); }
    if let Some(tries) = workspace.and_then(|_| settings.check_fixes.get(&key)) { map.insert("checkFixTries".into(), json!(tries)); }
    let held = &raw["settings"];
    let suggestions = crate::about_you::suggestions(&held["aboutYouSuggestions"]);
    if !suggestions.is_empty() { map.insert("aboutYouSuggestions".into(), json!(suggestions)); }
    if crate::people::is_teammate_route(&held["newChatRoute"]) {
        map.insert("newChatRoute".into(), route(&held["newChatRoute"]));
    }
    if let Some(plan) = crate::carry_on::parse_plan_runs_out(&held["planRunsOut"]) {
        let mut p = json!({"runtime": plan.runtime, "automatic": plan.automatic});
        if let Some(model) = plan.model { p["model"] = json!(model); }
        map.insert("planRunsOut".into(), p);
    }
    Ok(value)
}

fn check_team(raw: &Value) -> Result<(), String> {
    if raw["schemaVersion"] != 1 || !raw["teammates"].is_array() ||
        ["missionOwners", "missionTitles", "missionSettled"].iter().any(|key| raw.get(*key).is_some_and(|v| !v.is_object())) ||
        raw.get("missionPins").is_some_and(|v| !v.is_array()) ||
        raw.get("settings").is_some_and(|v| !v.is_object()) {
        return Err(UNREADABLE.into());
    }
    Ok(())
}

fn teammates(store: &Store) -> Result<Value, String> {
    // One pair of raw reads, so owner names and the roster cannot refer to
    // different reads of the same file. Native assignment wins when both name it.
    let native = own_json(store, "teammates.json")?;
    let electron = read_json_to(&store.electron().join("teammates.json"), most_read("teammates.json"))?;
    for record in electron.iter().chain(native.iter()) { check_team(record)?; }
    let empty = json!({"teammates":[]});
    let file = native.as_ref().or(electron.as_ref()).unwrap_or(&empty);
    let policy = crate::org_policy::current();
    let mut ids = std::collections::HashSet::new();
    let teammates: Vec<Value> = file["teammates"].as_array().into_iter().flatten()
        .take(crate::people::MAX_TEAMMATES)
        .filter_map(crate::people::parsed_teammate)
        .filter(|entry| entry["teammateId"].as_str().is_some_and(|id| ids.insert(id.to_owned())))
        .map(|entry| {
            let shown = crate::people::managed_teammate(&entry, Some(&policy));
            // parsed_teammate already derives the avatar, validates the voice
            // and connector/starter strings; copy only this wire's public
            // fields so a future parser addition cannot forward private data.
            let mut public = scalars(&shown, &["teammateId","name","hue","role","roleTitle","worktree","folder",
                "ownBrowser","createdAt","hubMissionId","monthlyLimitUsd","instructions","voice"]);
            for key in ["avatar","starters","connectors"] {
                if let Some(value) = shown.get(key) { public[key] = value.clone(); }
            }
            if let Some(picked) = shown.get("route").map(route) { public["route"] = picked; }
            public
        }).collect();
    let mut owners = Map::new();
    for record in electron.iter().chain(native.iter()) {
        for (mission, who) in record["missionOwners"].as_object().into_iter().flatten().take(crate::people::MAX_MISSION_OWNERS) {
            if crate::ledger::safe_id(mission) && who.as_str().is_some_and(crate::ledger::safe_id) {
                owners.insert(mission.clone(), who.clone());
            }
        }
    }
    // Native titles, pins and settled replace the older Electron values,
    // as ui/org.rs load_org:163–209 does (unpinning must survive reopening).
    let titles = object(file["missionTitles"].as_object().into_iter().flatten()
        .filter_map(|(id, v)| {
            let raw = v.as_str()?.trim();
            let title = crate::people::bounded(raw, 120);
            (crate::ledger::safe_id(id) && !title.is_empty()).then(|| (id.clone(), json!(title)))
        }).take(1000));
    let titles = Value::Object(crate::conversation_names::beneath(titles.as_object().cloned().unwrap_or_default(), store));
    let mut seen = std::collections::HashSet::new();
    let pins: Vec<&str> = file["missionPins"].as_array().into_iter().flatten().filter_map(Value::as_str)
        .filter(|id| crate::ledger::safe_id(id) && seen.insert(*id)).take(50).collect();
    let settled = object(file["missionSettled"].as_object().into_iter().flatten().filter_map(|(id, entry)| {
        let at = entry["at"].as_str()?;
        if !crate::ledger::safe_id(id) || chrono::DateTime::parse_from_rfc3339(at).is_err() { return None; }
        let mut v = json!({"at":at});
        if let Some(until) = entry["until"].as_str().filter(|s| chrono::DateTime::parse_from_rfc3339(s).is_ok()) {
            v["until"] = json!(until);
        }
        Some((id.clone(), v))
    }).take(1000));
    Ok(json!({"teammates":teammates,"missionOwners":owners,"missionTitles":titles,"missionPins":pins,"missionSettled":settled}))
}

fn groups(store: &Store) -> Result<Value, String> {
    let listed = match profile_json(store, "groups.json")? {
        None => crate::groups::ListedGroups::default(),
        Some(raw) => crate::groups::parse_groups_str(&raw.to_string())?,
    };
    let mut value = crate::groups::listed_to_value(&listed, None);
    value.as_object_mut().expect("groups object").remove("schemaVersion");
    // listed_to_value keeps an unrecognized legacy route for disk round-trips,
    // but an undefined public route never means forwarding its raw private data.
    for (row, group) in value["groups"].as_array_mut().into_iter().flatten().zip(listed.groups) {
        if group.route.is_none() { row.as_object_mut().expect("group").remove("route"); }
    }
    Ok(value)
}

fn folders(store: &Store, workspace: Option<&Path>) -> Result<Value, String> {
    let file = profile_json(store, crate::folders::FOLDERS_FILE)?.unwrap_or_else(|| json!({"schemaVersion":1,"folders":[]}));
    if file["schemaVersion"] != 1 || !file["folders"].is_array() { return Err(UNREADABLE.into()); }
    let mut folders = crate::folders::parse_folders(&file);
    folders.sort_by(|a,b| b.last_used_at.cmp(&a.last_used_at));
    let install = crate::workspace_launch::startup_install_directory(std::env::current_exe().ok().as_deref());
    let listed: Vec<Value> = folders.into_iter().map(|row| {
        let mut v = json!({"id":row.id,"path":row.path,"name":row.name});
        if let Some(at) = row.last_used_at { v["lastUsedAt"] = json!(at); }
        if crate::workspace_launch::is_inside_directory(&row.path, install.as_deref(), cfg!(windows)) {
            v["installFolder"] = json!(true);
        }
        v
    }).collect();
    let mut value = json!({"folders":listed});
    if let Some(path) = workspace { value["currentId"] = json!(crate::people::workspace_id(path)); }
    Ok(value)
}

/// Routines' public fields: no native launch receipt paths/settings, private
/// hook code or a newer unknown store field. The routine parser validates
/// the row first; the reader doesn't repair it or reconcile a run.
pub fn routine(value: &Value) -> Value {
    let mut r = scalars(value, &["routineId","name","teammateId","createdAt","runs","lastRunAt","workspaceId","inCopy",
        "lastFailed","missedAt","paused","resumedAt"]);
    r["route"] = route(&value["route"]);
    r["steps"] = strings(&value["steps"]); r["learnedFrom"] = strings(&value["learnedFrom"]);
    for (key, fields) in [
        ("schedule", &["kind","hours","at","on","folder"][..]),
        ("untilCheck", &["tries"][..]),
        ("staged", &["attemptId","finishedAt","folder"][..]),
        ("execution", &["hook","attemptId","status","step","of","startedAt","updatedAt","inCopy","goalTry","workspaceId",
            "recovered","missionId","runId","followUpOf","reason","canContinue","settledAtDispatch","waitsForOk"][..]),
    ] {
        if let Some(raw) = value.get(key).filter(|v| v.is_object()) {
            r[key] = scalars(raw, fields);
        }
    }
    if value["schedule"]["days"].is_array() {
        r["schedule"]["days"] = json!(value["schedule"]["days"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect::<Vec<_>>());
    }
    if r.get("staged").is_some() {
        for key in ["changed","deleted"] { r["staged"][key] = strings(&value["staged"][key]); }
    }
    if r.get("execution").is_some() {
        r["execution"]["route"] = route(&value["execution"]["route"]);
        r["execution"]["steps"] = strings(&value["execution"]["steps"]);
        if value["execution"]["handOffs"].is_array() { r["execution"]["handOffs"] = scalar_rows(&value["execution"]["handOffs"], &["teammateId","check","askFirst"]); }
        if value["execution"]["untilCheck"].is_object() { r["execution"]["untilCheck"] = scalars(&value["execution"]["untilCheck"], &["tries"]); }
    }
    if value["handOffs"].is_array() { r["handOffs"] = scalar_rows(&value["handOffs"], &["teammateId","check","askFirst"]); }
    if value["history"].is_array() { r["history"] = scalar_rows(&value["history"], &["kind","hookCalls","dueAt","recordedAt"]); }
    if value["inputs"].is_array() {
        r["inputs"] = json!(value["inputs"].as_array().into_iter().flatten().filter_map(crate::routine_inputs::RoutineInput::from_json)
            .map(|v| v.to_json()).collect::<Vec<_>>());
    }
    r
}

fn routines(store: &Store) -> Result<Value, String> {
    let file = profile_json(store,"routines.json")?.unwrap_or_else(|| json!({"schemaVersion":1,"routines":[]}));
    let parsed = crate::routines::parsed_file(&file.to_string())?;
    Ok(json!({"routines": parsed["routines"].as_array().into_iter().flatten().map(routine).collect::<Vec<_>>()}))
}

fn memory(value: &Value) -> Value {
    let mut v = scalars(value, &["memoryId","text","scope","workspaceId","workspaceName","missionId","createdAt","status","enabled",
        "name","updatedAt","replaces","forgets","lastBriefedAt","reason","basis","previousText"]);
    v["by"] = scalars(&value["by"], &["teammateId","name"]);
    if value["updatedBy"].is_object() { v["updatedBy"] = scalars(&value["updatedBy"], &["teammateId","name"]); }
    if value["merges"].is_array() { v["merges"] = strings(&value["merges"]); }
    v
}

fn memory_list(store: &Store, workspace: Option<&Path>) -> Result<Value, String> {
    let file = crate::people::memories_read_only(store)?;
    let key = workspace_id(workspace);
    let mut changed = Map::new();
    let memories: Vec<Value> = file["memories"].as_array().into_iter().flatten().map(|row| {
        if let (Some(path), Some(id), Some(text), Some(at)) = (workspace, row["memoryId"].as_str(), row["text"].as_str(), crate::memory_file::last_written(row)) {
            if row["status"] == "kept" && (row["scope"] == "global" || row["workspaceId"] == key) {
                let files = crate::memory_file::changed_since(path,text,at);
                if !files.is_empty() { changed.insert(id.to_owned(), json!(files)); }
            }
        }
        memory(row)
    }).collect();
    let forgotten: Vec<Value> = file["forgotten"].as_array().into_iter().flatten().rev()
        .map(|row| json!({"memory":memory(&row["memory"]),"forgottenAt":row["forgottenAt"],
            "forgottenBy":scalars(&row["forgottenBy"], &["teammateId","name"])})).collect();
    let mut result = json!({"memories":memories,"forgotten":forgotten,"changedSince":changed,"workspaceId":key,
        "workspaceName":workspace.map(|p| crate::folders::folder_name(&p.to_string_lossy())).unwrap_or_default()});
    if let Some(since) = file["briefTrackingSince"].as_str() { result["briefTrackingSince"] = json!(since); }
    Ok(result)
}

fn runtime_commands(store: &Store) -> Result<Value, String> {
    Ok(object(crate::runtime_commands::for_store(store).list_checked()?.into_iter().map(|(id, commands)| {
        (id, json!(commands.into_iter().map(|c| json!({"name":c.name,"description":c.description,"argumentHint":c.argument_hint})).collect::<Vec<_>>()))
    })))
}

fn compare_list(store: &Store) -> Result<Value,String> {
    let path = store.root().join("compares.json");
    if let Ok(meta) = std::fs::symlink_metadata(&path) {
        if !meta.is_file() || store.check(&path).is_err() { return Err(UNREADABLE.into()); }
    }
    Ok(json!({"compares":crate::compare::CompareStore::from_store(store)?.list()?
        .iter().map(crate::compare::Compare::public_json).collect::<Vec<_>>()}))
}

fn tune_list(store: &Store, teammate: Option<&str>) -> Result<Value,String> {
    Ok(json!({"lessons":crate::tune_lesson_store::list_checked(store, teammate)?.into_iter().map(|v|
        json!({"lessonId":v.lesson_id,"teammateId":v.teammate_id,"compareId":v.compare_id,"createdAt":v.created_at,
            "when":v.when,"do":v.r#do,"because":v.because,"confidence":v.confidence.as_str()})).collect::<Vec<_>>()}))
}

fn skills(store: &Store) -> Result<Value,String> {
    Ok(json!({"skills":crate::teammate_skills::desk_index(store)?.into_iter().map(|v| {
        let mut public = json!({"teammateId":v.teammate_id,"name":v.name,"description":v.description,"createdAt":v.added_at});
        if let Some(id) = v.compare_id { public["compareId"] = json!(id); }
        public
    }).collect::<Vec<_>>()}))
}

/// main/index.ts:5449–5462; main/own-command-ipc.ts:18–53;
/// main/terminal-folder.ts:5–27. A browser can name the conversation or
/// teammate, never the command directory. No worktree lookup is launched.
fn command_folder(store: &Store, workspace: Option<&Path>, input: &Value) -> Result<Option<std::path::PathBuf>, String> {
    const BAD: &str = "The command request was refused.";
    let obj = input.as_object().ok_or(BAD)?;
    if obj.keys().any(|key| !matches!(key.as_str(),"missionId"|"teammateId")) { return Err(BAD.into()); }
    let id = |key: &str| -> Result<Option<&str>,String> {
        match obj.get(key) {
            None => Ok(None),
            Some(Value::String(id)) if crate::ledger::safe_id(id) => Ok(Some(id)),
            _ => Err(BAD.into()),
        }
    };
    let requested_owner = id("teammateId")?;
    let mission = id("missionId")?;
    let roster = teammates(store)?;
    let mut folder = workspace.map(Path::to_path_buf);
    let owner = if let Some(mission) = mission {
        let metadata = crate::references::desk_mission_metadata(store, mission)?;
        folder = match metadata.workspace_id.as_deref() {
            Some(workspace_id) if workspace.is_some_and(|path| crate::people::workspace_id(path)==workspace_id) =>
                workspace.map(Path::to_path_buf),
            Some(workspace_id) if workspace_id != "native" => {
                let list = folders(store, workspace)?;
                list["folders"].as_array().into_iter().flatten().find(|row| row["id"] == workspace_id)
                    .and_then(|row| row["path"].as_str()).map(std::path::PathBuf::from)
            }
            _ => None,
        };
        roster["missionOwners"][mission].as_str()
    } else { requested_owner };
    if let Some(owner) = owner {
        let teammate = roster["teammates"].as_array().into_iter().flatten().find(|row| row["teammateId"] == owner)
            .ok_or("That teammate is no longer on the roster.")?;
        if teammate["worktree"] == true {
            // Electron resolves a validated live worktree via git. This read
            // must not launch git or silently name its parent folder instead.
            return Err("The teammate's working copy could not be read.".into());
        }
        if let Some(path) = teammate["folder"].as_str() { folder = Some(path.into()); }
    }
    if mission.is_some() && folder.is_none() { return Err("That conversation's folder could not be read.".into()); }
    if let Some(ref mut chosen) = folder {
        if !chosen.is_absolute() || !chosen.is_dir() { return Err("That folder could not be read.".into()); }
        *chosen=chosen.canonicalize().map_err(|_| "That folder could not be read.")?;
    }
    Ok(folder)
}

fn own_commands_list(store: &Store, workspace: Option<&Path>, args: &[DeskValue]) -> Result<Value, String> {
    const BAD: &str = "The command request was refused.";
    let empty = json!({});
    let input = match args {
        [] | [DeskValue::Undefined] | [DeskValue::Json(Value::Null)] => &empty,
        [DeskValue::Json(v)] if v.is_object() => v,
        _ => return Err(BAD.into()),
    };
    let folder = command_folder(store,workspace,input)?;
    let commands = crate::own_commands::commands_checked(store.electron(),folder.as_deref())?
        .into_iter().map(|command| {
            let mut public=json!({"name":command.name,"source":command.source.as_str()});
            if let Some(description)=command.description { public["description"]=json!(description); }
            if let Some(teammate)=command.teammate { public["teammate"]=json!(teammate); }
            if let Some(mode)=command.mode { public["mode"]=json!(mode); }
            public
        }).collect::<Vec<_>>();
    Ok(json!({"ok":true,"commands":commands}))
}

/// own-command-ipc.ts:54–62, own-command-host.ts:176–191. A read
/// channel must never run a shell. The executable form still belongs to
/// the computer, even if the computer has previously allowed that folder.
fn own_command_expand(store: &Store, workspace: Option<&Path>, args: &[DeskValue]) -> Result<Value,String> {
    const BAD: &str = "The command request was refused.";
    let [DeskValue::Json(input)]=args else {return Err(BAD.into())};
    let mut context=input.as_object().ok_or(BAD)?.clone();
    let name=context.remove("name").and_then(|v|v.as_str().map(str::to_owned)).ok_or(BAD)?;
    let source=match context.remove("source").as_ref().and_then(Value::as_str) {
        Some("global")=>crate::own_commands::Source::Global,
        Some("project")=>crate::own_commands::Source::Project,
        _=>return Err(BAD.into()),
    };
    let arguments=context.remove("arguments").and_then(|v|v.as_str().map(str::to_owned)).ok_or(BAD)?;
    let folder=command_folder(store,workspace,&Value::Object(context))?;
    let commands=crate::own_commands::commands_checked(store.electron(),folder.as_deref())?;
    let command=commands.iter().find(|one|one.source==source&&one.name.eq_ignore_ascii_case(&name))
        .ok_or(crate::own_commands::NOT_IN_FOLDER)?;
    let (blocks,text)=crate::own_commands::prepare_own_command(&command.body,&arguments)?;
    if !blocks.is_empty() {
        return Err(crate::desk::WINDOW_ONLY_SAYS.into());
    }
    let mut answer=json!({"ok":true,"text":crate::secrets::redact_secrets(&text)});
    if let Some(mode)=command.mode {answer["mode"]=json!(mode);}
    if let Some(teammate)=&command.teammate {answer["teammate"]=json!(teammate);}
    Ok(answer)
}

/// main/index.ts:3744–3750. Read exactly the public model list, not the
/// sealed key or the endpoint's credentials. No secret store is constructed.
fn own_models(store:&Store)->Result<Value,String>{
    let raw=own_json(store,crate::own_models::FILE)?.unwrap_or_else(||json!({"schemaVersion":1,"models":[]}));
    let models=crate::own_models::desk_public_list(&raw)?;
    Ok(json!({"models":models}))
}

/// main/index.ts:6566–6572: only the log's path and file size. Never
/// read its contents, follow a link, or pretend a failed stat is absence.
fn diagnostics(store:&Store)->Result<Value,String>{
    let path=crate::diagnostic_log::log_path(store.root());
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file()=>Ok(json!({"path":path,"exists":true,"byteTotal":meta.len()})),
        Err(error) if error.kind()==ErrorKind::NotFound=>Ok(json!({"path":path,"exists":false,"byteTotal":0})),
        _=>Err(UNREADABLE.into()),
    }
}

fn panel_runs(store: &Store) -> Result<Value,String> {
    let mut ids = Vec::<String>::new();
    for file in [read_json(&store.electron().join("panel-runs.json"))?, own_json(store, "panel-runs.json")?].into_iter().flatten() {
        let values = file["missionIds"].as_array().ok_or(UNREADABLE)?;
        let values: Vec<&str> = values.iter().filter_map(Value::as_str).filter(|id| crate::ledger::safe_id(id)).collect();
        let oldest = values.len().saturating_sub(crate::panel_runs::KEEP);
        for id in &values[oldest..] {
            if !ids.iter().any(|old| old.as_str() == *id) { ids.push((*id).to_owned()); }
        }
    }
    Ok(json!(ids))
}

fn storage(store: &Store) -> Result<Value,String> {
    // Match the Native Backup screen: the read-only Electron source is
    // not counted in the space Native can reclaim.
    let report = crate::retention::read_storage_report_kept(&store.ledger_dir().map_err(|_| UNREADABLE)?)?;
    if report.unreadable_count != 0 { return Err(UNREADABLE.into()); }
    let mut answer = json!({"missionCount":report.mission_count,"byteTotal":report.byte_total});
    if let Some(at) = report.oldest_updated_at { answer["oldestUpdatedAt"] = json!(at); }
    Ok(answer)
}

/// Reads the actual registered channel. Only the read variant of any
/// argument-dependent channel is accepted; never hand a browser-listed
/// reference action through to the store's mutators.
pub fn read(store: &Store, workspace: Option<&Path>, channel:&str,args:&[DeskValue]) -> Result<DeskValue,String> {
    if !CHANNELS.contains(&channel) { return Err(REFUSED.into()); }
    let no_args = args.is_empty();
    let value = match channel {
        "teammate:tune-lesson-list" => {
            let who = match args {
                []|[DeskValue::Undefined] => None,
                [DeskValue::Json(Value::String(id))] if crate::ledger::safe_id(id) => Some(id.as_str()),
                _=>return Err(REFUSED.into()),
            };
            message_result(tune_list(store,who),"Tune lessons could not be read.")
        }
        "conversation:references" => {
            let [DeskValue::Json(input)] = args else { return Err(REFUSED.into()); };
            let Some(obj) = input.as_object() else { return Err(REFUSED.into()); };
            if input["action"] != "list" || obj.keys().any(|k| !matches!(k.as_str(),"action"|"missionId")) { return Err(REFUSED.into()); }
            let mission = match input.get("missionId") {
                None => None,
                Some(Value::String(id)) if crate::ledger::safe_id(id) => Some(id.as_str()),
                _=>return Err(REFUSED.into()),
            };
            crate::references::desk_list(store, mission).unwrap_or_else(|message|json!({"ok":false,"message":message}))
        }
        "own-commands:list" => own_commands_list(store,workspace,args)
            .unwrap_or_else(|message|json!({"ok":false,"message":message})),
        "own-commands:expand" => own_command_expand(store,workspace,args)
            .unwrap_or_else(|message|json!({"ok":false,"message":message})),
        _ if !no_args => return Err(REFUSED.into()),
        "ownModels:list" => wrap(own_models(store),"OWN_MODELS_UNAVAILABLE","Your own models could not be read."),
        "diagnostics:report" => diagnostics(store)?,
        "workspace-settings:read" => workspace_settings(store,workspace)?,
        "teammates:list" => wrap(teammates(store),"TEAMMATES_UNAVAILABLE","The local teammate roster could not be read."),
        "groups:list" => wrap(groups(store),"GROUPS_UNAVAILABLE","Groups could not be read."),
        "rooms:list" => wrap(crate::room_store::list(store).map(|rows|json!({"rooms":rows.iter().map(crate::room_store::room_to_json).collect::<Vec<_>>()})),
            "ROOMS_UNAVAILABLE","Rooms could not be read."),
        "folder:list" => folders(store,workspace)?,
        "routines:list" => wrap(routines(store),"ROUTINES_UNAVAILABLE","Routines could not be read."),
        "memory:list" => wrap(memory_list(store,workspace),"MEMORY_REJECTED","Memory could not be read."),
        "runtime:commands" => runtime_commands(store)?,
        "compare:list" => wrap(compare_list(store),"COMPARE_REFUSED","The comparisons could not be read."),
        "teammate:skills-list" => message_result(skills(store),"The teammate skills could not be read."),
        "mission:storage" => wrap(storage(store),"STORAGE_UNAVAILABLE","Local mission history could not be read."),
        "panel-runs:list" => panel_runs(store)?,
        _ => return Err(REFUSED.into()),
    };
    Ok(DeskValue::Json(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Temp(std::path::PathBuf);
    impl Temp {
        fn path(&self) -> &Path { &self.0 }
    }
    impl Drop for Temp {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    fn fixture() -> (Temp, Store) {
        let temp = Temp(std::env::temp_dir().join(format!("locust-desk-reads-{}", crate::invariants::unique_nanos())));
        std::fs::create_dir(&temp.0).unwrap();
        let store = Store::with_codex(temp.path().join("native"), temp.path().join("electron"), vec![]).unwrap();
        std::fs::create_dir_all(store.root()).unwrap();
        std::fs::create_dir_all(store.electron()).unwrap();
        (temp,store)
    }
    fn put(root:&Path,name:&str,value:Value) {
        std::fs::write(root.join(name),value.to_string()).unwrap();
    }
    fn request(store:&Store,workspace:Option<&Path>,channel:&str,args:&[DeskValue])->Value {
        read(store,workspace,channel,args).unwrap().to_json_lossy()
    }

    #[test]
    fn job219_roster_reports_owners_and_titles_from_its_profile_without_private_route_fields() {
        let (_temp,store) = fixture();
        put(store.electron(),"teammates.json",json!({"schemaVersion":1,"teammates":[],"missionOwners":
            {"m_old":"t_old","m_both":"t_old"},"missionTitles":{"m_both":"Old"},"missionPins":["m_old"]}));
        put(store.root(),"teammates.json",json!({"schemaVersion":1,"teammates":[{
            "teammateId":"t_new","name":"Test teammate","hue":crate::native::HUES[0],
            "role":crate::native::ROLES[0],"createdAt":"2026-01-01T00:00:00Z",
            "route":{"runtime":"codex","model":"account-default","mode":"ask","private":"not a public route field"},
            "private":"not a public field"
        }],"missionOwners":{"m_both":"t_new"},"missionTitles":{"m_both":"New"},"missionPins":[]}));
        let answer=request(&store,None,"teammates:list",&[]);
        assert_eq!(answer["ok"],true);
        assert_eq!(answer["data"]["missionOwners"],json!({"m_old":"t_old","m_both":"t_new"}));
        assert_eq!(answer["data"]["missionTitles"],json!({"m_both":"New"}));
        // A short name Locust gave is told where the person gave none, and never over theirs.
        for id in ["m_both","m_named"] {
            crate::conversation_names::keep(&store,id,&crate::conversation_names::Named { name: Some("Receipt tax rounding".into()), tried: 1 }).unwrap();
        }
        let named=request(&store,None,"teammates:list",&[]);
        assert_eq!(named["data"]["missionTitles"],json!({"m_both":"New","m_named":"Receipt tax rounding"}));
        assert_eq!(answer["data"]["missionPins"],json!([]));
        assert_eq!(answer["data"]["teammates"][0]["teammateId"],"t_new");
        assert_eq!(answer["data"]["teammates"][0]["route"],json!({"runtime":"codex","model":"account-default","mode":"ask"}));
        assert!(!answer.to_string().contains("not a public route field"));
    }

    #[test]
    fn job219_workspace_read_names_only_the_current_folders_check() {
        let (temp,store)=fixture();
        let path=temp.path().join("chosen");
        let other=temp.path().join("other");
        let key=workspace_id(Some(&path));
        let other_key=workspace_id(Some(&other));
        put(store.root(),"teammates.json",json!({"schemaVersion":1,"teammates":[],"settings":{
            "checkCommands":{(key.clone()):"make test",(other_key):"do not send another folder's command"},
            "checkFixes":{(key):2},
            "notASetting":"do not send"
        }}));
        let answer=request(&store,Some(&path),"workspace-settings:read",&[]);
        assert_eq!(answer["checkCommand"],"make test");
        assert_eq!(answer["checkFixTries"],2);
        assert!(!answer.to_string().contains("do not send"));
        assert!(answer.get("checkCommands").is_none());
        assert!(answer.get("checkFixes").is_none());
    }

    #[test]
    fn job219_damaged_native_receipt_never_falls_back_to_an_empty_older_store() {
        let (_temp,store)=fixture();
        put(store.electron(),"routines.json",json!({"schemaVersion":1,"routines":[]}));
        std::fs::write(store.root().join("routines.json"),"{broken").unwrap();
        assert_eq!(request(&store,None,"routines:list",&[]),json!({"ok":false,"error":{"code":"ROUTINES_UNAVAILABLE","message":"Routines could not be read."}}));
        let _=std::fs::remove_file(store.root().join("routines.json"));
        assert_eq!(request(&store,None,"routines:list",&[]),json!({"ok":true,"data":{"routines":[]}}));
        assert!(!store.root().join("routines.json").exists());
    }

    #[test]
    fn job219_reference_channel_cannot_change_the_saved_set_or_name_an_unknown_mission() {
        let (_temp,store)=fixture();
        put(store.root(),crate::references::FILE,json!({"version":1,"items":{},"turns":{},"conversations":{}}));
        let original=std::fs::read(store.root().join(crate::references::FILE)).unwrap();
        let forged=[DeskValue::Json(json!({"action":"remove","missionId":"m_other"}))];
        assert!(read(&store,None,"conversation:references",&forged).is_err());
        let missing=[DeskValue::Json(json!({"action":"list","missionId":"m_other"}))];
        assert_eq!(request(&store,None,"conversation:references",&missing)["ok"],false);
        assert_eq!(request(&store,None,"conversation:references",&[DeskValue::Json(json!({"action":"list"}))]),json!({"ok":true,"references":[]}));
        assert_eq!(std::fs::read(store.root().join(crate::references::FILE)).unwrap(),original);
    }

    #[test]
    fn job219_folder_read_is_newest_first_and_names_the_selected_folder() {
        let (temp,store)=fixture();
        let a=temp.path().join("a");
        let b=temp.path().join("b");
        put(store.root(),crate::folders::FOLDERS_FILE,json!({"schemaVersion":1,"folders":[
            {"id":workspace_id(Some(&a)),"path":a,"lastUsedAt":"2026-01-01T00:00:00Z","ignored":"do not send"},
            {"id":workspace_id(Some(&b)),"path":b,"lastUsedAt":"2026-01-02T00:00:00Z"}
        ]}));
        let answer=request(&store,Some(&a),"folder:list",&[]);
        assert_eq!(answer["currentId"],workspace_id(Some(&a)));
        assert_eq!(answer["folders"][0]["name"],"b");
        assert_eq!(answer["folders"][1]["name"],"a");
        // Not a word a Mac's own temporary path holds (/private/var/...).
        assert!(!answer.to_string().contains("do not send"));
    }

    #[test]
    fn job219_read_commands_never_launches_a_runtime_and_refuses_a_damaged_register() {
        let (_temp,store)=fixture();
        let answer=request(&store,None,"runtime:commands",&[]);
        assert!(answer["codex"].as_array().is_some_and(|rows| !rows.is_empty()));
        let name=crate::runtime_commands::FILE;
        std::fs::write(store.root().join(name),"{}").unwrap();
        assert!(read(&store,None,"runtime:commands",&[]).is_err());
        assert_eq!(std::fs::read_to_string(store.root().join(name)).unwrap(),"{}");
    }
    #[test]
    fn job219_skill_list_is_its_index_not_the_body_and_unknown_does_not_mean_empty() {
        let (_temp,store)=fixture();
        let name=crate::teammate_skills::EDIT_INDEX_PATH;
        let index=store.root().join(name);
        std::fs::create_dir_all(index.parent().unwrap()).unwrap();
        let skill=json!({"teammateId":"t_sample","name":"read-tests","description":"Read the tests",
            "createdAt":"2026-01-01T00:00:00Z","unknown":"not public"});
        put(store.root(),name,json!({"schemaVersion":1,"skills":[skill]}));
        let body=index.parent().unwrap().join("t_sample/read-tests/SKILL.md");
        std::fs::create_dir_all(body.parent().unwrap()).unwrap();
        std::fs::write(&body,"the body is not part of the public answer").unwrap();
        crate::teammate_skills::take_skill_body_reads();
        let answer=request(&store,None,"teammate:skills-list",&[]);
        assert_eq!(answer,json!({"ok":true,"data":{"skills":[{"teammateId":"t_sample","name":"read-tests",
            "description":"Read the tests","createdAt":"2026-01-01T00:00:00Z"}]}}));
        assert_eq!(crate::teammate_skills::take_skill_body_reads(),0);
        std::fs::remove_file(&index).unwrap();
        std::fs::create_dir(&index).unwrap();
        assert_eq!(request(&store,None,"teammate:skills-list",&[])["ok"],false);
    }

    #[test]
    fn job219_reference_list_reads_an_admitted_turns_exact_saved_reference() {
        let (_temp,store)=fixture();
        let ledger=store.ledger_dir().unwrap();
        std::fs::create_dir_all(&ledger).unwrap();
        let created=json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
            "missionId":"m_known","prompt":"read the reference","runtime":"codex","model":"fixture","createdAt":"2026-01-01T00:00:00Z"
        }});
        std::fs::write(ledger.join("m_known.jsonl"),format!("{created}\n")).unwrap();
        let reference=json!({"id":"ref1","name":"reference","path":"/fixture/reference"});
        put(store.root(),crate::references::FILE,json!({"version":1,"items":{"ref1":reference},
            "turns":{},"conversations":{"m_known":["ref1"]},"folders":{"m_known":"/fixture/work"}}));
        let query=[DeskValue::Json(json!({"action":"list","missionId":"m_known"}))];
        assert_eq!(request(&store,None,"conversation:references",&query),
            json!({"ok":true,"references":[reference],"cwd":"/fixture/work"}));
    }

    #[test]
    fn job219_profile_reader_refuses_non_fixed_relative_names_even_inside_the_profile() {
        let (_temp,store)=fixture();
        put(store.root(),"fixture.json",json!({"known":true}));
        std::fs::create_dir(store.root().join("nested")).unwrap();
        assert_eq!(profile_json(&store,"fixture.json").unwrap(),Some(json!({"known":true})));
        assert!(profile_json(&store,"nested/../fixture.json").is_err());
        assert!(profile_json(&store,"").is_err());
    }

    #[test]
    fn job219_profile_reader_refuses_a_valid_record_past_its_byte_limit() {
        let (_temp,store)=fixture();
        let mut valid=String::from("{}");
        valid.extend(std::iter::repeat_n(' ',4 * 1024 * 1024 - 2));
        std::fs::write(store.root().join("fixture.json"),&valid).unwrap();
        assert_eq!(profile_json(&store,"fixture.json").unwrap(),Some(json!({})));
        valid.push(' ');
        std::fs::write(store.root().join("fixture.json"),&valid).unwrap();
        assert!(profile_json(&store,"fixture.json").is_err());
    }

    #[test]
    fn job219_roster_is_capped_and_no_teammate_is_drawn_twice() {
        let (_temp,store)=fixture();
        let make=|id:usize|json!({
            "teammateId":format!("t_{id}"),"name":format!("Teammate {id}"),"hue":crate::native::HUES[0],
            "role":crate::native::ROLES[0],"createdAt":"2026-01-01T00:00:00Z"
        });
        let mut rows=vec![make(0),make(0)];
        rows.extend((1..64).map(make));
        put(store.root(),"teammates.json",json!({"schemaVersion":1,"teammates":rows}));
        let answer=request(&store,None,"teammates:list",&[]);
        let roster=answer["data"]["teammates"].as_array().unwrap();
        assert_eq!(roster.len(),63);
        assert_eq!(roster.last().unwrap()["teammateId"],"t_62");
        assert_eq!(roster.iter().filter(|row| row["teammateId"]=="t_0").count(),1);
    }

    #[test]
    fn job219_malformed_roster_shape_is_refused_instead_of_empty() {
        let (_temp,store)=fixture();
        for value in [
            json!({"schemaVersion":2,"teammates":[]}),
            json!({"schemaVersion":1,"teammates":{}}),
            json!({"schemaVersion":1,"teammates":[],"missionOwners":[]}),
            json!({"schemaVersion":1,"teammates":[],"missionTitles":[]}),
            json!({"schemaVersion":1,"teammates":[],"missionSettled":[]}),
            json!({"schemaVersion":1,"teammates":[],"missionPins":{}}),
            json!({"schemaVersion":1,"teammates":[],"settings":[]}),
        ] {
            put(store.root(),"teammates.json",value.clone());
            assert_eq!(request(&store,None,"teammates:list",&[]),
                json!({"ok":false,"error":{"code":"TEAMMATES_UNAVAILABLE","message":"The local teammate roster could not be read."}}),"{value}");
        }
    }

    #[test]
    fn job219_own_commands_list_names_only_the_host_folder_and_public_command_metadata() {
        let (temp,store)=fixture();
        let current=temp.path().join("current");
        let chosen=temp.path().join("chosen");
        let global=crate::own_commands::global_dir(store.electron());
        let first=crate::own_commands::project_dir(&current);
        let second=crate::own_commands::project_dir(&chosen);
        for dir in [&global,&first,&second] { std::fs::create_dir_all(dir).unwrap(); }
        std::fs::write(global.join("global.md"),"private global body").unwrap();
        std::fs::write(first.join("current.md"),"private current body").unwrap();
        std::fs::write(second.join("chosen.md"),"---\ndescription: Inspect the diff\nmode: ask\n---\nprivate command body !`echo no`").unwrap();
        put(store.root(), "teammates.json", json!({"schemaVersion":1,"teammates":[{
            "teammateId":"t_owner","name":"Teammate","hue":crate::native::HUES[0],"role":crate::native::ROLES[0],
            "createdAt":"2026-01-01T00:00:00Z","folder":chosen
        }],"missionOwners":{"m_known":"t_owner"}}));
        let ledger=store.ledger_dir().unwrap();
        std::fs::create_dir_all(&ledger).unwrap();
        let metadata=json!({"schemaVersion":27,"recordType":"mission.created","metadata":{
            "missionId":"m_known","prompt":"read","runtime":"codex","model":"fixture",
            "createdAt":"2026-01-01T00:00:00Z","workspaceId":crate::people::workspace_id(&current)
        }});
        std::fs::write(ledger.join("m_known.jsonl"),format!("{metadata}\n")).unwrap();
        let args=[DeskValue::Json(json!({"missionId":"m_known"}))];
        let expected=json!({"ok":true,"commands":[{"name":"global","source":"global"},
            {"name":"chosen","source":"project","description":"Inspect the diff","mode":"ask"}]});
        assert_eq!(request(&store,Some(&current),"own-commands:list",&args),expected);
        assert_eq!(request(&store,Some(&current),"own-commands:list",&[DeskValue::Json(json!({"teammateId":"t_owner"}))]),expected);
        assert_eq!(request(&store,Some(&current),"own-commands:list",&[])["commands"][1]["name"],"current");
        for bad in [json!({"folder":chosen}),json!({"teammateId":"t_unknown"}),json!({"missionId":"m_unknown"})] {
            assert_eq!(request(&store,Some(&current),"own-commands:list",&[DeskValue::Json(bad)])["ok"],false);
        }
    }

    #[test]
    fn job219_own_commands_list_refuses_an_unreadable_directory_and_roster() {
        let (temp,store)=fixture();
        let folder=temp.path().join("current");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(folder.join(".locust")).unwrap();
        let root=crate::own_commands::project_dir(&folder);
        std::fs::write(&root,"not a directory").unwrap();
        assert_eq!(request(&store,Some(&folder),"own-commands:list",&[])["ok"],false);
        std::fs::remove_file(&root).unwrap();
        assert_eq!(request(&store,Some(&folder),"own-commands:list",&[]),json!({"ok":true,"commands":[]}));
        std::fs::write(store.root().join("teammates.json"),"{broken").unwrap();
        assert_eq!(request(&store,Some(&folder),"own-commands:list",&[])["ok"],false);
    }

    #[cfg(unix)]
    #[test]
    fn job219_own_commands_list_never_follows_the_project_command_root_outside_it() {
        let (temp,store)=fixture();
        let folder=temp.path().join("current");
        let outside=temp.path().join("outside");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(outside.join("commands")).unwrap();
        std::fs::write(outside.join("commands/outside.md"),"private").unwrap();
        std::os::unix::fs::symlink(&outside,folder.join(".locust")).unwrap();
        assert_eq!(request(&store,Some(&folder),"own-commands:list",&[])["ok"],false);
    }

    #[test]
    fn job221_desk_plain_commands_use_the_checked_folder_and_never_run_bang_lines() {
        let (temp,store)=fixture();
        let folder=temp.path().join("project");std::fs::create_dir_all(crate::own_commands::project_dir(&folder)).unwrap();
        let root=crate::own_commands::project_dir(&folder);
        std::fs::write(root.join("brief.md"),"Read $ARGUMENTS").unwrap();
        std::fs::write(root.join("shell.md"),"Read !`echo hi`").unwrap();
        std::fs::write(root.join("private.md"),"Read sk-fixtureabcdefghijklmnop").unwrap(); // made up; public-guard: allow
        let input=|name:&str|json!({"name":name,"source":"project","arguments":"fixture"});
        let expand=|v:Value|request(&store,Some(&folder),"own-commands:expand",&[DeskValue::Json(v)]);
        assert_eq!(expand(input("brief")),json!({"ok":true,"text":"Read fixture"}));
        assert_eq!(expand(input("shell")),json!({"ok":false,"message":crate::desk::WINDOW_ONLY_SAYS}));
        assert!(!expand(input("private"))["text"].as_str().unwrap().contains("sk-fixture"));
        let mut forged=input("brief");forged["folder"]=json!(folder);
        assert_eq!(expand(forged)["ok"],false);
        std::fs::write(store.root().join("teammates.json"),"broken").unwrap();
        assert_eq!(expand(input("brief"))["ok"],false);
    }

    #[test]
    fn job221_desk_model_list_distinguishes_unknown_and_never_returns_sealed_key_or_address_credentials() {
        let (_temp,store)=fixture();
        let filename=crate::own_models::FILE;
        let mut row=json!({"ownId":"01234567","name":"Fixture","baseUrl":"https://example.invalid/v1",
            "model":"model","key":"opaque-fixture","createdAt":"2026-01-01T00:00:00Z","chatOnly":true});
        let read=||request(&store,None,"ownModels:list",&[]);
        assert_eq!(read(),json!({"ok":true,"data":{"models":[]}}));
        put(store.root(),filename,json!({"schemaVersion":1,"models":[row.clone()]}));
        let answer=read();
        assert_eq!(answer["data"]["models"][0],json!({"ownId":"01234567","name":"Fixture","baseUrl":"https://example.invalid/v1",
            "model":"model","hasKey":true,"chatOnly":true,"createdAt":"2026-01-01T00:00:00Z"}));
        assert!(!answer.to_string().contains("opaque-fixture"));
        for address in ["https://user:pass@example.invalid/v1","https://:pass@example.invalid/v1","https://user@example.invalid/v1",
            "https://example.invalid/v1?key=opaque","https://example.invalid/v1#opaque",
            "https://example.invalid/sk-fixtureabcdefghijklmnop"] { // made up; public-guard: allow
            row["baseUrl"]=json!(address);put(store.root(),filename,json!({"schemaVersion":1,"models":[row.clone()]}));
            assert_eq!(read()["ok"],false);
        }
        put(store.root(),filename,json!({"schemaVersion":1,"models":[{"ownId":"broken"}]}));
        assert_eq!(read()["ok"],false);
        std::fs::write(store.root().join(filename),"bad json").unwrap();
        assert_eq!(read()["ok"],false);
    }

    #[test]
    fn job221_desk_diagnostics_only_stats_the_known_log_and_never_fakes_absence() {
        let (_temp,store)=fixture();
        let log=crate::diagnostic_log::log_path(store.root());
        let report=||read(&store,None,"diagnostics:report",&[]);
        assert_eq!(report().unwrap().to_json_lossy(),json!({"path":log,"exists":false,"byteTotal":0}));
        std::fs::write(&log,"fixture log").unwrap();
        assert_eq!(report().unwrap().to_json_lossy(),json!({"path":log,"exists":true,"byteTotal":11}));
        assert!(read(&store,None,"diagnostics:report",&[DeskValue::Json(json!("outside"))]).is_err());
        std::fs::remove_file(&log).unwrap();std::fs::create_dir(&log).unwrap();
        assert!(report().is_err());
        assert!(read(&store,None,"diagnostics:report",&[DeskValue::Json(json!("outside"))]).is_err());
    }


    /// A long history of turns makes the teammates file bigger than other files may be; the browser still reads it.
    #[test]
    fn a_teammates_file_grown_past_four_megabytes_by_its_turns_is_still_read() {
        let (_temp,store) = fixture();
        let owners: serde_json::Map<String, Value> = (0..150_000).map(|n| (format!("mission_{n:012}"), json!("t_wren"))).collect();
        put(store.root(),"teammates.json",json!({"schemaVersion":1,"teammates":[],"missionOwners":owners,"missionTitles":{},"missionPins":[]}));
        assert!(std::fs::metadata(store.root().join("teammates.json")).unwrap().len() > MAX_READ);
        let answer=request(&store,None,"teammates:list",&[]);
        assert_eq!(answer["ok"],true,"{}",answer["error"]);
        assert_eq!(answer["data"]["missionOwners"]["mission_000000149999"],"t_wren");
    }
}
